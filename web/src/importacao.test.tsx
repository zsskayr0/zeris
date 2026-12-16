// Importar ocorrências (D51): arquivo → análise → decisões (pessoa, tipo, fornecedor, modalidade, repetida) → prévia com
// os extras já pagos → aplicar → relatório → desfazer. Arquivo imaginário, nomes fictícios.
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
  const imp = rotasImportacao(banco, { papel });
  servidorFalso({
    "GET /health/ready": pronto,
    "GET /api/v1/eu": () => ({ status: 200, corpo: { ...usuario(papel), foto: null } }),
    "GET /api/v1/sistema/protecao": () => ({ status: 200, corpo: { situacao: "em_dia", protegido_ate: null } }),
    ...rotasPessoas(banco, { papel }),
    ...rotasOcorrencias(banco, bo, papel),
    ...imp.rotas,
  });
  const app = criarApp(createMemoryHistory({ initialEntries: ["/ocorrencias/importar"] }));
  render(<App app={app} />);
  return { app, imp, banco };
}

const arquivo = () => new File(["Pessoa;Tipo;Início"], "ocorrencias-ficticias.csv", { type: "text/csv" });

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(`${HOJE}T12:00:00-03:00`));
});
afterEach(() => vi.useRealTimers());

describe("importar ocorrências", () => {
  it("do arquivo ao relatório, com as decisões e os extras já pagos", async () => {
    const user = userEvent.setup();
    const { imp, banco } = abrir();
    expect(await screen.findByRole("button", { name: "Baixar modelo (XLSX)" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Baixar modelo (CSV)" })).toBeInTheDocument();
    await user.upload(screen.getByTestId("entrada-arquivo"), arquivo());

    await screen.findByRole("region", { name: "O que foi lido" });
    expect(screen.getByText("Coluna desconhecida ignorada: Setor.")).toBeInTheDocument();
    expect(screen.getByText(/em data sem vínculo/)).toBeInTheDocument();
    expect(screen.getByRole("region", { name: "Linhas que não entram" })).toHaveTextContent("sem vínculo nesta data");
    expect(screen.getByText("1 pessoa não reconhecida · 1 tipo desconhecido · 1 fornecedor desconhecido · 1 extra sem modalidade")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Decidir" }));
    expect(await screen.findByRole("button", { name: "Faltam 4 decisões" })).toBeDisabled();
    expect(screen.queryByRole("button", { name: /Criar externo/ })).not.toBeInTheDocument();
    const pessoa = screen.getByRole("listitem", { name: "A. Exemplo, 1 linha" });
    pessoa.focus();
    await user.keyboard("1");
    expect(await within(pessoa).findByText(`É ${banco.pessoas[0]!.nome}`)).toBeInTheDocument();

    await user.click(screen.getByRole("radio", { name: "Tipos (1)" }));
    await user.click(await screen.findByRole("button", { name: /^Tipo para Plantão avulso/ }));
    await user.click(await screen.findByRole("option", { name: "Falta" }));
    await user.click(screen.getByRole("radio", { name: /^Fornecedores/ }));
    await user.click(await screen.findByRole("button", { name: /^Fornecedor para Cuidados Exemplo/ }));
    await user.click(await screen.findByRole("option", { name: "Cuidados Fictícios Ltda." }));
    await user.click(screen.getByRole("radio", { name: /^Modalidade/ }));
    await user.click(await screen.findByRole("button", { name: /^Modalidade da linha 6/ }));
    await user.click(await screen.findByRole("option", { name: "Interno por fora" }));
    await user.click(screen.getByRole("radio", { name: "Repetidas (1)" }));
    expect(await screen.findByText(/linha 7|Linha 7/)).toHaveTextContent("fica de fora");

    const seguir = screen.getByRole("button", { name: "Ver a prévia" });
    await waitFor(() => expect(seguir).toBeEnabled());
    await user.click(seguir);

    const extras = await screen.findByRole("region", { name: "Extras" });
    expect(extras).toHaveTextContent("não aparecem como “a pagar” no Livro");
    expect(extras).toHaveTextContent("2 entram como pagos · 0 a pagar");
    await user.click(within(extras).getByRole("button", { name: /^Pagos até o mês/ }));
    await user.click(await screen.findByRole("option", { name: "out/2026" }));
    await waitFor(() => expect(imp.pedidos.at(-1)?.extras_pagos).toEqual({ marcado: true, ate: "2026-10" }));
    await user.click(within(extras).getByRole("switch"));
    expect(await within(extras).findByText("0 entram como pagos · 2 a pagar")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: /^Aplicar 5 ocorrências$/ }));
    await user.click(within(await screen.findByRole("dialog", { name: /^Aplicar/ })).getByRole("button", { name: "Aplicar" }));
    const relatorio = await screen.findByRole("region", { name: "Importação aplicada" });
    expect(imp.aplicados).toEqual([{ versao: 7 }]);
    expect(screen.getByRole("link", { name: /out\/2026/ })).toBeInTheDocument();

    await user.click(within(relatorio).getByRole("button", { name: "Desfazer a importação" }));
    await user.click(within(await screen.findByRole("dialog", { name: "Desfazer esta importação?" })).getByRole("button", { name: "Desfazer" }));
    expect(await screen.findByText("Importação cancelada")).toBeInTheDocument();
  });

  it("parar e voltar: em andamento reabre; o mesmo arquivo avisa que já tinha sido enviado", async () => {
    const user = userEvent.setup();
    const { app } = abrir();
    await user.upload(await screen.findByTestId("entrada-arquivo"), arquivo());
    await screen.findByRole("region", { name: "O que foi lido" });
    await app.router.navigate({ to: "/ocorrencias/importar" } as never);
    expect(await screen.findByRole("button", { name: /Continuar ocorrencias-ficticias\.csv/ })).toHaveTextContent("Direção Fictícia");
    await user.upload(screen.getByTestId("entrada-arquivo"), arquivo());
    expect(await screen.findByText("Este arquivo já tinha sido enviado: reabrimos a mesma importação.")).toBeInTheDocument();
  });

  it("quem não importa vê a recusa do servidor", async () => {
    abrir("administrativo");
    expect(await screen.findByText("Só a Direção importa ocorrências.")).toBeInTheDocument();
    expect(screen.queryByTestId("entrada-arquivo")).not.toBeInTheDocument();
  });
});
