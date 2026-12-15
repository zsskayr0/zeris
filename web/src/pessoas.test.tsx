// Pessoas — tabela: visões, "situação em", busca, filtros, colunas e CPF sob demanda. Só dados fictícios.
import { createMemoryHistory } from "@tanstack/react-router";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App, criarApp } from "@/app";
import { lerData, tempoEntre } from "@/lib/datas";
import { cadastrosFicha, fichaVinculoVazia } from "@/teste/ficha-ficticia";
import { type Banco, criarBanco, rotasPessoas } from "@/teste/pessoas-ficticias";
import { pronto, servidorFalso, usuario } from "@/teste/servidor";

const HOJE = "2026-12-07";

function abrir(caminho: string, papel: "direcao" | "administrativo" | "consulta" = "administrativo", preparar?: (b: Banco) => void) {
  const banco = criarBanco(HOJE);
  preparar?.(banco);
  const chamadas = servidorFalso({
    "GET /health/ready": pronto,
    "GET /api/v1/eu": () => ({ status: 200, corpo: { ...usuario(papel), foto: null } }),
    "GET /api/v1/sistema/protecao": () => ({ status: 200, corpo: { situacao: "em_dia", protegido_ate: null } }),
    ...rotasPessoas(banco),
  });
  const app = criarApp(createMemoryHistory({ initialEntries: [caminho] }));
  render(<App app={app} />);
  return { app, chamadas };
}

const tabela = async () => {
  const t = await screen.findByRole("table", { name: "Pessoas" });
  await waitFor(() => expect(within(t).queryAllByRole("row").length).toBeGreaterThan(1));
  await waitFor(() => expect(t).not.toHaveAttribute("aria-busy"));
  return t;
};

const nomes = (t: HTMLElement) => within(t)
    .queryAllByRole("link")
    .map((a) => a.querySelector(".font-medium")?.textContent ?? "");

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(`${HOJE}T12:00:00-03:00`));
});
afterEach(() => vi.useRealTimers());

describe("datas", () => {
  it("lê o que se digita: dd/mm/aaaa, dd/mm/aa, sem barras, dd/mm e palavras", () => {
    expect(lerData("01/06/2026")).toBe("2026-06-01");
    expect(lerData("1/6/26")).toBe("2026-06-01");
    expect(lerData("01062026")).toBe("2026-06-01");
    expect(lerData("15/03", HOJE)).toBe("2026-03-15");
    expect(lerData("hoje", HOJE)).toBe(HOJE);
    expect(lerData("ontem", HOJE)).toBe("2026-12-06");
    expect(lerData("31/02/2026")).toBeNull();
  });

  it("tempo de casa em anos e meses", () => {
    expect(tempoEntre("2024-09-01", HOJE)).toBe("2a 3m");
  });
});

describe("tabela de Pessoas", () => {
  it("a visão Equipe atual mostra só quem está ativo e é da casa, com o vínculo em texto", async () => {
    abrir("/pessoas");
    const t = await tabela();
    const lista = nomes(t);
    expect(lista).toContain("Alice Fictícia");
    expect(lista).not.toContain("Joaquim Modelo"); // desligado
    expect(lista).not.toContain("Caio Imaginário"); // externo
    expect(within(t).getAllByText("CLT").length).toBeGreaterThan(0);
    expect(screen.getByText(`${lista.length} pessoas`)).toBeInTheDocument();
  });

  it("troca de visão: Externos e Desligados", async () => {
    const user = userEvent.setup();
    const { app } = abrir("/pessoas");
    await tabela();
    await user.click(screen.getByRole("radio", { name: "Externos" }));
    await waitFor(() => expect(app.router.state.location.search).toMatchObject({ visao: "externos" }));
    await waitFor(() => expect(nomes(screen.getByRole("table"))).toContain("Caio Imaginário"));
    expect(within(screen.getByRole("table")).getAllByText("Externo").length).toBeGreaterThan(0);

    await user.click(screen.getByRole("radio", { name: "Desligados" }));
    await waitFor(() => expect(nomes(screen.getByRole("table"))).toEqual(["Joaquim Modelo", "Quitéria Modelo", "Úrsula Sintética", "Yara Modelo"]));
  });

  it("situação em uma data passada reconstrói o cargo de então", async () => {
    abrir("/pessoas?em=2026-05-01");
    const t = await tabela();
    expect(screen.getByText(/Como estava em/)).toBeInTheDocument();
    const alice = within(t).getByRole("link", { name: "Alice Fictícia" }).closest("tr")!;
    expect(within(alice).getByText("Cuidador(a) de idosos")).toBeInTheDocument();
    // Desligada em 31/10/2026: em maio ainda estava na equipe.
    expect(nomes(t)).toContain("Úrsula Sintética");
  });

  it("hoje, a promoção já vale e a mudança futura aparece como chip agendado", async () => {
    abrir("/pessoas");
    const t = await tabela();
    const alice = within(t).getByRole("link", { name: "Alice Fictícia" }).closest("tr")!;
    expect(within(alice).getByText("Técnico(a) de enfermagem")).toBeInTheDocument();
    const carla = within(t).getByRole("link", { name: "Carla Modelo" }).closest("tr")!;
    expect(within(carla).getByText(/Mudança agendada:/)).toBeInTheDocument();
    expect(within(carla).getByText(/em 01\/01\/27/)).toBeInTheDocument();
  });

  it("Voltar para hoje tira a data da URL", async () => {
    const user = userEvent.setup();
    const { app } = abrir("/pessoas?em=2026-05-01");
    await tabela();
    await user.click(screen.getByRole("button", { name: "Voltar para hoje" }));
    await waitFor(() => expect(app.router.state.location.search).not.toHaveProperty("em"));
    expect(screen.queryByText(/Como estava em/)).not.toBeInTheDocument();
  });

  it("a busca filtra por nome, apelido, cargo ou equipe e vai para a URL", async () => {
    const user = userEvent.setup();
    const { app } = abrir("/pessoas");
    await tabela();
    await user.type(screen.getByRole("textbox", { name: "Buscar pessoa" }), "davizinho");
    await waitFor(() => expect(nomes(screen.getByRole("table"))).toEqual(["Davi Amostra"]));
    expect(app.router.state.location.search).toMatchObject({ busca: "davizinho" });
    expect(screen.getByText("1 pessoa")).toBeInTheDocument();
  });

  it("filtro em chip: escolher Vínculo é Informal e tirar o filtro", async () => {
    const user = userEvent.setup();
    const { app } = abrir("/pessoas");
    await tabela();
    await user.click(screen.getByRole("button", { name: /Filtro/ }));
    await user.click(within(await screen.findByRole("dialog", { name: "Novo filtro" })).getByRole("button", { name: "Vínculo" }));
    await user.click(await screen.findByRole("checkbox", { name: "Informal" }));
    await waitFor(() => expect(app.router.state.location.search).toMatchObject({ vinculo: ["informal"] }));
    await waitFor(() => {
      const t = screen.getByRole("table");
      expect(within(t).getAllByText("Informal").length).toBe(nomes(t).length);
    });
    await user.click(screen.getByRole("button", { name: "Tirar o filtro Vínculo" }));
    await waitFor(() => expect(app.router.state.location.search).not.toHaveProperty("vinculo"));
  });

  it("afastado sai de Ativos e aparece em Afastados, com a situação própria", async () => {
    const user = userEvent.setup();
    const afastar = (b: Banco) => {
      const tipo = cadastrosFicha().tiposOcorrencia.find((t) => t.efeito === "afastamento")!;
      const v = b.pessoas.find((p) => p.nome === "Alice Fictícia")!.vinculos.find((x) => !x.encerramento)!;
      (v.ficha ??= fichaVinculoVazia(v.inicio ?? null)).ocorrencias.push({ id: "o-af", tipo_id: tipo.id, inicio: "2026-12-01", fim: null, observacao: null, ferias: null, versao: 1 });
    };
    const { app } = abrir("/pessoas", "administrativo", afastar);
    let t = await tabela();
    expect(within(t).queryByRole("link", { name: "Alice Fictícia" })).not.toBeInTheDocument();
    await user.click(screen.getByRole("radio", { name: "Afastados" }));
    await waitFor(() => expect(app.router.state.location.search).toMatchObject({ visao: "afastados" }));
    t = await tabela();
    const linha = within(t).getByRole("link", { name: "Alice Fictícia" }).closest("tr")!;
    expect(within(linha).getByText("Afastado")).toBeInTheDocument();
    await userEvent.setup().hover(within(linha).getByText("Afastado"));
    expect(await screen.findByRole("tooltip")).toHaveTextContent("Afastamento por doença · desde 01/12/2026");
  });

  it("colunas sob demanda: ligar o CPF mostra só o mascarado; revelar pede ao servidor", async () => {
    const user = userEvent.setup();
    const { chamadas } = abrir("/pessoas");
    await tabela();
    expect(screen.queryByRole("columnheader", { name: /CPF/ })).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: /Colunas/ }));
    await user.click(await screen.findByRole("switch", { name: "CPF" }));
    const t = await tabela();
    expect(within(t).getByRole("columnheader", { name: /CPF/ })).toBeInTheDocument();
    const alice = within(t).getByRole("link", { name: "Alice Fictícia" }).closest("tr")!;
    expect(within(alice).getByText(/^•••\.•••\.•••-\d\d$/)).toBeInTheDocument();
    await user.click(within(alice).getByRole("button", { name: "Revelar CPF de Alice Fictícia" }));
    await waitFor(() => expect(within(alice).getByText(/^\d{3}\.\d{3}\.\d{3}-\d{2}$/)).toBeInTheDocument());
    expect(chamadas).toContain("POST /api/v1/pessoas/p-01/revelar");
  });

  it("a matrícula #N aparece na tabela e a busca por #N acha a pessoa", async () => {
    const user = userEvent.setup();
    abrir("/pessoas");
    const t = await tabela();
    expect(within(t).getByRole("columnheader", { name: /Matrícula/ })).toBeInTheDocument();
    expect(within(t).getByRole("row", { name: /Davi Amostra/ })).toHaveTextContent("#17");
    await user.type(screen.getByRole("textbox", { name: "Buscar pessoa" }), "#17");
    await waitFor(() => expect(nomes(screen.getByRole("table"))).toEqual(["Davi Amostra"]));
  });

  it("a busca por uma matrícula antiga, com ou sem #, acha a pessoa readmitida", async () => {
    const user = userEvent.setup();
    abrir("/pessoas");
    const t = await tabela();
    // Fábio foi readmitido: hoje é #27; o vínculo de 2019–2021 era #2.
    expect(within(t).getByRole("row", { name: /Fábio Imaginário/ })).toHaveTextContent("#27");
    await user.type(screen.getByRole("textbox", { name: "Buscar pessoa" }), "2");
    await waitFor(() => expect(nomes(screen.getByRole("table"))).toEqual(["Fábio Imaginário"]));
  });

  it("ordenar por coluna marca o cabeçalho com aria-sort", async () => {
    const user = userEvent.setup();
    abrir("/pessoas");
    const t = await tabela();
    const cab = within(t).getByRole("columnheader", { name: /Admissão/ });
    await user.click(within(cab).getByRole("button"));
    await waitFor(() => expect(cab).toHaveAttribute("aria-sort", "ascending"));
    await user.click(within(cab).getByRole("button"));
    await waitFor(() => expect(cab).toHaveAttribute("aria-sort", "descending"));
  });

  it("no celular, cada pessoa é um cartão com o botão de ligar", async () => {
    abrir("/pessoas");
    await tabela();
    const cartoes = screen.getByRole("list", { name: "Pessoas" });
    expect(within(cartoes).getByRole("link", { name: /Ligar para Alice Fictícia/ })).toHaveAttribute("href", expect.stringMatching(/^tel:/));
  });

  it("o menu tem Pessoas", async () => {
    abrir("/");
    expect(await screen.findByRole("link", { name: "Pessoas" })).toHaveAttribute("href", "/pessoas");
  });
});
