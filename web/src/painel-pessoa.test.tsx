// Pessoas › painel ao lado: abre na linha, troca, fecha (botão e Esc) e fica na URL. Só dados fictícios.
import { createMemoryHistory } from "@tanstack/react-router";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App, criarApp } from "@/app";
import { criarBancoOcorrencias, rotasOcorrencias } from "@/teste/ocorrencias-ficticias";
import { criarBanco, rotasPessoas } from "@/teste/pessoas-ficticias";
import { pronto, servidorFalso, usuario } from "@/teste/servidor";

const HOJE = "2026-12-07";

function abrir(caminho = "/pessoas", { estreita = false } = {}) {
  vi.stubGlobal("matchMedia", (q: string) => ({ matches: estreita && q.includes("95.99rem"), media: q, addEventListener: () => {}, removeEventListener: () => {} }));
  const banco = criarBanco(HOJE);
  const bo = criarBancoOcorrencias(banco);
  servidorFalso({
    "GET /health/ready": pronto,
    "GET /api/v1/eu": () => ({ status: 200, corpo: { ...usuario("administrativo"), foto: null } }),
    "GET /api/v1/sistema/protecao": () => ({ status: 200, corpo: { situacao: "em_dia", protegido_ate: null } }),
    ...rotasPessoas(banco),
    ...rotasOcorrencias(banco, bo, "administrativo"),
  });
  const app = criarApp(createMemoryHistory({ initialEntries: [caminho] }));
  render(<App app={app} />);
  return { app, banco };
}

const linha = async (nome: string) => within(await screen.findByRole("table", { name: "Pessoas" })).findByRole("link", { name: new RegExp(`^${nome}`) });
const painel = () => screen.findByLabelText("Resumo da pessoa");
const p = (app: ReturnType<typeof abrir>["app"]) => (app.router.state.location.search as { p?: string }).p;

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(`${HOJE}T12:00:00-03:00`));
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe("painel da pessoa", () => {
  it("clicar na linha abre o resumo sem sair da lista; outra linha troca; Fechar tira da URL", async () => {
    const user = userEvent.setup();
    const { app } = abrir();
    await user.click(await linha("Alice Fictícia"));
    const a = await painel();
    expect(await within(a).findByRole("heading", { name: "Alice Fictícia" })).toBeInTheDocument();
    expect(app.router.state.location.pathname).toBe("/pessoas");
    const primeiro = p(app);
    expect(primeiro).toBeTruthy();
    for (const secao of ["Trabalho", "Contato", "Benefícios", "Últimas ocorrências"]) expect(within(a).getByRole("region", { name: secao })).toBeInTheDocument();
    expect((await linha("Alice Fictícia")).closest("tr")).toHaveAttribute("aria-current", "true");

    await user.click(await linha("Carla Modelo"));
    expect(await within(await painel()).findByRole("heading", { name: "Carla Modelo" })).toBeInTheDocument();
    expect(p(app)).not.toBe(primeiro);
    expect((await linha("Alice Fictícia")).closest("tr")).not.toHaveAttribute("aria-current");

    await user.click(within(await painel()).getByRole("button", { name: "Fechar" }));
    await waitFor(() => expect(screen.queryByLabelText("Resumo da pessoa")).not.toBeInTheDocument());
    expect(p(app)).toBeUndefined();
  });

  it("Enter na linha abre, Esc fecha, e o foco volta para a linha", async () => {
    const user = userEvent.setup();
    const { app } = abrir();
    const alice = await linha("Alice Fictícia");
    alice.focus();
    await user.keyboard("{Enter}");
    await painel();
    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByLabelText("Resumo da pessoa")).not.toBeInTheDocument());
    expect(p(app)).toBeUndefined();
    expect(alice).toHaveFocus();
  });

  it("o endereço com ?p reabre o painel; voltar fecha; Abrir ficha navega", async () => {
    const user = userEvent.setup();
    const { app, banco } = abrir();
    await user.click(await linha("Alice Fictícia"));
    await painel();
    const id = banco.pessoas.find((x) => x.nome === "Alice Fictícia")!.id;
    expect(p(app)).toBe(id);
    app.router.history.back();
    await waitFor(() => expect(screen.queryByLabelText("Resumo da pessoa")).not.toBeInTheDocument());
    await app.router.navigate({ to: "/pessoas", search: { p: id } } as never);
    await user.click(within(await painel()).getByRole("link", { name: "Abrir ficha" }));
    await waitFor(() => expect(app.router.state.location.pathname).toBe(`/pessoas/${id}`));
  });

  it("em tela estreita vira gaveta modal, que o Esc também fecha", async () => {
    const user = userEvent.setup();
    const { app } = abrir("/pessoas", { estreita: true });
    await user.click(await linha("Alice Fictícia"));
    const g = await screen.findByRole("dialog", { name: "Resumo da pessoa" });
    expect(await within(g).findByRole("heading", { name: "Alice Fictícia" })).toBeInTheDocument();
    within(g).getByRole("button", { name: "Fechar" }).focus();
    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Resumo da pessoa" })).not.toBeInTheDocument());
    expect(p(app)).toBeUndefined();
  });

  it("Ctrl+clique deixa o link seguir (nova aba) e não abre o painel", async () => {
    const user = userEvent.setup();
    const { app } = abrir();
    const alice = await linha("Alice Fictícia");
    expect(alice.getAttribute("href")).toMatch(/^\/pessoas\/[^?]+$/);
    await user.keyboard("{Control>}");
    await user.click(alice);
    await user.keyboard("{/Control}");
    expect(screen.queryByLabelText("Resumo da pessoa")).not.toBeInTheDocument();
    expect(p(app)).toBeUndefined();
  });
});
