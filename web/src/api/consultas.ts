import { queryOptions } from "@tanstack/react-query";
import { api, chamar, eErroApi, type UsuarioSessao } from "./cliente";

export const chaves = {
  eu: ["eu"] as const,
  protecao: ["sistema", "protecao"] as const,
  estado: ["sistema", "estado"] as const,
};

/** Usuário da sessão, ou `null` sem sessão válida. */
export const consultaEu = queryOptions({
  queryKey: chaves.eu,
  queryFn: async (): Promise<UsuarioSessao | null> => {
    try {
      return await chamar(api.GET("/api/v1/eu"));
    } catch (e) {
      if (eErroApi(e, 401)) return null;
      throw e;
    }
  },
  staleTime: 60_000,
});

export const consultaProtecao = queryOptions({
  queryKey: chaves.protecao,
  queryFn: () => chamar(api.GET("/api/v1/sistema/protecao")),
  refetchInterval: 60_000,
});

export const consultaEstado = queryOptions({
  queryKey: chaves.estado,
  queryFn: () => chamar(api.GET("/api/v1/sistema/estado")),
});
