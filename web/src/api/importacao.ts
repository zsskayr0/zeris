// Importação de ocorrências pelo modelo do ZERIS (D51). A prévia e as decisões vêm numa vista só (`ImportacaoVista`),
// recalculada pelo servidor a cada leitura; a interface mostra e manda as decisões.
import { queryOptions } from "@tanstack/react-query";
import { api, chamar, ErroApi, ErroDeRede } from "@/api/cliente";
import { nomeDoArquivo } from "@/api/exportacao";
import type { components } from "@/api/schema";

type Esquemas = components["schemas"];

export type Importacao = Esquemas["ImportacaoVista"];
export type ImportacaoResumida = Esquemas["ImportacaoResumida"];
export type LinhaImportada = Esquemas["LinhaImportada"];
export type PessoaImportada = Esquemas["PessoaImportada"];
export type TipoImportado = Esquemas["TipoImportado"];
export type FornecedorImportado = Esquemas["FornecedorImportado"];
export type ModalidadeExtra = Esquemas["ModalidadeExtra"];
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

/** Os bytes do XLSX ou CSV vão direto (não passam por `/arquivos`). 200 = o mesmo arquivo reabriu a importação existente. */
export async function enviarOcorrencias(arquivo: File): Promise<{ importacao: Importacao; reaberta: boolean }> {
  const pedido = api.POST("/api/v1/importacoes/ocorrencias", {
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

export const decidirImportacao = (id: string, pedido: PedidoDecisoes) => chamar(api.PUT("/api/v1/importacoes/{id}/decisoes", { params: { path: { id } }, body: pedido }));
export const aplicarImportacao = (id: string, versao: number, chave: string) =>
  chamar(api.POST("/api/v1/importacoes/{id}/aplicar", { params: { path: { id }, header: { "Idempotency-Key": chave } }, body: { versao } }));
export const cancelarImportacao = (id: string) => chamar(api.POST("/api/v1/importacoes/{id}/cancelar", { params: { path: { id } } })) as unknown as Promise<Importacao>;
/** Desfaz a importação aplicada pelo lote (o id do lote é o da importação); ela volta a "cancelada". */
export const desfazerImportacao = (id: string) => chamar(api.POST("/api/v1/lotes/{id}/desfazer", { params: { path: { id } } }));

async function baixar(caminho: string, nomePadrao: string): Promise<{ arquivo: Blob; nome: string }> {
  let r: Response;
  try {
    r = await globalThis.fetch(new Request(`${globalThis.location?.origin ?? ""}${caminho}`, { credentials: "same-origin" }));
  } catch {
    throw new ErroDeRede();
  }
  if (!r.ok) {
    const e = (await r.json().catch(() => ({}))) as { erro?: string; mensagem?: string };
    throw new ErroApi(r.status, e.erro ?? "desconhecido", e.mensagem ?? `O servidor respondeu ${r.status}.`, e);
  }
  const cabecalho = r.headers.get("Content-Disposition");
  return { arquivo: await r.blob(), nome: cabecalho ? nomeDoArquivo(cabecalho, "csv" as never) : nomePadrao };
}

export const baixarRelatorio = (id: string) => baixar(`/api/v1/importacoes/${encodeURIComponent(id)}/relatorio.csv`, "importacao-ocorrencias.csv");
export const baixarModelo = (formato: "xlsx" | "csv") => baixar(`/api/v1/importacoes/ocorrencias/modelo.${formato}`, `modelo-ocorrencias.${formato}`);
