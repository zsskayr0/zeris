// Servidor falso para testes: substitui o `fetch` global por respostas por "MÉTODO /caminho".
import { vi } from "vitest";
import { casarRota } from "./pessoas-ficticias";

export type Resposta = { status: number; corpo?: unknown };
export type Rotas = Record<string, (req: Request, params: Record<string, string>) => Resposta | Promise<Resposta>>;

export function servidorFalso(rotas: Rotas) {
  const chamadas: string[] = [];
  const fetchFalso = vi.fn(async (entrada: RequestInfo | URL, init?: RequestInit) => {
    const req =
      entrada instanceof Request ? entrada : new Request(new URL(String(entrada), "http://localhost:3000"), init);
    const chave = `${req.method} ${new URL(req.url).pathname}`;
    chamadas.push(chave);
    // Chave exata ("GET /api/v1/eu") ou com segmentos variáveis ("GET /api/v1/pessoas/:id").
    const rota = casarRota(rotas, req.method, new URL(req.url).pathname);
    const r: Resposta = rota
      ? await rota.manipulador(req, rota.params)
      : { status: 404, corpo: { erro: "nao_encontrado", mensagem: "Não encontrado." } };
    const corpo = r.status === 204 || r.corpo === undefined ? null : JSON.stringify(r.corpo);
    return new Response(corpo, { status: r.status, headers: { "content-type": "application/json" } });
  });
  vi.stubGlobal("fetch", fetchFalso);
  return chamadas;
}

export const pronto = () => ({ status: 200, corpo: { banco: true, disco: true } });
export const semSessao = () => ({ status: 401, corpo: { erro: "nao_autenticado", mensagem: "Entre com seu login e senha." } });

export function usuario(papel: "direcao" | "administrativo" | "consulta", trocar_senha = false) {
  const capacidades = { administrar_plataforma: papel === "direcao", editar_dados: papel !== "consulta", conceder_ajuste: papel === "direcao" };
  return { id: `u-${papel}`, login: papel, nome: "Pessoa Sintética", papel, trocar_senha, capacidades };
}

export const instalacao = (nome_instituicao: string | null = "Casa Sintética") => () => ({
  status: 200,
  corpo: { configurada: nome_instituicao !== null, nome_instituicao },
});

export const erro = (status: number, codigo: string, mensagem: string) => () => ({
  status,
  corpo: { erro: codigo, mensagem },
});
