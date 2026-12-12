// Calendário da escala e troca de plantão (F2, fatia 2), no contrato gerado (16ad32b). Quem trabalha é regra do
// servidor (escala + exceções, a mesma em Agora, /escala/{dia} e aqui): a tela só mostra.
import { queryOptions } from "@tanstack/react-query";
import { api, chamar, type Esquemas } from "@/api/cliente";

export type CalendarioMes = Esquemas["CalendarioMes"];
export type DiaCalendario = Esquemas["DiaCalendario"];
export type DiaDaPessoa = Esquemas["DiaDaPessoa"];
export type PedidoTroca = Esquemas["PedidoTroca"];
export type PreviaTroca = Esquemas["PreviaTroca"];
export type PernaTroca = Esquemas["PernaTroca"];
export type AvisoTroca = Esquemas["AvisoTroca"];
export type TrocaGravada = Esquemas["TrocaGravada"];

export type FiltroCalendario = { competencia: string; equipe_id?: string | undefined; pessoa_id?: string | undefined };

export const chavesCalendario = { todos: ["escala", "calendario"] as const, mes: (f: FiltroCalendario) => ["escala", "calendario", f] as const };

export const consultaCalendario = (f: FiltroCalendario) =>
  queryOptions({
    queryKey: chavesCalendario.mes(f),
    queryFn: () =>
      chamar(
        api.GET("/api/v1/escala/calendario", {
          params: { query: { competencia: f.competencia, ...(f.equipe_id ? { equipe_id: f.equipe_id } : {}), ...(f.pessoa_id ? { pessoa_id: f.pessoa_id } : {}) } },
        }),
      ),
  });

/** Prévia da troca: as pernas e os avisos, sem gravar. Aviso nunca bloqueia; o 422 diz o que impede. */
export const previaTroca = (p: PedidoTroca) => chamar(api.POST("/api/v1/escala/trocas/previa", { body: p }));
export const registrarTroca = (p: PedidoTroca, chave: string) =>
  chamar(api.POST("/api/v1/escala/trocas", { body: p, params: { header: { "Idempotency-Key": chave } } }));
