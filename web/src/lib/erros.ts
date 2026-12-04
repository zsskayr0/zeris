import { ErroApi, ErroDeRede } from "@/api/cliente";

/** Texto de erro de uma ação: a mensagem do servidor, ou a explicação de rede. */
export function mensagemDeErro(e: unknown): string | null {
  if (!e) return null;
  if (e instanceof ErroDeRede) return "Não foi possível falar com o servidor. Nada foi alterado.";
  if (e instanceof ErroApi) return e.message;
  return e instanceof Error ? e.message : "Algo deu errado.";
}
