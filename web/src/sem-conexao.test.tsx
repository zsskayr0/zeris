// Abrir o ZERIS sem servidor (a casca da PWA abre sempre): estados de conexão distintos e nenhum dado na tela.
import { createMemoryHistory } from "@tanstack/react-router";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { App, criarApp } from "@/app";
import { pronto, semSessao, servidorFalso } from "@/teste/servidor";

function abrir(caminho: string) {
  const app = criarApp(createMemoryHistory({ initialEntries: [caminho] }));
  render(<App app={app} />);
  return app;
}

const semResposta = () => {
  throw new TypeError("Failed to fetch");
};

describe("abrir sem conexão", () => {
  it("servidor inacessível: tela cheia explica e, quando volta, segue para o login", async () => {
    let ligado = false;
    servidorFalso({
      "GET /health/ready": () => (ligado ? pronto() : semResposta()),
      "GET /api/v1/eu": () => (ligado ? semSessao() : semResposta()),
      "GET /api/v1/instalacao": () => (ligado ? { status: 200, corpo: { configurada: true, nome_instituicao: null } } : semResposta()),
    });
    abrir("/");
    expect(await screen.findByRole("heading", { name: "Não foi possível chegar ao servidor." }, { timeout: 5000 })).toBeInTheDocument();
    expect(screen.getByText("Confira se o Tailscale está ligado neste aparelho.")).toBeInTheDocument();
    expect(screen.getByText("Os dados aparecem quando a conexão voltar.")).toBeInTheDocument();
    // A faixa do topo não repete a mesma mensagem enquanto a tela cheia aparece.
    expect(screen.getAllByText("Não foi possível chegar ao servidor.")).toHaveLength(1);

    ligado = true;
    await userEvent.setup().click(screen.getByRole("button", { name: "Tentar de novo" }));
    expect(await screen.findByRole("button", { name: "Entrar" }, { timeout: 5000 })).toBeInTheDocument();
    expect(screen.queryByText("Não foi possível chegar ao servidor.")).not.toBeInTheDocument();
  }, 15_000);

  it("aparelho sem internet diz isso, e não culpa o servidor", async () => {
    vi.spyOn(navigator, "onLine", "get").mockReturnValue(false);
    servidorFalso({ "GET /health/ready": semResposta, "GET /api/v1/eu": semResposta, "GET /api/v1/instalacao": semResposta });
    abrir("/");
    expect(await screen.findByRole("heading", { name: "Sem internet neste aparelho." }, { timeout: 5000 })).toBeInTheDocument();
    expect(screen.getByText("Confira o Wi-Fi ou os dados móveis.")).toBeInTheDocument();
    expect(screen.queryByText(/Tailscale/)).not.toBeInTheDocument();
  }, 15_000);

  it("proxy respondendo 502 no lugar do ZERIS: servidor fora do ar desde a hora da primeira falha", async () => {
    const proxy = () => ({ status: 502 });
    servidorFalso({ "GET /health/ready": proxy, "GET /api/v1/eu": proxy, "GET /api/v1/instalacao": proxy });
    abrir("/");
    expect(await screen.findByRole("heading", { name: /^O servidor está fora do ar desde / }, { timeout: 5000 })).toBeInTheDocument();
    expect(screen.getByText("Tentando de novo a cada 15 segundos.")).toBeInTheDocument();
    expect(screen.queryByText(/Algo deu errado/)).not.toBeInTheDocument();
  }, 15_000);
});
