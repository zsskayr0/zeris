// F3, fatia 2: Benefícios do mês (calcular, recalcular, ajuste com motivo), "Como chegou" e previsto × creditado na
// ficha. Falso em teste/apuracao-ficticia.ts. Só dados fictícios.
import { createMemoryHistory } from "@tanstack/react-router";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App, criarApp } from "@/app";
import { criarBanco, rotasPessoas } from "@/teste/pessoas-ficticias";
import { pronto, servidorFalso, usuario } from "@/teste/servidor";

const HOJE = "2026-12-07";
type Papel = "direcao" | "administrativo" | "consulta";

function abrir(
  caminho: string,
  {
    papel = "direcao",
    calculado = false,
    preparar,
  }: { papel?: Papel; calculado?: boolean; preparar?: (b: ReturnType<typeof criarBanco>, rotas: ReturnType<typeof rotasPessoas>) => void } = {},
) {
  const banco = criarBanco(HOJE);
  const rotas = rotasPessoas(banco, { papel });
  const corpos: Array<{ rota: string; corpo: unknown }> = [];
  const ajuste = rotas["POST /api/v1/apuracoes/itens/:id/ajuste"]!;
  rotas["POST /api/v1/apuracoes/itens/:id/ajuste"] = async (req, p) => {
    corpos.push({ rota: "ajuste", corpo: await req.clone().json() });
    return ajuste(req, p);
  };
  if (calculado) {
    const calcular = rotasPessoas(banco, { papel: "direcao" })["POST /api/v1/apuracoes/:competencia/calcular"]!;
    void calcular(new Request("http://x/", { method: "POST", headers: { "Idempotency-Key": "semente" } }), { competencia: "2026-12" });
  }
  preparar?.(banco, rotas);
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

/** "R$ 420,00" com qualquer espaço entre o símbolo e o número. */
const rs = (texto: string) => new RegExp(`R\\$\\s${texto.replace(".", "\\.")}`);
const tabela = () => screen.findByRole("table", { name: "Benefícios de dez/2026" });
const linha = async (nome: string) => within(await tabela()).getByRole("row", { name: new RegExp(nome) });

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(`${HOJE}T12:00:00-03:00`));
});
afterEach(() => vi.useRealTimers());

describe("Benefícios do mês", () => {
  it("calcular: valores por pessoa, negativo em destaque, pendência e totais", async () => {
    const user = userEvent.setup();
    abrir("/beneficios?competencia=2026-12");
    expect(await screen.findByText("Nada calculado em dez/2026.")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Calcular" }));
    expect(await screen.findByText("Calculado.")).toBeInTheDocument();

    const alice = await linha("Alice Fictícia");
    expect(within(alice).getByRole("button", { name: "VA de Alice Fictícia" })).toHaveTextContent(rs("420,00"));
    expect(within(alice).getByRole("button", { name: "VT de Alice Fictícia" })).toHaveTextContent(rs("214,20"));
    expect(within(alice).getByRole("cell", { name: "21" })).toBeInTheDocument(); // dias de VT
    expect(within(alice).getByRole("button", { name: "Adiantamento de Alice Fictícia" })).toHaveTextContent(rs("800,00"));

    const bruno = await linha("Bruno Exemplo");
    const vaBruno = within(bruno).getByRole("button", { name: "VA de Bruno Exemplo" });
    expect(vaBruno).toHaveTextContent(/−\sR\$\s80,00/);
    expect(within(vaBruno).getByText(/80,00/)).toHaveClass("text-perigo", "font-bold");

    const carla = await linha("Carla Modelo");
    expect(within(carla).getByRole("button", { name: "VA de Carla Modelo" })).toHaveTextContent("Pendente");
    expect(carla).toHaveTextContent("VA: admissão no mês (10/12/2026): revisar");

    const totais = screen.getByText("Pendências", { selector: "dt" }).closest("dl")!;
    expect(totais).toHaveTextContent(rs("340,00")); // VA: 420 − 80
    expect(screen.getByRole("button", { name: "Recalcular" })).toBeInTheDocument();
  });

  it("Como chegou: a conta linha a linha, a base, a ocorrência com link e o parâmetro com \"desde\"", async () => {
    const user = userEvent.setup();
    const { banco } = abrir("/beneficios?competencia=2026-12", { calculado: true });
    await user.click(within(await linha("Alice Fictícia")).getByRole("button", { name: "VA de Alice Fictícia" }));
    const balao = await screen.findByRole("dialog", { name: "Como chegou: VA de Alice Fictícia" });
    const conta = balao.querySelector<HTMLElement>('dl[aria-label="Conta"]')!;
    expect(conta).toHaveTextContent(/Base.*× 22 dias \(dias úteis\)/);
    expect(conta).toHaveTextContent(/Diferença do mês anterior/);
    expect(conta).toHaveTextContent(/Calculado.*420,00/);
    expect(balao).toHaveTextContent("Base de dez/2026");
    expect(balao).toHaveTextContent("25/12 Natal");
    expect(balao).toHaveTextContent("Ocorrências de nov/2026");
    const falta = within(balao).getByRole("link", { name: "Falta · 10/11" });
    expect(falta).toHaveAttribute("href", `/pessoas/${banco.pessoas[0]!.id}?aba=ocorrencias&competencia=2026-11`);
    expect(balao).toHaveTextContent("−1 dia");
    expect(balao).toHaveTextContent(/VA por dia desde 07\/12\/2026/);
    expect(balao).toHaveTextContent("va_v2");
  });

  it("ajuste: concede o valor final com motivo, mostra o selo e revoga; pendente recebe o valor manual", async () => {
    const user = userEvent.setup();
    const { corpos } = abrir("/beneficios?competencia=2026-12", { calculado: true });
    await user.click(within(await linha("Alice Fictícia")).getByRole("button", { name: "VA de Alice Fictícia" }));
    await user.click(within(await screen.findByRole("dialog", { name: /^Como chegou/ })).getByRole("button", { name: "Ajustar" }));
    const dlg = await screen.findByRole("dialog", { name: "Ajustar VA" });
    const valor = within(dlg).getByLabelText("Valor final");
    expect(valor).toHaveValue("420,00");
    await user.click(within(dlg).getByRole("button", { name: "Salvar" }));
    expect(within(dlg).getByText("Igual ao atual.")).toBeInTheDocument();
    expect(within(dlg).getByText("Informe o motivo.")).toBeInTheDocument();
    await user.clear(valor);
    await user.type(valor, "450,00");
    await user.type(within(dlg).getByLabelText("Motivo"), "Dia extra combinado");
    await user.click(within(dlg).getByRole("button", { name: "Salvar" }));
    expect(await screen.findByText("Ajuste salvo.")).toBeInTheDocument();
    const va = within(await linha("Alice Fictícia")).getByRole("button", { name: "VA de Alice Fictícia" });
    await waitFor(() => expect(va).toHaveTextContent(rs("450,00")));
    expect(within(va).getByText("Ajustado")).toBeInTheDocument();
    // Ao tocar: calculado × concedido, motivo e quem; revogar pede motivo.
    await user.click(va);
    const bloco = within(await screen.findByRole("dialog", { name: /^Como chegou/ })).getByRole("region", { name: "Ajustado" });
    expect(bloco).toHaveTextContent(/Calculado\s*R\$\s420,00.*Concedido\s*R\$\s450,00/);
    expect(bloco).toHaveTextContent("Dia extra combinado · Direção Fictícia");
    await user.click(within(bloco).getByRole("button", { name: /^Revogar:/ }));
    const rev = await screen.findByRole("dialog", { name: "Revogar" });
    await user.click(within(rev).getByRole("button", { name: "Revogar" }));
    expect(within(rev).getByText("Informe o motivo.")).toBeInTheDocument();
    await user.type(within(rev).getByLabelText("Motivo"), "Lançado por engano");
    await user.click(within(rev).getByRole("button", { name: "Revogar" }));
    await waitFor(async () => expect(within(await linha("Alice Fictícia")).getByRole("button", { name: "VA de Alice Fictícia" })).toHaveTextContent(rs("420,00")));

    await user.click(within(await linha("Carla Modelo")).getByRole("button", { name: "VA de Carla Modelo" }));
    await user.click(within(await screen.findByRole("dialog", { name: /^Como chegou: VA de Carla/ })).getByRole("button", { name: "Ajustar" }));
    const manual = await screen.findByRole("dialog", { name: "Ajustar VA" });
    await user.type(within(manual).getByLabelText("Valor"), "300");
    await user.type(within(manual).getByLabelText("Motivo"), "Proporcional combinado");
    await user.click(within(manual).getByRole("button", { name: "Salvar" }));
    await waitFor(() => expect(corpos.at(-1)!.corpo).toEqual({ valor_centavos: 30_000, motivo: "Proporcional combinado", versao: 1 }));
    await waitFor(async () => expect(within(await linha("Carla Modelo")).getByRole("button", { name: "VA de Carla Modelo" })).toHaveTextContent(rs("300,00")));
  });

  it("recalcular com ajuste: confirma antes; mantém o ajuste, marca a base que mudou e avisa quem saiu com ajuste", async () => {
    const user = userEvent.setup();
    const { banco } = abrir("/beneficios?competencia=2026-12", { calculado: true });
    const [alice, bruno] = [banco.pessoas[0]!.vinculos[0]!.id, banco.pessoas[1]!.vinculos[0]!.id];
    let salvos = 0;
    const ajustarPor = async (nome: string, final: string) => {
      await user.click(within(await linha(nome)).getByRole("button", { name: `VA de ${nome}` }));
      await user.click(within(await screen.findByRole("dialog", { name: /^Como chegou/ })).getByRole("button", { name: "Ajustar" }));
      const dlg = await screen.findByRole("dialog", { name: "Ajustar VA" });
      await user.clear(within(dlg).getByLabelText("Valor final"));
      await user.type(within(dlg).getByLabelText("Valor final"), final);
      await user.type(within(dlg).getByLabelText("Motivo"), "Combinado");
      await user.click(within(dlg).getByRole("button", { name: "Salvar" }));
      salvos++;
      await waitFor(() => expect(screen.getAllByText("Ajuste salvo.")).toHaveLength(salvos));
    };
    await ajustarPor("Alice Fictícia", "450");
    await ajustarPor("Bruno Exemplo", "0");

    banco.apuracao!.variacao[`${alice}:va`] = 2_000;
    banco.apuracao!.fora.push(bruno);
    await user.click(screen.getByRole("button", { name: "Recalcular" }));
    const conf = await screen.findByRole("dialog", { name: "Recalcular dez/2026?" });
    expect(conf).toHaveTextContent("Os 2 ajustes ficam");
    await user.click(within(conf).getByRole("button", { name: "Recalcular" }));
    expect(await screen.findByText("Recalculado.")).toBeInTheDocument();

    expect(await screen.findByText("Saíram com ajuste: Bruno Exemplo (VA).")).toBeInTheDocument();
    expect(screen.getByText("O calculado mudou em 1 valor ajustado: confira.")).toBeInTheDocument();
    const va = within(await linha("Alice Fictícia")).getByRole("button", { name: "VA de Alice Fictícia" });
    expect(va).toHaveTextContent(rs("450,00")); // o valor concedido fica no recálculo
    expect(within(va).getByLabelText("base mudou")).toBeInTheDocument();
    expect(within(await tabela()).queryByRole("row", { name: /Bruno Exemplo/ })).not.toBeInTheDocument();
  });

  it("Administrativo lê e abre o Como chegou, sem calcular nem ajustar; a Consulta não vê a área", async () => {
    const user = userEvent.setup();
    abrir("/beneficios?competencia=2026-12", { papel: "administrativo", calculado: true });
    await user.click(within(await linha("Alice Fictícia")).getByRole("button", { name: "VA de Alice Fictícia" }));
    const balao = await screen.findByRole("dialog", { name: /^Como chegou/ });
    expect(within(balao).queryByRole("button", { name: "Ajustar" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Recalcular" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Exportar" })).toBeInTheDocument();
  });

  it("a Consulta não tem o item no menu e volta ao início", async () => {
    abrir("/beneficios", { papel: "consulta" });
    await screen.findByRole("navigation", { name: "Principal" });
    expect(screen.queryByRole("link", { name: /Benefícios do mês/ })).not.toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: "Benefícios do mês" })).not.toBeInTheDocument();
  });
});

describe("Ficha › Pagamentos: previsto × creditado", () => {
  it("o mês aprovado entra no extrato: sem estorno, com a versão, o selo e o Como chegou (D41)", async () => {
    const user = userEvent.setup();
    abrir("/pessoas/p-01?aba=pagamentos", {
      calculado: true,
      preparar: (b, rotas) => {
        const extrato = rotas["GET /api/v1/pessoas/:id/extrato"]!;
        rotas["GET /api/v1/pessoas/:id/extrato"] = async (req, p) => {
          const r = await extrato(req, p);
          const item = b.apuracao!.itens.find((i) => i.rubrica === "va" && i.vinculo_id === b.pessoas[0]!.vinculos[0]!.id)!;
          const linha = {
            id: "f-1", competencia: "2026-12", data: "2026-12-07", natureza: "vale_alimentacao", natureza_rotulo: "Vale-alimentação", meio: "cartao",
            valor_centavos: item.valor_final!, ocorrencias: [], criado_em: "2026-12-07T12:00:00.000Z", do_fechamento: true, fechamento_versao: 2,
            item: { ...item, ajustado: true },
          };
          const corpo = r.corpo as { competencias: unknown[] };
          return { status: 200, corpo: { ...corpo, competencias: [{ competencia: "2026-12", total_centavos: linha.valor_centavos, lancamentos: [linha] }] } };
        };
      },
    });
    const lista = await screen.findByRole("list", { name: "Lançamentos de dez/2026" });
    expect(lista).toHaveTextContent("Fechamento v2");
    expect(lista).toHaveTextContent("Ajustado");
    expect(within(lista).queryByRole("button", { name: /^Estornar/ })).not.toBeInTheDocument();
    await user.click(within(lista).getByRole("button", { name: /^VA de Alice/ }));
    expect(await screen.findByRole("dialog", { name: /^Como chegou: VA de Alice/ })).toHaveTextContent("Calculado");
  });


  it("por competência e rubrica, com a diferença do servidor e o link para a competência", async () => {
    const { banco } = abrir(`/pessoas/p-01?aba=pagamentos`, { calculado: true });
    void banco;
    const bloco = (await screen.findByRole("heading", { name: "Previsto × creditado" })).closest("section")!;
    const va = within(bloco).getByRole("row", { name: /^dez\/2026 VA/ });
    expect(va).toHaveTextContent(/R\$\s420,00.*R\$\s420,00/);
    const vt = within(bloco).getByRole("row", { name: /^VT/ });
    expect(vt).toHaveTextContent(/−\sR\$\s10,20/);
    expect(within(bloco).getByRole("link", { name: "dez/2026" })).toHaveAttribute("href", "/beneficios?competencia=2026-12");
  });
});
