// Documentos (F1, fatia 3): os bytes de um arquivo para a prévia. A rota é a da fatia 1b (`/documentos/{id}/arquivo`):
// autenticada, `no-store`, e a classe sensível grava o acesso em `acesso_sensivel` no servidor.
import { queryOptions } from "@tanstack/react-query";
import { ErroApi, ErroDeRede } from "./cliente";

export type ArquivoLido = { bytes: ArrayBuffer; mime: string };

const caminhoArquivo = (id: string, versao?: number | null) => `/api/v1/documentos/${encodeURIComponent(id)}/arquivo${versao != null ? `?versao=${versao}` : ""}`;

/** Endereço de download (o servidor manda `Content-Disposition: attachment`). */
export const urlBaixar = (id: string, versao?: number | null) => `${caminhoArquivo(id, versao)}${versao != null ? "&" : "?"}baixar=true`;

/** Os bytes e o tipo, como o servidor os conferiu (bytes mágicos). */
export async function lerArquivo(id: string, versao?: number | null): Promise<ArquivoLido> {
  let r: Response;
  try {
    r = await globalThis.fetch(caminhoArquivo(id, versao), { credentials: "same-origin" });
  } catch {
    throw new ErroDeRede();
  }
  if (!r.ok) {
    const corpo = (await r.json().catch(() => null)) as { erro?: string; mensagem?: string } | null;
    throw new ErroApi(r.status, corpo?.erro ?? "desconhecido", corpo?.mensagem ?? `O servidor respondeu ${r.status}.`, corpo);
  }
  return { bytes: await r.arrayBuffer(), mime: r.headers.get("content-type") ?? "" };
}

export const chavesDocumentos = {
  todas: ["documentos"] as const,
  arquivo: (id: string, versao?: number | null) => ["documentos", "arquivo", id, versao ?? "atual"] as const,
};

/**
 * Bytes para a prévia, só na memória (nada vai para o disco do aparelho: ADR 0014). Ficam um minuto depois de sair da
 * tela, o bastante para o "A classificar" pré-carregar o próximo sem acumular arquivos.
 */
export const consultaArquivo = (id: string, versao?: number | null) =>
  queryOptions({
    queryKey: chavesDocumentos.arquivo(id, versao),
    queryFn: () => lerArquivo(id, versao),
    staleTime: 5 * 60_000,
    gcTime: 60_000,
    retry: false,
  });
