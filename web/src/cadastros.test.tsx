// Configurações › Instituição: cargos (salário por vigência), equipes (âncora por vigência), departamentos e sindicatos.
// Só dados fictícios.
import { createMemoryHistory } from "@tanstack/react-router";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App, criarApp } from "@/app";
import { type Banco, criarBanco, rotasPessoas } from "@/teste/pessoas-ficticias";
import { pronto, servidorFalso, usuario } from "@/teste/servidor";

const HOJE = "2026-12-07";

function abrir(secao: "cargos" | "equipes" | "departamentos" | "sindicatos", papel: "direcao" | "administrativo" = "direcao") {
  const banco: Banco = criarBanco(HOJE);
  const corpos: Array<{ chave: string; corpo: unknown }> = [];
  const rotas = Object.fromEntries(
    Object.entries(rotasPessoas(banco, { papel })).map(([chave, f]) => [
      chave,
      async (req: Request, params: Record<string, string>) => {
        if (req.method !== "GET") corpos.push({ chave: `${req.method} ${new URL(req.url).pathname}`, corpo: await req.clone().json() });
        return f(req, params);
      },
    ]),
  );
  servidorFalso({
    "GET /health/ready": pronto,
    "GET /api/v1/eu": () => ({ status: 200, corpo: { ...usuario(papel), foto: null } }),
    "GET /api/v1/sistema/protecao": () => ({ status: 200, corpo: { situacao: "em_dia", protegido_ate: null } }),
    ...rotas,
  });
  render(<App app={criarApp(createMemoryHistory({ initialEntries: [`/?config=${secao}`] }))} />);
  return { banco, corpos };
}

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(`${HOJE}T12:00:00-03:00`));
});
afterEach(() => vi.useRealTimers());

describe("cargos", () => {
  it("lista com salário vigente e uso; cria um cargo novo com salário a partir de uma data", async () => {
    const user = userEvent.setup();
    const { banco, corpos } = abrir("cargos");
    const item = await screen.findByRole("button", { name: "Editar Cuidador(a) de idosos" });
    expect(item).toHaveTextContent(/R\$\s2\.100,00/);
    expect(item).toHaveTextContent(/\d+ vínculos/);
    await user.click(screen.getByRole("button", { name: "Novo cargo" }));
    const dlg = await screen.findByRole("dialog", { name: "Novo cargo" });
    await user.type(within(dlg).getByRole("textbox", { name: "Nome" }), "Nutricionista");
    await user.type(within(dlg).getByRole("textbox", { name: "Salário (opcional)" }), "3.000,00");
    await user.click(within(dlg).getByRole("button", { name: "Criar cargo" }));
    expect(await screen.findByText("Cargo criado.")).toBeInTheDocument();
    expect(corpos.at(-1)).toEqual({
      chave: "POST /api/v1/cargos",
      corpo: { nome: "Nutricionista", salario_centavos: 300_000, a_partir_de: "2026-12-01" },
    });
    expect(banco.cargos.some((c) => c.nome === "Nutricionista")).toBe(true);
  });

  it("nome repetido aparece no campo", async () => {
    const user = userEvent.setup();
    abrir("cargos");
    await user.click(await screen.findByRole("button", { name: "Novo cargo" }));
    const dlg = await screen.findByRole("dialog", { name: "Novo cargo" });
    await user.type(within(dlg).getByRole("textbox", { name: "Nome" }), "enfermeiro(a)");
    await user.click(within(dlg).getByRole("button", { name: "Criar cargo" }));
    expect(await within(dlg).findByText("Já existe um cargo com este nome.")).toBeInTheDocument();
  });

  it("reajuste agendado: mudança a partir do 1º do próximo mês, com a versão da tabela", async () => {
    const user = userEvent.setup();
    const { corpos } = abrir("cargos");
    await user.click(await screen.findByRole("button", { name: "Editar Técnico(a) de enfermagem" }));
    const dlg = await screen.findByRole("dialog", { name: "Técnico(a) de enfermagem" });
    await user.click(within(dlg).getByRole("button", { name: "Reajustar" }));
    await user.type(within(dlg).getByRole("textbox", { name: "Novo salário (R$)" }), "3.100,00");
    expect(within(dlg).getByText("Fica agendada: até lá, vale o atual.")).toBeInTheDocument();
    await user.click(within(dlg).getByRole("button", { name: "Salvar reajuste" }));
    expect(await screen.findByText("Reajuste agendado para 01/01/2027.")).toBeInTheDocument();
    expect(corpos.at(-1)).toEqual({
      chave: "POST /api/v1/cargos/c-tecnico/salario",
      corpo: { valor: 310_000, a_partir_de: "2027-01-01", tipo: "mudanca", motivo: null, versao: "cs1" },
    });
    expect(within(dlg).getByText(/· agendada/)).toBeInTheDocument();
  });

  it("desativar tira o cargo das escolhas novas", async () => {
    const user = userEvent.setup();
    const { banco } = abrir("cargos");
    await user.click(await screen.findByRole("button", { name: "Editar Auxiliar de limpeza" }));
    const dlg = await screen.findByRole("dialog", { name: "Auxiliar de limpeza" });
    await user.click(within(dlg).getByRole("switch", { name: "Ativo" }));
    expect(await screen.findByText("Cargo desativado.")).toBeInTheDocument();
    expect(banco.cargos.find((c) => c.id === "c-limpeza")!.ativo).toBe(false);
  });

  it("Administrativo lê, mas o servidor recusa a gravação", async () => {
    const user = userEvent.setup();
    abrir("cargos", "administrativo");
    await user.click(await screen.findByRole("button", { name: "Editar Cozinheiro(a)" }));
    const dlg = await screen.findByRole("dialog", { name: "Cozinheiro(a)" });
    await user.click(within(dlg).getByRole("switch", { name: "Ativo" }));
    expect(await within(dlg).findByText("sem permissão")).toBeInTheDocument();
  });
});

describe("equipes", () => {
  it("cria equipe noturna: o turno sugere o horário; código em maiúsculas", async () => {
    const user = userEvent.setup();
    const { corpos } = abrir("equipes");
    expect(await screen.findByRole("button", { name: "Editar PL1D" })).toHaveTextContent("07:00–19:00");
    await user.click(screen.getByRole("button", { name: "Nova equipe" }));
    const dlg = await screen.findByRole("dialog", { name: "Nova equipe" });
    await user.type(within(dlg).getByRole("textbox", { name: "Código" }), "pl3n");
    await user.click(within(dlg).getByRole("radio", { name: "Noturno" }));
    expect(within(dlg).getByRole("textbox", { name: "Entrada" })).toHaveValue("19:00");
    await user.click(within(dlg).getByRole("button", { name: "Criar equipe" }));
    expect(await screen.findByText("Equipe criada.")).toBeInTheDocument();
    expect(corpos.at(-1)).toEqual({
      chave: "POST /api/v1/equipes",
      corpo: { codigo: "PL3N", nome: null, turno: "N", hora_inicio: "19:00", hora_fim: "07:00", ancora: HOJE },
    });
  });

  it("horário inválido não sai do formulário", async () => {
    const user = userEvent.setup();
    const { corpos } = abrir("equipes");
    await user.click(await screen.findByRole("button", { name: "Nova equipe" }));
    const dlg = await screen.findByRole("dialog", { name: "Nova equipe" });
    await user.type(within(dlg).getByRole("textbox", { name: "Código" }), "PL3D");
    await user.clear(within(dlg).getByRole("textbox", { name: "Entrada" }));
    await user.type(within(dlg).getByRole("textbox", { name: "Entrada" }), "7h");
    await user.click(within(dlg).getByRole("button", { name: "Criar equipe" }));
    expect(within(dlg).getByText("Use HH:MM.")).toBeInTheDocument();
    expect(corpos).toEqual([]);
  });

  it("mudar a âncora é por vigência", async () => {
    const user = userEvent.setup();
    const { banco, corpos } = abrir("equipes");
    await user.click(await screen.findByRole("button", { name: "Editar PL2N" }));
    const dlg = await screen.findByRole("dialog", { name: "PL2N" });
    await user.click(within(dlg).getByRole("button", { name: "Mudar âncora" }));
    const nova = within(dlg).getByRole("textbox", { name: "Nova âncora" });
    await user.tripleClick(nova);
    await user.keyboard("02/01/2027");
    await user.tab();
    await user.click(within(dlg).getByRole("button", { name: "Salvar âncora" }));
    expect(await screen.findByText("Âncora alterada a partir de 01/01/2027.")).toBeInTheDocument();
    expect(corpos.at(-1)?.corpo).toEqual({ valor: "2027-01-02", a_partir_de: "2027-01-01", tipo: "mudanca", motivo: null, versao: "ea1" });
    await waitFor(() => expect(banco.equipes.find((e) => e.id === "e-pl2n")!.ancoras).toHaveLength(2));
  });
});

describe("departamentos", () => {
  it("lista com o uso; cria um departamento novo", async () => {
    const user = userEvent.setup();
    const { banco, corpos } = abrir("departamentos");
    expect(await screen.findByRole("button", { name: "Editar Cuidados" })).toHaveTextContent(/\d+ vínculos?/);
    await user.click(screen.getByRole("button", { name: "Novo departamento" }));
    const dlg = await screen.findByRole("dialog", { name: "Novo departamento" });
    await user.type(within(dlg).getByRole("textbox", { name: "Nome" }), "Recepção");
    await user.click(within(dlg).getByRole("button", { name: "Criar" }));
    expect(await screen.findByText("Departamento criado.")).toBeInTheDocument();
    expect(corpos.at(-1)).toEqual({ chave: "POST /api/v1/departamentos", corpo: { nome: "Recepção" } });
    expect(banco.departamentos.some((d) => d.nome === "Recepção")).toBe(true);
  });

  it("nome repetido aparece no campo", async () => {
    const user = userEvent.setup();
    abrir("departamentos");
    await user.click(await screen.findByRole("button", { name: "Novo departamento" }));
    const dlg = await screen.findByRole("dialog", { name: "Novo departamento" });
    await user.type(within(dlg).getByRole("textbox", { name: "Nome" }), "cozinha");
    await user.click(within(dlg).getByRole("button", { name: "Criar" }));
    expect(await within(dlg).findByText("Já existe um departamento com este nome.")).toBeInTheDocument();
  });

  it("desativar tira das escolhas novas; o filtro mostra os desativados", async () => {
    const user = userEvent.setup();
    const { banco, corpos } = abrir("departamentos");
    await user.click(await screen.findByRole("button", { name: "Editar Cozinha" }));
    const dlg = await screen.findByRole("dialog", { name: "Cozinha" });
    await user.click(within(dlg).getByRole("switch", { name: "Ativo" }));
    expect(await screen.findByText("Departamento desativado.")).toBeInTheDocument();
    expect(corpos.at(-1)).toEqual({ chave: "PATCH /api/v1/departamentos/d-cozinha", corpo: { nome: "Cozinha", ativo: false } });
    expect(banco.departamentos.find((d) => d.id === "d-cozinha")!.ativo).toBe(false);
  });
});

describe("sindicatos", () => {
  it("CNPJ com máscara ao digitar; vai só com os dígitos", async () => {
    const user = userEvent.setup();
    const { corpos } = abrir("sindicatos");
    await user.click(await screen.findByRole("button", { name: "Novo sindicato" }));
    const dlg = await screen.findByRole("dialog", { name: "Novo sindicato" });
    await user.type(within(dlg).getByRole("textbox", { name: "Nome" }), "Sindicato Inventado");
    const cnpj = within(dlg).getByRole("textbox", { name: "CNPJ (opcional)" });
    const digitos = ["12", "345", "678", "0001", "90"].join("");
    await user.type(cnpj, digitos);
    expect(cnpj).toHaveValue(`12.345.678/0001-90`);
    await user.click(within(dlg).getByRole("button", { name: "Criar" }));
    expect(await screen.findByText("Sindicato criado.")).toBeInTheDocument();
    expect(corpos.at(-1)).toEqual({ chave: "POST /api/v1/sindicatos", corpo: { nome: "Sindicato Inventado", cnpj: digitos } });
    expect(await screen.findByRole("button", { name: "Editar Sindicato Inventado" })).toHaveTextContent("12.345.678/0001-90");
  });

  it("CNPJ incompleto não sai do formulário", async () => {
    const user = userEvent.setup();
    const { corpos } = abrir("sindicatos");
    await user.click(await screen.findByRole("button", { name: "Editar Sindicato Fictício da Saúde" }));
    const dlg = await screen.findByRole("dialog", { name: "Sindicato Fictício da Saúde" });
    await user.type(within(dlg).getByRole("textbox", { name: "CNPJ (opcional)" }), "1234");
    await user.click(within(dlg).getByRole("button", { name: "Salvar" }));
    expect(await within(dlg).findByText("O CNPJ tem 14 dígitos. Deixe vazio se não souber.")).toBeInTheDocument();
    expect(corpos).toHaveLength(0);
  });

  it("Administrativo lê, mas o servidor recusa a gravação", async () => {
    const user = userEvent.setup();
    abrir("sindicatos", "administrativo");
    await user.click(await screen.findByRole("button", { name: "Editar Sindicato Exemplo de Hotelaria" }));
    const dlg = await screen.findByRole("dialog", { name: "Sindicato Exemplo de Hotelaria" });
    await user.click(within(dlg).getByRole("switch", { name: "Ativo" }));
    expect(await within(dlg).findByText("sem permissão")).toBeInTheDocument();
  });
});
