// Mesclar cadastros duplicados (F1, fatia 4b; só a Direção). A prévia mostra campo a campo e o que será movido; aplicar
// é uma transação só e a duplicada vira lápide. Não há desfazer automático: a prévia é a proteção.
import { api, chamar, type Esquemas } from "@/api/cliente";

export type PreviaMescla = Esquemas["PreviaMescla"];
export type CampoMescla = Esquemas["CampoMescla"];
export type Lado = Esquemas["Lado"];
export type Contagem = Esquemas["Contagem"];

export const consultaPreviaMescla = (sobrevivente_id: string, duplicada_id: string) => ({
  queryKey: ["pessoas", "mescla", sobrevivente_id, duplicada_id] as const,
  queryFn: () => chamar(api.POST("/api/v1/pessoas/mesclar/previa", { body: { sobrevivente_id, duplicada_id } })),
  staleTime: 0,
});

export function mesclar(p: Esquemas["PedidoMescla"], chaveIdempotencia: string) {
  return chamar(api.POST("/api/v1/pessoas/mesclar", { body: p, params: { header: { "Idempotency-Key": chaveIdempotencia } } }));
}
