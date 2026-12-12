// Importação do Sentinela (F2, fatia 1b; D33/D34). Tipos gerados do contrato (eb7a709). A prévia e as decisões vêm numa
// vista só (`ImportacaoVista`), recalculada pelo servidor a cada leitura; a interface mostra e manda as decisões.
import { queryOptions } from "@tanstack/react-query";
import { api, chamar, ErroApi, ErroDeRede, type Esquemas } from "@/api/cliente";
import { nomeDoArquivo } from "@/api/exportacao";

export type Importacao = Esquemas["ImportacaoVista"];
export type ImportacaoResumida = Esquemas["ImportacaoResumida"];
export type NomeImportado = Esquemas["NomeImportado"];
export type LinhaImportada = Esquemas["LinhaImportada"];
export type DecisaoNome = Esquemas["DecisaoNome"];
export type DecisaoDeLinha = Esquemas["DecisaoDeLinha"];
export type PedidoDecisoes = Esquemas["PedidoDecisoes"];

export const chavesImportacao = {
  todas: ["importacoes"] as const,
  abertas: ["importacoes", "abertas"] as const,
  uma: (id: string) => ["importacoes", id] as const,
};

export const consultaImportacoesAbertas = queryOptions({
  queryKey: chavesImportacao.abertas,
  queryFn: () => chamar(api.GET("/api/v1/importacoes", { params: { query: { abertos: true } } })),
});
export const consultaImportacao = (id: string) =>
  queryOptions({ queryKey: chavesImportacao.uma(id), queryFn: () => chamar(api.GET("/api/v1/importacoes/{id}", { params: { path: { id } } })) });

/** Os bytes do XLSX vão direto (não passam por `/arquivos`). 200 = o mesmo arquivo reabriu a importação existente. */
export async function enviarSentinela(arquivo: File): Promise<{ importacao: Importacao; reaberta: boolean }> {
  const pedido = api.POST("/api/v1/importacoes/sentinela", {
    params: { query: { nome: arquivo.name } },
    body: arquivo as unknown as number[],
    bodySerializer: (b) => b as unknown as BodyInit,
    headers: { "Content-Type": "application/octet-stream" },
  });
  let r: Awaited<typeof pedido>;
  try {
    r = await pedido;
  } catch {
    throw new ErroDeRede();
  }
  if (!r.response.ok) {
    const e = (r.error ?? {}) as { erro?: string; mensagem?: string };
    throw new ErroApi(r.response.status, e.erro ?? "desconhecido", e.mensagem ?? `O servidor respondeu ${r.response.status}.`, r.error);
  }
  return { importacao: r.data as Importacao, reaberta: r.response.status === 200 };
}

export const decidirImportacao = (id: string, pedido: PedidoDecisoes) =>
  chamar(api.PUT("/api/v1/importacoes/{id}/decisoes", { params: { path: { id } }, body: pedido }));
export const aplicarImportacao = (id: string, versao: number, pago_sem_data: boolean | null, chave: string) =>
  chamar(api.POST("/api/v1/importacoes/{id}/aplicar", { params: { path: { id }, header: { "Idempotency-Key": chave } }, body: { versao, pago_sem_data } }));
export const cancelarImportacao = (id: string) => chamar(api.POST("/api/v1/importacoes/{id}/cancelar", { params: { path: { id } } }));
/** Desfaz a importação aplicada pelo lote (o id do lote é o da importação); ela volta a "cancelada". */
export const desfazerImportacao = (id: string) => chamar(api.POST("/api/v1/lotes/{id}/desfazer", { params: { path: { id } } }));

export async function baixarRelatorio(id: string): Promise<{ arquivo: Blob; nome: string }> {
  let r: Response;
  try {
    r = await globalThis.fetch(
      new Request(`${globalThis.location?.origin ?? ""}/api/v1/importacoes/${encodeURIComponent(id)}/relatorio.csv`, { credentials: "same-origin" }),
    );
  } catch {
    throw new ErroDeRede();
  }
  if (!r.ok) {
    const e = (await r.json().catch(() => ({}))) as { erro?: string; mensagem?: string };
    throw new ErroApi(r.status, e.erro ?? "desconhecido", e.mensagem ?? `O servidor respondeu ${r.status}.`, e);
  }
  const cabecalho = r.headers.get("Content-Disposition");
  return { arquivo: await r.blob(), nome: cabecalho ? nomeDoArquivo(cabecalho, "csv" as never) : "importacao-sentinela.csv" };
}
