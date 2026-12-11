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

function abrir(caminho = "/pessoas?novo=true") {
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
  const app = criarApp(createMemoryHistory({ initialEntries: [caminho] }));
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
  it("o cargo preenche o tipo de vínculo e a escala, sem passar por cima do que foi escolhido à mão", async () => {
    const user = userEvent.setup();
    abrir();
    const dlg = await janela();
    await escolher(user, dlg, "Cargo", /Fisioterapeuta/);
    expect(within(dlg).getByRole("radio", { name: "Contrato" })).toHaveAttribute("aria-checked", "true");
    expect(within(dlg).getByRole("button", { name: /^Equipe:/ })).toHaveTextContent("Jornada programada");
    expect(within(dlg).getByText("Tipo de vínculo e escala preenchidos pelo cargo. Pode trocar.")).toBeInTheDocument();

    await user.click(within(dlg).getByRole("radio", { name: "Informal" }));
    await escolher(user, dlg, "Cargo", /Cozinheiro/);
    expect(within(dlg).getByRole("radio", { name: "Informal" })).toHaveAttribute("aria-checked", "true");
    expect(within(dlg).getByRole("button", { name: /^Equipe:/ })).toHaveTextContent("Sem equipe");
  });

  it("no quadro, o cadastro rápido fica onde está e oferece Abrir ficha completa", async () => {
    const user = userEvent.setup();
    const { app } = abrir("/pessoas?aba=quadro&novo=true");
    const dlg = await screen.findByRole("dialog", { name: "Novo funcionário" });
    await user.type(within(dlg).getByRole("textbox", { name: "Nome" }), "Renata Inventada");
    await escolher(user, dlg, "Cargo", /Cuidador\(a\) de idosos/);
    await escolher(user, dlg, "Equipe", /PL2D/);
    await user.click(within(dlg).getByRole("button", { name: "Cadastrar" }));
    await screen.findByText("Pessoa cadastrada.");
    expect(app.router.state.location.pathname).toBe("/pessoas");
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Novo funcionário" })).not.toBeInTheDocument());
    await user.click(screen.getByRole("button", { name: "Abrir ficha completa" }));
    await waitFor(() => expect(app.router.state.location.pathname).toBe("/pessoas/p-101"));
  });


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
    expect(envios.filter((e) => e.chave === "POST /api/v1/pessoas")[0]).toEqual({
      chave: "POST /api/v1/pessoas",
      corpo: {
        nome: "Renata Inventada",
        cpf,
        matricula: null,
        telefone: null,
        tipo: "clt",
        inicio: HOJE,
        cargo_id: "c-cuidador",
        tipo_escala: "plantao_12x36",
        equipe_id: "e-pl2d",
        turno: null,
        especialidade: null,
      },
      idempotencia: expect.stringMatching(/^[0-9a-f-]{36}$/),
    });
  });

  it("matrícula: vem com a próxima livre; sem tocar, o servidor escolhe; número já usado volta à sugestão", async () => {
    const user = userEvent.setup();
    const { envios } = abrir();
    const dlg = await janela();
    await user.type(within(dlg).getByRole("textbox", { name: "Nome" }), "Teo Fictício");
    await escolher(user, dlg, "Cargo", /Cozinheiro/);
    const campo = within(dlg).getByRole("textbox", { name: "Matrícula" });
    await waitFor(() => expect(campo).toHaveValue("30"));
    await user.clear(campo);
    await user.type(campo, "#7");
    expect(campo).toHaveValue("7");
    await user.click(within(dlg).getByRole("button", { name: "Cadastrar" }));
    expect(await within(dlg).findByText("A matrícula #7 já foi usada. Sugerimos a próxima livre.")).toBeInTheDocument();
    expect(campo).toHaveValue("30");
    await user.clear(campo);
    await user.type(campo, "998");
    await user.click(within(dlg).getByRole("button", { name: "Cadastrar" }));
    expect((await screen.findAllByText("#998")).length).toBeGreaterThan(0);
    expect(envios.filter((e) => e.chave === "POST /api/v1/pessoas").map((e) => (e.corpo as { matricula: number }).matricula)).toEqual([7, 998]);
  });

  it("externo: sem número, a não ser que se informe um", async () => {
    const user = userEvent.setup();
    abrir();
    const dlg = await janela();
    await user.click(within(dlg).getByRole("radio", { name: "Externo" }));
    expect(within(dlg).getByRole("textbox", { name: "Matrícula" })).toHaveValue("");
  });

  it("valida antes de enviar: nome, CPF, cargo na CLT e especialidade do contrato", async () => {
    const user = userEvent.setup();
    const { envios } = abrir();
    const dlg = await janela();
    await user.type(within(dlg).getByRole("textbox", { name: "CPF (opcional)" }), "12345678900");
    await user.click(within(dlg).getByRole("button", { name: "Cadastrar" }));
    expect(within(dlg).getByText("Informe o nome.")).toBeInTheDocument();
    expect(within(dlg).getByText("CPF inválido. Confira os dígitos.")).toBeInTheDocument();
    expect(within(dlg).getByText("Escolha o cargo.")).toBeInTheDocument();
    // No contrato o cargo é opcional, a especialidade não.
    await user.click(within(dlg).getByRole("radio", { name: "Contrato" }));
    await user.click(within(dlg).getByRole("button", { name: "Cadastrar" }));
    expect(within(dlg).getByText("Informe a especialidade.")).toBeInTheDocument();
    expect(within(dlg).queryByText("Escolha o cargo.")).not.toBeInTheDocument();
    expect(envios.filter((e) => e.chave === "POST /api/v1/pessoas")).toEqual([]);
  });

  it("externo: sem cargo nem escala; pede telefone e chave PIX", async () => {
    const user = userEvent.setup();
    const { app, envios } = abrir();
    const dlg = await janela();
    await user.type(within(dlg).getByRole("textbox", { name: "Nome" }), "Plantonista Inventado");
    await user.click(within(dlg).getByRole("radio", { name: "Externo" }));
    expect(within(dlg).queryByRole("button", { name: /^Cargo:/ })).not.toBeInTheDocument();
    await user.click(within(dlg).getByRole("button", { name: "Cadastrar" }));
    expect(within(dlg).getByText("Informe o telefone do externo.")).toBeInTheDocument();
    expect(within(dlg).getByText("Informe a chave PIX.")).toBeInTheDocument();
    await user.type(within(dlg).getByRole("textbox", { name: "Telefone" }), "contato-ficticio");
    await user.type(within(dlg).getByRole("textbox", { name: "Chave PIX" }), "pix-ficticio@exemplo.invalid");
    await user.click(within(dlg).getByRole("button", { name: "Cadastrar" }));
    await waitFor(() => expect(app.router.state.location.pathname).toBe("/pessoas/p-101"));
    expect(envios.find((e) => e.chave === "POST /api/v1/pessoas")?.corpo).toEqual({
      tipo: "externo_extra",
      inicio: null,
      nome: "Plantonista Inventado",
      cpf: null,
      matricula: null,
      telefone: "contato-ficticio",
      pix_chave: "pix-ficticio@exemplo.invalid",
    });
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
    // A readmissão ganha matrícula nova (D29); a antiga continua com o vínculo de antes.
    expect(within(dlg).getByRole("textbox", { name: "Matrícula" })).toHaveValue("30");
    await user.click(within(dlg).getByRole("button", { name: "Readmitir" }));
    await waitFor(() => expect(app.router.state.location.pathname).toBe("/pessoas/p-10"));
    expect(envios.find((e) => e.chave === "POST /api/v1/pessoas/p-10/readmitir")?.corpo).toEqual({
      tipo: "clt",
      matricula: null,
      inicio: HOJE,
      cargo_id: "c-cuidador",
      tipo_escala: "plantao_12x36",
      equipe_id: "e-pl2d",
      turno: null,
      especialidade: null,
    });
    expect(banco.pessoas.find((p) => p.id === "p-10")!.vinculos.map((v) => v.matricula)).toEqual([12, 30]);
    expect(await screen.findByText("Readmissão registrada.")).toBeInTheDocument();
    expect(screen.getByText(/^antes/).closest("p")).toHaveTextContent("antes #12 · 2021–2026");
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

  it("vínculo legado com encerramento em data desconhecida: já está fechado, readmite direto", async () => {
    const user = userEvent.setup();
    const { app, envios } = abrir();
    const dlg = await janela();
    await user.type(within(dlg).getByRole("textbox", { name: "Nome" }), "Yara");
    expect(await within(dlg).findByText(/encerramento sem data/)).toBeInTheDocument();
    await user.click(within(dlg).getByRole("button", { name: "Readmitir" }));
    await user.click(within(dlg).getByRole("button", { name: "Readmitir" }));
    await waitFor(() => expect(app.router.state.location.pathname).toBe("/pessoas/p-24"));
    expect(envios.find((e) => e.chave.endsWith("/readmitir"))?.corpo).not.toHaveProperty("encerrar_anterior");
  });

  it("a busca vai no corpo (POST), para o CPF não ir na URL", async () => {
    const user = userEvent.setup();
    const { envios } = abrir();
    const dlg = await janela();
    await user.type(within(dlg).getByRole("textbox", { name: "Nome" }), "Joaquim");
    await within(dlg).findByText(/Encontramos/);
    expect(envios.find((e) => e.chave === "POST /api/v1/pessoas/readmissao/busca")?.corpo).toEqual({ busca: "Joaquim" });
  });
});
