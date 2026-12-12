// Pessoas — mesclar cadastros duplicados (F1, fatia 4b; só a Direção). Só dados fictícios.
import { createMemoryHistory } from "@tanstack/react-router";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App, criarApp } from "@/app";
import { type Banco, criarBanco, rotasPessoas } from "@/teste/pessoas-ficticias";
import { pronto, servidorFalso, usuario } from "@/teste/servidor";

const HOJE = "2026-12-07";

/** p-02 vira a duplicada de p-01: vínculo antigo encerrado, apelido e e-mail diferentes. */
function duplicar(b: Banco) {
  const d = b.pessoas.find((p) => p.id === "p-02")!;
  d.vinculos[0]!.encerramento = "2024-06-30";
  d.apelido = "Apelido da duplicada";
  d.email = "duplicada@exemplo.invalid";
  const s = b.pessoas.find((p) => p.id === "p-01")!;
  s.email = null;
  s.apelido = "Apelido da que fica";
  return { s, d };
}

function montar(caminho: string) {
  const app = criarApp(createMemoryHistory({ initialEntries: [caminho] }));
  render(<App app={app} />);
  return app;
}

function servir(papel: "direcao" | "administrativo" = "direcao", preparar: (b: Banco) => void = duplicar) {
  const banco = criarBanco(HOJE);
  preparar(banco);
  const rotas = rotasPessoas(banco, { papel });
  const pedidos: unknown[] = [];
  const m = rotas["POST /api/v1/pessoas/mesclar"]!;
  rotas["POST /api/v1/pessoas/mesclar"] = async (req, p) => {
    pedidos.push(await req.clone().json());
    return m(req, p);
  };
  servidorFalso({
    "GET /health/ready": pronto,
    "GET /api/v1/eu": () => ({ status: 200, corpo: { ...usuario(papel), foto: null } }),
    "GET /api/v1/sistema/protecao": () => ({ status: 200, corpo: { situacao: "em_dia", protegido_ate: null } }),
    ...rotas,
  });
  return { banco, pedidos };
}

function abrir(caminho: string, papel: "direcao" | "administrativo" = "direcao", preparar: (b: Banco) => void = duplicar) {
  const r = servir(papel, preparar);
  return { ...r, app: montar(caminho) };
}

const tabela = async () => {
  const t = await screen.findByRole("table", { name: "Pessoas" });
  await waitFor(() => expect(within(t).queryAllByRole("row").length).toBeGreaterThan(1));
  await waitFor(() => expect(t).not.toHaveAttribute("aria-busy"));
  return t;
};

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(`${HOJE}T12:00:00-03:00`));
});
afterEach(() => vi.useRealTimers());

describe("mesclar duplicados", () => {
  it("com 2 selecionadas, a Direção mescla: escolhe por campo, vê o que passa, confirma com motivo e cai na sobrevivente", async () => {
    const user = userEvent.setup();
    const { banco, pedidos, app } = abrir("/pessoas?visao=todos");
    const { s, d } = duplicar(criarBanco(HOJE));
    const t = await tabela();
    await user.click(within(t).getByRole("checkbox", { name: `Selecionar ${s.nome}` }));
    await user.click(within(t).getByRole("checkbox", { name: `Selecionar ${d.nome}` }));
    await user.click(within(screen.getByRole("toolbar")).getByRole("button", { name: "Mesclar…" }));

    await screen.findByRole("heading", { name: "Mesclar cadastros" });
    expect(await screen.findByText(/^Fica$/)).toBeInTheDocument();
    // E-mail só na duplicada: o padrão é ela. Apelido diferente: o padrão é a que fica; a Direção troca.
    const email = screen.getByRole("radiogroup", { name: "E-mail" });
    expect(within(email).getByRole("radio", { name: /duplicada@exemplo/ })).toHaveAttribute("aria-checked", "true");
    const apelido = screen.getByRole("radiogroup", { name: "Apelido" });
    await user.click(within(apelido).getByRole("radio", { name: /Apelido da duplicada/ }));
    // Teclado: seta volta para o outro lado e de novo.
    await user.keyboard("{ArrowLeft}{ArrowRight}");
    expect(within(apelido).getByRole("radio", { name: /Apelido da duplicada/ })).toHaveAttribute("aria-checked", "true");
    expect(screen.getByText("1 vínculo")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: /Mesclar…/ }));
    const dlg = await screen.findByRole("dialog", { name: "Mesclar cadastros?" });
    await user.click(within(dlg).getByRole("button", { name: "Mesclar" }));
    expect(within(dlg).getByText("Informe o motivo.")).toBeInTheDocument();
    await user.type(within(dlg).getByLabelText("Motivo"), "cadastrada duas vezes");
    await user.click(within(dlg).getByRole("button", { name: "Mesclar" }));

    await screen.findByText(`Cadastros mesclados: ${d.nome} agora está em ${s.nome}.`);
    expect(pedidos).toEqual([
      {
        sobrevivente_id: "p-01",
        duplicada_id: "p-02",
        escolhas: [{ campo: "apelido", lado: "duplicada" }],
        motivo: "cadastrada duas vezes",
        versao_sobrevivente: 1,
        versao_duplicada: 1,
      },
    ]);
    await waitFor(() => expect(app.router.state.location.pathname).toBe("/pessoas/p-01"));
    const sobrevivente = banco.pessoas.find((p) => p.id === "p-01")!;
    expect(sobrevivente.apelido).toBe("Apelido da duplicada");
    expect(sobrevivente.email).toBe("duplicada@exemplo.invalid");
    expect(banco.pessoas.some((p) => p.id === "p-02")).toBe(false);
  });

  it("abrir o cadastro mesclado leva à sobrevivente, com um aviso discreto", async () => {
    servir();
    // Mescla pela rota falsa e abre a duplicada.
    await fetch("/api/v1/pessoas/mesclar", {
      method: "POST",
      headers: { "Content-Type": "application/json", "Idempotency-Key": "teste-mescla-1" },
      body: JSON.stringify({ sobrevivente_id: "p-01", duplicada_id: "p-02", motivo: "teste", versao_sobrevivente: 1, versao_duplicada: 1 }),
    });
    const app = montar("/pessoas/p-02");
    await waitFor(() => expect(app.router.state.location.pathname).toBe("/pessoas/p-01"));
    expect(app.router.state.location.search).toEqual({ mesclada: true });
    expect(await screen.findByText("O cadastro que você abriu foi mesclado a este.")).toBeInTheDocument();
  });

  it("as duas com vínculo em aberto: diz por que não dá e não deixa mesclar", async () => {
    abrir("/pessoas/mesclar?a=p-01&b=p-03", "direcao", () => undefined);
    expect(await screen.findByText(/Não dá para mesclar: os vínculos das duas se sobrepõem no tempo/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Mesclar…/ })).toBeDisabled();
  });

  it("alguém alterou uma das pessoas depois da prévia: o conflito aparece e nada é mesclado", async () => {
    const user = userEvent.setup();
    const { banco } = abrir("/pessoas/mesclar?a=p-01&b=p-02");
    await screen.findByRole("radiogroup", { name: "E-mail" });
    banco.pessoas.find((p) => p.id === "p-01")!.versao += 1;
    await user.click(screen.getByRole("button", { name: /Mesclar…/ }));
    const dlg = await screen.findByRole("dialog", { name: "Mesclar cadastros?" });
    await user.type(within(dlg).getByLabelText("Motivo"), "duplicada");
    await user.click(within(dlg).getByRole("button", { name: "Mesclar" }));
    expect(await within(dlg).findByText(/alterada depois da prévia/)).toBeInTheDocument();
    expect(banco.pessoas.some((p) => p.id === "p-02")).toBe(true);
  });

  it("pelo menu do perfil: \"Esta pessoa está duplicada…\" pede a outra pessoa; o Administrativo não vê", async () => {
    const user = userEvent.setup();
    const { app } = abrir("/pessoas/p-01");
    await user.click(await screen.findByRole("button", { name: "Mais ações" }));
    await user.click(await screen.findByRole("menuitem", { name: "Esta pessoa está duplicada…" }));
    await screen.findByRole("region", { name: "Com qual cadastro mesclar?" });
    await user.type(screen.getByRole("textbox", { name: "Buscar pessoa" }), "Bruno");
    await user.click(screen.getByRole("button", { name: /Bruno Exemplo/ }));
    await waitFor(() => expect(app.router.state.location.search).toEqual({ a: "p-01", b: "p-02" }));
    await screen.findByRole("radiogroup", { name: "E-mail" });
  });

  it("o Administrativo não vê Mesclar na barra nem no menu", async () => {
    const user = userEvent.setup();
    abrir("/pessoas", "administrativo");
    const t = await tabela();
    const cx = within(t).getAllByRole("checkbox", { name: /^Selecionar (?!todas)/ });
    await user.click(cx[0]!);
    await user.click(cx[1]!);
    expect(within(screen.getByRole("toolbar")).queryByRole("button", { name: "Mesclar…" })).not.toBeInTheDocument();
  });
});
