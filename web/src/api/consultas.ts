import { queryOptions } from "@tanstack/react-query";
import { api, chamar, eErroApi, type UsuarioSessao } from "./cliente";

export const chaves = {
  eu: ["eu"] as const,
  minhasSessoes: ["eu", "sessoes"] as const,
  instalacao: ["instalacao"] as const,
  convite: (token: string) => ["convite", token] as const,
  usuarios: ["usuarios"] as const,
  sessoesDoUsuario: (id: string) => ["usuarios", id, "sessoes"] as const,
  convites: ["convites"] as const,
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

export const consultaMinhasSessoes = queryOptions({
  queryKey: chaves.minhasSessoes,
  queryFn: () => chamar(api.GET("/api/v1/eu/sessoes")),
});

/** Pública: decide entre a configuração inicial e o login, e dá o nome da instituição à tela de entrada. */
export const consultaInstalacao = queryOptions({
  queryKey: chaves.instalacao,
  queryFn: () => chamar(api.GET("/api/v1/instalacao")),
  staleTime: 5 * 60_000,
});

/**
 * Dados de um link de convite ou de redefinição. Cada falha conta no limitador do servidor (5 por token),
 * então a consulta não se repete sozinha.
 */
export function consultaConvite(token: string) {
  return queryOptions({
    queryKey: chaves.convite(token),
    queryFn: () => chamar(api.POST("/api/v1/convites/consultar", { body: { token } })),
    staleTime: Number.POSITIVE_INFINITY,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
  });
}

export const consultaUsuarios = queryOptions({
  queryKey: chaves.usuarios,
  queryFn: () => chamar(api.GET("/api/v1/usuarios")),
});

export function consultaSessoesDoUsuario(id: string) {
  return queryOptions({
    queryKey: chaves.sessoesDoUsuario(id),
    queryFn: () => chamar(api.GET("/api/v1/usuarios/{id}/sessoes", { params: { path: { id } } })),
  });
}

export const consultaConvites = queryOptions({
  queryKey: chaves.convites,
  queryFn: () => chamar(api.GET("/api/v1/convites")),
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
