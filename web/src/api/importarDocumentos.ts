// F4, fatia 1: sugestões por pasta de origem, desfazer do lote, importações e o cruzamento atestado × ocorrência.
import { infiniteQueryOptions, queryOptions } from "@tanstack/react-query";
import { api, chamar, type Esquemas } from "@/api/cliente";

export type ItemSugestao = Esquemas["ItemSugestaoPasta"];
export type Importacao = Esquemas["ImportacaoDocumentos"];
export type AtestadoSolto = Esquemas["DocumentoSemOcorrencia"];
export type OcorrenciaSolta = Esquemas["OcorrenciaSemDocumento"];
export type Lado = "documentos" | "ocorrencias";

export const chavesImportarDocumentos = {
  previa: (grupo: string) => ["documentos", "previa-sugestoes", grupo] as const,
  importacoes: ["documentos", "importacoes"] as const,
  cruzamento: (l: Lado) => ["documentos", "cruzamento", l] as const,
};

export const consultaSugestoesDaPasta = (grupo: string) =>
  queryOptions({
    queryKey: chavesImportarDocumentos.previa(grupo),
    queryFn: () => chamar(api.GET("/api/v1/documentos/a-classificar/sugestoes-da-pasta", { params: { query: { grupo } } })),
    gcTime: 0,
  });

export const aceitarSugestoes = (itens: Array<{ id: string; versao: number }>) =>
  chamar(api.POST("/api/v1/documentos/a-classificar/aceitar-sugestoes", { body: { itens } }));

export const desfazerClassificacao = (id: string) => chamar(api.POST("/api/v1/documentos/lotes/{id}/desfazer", { params: { path: { id } } }));

export const ligarAOcorrencia = (id: string, alvo_id: string) =>
  chamar(api.POST("/api/v1/documentos/{id}/ligacoes", { params: { path: { id } }, body: { alvo_tipo: "ocorrencia", alvo_id } }));

export const consultaImportacoes = queryOptions({
  queryKey: chavesImportarDocumentos.importacoes,
  queryFn: () => chamar(api.GET("/api/v1/documentos/importacoes")),
});

export const consultaCruzamento = (lado: Lado) =>
  infiniteQueryOptions({
    queryKey: chavesImportarDocumentos.cruzamento(lado),
    queryFn: ({ pageParam }) => chamar(api.GET("/api/v1/documentos/cruzamento", { params: { query: { lado, limite: 100, ...(pageParam ? { cursor: pageParam } : {}) } } })),
    initialPageParam: "",
    getNextPageParam: (ultima) => ultima.proximo_cursor ?? undefined,
  });
