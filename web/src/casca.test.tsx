// Casca v2 (D26): menu recolhível com balão próprio, menu do perfil e preferências aplicadas na hora.
import { createMemoryHistory } from "@tanstack/react-router";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it } from "vitest";
import { App, criarApp } from "@/app";
import { doCookie, paraCookie, PADRAO } from "@/lib/preferencias";
import { ESPERA_ENVIO } from "@/lib/usePreferencias";
import { pronto, semSessao, servidorFalso, usuario } from "@/teste/servidor";

// Deixa o envio pendente de um teste (com pausa de ESPERA_ENVIO) sair antes de o próximo trocar o servidor falso.
afterEach(() => new Promise((r) => setTimeout(r, ESPERA_ENVIO + 50)));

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
    const inicio = within(nav).getByRole("link", { name: "Início" });
    expect(inicio).not.toHaveAttribute("title");
    await u.hover(inicio);
    expect(screen.getByRole("tooltip")).toHaveTextContent("Início");
    await u.unhover(inicio);
    expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
  });

  it("celular: no máximo 5 na barra; o resto no \"Mais\", que navega", async () => {
    servidorFalso({ ...rotasBasicas(), "GET /api/v1/documentos/a-classificar/total": () => ({ status: 200, corpo: { total: 0 } }) });
    abrir("/");
    const u = userEvent.setup();
    await screen.findByRole("heading", { name: "Início" });
    const nav = screen.getByRole("navigation", { name: "Principal" });
    // No celular, a barra mostra só o que não tem `max-md:hidden` (o jsdom não aplica as classes de tela).
    const naBarra = within(nav)
      .getAllByRole("link")
      .filter((l) => !l.className.includes("max-md:hidden"))
      .map((l) => l.textContent);
    expect(naBarra).toHaveLength(4);
    expect(naBarra.join(" ")).toMatch(/Início.*Agora.*Pessoas.*Ocorrências/);
    await u.click(within(nav).getByRole("button", { name: "Mais" }));
    const menu = screen.getByRole("menu", { name: "Mais" });
    expect(within(menu).getAllByRole("menuitem").map((i) => i.textContent)).toEqual(["Escala", "Linha do tempo", "Extras e avulsos", "Benefícios do mês", "Folha do mês", "Documentos"]);
    await u.click(within(menu).getByRole("menuitem", { name: "Benefícios do mês" }));
    expect(await screen.findByRole("heading", { name: "Benefícios do mês" })).toBeInTheDocument();
  });

  it("celular, Consulta: \"Enviar documento\" fica na barra, fora do \"Mais\"", async () => {
    servidorFalso({ ...rotasBasicas(), "GET /api/v1/eu": () => ({ status: 200, corpo: usuario("consulta") }) });
    abrir("/");
    await screen.findByRole("heading", { name: "Início" });
    const nav = screen.getByRole("navigation", { name: "Principal" });
    const enviar = within(nav).getByRole("link", { name: /Enviar/ });
    expect(enviar.className).not.toContain("max-md:hidden");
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
    expect(itens.map((i) => i.textContent)).toEqual(["Perfil", "Configurações", "Sair"]);
    expect(itens[0]).toHaveFocus();
    await u.keyboard("{ArrowDown}");
    expect(itens[1]).toHaveFocus();
    await u.keyboard("{ArrowUp}{ArrowUp}");
    expect(itens[2]).toHaveFocus();
    await u.keyboard("{Escape}");
    expect(screen.queryByRole("menu")).not.toBeInTheDocument();
    expect(avatar).toHaveFocus();

    await u.click(avatar);
    await u.click(screen.getByRole("menuitem", { name: "Configurações" }));
    expect(await screen.findByRole("heading", { name: "Aparência" })).toBeInTheDocument();
  });

  it("Configurações: janela sobre a tela atual, seções na URL, fechar e o voltar do navegador", async () => {
    servidorFalso({
      ...rotasBasicas(),
      "GET /api/v1/usuarios": () => ({ status: 200, corpo: [] }),
      "GET /api/v1/convites": () => ({ status: 200, corpo: [] }),
    });
    const app = abrir("/");
    const u = userEvent.setup();
    await screen.findByRole("heading", { name: "Início" });

    await u.click(screen.getByRole("button", { name: /^Perfil de / }));
    await u.click(screen.getByRole("menuitem", { name: "Configurações" }));
    const janela = await screen.findByRole("dialog", { name: "Configurações" });
    expect(janela).toHaveAttribute("open");
    // Configurações abre na primeira configuração: Aparência.
    expect(app.router.state.location.search).toEqual({ config: "aparencia" });
    expect(await within(janela).findByRole("heading", { name: "Aparência" })).toBeInTheDocument();
    // A tela de baixo continua lá.
    expect(screen.getByRole("heading", { name: "Início", hidden: true })).toBeInTheDocument();
    // Perfil no topo; abaixo, as configurações (Ocorrências porque edita dados; Instituição porque administra).
    const secoes = within(janela).getByRole("navigation", { name: "Seções das configurações" });
    expect(within(secoes).getAllByRole("button").map((b) => b.getAttribute("aria-label") ?? b.textContent)).toEqual([
      "Perfil",
      "Aparência",
      "Tipos de ocorrência",
      "Fornecedores",
      "Valores",
      "Rubricas da folha",
      "Usuários",
      "Cargos",
      "Plantões",
      "Feriados",
      "Departamentos",
      "Sindicatos",
      "Sistema",
    ]);

    await u.click(within(janela).getByRole("button", { name: "Usuários" }));
    expect(app.router.state.location.search).toEqual({ config: "usuarios" });
    expect(await within(janela).findByRole("heading", { name: "Usuários" })).toBeInTheDocument();

    await u.click(within(janela).getAllByRole("button", { name: "Fechar configurações" })[0]!);
    await waitFor(() => expect(janela).not.toHaveAttribute("open"));
    expect(app.router.state.location.search).toEqual({});

    // Abrir empilha no histórico; o "voltar" fecha.
    await u.click(screen.getByRole("button", { name: /^Perfil de / }));
    await u.click(screen.getByRole("menuitem", { name: "Perfil" }));
    await waitFor(() => expect(janela).toHaveAttribute("open"));
    expect(app.router.state.location.search).toEqual({ config: "perfil" });
    expect(within(janela).getByRole("button", { name: "Perfil" })).toHaveAttribute("aria-current", "page");
    app.router.history.back();
    await waitFor(() => expect(janela).not.toHaveAttribute("open"));
    expect(app.router.state.location.pathname).toBe("/");
  });

  it("busca nas configurações leva à seção; Esc limpa a busca e, depois, fecha a janela", async () => {
    servidorFalso(rotasBasicas());
    const app = abrir("/?config=perfil");
    const janela = await screen.findByRole("dialog", { name: "Configurações" });
    const u = userEvent.setup();
    const busca = within(janela).getByRole("searchbox", { name: "Buscar nas configurações" });

    await u.type(busca, "transparencia");
    await u.click(within(janela).getByRole("button", { name: /Reduzir transparência.*Preferências/ }));
    await waitFor(() => expect(app.router.state.location.search).toEqual({ config: "aparencia" }));
    expect(await within(janela).findByRole("switch", { name: "Reduzir transparência" })).toBeInTheDocument();

    await u.type(busca, "{Escape}");
    expect(busca).toHaveValue("");
    expect(janela).toHaveAttribute("open");
    await u.keyboard("{Escape}");
    await waitFor(() => expect(janela).not.toHaveAttribute("open"));
    expect(app.router.state.location.search).toEqual({});
  });

  it("o véu fecha a janela; `?config=indice` é a lista de seções (primeira tela no celular)", async () => {
    servidorFalso(rotasBasicas());
    const app = abrir("/?config=indice");
    const janela = await screen.findByRole("dialog", { name: "Configurações" });
    expect(await within(janela).findByRole("heading", { name: "Aparência" })).toBeInTheDocument();
    fireEvent.click(janela.querySelector(".config-veu")!);
    await waitFor(() => expect(janela).not.toHaveAttribute("open"));
    expect(app.router.state.location.search).toEqual({});
  });

  it("endereços antigos abrem a seção certa", async () => {
    servidorFalso(rotasBasicas());
    const app = abrir("/ajustes/sistema");
    const janela = await screen.findByRole("dialog", { name: "Configurações" });
    expect(app.router.state.location.pathname).toBe("/");
    expect(app.router.state.location.search).toEqual({ config: "sistema" });
    expect(within(janela).getByRole("button", { name: "Sistema" })).toHaveAttribute("aria-current", "page");
    app.router.history.push("/conta");
    await waitFor(() => expect(app.router.state.location.search).toEqual({ config: "perfil" }));
    expect(await within(janela).findByRole("heading", { name: "Perfil" })).toBeInTheDocument();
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

describe("preferências no servidor (sincronizadas entre aparelhos)", () => {
  const cache = () => doCookie(document.cookie.match(/zeris-pref=([^;]*)/)?.[1]);

  it("ao entrar, adota as preferências do perfil e atualiza o cache do aparelho", async () => {
    const doPerfil = { ...PADRAO, tema: "claro" as const, destaque_matiz: 270, fonte: "geist", avatar_simbolo: "gato" };
    servidorFalso({
      ...rotasBasicas(),
      "GET /api/v1/eu": () => ({ status: 200, corpo: { ...usuario("direcao"), preferencias: doPerfil } }),
    });
    abrir("/");
    await screen.findByRole("heading", { name: "Início" });
    await waitFor(() => expect(document.documentElement.dataset.tema).toBe("claro"));
    expect(document.documentElement.style.getPropertyValue("--matiz")).toBe("270");
    expect(document.documentElement.dataset.fonte).toBe("geist");
    expect(cache()).toMatchObject({ tema: "claro", destaque_matiz: 270, fonte: "geist" });
  });

  it("ao entrar pela tela de login (que limpa o cache), aplica as preferências do perfil", async () => {
    const doPerfil = { ...PADRAO, tema: "claro" as const, destaque_matiz: 25 };
    let logado = false;
    servidorFalso({
      ...rotasBasicas(),
      "GET /api/v1/eu": () =>
        logado ? { status: 200, corpo: { ...usuario("direcao"), preferencias: doPerfil } } : semSessao(),
      "POST /api/v1/sessao": () => {
        logado = true;
        return { status: 200, corpo: { ...usuario("direcao"), preferencias: doPerfil } };
      },
    });
    abrir("/entrar");
    const u = userEvent.setup();
    await u.type(await screen.findByLabelText("Usuário"), "direcao");
    await u.type(screen.getByLabelText("Senha", { exact: true }), "frase-sintetica");
    await u.click(screen.getByRole("button", { name: "Entrar" }));
    await screen.findByRole("heading", { name: "Início" });
    await waitFor(() => expect(document.documentElement.dataset.tema).toBe("claro"));
    expect(document.documentElement.style.getPropertyValue("--matiz")).toBe("25");
  });

  it("junta as mudanças seguidas num PATCH só e guarda a resposta", async () => {
    const corpos: unknown[] = [];
    let noServidor = { ...PADRAO };
    servidorFalso({
      ...rotasBasicas(),
      "GET /api/v1/eu": () => ({ status: 200, corpo: { ...usuario("direcao"), preferencias: noServidor } }),
      "PATCH /api/v1/eu/preferencias": async (req) => {
        const corpo = (await req.json()) as Partial<typeof PADRAO>;
        corpos.push(corpo);
        noServidor = { ...noServidor, ...corpo };
        return { status: 200, corpo: noServidor };
      },
    });
    abrir("/conta/aparencia");
    const u = userEvent.setup();
    await screen.findByRole("heading", { name: "Aparência" });
    const cores = screen.getByRole("group", { name: "Cor de destaque" });
    await u.click(within(cores).getByRole("button", { name: "Azul" }));
    await u.click(within(cores).getByRole("button", { name: "Rosa" }));
    await u.click(screen.getByRole("radio", { name: "Claro" }));
    await waitFor(() => expect(corpos).toHaveLength(1));
    expect(corpos[0]).toEqual({ destaque_matiz: 345, tema: "claro" });
    expect(document.documentElement.style.getPropertyValue("--matiz")).toBe("345");

    await u.click(within(screen.getByRole("group", { name: "Cor do avatar" })).getByRole("button", { name: "Automática" }));
    await waitFor(() => expect(corpos).toHaveLength(2));
    expect(corpos[1]).toEqual({ avatar_matiz: null });
  });

  it("se o servidor recusar, avisa e a escolha continua valendo neste aparelho", async () => {
    servidorFalso({
      ...rotasBasicas(),
      "PATCH /api/v1/eu/preferencias": () => ({ status: 500, corpo: { erro: "interno", mensagem: "Falhou." } }),
    });
    abrir("/conta/aparencia");
    const u = userEvent.setup();
    await screen.findByRole("heading", { name: "Aparência" });
    await u.click(screen.getByRole("radio", { name: "Claro" }));
    expect(await screen.findByRole("alert", {}, { timeout: 2000 })).toHaveTextContent(/Não foi possível guardar a aparência/);
    expect(document.documentElement.dataset.tema).toBe("claro");
  });
});
