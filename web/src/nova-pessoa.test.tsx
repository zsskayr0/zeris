// Nova pessoa e readmissão: busca enquanto digita, "Encontramos… [Readmitir] [É outra pessoa]", CPF com dígito
// verificador e chave de idempotência. CPFs gerados aqui mesmo; nada real.
import { createMemoryHistory } from "@tanstack/react-router";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App, criarApp } from "@/app";
import { cpfValido, mascararCpf } from "@/lib/cpf";
import { type Banco, criarBanco, rotasPessoas } from "@/teste/pessoas-ficticias";
import { pronto, servidorFalso, usuario } from "@/teste/servidor";

const HOJE = "2026-12-07";

/** CPF sintético com dígitos verificadores certos, montado em tempo de execução. */
function cpfSintetico(base: string): string {
  const d = [...base].map(Number);
  for (const n of [9, 10]) {
    const soma = d.reduce((t, x, i) => t + x * (n + 1 - i), 0);
    const resto = (soma * 10) % 11;
    d.push(resto === 10 ? 0 : resto);
  }
  return d.join("");
}

function abrir() {
  const banco: Banco = criarBanco(HOJE);
  const envios: Array<{ chave: string; corpo: unknown; idempotencia: string | null }> = [];
  const rotas = Object.fromEntries(
    Object.entries(rotasPessoas(banco)).map(([k, f]) => [
      k,
      async (req: Request, params: Record<string, string>) => {
        if (req.method === "POST") {
          envios.push({
            chave: `POST ${new URL(req.url).pathname}`,
            corpo: await req.clone().json(),
            idempotencia: req.headers.get("Idempotency-Key"),
          });
        }
        return f(req, params);
      },
    ]),
  );
  servidorFalso({
    "GET /health/ready": pronto,
    "GET /api/v1/eu": () => ({ status: 200, corpo: { ...usuario("administrativo"), foto: null } }),
    "GET /api/v1/sistema/protecao": () => ({ status: 200, corpo: { situacao: "em_dia", protegido_ate: null } }),
    ...rotas,
  });
  const app = criarApp(createMemoryHistory({ initialEntries: ["/pessoas?novo=true"] }));
  render(<App app={app} />);
  return { app, banco, envios };
}

const janela = () => screen.findByRole("dialog", { name: "Nova pessoa" });

async function escolher(user: ReturnType<typeof userEvent.setup>, dlg: HTMLElement, rotulo: string, opcao: RegExp) {
  await user.click(within(dlg).getByRole("button", { name: new RegExp(`^${rotulo}:`) }));
  await user.click(await screen.findByRole("option", { name: opcao }));
}

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(`${HOJE}T12:00:00-03:00`));
});
afterEach(() => vi.useRealTimers());

describe("CPF", () => {
  it("confere os dígitos verificadores e monta a máscara", () => {
    const bom = cpfSintetico("529982247");
    expect(cpfValido(bom)).toBe(true);
    const ruim = bom.slice(0, 10) + String((Number(bom[10]) + 1) % 10);
    expect(cpfValido(ruim)).toBe(false);
    expect(cpfValido("1".repeat(11))).toBe(false);
    expect(cpfValido(bom.slice(0, 10))).toBe(false);
    expect(mascararCpf(bom)).toBe(`${bom.slice(0, 3)}.${bom.slice(3, 6)}.${bom.slice(6, 9)}-${bom.slice(9)}`);
    expect(mascararCpf("1234")).toBe("123.4");
  });
});

describe("nova pessoa", () => {
  it("cadastra com chave de idempotência e abre o perfil", async () => {
    const user = userEvent.setup();
    const { app, envios } = abrir();
    const dlg = await janela();
    await user.type(within(dlg).getByRole("textbox", { name: "Nome" }), "Renata Inventada");
    const cpf = cpfSintetico("123456789");
    await user.type(within(dlg).getByRole("textbox", { name: "CPF (opcional)" }), cpf);
    await escolher(user, dlg, "Cargo", /Cuidador\(a\) de idosos/);
    await escolher(user, dlg, "Equipe", /PL2D/);
    await user.click(within(dlg).getByRole("button", { name: "Cadastrar" }));
    await waitFor(() => expect(app.router.state.location.pathname).toBe("/pessoas/p-101"));
    expect(await screen.findByText("Pessoa cadastrada.")).toBeInTheDocument();
    expect(envios[0]).toEqual({
      chave: "POST /api/v1/pessoas",
      corpo: {
        nome: "Renata Inventada",
        cpf,
        telefone: null,
        tipo: "clt",
        inicio: HOJE,
        cargo_id: "c-cuidador",
        equipe_id: "e-pl2d",
        tipo_escala: "plantao_12x36",
        especialidade: null,
      },
      idempotencia: expect.stringMatching(/^[0-9a-f-]{36}$/),
    });
  });

  it("valida antes de enviar: nome, cargo, CPF e especialidade do contrato", async () => {
    const user = userEvent.setup();
    const { envios } = abrir();
    const dlg = await janela();
    await user.type(within(dlg).getByRole("textbox", { name: "CPF (opcional)" }), "12345678900");
    await user.click(within(dlg).getByRole("radio", { name: "Contrato" }));
    await user.click(within(dlg).getByRole("button", { name: "Cadastrar" }));
    expect(within(dlg).getByText("Informe o nome.")).toBeInTheDocument();
    expect(within(dlg).getByText("CPF inválido. Confira os dígitos.")).toBeInTheDocument();
    expect(within(dlg).getByText("Escolha o cargo.")).toBeInTheDocument();
    expect(within(dlg).getByText("Informe a especialidade.")).toBeInTheDocument();
    expect(envios).toEqual([]);
  });

  it("CPF já cadastrado: o servidor recusa e o erro aparece no campo", async () => {
    const user = userEvent.setup();
    const { banco } = abrir();
    const dlg = await janela();
    const existente = banco.pessoas.find((p) => p.id === "p-02")!.cpf!;
    await user.type(within(dlg).getByRole("textbox", { name: "Nome" }), "Outra Inventada");
    await user.type(within(dlg).getByRole("textbox", { name: "CPF (opcional)" }), existente);
    // Achou pelo CPF: é a mesma pessoa, mas aqui seguimos como se fosse outra.
    await user.click(await within(dlg).findByRole("button", { name: "É outra pessoa" }));
    await escolher(user, dlg, "Cargo", /Cozinheiro/);
    await user.click(within(dlg).getByRole("button", { name: "Cadastrar" }));
    expect(await within(dlg).findByText("Já existe uma pessoa com este CPF.")).toBeInTheDocument();
  });
});

describe("readmissão", () => {
  it("Encontramos… [Readmitir]: o vínculo novo vem pré-preenchido", async () => {
    const user = userEvent.setup();
    const { app, banco, envios } = abrir();
    const dlg = await janela();
    await user.type(within(dlg).getByRole("textbox", { name: "Nome" }), "joaquim");
    const achado = await within(dlg).findByText(/Encontramos/);
    expect(achado.closest("p")).toHaveTextContent("Encontramos Joaquim Modelo · desligamento em 30/04/2026 · último cargo Cuidador(a) de idosos");
    await user.click(within(dlg).getByRole("button", { name: "Readmitir" }));
    expect(within(dlg).getByText("Readmissão de Joaquim Modelo")).toBeInTheDocument();
    expect(within(dlg).getByRole("button", { name: /^Cargo: Cuidador\(a\) de idosos/ })).toBeInTheDocument();
    await user.click(within(dlg).getByRole("button", { name: "Readmitir" }));
    await waitFor(() => expect(app.router.state.location.pathname).toBe("/pessoas/p-10"));
    expect(envios[0]?.chave).toBe("POST /api/v1/pessoas/p-10/readmitir");
    expect(banco.pessoas.find((p) => p.id === "p-10")!.vinculos).toHaveLength(2);
    expect(await screen.findByText("Readmissão registrada.")).toBeInTheDocument();
  });

  it("É outra pessoa: some o achado e segue o cadastro novo", async () => {
    const user = userEvent.setup();
    abrir();
    const dlg = await janela();
    await user.type(within(dlg).getByRole("textbox", { name: "Nome" }), "Joaquim");
    await user.click(await within(dlg).findByRole("button", { name: "É outra pessoa" }));
    expect(within(dlg).queryByText(/Encontramos/)).not.toBeInTheDocument();
    expect(within(dlg).getByRole("button", { name: "Cadastrar" })).toBeInTheDocument();
  });

  it("quem ainda está na equipe aparece com Abrir perfil, sem readmitir", async () => {
    const user = userEvent.setup();
    abrir();
    const dlg = await janela();
    await user.type(within(dlg).getByRole("textbox", { name: "Nome" }), "Alice");
    expect(await within(dlg).findByText(/já está na equipe/)).toBeInTheDocument();
    expect(within(dlg).getByRole("link", { name: "Abrir perfil" })).toHaveAttribute("href", "/pessoas/p-01");
    expect(within(dlg).queryByRole("button", { name: "Readmitir" })).not.toBeInTheDocument();
  });

  it("vínculo legado sem data de encerramento: pede a data antes de abrir o novo", async () => {
    const user = userEvent.setup();
    const { envios } = abrir();
    const dlg = await janela();
    await user.type(within(dlg).getByRole("textbox", { name: "Nome" }), "Yara");
    expect(await within(dlg).findByText(/encerramento sem data/)).toBeInTheDocument();
    await user.click(within(dlg).getByRole("button", { name: "Readmitir" }));
    const fim = within(dlg).getByRole("textbox", { name: "Fim do vínculo anterior" });
    await user.tripleClick(fim);
    await user.keyboard("31/10/2026");
    await user.tab();
    await user.click(within(dlg).getByRole("button", { name: "Readmitir" }));
    await waitFor(() => expect(envios).toHaveLength(1));
    expect(envios[0]?.corpo).toMatchObject({ encerramento_anterior: "2026-10-31" });
  });
});
