// Grade de ocorrências (ZERIS-FRONTEND §4, F2 fatia 1). Padrão ARIA `grid`: a linha de entrada fica sempre vazia no fim,
// com foco ao abrir e sem modal. Tab/Enter avançam, Ctrl+Enter grava e abre a próxima, ↑/↓ mudam de linha, Esc cancela.
// Na linha gravada: Enter edita, Delete exclui (com Desfazer), ←/→ andam entre as células.
// O ✓ só aparece depois da resposta do servidor; falha mostra ⚠ com o motivo e "Tentar de novo". Sem valores de VA/VT/folha.
import { keepPreviousData, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  ArrowLeftRight,
  CalendarCheck,
  CircleAlert,
  CircleCheck,
  CornerDownLeft,
  Link2,
  LoaderCircle,
  Paperclip,
  RotateCcw,
  TriangleAlert,
  UserPlus,
  X,
} from "lucide-react";
import { type KeyboardEvent, type ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { consultaTiposOcorrencia, enviarArquivo } from "@/api/ficha";
import {
  alterarOcorrencia,
  anexarOcorrencia,
  type AvisoOcorrencia,
  COBRIVEIS,
  consultaFornecedores,
  consultaGrade,
  consultaParametros,
  consultaSugestoes,
  criarOcorrencia,
  type DadosOcorrencia,
  desfazerOcorrencia,
  ehExtra,
  excluirOcorrenciaGrade,
  type FiltroGrade,
  type LinhaGrade,
  type ModalidadeExtra,
  MODALIDADES,
  type NovoExterno,
  PARAMETRO_DA_MODALIDADE,
  type Parametro,
  type PessoaSugerida,
  previaOcorrencia,
  type SituacaoPagamento,
  type TipoOcorrencia,
} from "@/api/ocorrencias";
import { formatarReais, lerReais } from "@/componentes/pessoas/edicao";
import { useAvisar } from "@/componentes/ui/avisos";
import { Balao } from "@/componentes/ui/balao";
import { AreaArquivo } from "@/componentes/ui/arquivo";
import { Botao } from "@/componentes/ui/botao";
import { CampoData } from "@/componentes/ui/data";
import { Dica } from "@/componentes/ui/dica";
import { Segmentos } from "@/componentes/ui/segmentos";
import { Seletor } from "@/componentes/ui/seletor";
import { normalizarBusca } from "@/componentes/ui/seletor";
import { type DataIso, hoje, somarDias } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { cn } from "@/lib/utils";
import { TIPOS_CAPTURA } from "@/telas/Capturar";
import { Combo, type ControleCombo, type OpcaoCombo } from "@/telas/ocorrencias/Combo";
import { ddmm, diaSemanaCurto, formatarPercentual, lerAte, lerDataLinha, lerPercentual, resumoDias, rotuloCompetencia, textoImpacto } from "@/telas/ocorrencias/entrada";

const COLUNAS = ["Data", "Pessoa", "Tipo", "Até / qtd", "Cobre", "Anexos", "Impacto"] as const;
const NCOL = COLUNAS.length + 1;

const TEXTO_AVISO: Record<AvisoOcorrencia, string> = {
  sem_escala: "Sem escala no período: marque os dias.",
  cobre_outra_data: "O extra cobre uma ausência de outra data.",
  duplicata_provavel: "Já existe uma ocorrência parecida.",
  periodo_aberto: "Sem data de volta: os dias contam quando o fim for informado.",
  fora_da_escala: "O período cai só em folga: a ausência não tira ninguém do plantão.",
};

// --- rascunho da linha -----------------------------------------------------------------------------------------------

type PessoaEscolhida = { tipo: "casa"; s: PessoaSugerida } | { tipo: "novo"; nome: string; telefone: string; pix: string };
type ExtraRascunho = { modalidade: ModalidadeExtra; valorTexto: string; motivo: string; fornecedorId: string | null; pagamento: SituacaoPagamento; pagoEm: DataIso | null };
type Rascunho = {
  dataTexto: string;
  pessoaTexto: string;
  pessoa: PessoaEscolhida | null;
  tipoTexto: string;
  tipoId: string | null;
  ateTexto: string;
  dias: string[] | null;
  cobreTexto: string;
  cobreId: string | null;
  extra: ExtraRascunho | null;
  observacao: string;
};
type Contexto = { competencia: string; hoje: DataIso; anterior: DataIso | null; tipos: TipoOcorrencia[]; parametros: Parametro[] };

const vazio = (dataTexto = "", fixa: PessoaSugerida | null = null): Rascunho => ({
  dataTexto,
  pessoaTexto: fixa?.nome ?? "",
  pessoa: fixa ? { tipo: "casa", s: fixa } : null,
  tipoTexto: "",
  tipoId: null,
  ateTexto: "",
  dias: null,
  cobreTexto: "",
  cobreId: null,
  extra: null,
  observacao: "",
});

/** Padrão do parâmetro vigente na data (centavos ou base 1/10000). */
function padraoEm(parametros: Parametro[], m: ModalidadeExtra, d: DataIso | null): number | null {
  const p = parametros.find((x) => x.chave === PARAMETRO_DA_MODALIDADE[m]);
  if (!p) return null;
  const dia = d ?? hoje();
  // Antes da primeira vigência não há padrão (o servidor pede o valor), mesmo que haja um vigente hoje.
  const linhas = p.historico.length ? p.historico : p.vigente ? [p.vigente] : [];
  return linhas.find((l) => l.inicio <= dia && (l.fim == null || dia < l.fim))?.valor ?? null;
}
const textoValor = (m: ModalidadeExtra, v: number | null) => (v == null ? "" : m === "interno_holerite" ? formatarPercentual(v) : formatarReais(v));
const lerValor = (m: ModalidadeExtra, t: string) => (m === "interno_holerite" ? lerPercentual(t) : lerReais(t));

function extraPadrao(m: ModalidadeExtra, ctx: Contexto, data: DataIso | null): ExtraRascunho {
  return { modalidade: m, valorTexto: textoValor(m, padraoEm(ctx.parametros, m, data)), motivo: "", fornecedorId: null, pagamento: "a_pagar", pagoEm: null };
}
function modalidadeSugerida(p: PessoaEscolhida | null): ModalidadeExtra {
  if (p?.tipo === "novo") return "externo_emergencia";
  if (p?.tipo === "casa" && p.s.tipo_vinculo === "externo_extra") return "externo_conhecido";
  return "interno_por_fora";
}

type Erros = Partial<Record<"data" | "pessoa" | "tipo" | "ate" | "extra" | "motivo" | "fornecedor" | "pago" | "externo", string>>;

/** Rascunho → dados do contrato, ou os erros de cada campo. */
function montar(r: Rascunho, ctx: Contexto): { dados: DadosOcorrencia | null; externo: NovoExterno | null; erros: Erros; inicio: DataIso | null } {
  const erros: Erros = {};
  const inicio = lerDataLinha(r.dataTexto, ctx);
  if (!inicio) erros.data = r.dataTexto.trim() ? "Data não reconhecida." : "Informe a data.";
  const tipo = ctx.tipos.find((t) => t.id === r.tipoId);
  if (!tipo) erros.tipo = "Escolha o tipo.";
  const extra = ehExtra(tipo?.efeito) ? r.extra : null;
  if (!r.pessoa && extra?.modalidade !== "terceirizado") erros.pessoa = r.pessoaTexto.trim() ? "Escolha a pessoa na lista." : "Informe a pessoa.";
  const ate = inicio ? lerAte(r.ateTexto, inicio) : "mesmo_dia";
  if (ate === null) erros.ate = "Data final não reconhecida (ou antes do início).";
  let externo: NovoExterno | null = null;
  if (r.pessoa?.tipo === "novo") {
    // O servidor exige telefone e chave PIX do externo (é por onde o extra é pago).
    if (!r.pessoa.nome.trim() || !r.pessoa.telefone.trim() || !r.pessoa.pix.trim()) erros.externo = "Informe nome, telefone e chave PIX da pessoa externa.";
    externo = { nome: r.pessoa.nome.trim(), telefone: r.pessoa.telefone.trim(), pix_chave: r.pessoa.pix.trim() };
  }
  let dadosExtra: DadosOcorrencia["extra"] = null;
  if (tipo && ehExtra(tipo.efeito)) {
    if (!extra) erros.extra = "Escolha o tipo de extra.";
    else {
      const m = extra.modalidade;
      const padrao = padraoEm(ctx.parametros, m, inicio);
      const informado = extra.valorTexto.trim() ? lerValor(m, extra.valorTexto) : padrao;
      if (informado == null)
        erros.extra = extra.valorTexto.trim()
          ? m === "interno_holerite"
            ? "Percentual não reconhecido."
            : "Valor não reconhecido."
          : "Não há valor padrão nesta data: informe o valor.";
      // Motivo só quando há padrão e o valor é outro; sem padrão (antes da vigência), o valor vai sem motivo.
      const diferente = informado != null && padrao != null && informado !== padrao;
      const enviar = informado != null && (diferente || padrao == null);
      if (diferente && !extra.motivo.trim()) erros.motivo = "O valor é diferente do padrão: informe o motivo.";
      if (m === "terceirizado" && !extra.fornecedorId) erros.fornecedor = "Escolha a empresa.";
      if (m !== "interno_holerite" && extra.pagamento === "pago" && !extra.pagoEm) erros.pago = "Informe o dia do PIX.";
      if (r.pessoa?.tipo === "novo" && !MODALIDADES.find((x) => x.valor === m)!.externo) erros.extra = "Pessoa nova de fora só faz extra externo.";
      dadosExtra = {
        modalidade: m,
        ...(enviar && m === "interno_holerite" ? { percentual: informado } : {}),
        ...(enviar && m !== "interno_holerite" ? { valor_centavos: informado } : {}),
        ...(diferente ? { valor_motivo: extra.motivo.trim() } : {}),
        ...(m === "terceirizado" ? { fornecedor_id: extra.fornecedorId } : {}),
        ...(m !== "interno_holerite" ? { pagamento: extra.pagamento, pago_em: extra.pagamento === "pago" ? extra.pagoEm : null } : {}),
      };
    }
  }
  if (Object.keys(erros).length || !inicio || !tipo) return { dados: null, externo, erros, inicio };
  return {
    dados: {
      pessoa_id: r.pessoa?.tipo === "casa" ? r.pessoa.s.pessoa_id : null,
      tipo_id: tipo.id,
      inicio,
      fim: ate === "mesmo_dia" ? null : ate,
      observacao: r.observacao.trim() || null,
      dias: r.dias,
      cobre_ocorrencia_id: dadosExtra ? r.cobreId : null,
      extra: dadosExtra,
    },
    externo,
    erros,
    inicio,
  };
}

/** Linha gravada → rascunho para editar. */
function rascunhoDe(l: LinhaGrade): Rascunho {
  const d = l.dados;
  const x = l.extra;
  const m = x?.modalidade;
  const valor = m ? (m === "interno_holerite" ? (x?.percentual ?? null) : (x?.valor_centavos ?? null)) : null;
  return {
    dataTexto: ddmm(l.inicio),
    pessoaTexto: l.pessoa_nome ?? "",
    pessoa: l.pessoa_id
      ? {
          tipo: "casa",
          s: {
            pessoa_id: l.pessoa_id,
            nome: l.pessoa_nome ?? "",
            vinculo_id: l.vinculo_id ?? "",
            tipo_vinculo: m === "externo_conhecido" || m === "externo_emergencia" ? "externo_extra" : "clt",
            equipe_codigo: l.equipe_codigo ?? null,
            escalado: false,
          },
        }
      : null,
    tipoTexto: l.tipo_nome,
    tipoId: l.tipo_id ?? null,
    ateTexto: l.fim && l.fim !== l.inicio ? ddmm(l.fim) : "",
    dias: d?.dias ?? null,
    cobreTexto: l.cobre ? `${l.cobre.tipo_nome} ${ddmm(l.cobre.inicio)}` : "",
    cobreId: l.cobre?.id ?? null,
    extra: m
      ? {
          modalidade: m,
          valorTexto: textoValor(m, valor),
          motivo: x?.valor_motivo ?? "",
          fornecedorId: x?.fornecedor_id ?? null,
          pagamento: x?.pagamento ?? "a_pagar",
          pagoEm: x?.pago_em ?? null,
        }
      : null,
    observacao: l.observacao ?? "",
  };
}

// --- grade -----------------------------------------------------------------------------------------------------------

type Pendente = { chave: string; rascunho: Rascunho; dados: DadosOcorrencia; externo: NovoExterno | null; resumo: string; erro: string | null };

/** `pessoaFixa` (Perfil › Ocorrências): a linha de entrada já vem com a pessoa. */
export function Grade({ filtro, podeEditar, rotulo, pessoaFixa = null }: { filtro: FiltroGrade; podeEditar: boolean; rotulo: string; pessoaFixa?: PessoaSugerida | null }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const pagina = useQuery({ ...consultaGrade(filtro), placeholderData: keepPreviousData });
  const { data: tipos = [] } = useQuery(consultaTiposOcorrencia);
  const { data: parametros = [] } = useQuery({ ...consultaParametros, enabled: podeEditar });
  const [editando, setEditando] = useState<{ id: string; coluna: number } | null>(null);
  const [pendentes, setPendentes] = useState<Pendente[]>([]);
  const [gravadas, setGravadas] = useState<Set<string>>(() => new Set());
  const [dataEntrada, setDataEntrada] = useState("");
  const [entradas, setEntradas] = useState(0);
  const tabela = useRef<HTMLTableElement>(null);
  const linhas = pagina.data?.itens ?? [];
  const hj = hoje();
  const ultimaData = linhas.at(-1)?.inicio ?? null;
  const ctx: Contexto = { competencia: filtro.competencia, hoje: hj, anterior: null, tipos: tipos.filter((t) => t.ativo), parametros };

  const recarregar = () => qc.invalidateQueries({ queryKey: ["ocorrencias", "grade"] });

  async function desfazer(id: string, texto: string) {
    try {
      await desfazerOcorrencia(id);
      setGravadas((g) => new Set([...g].filter((x) => x !== id)));
      void recarregar();
      avisar(texto, "sucesso");
    } catch (e) {
      avisar(mensagemDeErro(e) ?? "Não foi possível desfazer.", "perigo");
    }
  }

  async function gravar(p: Pendente) {
    setPendentes((l) => l.map((x) => (x.chave === p.chave ? { ...x, erro: null } : x)));
    try {
      const r = await criarOcorrencia(p.dados, p.externo, p.chave);
      setGravadas((g) => new Set(g).add(r.id));
      await recarregar();
      setPendentes((l) => l.filter((x) => x.chave !== p.chave));
      avisar("Ocorrência lançada.", "sucesso", { acao: { rotulo: "Desfazer", aoClicar: () => void desfazer(r.id, "Lançamento desfeito.") } });
    } catch (e) {
      setPendentes((l) => l.map((x) => (x.chave === p.chave ? { ...x, erro: mensagemDeErro(e) ?? "Não foi possível gravar." } : x)));
    }
  }

  async function excluir(l: LinhaGrade) {
    try {
      await excluirOcorrenciaGrade(l.id);
      void recarregar();
      avisar(`${l.tipo_nome} de ${l.pessoa_nome ?? "terceirizado"} excluída.`, "sucesso", {
        acao: { rotulo: "Desfazer", aoClicar: () => void desfazer(l.id, "Exclusão desfeita.") },
      });
    } catch (e) {
      avisar(mensagemDeErro(e) ?? "Não foi possível excluir.", "perigo");
    }
  }

  /** ↑/↓ entre linhas e ←/→ nas linhas gravadas, pela posição (data-linha, data-coluna). */
  function navegar(e: KeyboardEvent<HTMLTableElement>) {
    if (e.defaultPrevented || e.altKey || e.ctrlKey || e.metaKey) return;
    const alvo = e.target as HTMLElement;
    const tr = alvo.closest<HTMLElement>("tr[data-linha]");
    const td = alvo.closest<HTMLElement>("[data-coluna]");
    if (!tr || !td) return;
    const i = Number(tr.dataset.linha);
    const c = Number(td.dataset.coluna);
    let destino: { i: number; c: number } | null = null;
    if (e.key === "ArrowDown") destino = { i: i + 1, c };
    else if (e.key === "ArrowUp") destino = { i: i - 1, c };
    else if (alvo.tagName === "TD" && e.key === "ArrowRight") destino = { i, c: Math.min(NCOL - 1, c + 1) };
    else if (alvo.tagName === "TD" && e.key === "ArrowLeft") destino = { i, c: Math.max(0, c - 1) };
    else if (alvo.tagName === "TD" && e.key === "Home") destino = { i, c: 0 };
    else if (alvo.tagName === "TD" && e.key === "End") destino = { i, c: NCOL - 1 };
    if (!destino) return;
    const linha = tabela.current?.querySelector<HTMLElement>(`tr[data-linha="${destino.i}"]`);
    if (!linha) return;
    e.preventDefault();
    focarCelula(linha, destino.c);
  }

  const total = linhas.length + pendentes.length;
  return (
    <div className="overflow-x-auto rounded-3xl bg-superficie p-2 shadow-suave">
      <table
        ref={tabela}
        role="grid"
        aria-label={rotulo}
        aria-busy={pagina.isFetching || undefined}
        aria-rowcount={total + (podeEditar ? 2 : 1)}
        onKeyDown={navegar}
        className="w-full min-w-216 border-separate border-spacing-0 text-sm"
      >
        <thead>
          <tr className="text-left text-xs font-semibold tracking-wide text-texto-fraco uppercase">
            {COLUNAS.map((c) => (
              <th key={c} scope="col" className={cn("px-2 py-2 font-semibold", c === "Anexos" && "w-12")}>
                {c === "Anexos" ? (
                  <>
                    <Paperclip aria-hidden className="size-3.5" />
                    <span className="sr-only">Anexos</span>
                  </>
                ) : (
                  c
                )}
              </th>
            ))}
            <th scope="col" className="w-24 px-2 py-2">
              <span className="sr-only">Situação da linha</span>
            </th>
          </tr>
        </thead>
        <tbody>
          {pagina.isPending && (
            <tr>
              <td colSpan={NCOL} className="px-2 py-6">
                <span className="esqueleto block h-6 w-full rounded-lg" />
              </td>
            </tr>
          )}
          {pagina.isError && (
            <tr>
              <td colSpan={NCOL} className="px-3 py-4 text-perigo">
                {mensagemDeErro(pagina.error)}
              </td>
            </tr>
          )}
          {linhas.map((l, i) =>
            editando?.id === l.id ? (
              <LinhaEdicao
                key={l.id}
                indice={i}
                linha={l}
                inicial={rascunhoDe(l)}
                ctx={{ ...ctx, anterior: linhas[i - 1]?.inicio ?? null }}
                linhasDoMes={linhas}
                focoInicial={editando.coluna}
                aoCancelar={() => {
                  setEditando(null);
                  requestAnimationFrame(() => focarLinha(tabela.current, i, editando.coluna));
                }}
                aoGravar={async (dados) => {
                  await alterarOcorrencia(l.id, { ...dados, versao: l.versao, anterior: (l.dados ?? null) as DadosOcorrencia["anterior"] });
                  setEditando(null);
                  setGravadas((g) => new Set(g).add(l.id));
                  await recarregar();
                  avisar("Ocorrência alterada.", "sucesso", { acao: { rotulo: "Desfazer", aoClicar: () => void desfazer(l.id, "Alteração desfeita.") } });
                  requestAnimationFrame(() => focarLinha(tabela.current, i, 0));
                }}
              />
            ) : (
              <LinhaLida
                key={l.id}
                indice={i}
                linha={l}
                gravada={gravadas.has(l.id)}
                podeEditar={podeEditar}
                aoEditar={(coluna) => setEditando({ id: l.id, coluna })}
                aoExcluir={() => void excluir(l)}
              />
            ),
          )}
          {pendentes.map((p, k) => (
            <LinhaPendente
              key={p.chave}
              indice={linhas.length + k}
              p={p}
              aoTentar={() => void gravar(p)}
              aoDescartar={() => setPendentes((l) => l.filter((x) => x.chave !== p.chave))}
            />
          ))}
          {!pagina.isPending && linhas.length === 0 && pendentes.length === 0 && (
            <tr>
              <td colSpan={NCOL} className="px-3 py-4 text-texto-suave">
                Nenhuma ocorrência em {rotuloCompetencia(filtro.competencia)}
                {podeEditar ? ". Lance a primeira na linha abaixo." : "."}
              </td>
            </tr>
          )}
          {podeEditar && (
            <LinhaEdicao
              key={`entrada-${entradas}`}
              entrada
              indice={total}
              inicial={vazio(dataEntrada, pessoaFixa)}
              ctx={{ ...ctx, anterior: pendentes.at(-1)?.dados.inicio ?? ultimaData }}
              linhasDoMes={linhas}
              focoInicial={dataEntrada ? (pessoaFixa ? 2 : 1) : 0}
              aoCancelar={() => undefined}
              aoGravar={async (dados, externo, r) => {
                // A data fica na linha seguinte (ZERIS-FRONTEND §4).
                const p: Pendente = { chave: crypto.randomUUID(), rascunho: r, dados, externo, resumo: r.pessoaTexto || "Terceirizado", erro: null };
                setPendentes((l) => [...l, p]);
                setDataEntrada(ddmm(dados.inicio));
                setEntradas((n) => n + 1);
                void gravar(p);
              }}
            />
          )}
        </tbody>
      </table>
      {podeEditar && (
        <p className="px-2 pt-2 pb-1 text-xs text-texto-fraco">
          <kbd className="font-mono">Tab</kbd>/<kbd className="font-mono">Enter</kbd> avançam · <kbd className="font-mono">Ctrl+Enter</kbd> lança e abre a próxima ·{" "}
          <kbd className="font-mono">↑↓</kbd> mudam de linha · <kbd className="font-mono">Esc</kbd> cancela · na linha lançada, <kbd className="font-mono">Enter</kbd> edita e{" "}
          <kbd className="font-mono">Delete</kbd> exclui
        </p>
      )}
    </div>
  );
}

function focarCelula(linha: HTMLElement, coluna: number) {
  const td = linha.querySelector<HTMLElement>(`[data-coluna="${coluna}"]`) ?? linha.querySelector<HTMLElement>("[data-coluna]");
  const campo = td?.matches("[data-campo]") ? td : td?.querySelector<HTMLElement>("[data-campo]:not([disabled])");
  (campo ?? td)?.focus();
  if (campo instanceof HTMLInputElement) campo.select();
}
function focarLinha(tabela: HTMLTableElement | null, i: number, coluna: number) {
  const linha = tabela?.querySelector<HTMLElement>(`tr[data-linha="${i}"]`);
  if (linha) focarCelula(linha, coluna);
}

// --- linha gravada ---------------------------------------------------------------------------------------------------

function Celula({ coluna, children, className }: { coluna: number; children?: ReactNode; className?: string }) {
  return (
    <td
      role="gridcell"
      data-coluna={coluna}
      tabIndex={-1}
      className={cn("border-t border-texto/6 px-2 py-2 align-top outline-none focus:bg-primaria-fundo focus:ring-2 focus:ring-foco focus:ring-inset", className)}
    >
      {children}
    </td>
  );
}

/** Ocorrência trazida do Sentinela (F2, fatia 1b): de onde veio e o que a planilha dizia, num balão. */
export function SeloLegado({ l }: { l: LinhaGrade }) {
  const g = l.legado;
  if (!g) return null;
  const pago = g.pago === true ? "; Pago = 1 (pago, sem data)" : g.pago === false ? "; Pago = 0" : "";
  const texto = `Importado do Sentinela: ${g.aba}, linha ${g.linha}${g.tipo_legado ? `, “${g.tipo_legado}”` : ""}${g.equipe ? `, equipe ${g.equipe}` : ""}${pago}.`;
  return (
    <Dica texto={texto} lado="acima">
      {/* biome-ignore lint/a11y/noNoninteractiveTabindex: o balão também abre pelo teclado */}
      <span tabIndex={0} className={cn("rounded text-xs whitespace-nowrap outline-none focus-visible:ring-2 focus-visible:ring-foco", l.sem_anexo ? "text-aviso" : "text-texto-suave")}>
        {l.sem_anexo ? "legado, sem anexo" : "legado"}
      </span>
    </Dica>
  );
}

export function rotuloExtra(l: LinhaGrade): string | null {
  const x = l.extra;
  if (!x) return null;
  const m = MODALIDADES.find((o) => o.valor === x.modalidade)!;
  const valor = x.modalidade === "interno_holerite" ? (x.percentual != null ? formatarPercentual(x.percentual) : null) : x.valor_centavos != null ? formatarReais(x.valor_centavos) : null;
  const pagamento = x.modalidade === "interno_holerite" ? null : x.pagamento === "pago" ? `pago em ${x.pago_em ? ddmm(x.pago_em) : "?"}` : "a pagar";
  return [m.curto, valor, pagamento].filter(Boolean).join(" · ");
}

function LinhaLida({
  indice,
  linha: l,
  gravada,
  podeEditar,
  aoEditar,
  aoExcluir,
}: {
  indice: number;
  linha: LinhaGrade;
  gravada: boolean;
  podeEditar: boolean;
  aoEditar: (coluna: number) => void;
  aoExcluir: () => void;
}) {
  const editavel = podeEditar && l.completa;
  const extra = rotuloExtra(l);
  const nome = l.pessoa_nome ?? l.extra?.fornecedor_nome ?? "—";
  const qc = useQueryClient();
  const avisar = useAvisar();
  const [enviando, setEnviando] = useState(0);
  const [sobre, setSobre] = useState(false);
  const aceitos = TIPOS_CAPTURA.split(",");

  /** Anexo por linha (arrastar ou 📎): os bytes vão para `/arquivos` e o documento nasce classificado e ligado. */
  async function anexar(arquivo: File) {
    setEnviando((n) => n + 1);
    try {
      const enviado = await enviarArquivo(arquivo);
      await anexarOcorrencia(l.id, [{ sha256: enviado.sha256, nome_original: arquivo.name }], crypto.randomUUID());
      await qc.invalidateQueries({ queryKey: ["ocorrencias", "grade"] });
      avisar(`Anexo ligado a ${l.tipo_nome} de ${nome}: ${arquivo.name}.`, "sucesso");
    } catch (e) {
      avisar(mensagemDeErro(e) ?? "Não foi possível anexar.", "perigo");
    } finally {
      setEnviando((n) => n - 1);
    }
  }
  function teclas(e: KeyboardEvent<HTMLTableRowElement>) {
    if (!editavel || (e.target as HTMLElement).tagName !== "TD") return;
    const coluna = Number((e.target as HTMLElement).dataset.coluna ?? 0);
    if (e.key === "Enter" || e.key === "F2") {
      e.preventDefault();
      aoEditar(Math.min(coluna, 4));
    } else if (e.key === "Delete") {
      e.preventDefault();
      aoExcluir();
    }
  }
  return (
    <tr
      data-linha={indice}
      data-id={l.id}
      aria-rowindex={indice + 2}
      onKeyDown={teclas}
      onDoubleClick={() => editavel && aoEditar(0)}
      onDragOver={(e) => {
        if (!editavel || !e.dataTransfer.types.includes("Files")) return;
        e.preventDefault();
        setSobre(true);
      }}
      onDragLeave={(e) => !e.currentTarget.contains(e.relatedTarget as Node | null) && setSobre(false)}
      onDrop={(e) => {
        if (!editavel) return;
        e.preventDefault();
        setSobre(false);
        const arquivos = [...e.dataTransfer.files];
        const bons = arquivos.filter((a) => aceitos.includes(a.type));
        if (bons.length < arquivos.length) avisar("Só fotos, PDF ou Word podem ser anexados.", "perigo");
        for (const a of bons) void anexar(a);
      }}
      className={cn("anima-item", sobre && "bg-primaria-fundo outline-2 -outline-offset-2 outline-primaria")}
    >
      <Celula coluna={0} className="whitespace-nowrap tabular-nums">
        {ddmm(l.inicio)} <span className="text-texto-fraco">{diaSemanaCurto(l.inicio)}</span>
      </Celula>
      <Celula coluna={1}>
        <span className="flex items-center gap-2">
          <span className="truncate font-medium">{nome}</span>
          {l.equipe_codigo && <span className="rounded-md bg-texto/6 px-1.5 text-xs text-texto-suave">{l.equipe_codigo}</span>}
          {!l.pessoa_id && l.extra?.fornecedor_nome && <span className="rounded-md bg-texto/6 px-1.5 text-xs text-texto-suave">empresa</span>}
        </span>
      </Celula>
      <Celula coluna={2}>
        <span className="flex flex-col">
          <span>{l.tipo_nome}</span>
          {extra && <span className="text-xs text-texto-fraco">{extra}</span>}
          {l.minutos != null && <span className="text-xs text-texto-fraco">{l.minutos} min</span>}
        </span>
      </Celula>
      <Celula coluna={3} className="text-texto-suave">
        {l.fim && l.fim !== l.inicio && <span className="text-texto">até {ddmm(l.fim)} · </span>}
        {resumoDias(l.impacto)}
      </Celula>
      <Celula coluna={4} className="text-texto-suave">
        {l.cobre ? (
          <span className="flex items-center gap-1">
            <Link2 aria-hidden className="size-3.5" />
            {l.cobre.tipo_nome} {ddmm(l.cobre.inicio)}
          </span>
        ) : l.troca ? (
          <span className="flex items-center gap-1">
            <ArrowLeftRight aria-hidden className="size-3.5" />
            Troca com {l.troca.substituto_nome}
          </span>
        ) : (
          <span aria-hidden>—</span>
        )}
      </Celula>
      <Celula coluna={5}>
        <span className="flex items-center gap-0.5">
          {enviando > 0 ? (
            <span className="flex items-center gap-1 text-xs text-texto-suave">
              <LoaderCircle aria-hidden className="size-4 animate-spin" />
              Enviando…
            </span>
          ) : l.anexos > 0 ? (
            <span className="flex items-center gap-1 text-texto-suave">
              <Paperclip aria-hidden className="size-3.5" />
              <span className="tabular-nums">{l.anexos}</span>
              <span className="sr-only">{l.anexos === 1 ? "anexo" : "anexos"}</span>
            </span>
          ) : l.legado ? (
            <SeloLegado l={l} />
          ) : l.sem_anexo ? (
            <span className="text-xs whitespace-nowrap text-aviso">sem anexo</span>
          ) : null}
          {editavel && enviando === 0 && (
            <AreaArquivo
              soIcone
              multiplo
              icone={Paperclip}
              accept={TIPOS_CAPTURA}
              rotuloBotao={`Anexar arquivo a ${l.tipo_nome} de ${nome}`}
              recusa="Só fotos, PDF ou Word."
              aoEscolher={(a) => void anexar(a)}
            />
          )}
        </span>
      </Celula>
      <Celula coluna={6}>
        <Impacto texto={textoImpacto(l.impacto)} avisos={l.avisos} />
      </Celula>
      <Celula coluna={7}>
        {gravada && (
          <span className="flex items-center gap-1 text-xs text-sucesso">
            <CircleCheck aria-hidden className="size-4" />
            Gravada
          </span>
        )}
      </Celula>
    </tr>
  );
}

export function Impacto({ texto, avisos }: { texto: string; avisos: AvisoOcorrencia[] }) {
  const mostrar = avisos.filter((a) => a !== "duplicata_provavel");
  return (
    <span className="flex flex-col gap-0.5">
      {texto && <span>{texto}</span>}
      {mostrar.map((a) => (
        <span key={a} className="flex items-start gap-1 text-xs text-aviso">
          <TriangleAlert aria-hidden className="mt-0.5 size-3 shrink-0" />
          {TEXTO_AVISO[a]}
        </span>
      ))}
    </span>
  );
}

function LinhaPendente({ indice, p, aoTentar, aoDescartar }: { indice: number; p: Pendente; aoTentar: () => void; aoDescartar: () => void }) {
  return (
    <tr data-linha={indice} aria-rowindex={indice + 2} className={cn("anima-item", p.erro ? "bg-perigo-fundo" : "text-texto-suave")}>
      <Celula coluna={0} className="whitespace-nowrap tabular-nums">
        {ddmm(p.dados.inicio)} <span className="text-texto-fraco">{diaSemanaCurto(p.dados.inicio)}</span>
      </Celula>
      <Celula coluna={1} className="font-medium">
        {p.resumo}
      </Celula>
      <Celula coluna={2}>{p.rascunho.tipoTexto}</Celula>
      <Celula coluna={3} className="max-w-0" />
      <Celula coluna={4} />
      <Celula coluna={5} />
      <Celula coluna={6}>
        {p.erro && (
          <span role="alert" className="flex items-start gap-1 text-perigo">
            <CircleAlert aria-hidden className="mt-0.5 size-4 shrink-0" />
            {p.erro}
          </span>
        )}
      </Celula>
      <Celula coluna={7}>
        {p.erro ? (
          <span className="flex gap-1">
            <Botao tamanho="pequeno" variante="secundaria" onClick={aoTentar}>
              <RotateCcw aria-hidden className="size-3.5" />
              Tentar de novo
            </Botao>
            <button type="button" aria-label="Descartar a linha" onClick={aoDescartar} className="grid size-8 place-items-center rounded-full hover:bg-texto/8">
              <X aria-hidden className="size-4" />
            </button>
          </span>
        ) : (
          <span className="flex items-center gap-1 text-xs">
            <LoaderCircle aria-hidden className="size-4 animate-spin" />
            Gravando…
          </span>
        )}
      </Celula>
    </tr>
  );
}

// --- linha em edição (a de entrada ou uma gravada) -------------------------------------------------------------------

function LinhaEdicao({
  entrada = false,
  indice,
  linha,
  inicial,
  ctx,
  linhasDoMes,
  focoInicial,
  aoCancelar,
  aoGravar,
}: {
  entrada?: boolean;
  indice: number;
  linha?: LinhaGrade;
  inicial: Rascunho;
  ctx: Contexto;
  linhasDoMes: LinhaGrade[];
  focoInicial: number;
  aoCancelar: () => void;
  aoGravar: (dados: DadosOcorrencia, externo: NovoExterno | null, r: Rascunho) => Promise<void> | void;
}) {
  const [r, setR] = useState<Rascunho>(inicial);
  const [mostrarErros, setMostrarErros] = useState(false);
  const [confirmarDuplicata, setConfirmarDuplicata] = useState(false);
  const [erroServidor, setErroServidor] = useState<string | null>(null);
  const [gravando, setGravando] = useState(false);
  const grupo = useRef(`g${Math.random().toString(36).slice(2)}`).current;
  const tipoRef = useRef<ControleCombo>(null);
  const linhaRef = useRef<HTMLTableRowElement>(null);
  const mudar = (p: Partial<Rascunho>) => {
    setR((x) => ({ ...x, ...p }));
    setConfirmarDuplicata(false);
    setErroServidor(null);
  };

  const m = montar(r, ctx);
  const tipo = ctx.tipos.find((t) => t.id === r.tipoId);
  const extra = ehExtra(tipo?.efeito);
  const { data: fornecedores = [] } = useQuery({ ...consultaFornecedores, enabled: extra && r.extra?.modalidade === "terceirizado" });

  // Prévia do impacto (e das duplicatas) assim que dá para montar a linha.
  const qc = useQueryClient();
  const consultaPrevia = (dados: DadosOcorrencia) => ({
    queryKey: ["ocorrencias", "previa", linha?.id ?? null, dados, m.externo?.nome ?? null],
    queryFn: () => previaOcorrencia(dados, linha?.id),
    staleTime: 10_000,
  });
  const previa = useQuery({
    ...consultaPrevia(m.dados!),
    enabled: !!m.dados,
    placeholderData: keepPreviousData,
    retry: false,
  });
  const p = m.dados ? previa.data : undefined;
  const duplicatas = p?.duplicatas ?? [];

  useEffect(() => {
    const tr = linhaRef.current;
    if (tr) requestAnimationFrame(() => focarCelula(tr, focoInicial));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  async function gravar(forcar = false) {
    setMostrarErros(true);
    if (!m.dados || gravando) return;
    setGravando(true);
    if (!forcar && !confirmarDuplicata) {
      // A prévia na tela pode ser a da linha anterior (keepPreviousData): confere as duplicatas desta linha antes de lançar.
      const atual = previa.data && !previa.isPlaceholderData ? previa.data : await qc.fetchQuery(consultaPrevia(m.dados)).catch(() => null);
      if (atual?.duplicatas.length) {
        setConfirmarDuplicata(true);
        setGravando(false);
        return;
      }
    }
    try {
      await aoGravar(m.dados, m.externo, r);
    } catch (e) {
      setErroServidor(mensagemDeErro(e) ?? "Não foi possível gravar.");
      setGravando(false);
    }
  }

  function cancelar() {
    if (entrada) {
      setR(vazio(r.dataTexto, inicial.pessoa?.tipo === "casa" && inicial.pessoaTexto ? inicial.pessoa.s : null));
      setMostrarErros(false);
      setConfirmarDuplicata(false);
      requestAnimationFrame(() => linhaRef.current && focarCelula(linhaRef.current, 0));
    } else aoCancelar();
  }

  /** Enter avança para o próximo campo do grupo (linha e painéis); no último, lança. Ctrl+Enter lança. Esc cancela. */
  function teclas(e: KeyboardEvent<HTMLTableRowElement>) {
    if (e.defaultPrevented) return;
    const alvo = e.target as HTMLElement;
    if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
      e.preventDefault();
      void gravar(confirmarDuplicata);
    } else if (e.key === "Enter" && !e.shiftKey && !e.altKey && alvo.tagName === "INPUT") {
      e.preventDefault();
      const campos = [...document.querySelectorAll<HTMLElement>(`[data-grupo="${grupo}"] [data-campo]:not([disabled])`)];
      const i = campos.indexOf(alvo);
      if (i >= 0 && i < campos.length - 1) {
        campos[i + 1]!.focus();
        if (campos[i + 1] instanceof HTMLInputElement) (campos[i + 1] as HTMLInputElement).select();
      } else void gravar(confirmarDuplicata);
    } else if (e.key === "Escape") {
      e.preventDefault();
      cancelar();
    }
  }

  // Opções de pessoa: quem estava escalado primeiro; nome novo oferece "+ Nova pessoa externa".
  const dataSugestao = m.inicio ?? ctx.hoje;
  const termo = r.pessoa ? "" : r.pessoaTexto.trim();
  const sugestoes = useQuery({ ...consultaSugestoes(termo, dataSugestao), enabled: termo.length > 0, placeholderData: keepPreviousData });
  // Enquanto a busca do texto atual não volta, a lista mostra a anterior filtrada pelo texto, sem "+ Nova pessoa externa":
  // um Enter rápido não pode criar externo novo por engano (nem escolher alguém que não bate com o que foi digitado).
  const buscando = !!termo && (sugestoes.isPending || sugestoes.isPlaceholderData);
  const visiveis = termo ? (sugestoes.data ?? []).filter((s) => !buscando || normalizarBusca(s.nome).includes(normalizarBusca(termo))) : [];
  const opcoesPessoa: OpcaoCombo[] = [
    ...visiveis.map((s) => ({
      chave: s.pessoa_id,
      texto: s.nome,
      rotulo: s.nome,
      detalhe: [s.equipe_codigo, s.tipo_vinculo === "externo_extra" ? "externa" : null, s.escalado ? "escalada no dia" : null].filter(Boolean).join(" · ") || undefined,
    })),
    ...(termo && !buscando ? [{ chave: "+novo", texto: `Nova pessoa externa: ${termo}`, rotulo: <span className="flex items-center gap-1.5"><UserPlus aria-hidden className="size-4" />Nova pessoa externa “{termo}”</span>, destaque: true }] : []),
  ];

  const opcoesTipo: OpcaoCombo[] = useMemo(() => {
    const t = normalizarBusca(r.tipoId && r.tipoTexto === tipo?.nome ? "" : r.tipoTexto.trim());
    // Pelo nome ou pelo atalho (que pode ter mais de uma letra: F, FP, FT); o atalho exato vem primeiro.
    const peso = (x: TipoOcorrencia) => {
      const at = normalizarBusca(x.atalho ?? "");
      return !t ? 2 : at === t ? 0 : at.startsWith(t) ? 1 : 2;
    };
    // A troca de plantão tem formulário próprio (Escala › Registrar troca): fora do lançamento comum.
    return ctx.tipos
      .filter((x) => x.efeito !== "troca")
      .filter((x) => !t || normalizarBusca(x.nome).includes(t) || normalizarBusca(x.atalho ?? "").startsWith(t))
      .sort((a, b) => peso(a) - peso(b))
      .map((x) => ({ chave: x.id, rotulo: x.nome, texto: x.nome, atalho: x.atalho ?? null }));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ctx.tipos, r.tipoTexto]);

  function escolherTipo(id: string) {
    const t = ctx.tipos.find((x) => x.id === id);
    if (!t) return;
    mudar({
      tipoId: id,
      tipoTexto: t.nome,
      extra: ehExtra(t.efeito) ? (r.extra ?? extraPadrao(modalidadeSugerida(r.pessoa), ctx, m.inicio)) : null,
      cobreId: ehExtra(t.efeito) ? r.cobreId : null,
      cobreTexto: ehExtra(t.efeito) ? r.cobreTexto : "",
    });
  }

  // "Cobre": faltas e atestados do mês, os do mesmo dia primeiro.
  const opcoesCobre: OpcaoCombo[] = useMemo(() => {
    const t = normalizarBusca(r.cobreId ? "" : r.cobreTexto.trim());
    const dia = m.inicio;
    return linhasDoMes
      .filter((l) => COBRIVEIS.includes(l.efeito) && l.id !== linha?.id)
      .filter((l) => !t || normalizarBusca(`${l.pessoa_nome ?? ""} ${l.tipo_nome}`).includes(t))
      .sort((a, b) => Number(cobre(b, dia)) - Number(cobre(a, dia)) || a.inicio.localeCompare(b.inicio))
      .slice(0, 12)
      .map((l) => ({
        chave: l.id,
        texto: `${l.tipo_nome} de ${l.pessoa_nome} em ${ddmm(l.inicio)}`,
        rotulo: `${l.pessoa_nome ?? "—"}`,
        detalhe: `${l.tipo_nome} ${ddmm(l.inicio)}${l.fim && l.fim !== l.inicio ? ` a ${ddmm(l.fim)}` : ""}${cobre(l, dia) ? " · no dia" : ""}`,
      }));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [linhasDoMes, r.cobreTexto, r.cobreId, m.inicio]);

  const erros = mostrarErros ? m.erros : {};
  const celula = "border-t border-texto/6 px-1 py-1.5 align-top";
  const pessoaNova = r.pessoa?.tipo === "novo" ? r.pessoa : null;
  const rotuloLinha = entrada ? "Nova ocorrência" : `Editando ${linha?.tipo_nome ?? ""} de ${linha?.pessoa_nome ?? ""}`;

  return (
    <>
      <tr
        ref={linhaRef}
        data-linha={indice}
        data-grupo={grupo}
        aria-rowindex={indice + 2}
        aria-label={rotuloLinha}
        onKeyDown={teclas}
        className={cn(entrada ? "bg-primaria-fundo/40" : "bg-primaria-fundo")}
      >
        <td role="gridcell" data-coluna={0} className={cn(celula, "w-30")}>
          <div className="flex items-center">
            {entrada && <span aria-hidden className="pl-1 text-texto-fraco">+</span>}
            <input
              type="text"
              aria-label="Data"
              aria-invalid={!!erros.data || undefined}
              autoComplete="off"
              spellCheck={false}
              placeholder={entrada ? "12, ontem, +1" : "dd/mm"}
              value={r.dataTexto}
              data-campo
              onChange={(e) => mudar({ dataTexto: e.target.value, dias: null })}
              onBlur={() => m.inicio && setR((x) => ({ ...x, dataTexto: ddmm(m.inicio!) }))}
              className={cn("h-9 w-20 min-w-0 rounded-lg bg-transparent px-2 tabular-nums outline-none placeholder:text-texto-fraco focus:bg-campo", erros.data && "text-perigo")}
            />
            {m.inicio && <span className="pr-1 text-xs text-texto-fraco">{diaSemanaCurto(m.inicio)}</span>}
          </div>
        </td>
        <td role="gridcell" data-coluna={1} className={cn(celula, "min-w-48")}>
          <div className="flex items-center gap-1">
            <Combo
              rotulo="Pessoa"
              texto={r.pessoaTexto}
              aoMudarTexto={(t) => mudar({ pessoaTexto: t, pessoa: null })}
              opcoes={opcoesPessoa}
              invalido={!!erros.pessoa}
              placeholder={extra && r.extra?.modalidade === "terceirizado" ? "(a empresa)" : "Nome"}
              vazio={buscando ? "Buscando…" : "Ninguém com esse nome."}
              aoEscolher={(chave) => {
                if (chave === "+novo") {
                  const novo: PessoaEscolhida = { tipo: "novo", nome: termo, telefone: "", pix: "" };
                  const tipoExtra = tipo && ehExtra(tipo.efeito) ? tipo : ctx.tipos.find((t) => ehExtra(t.efeito));
                  mudar({
                    pessoa: novo,
                    pessoaTexto: termo,
                    ...(tipoExtra ? { tipoId: tipoExtra.id, tipoTexto: tipoExtra.nome, extra: extraPadrao("externo_emergencia", ctx, m.inicio) } : {}),
                  });
                  return;
                }
                const s = sugestoes.data?.find((x) => x.pessoa_id === chave);
                if (!s) return;
                const ajuste = r.extra && extra ? { extra: { ...r.extra, ...extraModalidade(modalidadeSugerida({ tipo: "casa", s }), ctx, m.inicio, r.extra) } } : {};
                mudar({ pessoa: { tipo: "casa", s }, pessoaTexto: s.nome, ...ajuste });
              }}
            />
            {r.pessoa?.tipo === "casa" && r.pessoa.s.equipe_codigo && (
              <span className="shrink-0 rounded-md bg-texto/6 px-1.5 text-xs text-texto-suave">{r.pessoa.s.equipe_codigo}</span>
            )}
            {pessoaNova && <span className="shrink-0 rounded-md bg-primaria/15 px-1.5 text-xs text-primaria">nova</span>}
          </div>
        </td>
        <td role="gridcell" data-coluna={2} className={cn(celula, "min-w-36")}>
          <Combo
            ref={tipoRef}
            rotulo="Tipo"
            texto={r.tipoTexto}
            aoMudarTexto={(t) => mudar({ tipoTexto: t, tipoId: null, extra: null })}
            opcoes={opcoesTipo}
            invalido={!!erros.tipo}
            placeholder="Tipo ou atalho"
            vazio="Nenhum tipo com esse nome."
            aoEscolher={escolherTipo}
            aoTeclaVazio={(tecla) => {
              // Só escolhe de uma vez se nenhum outro atalho começa com a tecla (F, FP e FT: o "f" vai para a busca).
              const k = tecla.toLowerCase();
              const t = ctx.tipos.find((x) => x.efeito !== "troca" && x.atalho?.toLowerCase() === k);
              if (!t || ctx.tipos.some((x) => x !== t && x.atalho?.toLowerCase().startsWith(k))) return false;
              escolherTipo(t.id);
              // Atalho escolhe e já vai para "Até".
              requestAnimationFrame(() => linhaRef.current && focarCelula(linhaRef.current, 3));
              return true;
            }}
          />
        </td>
        <td role="gridcell" data-coluna={3} className={cn(celula, "min-w-36")}>
          <input
            type="text"
            aria-label="Até"
            aria-invalid={!!erros.ate || undefined}
            autoComplete="off"
            spellCheck={false}
            placeholder={tipo?.efeito === "afastamento" ? "sem volta" : "mesmo dia"}
            value={r.ateTexto}
            data-campo
            onChange={(e) => mudar({ ateTexto: e.target.value, dias: null })}
            className={cn("h-9 w-full min-w-0 rounded-lg bg-transparent px-2 tabular-nums outline-none placeholder:text-texto-fraco focus:bg-campo", erros.ate && "text-perigo")}
          />
          <div aria-live="polite" className="px-2 text-xs text-texto-suave">
            {p && !p.impacto.sem_escala && p.impacto.dias.length > 0 && resumoDias(p.impacto)}
            {p?.impacto.sem_escala && m.inicio && (
              <MarcarDias inicio={m.inicio} fim={m.dados?.fim ?? m.inicio} dias={r.dias} aoMudar={(dias) => mudar({ dias: dias.length ? dias : null })} />
            )}
            {r.dias && m.dados && <span>{r.dias.length} marcados</span>}
          </div>
        </td>
        <td role="gridcell" data-coluna={4} className={cn(celula, "min-w-36")}>
          {extra ? (
            <Combo
              rotulo="Cobre"
              texto={r.cobreTexto}
              aoMudarTexto={(t) => mudar({ cobreTexto: t, cobreId: null })}
              opcoes={opcoesCobre}
              placeholder="ausência coberta"
              vazio="Nenhuma falta ou atestado com esse nome."
              aoEscolher={(id) => {
                const l = linhasDoMes.find((x) => x.id === id);
                if (l) mudar({ cobreId: id, cobreTexto: `${l.pessoa_nome ?? ""} · ${l.tipo_nome} ${ddmm(l.inicio)}` });
              }}
            />
          ) : (
            <span aria-hidden className="block px-2 py-2 text-texto-fraco">—</span>
          )}
        </td>
        <td role="gridcell" data-coluna={5} className={celula}>
          <span aria-hidden className="block px-1 py-2 text-texto-fraco">{linha && linha.anexos > 0 ? linha.anexos : ""}</span>
        </td>
        <td role="gridcell" data-coluna={6} className={cn(celula, "min-w-32 px-2 py-2")}>
          {p ? <Impacto texto={textoImpacto(p.impacto)} avisos={p.avisos} /> : <span className="text-texto-fraco">{previa.isFetching ? "…" : ""}</span>}
        </td>
        <td role="gridcell" data-coluna={7} className={cn(celula, "whitespace-nowrap")}>
          <span className="flex items-center gap-1">
            <Botao tamanho="pequeno" variante="primaria" onClick={() => void gravar(confirmarDuplicata)} carregando={gravando}>
              <CornerDownLeft aria-hidden className="size-3.5" />
              {entrada ? "Lançar" : "Salvar"}
            </Botao>
            {!entrada && (
              <button type="button" aria-label="Cancelar a edição" onClick={aoCancelar} className="grid size-8 place-items-center rounded-full text-texto-suave hover:bg-texto/8">
                <X aria-hidden className="size-4" />
              </button>
            )}
          </span>
        </td>
      </tr>
      {pessoaNova && (
        <tr data-grupo={grupo} onKeyDown={teclas} className="bg-primaria-fundo/40">
          <td colSpan={NCOL} className="px-3 pb-2">
            <fieldset className="flex flex-wrap items-end gap-3">
              <legend className="sr-only">Nova pessoa externa</legend>
              <span className="flex items-center gap-1.5 pb-2 text-xs font-semibold text-primaria">
                <UserPlus aria-hidden className="size-4" />
                Pessoa externa nova (só para extra)
              </span>
              <CampoLinha rotulo="Nome" valor={pessoaNova.nome} aoMudar={(v) => mudar({ pessoa: { ...pessoaNova, nome: v }, pessoaTexto: v })} largura="w-56" />
              <CampoLinha rotulo="Telefone" valor={pessoaNova.telefone} aoMudar={(v) => mudar({ pessoa: { ...pessoaNova, telefone: v } })} largura="w-40" inputMode="tel" />
              <CampoLinha rotulo="Chave PIX" valor={pessoaNova.pix} aoMudar={(v) => mudar({ pessoa: { ...pessoaNova, pix: v } })} largura="w-56" />
              <button
                type="button"
                onClick={() => mudar({ pessoa: null, pessoaTexto: "" })}
                className="mb-0.5 h-9 rounded-lg px-2 text-sm text-texto-suave hover:bg-texto/8"
              >
                Não é nova
              </button>
            </fieldset>
          </td>
        </tr>
      )}
      {extra && r.extra && (
        <PainelExtra
          grupo={grupo}
          aoTeclas={teclas}
          extra={r.extra}
          ctx={ctx}
          inicio={m.inicio}
          fornecedores={fornecedores.filter((f) => f.ativo || f.id === r.extra?.fornecedorId)}
          erros={erros}
          aoMudar={(x) => mudar({ extra: x })}
        />
      )}
      {(confirmarDuplicata || erroServidor || (mostrarErros && Object.keys(m.erros).length > 0)) && (
        <tr data-grupo={grupo} className={entrada ? "bg-primaria-fundo/40" : "bg-primaria-fundo"}>
          <td colSpan={NCOL} className="px-3 pb-2">
            {confirmarDuplicata && duplicatas[0] && (
              <p role="alert" className="flex flex-wrap items-center gap-2 text-sm text-aviso">
                <TriangleAlert aria-hidden className="size-4" />
                Já existe {duplicatas[0].tipo_nome} de {r.pessoaTexto} em {ddmm(duplicatas[0].inicio)}.
                <Botao tamanho="pequeno" variante="fantasma" onClick={() => verLinha(duplicatas[0]!.id)}>
                  Ver
                </Botao>
                <Botao tamanho="pequeno" variante="secundaria" onClick={() => void gravar(true)}>
                  Lançar mesmo assim
                </Botao>
              </p>
            )}
            {erroServidor && (
              <p role="alert" className="flex items-center gap-2 text-sm text-perigo">
                <CircleAlert aria-hidden className="size-4" />
                {erroServidor}
              </p>
            )}
            {mostrarErros && Object.keys(m.erros).length > 0 && (
              <p role="alert" className="flex flex-wrap items-center gap-x-3 text-sm text-perigo">
                <CircleAlert aria-hidden className="size-4" />
                {Object.values(m.erros).join(" ")}
              </p>
            )}
          </td>
        </tr>
      )}
    </>
  );
}

const cobre = (l: LinhaGrade, dia: DataIso | null) => !!dia && l.inicio <= dia && dia <= (l.fim ?? l.inicio);

function verLinha(id: string) {
  const alvo = [...document.querySelectorAll<HTMLElement>("tr[data-linha]")].find((tr) => tr.dataset.id === id);
  alvo?.scrollIntoView({ block: "center" });
  alvo?.querySelector<HTMLElement>("[data-coluna]")?.focus();
}

function extraModalidade(m: ModalidadeExtra, ctx: Contexto, inicio: DataIso | null, atual: ExtraRascunho): Partial<ExtraRascunho> {
  if (m === atual.modalidade) return {};
  return { modalidade: m, valorTexto: textoValor(m, padraoEm(ctx.parametros, m, inicio)), motivo: "", fornecedorId: null };
}

function CampoLinha({
  rotulo,
  valor,
  aoMudar,
  largura,
  inputMode,
  invalido,
}: {
  rotulo: string;
  valor: string;
  aoMudar: (v: string) => void;
  largura: string;
  inputMode?: "tel" | "decimal";
  invalido?: boolean;
}) {
  return (
    <label className={cn("flex flex-col gap-0.5", largura)}>
      <span className="text-xs text-texto-suave">{rotulo}</span>
      <input
        type="text"
        inputMode={inputMode}
        autoComplete="off"
        value={valor}
        data-campo
        aria-invalid={invalido || undefined}
        onChange={(e) => aoMudar(e.target.value)}
        className={cn("h-9 rounded-lg bg-campo px-2 text-texto outline-none focus:ring-2 focus:ring-foco", invalido && "ring-2 ring-perigo")}
      />
    </label>
  );
}

/** Campos do extra (D31): tipo, valor (padrão do parâmetro; motivo se mudar), empresa e situação do pagamento. */
function PainelExtra({
  grupo,
  aoTeclas,
  extra: x,
  ctx,
  inicio,
  fornecedores,
  erros,
  aoMudar,
}: {
  grupo: string;
  aoTeclas: (e: KeyboardEvent<HTMLTableRowElement>) => void;
  extra: ExtraRascunho;
  ctx: Contexto;
  inicio: DataIso | null;
  fornecedores: Array<{ id: string; nome: string }>;
  erros: Erros;
  aoMudar: (x: ExtraRascunho) => void;
}) {
  const padrao = padraoEm(ctx.parametros, x.modalidade, inicio);
  const informado = x.valorTexto.trim() ? lerValor(x.modalidade, x.valorTexto) : padrao;
  const diferente = informado != null && padrao != null && informado !== padrao;
  const holerite = x.modalidade === "interno_holerite";
  return (
    <tr data-grupo={grupo} onKeyDown={aoTeclas} className="bg-primaria-fundo/40">
      <td colSpan={NCOL} className="px-3 pb-3">
        <fieldset className="flex flex-wrap items-end gap-x-4 gap-y-3 rounded-2xl bg-superficie/60 p-3">
          <legend className="sr-only">Dados do extra</legend>
          <div className="flex flex-col gap-0.5">
            <span aria-hidden className="text-xs text-texto-suave">
              Tipo de extra
            </span>
            <Segmentos
              rotulo="Tipo de extra"
              opcoes={MODALIDADES.map((o) => ({ valor: o.valor, rotulo: o.curto }))}
              valor={x.modalidade}
              aoMudar={(v) => aoMudar({ ...x, ...extraModalidade(v, ctx, inicio, x) })}
            />
          </div>
          <CampoLinha
            rotulo={holerite ? "Percentual sobre o dia comum" : "Valor (PIX)"}
            valor={x.valorTexto}
            aoMudar={(v) => aoMudar({ ...x, valorTexto: v })}
            largura="w-40"
            inputMode="decimal"
            invalido={!!erros.extra}
          />
          {diferente && (
            <CampoLinha rotulo="Motivo do valor diferente" valor={x.motivo} aoMudar={(v) => aoMudar({ ...x, motivo: v })} largura="w-64" invalido={!!erros.motivo} />
          )}
          {x.modalidade === "terceirizado" && (
            <div className="flex w-56 flex-col gap-0.5">
              <span aria-hidden className="text-xs text-texto-suave">
                Empresa
              </span>
              <Seletor
                rotulo="Empresa"
                opcoes={[{ valor: "", rotulo: "Escolha" }, ...fornecedores.map((f) => ({ valor: f.id, rotulo: f.nome }))]}
                valor={x.fornecedorId ?? ""}
                aoMudar={(v) => aoMudar({ ...x, fornecedorId: v || null })}
                className={cn("h-9", erros.fornecedor && "ring-2 ring-perigo")}
              />
            </div>
          )}
          {!holerite && (
            <div className="flex flex-col gap-0.5">
              <span aria-hidden className="text-xs text-texto-suave">
                Pagamento
              </span>
              <Segmentos
                rotulo="Pagamento"
                opcoes={[
                  { valor: "a_pagar", rotulo: "A pagar" },
                  { valor: "pago", rotulo: "Pago" },
                ]}
                valor={x.pagamento}
                aoMudar={(v) => aoMudar({ ...x, pagamento: v, pagoEm: v === "pago" ? (x.pagoEm ?? inicio ?? hoje()) : null })}
              />
            </div>
          )}
          {!holerite && x.pagamento === "pago" && (
            <div className="w-44">
              <CampoData rotulo="Pago em (PIX)" valor={x.pagoEm} aoMudar={(d) => aoMudar({ ...x, pagoEm: d })} erro={erros.pago ?? null} />
            </div>
          )}
          <p className="basis-full text-xs text-texto-fraco">
            {holerite
              ? "Só o percentual fica registrado: o valor depende da base do “dia comum”, que ainda está pendente (D31)."
              : `${padrao != null ? `Padrão: ${formatarReais(padrao)}.` : "Sem valor padrão nesta data: informe o valor."} O lançamento financeiro fica para o fechamento.`}
          </p>
        </fieldset>
      </td>
    </tr>
  );
}

/** "Marcar os dias" (pessoa sem escala): escolhe os dias do período que contam. */
function MarcarDias({ inicio, fim, dias, aoMudar }: { inicio: DataIso; fim: DataIso; dias: string[] | null; aoMudar: (d: string[]) => void }) {
  const [aberto, setAberto] = useState(false);
  const ancora = useRef<HTMLButtonElement>(null);
  const periodo: DataIso[] = [];
  for (let d = inicio; d <= fim && periodo.length < 62; d = somarDias(d, 1)) periodo.push(d);
  const marcados = dias ?? [];
  return (
    <>
      <button
        ref={ancora}
        type="button"
        aria-haspopup="dialog"
        aria-expanded={aberto}
        onClick={() => setAberto((a) => !a)}
        className="mt-0.5 flex items-center gap-1 rounded-md text-aviso underline-offset-2 hover:underline"
      >
        <CalendarCheck aria-hidden className="size-3.5" />
        marcar os dias
      </button>
      <Balao ancora={ancora} aberto={aberto} aoFechar={() => setAberto(false)} rotulo="Dias que contam">
        <div role="group" aria-label="Dias que contam" className="grid max-w-72 grid-cols-4 gap-1">
          {periodo.map((d) => {
            const marcado = marcados.includes(d);
            return (
              <button
                key={d}
                type="button"
                role="checkbox"
                aria-checked={marcado}
                aria-label={`${ddmm(d)} ${diaSemanaCurto(d)}`}
                onClick={() => aoMudar(marcado ? marcados.filter((x) => x !== d) : [...marcados, d].sort())}
                className={cn("flex h-12 flex-col items-center justify-center rounded-xl text-sm tabular-nums", marcado ? "bg-primaria text-sobre-primaria" : "bg-texto/6 hover:bg-texto/10")}
              >
                {d.slice(8)}
                <span className="text-xs opacity-70">{diaSemanaCurto(d)}</span>
              </button>
            );
          })}
        </div>
      </Balao>
    </>
  );
}

