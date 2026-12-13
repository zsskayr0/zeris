// Configurações › Ocorrências (F2, fatia 1): tipos de ocorrência (o efeito trava depois do primeiro uso), fornecedores
// dos extras terceirizados e os valores padrão dos extras (D31), com histórico; só a Direção muda valor. A tela segue
// `eu.capacidades` e mostra a recusa do servidor quando houver. Sem valores de VA/VT/folha.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { ChevronRight, Coins, Handshake, History, Lock, Plus, Tags } from "lucide-react";
import { type ReactNode, useState } from "react";
import { consultaEu } from "@/api/consultas";
import { chavesFicha, consultaTiposOcorrencia } from "@/api/ficha";
import {
  alterarFornecedor,
  alterarParametro,
  alterarTipoOcorrencia,
  type ChaveParametro,
  chavesOcorrencias,
  type ClasseSensibilidade,
  consultaFornecedores,
  consultaParametros,
  criarFornecedor,
  criarTipoOcorrencia,
  type EfeitoOcorrencia,
  type Fornecedor,
  MODALIDADES,
  PARAMETRO_DA_MODALIDADE,
  type Parametro,
  ROTULO_EFEITO,
  type TipoOcorrencia,
} from "@/api/ocorrencias";
import { chavesPagamentos, consultaImpacto } from "@/api/pagamentos";
import { Cabecalho } from "@/componentes/config/pecas";
import { formatarReais, lerReais } from "@/componentes/pessoas/edicao";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { CampoData } from "@/componentes/ui/data";
import { Dialogo } from "@/componentes/ui/dialogo";
import { Segmentos } from "@/componentes/ui/segmentos";
import { Interruptor } from "@/componentes/ui/interruptor";
import { type Filtro, ItemLista, Lista } from "@/componentes/ui/lista";
import { Seletor } from "@/componentes/ui/seletor";
import { type DataIso, formatarData, hoje } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { ROTULO_CLASSE } from "@/telas/documentos/Acervo";
import { ErroLista, Grupo, Situacao } from "@/telas/Cadastros";
import { formatarPercentual, lerPercentual } from "@/telas/ocorrencias/entrada";

const ATIVOS = <T extends { ativo: boolean }>(): Filtro<T>[] => [
  { id: "ativos", rotulo: "Ativos", aceita: (i) => i.ativo },
  { id: "desativados", rotulo: "Desativados", aceita: (i) => !i.ativo },
];
const usos = (n: number) => (n === 0 ? "sem uso" : n === 1 ? "1 ocorrência" : `${n} ocorrências`);

function Rotulado({ rotulo, children }: { rotulo: string; children: ReactNode }) {
  return (
    <div className="flex flex-col gap-1.5">
      <span aria-hidden className="text-sm font-medium text-texto-suave">
        {rotulo}
      </span>
      {children}
    </div>
  );
}

function Linha({ aoAbrir, rotulo, Icone, titulo, detalhe, ativo }: { aoAbrir: () => void; rotulo: string; Icone: typeof Tags; titulo: ReactNode; detalhe: ReactNode; ativo: boolean }) {
  return (
    <button type="button" onClick={aoAbrir} aria-label={rotulo} className="w-full rounded-2xl text-left transition-transform duration-200 ease-mola active:scale-99">
      <ItemLista
        inicio={
          <span className="grid size-10 place-items-center rounded-xl bg-primaria-fundo text-primaria">
            <Icone aria-hidden className="size-5" strokeWidth={1.75} />
          </span>
        }
        titulo={titulo}
        detalhe={detalhe}
        fim={
          <>
            <span className="max-sm:hidden">
              <Situacao ativo={ativo} />
            </span>
            <ChevronRight aria-hidden className="size-5 shrink-0 text-texto-fraco" />
          </>
        }
      />
    </button>
  );
}

function AtivoInterruptor({ ativo, aoMudar, texto }: { ativo: boolean; aoMudar: (a: boolean) => void; texto: string }) {
  return (
    <label className="flex items-center justify-between gap-3">
      <span className="flex flex-col">
        <span className="font-medium">Ativo</span>
        <span className="text-sm text-texto-suave">{texto}</span>
      </span>
      <Interruptor rotulo="Ativo" ligado={ativo} aoMudar={aoMudar} />
    </label>
  );
}

// ---------- tipos de ocorrência ----------

export function TelaTiposOcorrencia() {
  const consulta = useQuery(consultaTiposOcorrencia);
  const [novo, setNovo] = useState(false);
  const [aberto, setAberto] = useState<string | null>(null);
  const item = consulta.data?.find((t) => t.id === aberto) ?? null;
  return (
    <div className="flex flex-col gap-6">
      <Cabecalho titulo="Tipos de ocorrência">
        <Botao tamanho="pequeno" onClick={() => setNovo(true)}>
          <Plus aria-hidden className="size-3.5" />
          Novo tipo
        </Botao>
      </Cabecalho>
      {consulta.isError ? (
        <ErroLista erro={consulta.error} />
      ) : (
        <Grupo titulo="Tipos lançados na grade">
          <Lista
            rotulo="Tipos de ocorrência"
            itens={consulta.data}
            carregando={consulta.isPending}
            chave={(t) => t.id}
            textoBusca={(t) => `${t.nome} ${t.atalho ?? ""} ${ROTULO_EFEITO[t.efeito]}`}
            filtros={ATIVOS<TipoOcorrencia>()}
            vazio={<p>Nenhum tipo ainda.</p>}
          >
            {(t) => (
              <Linha
                aoAbrir={() => setAberto(t.id)}
                rotulo={`Editar ${t.nome}`}
                Icone={Tags}
                titulo={
                  <span className="flex items-center gap-2">
                    {t.nome}
                    {t.atalho && <kbd className="rounded-md bg-texto/8 px-1.5 font-mono text-xs text-texto-suave uppercase">{t.atalho}</kbd>}
                  </span>
                }
                detalhe={`${ROTULO_EFEITO[t.efeito]} · ${ROTULO_CLASSE[t.classe_sensibilidade]} · ${usos(t.em_uso)}`}
                ativo={t.ativo}
              />
            )}
          </Lista>
        </Grupo>
      )}
      <Dialogo aberto={novo} aoFechar={() => setNovo(false)} titulo="Novo tipo de ocorrência" className="md:w-lg">
        {novo && <FormTipo aoFechar={() => setNovo(false)} />}
      </Dialogo>
      <Dialogo aberto={item !== null} aoFechar={() => setAberto(null)} titulo={item?.nome ?? ""} descricao={item ? usos(item.em_uso) : undefined} className="md:w-lg">
        {item && <FormTipo item={item} aoFechar={() => setAberto(null)} />}
      </Dialogo>
    </div>
  );
}

function FormTipo({ item, aoFechar }: { item?: TipoOcorrencia; aoFechar: () => void }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const [nome, setNome] = useState(item?.nome ?? "");
  const [atalho, setAtalho] = useState(item?.atalho ?? "");
  const [efeito, setEfeito] = useState<EfeitoOcorrencia>(item?.efeito ?? "anotacao");
  const [classe, setClasse] = useState<ClasseSensibilidade>(item?.classe_sensibilidade ?? "geral");
  const [erros, setErros] = useState<{ nome?: string; geral?: string }>({});
  const [salvando, setSalvando] = useState(false);
  const travado = !!item && item.em_uso > 0;
  const recarregar = () => void qc.invalidateQueries({ queryKey: chavesFicha.tiposOcorrencia });

  async function enviar() {
    if (!nome.trim()) return setErros({ nome: "Informe o nome." });
    setErros({});
    setSalvando(true);
    try {
      const a = atalho.trim().toUpperCase();
      if (item)
        await alterarTipoOcorrencia(item.id, {
          nome: nome.trim(),
          atalho: a, // texto vazio apaga
          classe_sensibilidade: classe,
          ...(!travado && efeito !== item.efeito ? { efeito } : {}),
        });
      else await criarTipoOcorrencia({ nome: nome.trim(), atalho: a || null, efeito, classe_sensibilidade: classe });
      recarregar();
      aoFechar();
      avisar(item ? "Tipo salvo." : "Tipo criado.");
    } catch (e) {
      setErros({ geral: mensagemDeErro(e) ?? "Não foi possível salvar." });
    } finally {
      setSalvando(false);
    }
  }

  async function mudarAtivo(ativo: boolean) {
    if (!item) return;
    try {
      await alterarTipoOcorrencia(item.id, { ativo });
      recarregar();
      avisar(ativo ? "Tipo reativado." : "Tipo desativado: some da grade, o que já foi lançado continua.");
    } catch (e) {
      setErros({ geral: mensagemDeErro(e) ?? undefined });
    }
  }

  return (
    <div className="flex flex-col gap-5">
      <form
        noValidate
        onSubmit={(e) => {
          e.preventDefault();
          void enviar();
        }}
        className="flex flex-col gap-4"
      >
        <Campo rotulo="Nome" autoComplete="off" data-autofocus value={nome} erro={erros.nome} onChange={(e) => setNome(e.target.value)} />
        <Campo
          rotulo="Atalho (opcional)"
          autoComplete="off"
          value={atalho}
          onChange={(e) => setAtalho(e.target.value.slice(0, 3))}
          className="font-mono uppercase"
        />
        <Rotulado rotulo="Efeito no fechamento">
          {travado ? (
            <p className="flex items-start gap-2 rounded-xl bg-texto/6 px-3.5 py-2.5 text-sm">
              <Lock aria-hidden className="mt-0.5 size-4 shrink-0 text-texto-suave" />
              <span>
                <strong className="font-semibold">{ROTULO_EFEITO[item.efeito]}</strong>. Travado: já usado em {usos(item.em_uso)}. Para outro efeito, crie
                um tipo novo e desative este.
              </span>
            </p>
          ) : (
            <Seletor
              rotulo="Efeito no fechamento"
              opcoes={(Object.keys(ROTULO_EFEITO) as EfeitoOcorrencia[]).map((e) => ({ valor: e, rotulo: ROTULO_EFEITO[e] }))}
              valor={efeito}
              aoMudar={setEfeito}
            />
          )}
        </Rotulado>
        <Rotulado rotulo="Quem vê">
          <Seletor
            rotulo="Quem vê"
            opcoes={(Object.keys(ROTULO_CLASSE) as ClasseSensibilidade[]).map((c) => ({ valor: c, rotulo: ROTULO_CLASSE[c] }))}
            valor={classe}
            aoMudar={setClasse}
          />
        </Rotulado>
        {erros.geral && <Aviso tom="perigo">{erros.geral}</Aviso>}
        <div className="flex justify-end gap-2">
          {!item && (
            <Botao variante="fantasma" onClick={aoFechar}>
              Cancelar
            </Botao>
          )}
          <Botao type="submit" variante={item ? "secundaria" : "primaria"} carregando={salvando}>
            {item ? "Salvar" : "Criar"}
          </Botao>
        </div>
      </form>
      {item && <AtivoInterruptor ativo={item.ativo} aoMudar={(a) => void mudarAtivo(a)} texto="Desativado, some da grade; o que já foi lançado continua." />}
    </div>
  );
}

// ---------- fornecedores ----------

export function TelaFornecedores() {
  const consulta = useQuery(consultaFornecedores);
  const [novo, setNovo] = useState(false);
  const [aberto, setAberto] = useState<string | null>(null);
  const item = consulta.data?.find((f) => f.id === aberto) ?? null;
  return (
    <div className="flex flex-col gap-6">
      <Cabecalho titulo="Fornecedores">
        <Botao tamanho="pequeno" onClick={() => setNovo(true)}>
          <Plus aria-hidden className="size-3.5" />
          Novo fornecedor
        </Botao>
      </Cabecalho>
      {consulta.isError ? (
        <ErroLista erro={consulta.error} />
      ) : (
        <Grupo titulo="Empresas do extra terceirizado">
          <Lista
            rotulo="Fornecedores"
            itens={consulta.data}
            carregando={consulta.isPending}
            chave={(f) => f.id}
            textoBusca={(f) => `${f.nome} ${f.documento ?? ""} ${f.contato ?? ""}`}
            filtros={ATIVOS<Fornecedor>()}
            vazio={<p>Nenhum fornecedor ainda. Comece por “Novo fornecedor”.</p>}
          >
            {(f) => (
              <Linha
                aoAbrir={() => setAberto(f.id)}
                rotulo={`Editar ${f.nome}`}
                Icone={Handshake}
                titulo={f.nome}
                detalhe={[f.contato, usos(f.em_uso)].filter(Boolean).join(" · ")}
                ativo={f.ativo}
              />
            )}
          </Lista>
        </Grupo>
      )}
      <Dialogo aberto={novo} aoFechar={() => setNovo(false)} titulo="Novo fornecedor" className="md:w-lg">
        {novo && <FormFornecedor aoFechar={() => setNovo(false)} />}
      </Dialogo>
      <Dialogo aberto={item !== null} aoFechar={() => setAberto(null)} titulo={item?.nome ?? ""} descricao={item ? usos(item.em_uso) : undefined} className="md:w-lg">
        {item && <FormFornecedor item={item} aoFechar={() => setAberto(null)} />}
      </Dialogo>
    </div>
  );
}

function FormFornecedor({ item, aoFechar }: { item?: Fornecedor; aoFechar: () => void }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const [nome, setNome] = useState(item?.nome ?? "");
  const [documento, setDocumento] = useState(item?.documento ?? "");
  const [contato, setContato] = useState(item?.contato ?? "");
  const [erros, setErros] = useState<{ nome?: string; geral?: string }>({});
  const [salvando, setSalvando] = useState(false);
  const recarregar = () => void qc.invalidateQueries({ queryKey: chavesOcorrencias.fornecedores });

  async function enviar() {
    if (!nome.trim()) return setErros({ nome: "Informe o nome." });
    setErros({});
    setSalvando(true);
    try {
      const d = { nome: nome.trim(), documento: documento.trim() || null, contato: contato.trim() || null };
      if (item) await alterarFornecedor(item.id, { ...d, versao: item.versao });
      else await criarFornecedor(d);
      recarregar();
      aoFechar();
      avisar(item ? "Fornecedor salvo." : "Fornecedor criado.");
    } catch (e) {
      setErros({ geral: mensagemDeErro(e) ?? "Não foi possível salvar." });
    } finally {
      setSalvando(false);
    }
  }

  async function mudarAtivo(ativo: boolean) {
    if (!item) return;
    try {
      await alterarFornecedor(item.id, { ativo, versao: item.versao });
      recarregar();
      avisar(ativo ? "Fornecedor reativado." : "Fornecedor desativado.");
    } catch (e) {
      setErros({ geral: mensagemDeErro(e) ?? undefined });
    }
  }

  return (
    <div className="flex flex-col gap-5">
      <form
        noValidate
        onSubmit={(e) => {
          e.preventDefault();
          void enviar();
        }}
        className="flex flex-col gap-4"
      >
        <Campo rotulo="Nome" autoComplete="off" data-autofocus value={nome} erro={erros.nome} onChange={(e) => setNome(e.target.value)} />
        <Campo rotulo="CNPJ (opcional)" autoComplete="off" inputMode="numeric" value={documento} onChange={(e) => setDocumento(e.target.value)} className="font-mono" />
        <Campo rotulo="Contato (opcional)" autoComplete="off" value={contato} onChange={(e) => setContato(e.target.value)} />
        {erros.geral && <Aviso tom="perigo">{erros.geral}</Aviso>}
        <div className="flex justify-end gap-2">
          {!item && (
            <Botao variante="fantasma" onClick={aoFechar}>
              Cancelar
            </Botao>
          )}
          <Botao type="submit" variante={item ? "secundaria" : "primaria"} carregando={salvando}>
            {item ? "Salvar" : "Criar"}
          </Botao>
        </div>
      </form>
      {item && <AtivoInterruptor ativo={item.ativo} aoMudar={(a) => void mudarAtivo(a)} texto="Desativado, some da escolha do extra; os lançados continuam." />}
    </div>
  );
}

// ---------- valores de extra ----------

/** Título da linha: o nome do tipo de extra, como na grade (o `rotulo` do servidor é para frases). */
function tituloParametro(p: Parametro): string {
  const m = MODALIDADES.find((x) => PARAMETRO_DA_MODALIDADE[x.valor] === p.chave);
  return m?.rotulo ?? `${p.rotulo[0]?.toUpperCase() ?? ""}${p.rotulo.slice(1)}`;
}
const formatarValor = (p: Parametro, v: number) =>
  p.unidade === "percentual"
    ? formatarPercentual(v)
    : p.unidade === "numero"
      ? v.toLocaleString("pt-BR")
      : p.unidade === "opcao"
        ? (p.opcoes.find((o) => o.valor === v)?.rotulo ?? String(v))
        : formatarReais(v);
/** Número inteiro positivo ("220", "12"). */
const lerNumero = (t: string) => (/^\s*\d+\s*$/.test(t) && Number(t) > 0 ? Number(t) : null);

const CHAVES_EXTRA = new Set<string>(Object.values(PARAMETRO_DA_MODALIDADE));
/** D36: a regra do extra no contracheque (adicional, divisor e horas do plantão). */
const CHAVES_CONTRACHEQUE = new Set<string>(["extra_holerite_adicional", "extra_holerite_divisor", "extra_holerite_horas"]);

/** Configurações › Valores (F3, fatia 1): benefícios (VA, VT, adiantamento, marmita) e extras (D31), com histórico. */
export function TelaValores() {
  const consulta = useQuery(consultaParametros);
  const { data: eu } = useQuery(consultaEu);
  // Só a Direção altera (o servidor confere); a interface segue a capacidade, nunca o papel.
  const podeAlterar = eu?.capacidades.administrar_plataforma === true;
  const [alterando, setAlterando] = useState<Parametro | null>(null);
  // Aposentado (ex.: o percentual do contracheque, trocado pela regra da D36) fica no banco como histórico, fora da tela.
  const parametros = consulta.data?.filter((p) => !p.aposentado);
  const grupos = [
    { titulo: "Benefícios", itens: parametros?.filter((p) => !CHAVES_EXTRA.has(p.chave) && !CHAVES_CONTRACHEQUE.has(p.chave)) },
    { titulo: "Extras", itens: parametros?.filter((p) => CHAVES_EXTRA.has(p.chave)) },
    { titulo: "Extra em holerite", itens: parametros?.filter((p) => CHAVES_CONTRACHEQUE.has(p.chave)) },
  ];
  return (
    <div className="flex flex-col gap-6">
      <Cabecalho titulo="Valores" />
      {consulta.isError ? (
        <ErroLista erro={consulta.error} />
      ) : (
        grupos
          .filter((g) => consulta.isPending || (g.itens?.length ?? 0) > 0)
          .map((g) => (
            <Grupo key={g.titulo} titulo={g.titulo}>
              <ul aria-label={g.titulo} className="flex flex-col divide-y divide-texto/6">
                {consulta.isPending && <li className="esqueleto m-2 h-12 rounded-xl" />}
                {g.itens?.map((p) => (
                  <LinhaValor key={p.chave} p={p} podeAlterar={podeAlterar} aoAlterar={() => setAlterando(p)} />
                ))}
              </ul>
            </Grupo>
          ))
      )}
      <Dialogo aberto={alterando !== null} aoFechar={() => setAlterando(null)} titulo={alterando ? tituloParametro(alterando) : ""} className="md:w-lg">
        {alterando && <FormValor p={alterando} aoFechar={() => setAlterando(null)} />}
      </Dialogo>
    </div>
  );
}

function LinhaValor({ p, podeAlterar, aoAlterar }: { p: Parametro; podeAlterar: boolean; aoAlterar: () => void }) {
  const [historico, setHistorico] = useState(false);
  const linhas = [...p.historico].sort((a, b) => b.inicio.localeCompare(a.inicio));
  return (
    <li className="flex flex-col gap-2 px-3 py-3">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <span className="flex items-center gap-3">
          <span className="grid size-10 place-items-center rounded-xl bg-primaria-fundo text-primaria">
            <Coins aria-hidden className="size-5" strokeWidth={1.75} />
          </span>
          <span className="flex flex-col">
            <span className="font-medium">{tituloParametro(p)}</span>
            <span className="text-sm text-texto-suave tabular-nums">
              {p.vigente ? (
                <>
                  <span className="font-medium text-texto">{formatarValor(p, p.vigente.valor)}</span> desde {formatarData(p.vigente.inicio)}
                </>
              ) : (
                "Sem valor"
              )}
            </span>
          </span>
        </span>
        <span className="flex items-center gap-1">
          {linhas.length > 0 && (
            <Botao tamanho="pequeno" variante="fantasma" aria-expanded={historico} onClick={() => setHistorico((h) => !h)}>
              <History aria-hidden className="size-4" />
              Histórico
            </Botao>
          )}
          {podeAlterar && (
            <Botao tamanho="pequeno" variante="secundaria" onClick={aoAlterar}>
              Novo valor
            </Botao>
          )}
        </span>
      </div>
      {historico && (
        <ol aria-label={`Histórico de ${tituloParametro(p)}`} className="ml-13 flex flex-col gap-1 text-sm">
          {linhas.map((l) => (
            <li key={l.id} className="flex flex-wrap gap-x-2 text-texto-suave tabular-nums">
              <span className="font-medium text-texto">{formatarValor(p, l.valor)}</span>
              <span>
                {formatarData(l.inicio)}
                {l.fim ? ` a ${formatarData(l.fim)}` : " em diante"}
              </span>
              {l.motivo && <span>· {l.motivo}</span>}
            </li>
          ))}
        </ol>
      )}
    </li>
  );
}

/** "A partir de 01/01/2027, 24 vínculos." — a contagem do servidor para a data escolhida. */
function PreviaImpacto({ chave, em }: { chave: ChaveParametro; em: DataIso }) {
  const q = useQuery(consultaImpacto(chave, em));
  if (!q.data) return null;
  const n = q.data.vinculos;
  return (
    <p role="status" className="text-sm text-texto-suave tabular-nums">
      {n === 0 ? "Nenhum vínculo afetado." : n === 1 ? "1 vínculo afetado." : `${n} vínculos afetados.`}
    </p>
  );
}

function FormValor({ p, aoFechar }: { p: Parametro; aoFechar: () => void }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const percentual = p.unidade === "percentual";
  const numero = p.unidade === "numero";
  const opcao = p.unidade === "opcao";
  const [escolha, setEscolha] = useState(p.vigente ? String(p.vigente.valor) : "");
  const [texto, setTexto] = useState("");
  const [aPartir, setAPartir] = useState<DataIso | null>(hoje());
  const [motivo, setMotivo] = useState("");
  const [erros, setErros] = useState<{ valor?: string; data?: string; geral?: string }>({});
  const [salvando, setSalvando] = useState(false);

  async function enviar() {
    const valor = opcao ? (escolha ? Number(escolha) : null) : percentual ? lerPercentual(texto) : numero ? lerNumero(texto) : lerReais(texto);
    const e: typeof erros = {};
    if (valor == null)
      e.valor = opcao ? "Escolha uma opção." : percentual ? "Percentual não reconhecido." : numero ? "Informe um número inteiro." : "Valor não reconhecido.";
    if (!aPartir) e.data = "Informe a data.";
    setErros(e);
    if (Object.keys(e).length || valor == null || !aPartir) return;
    setSalvando(true);
    try {
      await alterarParametro(p.chave, { valor, a_partir_de: aPartir, motivo: motivo.trim() || null });
      void qc.invalidateQueries({ queryKey: chavesOcorrencias.parametros });
      void qc.invalidateQueries({ queryKey: chavesPagamentos.todos });
      aoFechar();
      avisar(`${tituloParametro(p)}: ${formatarValor(p, valor)} a partir de ${formatarData(aPartir)}.`);
    } catch (x) {
      setErros({ geral: mensagemDeErro(x) ?? "Não foi possível salvar." });
    } finally {
      setSalvando(false);
    }
  }

  return (
    <form
      noValidate
      onSubmit={(e) => {
        e.preventDefault();
        void enviar();
      }}
      className="flex flex-col gap-4"
    >
      {opcao ? (
        <div className="flex flex-col gap-1.5">
          <Segmentos
            rotulo={tituloParametro(p)}
            opcoes={p.opcoes.map((o) => ({ valor: String(o.valor), rotulo: o.rotulo }))}
            valor={escolha}
            aoMudar={setEscolha}
            className="w-full"
          />
          {erros.valor && <p className="text-sm text-perigo">{erros.valor}</p>}
        </div>
      ) : (
      <Campo
        rotulo={percentual ? "Percentual" : numero ? "Número" : "Valor"}
        inputMode={numero ? "numeric" : "decimal"}
        autoComplete="off"
        data-autofocus
        value={texto}
        erro={erros.valor}
        onChange={(e) => setTexto(e.target.value)}
      />
      )}
      <CampoData rotulo="A partir de" valor={aPartir} aoMudar={setAPartir} erro={erros.data ?? null} />
      {aPartir && <PreviaImpacto chave={p.chave} em={aPartir} />}
      <Campo rotulo="Motivo (opcional)" autoComplete="off" value={motivo} onChange={(e) => setMotivo(e.target.value)} />
      {erros.geral && <Aviso tom="perigo">{erros.geral}</Aviso>}
      <div className="flex justify-end gap-2">
        <Botao variante="fantasma" onClick={aoFechar}>
          Cancelar
        </Botao>
        <Botao type="submit" carregando={salvando}>
          Salvar
        </Botao>
      </div>
    </form>
  );
}
