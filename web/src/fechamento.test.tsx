// F3, fatia 3: fechamento em Benefícios do mês (estado, bloqueios, pendências com ciente, Aprovar, enviado, deriva
// com diff e resoluções, compensações) e as compensações na Ficha › Pagamentos. Falso em teste/fechamento-ficticio.ts.
import { createMemoryHistory } from "@tanstack/react-router";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App, criarApp } from "@/app";
import { criarBancoFechamento, novoFechamento } from "@/teste/fechamento-ficticio";
import { type Banco, criarBanco, rotasPessoas } from "@/teste/pessoas-ficticias";
import { pronto, servidorFalso, usuario } from "@/teste/servidor";

const HOJE = "2026-12-07";
type Papel = "direcao" | "administrativo" | "consulta";

function abrir(caminho: string, { papel = "direcao", preparar }: { papel?: Papel; preparar?: (b: Banco) => void } = {}) {
  const banco = criarBanco(HOJE);
  const rotas = rotasPessoas(banco, { papel });
  void rotasPessoas(banco, { papel: "direcao" })["POST /api/v1/apuracoes/:competencia/calcular"]!(
    new Request("http://x/", { method: "POST", headers: { "Idempotency-Key": "semente" } }),
    { competencia: "2026-12" },
  );
  preparar?.(banco);
  servidorFalso({
    "GET /health/ready": pronto,
    "GET /api/v1/eu": () => ({ status: 200, corpo: { ...usuario(papel), foto: null } }),
    "GET /api/v1/sistema/protecao": () => ({ status: 200, corpo: { situacao: "em_dia", protegido_ate: null } }),
    ...rotas,
  });
  render(<App app={criarApp(createMemoryHistory({ initialEntries: [caminho] }))} />);
  return banco;
}

const estado = () => screen.findByRole("list", { name: "Estado do fechamento" });
const atual = async () => within(await estado()).getByText((_, el) => el?.getAttribute("aria-current") === "step");

/** Já aprovado (e, se pedido, enviado), com uma deriva na Alice: VA de R$ 420,00 para R$ 400,00 por um atestado. */
function comDeriva(enviado: boolean) {
  return (b: Banco) => {
    const bf = (b.fechamento ??= criarBancoFechamento());
    const alice = b.pessoas[0]!;
    bf.fechamentos["2026-12"] = novoFechamento("2026-12", { estado: enviado ? "enviado" : "aprovado", versao: 1, enviado_data: enviado ? "2026-12-06" : null });
    bf.derivas["2026-12"] = [
      {
        vinculo_id: alice.vinculos[0]!.id,
        pessoa_id: alice.id,
        nome: alice.nome,
        rubrica: "va",
        situacao: "alterado",
        antes_centavos: 42_000,
        levado_centavos: 0,
        depois_centavos: 40_000,
        diferenca_centavos: -2_000,
        mudancas: ["+ Atestado de 20/11/2026: desconta 1 dia"],
        causas: [{ tipo: "ocorrencia", id: "oc-at-1", rotulo: "Atestado", data: "2026-11-20" }],
      },
    ];
  };
}

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(`${HOJE}T12:00:00-03:00`));
});
afterEach(() => vi.useRealTimers());

describe("fechamento", () => {
  it("só a folha do mês mudou: avisa e oferece apenas retificar", async () => {
    const user = userEvent.setup();
    abrir("/beneficios?competencia=2026-12", { preparar: (b) => {
      const bf = (b.fechamento ??= criarBancoFechamento());
      bf.fechamentos["2026-12"] = novoFechamento("2026-12", { estado: "aprovado", versao: 1 });
      bf.folha["2026-12"] = ["ALICE FICTÍCIA"];
    } });
    expect(await screen.findByText(/· folha do mês/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Ver o que mudou" }));
    const dlg = await screen.findByRole("dialog", { name: "Mudou desde a aprovação" });
    expect(await within(dlg).findByText(/ALICE FICTÍCIA/)).toBeInTheDocument();
    expect(within(dlg).queryByRole("radio", { name: /^Levar/ })).not.toBeInTheDocument();
    await user.type(within(dlg).getByRole("textbox", { name: "Motivo" }), "pacote corrigido");
    await user.click(within(dlg).getByRole("button", { name: "Retificar" }));
    expect(await screen.findByText("Retificado.")).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByText(/· folha do mês$/)).not.toBeInTheDocument());
  });

  it("rascunho: pendências com ciente; Aprovar mostra os totais; aprovado some com Recalcular e Ajustar", async () => {
    const user = userEvent.setup();
    abrir("/beneficios?competencia=2026-12");
    expect(await atual()).toHaveTextContent("Rascunho");
    const pend = await screen.findByRole("region", { name: "Pendências do fechamento" });
    await user.click(within(pend).getByRole("button", { name: /^Ciente: Bruno Exemplo/ }));
    await waitFor(() => expect(within(pend).getByText(/Ciente · Direção Fictícia/)).toBeInTheDocument());

    await user.click(screen.getByRole("button", { name: "Aprovar" }));
    const dlg = await screen.findByRole("dialog", { name: "Aprovar dez/2026?" });
    expect(dlg).toHaveTextContent(/VA\s*R\$\s340,00/);
    expect(dlg).toHaveTextContent("1 pendência sem ciente.");
    await user.click(within(dlg).getByRole("button", { name: "Aprovar" }));
    expect(await screen.findByText("Aprovado.")).toBeInTheDocument();
    await waitFor(async () => expect(await atual()).toHaveTextContent("Aprovado v1"));
    expect(screen.queryByRole("button", { name: "Recalcular" })).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "VA de Alice Fictícia" }));
    // Aprovado também se concede (cai na deriva); o congelado não muda.
    expect(within(await screen.findByRole("dialog", { name: /^Como chegou/ })).getByRole("button", { name: "Ajustar" })).toBeInTheDocument();
  });

  it("bloqueio impede aprovar", async () => {
    abrir("/beneficios?competencia=2026-12", {
      preparar: (b) => {
        const bf = (b.fechamento ??= criarBancoFechamento());
        const p = b.pessoas[3]!;
        bf.fechamentos["2026-12"] = novoFechamento("2026-12", {
          bloqueios: [{ vinculo_id: p.vinculos[0]!.id, pessoa_id: p.id, nome: p.nome, rubrica: "va", texto: "sem escala no mês" }],
        });
      },
    });
    expect(await screen.findByText("1 bloqueio para aprovar")).toBeInTheDocument();
    expect(screen.getByText("Sem escala no mês")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: /VA/ })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Aprovar" })).toBeDisabled();
  });

  it("bloqueios agrupados por causa: cada pessoa uma vez, com VA e VT juntos; plantão sem âncora leva a Plantões", async () => {
    const user = userEvent.setup();
    abrir("/beneficios?competencia=2026-12", {
      preparar: (b) => {
        const bf = (b.fechamento ??= criarBancoFechamento());
        const [p1, p2] = [b.pessoas[3]!, b.pessoas[4]!];
        const bl = (p: typeof p1, rubrica: "va" | "vt", texto: string) => ({ vinculo_id: p.vinculos[0]!.id, pessoa_id: p.id, nome: p.nome, rubrica, texto });
        bf.fechamentos["2026-12"] = novoFechamento("2026-12", {
          bloqueios: [
            bl(p1, "va", "sem escala em 01/12/2026"),
            bl(p1, "vt", "sem escala em 01/12/2026"),
            bl(p2, "va", "a equipe PLN1 não tem âncora em 01/12/2026"),
            bl(p2, "vt", "a equipe PLN1 não tem âncora em 01/12/2026"),
          ],
        });
      },
    });
    expect(await screen.findByText("2 bloqueios para aprovar")).toBeInTheDocument();
    const alerta = screen.getByRole("alert");
    expect(within(alerta).getByText("Sem escala em 01/12/2026")).toBeInTheDocument();
    expect(within(alerta).getByText("Plantão sem âncora em 01/12/2026")).toBeInTheDocument();
    expect(within(alerta).getAllByRole("link", { name: /VA, VT/ })).toHaveLength(2);
    expect(within(alerta).getByRole("link", { name: "Abrir Plantões" })).toBeInTheDocument();
    expect(within(alerta).getByRole("link", { name: "Abrir a pessoa" })).toBeInTheDocument();
    // Recolher esconde os chips.
    await user.click(within(alerta).getByRole("button", { name: /Sem escala em 01\/12\/2026/ }));
    expect(within(alerta).getAllByRole("link", { name: /VA, VT/ })).toHaveLength(1);
  });

  it("bloqueio com \"ciente\" (manual que virou ajuste): aparece uma vez e libera a aprovação", async () => {
    const user = userEvent.setup();
    abrir("/beneficios?competencia=2026-12", {
      preparar: (b) => {
        const bf = (b.fechamento ??= criarBancoFechamento());
        const p = b.pessoas[3]!;
        const comum = { vinculo_id: p.vinculos[0]!.id, pessoa_id: p.id, nome: p.nome, rubrica: "va" as const, texto: "valor manual virou ajuste: revisar" };
        bf.fechamentos["2026-12"] = novoFechamento("2026-12", {
          bloqueios: [{ ...comum, chave: "rv-1" }],
          pendencias: [{ ...comum, chave: "rv-1", tipo: "revisar_ajuste" }],
        });
      },
    });
    expect(await screen.findByText("1 bloqueio para aprovar")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Aprovar" })).toBeDisabled();
    expect(screen.queryByRole("region", { name: "Pendências do fechamento" })).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: /^Ciente: / }));
    await waitFor(() => expect(screen.getByRole("button", { name: "Aprovar" })).toBeEnabled());
    expect(within(screen.getByRole("region", { name: "Pendências do fechamento" })).getByText(/Ciente · Direção Fictícia/)).toBeInTheDocument();
  });

  it("aprovado → marcar como enviado com a data", async () => {
    const user = userEvent.setup();
    abrir("/beneficios?competencia=2026-12", {
      preparar: (b) => {
        comDeriva(false)(b);
        b.fechamento!.derivas["2026-12"] = [];
      },
    });
    await user.click(await screen.findByRole("button", { name: "Marcar como enviado" }));
    const dlg = await screen.findByRole("dialog", { name: "Marcar como enviado" });
    expect(within(dlg).getByLabelText("Digitado na folha em")).toHaveValue("07/12/2026");
    await user.click(within(dlg).getByRole("button", { name: "Marcar" }));
    await waitFor(async () => expect(await atual()).toHaveTextContent("Enviado em 07/12"));
  });

  it("deriva depois de enviado: diff com a causa; o padrão é levar para o mês seguinte", async () => {
    const user = userEvent.setup();
    abrir("/beneficios?competencia=2026-12", { preparar: comDeriva(true) });
    expect(await screen.findByText("Mudou desde a aprovação")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Ver o que mudou" }));
    const dlg = await screen.findByRole("dialog", { name: "Mudou desde a aprovação" });
    const linha = (await within(dlg).findByText("Alice Fictícia")).closest("li")!;
    expect(linha).toHaveTextContent(/R\$\s420,00.*R\$\s400,00/);
    expect(within(linha).getByText("+ Atestado de 20/11/2026: desconta 1 dia")).toBeInTheDocument();
    expect(within(linha).getByRole("link", { name: "Atestado · 20/11" })).toBeInTheDocument();
    expect(within(dlg).getByRole("radio", { name: "Levar para jan/2027 · sugerido" })).toBeChecked();
    await user.click(within(dlg).getByRole("button", { name: "Levar para jan/2027" }));
    expect(await screen.findByText("Vai para o ajuste de jan/2027.")).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByText("Mudou desde a aprovação")).not.toBeInTheDocument());
  });

  it("retificar depois de enviado gera a compensação; lançar tira da lista; dispensar pede motivo", async () => {
    const user = userEvent.setup();
    abrir("/beneficios?competencia=2026-12", { preparar: comDeriva(true) });
    await user.click(await screen.findByRole("button", { name: "Ver o que mudou" }));
    const dlg = await screen.findByRole("dialog", { name: "Mudou desde a aprovação" });
    await user.click(within(dlg).getByRole("radio", { name: "Retificar (v2)" }));
    expect(dlg).toHaveTextContent("A diferença para o que foi enviado vira pendência de compensação.");
    await user.click(within(dlg).getByRole("button", { name: "Retificar" }));
    expect(within(dlg).getByText("Informe o motivo.")).toBeInTheDocument();
    await user.type(within(dlg).getByLabelText("Motivo"), "atestado entregue depois");
    await user.click(within(dlg).getByRole("button", { name: "Retificar" }));
    expect(await screen.findByText("Retificado. 1 compensação pendente.")).toBeInTheDocument();
    await waitFor(async () => expect(await atual()).toHaveTextContent("Enviado"));

    const comp = await screen.findByRole("region", { name: "Compensações pendentes" });
    expect(comp).toHaveTextContent(/Alice Fictícia · VA de dez\/2026 \(v2\) · a descontar R\$\s20,00/);
    await user.click(within(comp).getByRole("button", { name: "Dispensar" }));
    const disp = await screen.findByRole("dialog", { name: "Dispensar compensação" });
    await user.click(within(disp).getByRole("button", { name: "Dispensar" }));
    expect(within(disp).getByText("Informe o motivo.")).toBeInTheDocument();
    await user.click(within(disp).getByRole("button", { name: "Cancelar" }));

    await user.click(within(comp).getByRole("button", { name: "Lançar em…" }));
    const lanc = await screen.findByRole("dialog", { name: "Lançar compensação" });
    expect(within(lanc).getByRole("radio", { name: "Flash" })).toBeChecked();
    await user.click(within(lanc).getByRole("button", { name: "Lançar" }));
    expect(await screen.findByText("Compensação lançada em jan/2027.")).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByRole("region", { name: "Compensações pendentes" })).not.toBeInTheDocument());
  });

  it("Administrativo vê o estado e a deriva, sem agir", async () => {
    const user = userEvent.setup();
    abrir("/beneficios?competencia=2026-12", { papel: "administrativo", preparar: comDeriva(false) });
    expect(await atual()).toHaveTextContent("Aprovado v1");
    expect(screen.queryByRole("button", { name: "Marcar como enviado" })).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Ver o que mudou" }));
    const dlg = await screen.findByRole("dialog", { name: "Mudou desde a aprovação" });
    await within(dlg).findByText("Alice Fictícia");
    expect(within(dlg).queryByRole("radio")).not.toBeInTheDocument();
  });
});

describe("Ficha › Pagamentos: compensações da pessoa", () => {
  it("aparecem abertas, sem o nome, com Lançar e Dispensar", async () => {
    abrir("/pessoas/p-01?aba=pagamentos", {
      preparar: (b) => {
        (b.fechamento ??= criarBancoFechamento()).compensacoes.push({
          id: "cp-9",
          competencia: "2026-11",
          versao: 2,
          vinculo_id: b.pessoas[0]!.vinculos[0]!.id,
          pessoa_id: "p-01",
          nome: b.pessoas[0]!.nome,
          rubrica: "vt",
          previsto_centavos: 22_440,
          anterior_centavos: 21_420,
          valor_centavos: 1_020,
          estado: "aberta",
          criado_em: "2026-12-05T12:00:00.000Z",
        });
      },
    });
    const comp = await screen.findByRole("region", { name: "Compensações pendentes" });
    expect(comp).toHaveTextContent(/^Compensações pendentesVT de nov\/2026 \(v2\) · a pagar R\$\s10,20/);
    expect(within(comp).getByRole("button", { name: "Lançar em…" })).toBeInTheDocument();
  });
});
