// Fluxos de ponta a ponta da interface, com o servidor substituído por respostas sintéticas.
import { createMemoryHistory } from "@tanstack/react-router";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { App, criarApp } from "@/app";
import { pronto, semSessao, servidorFalso, usuario } from "@/teste/servidor";

function abrir(caminho: string) {
  const app = criarApp(createMemoryHistory({ initialEntries: [caminho] }));
  render(<App app={app} />);
  return app;
}

const estadoVazio = {
  versao_app: "0.1.0",
  versao_banco: 1,
  versao_banco_suportada: 1,
  banco_integro: true,
  iniciado_em: "2026-12-04T14:00:00.000Z",
  usuarios_ativos: 1,
  sessoes_ativas: 1,
  documentos_registrados: 0,
  documentos_bytes: 0,
  disco_livre_bytes: 100 * 1024 ** 3,
  ultimo_snapshot: null,
  protecao: { situacao: "sem_backup", protegido_ate: null },
  backups: [],
};

describe("entrar", () => {
  it("sem sessão leva ao login; senha errada avisa; troca obrigatória vem em seguida", async () => {
    let tentativas = 0;
    const chamadas = servidorFalso({
      "GET /health/ready": pronto,
      "GET /api/v1/eu": semSessao,
      "POST /api/v1/sessao": async (req) => {
        const corpo = (await req.json()) as { login: string; senha: string; dispositivo: string };
        expect(corpo.login).toBe("direcao");
        expect(corpo.dispositivo).toMatch(/ · /);
        tentativas++;
        return tentativas === 1
          ? { status: 401, corpo: { erro: "nao_autenticado", mensagem: "Entre com seu login e senha." } }
          : { status: 200, corpo: usuario("direcao", true) };
      },
    });
    const app = abrir("/ajustes/sistema");
    const u = userEvent.setup();

    expect(await screen.findByRole("heading", { name: "Entrar" })).toBeInTheDocument();
    expect(app.router.state.location.pathname).toBe("/entrar");
    expect(app.router.state.location.search).toEqual({ voltar: "/ajustes/sistema" });

    await u.type(screen.getByLabelText("Usuário"), "direcao");
    await u.type(screen.getByLabelText("Senha"), "senha-sintetica-errada");
    await u.click(screen.getByRole("button", { name: "Entrar" }));
    expect(await screen.findByText("Usuário ou senha não conferem.")).toBeInTheDocument();
    expect(screen.getByLabelText("Senha")).toHaveValue("");

    await u.type(screen.getByLabelText("Senha"), "senha-sintetica-123");
    await u.click(screen.getByRole("button", { name: "Entrar" }));
    expect(await screen.findByRole("heading", { name: "Trocar senha" })).toBeInTheDocument();
    expect(screen.getByText("Por segurança, defina uma senha só sua antes de continuar.")).toBeInTheDocument();
    expect(chamadas.filter((c) => c === "POST /api/v1/sessao")).toHaveLength(2);
  });

  it("campos vazios não chegam ao servidor", async () => {
    const chamadas = servidorFalso({ "GET /health/ready": pronto, "GET /api/v1/eu": semSessao });
    abrir("/entrar");
    const u = userEvent.setup();
    await u.click(await screen.findByRole("button", { name: "Entrar" }));
    expect(await screen.findByText("Informe o usuário.")).toBeInTheDocument();
    expect(screen.getByText("Informe a senha.")).toBeInTheDocument();
    expect(chamadas).not.toContain("POST /api/v1/sessao");
  });
});

describe("trocar senha", () => {
  it("confere a repetição antes de enviar e libera o Início depois", async () => {
    let eu = usuario("administrativo", true);
    const chamadas = servidorFalso({
      "GET /health/ready": pronto,
      "GET /api/v1/eu": () => ({ status: 200, corpo: eu }),
      "GET /api/v1/sistema/protecao": () => ({ status: 200, corpo: { situacao: "sem_backup", protegido_ate: null } }),
      "POST /api/v1/eu/senha": async (req) => {
        const corpo = (await req.json()) as Record<string, string>;
        expect(Object.keys(corpo).sort()).toEqual(["senha_atual", "senha_nova"]);
        eu = { ...eu, trocar_senha: false };
        return { status: 200, corpo: eu };
      },
    });
    const app = abrir("/");
    const u = userEvent.setup();

    expect(await screen.findByRole("heading", { name: "Trocar senha" })).toBeInTheDocument();
    expect(app.router.state.location.pathname).toBe("/trocar-senha");

    await u.type(screen.getByLabelText("Senha atual"), "senha-sintetica-123");
    await u.type(screen.getByLabelText("Senha nova"), "uma-frase-sintetica");
    await u.type(screen.getByLabelText("Repita a senha nova"), "outra-frase");
    await u.click(screen.getByRole("button", { name: "Salvar senha nova" }));
    expect(await screen.findByText("As senhas não conferem.")).toBeInTheDocument();
    expect(chamadas).not.toContain("POST /api/v1/eu/senha");

    await u.clear(screen.getByLabelText("Repita a senha nova"));
    await u.type(screen.getByLabelText("Repita a senha nova"), "uma-frase-sintetica");
    await u.click(screen.getByRole("button", { name: "Salvar senha nova" }));
    expect(await screen.findByRole("heading", { name: "Início" })).toBeInTheDocument();
  });
});

describe("casca e papéis", () => {
  it("Direção vê o estado do sistema e a pendência de backup", async () => {
    servidorFalso({
      "GET /health/ready": pronto,
      "GET /api/v1/eu": () => ({ status: 200, corpo: usuario("direcao") }),
      "GET /api/v1/sistema/protecao": () => ({ status: 200, corpo: { situacao: "sem_backup", protegido_ate: null } }),
      "GET /api/v1/sistema/estado": () => ({ status: 200, corpo: estadoVazio }),
    });
    abrir("/");
    const u = userEvent.setup();

    expect(await screen.findByText("Backup externo ainda não configurado")).toBeInTheDocument();
    expect(screen.getAllByText("Sem backup externo").length).toBeGreaterThan(0);

    // A pendência leva à janela de Configurações, já na seção Sistema.
    await u.click(screen.getByRole("link", { name: /Backup externo ainda não configurado/ }));
    const janela = await screen.findByRole("dialog", { name: "Configurações" });
    expect(await within(janela).findByRole("heading", { name: "Estado do sistema" })).toBeInTheDocument();
    expect(within(janela).getByRole("button", { name: "Sistema" })).toHaveAttribute("aria-current", "page");
    expect(await screen.findByText("Nenhum destino de backup configurado.")).toBeInTheDocument();
    expect(screen.getByText("Íntegro")).toBeInTheDocument();
    expect(screen.getByText("100 GB")).toBeInTheDocument();
  });

  it("Consulta não vê Ajustes nem a pendência de backup", async () => {
    servidorFalso({
      "GET /health/ready": pronto,
      "GET /api/v1/eu": () => ({ status: 200, corpo: usuario("consulta") }),
      "GET /api/v1/sistema/protecao": () => ({ status: 200, corpo: { situacao: "sem_backup", protegido_ate: null } }),
    });
    abrir("/");
    expect(await screen.findByText("Nenhuma pendência.")).toBeInTheDocument();
    expect(screen.queryByRole("link", { name: "Sistema" })).not.toBeInTheDocument();
    expect(screen.queryByRole("link", { name: "Usuários" })).not.toBeInTheDocument();
  });

  it("a recusa do servidor aparece mesmo se alguém abrir o endereço direto", async () => {
    servidorFalso({
      "GET /health/ready": pronto,
      "GET /api/v1/eu": () => ({ status: 200, corpo: usuario("consulta") }),
      "GET /api/v1/sistema/protecao": () => ({ status: 200, corpo: { situacao: "sem_backup", protegido_ate: null } }),
      "GET /api/v1/sistema/estado": () => ({
        status: 403,
        corpo: { erro: "proibido", mensagem: "Você não tem permissão para isso." },
      }),
    });
    abrir("/ajustes/sistema");
    expect(await screen.findByText("Só a Direção vê o estado do sistema.")).toBeInTheDocument();
  });

  it("sessão que cai no meio do uso volta ao login", async () => {
    let valida = true;
    servidorFalso({
      "GET /health/ready": pronto,
      "GET /api/v1/eu": () => (valida ? { status: 200, corpo: usuario("direcao") } : semSessao()),
      "GET /api/v1/sistema/protecao": () => ({ status: 200, corpo: { situacao: "sem_backup", protegido_ate: null } }),
      "GET /api/v1/sistema/estado": () => semSessao(),
    });
    const app = abrir("/");
    const u = userEvent.setup();
    await screen.findByRole("heading", { name: "Início" });
    const pendencia = await screen.findByRole("link", { name: /Backup externo ainda não configurado/ });
    valida = false;
    await u.click(pendencia);
    expect(await screen.findByRole("button", { name: "Entrar" })).toBeInTheDocument();
    expect(app.router.state.location.pathname).toBe("/entrar");
  });

  it("servidor fora do ar aparece na faixa de conexão", async () => {
    servidorFalso({
      "GET /health/ready": () => ({ status: 503, corpo: { banco: false, disco: true } }),
      "GET /api/v1/eu": semSessao,
    });
    abrir("/entrar");
    expect(await screen.findByText(/O servidor está com problema desde/)).toBeInTheDocument();
  });
});
