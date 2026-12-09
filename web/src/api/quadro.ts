// Quadro de equipes (F1, fatia 4a), sobre o contrato gerado (schema.d.ts).
import { keepPreviousData, queryOptions } from "@tanstack/react-query";
import { api, chamar, type Esquemas } from "./cliente";

export type QuadroVista = Esquemas["Quadro"];
export type EquipeQuadro = Esquemas["EquipeQuadro"];
export type MembroQuadro = Esquemas["MembroQuadro"];
export type MovimentoQuadro = Esquemas["MovimentoQuadro"];

export const chavesQuadro = { todos: ["quadro"] as const, em: (em: string) => ["quadro", em] as const };

export const consultaQuadro = (em: string) =>
  queryOptions({
    queryKey: chavesQuadro.em(em),
    queryFn: () => chamar(api.GET("/api/v1/quadro", { params: { query: { em } } })),
    placeholderData: keepPreviousData,
  });

/** Trocar a equipe (escala) ou a líder, com "a partir de" e mudança × correção. Devolve o quadro na data. */
export const moverNoQuadro = (m: MovimentoQuadro, chaveIdempotencia: string) =>
  chamar(api.POST("/api/v1/quadro/movimentos", { body: m, params: { header: { "Idempotency-Key": chaveIdempotencia } } }));
