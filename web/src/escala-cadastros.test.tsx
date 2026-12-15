// Configurações › Instituição: líder por equipe (com histórico) e feriados (F1, fatia 2). Só dados fictícios.
import { createMemoryHistory } from "@tanstack/react-router";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App, criarApp } from "@/app";
import { type Banco, criarBanco, rotasPessoas } from "@/teste/pessoas-ficticias";
import { pronto, servidorFalso, usuario } from "@/teste/servidor";

const HOJE = "2026-12-07";

function abrir(secao: "equipes" | "feriados") {
  const banco: Banco = criarBanco(HOJE);
  const corpos: Array<{ chave: string; corpo: unknown }> = [];
  const rotas = Object.fromEntries(
    Object.entries(rotasPessoas(banco, { papel: "direcao" })).map(([chave, f]) => [
      chave,
      async (req: Request, params: Record<string, string>) => {
        if (req.method !== "GET") corpos.push({ chave: `${req.method} ${new URL(req.url).pathname}`, corpo: await req.clone().json().catch(() => null) });
        return f(req, params);
      },
    ]),
  );
  servidorFalso({
    "GET /health/ready": pronto,
    "GET /api/v1/eu": () => ({ status: 200, corpo: { ...usuario("direcao"), foto: null } }),
    "GET /api/v1/sistema/protecao": () => ({ status: 200, corpo: { situacao: "em_dia", protegido_ate: null } }),
    "GET /api/v1/instituicao/local": () => ({ status: 200, corpo: {} }),
    "GET /api/v1/municipios": () => ({ status: 200, corpo: [] }),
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

describe("líder da equipe", () => {
  it("a lista mostra a líder vigente; o histórico mostra a anterior", async () => {
    const user = userEvent.setup();
    abrir("equipes");
    expect(await screen.findByRole("button", { name: "Editar PL1D" })).toHaveTextContent("líder Alice Fictícia");
    expect(screen.getByRole("button", { name: "Editar PL2N" })).toHaveTextContent("sem líder");
    await user.click(screen.getByRole("button", { name: "Editar PL1D" }));
    const dlg = await screen.findByRole("dialog", { name: "PL1D" });
    expect(within(dlg).getByText("Líder por vigência")).toBeInTheDocument();
    expect(within(dlg).getByText("Alice Fictícia")).toBeInTheDocument();
    expect(within(dlg).getByText("Isabel Exemplo")).toBeInTheDocument();
  });

  it("trocar a líder é uma mudança por vigência", async () => {
    const user = userEvent.setup();
    const { banco, corpos } = abrir("equipes");
    await user.click(await screen.findByRole("button", { name: "Editar PL2N" }));
    const dlg = await screen.findByRole("dialog", { name: "PL2N" });
    expect(within(dlg).getByText("Nenhuma líder registrada.")).toBeInTheDocument();
    await user.click(within(dlg).getByRole("button", { name: "Trocar líder" }));
    await user.click(within(dlg).getByRole("button", { name: /^Nova líder:/ }));
    await user.click(await screen.findByRole("option", { name: /Davi Amostra/ }));
    await user.click(within(dlg).getByRole("button", { name: "Salvar líder" }));
    expect(await screen.findByText("Líder alterada a partir de 01/01/2027.")).toBeInTheDocument();
    expect(corpos.at(-1)).toEqual({
      chave: "POST /api/v1/equipes/e-pl2n/lider",
      corpo: { pessoa_id: "p-04", a_partir_de: "2027-01-01", tipo: "mudanca", motivo: null, versao: "el1" },
    });
    await waitFor(() => expect(banco.equipes.find((e) => e.id === "e-pl2n")!.lideres).toHaveLength(1));
  });

  it("a correção pede o motivo, e sem pessoa escolhida não envia", async () => {
    const user = userEvent.setup();
    const { corpos } = abrir("equipes");
    await user.click(await screen.findByRole("button", { name: "Editar PL1D" }));
    const dlg = await screen.findByRole("dialog", { name: "PL1D" });
    await user.click(within(dlg).getByRole("button", { name: "Trocar líder" }));
    await user.click(within(dlg).getByRole("button", { name: "Salvar líder" }));
    expect(await within(dlg).findByText("Escolha uma pessoa.")).toBeInTheDocument();
    await user.click(within(dlg).getByRole("button", { name: /^Nova líder:/ }));
    await user.click(await screen.findByRole("option", { name: /Bruno Exemplo/ }));
    await user.click(within(dlg).getByRole("radio", { name: "É uma correção" }));
    await user.click(within(dlg).getByRole("button", { name: "Salvar líder" }));
    expect(await within(dlg).findByText("Informe o motivo da correção.")).toBeInTheDocument();
    expect(corpos.filter((c) => c.chave.endsWith("/lider"))).toHaveLength(0);
  });
});

describe("feriados", () => {
  it("lista do ano, criar um feriado e navegar entre anos", async () => {
    const user = userEvent.setup();
    const { banco, corpos } = abrir("feriados");
    expect(await screen.findByRole("button", { name: "Editar Feriado de exemplo, 25/12/2026" })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Novo feriado" }));
    const dlg = await screen.findByRole("dialog", { name: "Novo feriado" });
    const data = within(dlg).getByRole("textbox", { name: "Data" });
    await user.tripleClick(data);
    await user.keyboard("20/11/2026");
    await user.tab();
    await user.type(within(dlg).getByRole("textbox", { name: "Nome" }), "Feriado municipal fictício");
    await user.click(within(dlg).getByRole("button", { name: "Cadastrar feriado" }));
    expect(await screen.findByText("Feriado cadastrado em 20/11/2026.")).toBeInTheDocument();
    expect(corpos.at(-1)).toEqual({
      chave: "POST /api/v1/feriados",
      corpo: { data: "2026-11-20", nome: "Feriado municipal fictício", abrangencia: "municipal", tipo: "feriado" },
    });
    expect(banco.feriados).toHaveLength(2);
    expect(await screen.findByRole("button", { name: "Editar Feriado municipal fictício, 20/11/2026" })).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Próximo ano" }));
    expect(await screen.findByText("Nenhum feriado cadastrado em 2027.")).toBeInTheDocument();
  });

  it("data repetida é recusada no campo", async () => {
    const user = userEvent.setup();
    abrir("feriados");
    await user.click(await screen.findByRole("button", { name: "Novo feriado" }));
    const dlg = await screen.findByRole("dialog", { name: "Novo feriado" });
    const data = within(dlg).getByRole("textbox", { name: "Data" });
    await user.tripleClick(data);
    await user.keyboard("25/12/2026");
    await user.tab();
    await user.type(within(dlg).getByRole("textbox", { name: "Nome" }), "Outro nome");
    await user.click(within(dlg).getByRole("button", { name: "Cadastrar feriado" }));
    expect(await within(dlg).findByText("Este feriado já está cadastrado nesta data.")).toBeInTheDocument();
  });

  it("sugestão só entra quando a Direção confirma, uma a uma, com a norma à vista", async () => {
    const user = userEvent.setup();
    const { corpos } = abrir("feriados");
    const lista = await screen.findByRole("list", { name: "Sugestões" });
    expect(await within(lista).findByText("Fonte: Norma fictícia nº 1")).toBeInTheDocument();
    expect(corpos).toHaveLength(0);
    await user.click(within(lista).getByRole("button", { name: "Cadastrar Feriado de exemplo A" }));
    expect(await screen.findByText("Feriado de exemplo A cadastrado em 01/01/2026.")).toBeInTheDocument();
    expect(corpos).toEqual([{ chave: "POST /api/v1/feriados", corpo: { data: "2026-01-01", nome: "Feriado de exemplo A", abrangencia: "nacional", fonte: "Norma fictícia nº 1" } }]);
    await waitFor(() => expect(within(lista).queryByRole("button", { name: "Cadastrar Feriado de exemplo A" })).not.toBeInTheDocument());
  });

  it("facultativo: troca rápida na linha, selo discreto e filtros por tipo e abrangência", async () => {
    const user = userEvent.setup();
    const { banco, corpos } = abrir("feriados");
    const botao = await screen.findByRole("button", { name: "Editar Feriado de exemplo, 25/12/2026" });
    expect(botao).not.toHaveTextContent("facultativo");
    expect(screen.getByText("Feriado tira o expediente e paga o plantão; facultativo é só registro.")).toBeInTheDocument();
    // A troca rápida mexe só no tipo e manda a versão lida.
    await user.click(within(screen.getByRole("radiogroup", { name: "Tipo de Feriado de exemplo" })).getByRole("radio", { name: "Facultativo" }));
    expect(await screen.findByText("Feriado de exemplo agora é facultativo.")).toBeInTheDocument();
    expect(corpos.at(-1)).toEqual({ chave: "PATCH /api/v1/feriados/fe-exemplo", corpo: { tipo: "facultativo", versao: 1 } });
    expect(banco.feriados[0]!.tipo).toBe("facultativo");
    expect(await screen.findByRole("button", { name: "Editar Feriado de exemplo, 25/12/2026" })).toHaveTextContent("facultativo");

    // Filtros: tipo e abrangência.
    const filtroTipo = screen.getByRole("radiogroup", { name: "Filtrar por tipo" });
    await user.click(within(filtroTipo).getByRole("radio", { name: "Feriado" }));
    expect(await screen.findByText("Nenhum feriado com esse filtro.")).toBeInTheDocument();
    await user.click(within(filtroTipo).getByRole("radio", { name: "Facultativo" }));
    expect(await screen.findByRole("button", { name: "Editar Feriado de exemplo, 25/12/2026" })).toBeInTheDocument();
    await user.click(within(screen.getByRole("radiogroup", { name: "Filtrar por abrangência" })).getByRole("radio", { name: "Nacional" }));
    expect(await screen.findByText("Nenhum feriado com esse filtro.")).toBeInTheDocument();
  });

  it("novo facultativo estadual leva tipo, UF e fonte; nacional não leva lugar", async () => {
    const user = userEvent.setup();
    const { corpos } = abrir("feriados");
    await user.click(await screen.findByRole("button", { name: "Novo feriado" }));
    const dlg = await screen.findByRole("dialog", { name: "Novo feriado" });
    const data = within(dlg).getByRole("textbox", { name: "Data" });
    await user.tripleClick(data);
    await user.keyboard("21/12/2026");
    await user.tab();
    await user.type(within(dlg).getByRole("textbox", { name: "Nome" }), "Ponto facultativo fictício");
    await user.click(within(dlg).getByRole("radio", { name: "Facultativo" }));
    await user.click(within(dlg).getByRole("radio", { name: "Estadual" }));
    await user.click(within(dlg).getByRole("button", { name: /^UF/ }));
    await user.click(await screen.findByRole("option", { name: "SP" }));
    await user.type(within(dlg).getByRole("textbox", { name: /^Fonte/ }), "Decreto fictício 1");
    await user.click(within(dlg).getByRole("button", { name: "Cadastrar feriado" }));
    expect(await screen.findByText("Feriado cadastrado em 21/12/2026.")).toBeInTheDocument();
    expect(corpos.at(-1)).toEqual({
      chave: "POST /api/v1/feriados",
      corpo: { data: "2026-12-21", nome: "Ponto facultativo fictício", abrangencia: "estadual", tipo: "facultativo", fonte: "Decreto fictício 1", uf: "SP" },
    });
  });

  it("excluir pede confirmação na própria janela", async () => {
    const user = userEvent.setup();
    const { banco } = abrir("feriados");
    await user.click(await screen.findByRole("button", { name: "Editar Feriado de exemplo, 25/12/2026" }));
    const dlg = await screen.findByRole("dialog", { name: "Feriado de exemplo" });
    await user.click(within(dlg).getByRole("button", { name: "Excluir feriado" }));
    expect(within(dlg).getByText("Excluir este feriado?")).toBeInTheDocument();
    await user.click(within(dlg).getByRole("button", { name: "Excluir" }));
    expect(await screen.findByText("Feriado excluído.")).toBeInTheDocument();
    expect(banco.feriados).toHaveLength(0);
  });
});
