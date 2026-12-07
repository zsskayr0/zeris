// Cliente da API gerado do contrato OpenAPI (schema.d.ts). Nenhum tipo de resposta é digitado à mão.
import createClient from "openapi-fetch";
import type { components, paths } from "./schema";

export type Esquemas = components["schemas"];
export type UsuarioSessao = Esquemas["UsuarioSessao"];
export type Papel = Esquemas["Papel"];
export type Protecao = Esquemas["Protecao"];
export type EstadoSistema = Esquemas["EstadoSistema"];
export type Instalacao = Esquemas["Instalacao"];
export type InfoLink = Esquemas["InfoLink"];
export type LinkCriado = Esquemas["LinkCriado"];
export type UsuarioResumo = Esquemas["UsuarioResumo"];
export type ConvitePendente = Esquemas["ConvitePendente"];
export type Aparelho = Esquemas["Aparelho"];

/** A API respondeu com erro (corpo `CorpoErro`). */
export class ErroApi extends Error {
  constructor(
    readonly status: number,
    readonly codigo: string,
    mensagem: string,
    /** Corpo inteiro da resposta (ex.: `ConflitoCampo`, com o valor atual e quem alterou). */
    readonly corpo?: unknown,
  ) {
    super(mensagem);
    this.name = "ErroApi";
  }
}

/** A requisição nem chegou ao servidor (sem internet, Tailscale desligado, servidor parado). */
export class ErroDeRede extends Error {
  constructor() {
    super("Não foi possível falar com o servidor.");
    this.name = "ErroDeRede";
  }
}

export const api = createClient<paths>({
  baseUrl: globalThis.location?.origin ?? "",
  credentials: "same-origin",
  // Resolve o `fetch` a cada chamada (os testes o substituem depois de importar o módulo).
  fetch: (req) => globalThis.fetch(req),
});

type Resultado<T> = { data?: T; error?: unknown; response: Response };

/** Desembrulha a resposta do openapi-fetch em dado ou exceção tipada. */
export async function chamar<T>(pedido: Promise<Resultado<T>>): Promise<T> {
  let r: Resultado<T>;
  try {
    r = await pedido;
  } catch {
    throw new ErroDeRede();
  }
  if (r.response.ok) return r.data as T;
  const corpo = r.error as Partial<Esquemas["CorpoErro"]> | undefined;
  throw new ErroApi(
    r.response.status,
    corpo?.erro ?? "desconhecido",
    corpo?.mensagem ?? `O servidor respondeu ${r.response.status}.`,
    r.error,
  );
}

export function eErroApi(e: unknown, status?: number, codigo?: string): e is ErroApi {
  return (
    e instanceof ErroApi && (status === undefined || e.status === status) && (codigo === undefined || e.codigo === codigo)
  );
}
