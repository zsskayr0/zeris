// Alteração em lote (F1, fatia 4b): prévia (não grava) → aplicar (uma transação, idempotente) → desfazer (D17).
import { api, chamar, type Esquemas } from "@/api/cliente";

export type AlteracaoLote = Esquemas["AlteracaoLote"];
export type CampoLote = AlteracaoLote["campo"];
export type ItemPrevia = Esquemas["ItemPrevia"];
export type AvisoLote = Esquemas["Aviso"];
export type ResultadoLote = Esquemas["ResultadoLote"];
export type ItemResultado = Esquemas["ItemResultado"];

/** Alvos: ids das pessoas (campo `pessoa`) ou dos vínculos (os demais). */
export function previaLote(alteracao: AlteracaoLote, alvos: string[]) {
  return chamar(api.POST("/api/v1/lotes/previa", { body: { alteracao, alvos } }));
}

/** Manda a `versao` de cada item na prévia: o que mudou desde então volta `conflito` e os outros gravam. */
export function aplicarLote(alteracao: AlteracaoLote, itens: Array<{ id: string; versao: number }>, chaveIdempotencia: string) {
  return chamar(api.POST("/api/v1/lotes", { body: { alteracao, itens }, params: { header: { "Idempotency-Key": chaveIdempotencia } } }));
}

/** 409 `lote_editado_depois` (com os nomes na mensagem) se algum item foi editado depois do lote. */
export function desfazerLote(loteId: string) {
  return chamar(api.POST("/api/v1/lotes/{id}/desfazer", { params: { path: { id: loteId } } }));
}

export const TEXTO_AVISO: Record<AvisoLote, string> = {
  desligado: "Não está ativa nesta data.",
  agendada_depois: "Já tem mudança agendada depois desta data.",
  campo_sensivel: "Campo sensível: o acesso fica registrado.",
};
