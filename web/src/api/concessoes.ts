// Concessões da administração (F3, fatia 5; D46): perdoar dia, ± dias e valor final. O servidor calcula e guarda; a
// tela só pede, mostra e revoga. Quem pode é `eu.capacidades.conceder_ajuste`.
import { type QueryClient, queryOptions } from "@tanstack/react-query";
import { api, chamar, type Esquemas } from "@/api/cliente";

export type NovaConcessao = Esquemas["NovaConcessao"];
export type ConcessaoAplicada = Esquemas["ConcessaoAplicada"];
export type AlcanceAbono = Esquemas["AlcanceAbono"];

export const ROTULO_ALCANCE: Record<AlcanceAbono, string> = { beneficios: "Benefícios", folha: "Folha", ambos: "Ambos" };

/** Todas (inclui revogadas). O perdão não tem competência, por isso sem filtro. */
export const consultaConcessoes = queryOptions({
  queryKey: ["concessoes"] as const,
  queryFn: () => chamar(api.GET("/api/v1/concessoes")),
});

/** O perdão vigente de uma ocorrência. */
export const perdaoDe = (lista: Esquemas["Concessao"][] | undefined, ocorrencia: string) =>
  lista?.find((c) => c.tipo === "abono" && !c.revogada_em && c.ocorrencia_id === ocorrencia);

export const conceder = (body: NovaConcessao, chave: string) =>
  chamar(api.POST("/api/v1/concessoes", { params: { header: { "Idempotency-Key": chave } }, body }));

export const revogarConcessao = (id: string, motivo: string, chave: string) =>
  chamar(api.POST("/api/v1/concessoes/{id}/revogar", { params: { path: { id }, header: { "Idempotency-Key": chave } }, body: { motivo } }));

/** Uma concessão mexe em quase tudo que mostra valor: relê. */
export function relerAposConcessao(qc: QueryClient) {
  for (const k of [["concessoes"], ["apuracao"], ["fechamento"], ["folha"], ["ocorrencias"], ["pessoas"]]) void qc.invalidateQueries({ queryKey: k });
}
