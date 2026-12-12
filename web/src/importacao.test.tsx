// Assistente de importação do Sentinela (F2, fatia 1b), no contrato de eb7a709: arquivo → análise → decisões (teclado
// 1/2/N/I; externo com telefone e PIX; linhas sem tipo e sem vínculo; repetidas) → prévia com a hipótese do "Pago" →
// aplicar → relatório → desfazer; parar e voltar; reenviar o mesmo arquivo; 403 para quem não importa. Planilha
// imaginária, nomes fictícios.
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

function abrir(papel: "direcao" | "administrativo" = "direcao") {
  const banco = criarBanco(HOJE);
  const bo = criarBancoOcorrencias(banco);
  const oc = rotasOcorrencias(banco, bo, papel);
  const imp = rotasImportacao(banco, { quem: "Direção Fictícia", papel, desfazerAnterior: oc["POST /api/v1/lotes/:id/desfazer"] });
  servidorFalso({
    "GET /health/ready": pronto,
    "GET /api/v1/eu": () => ({ status: 200, corpo: { ...usuario(papel), foto: null } }),
    "GET /api/v1/sistema/protecao": () => ({ status: 200, corpo: { situacao: "em_dia", protegido_ate: null } }),
    ...rotasPessoas(banco, { papel }),
    ...oc,
    ...imp.rotas,
  });
  const app = criarApp(createMemoryHistory({ initialEntries: ["/ocorrencias/importar"] }));
  render(<App app={app} />);
  return { app, imp };
}

const planilha = (fim = 1) => new File([new Uint8Array([0x50, 0x4b, 0x03, 0x04, 9, 9, fim])], "sentinela-ficticio.xlsx", { type: "" });
const PENDENCIAS = "4 nomes sem correspondência · 2 linhas sem tipo · 1 linha sem vínculo na data";

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(`${HOJE}T12:00:00-03:00`));
});
afterEach(() => vi.useRealTimers());

async function enviar(user: ReturnType<typeof userEvent.setup>, arquivo = planilha()) {
  await user.upload(await screen.findByTestId("entrada-arquivo"), arquivo);
  await screen.findByRole("region", { name: "O que foi lido" });
}

const linha = (texto: string) => screen.getByText(texto, { exact: false }).closest("li")!;

async function decidirTudo(user: ReturnType<typeof userEvent.setup>) {
  await user.click(screen.getByRole("button", { name: "Decidir" }));
  // Mais incertos primeiro: os dois sem nenhuma sugestão, depois "Alice F." (1 sugestão) e "B. Exemplo" (5).
  const itens = await screen.findAllByRole("listitem", { name: /linhas?$/ });
  expect(itens.map((i) => i.getAttribute("aria-label"))).toEqual(["Teodoro Inexistente, 1 linha", "Zuleica Avulsa, 3 linhas", "Alice F., 2 linhas", "B. Exemplo, 2 linhas"]);
  // Teclado: I ignora e o foco vai ao próximo; N abre o externo, que exige telefone e PIX; 1 escolhe a primeira sugestão.
  itens[0]!.focus();
  await user.keyboard("i");
  await waitFor(() => expect(itens[1]).toHaveFocus());
  await user.keyboard("n");
  const externo = within(itens[1]!).getByRole("form", { name: "Criar pessoa externa Zuleica Avulsa" });
  await user.click(within(externo).getByRole("button", { name: "Criar externo" }));
  expect(within(externo).getByText("Informe o telefone.")).toBeInTheDocument();
  await user.type(within(externo).getByLabelText("Telefone"), "telefone-ficticio");
  await user.type(within(externo).getByLabelText("Chave PIX"), "pix-ficticio@exemplo.invalid");
  await user.click(within(externo).getByRole("button", { name: "Criar externo" }));
  expect(await within(itens[1]!).findByText("Criar pessoa externa com este nome")).toBeInTheDocument();
  await waitFor(() => expect(itens[2]).toHaveFocus());
  await user.keyboard("1");
  expect(await within(itens[2]!).findByText("É Alice Fictícia")).toBeInTheDocument();
  await waitFor(() => expect(itens[3]).toHaveFocus());
  await user.keyboard("3");
  expect(await within(itens[3]!).findByText("É Paulo Exemplo")).toBeInTheDocument();
  expect(within(itens[0]!).getByText("Ignorar estas linhas")).toBeInTheDocument();

  // Linhas: tipo para a sem evento, ignorar a outra e a de quem não tinha vínculo na data.
  await user.click(screen.getByRole("radio", { name: "Linhas (3)" }));
  await user.click(await screen.findByRole("button", { name: /^Tipo da linha 39/ }));
  await user.click(await screen.findByRole("option", { name: "Falta" }));
  await user.click(within(linha("Eventos - Interno, linha 40")).getByRole("button", { name: "Ignorar" }));
  expect(linha("Eventos - Interno, linha 41")).toHaveTextContent("Sem vínculo em 11/08/2026");
  await user.click(within(linha("Eventos - Interno, linha 41")).getByRole("button", { name: "Ignorar" }));
  await waitFor(() => expect(screen.getByRole("radio", { name: "Linhas (0)" })).toBeInTheDocument());
  // Decidida, a linha continua na tela (dá para voltar atrás).
  expect(within(linha("Eventos - Interno, linha 40")).getByRole("button", { name: "Ignorar" })).toHaveAttribute("aria-pressed", "true");

  // Repetidas: por padrão ficam de fora.
  await user.click(screen.getByRole("radio", { name: "Repetidas (1)" }));
  expect(await screen.findByText(/linha 38 · fica de fora/)).toBeInTheDocument();
}

describe("importação do Sentinela", () => {
  it("do arquivo ao relatório: análise, decisões, hipótese do Pago, aplicar e desfazer", async () => {
    const user = userEvent.setup();
    abrir();
    await enviar(user);
    expect(screen.getByText("Eventos - Interno")).toBeInTheDocument();
    expect(screen.getByText(/A coluna Check servia só para filtrar/)).toBeInTheDocument();
    expect(screen.getByText(PENDENCIAS)).toBeInTheDocument();
    const tipos = screen.getByRole("region", { name: "Tipos da planilha" });
    expect(within(tipos).getByText("Atestado Plantão").closest("tr")).toHaveTextContent("Atestado");
    expect(within(tipos).getByText(/2 linhas estão com o evento em branco/)).toBeInTheDocument();
    expect(screen.getByRole("region", { name: "Linhas que não entram" })).toHaveTextContent("Eventos - Interno, linha 42: Sem data.");

    await decidirTudo(user);
    const seguir = screen.getByRole("button", { name: "Ver a prévia" });
    await waitFor(() => expect(seguir).toBeEnabled());
    await user.click(seguir);

    await screen.findByRole("table", { name: "Contagens por tipo" });
    expect(screen.getByText(/1 pessoa externa será criada/)).toBeInTheDocument();
    // Hipótese do "Pago": vai no aplicar, e precisa de resposta antes.
    expect(screen.getByText("Coluna Pago (4 extras marcados com 1):")).toBeInTheDocument();
    expect(screen.getByText("“Pago” = 1 quer dizer extra já pago, sem data conhecida.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Confirme a coluna Pago" })).toBeDisabled();
    await user.click(screen.getByRole("button", { name: "Registrar como pagos, sem data" }));
    const aplicar = screen.getByRole("button", { name: /^Aplicar \d+ ocorrências$/ });
    expect(aplicar).toBeEnabled();
    await user.click(aplicar);
    const dlg = await screen.findByRole("dialog", { name: /^Aplicar/ });
    await user.click(within(dlg).getByRole("button", { name: "Aplicar" }));

    const relatorio = await screen.findByRole("region", { name: "Importação aplicada" });
    expect(relatorio).toHaveTextContent("extras marcados registrados como pagos, sem data");
    expect(screen.getByRole("table", { name: "Relatório por tipo" })).toBeInTheDocument();
    expect(screen.getByRole("link", { name: /out\/2026/ })).toBeInTheDocument();

    await user.click(within(relatorio).getByRole("button", { name: "Desfazer a importação" }));
    await user.click(within(await screen.findByRole("dialog", { name: "Desfazer esta importação?" })).getByRole("button", { name: "Desfazer" }));
    expect(await screen.findByText("Importação cancelada")).toBeInTheDocument();
  });

  it("parar e voltar: a importação aparece em andamento e reabre com as decisões já tomadas", async () => {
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
    expect(continuar).toHaveTextContent("Direção Fictícia");
    await user.click(continuar);
    expect(await screen.findByText("3 nomes sem correspondência · 2 linhas sem tipo · 1 linha sem vínculo na data")).toBeInTheDocument();
  });

  it("reenviar o mesmo arquivo reabre a importação; outra versão mostra o que já está no ZERIS", async () => {
    const user = userEvent.setup();
    const { app } = abrir();
    await enviar(user);
    await decidirTudo(user);
    await user.click(screen.getByRole("button", { name: "Ver a prévia" }));
    await user.click(await screen.findByRole("button", { name: "Não registrar o pagamento" }));
    await user.click(await screen.findByRole("button", { name: /^Aplicar \d+ ocorrências$/ }));
    await user.click(within(await screen.findByRole("dialog", { name: /^Aplicar/ })).getByRole("button", { name: "Aplicar" }));
    await screen.findByRole("region", { name: "Importação aplicada" });

    await app.router.navigate({ to: "/ocorrencias/importar" } as never);
    await user.upload(await screen.findByTestId("entrada-arquivo"), planilha());
    expect(await screen.findByText("Este arquivo já foi importado: abrimos o relatório daquela vez.")).toBeInTheDocument();
    expect(await screen.findByRole("region", { name: "Importação aplicada" })).toBeInTheDocument();

    // Versão nova da planilha (com novembro): o que já entrou aparece como "já no ZERIS".
    await app.router.navigate({ to: "/ocorrencias/importar" } as never);
    await enviar(user, planilha(2));
    expect(screen.getByRole("region", { name: "O que foi lido" })).toHaveTextContent(/\d+ já no ZERIS/);
  });

  it("quem não importa vê a recusa do servidor", async () => {
    abrir("administrativo");
    expect(await screen.findByText("Só a Direção importa do Sentinela.")).toBeInTheDocument();
    expect(screen.queryByTestId("entrada-arquivo")).not.toBeInTheDocument();
  });
});
