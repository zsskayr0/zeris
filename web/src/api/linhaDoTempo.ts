import { queryOptions } from "@tanstack/react-query";
import { api, chamar, type Esquemas } from "./cliente";

export type EventoLinhaDoTempo = Esquemas["EventoLinhaDoTempo"];
export type TipoEvento = Esquemas["TipoEvento"];

export type PessoaFaixas = Esquemas["PessoaFaixas"];

export type FiltroLinhaDoTempo = {
  de?: string | undefined;
  ate?: string | undefined;
  tipos?: string[] | undefined;
  departamento?: string | undefined;
  pessoa?: string | undefined;
  pagina?: number | undefined;
  porPagina?: number | undefined;
};

/** `GET /linha-do-tempo`: a trajetória de todos (ou de uma pessoa), do mais recente para o mais antigo. */
export const consultaLinhaDoTempo = (f: FiltroLinhaDoTempo) =>
  queryOptions({
    queryKey: ["linha-do-tempo", f] as const,
    queryFn: () =>
      chamar(
        api.GET("/api/v1/linha-do-tempo", {
          params: {
            query: {
              ...(f.de ? { de: f.de } : {}),
              ...(f.ate ? { ate: f.ate } : {}),
              ...(f.tipos?.length ? { tipos: f.tipos.join(",") } : {}),
              ...(f.departamento ? { departamento: f.departamento } : {}),
              ...(f.pessoa ? { pessoa: f.pessoa } : {}),
              pagina: f.pagina ?? 1,
              por_pagina: f.porPagina ?? 50,
            },
          },
        }),
      ),
    staleTime: 30_000,
  });

/** `GET /linha-do-tempo/faixas`: os intervalos de cada pessoa (vínculo, cargo, escala, férias, afastamento), por nome. */
export const consultaFaixas = (f: Omit<FiltroLinhaDoTempo, "pagina" | "porPagina">) =>
  queryOptions({
    queryKey: ["linha-do-tempo", "faixas", f] as const,
    queryFn: () =>
      chamar(
        api.GET("/api/v1/linha-do-tempo/faixas", {
          params: {
            query: {
              ...(f.de ? { de: f.de } : {}),
              ...(f.ate ? { ate: f.ate } : {}),
              ...(f.tipos?.length ? { tipos: f.tipos.join(",") } : {}),
              ...(f.departamento ? { departamento: f.departamento } : {}),
              ...(f.pessoa ? { pessoa: f.pessoa } : {}),
            },
          },
        }),
      ),
    staleTime: 30_000,
  });
