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
  it("tabela na ordem da casa, com código, regime, jornada, carga e salário", async () => {
    abrir("cargos");
    const t = await screen.findByRole("table", { name: "Cargos" });
    await waitFor(() => expect(within(t).getAllByRole("row").length).toBeGreaterThan(3));
    const nomes = within(t)
      .getAllByRole("button", { name: /^Editar / })
      .map((b) => b.getAttribute("aria-label")!.replace("Editar ", ""));
    // Com ordem primeiro (10, 20, 30); sem ordem, pelo nome. O desativado fica fora do filtro "Ativos".
    expect(nomes.slice(0, 3)).toEqual(["Técnico(a) de enfermagem", "Cuidador(a) de idosos", "Cozinheiro(a)"]);
    expect(nomes).not.toContain("Porteiro(a)");
    const cuidador = within(t).getByRole("button", { name: "Editar Cuidador(a) de idosos" }).closest("tr")!;
    expect(cuidador).toHaveTextContent("13");
    expect(cuidador).toHaveTextContent("12x36");
    expect(cuidador).toHaveTextContent("07:00–19:00");
    expect(cuidador).toHaveTextContent("180 h/mês");
    expect(cuidador).toHaveTextContent(/R\$\s2\.100,00/);
  });

  it("ordena por coluna e volta para a ordem da casa", async () => {
    const user = userEvent.setup();
    abrir("cargos");
    const t = await screen.findByRole("table", { name: "Cargos" });
    await user.click(within(t).getByRole("button", { name: "Salário" }));
    await user.click(within(t).getByRole("button", { name: "Salário" }));
    const primeiro = () => within(t).getAllByRole("button", { name: /^Editar / })[0]!.getAttribute("aria-label");
    expect(primeiro()).toBe("Editar Enfermeiro(a)");
    expect(within(t).getByRole("button", { name: "Reordenar Enfermeiro(a)" })).toHaveAttribute("aria-disabled", "true");
    await user.click(within(t).getByRole("button", { name: "Ordem" }));
    expect(primeiro()).toBe("Editar Técnico(a) de enfermagem");
  });

  it("reordena pelo teclado: um PATCH de padrões completos por cargo que mudou de lugar", async () => {
    const user = userEvent.setup();
    const { banco, corpos } = abrir("cargos");
    const alca = await screen.findByRole("button", { name: "Reordenar Cozinheiro(a)" });
    alca.focus();
    await user.keyboard("{ArrowUp}");
    await waitFor(() => expect(banco.cargos.find((c) => c.id === "c-cozinha")!.padroes.ordem).toBe(20));
    expect(corpos[0]).toEqual({
      chave: "PATCH /api/v1/cargos/c-cozinha",
      corpo: {
        padroes: {
          codigo: "21",
          ordem: 20,
          vinculo_padrao: "clt",
          regime: "expediente_5x2",
          dias_trabalho: "Segunda a Sexta",
          hora_inicio: "06:00",
          hora_fim: "15:48",
          carga_horaria: { minutos: 2640, unidade: "semanal" },
        },
      },
    });
    expect(corpos[1]).toMatchObject({ chave: "PATCH /api/v1/cargos/c-cuidador", corpo: { padroes: { ordem: 30, codigo: "13" } } });
    expect(corpos.some((c) => c.chave === "PATCH /api/v1/cargos/c-tecnico")).toBe(false); // não mudou de lugar
    expect(await screen.findByText("Cozinheiro(a) na posição 2 de 7.")).toBeInTheDocument();
  });

  it("cria o cargo completo: identificação, jornada e salário vigente desde", async () => {
    const user = userEvent.setup();
    const { banco, corpos } = abrir("cargos");
    await user.click(await screen.findByRole("button", { name: "Novo cargo" }));
    const dlg = await screen.findByRole("dialog", { name: "Novo cargo" });
    await user.type(within(dlg).getByRole("textbox", { name: "Nome" }), "Nutricionista");
    await user.type(within(dlg).getByRole("textbox", { name: "Código (opcional)" }), "30");
    await user.type(within(dlg).getByRole("textbox", { name: "CBO (opcional)" }), "2237-10");
    await user.click(within(dlg).getByRole("radio", { name: "Contrato" }));
    expect(within(dlg).getByRole("radio", { name: "Expediente fixo" })).toHaveAttribute("aria-checked", "true");
    expect(within(dlg).getByRole("textbox", { name: "Dias de trabalho" })).toHaveValue("Segunda a Sexta");
    await user.click(within(dlg).getByRole("button", { name: "Segunda a Sábado" }));
    await user.type(within(dlg).getByRole("textbox", { name: "Início" }), "800");
    await user.type(within(dlg).getByRole("textbox", { name: "Fim" }), "12:00");
    expect(within(dlg).getByRole("textbox", { name: "Início" })).toHaveValue("08:00");
    await user.type(within(dlg).getByRole("textbox", { name: "Carga horária (horas)" }), "20");
    await user.type(within(dlg).getByRole("textbox", { name: "Observação (opcional)" }), "Cardápio quinzenal");
    await user.type(within(dlg).getByRole("textbox", { name: "Salário (opcional)" }), "3.000,00");
    await user.click(within(dlg).getByRole("button", { name: "Criar cargo" }));
    expect(await screen.findByText("Cargo criado.")).toBeInTheDocument();
    expect(corpos.at(-1)).toEqual({
      chave: "POST /api/v1/cargos",
      corpo: {
        nome: "Nutricionista",
        cbo: "2237-10",
        salario_centavos: 300_000,
        a_partir_de: "2026-12-01",
        padroes: {
          codigo: "30",
          ordem: 40,
          vinculo_padrao: "contrato",
          departamento_padrao_id: null,
          extra_em_holerite: false,
          regime: "expediente_5x2",
          dias_trabalho: "Segunda a Sábado",
          hora_inicio: "08:00",
          hora_fim: "12:00",
          carga_horaria: { minutos: 1200, unidade: "semanal" },
          observacao: "Cardápio quinzenal",
        },
      },
    });
    expect(banco.cargos.some((c) => c.nome === "Nutricionista")).toBe(true);
  });

  it("código repetido e horário pela metade aparecem no campo", async () => {
    const user = userEvent.setup();
    const { corpos } = abrir("cargos");
    await user.click(await screen.findByRole("button", { name: "Novo cargo" }));
    const dlg = await screen.findByRole("dialog", { name: "Novo cargo" });
    await user.type(within(dlg).getByRole("textbox", { name: "Nome" }), "Recepcionista");
    await user.type(within(dlg).getByRole("textbox", { name: "Início" }), "08:00");
    await user.click(within(dlg).getByRole("button", { name: "Criar cargo" }));
    expect(within(dlg).getByText("Informe início e fim.")).toBeInTheDocument();
    expect(corpos).toEqual([]);
    await user.type(within(dlg).getByRole("textbox", { name: "Fim" }), "17:00");
    await user.type(within(dlg).getByRole("textbox", { name: "Código (opcional)" }), "13");
    await user.click(within(dlg).getByRole("button", { name: "Criar cargo" }));
    expect(await within(dlg).findByText("Já existe um cargo com este código.")).toBeInTheDocument();
  });

  it("editar manda nome, CBO e padrões completos, mantendo a ordem", async () => {
    const user = userEvent.setup();
    const { corpos } = abrir("cargos");
    await user.click(await screen.findByRole("button", { name: "Editar Cozinheiro(a)" }));
    const dlg = await screen.findByRole("dialog", { name: "Cozinheiro(a)" });
    expect(within(dlg).queryByRole("button", { name: "Salvar" })).not.toBeInTheDocument(); // nada mudou ainda
    const carga = within(dlg).getByRole("textbox", { name: "Carga horária (horas)" });
    expect(carga).toHaveValue("44");
    await user.clear(carga);
    await user.type(carga, "40");
    await user.click(within(dlg).getByRole("radio", { name: "Mês" }));
    await user.click(within(dlg).getByRole("button", { name: /^Departamento padrão/ }));
    await user.click(await screen.findByRole("option", { name: /^Cozinha/ }));
    await user.click(within(dlg).getByRole("switch", { name: "Extra em holerite" }));
    await user.click(within(dlg).getByRole("button", { name: "Salvar" }));
    expect(await screen.findByText("Cargo salvo.")).toBeInTheDocument();
    expect(corpos.at(-1)).toEqual({
      chave: "PATCH /api/v1/cargos/c-cozinha",
      corpo: {
        nome: "Cozinheiro(a)",
        cbo: "",
        padroes: {
          codigo: "21",
          ordem: 30,
          vinculo_padrao: "clt",
          departamento_padrao_id: "d-cozinha",
          extra_em_holerite: true,
          regime: "expediente_5x2",
          dias_trabalho: "Segunda a Sexta",
          hora_inicio: "06:00",
          hora_fim: "15:48",
          carga_horaria: { minutos: 2400, unidade: "mensal" },
          observacao: null,
        },
      },
    });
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
    expect(within(dlg).getByText("a partir de 01/01/27 · agendada")).toBeInTheDocument();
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
    await user.click(screen.getByRole("button", { name: "Novo plantão" }));
    const dlg = await screen.findByRole("dialog", { name: "Novo plantão" });
    await user.type(within(dlg).getByRole("textbox", { name: "Código" }), "pl3n");
    await user.click(within(dlg).getByRole("radio", { name: "Noturno" }));
    expect(within(dlg).getByRole("textbox", { name: "Entrada" })).toHaveValue("19:00");
    await user.click(within(dlg).getByRole("button", { name: "Criar plantão" }));
    expect(await screen.findByText("Plantão criado.")).toBeInTheDocument();
    expect(corpos.at(-1)).toEqual({
      chave: "POST /api/v1/equipes",
      corpo: { codigo: "PL3N", nome: null, turno: "N", hora_inicio: "19:00", hora_fim: "07:00", ancora: HOJE },
    });
  });

  it("turno e horário que não batem: avisa na hora e oferece o turno certo; a correção manda os dois juntos", async () => {
    const user = userEvent.setup();
    const { banco, corpos } = abrir("equipes");
    await user.click(await screen.findByRole("button", { name: "Editar PL1D" }));
    const dlg = await screen.findByRole("dialog", { name: "PL1D" });
    const entrada = within(dlg).getByRole("textbox", { name: "Entrada" });
    const saida = within(dlg).getByRole("textbox", { name: "Saída" });
    await user.clear(entrada);
    await user.type(entrada, "19:00");
    await user.clear(saida);
    await user.type(saida, "07:00");
    expect(within(dlg).getByText(/19:00–07:00 atravessa a meia-noite: o turno é noturno, não diurno/)).toBeInTheDocument();
    await user.click(within(dlg).getByRole("button", { name: "Salvar" }));
    expect(within(dlg).getByText("O turno não bate com o horário. Veja o aviso acima.")).toBeInTheDocument();
    expect(corpos).toEqual([]);
    await user.click(within(dlg).getByRole("button", { name: "Usar noturno" }));
    expect(within(dlg).getByRole("radio", { name: "Noturno" })).toHaveAttribute("aria-checked", "true");
    await user.click(within(dlg).getByRole("button", { name: "Salvar" }));
    expect(await screen.findByText("Plantão salvo.")).toBeInTheDocument();
    expect(corpos.at(-1)).toEqual({
      chave: "PATCH /api/v1/equipes/e-pl1d",
      corpo: { codigo: "PL1D", nome: null, turno: "N", hora_inicio: "19:00", hora_fim: "07:00" },
    });
    expect(banco.equipes.find((e) => e.codigo === "PL1D")!.turno).toBe("N");
  });

  it("horário inválido não sai do formulário", async () => {
    const user = userEvent.setup();
    const { corpos } = abrir("equipes");
    await user.click(await screen.findByRole("button", { name: "Novo plantão" }));
    const dlg = await screen.findByRole("dialog", { name: "Novo plantão" });
    await user.type(within(dlg).getByRole("textbox", { name: "Código" }), "PL3D");
    await user.clear(within(dlg).getByRole("textbox", { name: "Entrada" }));
    await user.type(within(dlg).getByRole("textbox", { name: "Entrada" }), "7h");
    await user.click(within(dlg).getByRole("button", { name: "Criar plantão" }));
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
    expect(corpos.at(-1)).toEqual({ chave: "POST /api/v1/departamentos", corpo: { nome: "Recepção", responsavel_pessoa_id: null } });
    expect(banco.departamentos.some((d) => d.nome === "Recepção")).toBe(true);
  });

  it("responsável com busca: entra no PATCH e aparece na lista; tirar manda texto vazio", async () => {
    const user = userEvent.setup();
    const { corpos } = abrir("departamentos");
    await user.click(await screen.findByRole("button", { name: "Editar Cuidados" }));
    const dlg = await screen.findByRole("dialog", { name: "Cuidados" });
    await user.click(within(dlg).getByRole("button", { name: /^Responsável \(opcional\)/ }));
    const opcoes = await screen.findAllByRole("option");
    const escolhida = opcoes[1]!;
    const nome = escolhida.textContent!.replace(/#\d+$/, "").trim();
    await user.click(escolhida);
    await user.click(within(dlg).getByRole("button", { name: "Salvar" }));
    expect(await screen.findByText("Departamento salvo.")).toBeInTheDocument();
    expect(corpos.at(-1)).toMatchObject({ chave: "PATCH /api/v1/departamentos/d-cuidados", corpo: { nome: "Cuidados", responsavel_pessoa_id: expect.any(String) } });
    expect(await screen.findByRole("button", { name: "Editar Cuidados" })).toHaveTextContent(`Responsável: ${nome}`);

    await user.click(screen.getByRole("button", { name: "Editar Cuidados" }));
    const dlg2 = await screen.findByRole("dialog", { name: "Cuidados" });
    await user.click(within(dlg2).getByRole("button", { name: /^Responsável \(opcional\)/ }));
    await user.click(await screen.findByRole("option", { name: "Sem responsável" }));
    await user.click(within(dlg2).getByRole("button", { name: "Salvar" }));
    await waitFor(() => expect(corpos.at(-1)).toEqual({ chave: "PATCH /api/v1/departamentos/d-cuidados", corpo: { nome: "Cuidados", responsavel_pessoa_id: "" } }));
  });

  it("ordenar: sobe e desce os ativos e grava a ordem de 10 em 10", async () => {
    const user = userEvent.setup();
    const { banco, corpos } = abrir("departamentos");
    await user.click(await screen.findByRole("button", { name: "Ordenar" }));
    const dlg = await screen.findByRole("dialog", { name: "Ordem dos departamentos" });
    const nomes = () => within(within(dlg).getByRole("list", { name: "Ordem" })).getAllByRole("listitem").map((li) => li.textContent);
    expect(nomes().some((t) => t?.includes("Lavanderia externa"))).toBe(false); // desativado fica de fora
    const primeiro = nomes()[0]!.replace(/^\d+/, "");
    await user.click(within(dlg).getByRole("button", { name: `Descer ${primeiro}` }));
    expect(nomes()[1]).toContain(primeiro);
    await user.click(within(dlg).getByRole("button", { name: "Salvar ordem" }));
    expect(await screen.findByText("Ordem salva.")).toBeInTheDocument();
    expect(corpos.filter((c) => c.chave.startsWith("PATCH")).every((c) => Object.keys(c.corpo as object).join() === "ordem")).toBe(true);
    const ativos = banco.departamentos.filter((d) => d.ativo).sort((a, b) => (a.ordem ?? 0) - (b.ordem ?? 0));
    expect(ativos[1]!.nome).toBe(primeiro);
    expect(ativos.map((d) => d.ordem)).toEqual(ativos.map((_, i) => (i + 1) * 10));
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
