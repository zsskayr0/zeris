// Fluxos de contas e acesso (spec F0 §5), com o servidor substituído por respostas sintéticas.
import { createMemoryHistory } from "@tanstack/react-router";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { App, criarApp } from "@/app";
import { erro, instalacao, pronto, semSessao, servidorFalso, usuario } from "@/teste/servidor";

function abrir(caminho: string) {
  const app = criarApp(createMemoryHistory({ initialEntries: [caminho] }));
  render(<App app={app} />);
  return app;
}

const LINK = "http://127.0.0.1:8480/convite/token-sintetico-abc";
const AMANHA = "2026-12-11T15:00:00.000Z";

describe("entrada e configuração inicial", () => {
  it("instalação nova vai para a configuração; cria a primeira conta e entra", async () => {
    let corpo: Record<string, unknown> = {};
    servidorFalso({
      "GET /health/ready": pronto,
      "GET /api/v1/eu": semSessao,
      "GET /api/v1/instalacao": instalacao(null),
      "POST /api/v1/instalacao": async (req) => {
        corpo = (await req.json()) as Record<string, unknown>;
        return { status: 200, corpo: { ...usuario("direcao"), login: "ana.direcao" } };
      },
      "GET /api/v1/sistema/protecao": () => ({ status: 200, corpo: { situacao: "em_dia", protegido_ate: null } }),
    });
    const app = abrir("/");
    const u = userEvent.setup();

    expect(await screen.findByRole("heading", { name: "Boas-vindas ao ZERIS" })).toBeInTheDocument();
    expect(app.router.state.location.pathname).toBe("/instalacao");
    await u.click(screen.getByRole("button", { name: "Começar" }));

    await u.click(screen.getByRole("button", { name: "Continuar" }));
    expect(await screen.findByText("Informe o nome da instituição.")).toBeInTheDocument();
    await u.type(screen.getByLabelText("Nome da instituição"), "Casa Sintética");
    await u.click(screen.getByRole("button", { name: "Continuar" }));

    expect(await screen.findByRole("heading", { name: "Sua conta" })).toHaveFocus();
    await u.type(screen.getByLabelText("Seu nome"), "Ana Sintética");
    await u.type(screen.getByLabelText("Usuário"), "Ana Direção");
    await u.type(screen.getByLabelText("Senha"), "frase-sintetica-longa");
    await u.type(screen.getByLabelText("Repita a senha"), "frase-sintetica-outra");
    await u.click(screen.getByRole("button", { name: "Criar conta" }));
    expect(await screen.findByText(/^De 3 a 32 caracteres/)).toBeInTheDocument();
    expect(screen.getByText("As senhas não conferem.")).toBeInTheDocument();

    await u.clear(screen.getByLabelText("Usuário"));
    await u.type(screen.getByLabelText("Usuário"), "  Ana.Direcao ");
    await u.clear(screen.getByLabelText("Repita a senha"));
    await u.type(screen.getByLabelText("Repita a senha"), "frase-sintetica-longa");
    await u.click(screen.getByRole("button", { name: "Criar conta" }));

    expect(await screen.findByRole("heading", { name: "Tudo pronto" })).toBeInTheDocument();
    expect(corpo).toMatchObject({
      nome_instituicao: "Casa Sintética",
      nome: "Ana Sintética",
      login: "ana.direcao",
      senha: "frase-sintetica-longa",
    });
    expect(corpo).not.toHaveProperty("confirmacao");
    expect(corpo.dispositivo).toMatch(/ · /);

    await u.click(screen.getByRole("button", { name: "Ir para o Início" }));
    expect(await screen.findByRole("heading", { name: "Início" })).toBeInTheDocument();
    await u.click(screen.getByRole("button", { name: /^Perfil de / }));
    expect(screen.getByRole("menuitem", { name: "Configurações" })).toBeInTheDocument();
  });

  it("outra aba terminou a configuração antes: avisa e leva à entrada", async () => {
    servidorFalso({
      "GET /health/ready": pronto,
      "GET /api/v1/eu": semSessao,
      "GET /api/v1/instalacao": instalacao(null),
      "POST /api/v1/instalacao": erro(409, "instalacao_concluida", "A instalação já foi configurada."),
    });
    abrir("/instalacao");
    const u = userEvent.setup();
    await u.click(await screen.findByRole("button", { name: "Começar" }));
    await u.type(screen.getByLabelText("Nome da instituição"), "Casa Sintética");
    await u.click(screen.getByRole("button", { name: "Continuar" }));
    await u.type(await screen.findByLabelText("Seu nome"), "Ana Sintética");
    await u.type(screen.getByLabelText("Usuário"), "ana");
    await u.type(screen.getByLabelText("Senha"), "frase-sintetica-longa");
    await u.type(screen.getByLabelText("Repita a senha"), "frase-sintetica-longa");
    await u.click(screen.getByRole("button", { name: "Criar conta" }));
    expect(await screen.findByText("Este ZERIS já foi configurado.")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Ir para a entrada" })).toBeInTheDocument();
  });

  it("instalação pronta: configuração redireciona à entrada, que mostra a instituição e explica a senha esquecida", async () => {
    servidorFalso({
      "GET /health/ready": pronto,
      "GET /api/v1/eu": semSessao,
      "GET /api/v1/instalacao": instalacao("Casa Sintética"),
    });
    const app = abrir("/instalacao");
    const u = userEvent.setup();
    expect(await screen.findByRole("heading", { name: "Entrar" })).toBeInTheDocument();
    expect(app.router.state.location.pathname).toBe("/entrar");
    // A arte (decorativa, aria-hidden) repete o nome; o que conta é o da coluna do formulário.
    expect(within(screen.getByRole("main")).getByText("Casa Sintética")).toBeInTheDocument();

    const esqueci = screen.getByRole("button", { name: "Esqueci minha senha" });
    expect(esqueci).toHaveAttribute("aria-expanded", "false");
    await u.click(esqueci);
    expect(esqueci).toHaveAttribute("aria-expanded", "true");
    expect(screen.getByText(/Peça à Direção um link para definir uma senha nova/)).toBeVisible();
  });
});

describe("convite e redefinição", () => {
  const cadastro = {
    tipo: "cadastro",
    nome: "Bruno Sintético",
    papel: "administrativo",
    convidado_por: "Ana Sintética",
    expira_em: AMANHA,
  };

  it("cadastro: mostra quem convidou, recusa usuário em uso e entra direto no Início", async () => {
    const corpos: Array<Record<string, unknown>> = [];
    servidorFalso({
      "GET /health/ready": pronto,
      "GET /api/v1/eu": semSessao,
      "POST /api/v1/convites/consultar": async (req) => {
        expect(await req.json()).toEqual({ token: "tok-sintetico" });
        return { status: 200, corpo: cadastro };
      },
      "POST /api/v1/convites/aceitar": async (req) => {
        const corpo = (await req.json()) as Record<string, unknown>;
        corpos.push(corpo);
        return corpo.login === "bruno"
          ? erro(409, "login_em_uso", "Esse usuário já existe.")()
          : { status: 200, corpo: { ...usuario("administrativo"), login: "bruno.s" } };
      },
      "GET /api/v1/sistema/protecao": () => ({ status: 200, corpo: { situacao: "em_dia", protegido_ate: null } }),
    });
    const app = abrir("/convite/tok-sintetico");
    const u = userEvent.setup();

    expect(await screen.findByRole("heading", { name: "Olá, Bruno Sintético" })).toBeInTheDocument();
    expect(screen.getByText(/Ana Sintética convidou você/)).toBeInTheDocument();
    expect(screen.getByText("Administrativo")).toBeInTheDocument();

    await u.type(screen.getByLabelText("Usuário"), "bruno");
    await u.type(screen.getByLabelText("Senha"), "frase-sintetica-longa");
    await u.type(screen.getByLabelText("Repita a senha"), "frase-sintetica-longa");
    await u.click(screen.getByRole("button", { name: "Criar minha conta" }));
    expect(await screen.findByText("Esse usuário já existe. Escolha outro.")).toBeInTheDocument();

    await u.clear(screen.getByLabelText("Usuário"));
    await u.type(screen.getByLabelText("Usuário"), "bruno.s");
    await u.click(screen.getByRole("button", { name: "Criar minha conta" }));
    expect(await screen.findByRole("heading", { name: "Início" })).toBeInTheDocument();
    expect(app.router.state.location.pathname).toBe("/");
    expect(corpos[1]).toMatchObject({ token: "tok-sintetico", login: "bruno.s", senha: "frase-sintetica-longa" });
  });

  it("redefinição: pede só a senha nova, sem usuário", async () => {
    let corpo: Record<string, unknown> = {};
    servidorFalso({
      "GET /health/ready": pronto,
      "GET /api/v1/eu": semSessao,
      "POST /api/v1/convites/consultar": () => ({
        status: 200,
        corpo: { tipo: "redefinicao", login: "bruno.s", nome: "Bruno Sintético", expira_em: AMANHA },
      }),
      "POST /api/v1/convites/aceitar": async (req) => {
        corpo = (await req.json()) as Record<string, unknown>;
        return { status: 200, corpo: usuario("administrativo") };
      },
      "GET /api/v1/sistema/protecao": () => ({ status: 200, corpo: { situacao: "em_dia", protegido_ate: null } }),
    });
    abrir("/convite/tok-redefinir");
    const u = userEvent.setup();
    expect(await screen.findByRole("heading", { name: "Senha nova" })).toBeInTheDocument();
    expect(screen.getByText("bruno.s")).toBeInTheDocument();
    expect(screen.queryByLabelText("Usuário")).not.toBeInTheDocument();
    await u.type(screen.getByLabelText("Senha"), "frase-sintetica-nova");
    await u.type(screen.getByLabelText("Repita a senha"), "frase-sintetica-nova");
    await u.click(screen.getByRole("button", { name: "Salvar senha nova" }));
    expect(await screen.findByRole("heading", { name: "Início" })).toBeInTheDocument();
    expect(corpo).toMatchObject({ token: "tok-redefinir", senha: "frase-sintetica-nova", login: null });
  });

  it.each([
    [410, "link_expirado", "Este link venceu."],
    [410, "link_usado", "Este link já foi usado."],
    [410, "link_revogado", "Este link foi cancelado pela Direção."],
    [404, "nao_encontrado", "Este link não existe."],
    [429, "muitas_tentativas", "Muitas tentativas com este link."],
  ])("link indisponível (%i %s) explica sem formulário", async (status, codigo, titulo) => {
    servidorFalso({
      "GET /health/ready": pronto,
      "GET /api/v1/eu": semSessao,
      "POST /api/v1/convites/consultar": erro(status, codigo, "Indisponível."),
    });
    abrir("/convite/tok-velho");
    expect(await screen.findByText(titulo)).toBeInTheDocument();
    expect(screen.queryByLabelText("Senha")).not.toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Ir para a entrada" })).toBeInTheDocument();
  });

  it("link que vence entre abrir e enviar troca o formulário pela explicação", async () => {
    servidorFalso({
      "GET /health/ready": pronto,
      "GET /api/v1/eu": semSessao,
      "POST /api/v1/convites/consultar": () => ({ status: 200, corpo: cadastro }),
      "POST /api/v1/convites/aceitar": erro(410, "link_revogado", "Link revogado."),
    });
    abrir("/convite/tok-sintetico");
    const u = userEvent.setup();
    await u.type(await screen.findByLabelText("Usuário"), "bruno.s");
    await u.type(screen.getByLabelText("Senha"), "frase-sintetica-longa");
    await u.type(screen.getByLabelText("Repita a senha"), "frase-sintetica-longa");
    await u.click(screen.getByRole("button", { name: "Criar minha conta" }));
    expect(await screen.findByText("Este link foi cancelado pela Direção.")).toBeInTheDocument();
    expect(screen.queryByLabelText("Senha")).not.toBeInTheDocument();
  });
});

const ana = {
  id: "u-direcao",
  login: "direcao",
  nome: "Pessoa Sintética",
  papel: "direcao",
  ativo: true,
  criado_em: "2026-12-01T12:00:00.000Z",
  ultimo_acesso_em: "2026-12-04T12:00:00.000Z",
  sessoes_ativas: 1,
};
const bruno = {
  id: "u-bruno",
  login: "bruno.s",
  nome: "Bruno Sintético",
  papel: "consulta",
  ativo: true,
  criado_em: "2026-12-02T12:00:00.000Z",
  ultimo_acesso_em: null,
  sessoes_ativas: 2,
};

/** Servidor falso com estado, para a tela de usuários. */
function servidorDeUsuarios() {
  const estado = {
    usuarios: [structuredClone(ana), structuredClone(bruno)] as Array<Record<string, unknown>>,
    convites: [] as Array<Record<string, unknown>>,
    sessoesBruno: [
      { id: "s1", dispositivo: "Android · Chrome", criada_em: "2026-12-03T10:00:00.000Z", ultimo_uso_em: "2026-12-04T10:00:00.000Z", atual: false },
      { id: "s2", dispositivo: "Windows · Edge", criada_em: "2026-12-03T11:00:00.000Z", ultimo_uso_em: "2026-12-04T11:00:00.000Z", atual: false },
    ],
    patches: [] as unknown[],
  };
  const chamadas = servidorFalso({
    "GET /health/ready": pronto,
    "GET /api/v1/eu": () => ({ status: 200, corpo: usuario("direcao") }),
    "GET /api/v1/sistema/protecao": () => ({ status: 200, corpo: { situacao: "em_dia", protegido_ate: null } }),
    "GET /api/v1/usuarios": () => ({ status: 200, corpo: estado.usuarios }),
    "GET /api/v1/convites": () => ({ status: 200, corpo: estado.convites }),
    "POST /api/v1/convites": async (req) => {
      const d = (await req.json()) as { nome: string; papel: string };
      estado.convites.push({ id: "c1", ...d, criado_por: "Pessoa Sintética", criado_em: "2026-12-04T15:00:00.000Z", expira_em: AMANHA });
      return { status: 200, corpo: { id: "c1", link: LINK, expira_em: AMANHA } };
    },
    "DELETE /api/v1/convites/c1": () => {
      estado.convites = [];
      return { status: 204 };
    },
    "PATCH /api/v1/usuarios/u-bruno": async (req) => {
      const d = (await req.json()) as Record<string, unknown>;
      estado.patches.push(d);
      const b = estado.usuarios[1] as Record<string, unknown>;
      Object.assign(b, d);
      if (d.ativo === false) b.sessoes_ativas = 0;
      return { status: 200, corpo: b };
    },
    "PATCH /api/v1/usuarios/u-direcao": erro(
      409,
      "ultima_direcao",
      "Esta é a última pessoa com papel Direção ativa; dê o papel Direção a outra pessoa antes de rebaixar ou desativar esta.",
    ),
    "POST /api/v1/usuarios/u-bruno/redefinicao": () => ({
      status: 200,
      corpo: { id: "r1", link: "http://127.0.0.1:8480/convite/token-redefinir", expira_em: AMANHA },
    }),
    "GET /api/v1/pessoas": () => ({
      status: 200,
      corpo: [
        { id: "p-bruno", nome: "Bruno Fictício", apelido: null },
        { id: "p-ocupada", nome: "Carla Fictícia", apelido: null },
      ],
    }),
    "PUT /api/v1/usuarios/u-bruno/pessoa": async (req) => {
      const { pessoa_id } = (await req.json()) as { pessoa_id: string | null };
      if (pessoa_id === "p-ocupada") return erro(409, "pessoa_com_usuario", "Esta pessoa já tem outro usuário.")();
      const b = estado.usuarios[1] as Record<string, unknown>;
      b.pessoa = pessoa_id ? { id: pessoa_id, nome: "Bruno Fictício" } : null;
      b.pessoa_desligada = false;
      return { status: 200, corpo: b };
    },
    "GET /api/v1/usuarios/u-bruno/sessoes": () => ({ status: 200, corpo: estado.sessoesBruno }),
    "GET /api/v1/usuarios/u-direcao/sessoes": () => ({ status: 200, corpo: [] }),
    "DELETE /api/v1/usuarios/u-bruno/sessoes/s1": () => {
      estado.sessoesBruno = estado.sessoesBruno.filter((s) => s.id !== "s1");
      return { status: 204 };
    },
  });
  return { estado, chamadas };
}

describe("Ajustes › Usuários", () => {
  it("convida: papel obrigatório, link mostrado uma vez com copiar e WhatsApp, convite na lista e revogável", async () => {
    const { estado } = servidorDeUsuarios();
    abrir("/ajustes/usuarios");
    const u = userEvent.setup();

    const lista = await screen.findByRole("list", { name: "Pessoas com acesso" });
    expect(within(lista).getByText("Bruno Sintético")).toBeInTheDocument();
    expect(within(lista).getByText("(você)")).toBeInTheDocument();
    expect(await screen.findByText("Nenhum convite esperando resposta.")).toBeInTheDocument();

    await u.click(screen.getByRole("button", { name: "Convidar pessoa" }));
    const dialogo = await screen.findByRole("dialog", { name: "Convidar pessoa" });
    expect(within(dialogo).getByLabelText("Nome da pessoa")).toHaveFocus();
    await u.keyboard("Carla Sintética");
    await u.click(within(dialogo).getByRole("button", { name: "Gerar link de convite" }));
    expect(await within(dialogo).findByText("Escolha o papel.")).toBeInTheDocument();
    await u.click(within(dialogo).getByRole("radio", { name: /Consulta/ }));
    await u.click(within(dialogo).getByRole("button", { name: "Gerar link de convite" }));

    expect(await within(dialogo).findByLabelText("Link")).toHaveValue(LINK);
    expect(estado.convites[0]).toMatchObject({ nome: "Carla Sintética", papel: "consulta" });
    expect(within(dialogo).getByText(/para uma pessoa só/)).toBeInTheDocument();

    await u.click(within(dialogo).getByRole("button", { name: "Copiar" }));
    expect(await within(dialogo).findByText("Link copiado.")).toBeInTheDocument();
    expect(await navigator.clipboard.readText()).toBe(LINK);

    const whatsapp = within(dialogo).getByRole("link", { name: "Enviar pelo WhatsApp" });
    const texto = new URL(whatsapp.getAttribute("href") ?? "").searchParams.get("text") ?? "";
    expect(texto).toContain(LINK);
    expect(texto).toContain("Carla Sintética");

    await u.click(within(dialogo).getByRole("button", { name: "Concluir" }));
    expect(screen.queryByRole("dialog", { name: "Convidar pessoa" })).not.toBeInTheDocument();
    expect(await screen.findByText(/Convidado por Pessoa Sintética/)).toBeInTheDocument();

    await u.click(screen.getByRole("button", { name: "Revogar o convite de Carla Sintética" }));
    const confirmar = screen.getByRole("group", { name: "Revogar o convite de Carla Sintética" });
    await u.click(within(confirmar).getByRole("button", { name: "Revogar" }));
    expect(await screen.findByText("Nenhum convite esperando resposta.")).toBeInTheDocument();
  });

  it("gerencia uma pessoa: papel, link de senha nova, aparelhos e desativar com confirmação", async () => {
    const { estado } = servidorDeUsuarios();
    abrir("/ajustes/usuarios");
    const u = userEvent.setup();

    await u.click(await screen.findByRole("button", { name: "Gerenciar Bruno Sintético" }));
    const dialogo = await screen.findByRole("dialog", { name: "Bruno Sintético" });

    const salvar = within(dialogo).getByRole("button", { name: "Salvar alterações" });
    expect(salvar).toBeDisabled();
    await u.click(within(dialogo).getByRole("radio", { name: /Administrativo/ }));
    await u.click(salvar);
    expect(await within(dialogo).findByText("Alterações salvas.")).toBeInTheDocument();
    expect(estado.patches[0]).toEqual({ nome: "Bruno Sintético", papel: "administrativo" });

    // Administrativo pode receber "Conceder ajuste" (D46); a Consulta não vê a opção.
    await u.click(await within(dialogo).findByRole("checkbox", { name: "Conceder ajuste" }));
    await waitFor(() => expect(estado.patches[1]).toEqual({ conceder_ajuste: true }));
    await waitFor(() => expect(within(dialogo).getByRole("checkbox", { name: "Conceder ajuste" })).toBeChecked());

    await u.click(within(dialogo).getByRole("button", { name: "Gerar link de senha nova" }));
    expect(await within(dialogo).findByLabelText("Link")).toHaveValue("http://127.0.0.1:8480/convite/token-redefinir");

    expect(await within(dialogo).findByText("Android · Chrome")).toBeInTheDocument();
    await u.click(within(dialogo).getByRole("button", { name: "Encerrar Android · Chrome" }));
    expect(await within(dialogo).findByText("Windows · Edge")).toBeInTheDocument();
    expect(within(dialogo).queryByText("Android · Chrome")).not.toBeInTheDocument();

    await u.click(within(dialogo).getByRole("button", { name: "Desativar conta" }));
    expect(estado.patches).toHaveLength(2);
    await u.click(within(dialogo).getByRole("button", { name: "Desativar Bruno" }));
    expect(await within(dialogo).findByRole("button", { name: "Reativar conta" })).toBeInTheDocument();
    expect(estado.patches[2]).toEqual({ ativo: false });
    expect(within(dialogo).queryByText("Aparelhos conectados")).not.toBeInTheDocument();
  });

  it("liga o acesso à ficha da pessoa; recusa pessoa com outro usuário; avisa pessoa desligada com acesso ativo", async () => {
    const { estado } = servidorDeUsuarios();
    Object.assign(estado.usuarios[0]!, { pessoa: { id: "p-ana", nome: "Ana Fictícia" }, pessoa_desligada: true });
    abrir("/ajustes/usuarios");
    const u = userEvent.setup();

    const ana = await screen.findByRole("button", { name: "Gerenciar Pessoa Sintética" });
    expect(within(ana).getByText("Pessoa desligada")).toBeInTheDocument();

    await u.click(screen.getByRole("button", { name: "Gerenciar Bruno Sintético" }));
    const dialogo = await screen.findByRole("dialog", { name: "Bruno Sintético" });
    const ligar = within(dialogo).getByRole("button", { name: "Desligar da ficha" });
    expect(ligar).toBeDisabled();
    await u.click(within(dialogo).getByRole("button", { name: /^Pessoa/ }));
    await u.click(await screen.findByRole("option", { name: "Carla Fictícia" }));
    await u.click(within(dialogo).getByRole("button", { name: "Ligar" }));
    expect(await within(dialogo).findByText("Esta pessoa já tem outro usuário.")).toBeInTheDocument();

    await u.click(within(dialogo).getByRole("button", { name: /^Pessoa/ }));
    await u.click(await screen.findByRole("option", { name: "Bruno Fictício" }));
    await u.click(within(dialogo).getByRole("button", { name: "Ligar" }));
    expect(await within(dialogo).findByText("Ligado à ficha de Bruno Fictício.")).toBeInTheDocument();
    expect(await screen.findByText(/ficha de Bruno Fictício/, { selector: "span" })).toBeInTheDocument();
  });

  it("última Direção: o servidor recusa e a tela explica", async () => {
    servidorDeUsuarios();
    abrir("/ajustes/usuarios");
    const u = userEvent.setup();
    await u.click(await screen.findByRole("button", { name: "Gerenciar Pessoa Sintética" }));
    const dialogo = await screen.findByRole("dialog", { name: "Pessoa Sintética" });
    expect(within(dialogo).getByText(/Esta é a sua conta/)).toBeInTheDocument();
    await u.click(within(dialogo).getByRole("radio", { name: /Consulta/ }));
    await u.click(within(dialogo).getByRole("button", { name: "Salvar alterações" }));
    expect(await within(dialogo).findByText("Não dá para tirar a última Direção.")).toBeInTheDocument();
    expect(within(dialogo).getByText(/dê o papel Direção a outra pessoa/)).toBeInTheDocument();
  });

  it("sem a capacidade, o menu não mostra Ajustes e a rota explica o 403", async () => {
    servidorFalso({
      "GET /health/ready": pronto,
      "GET /api/v1/eu": () => ({ status: 200, corpo: usuario("administrativo") }),
      "GET /api/v1/usuarios": erro(403, "proibido", "Você não tem permissão para isso."),
    });
    abrir("/ajustes/usuarios");
    expect(await screen.findByText("Só a Direção gerencia os usuários.")).toBeInTheDocument();
    // A janela abre a seção pedida (e mostra a recusa), mas o menu dela não oferece Usuários nem Sistema:
    // para quem não administra, só Perfil e Aparência.
    const secoes = screen.getByRole("navigation", { name: "Seções das configurações" });
    expect(within(secoes).queryByRole("button", { name: "Usuários" })).not.toBeInTheDocument();
    expect(within(secoes).queryByRole("button", { name: "Sistema" })).not.toBeInTheDocument();
    expect(within(secoes).getByRole("button", { name: "Perfil" })).toBeInTheDocument();
    expect(within(secoes).getByRole("button", { name: "Aparência" })).toBeInTheDocument();
  });

  it("o menu segue as capacidades, não o papel", async () => {
    servidorFalso({
      "GET /health/ready": pronto,
      "GET /api/v1/eu": () => ({
        status: 200,
        corpo: { ...usuario("direcao"), capacidades: { administrar_plataforma: false, editar_dados: true } },
      }),
      "GET /api/v1/sistema/protecao": () => ({ status: 200, corpo: { situacao: "sem_backup", protegido_ate: null } }),
    });
    abrir("/");
    expect(await screen.findByRole("heading", { name: "Início" })).toBeInTheDocument();
    const menu = screen.getByRole("navigation", { name: "Principal" });
    expect(within(menu).queryByText("Ajustes")).not.toBeInTheDocument();
    expect(screen.getByText("Nenhuma pendência.")).toBeInTheDocument();
  });
});

describe("Perfil", () => {
  it("mostra os dados, encerra outro aparelho e sai pelo atual", async () => {
    let aparelhos = [
      { id: "a1", dispositivo: "Windows · Edge", criada_em: "2026-12-04T10:00:00.000Z", ultimo_uso_em: "2026-12-04T15:00:00.000Z", atual: true },
      { id: "a2", dispositivo: "Android · Chrome", criada_em: "2026-12-02T10:00:00.000Z", ultimo_uso_em: "2026-12-03T15:00:00.000Z", atual: false },
    ];
    let conectado = true;
    servidorFalso({
      "GET /health/ready": pronto,
      "GET /api/v1/eu": () => (conectado ? { status: 200, corpo: usuario("consulta") } : semSessao()),
      "GET /api/v1/instalacao": instalacao(),
      "GET /api/v1/eu/sessoes": () => ({ status: 200, corpo: aparelhos }),
      "DELETE /api/v1/eu/sessoes/a2": () => {
        aparelhos = aparelhos.filter((a) => a.id !== "a2");
        return { status: 204 };
      },
      "DELETE /api/v1/eu/sessoes/a1": () => {
        conectado = false;
        return { status: 204 };
      },
      "GET /api/v1/sistema/protecao": () => ({ status: 200, corpo: { situacao: "em_dia", protegido_ate: null } }),
    });
    const app = abrir("/");
    const u = userEvent.setup();

    // O menu do perfil (avatar) leva ao Perfil, dentro da janela de Configurações.
    await u.click(await screen.findByRole("button", { name: /^Perfil de / }));
    expect(screen.getByRole("menu", { name: "Perfil" })).toBeInTheDocument();
    await u.click(screen.getByRole("menuitem", { name: "Perfil" }));
    expect(screen.queryByRole("menu")).not.toBeInTheDocument();
    const janela = await screen.findByRole("dialog", { name: "Configurações" });
    expect(await within(janela).findByRole("heading", { name: "Perfil" })).toBeInTheDocument();
    expect(app.router.state.location.search).toEqual({ config: "perfil" });
    expect(screen.getByText("Consulta")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Trocar senha" })).toHaveAttribute("href", "/trocar-senha");
    expect(await screen.findByText("Este aparelho")).toBeInTheDocument();

    await u.click(screen.getByRole("button", { name: "Encerrar Android · Chrome" }));
    expect(await screen.findByRole("button", { name: "Sair deste aparelho" })).toBeInTheDocument();
    expect(screen.queryByText("Android · Chrome")).not.toBeInTheDocument();

    await u.click(screen.getByRole("button", { name: "Sair deste aparelho" }));
    expect(await screen.findByRole("heading", { name: "Entrar" })).toBeInTheDocument();
    expect(app.router.state.location.pathname).toBe("/entrar");
  });
});
