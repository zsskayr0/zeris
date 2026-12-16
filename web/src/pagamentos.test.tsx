// F3, fatia 1: Extras e avulsos (a pagar por beneficiário, pagar vários num PIX, desfazer = estorno), Ficha › Pagamentos
// (extrato com estornos, Lançar) e Ficha › Benefícios (VA, VT, adiantamento com vigência). Falsos em
// teste/pagamentos-ficticios.ts e teste/ficha-ficticia.ts (elegibilidade). Só dados fictícios.
import { createMemoryHistory } from "@tanstack/react-router";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App, criarApp } from "@/app";
import { formatarReais } from "@/componentes/pessoas/edicao";
import { criarBanco, rotasPessoas } from "@/teste/pessoas-ficticias";
import { pronto, servidorFalso, usuario } from "@/teste/servidor";

const HOJE = "2026-12-07";
type Papel = "direcao" | "administrativo" | "consulta";

function abrir(caminho: string, papel: Papel = "direcao", impedimento?: string) {
  const banco = criarBanco(HOJE);
  const rotas = rotasPessoas(banco, { papel });
  if (impedimento) {
    const extras = rotas["GET /api/v1/extras"]!;
    rotas["GET /api/v1/extras"] = async (req, p) => {
      const r = await extras(req, p);
      const lista = r.corpo as { grupos: Array<{ beneficiario: { externo?: boolean | null }; extras: Array<{ impedimento?: string }> }> };
      for (const g of lista.grupos) if (g.beneficiario.externo) for (const e of g.extras) e.impedimento = impedimento;
      return r;
    };
  }
  const corpos: Array<{ rota: string; corpo: unknown }> = [];
  for (const rota of ["POST /api/v1/extras/quitacoes", "POST /api/v1/lancamentos", "POST /api/v1/lancamentos/:id/estorno", "POST /api/v1/vinculos/:id/elegibilidade"]) {
    const m = rotas[rota]!;
    rotas[rota] = async (req, p) => {
      corpos.push({ rota, corpo: await req.clone().json() });
      return m(req, p);
    };
  }
  servidorFalso({
    "GET /health/ready": pronto,
    "GET /api/v1/eu": () => ({ status: 200, corpo: { ...usuario(papel), foto: null } }),
    "GET /api/v1/sistema/protecao": () => ({ status: 200, corpo: { situacao: "em_dia", protegido_ate: null } }),
    ...rotas,
  });
  const app = criarApp(createMemoryHistory({ initialEntries: [caminho] }));
  render(<App app={app} />);
  return { banco, corpos, app };
}

const reais = (c: number) => formatarReais(c).replace(/\s/g, " ");
/** Nome acessível com valor: o espaço do "R$" pode vir fixo. */
const comReais = (prefixo: string, c: number) => new RegExp(`^${prefixo} ${reais(c).replace("$", "\\$").replace(/ /g, "\\s")}$`);
const grupo = (nome: string) => screen.findByRole("listitem", { name: nome });

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(`${HOJE}T12:00:00-03:00`));
});
afterEach(() => vi.useRealTimers());

describe("Extras e avulsos", () => {
  it("a pagar por beneficiário, com total; dois extras num PIX com a data sugerida; desfazer estorna e volta", async () => {
    const user = userEvent.setup();
    const { corpos } = abrir("/extras");
    const rita = await grupo("Rita Externa Fictícia");
    expect(rita).toHaveTextContent(reais(30_000));
    await user.click(within(rita).getByRole("checkbox", { name: "Escolher todos de Rita Externa Fictícia" }));
    expect(screen.getByText(/^2 extras ·/)).toHaveTextContent(reais(30_000));
    await user.click(screen.getByRole("button", { name: "Pagar" }));
    const dlg = await screen.findByRole("dialog", { name: "Pagar Rita Externa Fictícia" });
    await waitFor(() => expect(within(dlg).getByLabelText("Data do PIX")).toHaveValue("20/12/2026"));
    await user.click(within(dlg).getByRole("button", { name: comReais("Pagar", 30_000) }));
    const aviso = await screen.findByText(`${reais(30_000)} pagos a Rita Externa Fictícia.`);
    expect(corpos.at(-1)).toEqual({
      rota: "POST /api/v1/extras/quitacoes",
      corpo: { data: "2026-12-20", itens: [{ ocorrencia_id: "oc-x1" }, { ocorrencia_id: "oc-x2" }], comprovante: null },
    });
    await waitFor(() => expect(screen.queryByRole("listitem", { name: "Rita Externa Fictícia" })).not.toBeInTheDocument());

    // Desfazer = estorno: os extras voltam para A pagar.
    await user.click(within(aviso.closest("[role=status], div")!.parentElement!).getByRole("button", { name: "Desfazer" }));
    await screen.findByText("Pagamento estornado.");
    expect(corpos.at(-1)).toEqual({ rota: "POST /api/v1/lancamentos/:id/estorno", corpo: { motivo: "Desfeito logo após o pagamento." } });
    expect(await grupo("Rita Externa Fictícia")).toBeInTheDocument();
  });

  it("escolher de outro beneficiário troca a seleção; contracheque com valor e \"a definir\" com o motivo", async () => {
    const user = userEvent.setup();
    const { banco } = abrir("/extras");
    const rita = await grupo("Rita Externa Fictícia");
    await user.click(within(rita).getByRole("checkbox", { name: "Escolher o extra de 02/12" }));
    const empresa = await grupo("Empresa Fictícia de Apoio");
    await user.click(within(empresa).getByRole("checkbox", { name: "Escolher o extra de 06/12" }));
    expect(screen.getByText(/^1 extra ·/)).toHaveTextContent(reais(18_000));
    expect(within(rita).getByRole("checkbox", { name: "Escolher o extra de 02/12" })).toHaveAttribute("aria-checked", "false");
    // D36: o do contracheque com valor se escolhe e mostra a conta; o "a definir" não se escolhe e diz por quê.
    const holerite = await grupo(banco.pessoas[2]!.nome);
    expect(within(holerite).getByText("A definir")).toBeInTheDocument();
    expect(within(holerite).getByText("O cargo não está marcado para extra no contracheque.")).toBeInTheDocument();
    expect(within(holerite).queryByRole("checkbox", { name: "Escolher o extra de 05/12" })).not.toBeInTheDocument();
    expect(within(holerite).getByText(reais(17_528))).toBeInTheDocument();
    await user.click(within(holerite).getByRole("button", { name: "Como chegou" }));
    expect(within(holerite).getByText(/Cargo Fictício: .* ÷ 220 × 12 h × \(1 \+ 60,67%\) =/)).toBeInTheDocument();
  });

  it("externo com contato a completar: mostra o motivo e não deixa escolher nem pagar", async () => {
    abrir("/extras", "direcao", "Falta telefone ou chave PIX.");
    const rita = await grupo("Rita Externa Fictícia");
    expect(within(rita).getAllByText("Falta telefone ou chave PIX.").length).toBeGreaterThan(0);
    expect(within(rita).queryByRole("checkbox")).not.toBeInTheDocument();
  });

  it("contracheque e PIX não se pagam juntos; o do contracheque vai sem PIX", async () => {
    const user = userEvent.setup();
    const { banco, corpos } = abrir("/extras");
    const nome = banco.pessoas[2]!.nome;
    const holerite = await grupo(nome);
    await user.click(within(holerite).getByRole("checkbox", { name: "Escolher o extra de 07/12" }));
    await user.click(screen.getByRole("button", { name: "Pagar" }));
    const dlg = await screen.findByRole("dialog", { name: `Pagar ${nome}` });
    expect(within(dlg).getByText("Contracheque", { selector: "span.min-w-0" })).toBeInTheDocument();
    expect(within(dlg).queryByLabelText("Data do PIX")).not.toBeInTheDocument();
    await user.click(within(dlg).getByRole("button", { name: comReais("Pagar", 17_528) }));
    await screen.findByText(`${reais(17_528)} pagos a ${nome}.`);
    expect(corpos.at(-1)).toEqual({ rota: "POST /api/v1/extras/quitacoes", corpo: expect.objectContaining({ itens: [{ ocorrencia_id: "oc-x7" }] }) });
    expect(banco.pagamentos!.lancamentos.at(-1)).toMatchObject({ natureza: "extra_holerite", meio: "holerite", natureza_rotulo: "Extra no contracheque" });
  });

  it("Pagos: o legado aparece como pago (legado); estornar pede confirmação e devolve o extra", async () => {
    const user = userEvent.setup();
    const { banco } = abrir("/extras");
    const empresa = await grupo("Empresa Fictícia de Apoio");
    await user.click(within(empresa).getByRole("checkbox", { name: "Escolher todos de Empresa Fictícia de Apoio" }));
    await user.click(screen.getByRole("button", { name: "Pagar" }));
    const dlg = await screen.findByRole("dialog", { name: "Pagar Empresa Fictícia de Apoio" });
    await waitFor(() => expect(within(dlg).getByLabelText("Data do PIX")).toHaveValue("20/12/2026"));
    await user.click(within(dlg).getByRole("button", { name: comReais("Pagar", 18_000) }));
    await screen.findByText(`${reais(18_000)} pagos a Empresa Fictícia de Apoio.`);

    await user.click(screen.getByRole("radio", { name: "Pagos" }));
    const pago = within(await grupo("Empresa Fictícia de Apoio")).getByRole("region", { name: "PIX de 20/12/2026" });
    expect(within(await grupo(banco.pessoas[3]!.nome)).getByText("Pago (legado)")).toBeInTheDocument();
    await user.click(within(pago).getByRole("button", { name: "Estornar" }));
    const conf = await screen.findByRole("dialog", { name: "Estornar pagamento" });
    await user.click(within(conf).getByRole("button", { name: "Estornar" }));
    expect(await within(conf).findByText("Informe o motivo.")).toBeInTheDocument();
    await user.type(within(conf).getByLabelText("Motivo"), "PIX devolvido");
    await user.click(within(conf).getByRole("button", { name: "Estornar" }));
    await screen.findByText("Estornado. O extra voltou para A pagar.");
    await waitFor(() => expect(screen.queryByRole("listitem", { name: "Empresa Fictícia de Apoio" })).not.toBeInTheDocument());
  });

  it("o Administrativo vê sem escolher nem pagar; a Consulta não tem o menu e volta ao início", async () => {
    abrir("/extras", "administrativo");
    const rita = await grupo("Rita Externa Fictícia");
    expect(within(rita).queryByRole("checkbox")).not.toBeInTheDocument();
    expect(within(screen.getByRole("navigation", { name: "Principal" })).getByRole("link", { name: /Extras/ })).toBeInTheDocument();
  });

  it("a Consulta não vê o menu nem a área", async () => {
    const { app } = abrir("/extras", "consulta");
    await waitFor(() => expect(app.router.state.location.pathname).toBe("/"));
    expect(within(await screen.findByRole("navigation", { name: "Principal" })).queryByRole("link", { name: /Extras/ })).not.toBeInTheDocument();
  });
});

describe("Ficha › Pagamentos", () => {
  it("Lançar um desconto: o extrato mostra o valor negativo e o total; estornar risca o original e liga o estorno", async () => {
    const user = userEvent.setup();
    const { corpos } = abrir("/pessoas/p-02?aba=pagamentos");
    expect(await screen.findByText("Nenhum lançamento.")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Lançar" }));
    const dlg = await screen.findByRole("dialog", { name: "Lançar" });
    await user.click(within(dlg).getByRole("button", { name: /^Natureza/ }));
    await user.click(await screen.findByRole("option", { name: "Desconto de marmita" }));
    expect(within(dlg).getByRole("radio", { name: "Contracheque" })).toBeChecked();
    await user.type(within(dlg).getByLabelText("Valor (R$)"), "20");
    await user.click(within(dlg).getByRole("button", { name: "Lançar" }));
    await screen.findByText(`Desconto de marmita: ${reais(2_000)} em dez/2026.`);
    expect(corpos.at(-1)).toEqual({
      rota: "POST /api/v1/lancamentos",
      corpo: { vinculo_id: expect.any(String), natureza: "desconto_marmita", meio: "holerite", competencia: "2026-12", data: HOJE, valor_centavos: 2_000, observacao: null, comprovante: null },
    });
    const lista = await screen.findByRole("list", { name: "Lançamentos de dez/2026" });
    expect(within(lista).getByText(`− ${reais(2_000)}`)).toBeInTheDocument();

    await user.click(within(lista).getByRole("button", { name: "Estornar Desconto de marmita de 07/12" }));
    const conf = await screen.findByRole("dialog", { name: "Estornar lançamento" });
    await user.type(within(conf).getByLabelText("Motivo"), "Lançado em dobro");
    await user.click(within(conf).getByRole("button", { name: "Estornar" }));
    await screen.findByText("Lançamento estornado.");
    await waitFor(() => expect(within(lista).getAllByRole("listitem")).toHaveLength(2));
    const [original, estorno] = within(lista).getAllByRole("listitem");
    expect(original).toHaveTextContent("estornado em 07/12");
    expect(within(original!).getByText(`− ${reais(2_000)}`)).toHaveClass("line-through");
    expect(estorno).toHaveTextContent("Estorno de desconto de marmita de 07/12");
    expect(within(estorno!).queryByRole("button", { name: /^Estornar/ })).not.toBeInTheDocument();
  });

  it("o Administrativo vê o extrato sem Lançar; a Consulta nem tem a aba", async () => {
    abrir("/pessoas/p-02?aba=pagamentos", "administrativo");
    expect(await screen.findByText("Nenhum lançamento.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Lançar" })).not.toBeInTheDocument();
  });

  it("a Consulta não tem a aba Pagamentos", async () => {
    abrir("/pessoas/p-02", "consulta");
    const abas = await screen.findByRole("tablist", { name: "Seções do perfil" });
    expect(within(abas).queryByRole("tab", { name: "Pagamentos" })).not.toBeInTheDocument();
  });
});

describe("Ficha › Benefícios", () => {
  it("VA, VT e adiantamento mudam a partir de uma data, com o mesmo popover de vigência", async () => {
    const user = userEvent.setup();
    const { corpos } = abrir("/pessoas/p-02?aba=beneficios");
    const bloco = (await screen.findByRole("heading", { name: "Recebe" })).closest("section")!;
    await waitFor(() => expect(within(bloco).getByText("VT").nextSibling).toHaveTextContent("Não"));
    await user.click(within(bloco).getByRole("button", { name: "Mudar benefícios" }));
    const painel = await screen.findByRole("dialog", { name: "Mudar benefícios" });
    await user.click(within(painel).getByRole("switch", { name: "VA" }));
    await user.click(within(painel).getByRole("switch", { name: "VT" }));
    expect(within(painel).queryByLabelText("Passagens por dia")).not.toBeInTheDocument();
    expect(within(painel).getByText("VA · VT")).toBeInTheDocument();
    await user.click(within(painel).getByRole("button", { name: "Salvar" }));
    await screen.findByText("Mudança agendada para 01/01/2027.");
    expect(corpos.at(-1)).toEqual({
      rota: "POST /api/v1/vinculos/:id/elegibilidade",
      corpo: { valor: { va: true, vt: true, vt_passagens_dia: null, adiantamento: false }, a_partir_de: "2027-01-01", tipo: "mudanca", motivo: null, versao: expect.any(String) },
    });
    expect(within(bloco).getByText(/VA · VT a partir de 01\/01\/27/)).toBeInTheDocument();
  });
});
