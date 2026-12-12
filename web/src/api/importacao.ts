// Importação do Sentinela (F2, fatia 1b; D33/D34).
// PROVISÓRIO: o contrato do Backend ainda não existe. Os tipos abaixo são a proposta do Frontend (nota
// frontend-f2-fatia1b-contrato-proposto.md) e somem quando o contrato sair: aí as chamadas passam a `api.*` com os tipos
// gerados (CLAUDE.md: "nunca escreva tipos de API à mão"). Nada aqui inventa regra: o servidor analisa, decide o que é
// igual e aplica; a interface mostra.
import { queryOptions } from "@tanstack/react-query";
import { ErroApi, ErroDeRede } from "@/api/cliente";
import { nomeDoArquivo } from "@/api/exportacao";

export type EstadoLote = "enviado" | "analisado" | "em_decisao" | "aplicado" | "cancelado";
export type DecisaoPago = "pago_sem_data" | "ignorar";

export type LoteResumo = { id: string; arquivo_nome: string; enviado_em: string; enviado_por: string; estado: EstadoLote; pendencias: number };
export type Lote = {
  id: string;
  estado: EstadoLote;
  arquivo_nome: string;
  enviado_em: string;
  enviado_por: string;
  reaberto: boolean;
  abas: { nome: string; linhas: number }[];
  periodo: { inicio: string; fim: string } | null;
  tipos: { legado: string; tipo_id: string | null; tipo_nome: string | null; linhas: number }[];
  ignoradas_check: number;
  pendencias: { nomes: number; duplicatas: number; sem_tipo: number };
  pago: { linhas: number; decisao: DecisaoPago | null };
  /** Depois de aplicar (ou ao reabrir um lote já aplicado). */
  relatorio: Relatorio | null;
};

export type Candidato = { pessoa_id: string; nome: string; confianca: number; situacao: string; externo: boolean };
export type DecisaoNome = { tipo: "pessoa"; pessoa_id: string } | { tipo: "externo" } | { tipo: "ignorar" };
export type NomeSemCorrespondencia = { chave: string; nome: string; abas: string[]; linhas: number; candidatos: Candidato[]; decisao: DecisaoNome | null };
export type DecisaoDuplicata = "manter_uma" | "manter_todas";
export type Duplicata = { chave: string; data: string; nome: string; evento: string; aba: string; linhas: number[]; decisao: DecisaoDuplicata | null };
export type DecisaoSemTipo = { tipo: "tipo"; tipo_id: string } | { tipo: "ignorar" };
export type LinhaSemTipo = { chave: string; aba: string; linha: number; data: string; nome: string; decisao: DecisaoSemTipo | null };
export type Decisoes = { nomes: NomeSemCorrespondencia[]; duplicatas: Duplicata[]; sem_tipo: LinhaSemTipo[] };
export type Decisao = DecisaoNome | DecisaoDuplicata | DecisaoSemTipo | null;

export type ContagemTipo = { tipo_nome: string; novos: number; iguais: number; ignorados: number };
export type Previa = { por_tipo: ContagemTipo[]; total: Omit<ContagemTipo, "tipo_nome">; por_competencia: { competencia: string; novos: number }[] };
export type Relatorio = Previa & { aplicado_em: string; aplicado_por: string };

async function pedir<T>(metodo: string, caminho: string, corpo?: unknown, cabecalhos: Record<string, string> = {}): Promise<T> {
  let r: Response;
  try {
    r = await globalThis.fetch(
      new Request(`${globalThis.location?.origin ?? ""}${caminho}`, {
        method: metodo,
        credentials: "same-origin",
        headers: corpo === undefined ? cabecalhos : { "Content-Type": "application/json", ...cabecalhos },
        ...(corpo === undefined ? {} : { body: JSON.stringify(corpo) }),
      }),
    );
  } catch {
    throw new ErroDeRede();
  }
  if (!r.ok) {
    const e = (await r.json().catch(() => ({}))) as { erro?: string; mensagem?: string };
    throw new ErroApi(r.status, e.erro ?? "desconhecido", e.mensagem ?? `O servidor respondeu ${r.status}.`, e);
  }
  return (r.status === 204 ? undefined : await r.json()) as T;
}

const base = "/api/v1/importacoes";
export const chavesImportacao = {
  todas: ["importacoes"] as const,
  abertos: ["importacoes", "abertos"] as const,
  lote: (id: string) => ["importacoes", id] as const,
  decisoes: (id: string) => ["importacoes", id, "decisoes"] as const,
  previa: (id: string) => ["importacoes", id, "previa"] as const,
};

export const consultaLotesAbertos = queryOptions({ queryKey: chavesImportacao.abertos, queryFn: () => pedir<LoteResumo[]>("GET", `${base}?abertos=true`) });
export const consultaLote = (id: string) => queryOptions({ queryKey: chavesImportacao.lote(id), queryFn: () => pedir<Lote>("GET", `${base}/${id}`) });
export const consultaDecisoes = (id: string) => queryOptions({ queryKey: chavesImportacao.decisoes(id), queryFn: () => pedir<Decisoes>("GET", `${base}/${id}/decisoes`) });
export const consultaPreviaImportacao = (id: string) =>
  queryOptions({ queryKey: chavesImportacao.previa(id), queryFn: () => pedir<Previa>("GET", `${base}/${id}/previa`), retry: false });

/** Os bytes já foram para `/arquivos`; o mesmo arquivo reabre o mesmo lote (`reaberto`). */
export const enviarSentinela = (sha256: string, nome_original: string) => pedir<Lote>("POST", `${base}/sentinela`, { sha256, nome_original });
export const decidir = (id: string, chave: string, decisao: Decisao) => pedir<void>("PUT", `${base}/${id}/decisoes/${encodeURIComponent(chave)}`, { decisao });
export const decidirPago = (id: string, decisao: DecisaoPago) => pedir<Lote>("PUT", `${base}/${id}/pago`, { decisao });
export const aplicarImportacao = (id: string, chave: string) => pedir<Relatorio>("POST", `${base}/${id}/aplicar`, {}, { "Idempotency-Key": chave });
export const cancelarImportacao = (id: string) => pedir<void>("POST", `${base}/${id}/cancelar`);

export async function baixarRelatorio(id: string): Promise<{ arquivo: Blob; nome: string }> {
  let r: Response;
  try {
    r = await globalThis.fetch(new Request(`${globalThis.location?.origin ?? ""}${base}/${id}/relatorio.csv`, { credentials: "same-origin" }));
  } catch {
    throw new ErroDeRede();
  }
  if (!r.ok) throw new ErroApi(r.status, "desconhecido", `O servidor respondeu ${r.status}.`);
  const cabecalho = r.headers.get("Content-Disposition");
  return { arquivo: await r.blob(), nome: cabecalho ? nomeDoArquivo(cabecalho, "csv" as never) : "importacao-sentinela.csv" };
}
