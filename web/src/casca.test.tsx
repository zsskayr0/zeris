// Casca v2 (D26): menu recolhível com balão próprio, menu do perfil e preferências aplicadas na hora.
import { createMemoryHistory } from "@tanstack/react-router";
import { fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { App, criarApp } from "@/app";
import { doCookie, paraCookie, PADRAO } from "@/lib/preferencias";
import { pronto, servidorFalso, usuario } from "@/teste/servidor";

function abrir(caminho: string) {
  const app = criarApp(createMemoryHistory({ initialEntries: [caminho] }));
  render(<App app={app} />);
  return app;
}

function rotasBasicas() {
  return {
    "GET /health/ready": pronto,
    "GET /api/v1/eu": () => ({ status: 200, corpo: usuario("direcao") }),
    "GET /api/v1/sistema/protecao": () => ({ status: 200, corpo: { situacao: "sem_backup", protegido_ate: null } }),
    "GET /api/v1/instalacao": () => ({ status: 200, corpo: { configurada: true, nome_instituicao: "Casa Sintética" } }),
  };
}

describe("casca", () => {
  it("recolhe o menu: só ícones, nome no balão próprio (sem title) e estado guardado", async () => {
    servidorFalso(rotasBasicas());
    abrir("/");
    const u = userEvent.setup();
    await screen.findByRole("heading", { name: "Início" });

    await u.click(screen.getByRole("button", { name: "Recolher menu" }));
    expect(screen.getByRole("button", { name: "Expandir menu" })).toHaveAttribute("aria-pressed", "true");
    expect(document.cookie).toContain("c=1");

    // O nome continua sendo o nome acessível do link; o balão aparece ao passar o mouse.
    const nav = screen.getByRole("navigation", { name: "Principal" });
    const usuarios = within(nav).getByRole("link", { name: "Usuários" });
    expect(usuarios).not.toHaveAttribute("title");
    await u.hover(usuarios);
    expect(screen.getByRole("tooltip")).toHaveTextContent("Usuários");
    await u.unhover(usuarios);
    expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
  });

  it("menu do perfil: abre pelo avatar, navega com setas, Esc fecha e devolve o foco", async () => {
    servidorFalso(rotasBasicas());
    abrir("/");
    const u = userEvent.setup();
    await screen.findByRole("heading", { name: "Início" });

    const avatar = screen.getByRole("button", { name: /^Perfil de / });
    await u.click(avatar);
    const menu = screen.getByRole("menu", { name: "Perfil" });
    const itens = within(menu).getAllByRole("menuitem");
    expect(itens.map((i) => i.textContent)).toEqual(["Minha conta", "Aparência", "Sair"]);
    expect(itens[0]).toHaveFocus();
    await u.keyboard("{ArrowDown}");
    expect(itens[1]).toHaveFocus();
    await u.keyboard("{ArrowUp}{ArrowUp}");
    expect(itens[2]).toHaveFocus();
    await u.keyboard("{Escape}");
    expect(screen.queryByRole("menu")).not.toBeInTheDocument();
    expect(avatar).toHaveFocus();

    await u.click(avatar);
    await u.click(screen.getByRole("menuitem", { name: "Aparência" }));
    expect(await screen.findByRole("heading", { name: "Aparência" })).toBeInTheDocument();
  });

  it("Aparência troca o tema na hora e guarda no cache", async () => {
    servidorFalso(rotasBasicas());
    abrir("/conta/aparencia");
    const u = userEvent.setup();
    await screen.findByRole("heading", { name: "Aparência" });
    expect(document.documentElement.dataset.tema).toBe("escuro");
    await u.click(screen.getByRole("radio", { name: "Claro" }));
    expect(document.documentElement.dataset.tema).toBe("claro");
    expect(doCookie(document.cookie.match(/zeris-pref=([^;]*)/)?.[1]).tema).toBe("claro");
  });

  it("Aparência aplica todas as opções na hora: destaque, fonte, tamanho, espaçamento, efeitos e avatar", async () => {
    servidorFalso(rotasBasicas());
    abrir("/conta/aparencia");
    const u = userEvent.setup();
    await screen.findByRole("heading", { name: "Aparência" });
    const html = document.documentElement;

    await u.click(within(screen.getByRole("group", { name: "Cor de destaque" })).getByRole("button", { name: "Violeta" }));
    expect(html.style.getPropertyValue("--matiz")).toBe("305");
    fireEvent.change(screen.getByRole("slider", { name: "Matiz do destaque" }), { target: { value: "12" } });
    expect(html.style.getPropertyValue("--matiz")).toBe("12");
    expect(await screen.findByText("Matiz 12°")).toBeInTheDocument();

    await u.click(screen.getByRole("button", { name: "Fonte: Inter" }));
    await u.click(screen.getByRole("option", { name: /Atkinson Hyperlegible/ }));
    expect(html.dataset.fonte).toBe("legivel");

    await u.click(screen.getByRole("radio", { name: "Grande" }));
    expect(html.dataset.tamanho).toBe("grande");
    await u.click(screen.getByRole("radio", { name: "Compacta" }));
    expect(html.dataset.densidade).toBe("compacta");
    await u.click(screen.getByRole("switch", { name: "Reduzir transparência" }));
    expect(html.dataset.transparencia).toBe("reduzida");
    await u.click(screen.getByRole("radio", { name: "Reduzido" }));
    expect(html.dataset.movimento).toBe("reduzido");

    const simbolos = screen.getByRole("group", { name: "Símbolo do avatar" });
    await u.click(within(simbolos).getByRole("button", { name: "Gato" }));
    expect(within(simbolos).getByRole("button", { name: "Gato" })).toHaveAttribute("aria-pressed", "true");

    const cache = doCookie(document.cookie.match(/zeris-pref=([^;]*)/)?.[1]);
    expect(cache).toMatchObject({ destaque_matiz: 12, fonte: "legivel", tamanho_texto: "grande", densidade: "compacta" });

    await u.click(screen.getByRole("button", { name: "Restaurar padrão" }));
    expect(html.style.getPropertyValue("--matiz")).toBe("184");
    expect(html.dataset.fonte).toBe("padrao");
  });
});

describe("cache das preferências", () => {
  it("ida e volta pelo cookie, e valores inválidos voltam ao padrão", () => {
    const p = { ...PADRAO, tema: "claro" as const, destaque_matiz: 12, fonte: "geist", menu_recolhido: true };
    expect(doCookie(paraCookie(p))).toEqual({ ...p, avatar_matiz: null, avatar_simbolo: null });
    expect(doCookie("t=roxo.m=999.f=comic")).toEqual(PADRAO);
  });
});
