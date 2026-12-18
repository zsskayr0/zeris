// Pessoas › janela flutuante da pessoa: abre na linha, fecha (botão, Esc e véu) e fica na URL. Só dados fictícios.
import { createMemoryHistory } from "@tanstack/react-router";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App, criarApp } from "@/app";
import { criarBancoOcorrencias, rotasOcorrencias } from "@/teste/ocorrencias-ficticias";
import { criarBanco, rotasPessoas } from "@/teste/pessoas-ficticias";
import { pronto, servidorFalso, usuario } from "@/teste/servidor";

const HOJE = "2026-12-07";

function abrir(caminho = "/pessoas") {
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
const painel = () => screen.findByRole("dialog", { name: "Ficha da pessoa" });
const p = (app: ReturnType<typeof abrir>["app"]) => (app.router.state.location.search as { p?: string }).p;

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(`${HOJE}T12:00:00-03:00`));
});
afterEach(() => {
  vi.useRealTimers();
});

describe("janela da pessoa", () => {
  it("clicar na linha abre o resumo sem sair da lista; Fechar tira da URL e outra linha abre", async () => {
    const user = userEvent.setup();
    const { app } = abrir();
    await user.click(await linha("Alice Fictícia"));
    const a = await painel();
    expect(await within(a).findByRole("heading", { name: "Alice Fictícia" })).toBeInTheDocument();
    expect(app.router.state.location.pathname).toBe("/pessoas");
    const primeiro = p(app);
    expect(primeiro).toBeTruthy();
    // A ficha completa: todas as abas, não um resumo.
    for (const aba of ["Visão geral", "Dados pessoais", "Vínculo e contrato", "Dependentes", "Benefícios", "Escala", "Ocorrências", "Documentos", "Histórico"]) expect(within(a).getByRole("tab", { name: aba })).toBeInTheDocument();
    expect(within(a).queryByRole("link", { name: "Abrir ficha" })).not.toBeInTheDocument();
    expect((await linha("Alice Fictícia")).closest("tr")).toHaveAttribute("aria-current", "true");

    await user.click(within(a).getByRole("button", { name: "Fechar" }));
    await waitFor(() => expect(screen.queryByLabelText("Ficha da pessoa")).not.toBeInTheDocument());
    expect(p(app)).toBeUndefined();

    await user.click(await linha("Carla Modelo"));
    expect(await within(await painel()).findByRole("heading", { name: "Carla Modelo" })).toBeInTheDocument();
    expect(p(app)).not.toBe(primeiro);
    expect((await linha("Alice Fictícia")).closest("tr")).not.toHaveAttribute("aria-current");
  });

  it("Enter na linha abre, Esc fecha, e o foco volta para a linha", async () => {
    const user = userEvent.setup();
    const { app } = abrir();
    const alice = await linha("Alice Fictícia");
    alice.focus();
    await user.keyboard("{Enter}");
    await painel();
    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByLabelText("Ficha da pessoa")).not.toBeInTheDocument());
    expect(p(app)).toBeUndefined();
    expect(alice).toHaveFocus();
  });

  it("a aba fica na URL (?ficha=), recarregar reabre nela; Esc só fecha o diálogo da ficha, depois a janela", async () => {
    const user = userEvent.setup();
    const { app, banco } = abrir();
    await user.click(await linha("Alice Fictícia"));
    const a = await painel();
    await user.click(await within(a).findByRole("tab", { name: "Vínculo e contrato" }));
    await waitFor(() => expect((app.router.state.location.search as { ficha?: string }).ficha).toBe("vinculo"));
    expect(app.router.state.location.pathname).toBe("/pessoas");
    expect(within(a).getByRole("tab", { name: "Vínculo e contrato" })).toHaveAttribute("aria-selected", "true");
    // Um diálogo da ficha (Desligar) abre por cima; Esc fecha só ele.
    await user.click(await within(a).findByRole("button", { name: "Mais ações" }));
    await user.click(await screen.findByRole("menuitem", { name: "Desligar" }));
    const desligar = await screen.findByRole("dialog", { name: /^Desligar / });
    // O Esc do navegador é do diálogo de cima; a janela da ficha não fecha por baixo dele.
    await user.keyboard("{Escape}");
    expect(screen.getByLabelText("Ficha da pessoa", { selector: "dialog" })).toBeInTheDocument();
    await user.click(within(desligar).getByRole("button", { name: "Fechar" }));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: /^Desligar / })).not.toBeInTheDocument());
    expect(screen.getByLabelText("Ficha da pessoa")).toBeInTheDocument();
    // Fechar a janela leva a aba junto.
    screen.getByLabelText("Ficha da pessoa").focus();
    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByLabelText("Ficha da pessoa")).not.toBeInTheDocument());
    expect(app.router.state.location.search).not.toHaveProperty("ficha");
    // Link com ?p e ?ficha abre direto na aba.
    const id = banco.pessoas.find((x) => x.nome === "Alice Fictícia")!.id;
    await app.router.navigate({ to: "/pessoas", search: { p: id, ficha: "dependentes" } } as never);
    expect(await within(await painel()).findByRole("tab", { name: "Dependentes" })).toHaveAttribute("aria-selected", "true");
  });

  it("o endereço com ?p reabre o painel; voltar fecha", async () => {
    const user = userEvent.setup();
    const { app, banco } = abrir();
    await user.click(await linha("Alice Fictícia"));
    await painel();
    const id = banco.pessoas.find((x) => x.nome === "Alice Fictícia")!.id;
    expect(p(app)).toBe(id);
    app.router.history.back();
    await waitFor(() => expect(screen.queryByLabelText("Ficha da pessoa")).not.toBeInTheDocument());
    await app.router.navigate({ to: "/pessoas", search: { p: id } } as never);
    expect(await within(await painel()).findByRole("heading", { name: "Alice Fictícia" })).toBeInTheDocument();
  });

  it("clicar no véu fecha a janela", async () => {
    const user = userEvent.setup();
    const { app } = abrir();
    await user.click(await linha("Alice Fictícia"));
    await user.click(await painel());
    await waitFor(() => expect(screen.queryByLabelText("Ficha da pessoa")).not.toBeInTheDocument());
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
    expect(screen.queryByLabelText("Ficha da pessoa")).not.toBeInTheDocument();
    expect(p(app)).toBeUndefined();
  });
});
