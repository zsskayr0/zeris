// Documentos (F1, fatia 3): os bytes de um arquivo para a prévia. A rota é a da fatia 1b (`/documentos/{id}/arquivo`):
// autenticada, `no-store`, e a classe sensível grava o acesso em `acesso_sensivel` no servidor.
import { queryOptions } from "@tanstack/react-query";
import { api, chamar, ErroApi, ErroDeRede, type Esquemas } from "./cliente";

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

// ── Fatia 3: captura, "A classificar" e acervo ───────────────────────────────────────────────────────────────────────

export type DocumentoVista = Esquemas["DocumentoVista"];
export type ArquivoEnviado = Esquemas["ArquivoEnviado"];
export type NovoAtestado = Esquemas["NovoAtestado"];
export type AtestadoCriado = Esquemas["AtestadoCriado"];
export type NovoAClassificar = Esquemas["NovoAClassificar"];
export type FilaAClassificar = Esquemas["FilaAClassificar"];
export type Sugestoes = Esquemas["Sugestoes"];
export type Classificacao = Esquemas["Classificacao"];
export type LigacaoClassificacao = Esquemas["LigacaoClassificacao"];
export type RefDuplicata = Esquemas["RefDuplicata"];
export type ResultadoItem = Esquemas["ResultadoItem"];
export type EstadoDocumento = Esquemas["EstadoDocumento"];
export type OrigemDocumento = Esquemas["OrigemDocumento"];
export type FiltroValidade = Esquemas["FiltroValidade"];
export type SituacaoPessoaFiltro = Esquemas["SituacaoPessoaFiltro"];
export type AlteracaoDocumento = Esquemas["AlteracaoDocumento"];

/**
 * Envia os bytes com progresso (0 a 1). `fetch` não informa o progresso do envio; por isso, XHR. Sem conexão: `ErroDeRede`;
 * resposta de erro: `ErroApi` com o corpo do servidor.
 */
export function enviarComProgresso(arquivo: Blob, aoProgredir?: (fracao: number) => void, sinal?: AbortSignal): Promise<ArquivoEnviado> {
  return new Promise((resolver, rejeitar) => {
    const xhr = new XMLHttpRequest();
    xhr.open("POST", "/api/v1/arquivos");
    xhr.withCredentials = true;
    xhr.setRequestHeader("Content-Type", "application/octet-stream");
    xhr.upload.onprogress = (e) => e.lengthComputable && aoProgredir?.(e.loaded / e.total);
    xhr.onerror = () => rejeitar(new ErroDeRede());
    xhr.onabort = () => rejeitar(new ErroDeRede());
    xhr.onload = () => {
      let corpo: unknown = null;
      try {
        corpo = JSON.parse(xhr.responseText);
      } catch {
        /* corpo vazio ou não JSON */
      }
      if (xhr.status >= 200 && xhr.status < 300) return resolver(corpo as ArquivoEnviado);
      const c = corpo as { erro?: string; mensagem?: string } | null;
      rejeitar(new ErroApi(xhr.status, c?.erro ?? "desconhecido", c?.mensagem ?? `O servidor respondeu ${xhr.status}.`, corpo));
    };
    sinal?.addEventListener("abort", () => xhr.abort());
    xhr.send(arquivo);
  });
}

const chave = (k: string) => ({ header: { "Idempotency-Key": k } });
const doc = (id: string) => ({ path: { id } });

export const criarAtestado = (a: NovoAtestado, k: string) => chamar(api.POST("/api/v1/atestados", { params: chave(k), body: a }));
export const criarAClassificar = (d: NovoAClassificar, k: string) => chamar(api.POST("/api/v1/documentos/a-classificar", { params: chave(k), body: d }));
export const lerDocumento = (id: string) => chamar(api.GET("/api/v1/documentos/{id}", { params: doc(id) }));
export const classificar = (id: string, c: Classificacao) => chamar(api.POST("/api/v1/documentos/{id}/classificar", { params: doc(id), body: c }));
export const aplicarSelecionados = (ids: string[], a: { pessoa_id?: string | null; categoria_id?: string | null }) =>
  chamar(api.POST("/api/v1/documentos/a-classificar/aplicar", { body: { ids, ...a } }));
export const foraDeEscopo = (id: string, versao: number) => chamar(api.POST("/api/v1/documentos/{id}/fora-de-escopo", { params: doc(id), body: { versao } }));
export const descartar = (id: string, versao: number, motivo: string) =>
  chamar(api.POST("/api/v1/documentos/{id}/descartar", { params: doc(id), body: { versao, motivo } }));
export const descartarDuplicata = (id: string, versao: number) =>
  chamar(api.POST("/api/v1/documentos/{id}/descartar-duplicata", { params: doc(id), body: { versao } }));
export const manterDuplicata = (id: string, versao: number) => chamar(api.POST("/api/v1/documentos/{id}/manter-duplicata", { params: doc(id), body: { versao } }));
export const alterarDocumento = (id: string, a: AlteracaoDocumento) => chamar(api.PATCH("/api/v1/documentos/{id}", { params: doc(id), body: a }));
export const paraLixeira = (id: string, versao: number) => chamar(api.POST("/api/v1/documentos/{id}/lixeira", { params: doc(id), body: { versao } }));
export const restaurar = (id: string, versao: number) => chamar(api.POST("/api/v1/documentos/{id}/restaurar", { params: doc(id), body: { versao } }));
export const substituirArquivo = (id: string, versao: number, sha256: string, nome_original: string | null) =>
  chamar(api.POST("/api/v1/documentos/{id}/versoes", { params: doc(id), body: { versao, arquivo_sha256: sha256, nome_original } }));

export type FiltrosAcervo = {
  categoria_id?: string;
  pessoa_id?: string;
  situacao?: SituacaoPessoaFiltro;
  validade?: FiltroValidade;
  origem?: OrigemDocumento;
  estado?: EstadoDocumento;
  busca?: string;
};

export const chavesFila = {
  fila: (grupo?: string) => ["documentos", "a-classificar", grupo ?? "todos"] as const,
  total: ["documentos", "a-classificar", "total"] as const,
  sugestoes: (id: string) => ["documentos", "sugestoes", id] as const,
  acervo: (f: FiltrosAcervo) => ["documentos", "acervo", f] as const,
  documento: (id: string) => ["documentos", "um", id] as const,
};

/** A fila inteira, até 200 (a casa tem dezenas, não milhares; o cursor fica para quando precisar). */
export const consultaFila = queryOptions({
  queryKey: chavesFila.fila(),
  queryFn: () => chamar(api.GET("/api/v1/documentos/a-classificar", { params: { query: { limite: 200 } } })),
});

/** Só o total, para o contador do menu. */
export const consultaTotalAClassificar = queryOptions({
  queryKey: chavesFila.total,
  queryFn: async () => (await chamar(api.GET("/api/v1/documentos/a-classificar", { params: { query: { limite: 1 } } }))).total,
  staleTime: 30_000,
  refetchInterval: 60_000,
});

/** Sugestões sem IA; com `pessoaId`, as ocorrências sugeridas são as dessa pessoa. */
export const consultaSugestoes = (id: string, pessoaId?: string) =>
  queryOptions({
    queryKey: [...chavesFila.sugestoes(id), pessoaId ?? ""] as const,
    queryFn: () => chamar(api.GET("/api/v1/documentos/{id}/sugestoes", { params: { path: { id }, query: pessoaId ? { pessoa_id: pessoaId } : {} } })),
    staleTime: 5 * 60_000,
  });

const semVazios = (f: FiltrosAcervo) => Object.fromEntries(Object.entries(f).filter(([, v]) => v !== undefined && v !== "")) as FiltrosAcervo;

export const consultaAcervo = (f: FiltrosAcervo) =>
  queryOptions({
    queryKey: chavesFila.acervo(semVazios(f)),
    queryFn: () => chamar(api.GET("/api/v1/documentos", { params: { query: { ...semVazios(f), limite: 500 } } })),
    placeholderData: (anterior) => anterior,
  });

export const consultaDocumento = (id: string) => queryOptions({ queryKey: chavesFila.documento(id), queryFn: () => lerDocumento(id) });

/** Rótulos de origem (como o servidor agrupa). */
export const ROTULO_ORIGEM = {
  upload: "Enviado pelo computador",
  celular: "Câmera do celular",
  compartilhamento: "Compartilhado pelo celular",
  importacao_drive: "Importado do Drive",
} as const satisfies Record<OrigemDocumento, string>;
