// Assistente de importação do Sentinela (F2, fatia 1b): arquivo → análise → decisões (teclado 1/2/N/I) → prévia com a
// hipótese do "Pago" → aplicar → relatório; parar e voltar; reenviar o mesmo arquivo. Planilha imaginária, nomes fictícios.
import { createMemoryHistory } from "@tanstack/react-router";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App, criarApp } from "@/app";
import { rotasImportacao } from "@/teste/importacao-ficticia";
import { criarBancoOcorrencias, rotasOcorrencias } from "@/teste/ocorrencias-ficticias";
import { criarBanco, rotasPessoas } from "@/teste/pessoas-ficticias";
import { pronto, servidorFalso, usuario } from "@/teste/servidor";

const HOJE = "2026-12-12";

function abrir(caminho = "/ocorrencias/importar") {
  const banco = criarBanco(HOJE);
  const bo = criarBancoOcorrencias(banco);
  const imp = rotasImportacao({ tipos: banco.tiposOcorrencia, quem: "Direção Fictícia" });
  servidorFalso({
    "GET /health/ready": pronto,
    "GET /api/v1/eu": () => ({ status: 200, corpo: { ...usuario("direcao"), foto: null } }),
    "GET /api/v1/sistema/protecao": () => ({ status: 200, corpo: { situacao: "em_dia", protegido_ate: null } }),
    ...rotasPessoas(banco, { papel: "direcao" }),
    ...rotasOcorrencias(banco, bo, "direcao"),
    "POST /api/v1/arquivos": async (req) => {
      const bytes = new Uint8Array(await req.arrayBuffer());
      return { status: 201, corpo: { sha256: `sha-${bytes.length}-${bytes.at(-1)}`, mime: "application/zip", tamanho: bytes.length, duplicata_de: [] } };
    },
    ...imp.rotas,
  });
  const app = criarApp(createMemoryHistory({ initialEntries: [caminho] }));
  render(<App app={app} />);
  return { app, imp };
}

const planilha = (fim = 1) => new File([new Uint8Array([0x50, 0x4b, 0x03, 0x04, 9, 9, fim])], "sentinela-ficticio.xlsx", { type: "" });

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(`${HOJE}T12:00:00-03:00`));
});
afterEach(() => vi.useRealTimers());

async function enviar(user: ReturnType<typeof userEvent.setup>, arquivo = planilha()) {
  await user.upload(await screen.findByTestId("entrada-arquivo"), arquivo);
  await screen.findByRole("region", { name: "O que foi lido" });
}

async function decidirTudo(user: ReturnType<typeof userEvent.setup>) {
  await user.click(screen.getByRole("button", { name: "Decidir" }));
  // Mais incertos primeiro: os dois sem candidato, depois "B. Exemplo" (72%), por fim "Alice Ficticia" (96%).
  const itens = await screen.findAllByRole("listitem", { name: /linhas?$/ });
  expect(itens.map((i) => i.getAttribute("aria-label"))).toEqual([
    "Teodoro Inexistente, 1 linha",
    "Zuleica Avulsa, 4 linhas",
    "B. Exemplo, 2 linhas",
    "Alice Ficticia, 3 linhas",
  ]);
  // Teclado: I ignora, o foco vai ao próximo; N cria externo; 1 escolhe o primeiro candidato.
  itens[0]!.focus();
  await user.keyboard("i");
  await waitFor(() => expect(itens[1]).toHaveFocus());
  await user.keyboard("n");
  await waitFor(() => expect(itens[2]).toHaveFocus());
  await user.keyboard("1");
  expect(await within(itens[2]!).findByText("É Bruno Exemplo")).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Aceitar 1 sugestão com 90% ou mais" }));
  expect(await within(itens[3]!).findByText("É Alice Fictícia")).toBeInTheDocument();
  expect(within(itens[0]!).getByText("Ignorar estas linhas")).toBeInTheDocument();
  expect(within(itens[1]!).getByText("Criar pessoa externa com este nome")).toBeInTheDocument();

  await user.click(screen.getByRole("radio", { name: /^Duplicatas/ }));
  for (const b of await screen.findAllByRole("button", { name: "Manter uma" })) await user.click(b);
  await user.click(screen.getByRole("radio", { name: /^Sem tipo/ }));
  await user.click(await screen.findByRole("button", { name: /^Tipo da linha 48/ }));
  await user.click(await screen.findByRole("option", { name: "Falta" }));
  await user.click(screen.getAllByRole("button", { name: "Ignorar" }).at(-1)!);
}

describe("importação do Sentinela", () => {
  it("do arquivo ao relatório: análise, decisões por teclado, hipótese do Pago e aplicar", async () => {
    const user = userEvent.setup();
    abrir();
    await enviar(user);
    expect(screen.getByText("Eventos - Interno")).toBeInTheDocument();
    expect(screen.getByText(/A coluna Check servia só para filtrar/)).toBeInTheDocument();
    expect(screen.getByText("4 nomes sem correspondência · 2 grupos de duplicatas · 2 linhas sem tipo")).toBeInTheDocument();
    const tipos = screen.getByRole("region", { name: "Tipos da planilha" });
    expect(within(tipos).getByText("Atestado Plantão").closest("tr")).toHaveTextContent("Atestado");
    expect(within(tipos).getByText("decidir linha a linha")).toBeInTheDocument();

    await decidirTudo(user);
    const seguir = screen.getByRole("button", { name: "Ver a prévia" });
    await waitFor(() => expect(seguir).toBeEnabled());
    await user.click(seguir);

    const tabela = await screen.findByRole("table", { name: "Contagens por tipo" });
    expect(within(tabela).getByText("Total").closest("tr")).toHaveTextContent(/Total\s*\d+\s*4\s*\d+/);
    // Hipótese do "Pago": precisa de confirmação antes de aplicar.
    const aplicar = screen.getByRole("button", { name: /^Aplicar \d+ ocorrências$/ });
    expect(aplicar).toBeDisabled();
    await user.click(screen.getByRole("button", { name: "Registrar como pagos, sem data" }));
    await waitFor(() => expect(aplicar).toBeEnabled());
    await user.click(aplicar);
    const dlg = await screen.findByRole("dialog", { name: /^Aplicar/ });
    await user.click(within(dlg).getByRole("button", { name: "Aplicar" }));

    expect(await screen.findByRole("region", { name: "Importação aplicada" })).toBeInTheDocument();
    expect(screen.getByRole("table", { name: "Relatório por tipo" })).toBeInTheDocument();
    expect(screen.getByRole("link", { name: /out\/2026/ })).toBeInTheDocument();
  });

  it("parar e voltar: a importação aparece em andamento com as pendências e reabre onde estava", async () => {
    const user = userEvent.setup();
    const { app } = abrir();
    await enviar(user);
    await user.click(screen.getByRole("button", { name: "Decidir" }));
    const [primeiro] = await screen.findAllByRole("listitem", { name: /linhas?$/ });
    primeiro!.focus();
    await user.keyboard("i");
    await waitFor(() => expect(within(primeiro!).getByText("Ignorar estas linhas")).toBeInTheDocument());

    await app.router.navigate({ to: "/ocorrencias/importar" } as never);
    const continuar = await screen.findByRole("button", { name: /Continuar sentinela-ficticio\.xlsx/ });
    await waitFor(() => expect(continuar).toHaveTextContent("7 decisões pendentes"));
    await user.click(continuar);
    expect(await screen.findByText("3 nomes sem correspondência · 2 grupos de duplicatas · 2 linhas sem tipo")).toBeInTheDocument();
  });

  it("reenviar o mesmo arquivo reabre a importação; outra versão depois de aplicar dá 0 novas", async () => {
    const user = userEvent.setup();
    const { app } = abrir();
    await enviar(user);
    await decidirTudo(user);
    await user.click(screen.getByRole("button", { name: "Ver a prévia" }));
    await user.click(await screen.findByRole("button", { name: "Não registrar: ficam a pagar" }));
    await user.click(await screen.findByRole("button", { name: /^Aplicar \d+ ocorrências$/ }));
    await user.click(within(await screen.findByRole("dialog", { name: /^Aplicar/ })).getByRole("button", { name: "Aplicar" }));
    await screen.findByRole("region", { name: "Importação aplicada" });

    await app.router.navigate({ to: "/ocorrencias/importar" } as never);
    await user.upload(await screen.findByTestId("entrada-arquivo"), planilha());
    expect(await screen.findByText("Este arquivo já foi importado: abrimos o relatório daquela vez.")).toBeInTheDocument();
    expect(await screen.findByRole("region", { name: "Importação aplicada" })).toBeInTheDocument();

    // Versão nova da planilha: tudo já está no ZERIS.
    await app.router.navigate({ to: "/ocorrencias/importar" } as never);
    await enviar(user, planilha(2));
    expect(screen.getByText("Nada para decidir: a planilha casou inteira.")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Ver a prévia" }));
    expect(await screen.findByRole("button", { name: "Nada novo para gravar" })).toBeDisabled();
    expect(within(screen.getByRole("table", { name: "Contagens por tipo" })).getByText("Total").closest("tr")).toHaveTextContent(/Total\s*0\s*\d+\s*0/);
  });
});
