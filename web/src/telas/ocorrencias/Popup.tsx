// Popup de ocorrência: "Nova ocorrência" e, no clique num item da lista, a edição da mesma. Pessoa, tipo (com o ícone e a
// cor do item da lista), início, fim (ou "sem volta" no afastamento), duração na falta parcial, extra (turno, valor, quem
// cobre), observação e anexo, com a prévia do impacto antes de salvar. As regras são as da grade: `montar` (rascunho →
// contrato) e as rotas já existentes; nada de regra de escala aqui. No celular, o `Dialogo` vira folha de baixo para cima.
import { keepPreviousData, useQuery, useQueryClient } from "@tanstack/react-query";
import { CircleAlert, Paperclip, Trash2, TriangleAlert, UserPlus, X } from "lucide-react";
import { useMemo, useRef, useState } from "react";
import { consultaTiposOcorrencia, enviarArquivo } from "@/api/ficha";
import {
  alterarOcorrencia,
  anexarOcorrencia,
  COBRIVEIS,
  consultaFornecedores,
  consultaParametros,
  consultaSugestoes,
  criarOcorrencia,
  type DadosOcorrencia,
  desfazerOcorrencia,
  ehExtra,
  excluirOcorrenciaGrade,
  type LinhaGrade,
  MODALIDADES,
  previaOcorrencia,
} from "@/api/ocorrencias";
import { Avatar } from "@/componentes/Avatar";
import { formatarReais } from "@/componentes/pessoas/edicao";
import { AreaArquivo } from "@/componentes/ui/arquivo";
import { useAvisar } from "@/componentes/ui/avisos";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { CampoData } from "@/componentes/ui/data";
import { Dialogo } from "@/componentes/ui/dialogo";
import { Segmentos } from "@/componentes/ui/segmentos";
import { normalizarBusca, Seletor } from "@/componentes/ui/seletor";
import { type DataIso, formatarData, hoje } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { visualDoEfeito } from "@/lib/ocorrencia-visual";
import { cn } from "@/lib/utils";
import { TIPOS_CAPTURA } from "@/telas/Capturar";
import { Combo, type OpcaoCombo } from "@/telas/ocorrencias/Combo";
import { ddmm, resumoDias, textoImpacto } from "@/telas/ocorrencias/entrada";
import { type Contexto, extraModalidade, extraPadrao, Impacto, lerValor, modalidadeSugerida, montar, padraoEm, type PessoaEscolhida, type Rascunho, rascunhoDe, vazio } from "@/telas/ocorrencias/Grade";

/** Linhas que o popup sabe editar: completas e que não são troca (a troca tem o seu formulário, em Escala). */
export const editavelNoPopup = (l: LinhaGrade) => l.completa && l.efeito !== "troca";

export function PopupOcorrencia({
  aberto,
  aoFechar,
  competencia,
  linha,
  linhasDoMes,
}: {
  aberto: boolean;
  aoFechar: () => void;
  competencia: string;
  linha?: LinhaGrade | null;
  linhasDoMes: LinhaGrade[];
}) {
  return (
    <Dialogo aberto={aberto} aoFechar={aoFechar} titulo={linha ? "Ocorrência" : "Nova ocorrência"} descricao={linha ? `${linha.tipo_nome} de ${linha.pessoa_nome ?? "—"}` : undefined} className="md:w-2xl">
      {aberto && <FormOcorrencia aoFechar={aoFechar} competencia={competencia} linha={linha ?? null} linhasDoMes={linhasDoMes} />}
    </Dialogo>
  );
}

function FormOcorrencia({ aoFechar, competencia, linha, linhasDoMes }: { aoFechar: () => void; competencia: string; linha: LinhaGrade | null; linhasDoMes: LinhaGrade[] }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const hj = hoje();
  const edicao = linha !== null;
  const [r, setR] = useState<Rascunho>(() => (linha ? rascunhoDe(linha) : vazio()));
  const [inicio, setInicio] = useState<DataIso | null>(linha?.inicio ?? (hj.startsWith(competencia) ? hj : `${competencia}-01`));
  const [fim, setFim] = useState<DataIso | null>(linha?.fim && linha.fim !== linha.inicio ? linha.fim : null);
  const [modoFim, setModoFim] = useState<"sem" | "data">(linha?.fim ? "data" : "sem");
  const [minutos, setMinutos] = useState(linha?.minutos != null ? String(linha.minutos) : "");
  const [anexos, setAnexos] = useState<File[]>([]);
  const [mostrarErros, setMostrarErros] = useState(false);
  const [confirmarDuplicata, setConfirmarDuplicata] = useState(false);
  const [erro, setErro] = useState<string | null>(null);
  const [gravando, setGravando] = useState(false);
  const chave = useRef(crypto.randomUUID());
  const { data: todosTipos = [] } = useQuery(consultaTiposOcorrencia);
  const { data: parametros = [] } = useQuery(consultaParametros);
  const tipos = useMemo(() => todosTipos.filter((t) => t.ativo || t.id === linha?.tipo_id), [todosTipos, linha?.tipo_id]);
  const ctx: Contexto = { competencia, hoje: hj, anterior: null, tipos, parametros };
  const tipo = tipos.find((t) => t.id === r.tipoId);
  const extra = ehExtra(tipo?.efeito);
  const afastamento = tipo?.efeito === "afastamento";
  const parcial = tipo?.efeito === "falta_parcial";
  const mudar = (p: Partial<Rascunho>) => {
    setR((x) => ({ ...x, ...p }));
    setConfirmarDuplicata(false);
    setErro(null);
  };

  const semFim = afastamento && modoFim === "sem";
  const rascunho: Rascunho = { ...r, dataTexto: inicio ? formatarData(inicio) : "", ateTexto: fim && !semFim ? formatarData(fim) : "" };
  const m = montar(rascunho, ctx);
  const minutosN = minutos.trim() ? Number(minutos.trim()) : null;
  const minutosOk = minutosN === null || (Number.isInteger(minutosN) && minutosN > 0);
  const dados: DadosOcorrencia | null = m.dados ? { ...m.dados, ...(parcial && minutosN ? { minutos: minutosN } : {}) } : null;

  const { data: fornecedores = [] } = useQuery({ ...consultaFornecedores, enabled: extra && r.extra?.modalidade === "terceirizado" });
  const consultaPrevia = (d: DadosOcorrencia) => ({
    queryKey: ["ocorrencias", "previa", linha?.id ?? null, d, m.externo?.nome ?? null],
    queryFn: () => previaOcorrencia(d, linha?.id),
    staleTime: 10_000,
  });
  const previa = useQuery({ ...consultaPrevia(dados!), enabled: !!dados, placeholderData: keepPreviousData, retry: false });
  const p = dados ? previa.data : undefined;

  // Pessoa: quem estava escalada no dia primeiro; nome novo oferece "+ Nova pessoa externa" (só para extra).
  const termo = r.pessoa ? "" : r.pessoaTexto.trim();
  const sugestoes = useQuery({ ...consultaSugestoes(termo, inicio ?? hj), enabled: termo.length > 0, placeholderData: keepPreviousData });
  const buscando = !!termo && (sugestoes.isPending || sugestoes.isPlaceholderData);
  const visiveis = termo ? (sugestoes.data ?? []).filter((s) => !buscando || normalizarBusca(s.nome).includes(normalizarBusca(termo))) : [];
  const opcoesPessoa: OpcaoCombo[] = [
    ...visiveis.map((s) => ({
      chave: s.pessoa_id,
      texto: s.nome,
      rotulo: (
        <span className="flex items-center gap-2">
          <Avatar nome={s.nome} login={s.pessoa_id} matiz={null} simbolo={null} className="size-6 text-2xs" />
          {s.nome}
        </span>
      ),
      detalhe: [s.equipe_codigo, s.tipo_vinculo === "externo_extra" ? "externa" : null, s.escalado ? "escalada no dia" : null].filter(Boolean).join(" · ") || undefined,
    })),
    ...(termo && !buscando
      ? [{ chave: "+novo", texto: `Nova pessoa externa: ${termo}`, rotulo: <span className="flex items-center gap-1.5"><UserPlus aria-hidden className="size-4" />Nova pessoa externa “{termo}”</span>, destaque: true }]
      : []),
  ];
  const pessoaNova = r.pessoa?.tipo === "novo" ? r.pessoa : null;

  function escolherTipo(id: string) {
    const t = tipos.find((x) => x.id === id);
    if (!t) return;
    mudar({
      tipoId: id,
      tipoTexto: t.nome,
      extra: ehExtra(t.efeito) ? (r.extra ?? extraPadrao(modalidadeSugerida(r.pessoa), ctx, inicio)) : null,
      cobreId: ehExtra(t.efeito) ? r.cobreId : null,
      cobreTexto: ehExtra(t.efeito) ? r.cobreTexto : "",
    });
  }

  // "Quem cobre": faltas e atestados do mês, os do mesmo dia primeiro.
  const opcoesCobre: OpcaoCombo[] = useMemo(() => {
    const t = normalizarBusca(r.cobreId ? "" : r.cobreTexto.trim());
    const noDia = (l: LinhaGrade) => !!inicio && l.inicio <= inicio && inicio <= (l.fim ?? l.inicio);
    return linhasDoMes
      .filter((l) => COBRIVEIS.includes(l.efeito) && l.id !== linha?.id)
      .filter((l) => !t || normalizarBusca(`${l.pessoa_nome ?? ""} ${l.tipo_nome}`).includes(t))
      .sort((a, b) => Number(noDia(b)) - Number(noDia(a)) || a.inicio.localeCompare(b.inicio))
      .slice(0, 12)
      .map((l) => ({
        chave: l.id,
        texto: `${l.tipo_nome} de ${l.pessoa_nome} em ${ddmm(l.inicio)}`,
        rotulo: `${l.pessoa_nome ?? "—"}`,
        detalhe: `${l.tipo_nome} ${ddmm(l.inicio)}${l.fim && l.fim !== l.inicio ? ` a ${ddmm(l.fim)}` : ""}${noDia(l) ? " · no dia" : ""}`,
      }));
  }, [linhasDoMes, r.cobreTexto, r.cobreId, inicio, linha?.id]);

  const erros = mostrarErros ? m.erros : {};
  const recarregar = () => {
    void qc.invalidateQueries({ queryKey: ["ocorrencias", "grade"] });
    void qc.invalidateQueries({ queryKey: ["escala"] });
  };
  async function desfazer(id: string, texto: string) {
    try {
      await desfazerOcorrencia(id);
      recarregar();
      avisar(texto, "sucesso");
    } catch (e) {
      avisar(mensagemDeErro(e) ?? "Não foi possível desfazer.", "perigo");
    }
  }

  async function salvar(forcar = false) {
    setMostrarErros(true);
    if (!dados || !minutosOk || gravando) return;
    setGravando(true);
    setErro(null);
    if (!forcar && !confirmarDuplicata) {
      const atual = previa.data && !previa.isPlaceholderData ? previa.data : await qc.fetchQuery(consultaPrevia(dados)).catch(() => null);
      if (atual?.duplicatas.length) {
        setConfirmarDuplicata(true);
        setGravando(false);
        return;
      }
    }
    try {
      let id: string;
      if (linha) {
        await alterarOcorrencia(linha.id, { ...dados, versao: linha.versao, anterior: (linha.dados ?? null) as DadosOcorrencia["anterior"] });
        id = linha.id;
      } else id = (await criarOcorrencia(dados, m.externo, chave.current)).id;
      for (const a of anexos) {
        const enviado = await enviarArquivo(a);
        await anexarOcorrencia(id, [{ sha256: enviado.sha256, nome_original: a.name }], crypto.randomUUID());
      }
      recarregar();
      aoFechar();
      avisar(edicao ? "Ocorrência alterada." : "Ocorrência lançada.", "sucesso", {
        acao: { rotulo: "Desfazer", aoClicar: () => void desfazer(id, edicao ? "Alteração desfeita." : "Lançamento desfeito.") },
      });
    } catch (e) {
      setErro(mensagemDeErro(e) ?? "Não foi possível gravar.");
      setGravando(false);
    }
  }

  async function excluir() {
    if (!linha) return;
    setGravando(true);
    try {
      await excluirOcorrenciaGrade(linha.id);
      recarregar();
      aoFechar();
      avisar(`${linha.tipo_nome} de ${linha.pessoa_nome ?? "terceirizado"} excluída.`, "sucesso", { acao: { rotulo: "Desfazer", aoClicar: () => void desfazer(linha.id, "Exclusão desfeita.") } });
    } catch (e) {
      setErro(mensagemDeErro(e) ?? "Não foi possível excluir.");
      setGravando(false);
    }
  }

  const x = r.extra;
  const padrao = x ? padraoEm(parametros, x.modalidade, inicio) : null;
  const informado = x ? (x.valorTexto.trim() ? lerValor(x.modalidade, x.valorTexto) : padrao) : null;
  const diferente = informado != null && padrao != null && informado !== padrao;
  const holerite = x?.modalidade === "interno_holerite";
  const impacto = p ? [resumoDias(p.impacto), p.impacto.por_competencia.length > 1 ? textoImpacto(p.impacto) : ""].filter(Boolean).join(" · ") : "";

  return (
    <form
      noValidate
      aria-label={edicao ? "Editar ocorrência" : "Nova ocorrência"}
      onSubmit={(e) => {
        e.preventDefault();
        void salvar(confirmarDuplicata);
      }}
      className="flex flex-col gap-4"
    >
      <div className="flex flex-col gap-1.5">
        <span aria-hidden className="text-sm font-medium text-texto-suave">
          Pessoa
        </span>
        <Combo
          rotulo="Pessoa"
          texto={r.pessoaTexto}
          aoMudarTexto={(t) => mudar({ pessoaTexto: t, pessoa: null })}
          opcoes={opcoesPessoa}
          invalido={!!erros.pessoa}
          placeholder={extra && r.extra?.modalidade === "terceirizado" ? "(a empresa)" : "Buscar pelo nome"}
          vazio={buscando ? "Buscando…" : "Ninguém com esse nome."}
          className="h-11 rounded-xl border border-borda-controle bg-campo px-3.5"
          aoEscolher={(c) => {
            if (c === "+novo") {
              const novo: PessoaEscolhida = { tipo: "novo", nome: termo, telefone: "", pix: "" };
              const tipoExtra = tipo && ehExtra(tipo.efeito) ? tipo : tipos.find((t) => ehExtra(t.efeito));
              mudar({ pessoa: novo, pessoaTexto: termo, ...(tipoExtra ? { tipoId: tipoExtra.id, tipoTexto: tipoExtra.nome, extra: extraPadrao("externo_emergencia", ctx, inicio) } : {}) });
              return;
            }
            const s = sugestoes.data?.find((y) => y.pessoa_id === c);
            if (!s) return;
            const ajuste = r.extra && extra ? { extra: { ...r.extra, ...extraModalidade(modalidadeSugerida({ tipo: "casa", s }), ctx, inicio, r.extra) } } : {};
            mudar({ pessoa: { tipo: "casa", s }, pessoaTexto: s.nome, ...ajuste });
          }}
        />
      </div>

      {pessoaNova && (
        <fieldset className="grid gap-3 rounded-2xl bg-texto/4 p-3 sm:grid-cols-3">
          <legend className="sr-only">Nova pessoa externa</legend>
          <Campo rotulo="Nome" autoComplete="off" value={pessoaNova.nome} onChange={(e) => mudar({ pessoa: { ...pessoaNova, nome: e.target.value }, pessoaTexto: e.target.value })} />
          <Campo rotulo="Telefone" autoComplete="off" inputMode="tel" value={pessoaNova.telefone} onChange={(e) => mudar({ pessoa: { ...pessoaNova, telefone: e.target.value } })} />
          <Campo rotulo="Chave PIX" autoComplete="off" value={pessoaNova.pix} onChange={(e) => mudar({ pessoa: { ...pessoaNova, pix: e.target.value } })} />
          <button type="button" onClick={() => mudar({ pessoa: null, pessoaTexto: "" })} className="self-start rounded-lg text-sm text-texto-suave underline-offset-2 hover:underline sm:col-span-3">
            Não é nova
          </button>
        </fieldset>
      )}

      <div className="flex flex-col gap-1.5">
        <span aria-hidden className="text-sm font-medium text-texto-suave">
          Tipo
        </span>
        <Seletor
          rotulo="Tipo"
          opcoes={[
            { valor: "", rotulo: "Escolha" },
            ...tipos
              .filter((t) => t.efeito !== "troca")
              .map((t) => {
                const { Icone, tom } = visualDoEfeito(t.efeito);
                return { valor: t.id, rotulo: t.nome, icone: <span aria-hidden className={cn("grid size-5 place-items-center rounded-md", tom)}><Icone aria-hidden className="size-3.5" /></span> };
              }),
          ]}
          valor={r.tipoId ?? ""}
          aoMudar={(v) => (v ? escolherTipo(v) : mudar({ tipoId: null, tipoTexto: "", extra: null }))}
          className={cn(erros.tipo && "ring-2 ring-perigo")}
        />
      </div>

      <div className="grid gap-4 sm:grid-cols-2">
        <CampoData rotulo="Início" valor={inicio} aoMudar={(d) => { setInicio(d); setConfirmarDuplicata(false); }} erro={erros.data ?? null} />
        {afastamento ? (
          <div className="flex flex-col gap-1.5">
            <span aria-hidden className="text-sm font-medium text-texto-suave">
              Fim
            </span>
            <Segmentos
              rotulo="Fim do afastamento"
              opcoes={[
                { valor: "sem", rotulo: "Sem volta" },
                { valor: "data", rotulo: "Até a data" },
              ]}
              valor={modoFim}
              aoMudar={setModoFim}
            />
            {modoFim === "data" && <CampoData rotulo="Até" ocultarRotulo valor={fim} aoMudar={setFim} erro={erros.ate ?? null} />}
          </div>
        ) : (
          <CampoData rotulo="Até (opcional)" valor={fim} aoMudar={setFim} erro={erros.ate ?? null} />
        )}
      </div>

      {parcial && <Campo rotulo="Duração (minutos)" inputMode="numeric" autoComplete="off" value={minutos} onChange={(e) => setMinutos(e.target.value)} erro={minutosOk ? undefined : "Informe os minutos em número."} />}

      {extra && x && (
        <fieldset className="flex flex-col gap-3 rounded-2xl bg-texto/4 p-3">
          <legend className="sr-only">Dados do extra</legend>
          <div className="flex flex-wrap items-end gap-x-4 gap-y-3">
            <div className="flex flex-col gap-1">
              <span aria-hidden className="text-xs text-texto-suave">Tipo de extra</span>
              <Segmentos rotulo="Tipo de extra" opcoes={MODALIDADES.map((o) => ({ valor: o.valor, rotulo: o.curto }))} valor={x.modalidade} aoMudar={(v) => mudar({ extra: { ...x, ...extraModalidade(v, ctx, inicio, x) } })} />
            </div>
            <div className="flex flex-col gap-1">
              <span aria-hidden className="text-xs text-texto-suave">Turno</span>
              <Segmentos
                rotulo="Turno"
                opcoes={[
                  { valor: "D", rotulo: "Dia" },
                  { valor: "N", rotulo: "Noite" },
                ]}
                valor={x.turno ?? "D"}
                aoMudar={(turno) => mudar({ extra: { ...x, turno } })}
              />
            </div>
          </div>
          <div className="grid gap-3 sm:grid-cols-2">
            <Campo
              rotulo={holerite ? "Percentual sobre o dia comum" : "Valor (PIX)"}
              inputMode="decimal"
              autoComplete="off"
              value={x.valorTexto}
              onChange={(e) => mudar({ extra: { ...x, valorTexto: e.target.value } })}
              erro={erros.extra}
            />
            {diferente && <Campo rotulo="Motivo do valor diferente" autoComplete="off" value={x.motivo} onChange={(e) => mudar({ extra: { ...x, motivo: e.target.value } })} erro={erros.motivo} />}
            {x.modalidade === "terceirizado" && (
              <div className="flex flex-col gap-1.5">
                <span aria-hidden className="text-sm font-medium text-texto-suave">Empresa</span>
                <Seletor
                  rotulo="Empresa"
                  opcoes={[{ valor: "", rotulo: "Escolha" }, ...fornecedores.filter((f) => f.ativo || f.id === x.fornecedorId).map((f) => ({ valor: f.id, rotulo: f.nome }))]}
                  valor={x.fornecedorId ?? ""}
                  aoMudar={(v) => mudar({ extra: { ...x, fornecedorId: v || null } })}
                  className={cn(erros.fornecedor && "ring-2 ring-perigo")}
                />
              </div>
            )}
          </div>
          {!holerite && <p className="text-xs text-texto-fraco">{padrao != null ? `Padrão: ${formatarReais(padrao)}.` : "Sem valor padrão nesta data."}</p>}
          <div className="flex flex-col gap-1.5">
            <span aria-hidden className="text-sm font-medium text-texto-suave">Quem cobre</span>
            <Combo
              rotulo="Quem cobre"
              texto={r.cobreTexto}
              aoMudarTexto={(t) => mudar({ cobreTexto: t, cobreId: null })}
              opcoes={opcoesCobre}
              placeholder="Falta ou atestado coberto (opcional)"
              vazio="Nenhuma falta ou atestado com esse nome."
              className="h-11 rounded-xl border border-borda-controle bg-campo px-3.5"
              aoEscolher={(id) => {
                const l = linhasDoMes.find((y) => y.id === id);
                if (l) mudar({ cobreId: id, cobreTexto: `${l.pessoa_nome ?? ""} · ${l.tipo_nome} ${ddmm(l.inicio)}` });
              }}
            />
          </div>
        </fieldset>
      )}

      <Campo rotulo="Observação (opcional)" autoComplete="off" value={r.observacao} onChange={(e) => mudar({ observacao: e.target.value })} />

      <div className="flex flex-col gap-2">
        <span aria-hidden className="text-sm font-medium text-texto-suave">Anexo</span>
        {linha && linha.anexos > 0 && (
          <span className="flex items-center gap-1.5 text-sm text-texto-suave">
            <Paperclip aria-hidden className="size-4" />
            {linha.anexos} {linha.anexos === 1 ? "anexo" : "anexos"}
          </span>
        )}
        <AreaArquivo
          multiplo
          compacto
          icone={Paperclip}
          accept={TIPOS_CAPTURA}
          rotuloBotao="Anexar arquivo"
          recusa="Só fotos, PDF ou Word."
          textoArraste="Arraste um arquivo para cá ou"
          textoSoltar="Solte para anexar."
          aoEscolher={(a) => setAnexos((l) => [...l, a])}
        />
        {anexos.length > 0 && (
          <ul aria-label="Arquivos a anexar" className="flex flex-wrap gap-2">
            {anexos.map((a, i) => (
              <li key={`${a.name}-${i}`} className="inline-flex items-center gap-1.5 rounded-full bg-texto/6 py-1 pr-1 pl-3 text-sm">
                {a.name}
                <button type="button" aria-label={`Tirar ${a.name}`} onClick={() => setAnexos((l) => l.filter((_, j) => j !== i))} className="grid size-6 place-items-center rounded-full hover:bg-texto/10">
                  <X aria-hidden className="size-3.5" />
                </button>
              </li>
            ))}
          </ul>
        )}
      </div>

      {p && (
        <div aria-live="polite" className="rounded-xl bg-texto/6 px-3.5 py-2.5 text-sm">
          <span className="sr-only">Prévia do impacto: </span>
          <Impacto texto={impacto} avisos={p.avisos} />
        </div>
      )}
      {confirmarDuplicata && previa.data?.duplicatas[0] && (
        <p role="alert" className="flex flex-wrap items-center gap-2 text-sm text-aviso">
          <TriangleAlert aria-hidden className="size-4" />
          Já existe {previa.data.duplicatas[0].tipo_nome} de {r.pessoaTexto} em {ddmm(previa.data.duplicatas[0].inicio)}.
          <Botao tamanho="pequeno" variante="secundaria" onClick={() => void salvar(true)}>
            {edicao ? "Salvar mesmo assim" : "Lançar mesmo assim"}
          </Botao>
        </p>
      )}
      {erro && (
        <p role="alert" className="flex items-center gap-2 text-sm text-perigo">
          <CircleAlert aria-hidden className="size-4" />
          {erro}
        </p>
      )}
      {mostrarErros && Object.keys(m.erros).length > 0 && (
        <p role="alert" className="flex flex-wrap items-center gap-x-3 text-sm text-perigo">
          <CircleAlert aria-hidden className="size-4" />
          {Object.values(m.erros).join(" ")}
        </p>
      )}
      <div className="flex items-center justify-between gap-2">
        {edicao ? (
          <Botao variante="fantasma" onClick={() => void excluir()} disabled={gravando}>
            <Trash2 aria-hidden className="size-4" />
            Excluir
          </Botao>
        ) : (
          <span />
        )}
        <span className="flex gap-2">
          <Botao variante="fantasma" onClick={aoFechar}>
            Cancelar
          </Botao>
          <Botao type="submit" carregando={gravando}>
            {edicao ? "Salvar" : "Lançar"}
          </Botao>
        </span>
      </div>
    </form>
  );
}
