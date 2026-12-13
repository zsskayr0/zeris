// Apuração de VA, VT e adiantamento (F3, fatia 2): o rascunho da competência, o ajuste com motivo e o previsto ×
// creditado da ficha. A conta, a memória ("Como chegou") e as pendências são do servidor: a tela só mostra.
import { queryOptions } from "@tanstack/react-query";
import { api, chamar, ErroApi, ErroDeRede, type Esquemas } from "@/api/cliente";
import { nomeDoArquivo } from "@/api/exportacao";

export type Apuracao = Esquemas["Apuracao"];
export type LinhaApuracao = Esquemas["LinhaApuracao"];
export type ItemApuracao = Esquemas["ItemApuracao"];
export type Rubrica = Esquemas["Rubrica"];
export type ResultadoCalculo = Esquemas["ResultadoCalculo"];
export type MemoriaCalculo = Esquemas["MemoriaCalculo"];
export type BaseMemoria = Esquemas["BaseMemoria"];
export type PrevistoDaPessoa = Esquemas["PrevistoDaPessoa"];
export type PrevistoCreditado = Esquemas["PrevistoCreditado"];

export const ROTULO_RUBRICA: Record<Rubrica, string> = { va: "VA", vt: "VT", adiantamento: "Adiantamento" };

export const chavesApuracao = {
  todos: ["apuracao"] as const,
  competencia: (c: string) => ["apuracao", "competencia", c] as const,
  previsto: (pessoa: string) => ["apuracao", "previsto", pessoa] as const,
};

export const consultaApuracao = (competencia: string) =>
  queryOptions({
    queryKey: chavesApuracao.competencia(competencia),
    queryFn: () => chamar(api.GET("/api/v1/apuracoes/{competencia}", { params: { path: { competencia } } })),
  });

export const consultaPrevisto = (pessoa: string) =>
  queryOptions({
    queryKey: chavesApuracao.previsto(pessoa),
    queryFn: () => chamar(api.GET("/api/v1/pessoas/{id}/previsto", { params: { path: { id: pessoa } } })),
  });

export const calcular = (competencia: string, chave: string) =>
  chamar(api.POST("/api/v1/apuracoes/{competencia}/calcular", { params: { path: { competencia }, header: { "Idempotency-Key": chave } } }));

/** `valor_centavos` é a diferença sobre o calculado (no item pendente, o valor manual); `null` tira o ajuste. */
export const ajustar = (id: string, pedido: Esquemas["PedidoAjuste"], chave: string) =>
  chamar(api.POST("/api/v1/apuracoes/itens/{id}/ajuste", { params: { path: { id }, header: { "Idempotency-Key": chave } }, body: pedido }));

/** XLSX da competência (o servidor neutraliza fórmulas e registra o acesso). */
export async function exportarApuracao(competencia: string): Promise<{ arquivo: Blob; nome: string }> {
  let r: Response;
  try {
    r = await globalThis.fetch(
      new Request(`${globalThis.location?.origin ?? ""}/api/v1/apuracoes/${encodeURIComponent(competencia)}/exportar?formato=xlsx`, {
        credentials: "same-origin",
      }),
    );
  } catch {
    throw new ErroDeRede();
  }
  if (!r.ok) {
    const e = (await r.json().catch(() => ({}))) as { erro?: string; mensagem?: string };
    throw new ErroApi(r.status, e.erro ?? "desconhecido", e.mensagem ?? `O servidor respondeu ${r.status}.`, e);
  }
  return { arquivo: await r.blob(), nome: nomeDoArquivo(r.headers.get("Content-Disposition"), "xlsx") };
}
