// Séries do vínculo (cargo, escala, departamento, salário individual, benefícios): a lista das linhas, com excluir uma
// linha escolhendo o que fazer com o espaço, e a tabela editável que grava a lista final de uma vez (PUT). Só o
// resultado é validado; quando não vale, o servidor manda a oferta de ajuste e o botão a aplica e salva de novo.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Pencil, Plus, Trash2 } from "lucide-react";
import { type ReactNode, useMemo, useState } from "react";
import { consultaDepartamentos, type PerfilCompleto } from "@/api/ficha";
import { chavesPessoas, consultaCargos, consultaEquipes, ROTULO_ESCALA, ROTULO_TURNO } from "@/api/pessoas";
import {
  ajusteDe,
  datasDoVinculo,
  editarVinculo,
  excluirLinha,
  type Lacuna,
  type LinhaFinal,
  ofertaDe,
  type SerieEditavel,
  substituirSerie,
  type ValorLinha,
} from "@/api/vinculos";
import { escalaDeOpcao, formatarReais, lerReais, opcaoDeEscala } from "@/componentes/pessoas/edicao";
import { textoPeriodo, textoEscala } from "@/componentes/pessoas/vinculo";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { CampoData } from "@/componentes/ui/data";
import { Dialogo } from "@/componentes/ui/dialogo";
import { Interruptor } from "@/componentes/ui/interruptor";
import { Seletor } from "@/componentes/ui/seletor";
import { formatarData, hoje, somarDias } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { aplicarAjuste, fimDe, novaChave, type Rascunho, ultimoDe } from "@/lib/serie-rascunho";
import { cn } from "@/lib/utils";

type Vinculo = PerfilCompleto["vinculos"][number];

const TITULO: Record<SerieEditavel, string> = { cargo: "Cargos", escala: "Escala", departamento: "Departamento", salario: "Salário individual", elegibilidade: "Benefícios" };

const reaisTexto = (c: number) => (c / 100).toFixed(2).replace(".", ",");
const textoEleg = (e: { va: boolean; vt: boolean; adiantamento: boolean }) => [e.va && "VA", e.vt && "VT", e.adiantamento && "Adiantamento"].filter(Boolean).join(" · ") || "Nenhum";

/** As linhas da série como rascunho, com o texto que a lista mostra. */
function linhasDa(v: Vinculo, serie: SerieEditavel): Array<Rascunho & { texto: string }> {
  const base = (x: { id: string; inicio?: string | null; fim?: string | null }) => ({ chave: x.id, id: x.id, inicio: x.inicio ?? "", ultimo: ultimoDe(x.fim) });
  if (serie === "cargo") return v.cargo.map((x) => ({ ...base(x), valor: x.valor.id, confianca: x.cargo_confianca, texto: x.valor.nome }));
  if (serie === "departamento") return v.departamento.map((x) => ({ ...base(x), valor: x.valor.id, texto: x.valor.nome }));
  if (serie === "escala") return v.escala.map((x) => ({ ...base(x), valor: opcaoDeEscala(x.valor), texto: textoEscala(x.valor) }));
  if (serie === "salario") return v.salario_excecao.map((x) => ({ ...base(x), valor: reaisTexto(x.valor_centavos), texto: formatarReais(x.valor_centavos) }));
  return v.elegibilidade.map((x) => ({ ...base(x), valor: "", eleg: x.valor, texto: textoEleg(x.valor) }));
}

function valorLinha(serie: SerieEditavel, r: Rascunho): ValorLinha | null {
  if (serie === "cargo") return r.valor ? { cargo_id: r.valor, cargo_confianca: r.confianca ?? false } : null;
  if (serie === "departamento") return r.valor ? { departamento_id: r.valor } : null;
  if (serie === "escala") {
    if (!r.valor) return null;
    const e = escalaDeOpcao(r.valor);
    return { tipo_escala: e.tipo, equipe_id: e.equipe_id ?? null, turno: e.turno ?? null };
  }
  if (serie === "salario") {
    const c = lerReais(r.valor);
    return c == null ? null : { salario_centavos: c };
  }
  return r.eleg ? { elegibilidade: { ...r.eleg, vt_passagens_dia: r.eleg.vt ? (r.eleg.vt_passagens_dia ?? null) : null } } : null;
}

export function SerieDoVinculo({ p, v, serie, podeEditar }: { p: PerfilCompleto; v: Vinculo; serie: SerieEditavel; podeEditar: boolean }) {
  const linhas = linhasDa(v, serie);
  const [editando, setEditando] = useState(false);
  const [excluir, setExcluir] = useState<(Rascunho & { texto: string }) | null>(null);
  const hj = hoje();
  const titulo = TITULO[serie];
  const semAdmissao = !v.inicio;
  return (
    <div>
      <div className="mb-2 flex items-center justify-between gap-2">
        <h3 className="text-xs font-semibold tracking-wide text-texto-fraco uppercase">{titulo}</h3>
        {podeEditar && !editando && (
          <button
            type="button"
            onClick={() => setEditando(true)}
            disabled={semAdmissao}
            aria-label={`Editar linhas de ${titulo.toLocaleLowerCase("pt-BR")}`}
            className="inline-flex h-6 items-center gap-1 rounded-full px-2 text-xs font-semibold text-texto-suave transition-colors hover:bg-texto/8 hover:text-texto disabled:opacity-50"
          >
            <Pencil aria-hidden className="size-3" />
            Editar linhas
          </button>
        )}
      </div>
      {podeEditar && semAdmissao && <p className="mb-2 text-sm text-aviso">Informe a admissão para editar as linhas.</p>}
      {editando ? (
        <Tabela p={p} v={v} serie={serie} aoFechar={() => setEditando(false)} />
      ) : (
        <>
          {linhas.length === 0 && <p className="text-sm text-texto-fraco">—</p>}
          <ol className="flex flex-col gap-1.5 border-l-2 border-texto/10 pl-4">
            {[...linhas].reverse().map((x) => {
              const vigente = (!x.inicio || x.inicio <= hj) && (!x.ultimo || hj <= x.ultimo) && (v.encerramento == null || hj <= v.encerramento);
              const agendada = !!x.inicio && x.inicio > hj;
              return (
                <li key={x.chave} className="relative flex flex-wrap items-baseline gap-x-2">
                  <span aria-hidden className={cn("absolute top-2 -left-5.25 size-2 rounded-full", vigente ? "bg-primaria" : agendada ? "bg-info" : "bg-texto/25")} />
                  <span className={vigente ? "font-medium" : "text-texto-suave"}>{x.texto}</span>
                  <span className="text-xs text-texto-fraco tabular-nums">
                    {textoPeriodo(x.inicio || null, x.ultimo || v.encerramento)}
                    {agendada && " · agendada"}
                  </span>
                  {podeEditar && (
                    <button
                      type="button"
                      onClick={() => setExcluir(x)}
                      aria-label={`Excluir a linha ${titulo.toLocaleLowerCase("pt-BR")}: ${x.texto}`}
                      className="ml-auto grid size-6 place-items-center rounded-md text-texto-fraco transition-colors hover:bg-perigo-fundo hover:text-perigo"
                    >
                      <Trash2 aria-hidden className="size-3.5" />
                    </button>
                  )}
                </li>
              );
            })}
          </ol>
        </>
      )}
      <ExcluirLinha p={p} v={v} serie={serie} linha={excluir} linhas={linhas} aoFechar={() => setExcluir(null)} />
    </div>
  );
}

/** "O que fazer com o espaço?": estender a anterior, a seguinte ou deixar vazio. */
function ExcluirLinha({ p, v, serie, linha, linhas, aoFechar }: { p: PerfilCompleto; v: Vinculo; serie: SerieEditavel; linha: (Rascunho & { texto: string }) | null; linhas: Array<Rascunho & { texto: string }>; aoFechar: () => void }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const [lacuna, setLacuna] = useState<Lacuna | null>(null);
  const [motivo, setMotivo] = useState("");
  const [erro, setErro] = useState<string | null>(null);
  const [salvando, setSalvando] = useState(false);
  const ordenadas = [...linhas].sort((a, b) => a.inicio.localeCompare(b.inicio));
  const i = linha ? ordenadas.findIndex((x) => x.id === linha.id) : -1;
  const temAnterior = i > 0;
  const temSeguinte = i >= 0 && i < ordenadas.length - 1;
  const escolha: Lacuna = lacuna ?? (temAnterior ? "anterior" : temSeguinte ? "seguinte" : "buraco");

  async function confirmar() {
    if (!linha?.id) return;
    setSalvando(true);
    setErro(null);
    try {
      await excluirLinha(serie, linha.id, escolha, motivo.trim() || undefined, v.versoes[serie]);
      await qc.invalidateQueries({ queryKey: chavesPessoas.perfil(p.id) });
      void qc.invalidateQueries({ queryKey: ["pessoas", "lista"] });
      avisar("Linha excluída.");
      aoFechar();
    } catch (e) {
      setErro(mensagemDeErro(e));
    } finally {
      setSalvando(false);
    }
  }

  const opcoes: Array<{ valor: Lacuna; rotulo: string; descricao: string }> = [
    ...(temAnterior ? [{ valor: "anterior" as const, rotulo: "Estender a anterior", descricao: `${ordenadas[i - 1]!.texto} passa a valer também neste período.` }] : []),
    ...(temSeguinte ? [{ valor: "seguinte" as const, rotulo: "Estender a seguinte", descricao: `${ordenadas[i + 1]!.texto} passa a valer desde o início desta linha.` }] : []),
    { valor: "buraco", rotulo: "Deixar vazio", descricao: "O período fica sem valor; o servidor recusa se a série precisar cobrir o vínculo." },
  ];
  return (
    <Dialogo aberto={!!linha} aoFechar={aoFechar} titulo="Excluir linha" descricao={linha ? `${linha.texto}, ${textoPeriodo(linha.inicio || null, linha.ultimo || null)}` : undefined} className="md:w-xl">
      {linha && (
        <div className="flex flex-col gap-4 p-6 pt-3">
          <div role="radiogroup" aria-label="O que fazer com o espaço" className="flex flex-col gap-2">
            {opcoes.map((o) => (
              <button
                key={o.valor}
                type="button"
                role="radio"
                aria-checked={escolha === o.valor}
                onClick={() => setLacuna(o.valor)}
                className={cn("flex flex-col rounded-xl px-4 py-3 text-left transition-colors", escolha === o.valor ? "bg-primaria-fundo" : "bg-texto/5 hover:bg-texto/8")}
              >
                <span className="font-semibold">{o.rotulo}</span>
                <span className="text-sm text-texto-suave">{o.descricao}</span>
              </button>
            ))}
          </div>
          {serie === "salario" && <Campo rotulo="Motivo (opcional)" value={motivo} autoComplete="off" onChange={(e) => setMotivo(e.target.value)} />}
          {erro && <Aviso tom="perigo">{erro}</Aviso>}
          <div className="flex justify-end gap-2">
            <Botao variante="fantasma" onClick={aoFechar}>
              Cancelar
            </Botao>
            <Botao variante="perigo" carregando={salvando} onClick={() => void confirmar()}>
              Excluir linha
            </Botao>
          </div>
        </div>
      )}
    </Dialogo>
  );
}

function Tabela({ p, v, serie, aoFechar }: { p: PerfilCompleto; v: Vinculo; serie: SerieEditavel; aoFechar: () => void }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const { data: cargos } = useQuery(consultaCargos);
  const { data: equipes } = useQuery(consultaEquipes);
  const { data: departamentos } = useQuery(consultaDepartamentos);
  const inicial = useMemo(() => linhasDa(v, serie), [v, serie]);
  const [linhas, setLinhas] = useState<Rascunho[]>(() => inicial.map(({ texto: _t, ...r }) => r));
  const [motivo, setMotivo] = useState("");
  const [erro, setErro] = useState<unknown>(null);
  const [salvando, setSalvando] = useState(false);
  const oferta = ofertaDe(erro);

  const usados = new Set(linhas.map((l) => l.valor));
  const opcoes = useMemo(() => {
    if (serie === "cargo") return (cargos ?? []).filter((c) => c.ativo || usados.has(c.id)).map((c) => ({ valor: c.id, rotulo: c.nome }));
    if (serie === "departamento") return (departamentos ?? []).filter((d) => d.ativo || usados.has(d.id)).map((d) => ({ valor: d.id, rotulo: d.nome }));
    if (serie === "escala") {
      const base = [
        ...(equipes ?? []).filter((e) => e.ativa || usados.has(`equipe:${e.id}`)).map((e) => ({ valor: `equipe:${e.id}`, rotulo: e.codigo, descricao: `Plantão 12x36 · ${ROTULO_TURNO[e.turno]}` })),
        { valor: "expediente_5x2:", rotulo: "Expediente", descricao: "5x2" },
        { valor: "jornada_programada:", rotulo: ROTULO_ESCALA.jornada_programada, descricao: "Dias e horários combinados" },
      ];
      for (const l of inicial) if (l.valor && !base.some((o) => o.valor === l.valor)) base.push({ valor: l.valor, rotulo: l.texto, descricao: "Atual" });
      return base;
    }
    return [];
    // biome-ignore lint/correctness/useExhaustiveDependencies: `usados` deriva de `linhas`
  }, [serie, cargos, equipes, departamentos, linhas, inicial]);

  const mudar = (chave: string, parcial: Partial<Rascunho>) => setLinhas((ls) => ls.map((l) => (l.chave === chave ? { ...l, ...parcial } : l)));
  const adicionar = () => {
    const ultima = [...linhas].sort((a, b) => a.inicio.localeCompare(b.inicio)).at(-1);
    const inicio = ultima?.ultimo ? somarDias(ultima.ultimo, 1) : (v.inicio ?? hoje());
    setLinhas((ls) => [...ls, { chave: novaChave(), inicio, ultimo: "", valor: "", ...(serie === "elegibilidade" ? { eleg: { va: true, vt: true, adiantamento: false } } : {}) }]);
  };

  async function salvar(rascunho: Rascunho[] = linhas, comVersao = true) {
    const final: LinhaFinal[] = [];
    for (const l of rascunho) {
      const valor = valorLinha(serie, l);
      if (!l.inicio) return setErro(new Error("Toda linha precisa de início."));
      if (l.ultimo && l.ultimo < l.inicio) return setErro(new Error("O último dia não pode ser antes do início."));
      if (!valor) return setErro(new Error(serie === "salario" ? "Valor inválido. Use, por exemplo, 2.450,00." : "Escolha o valor de cada linha."));
      final.push({ ...(l.id ? { id: l.id } : {}), inicio: l.inicio, fim: fimDe(l.ultimo), valor });
    }
    setSalvando(true);
    setErro(null);
    try {
      const perfil = await substituirSerie(v.id, serie, { linhas: final, motivo: motivo.trim() || null, ...(comVersao ? { versao: v.versoes[serie] } : {}) });
      qc.setQueryData(chavesPessoas.perfil(p.id), perfil);
      void qc.invalidateQueries({ queryKey: ["pessoas", "lista"] });
      avisar("Linhas salvas.");
      aoFechar();
    } catch (e) {
      if (ofertaDe(e)?.status === 409) void qc.invalidateQueries({ queryKey: chavesPessoas.perfil(p.id) });
      setErro(e);
    } finally {
      setSalvando(false);
    }
  }

  // O ajuste que o servidor oferece: aplica no rascunho (ou na admissão) e salva de novo.
  const ajustado = oferta ? aplicarAjuste(linhas, oferta.codigo, oferta.dados, v.encerramento ?? null) : null;
  const aj = oferta ? ajusteDe(oferta) : {};
  async function aplicarEsalvar() {
    if (!ajustado) return;
    setLinhas(ajustado);
    await salvar(ajustado, false);
  }
  async function ajustarAdmissao() {
    if (!aj.admissao_para) return;
    setSalvando(true);
    try {
      const perfil = await editarVinculo(v.id, { versao: v.versao, datas: { ...datasDoVinculo(v), inicio: aj.admissao_para } });
      qc.setQueryData(chavesPessoas.perfil(p.id), perfil);
      setSalvando(false);
      await salvar(linhas, false);
    } catch (e) {
      setSalvando(false);
      setErro(e);
    }
  }
  const botoes: Array<{ rotulo: string; aoClicar: () => void }> = [];
  if (oferta && ajustado) {
    const quando = (d: string | null | undefined) => (d ? formatarData(d) : "");
    const rotulo =
      oferta.codigo === "vigencias_sobrepostas"
        ? `Encurtar a linha de ${quando(aj.encurtar_linha_que_comeca_em)} até ${quando(aj.ultimo_dia)}`
        : oferta.codigo === "serie_com_buraco"
          ? aj.estender_linha_anterior_ate
            ? `Estender a anterior até ${quando(somarDias(aj.estender_linha_anterior_ate, -1))}`
            : "Estender a anterior (em aberto)"
          : oferta.codigo === "fora_do_periodo"
            ? "Cortar as linhas no fim do vínculo"
            : `Começar a linha em ${quando(aj.ou_linha_comecar_em)}`;
    botoes.push({ rotulo, aoClicar: () => void aplicarEsalvar() });
  }
  if (oferta?.codigo === "antes_da_admissao" && aj.admissao_para) botoes.push({ rotulo: `Ajustar a admissão para ${formatarData(aj.admissao_para)}`, aoClicar: () => void ajustarAdmissao() });

  const mudouValor = serie === "salario" && linhas.some((l) => !inicial.some((i0) => i0.valor === l.valor));
  return (
    <form
      noValidate
      aria-label={`Editar linhas de ${TITULO[serie].toLocaleLowerCase("pt-BR")}`}
      className="flex flex-col gap-3"
      onSubmit={(e) => {
        e.preventDefault();
        void salvar();
      }}
    >
      <ol className="flex flex-col gap-3">
        {linhas.map((l, n) => (
          <li key={l.chave} className="flex flex-wrap items-end gap-2 rounded-2xl bg-texto/4 p-3" aria-label={`Linha ${n + 1}`}>
            <div className="min-w-44 flex-1">
              {serie === "salario" ? (
                <Campo rotulo="Valor (R$)" inputMode="decimal" autoComplete="off" value={l.valor} onChange={(e) => mudar(l.chave, { valor: e.target.value })} />
              ) : serie === "elegibilidade" ? (
                <Elegibilidade l={l} aoMudar={(eleg) => mudar(l.chave, { eleg })} />
              ) : (
                <Seletor rotulo={TITULO[serie] === "Cargos" ? "Cargo" : TITULO[serie]} opcoes={[{ valor: "", rotulo: "Escolher" }, ...opcoes]} valor={l.valor} aoMudar={(valor) => mudar(l.chave, { valor })} />
              )}
            </div>
            <div className="min-w-36">
              <CampoData rotulo="Início" valor={l.inicio || null} aoMudar={(inicio) => mudar(l.chave, { inicio })} />
            </div>
            <div className="flex items-end gap-2">
              {l.ultimo && (
                <div className="min-w-36">
                  <CampoData rotulo="Último dia" valor={l.ultimo} aoMudar={(ultimo) => mudar(l.chave, { ultimo })} />
                </div>
              )}
              <div className="flex h-10 items-center gap-2 text-sm text-texto-suave">
                <Interruptor rotulo="Em aberto" ligado={!l.ultimo} aoMudar={(aberto) => mudar(l.chave, { ultimo: aberto ? "" : (l.inicio || hoje()) })} />
                Em aberto
              </div>
            </div>
            <button
              type="button"
              onClick={() => setLinhas((ls) => ls.filter((x) => x.chave !== l.chave))}
              aria-label={`Remover a linha ${n + 1} da tabela`}
              className="grid size-10 shrink-0 place-items-center rounded-xl text-texto-fraco transition-colors hover:bg-perigo-fundo hover:text-perigo"
            >
              <Trash2 aria-hidden className="size-4" />
            </button>
          </li>
        ))}
      </ol>
      <div>
        <Botao variante="fantasma" tamanho="pequeno" onClick={adicionar}>
          <Plus aria-hidden className="size-4" />
          Adicionar linha
        </Botao>
      </div>
      {serie === "salario" && <Campo rotulo={mudouValor ? "Motivo (obrigatório quando o valor muda)" : "Motivo (opcional)"} value={motivo} autoComplete="off" onChange={(e) => setMotivo(e.target.value)} />}
      {erro != null && (
        <Aviso tom="perigo">
          {oferta ? oferta.mensagem : mensagemDeErro(erro)}
          {botoes.length > 0 && (
            <span className="mt-1 flex flex-wrap gap-2">
              {botoes.map((b) => (
                <Botao key={b.rotulo} variante="secundaria" tamanho="pequeno" onClick={b.aoClicar} disabled={salvando}>
                  {b.rotulo}
                </Botao>
              ))}
            </span>
          )}
        </Aviso>
      )}
      <div className="flex justify-end gap-2">
        <Botao variante="fantasma" tamanho="pequeno" onClick={aoFechar}>
          Cancelar
        </Botao>
        <Botao type="submit" tamanho="pequeno" carregando={salvando}>
          Salvar linhas
        </Botao>
      </div>
    </form>
  );
}

function Elegibilidade({ l, aoMudar }: { l: Rascunho; aoMudar: (e: NonNullable<Rascunho["eleg"]>) => void }): ReactNode {
  const e = l.eleg ?? { va: false, vt: false, adiantamento: false };
  const item = (campo: "va" | "vt" | "adiantamento", rotulo: string) => (
    <span className="flex items-center gap-2 text-sm">
      <Interruptor rotulo={rotulo} ligado={e[campo]} aoMudar={(x) => aoMudar({ ...e, [campo]: x })} />
      {rotulo}
    </span>
  );
  return (
    <div role="group" aria-label="O que recebe" className="flex flex-wrap gap-x-4 gap-y-2 py-2">
      {item("va", "VA")}
      {item("vt", "VT")}
      {item("adiantamento", "Adiantamento")}
    </div>
  );
}
