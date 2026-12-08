// Captura (F1, fatia 3): o que chega pelo Compartilhar → ZERIS é lido do cache à parte e apagado ao descartar.
// Só arquivos fictícios.
import { createMemoryHistory } from "@tanstack/react-router";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App, criarApp } from "@/app";
import { apagarCompartilhado, CACHE_COMPARTILHADO, idValido, lerCompartilhado } from "@/lib/compartilhado";
import { pronto, servidorFalso, usuario } from "@/teste/servidor";

/** Cache Storage falso, com o formato que o service worker grava. */
function cachesFalsos(entradas: Record<string, Response>) {
  const guardados = new Map(Object.entries(entradas).map(([caminho, r]) => [`http://localhost:3000${caminho}`, r]));
  const abertos: string[] = [];
  vi.stubGlobal("caches", {
    open: async (nome: string) => {
      abertos.push(nome);
      return {
        keys: async () => [...guardados.keys()].map((u) => new Request(u)),
        match: async (p: Request) => guardados.get(p.url)?.clone(),
        delete: async (p: Request) => guardados.delete(p.url),
      };
    },
  });
  return { guardados, abertos };
}

const guardado = (corpo: string, tipo: string, nome: string) =>
  new Response(corpo, { headers: { "content-type": tipo, "x-zeris-nome": encodeURIComponent(nome), "x-zeris-quando": String(Date.now()) } });

function abrir(caminho: string) {
  servidorFalso({
    "GET /health/ready": pronto,
    "GET /api/v1/eu": () => ({ status: 200, corpo: { ...usuario("direcao"), foto: null } }),
    "GET /api/v1/sistema/protecao": () => ({ status: 200, corpo: { situacao: "em_dia", protegido_ate: null } }),
  });
  const app = criarApp(createMemoryHistory({ initialEntries: [caminho] }));
  render(<App app={app} />);
  return app;
}

afterEach(() => vi.unstubAllGlobals());

describe("arquivos compartilhados", () => {
  it("lê na ordem em que vieram, só do id pedido, e apaga só esse id", async () => {
    const { guardados, abertos } = cachesFalsos({
      "/compartilhado/abc-1/1": guardado("dois", "image/png", "página 2.png"),
      "/compartilhado/abc-1/0": guardado("um", "image/jpeg", "foto.jpg"),
      "/compartilhado/outro-9/0": guardado("x", "image/jpeg", "x.jpg"),
    });
    const arquivos = await lerCompartilhado("abc-1");
    expect(arquivos.map((a) => [a.name, a.type])).toEqual([
      ["foto.jpg", "image/jpeg"],
      ["página 2.png", "image/png"],
    ]);
    expect(await arquivos[1]!.text()).toBe("dois");
    expect(abertos).toEqual([CACHE_COMPARTILHADO]);
    await apagarCompartilhado("abc-1");
    expect([...guardados.keys()]).toEqual(["http://localhost:3000/compartilhado/outro-9/0"]);
  });

  it("id fora do formato não abre o cache", async () => {
    const { abertos } = cachesFalsos({});
    for (const id of [undefined, "", "vazio", "../x", "a-b/c"]) expect(idValido(id)).toBe(false);
    expect(await lerCompartilhado("../../api")).toEqual([]);
    expect(abertos).toEqual([]);
  });
});

describe("tela de captura", () => {
  it("compartilhado: mostra as páginas; Descartar apaga do aparelho", async () => {
    const user = userEvent.setup();
    const { guardados } = cachesFalsos({
      "/compartilhado/abc-1/0": guardado("um", "image/jpeg", "foto.jpg"),
      "/compartilhado/abc-1/1": guardado("dois", "application/pdf", "exame.pdf"),
    });
    const app = abrir("/capturar?compartilhado=abc-1");
    expect(await screen.findByRole("heading", { name: "Enviar documento" })).toBeInTheDocument();
    expect(await screen.findByText("2 páginas")).toBeInTheDocument();
    expect(screen.getByText(/1\. foto\.jpg/)).toBeInTheDocument();
    expect(screen.getByText(/2\. exame\.pdf/)).toBeInTheDocument();
    // Veio do compartilhamento: o original continua no aparelho, então não há o aviso da câmera.
    expect(screen.queryByText(/não está salva em lugar nenhum/)).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Tirar a página 1" }));
    expect(screen.getByText("1 página")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Descartar" }));
    expect(await screen.findByRole("button", { name: "Tirar foto" })).toBeInTheDocument();
    expect(guardados.size).toBe(0);
    expect(app.router.state.location.search).toEqual({});
  });

  it("atalho Atestado: foto da câmera avisa que ainda não está salva", async () => {
    const user = userEvent.setup();
    cachesFalsos({});
    abrir("/capturar?modo=atestado");
    expect(await screen.findByRole("heading", { name: "Atestado" })).toBeInTheDocument();
    const entradas = screen.getAllByTestId("entrada-arquivo");
    expect(entradas[0]).toHaveAttribute("capture", "environment");
    await user.upload(entradas[0]!, new File(["foto"], "camera.jpg", { type: "image/jpeg" }));
    expect(await screen.findByText("1 página")).toBeInTheDocument();
    expect(screen.getByText("Esta foto ainda não está salva em lugar nenhum.")).toBeInTheDocument();
  });

  it("compartilhamento vazio ou já apagado: diz que nada chegou", async () => {
    cachesFalsos({});
    abrir("/capturar?compartilhado=vazio");
    expect(await screen.findByText("Nada chegou do compartilhamento")).toBeInTheDocument();
  });
});
