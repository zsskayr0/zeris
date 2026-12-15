// Exportação da lista de Pessoas (F1, fatia 4b): CSV ou XLSX das colunas pedidas, com os filtros da lista. Colunas de
// classe não-geral só com `sensiveis=true` (o servidor registra o acesso); sem isso, 422 `coluna_sensivel_nao_marcada`.
import { api, ErroApi, ErroDeRede, type Esquemas } from "@/api/cliente";
import type { FiltrosPessoas } from "@/api/pessoas";

export type Formato = Esquemas["Formato"];

export type PedidoExportacao = { formato: Formato; colunas: string[]; sensiveis: boolean; filtros: FiltrosPessoas };

/** Nome do arquivo do `Content-Disposition` (`filename*=UTF-8''…` ou `filename="…"`). */
export function nomeDoArquivo(cabecalho: string | null, formato: Formato): string {
  const utf8 = cabecalho?.match(/filename\*=UTF-8''([^;]+)/i)?.[1];
  if (utf8) return decodeURIComponent(utf8);
  const simples = cabecalho?.match(/filename="?([^";]+)"?/i)?.[1];
  return simples ?? `pessoas.${formato}`;
}

/** Baixa o arquivo (fetch → blob), para tratar 403/422 na tela em vez de baixar um JSON de erro. */
export async function exportarPessoas(p: PedidoExportacao): Promise<{ arquivo: Blob; nome: string }> {
  const { filtros: f } = p;
  const pedir = () =>
    api.GET("/api/v1/pessoas/exportar", {
      params: {
        query: {
          formato: p.formato,
          coluna: p.colunas,
          ...(p.sensiveis ? { sensiveis: true } : {}),
          visao: f.visao,
          ...(f.em ? { em: f.em } : {}),
          ...(f.busca ? { busca: f.busca } : {}),
          ...(f.vinculo?.length ? { vinculo: f.vinculo } : {}),
          ...(f.equipe?.length ? { equipe: f.equipe } : {}),
          ...(f.situacao?.length ? { situacao: f.situacao } : {}),
        },
      },
      parseAs: "blob",
    });
  let r: Awaited<ReturnType<typeof pedir>>;
  try {
    r = await pedir();
  } catch {
    throw new ErroDeRede();
  }
  if (!r.response.ok) {
    const e = r.error as Partial<Esquemas["CorpoErro"]> | undefined;
    throw new ErroApi(r.response.status, e?.erro ?? "desconhecido", e?.mensagem ?? `O servidor respondeu ${r.response.status}.`, r.error);
  }
  return { arquivo: r.data as unknown as Blob, nome: nomeDoArquivo(r.response.headers.get("Content-Disposition"), p.formato) };
}

/** GET de um arquivo gerado pelo servidor; 4xx vira `ErroApi`, não um JSON baixado. O nome vem do cabeçalho. */
export async function baixarArquivo(caminho: string): Promise<{ arquivo: Blob; nome: string }> {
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
  return { arquivo: await r.blob(), nome: nomeDoArquivo(r.headers.get("Content-Disposition"), "csv") };
}

/** Entrega o arquivo ao navegador como download. */
export function salvarArquivo(arquivo: Blob, nome: string) {
  const url = URL.createObjectURL(arquivo);
  const a = document.createElement("a");
  a.href = url;
  a.download = nome;
  document.body.append(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}
