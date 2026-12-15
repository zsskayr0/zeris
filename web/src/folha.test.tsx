// F3 e D44: Folha do mês (colunas configuradas, copiar célula/coluna/datas, lançado, complemento, meia tela com ↓).
import { createMemoryHistory } from "@tanstack/react-router";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { App, criarApp } from "@/app";
import { criarBancoFolha, criarComplemento, rotasFolha } from "@/teste/folha-ficticio";
import { servidorFalso } from "@/teste/servidor";

async function abrir() {
  const user = userEvent.setup();
  const copiar = vi.spyOn(navigator.clipboard, "writeText");
  const b = criarBancoFolha();
  servidorFalso(rotasFolha(b));
  render(<App app={criarApp(createMemoryHistory({ initialEntries: ["/folha?competencia=2026-12"] }))} />);
  const tabela = await screen.findByRole("table", { name: /^Folha de/ });
  return { user, copiar, b, tabela };
}

describe("Folha do mês", () => {
  it("retificada depois de enviada: a aba Complemento mostra só o que mudou e a diferença é o que se copia", async () => {
    const user = userEvent.setup();
    const copiar = vi.spyOn(navigator.clipboard, "writeText");
    const marcas: number[] = [];
    const complemento = criarComplemento();
    servidorFalso(rotasFolha(criarBancoFolha(), { complemento, marcas }));
    render(<App app={criarApp(createMemoryHistory({ initialEntries: ["/folha?competencia=2026-12"] }))} />);
    await user.click(await screen.findByRole("radio", { name: "Complemento" }));
    const tabela = await screen.findByRole("table", { name: /^Complemento/ });
    expect(within(tabela).getAllByRole("row")).toHaveLength(2);
    expect(within(tabela).getByText("014:00 → 007:00")).toBeInTheDocument();
    expect(within(tabela).getByText("+ 12/12/2026")).toBeInTheDocument();
    await user.click(within(tabela).getByRole("button", { name: "Copiar 11 de ALICE FICTÍCIA: -007:00" }));
    expect(copiar).toHaveBeenLastCalledWith("-007:00");
    await user.click(within(tabela).getByRole("button", { name: "Copiar as datas das faltas de ALICE FICTÍCIA" }));
    expect(copiar).toHaveBeenLastCalledWith("12/12/2026");
    await user.click(within(tabela).getByRole("checkbox", { name: "Lançado na folha: ALICE FICTÍCIA" }));
    await waitFor(() => expect(marcas).toEqual([2]));
  });

  it("sem retificação depois do envio não há aba", async () => {
    await abrir();
    expect(screen.queryByRole("radio", { name: "Complemento" })).not.toBeInTheDocument();
  });

  it("colunas como configuradas, rascunho avisado e cópia por célula, coluna e datas", async () => {
    const { user, copiar, tabela } = await abrir();
    const cabecalhos = within(tabela).getAllByRole("columnheader").map((c) => c.textContent);
    expect(cabecalhos.map((c) => c!.match(/^\d+/)?.[0]).filter(Boolean)).toEqual(["11", "12", "13", "14", "15"]);
    expect(screen.getByText("Rascunho")).toBeInTheDocument();
    await user.click(within(tabela).getByRole("button", { name: "Copiar 11 de ALICE FICTÍCIA: 014:00" }));
    expect(copiar).toHaveBeenLastCalledWith("014:00");
    await user.click(within(tabela).getByRole("button", { name: "Copiar a coluna 15" }));
    expect(copiar).toHaveBeenLastCalledWith("\n012:00");
    await user.click(within(tabela).getByRole("button", { name: "Copiar as datas das faltas de ALICE FICTÍCIA" }));
    expect(copiar).toHaveBeenLastCalledWith("08/12/2026\n10/12/2026");
    await user.click(within(tabela).getByRole("button", { name: /^Como chegou: 11/ }));
    expect(await screen.findByText("02/12/2026")).toBeInTheDocument();
  });

  it("marca lançado; meia tela e ↓ passam para a próxima linha", async () => {
    const { user, b, tabela } = await abrir();
    await user.click(within(tabela).getByRole("checkbox", { name: "Lançado na folha: ALICE FICTÍCIA" }));
    await waitFor(() => expect(b.linhas[0]!.lancado?.por).toBe("Direção Fictícia"));
    await user.click(screen.getByRole("button", { name: "Meia tela" }));
    expect(screen.getByRole("button", { name: "Meia tela" })).toHaveAttribute("aria-pressed", "true");
    const atual = () => within(screen.getByRole("table")).getAllByRole("row").find((r) => r.getAttribute("aria-current") === "true");
    expect(atual()).toHaveTextContent("ALICE");
    await user.keyboard("{ArrowDown}");
    expect(atual()).toHaveTextContent("BRUNO");
    await user.keyboard("{ArrowDown}{ArrowUp}");
    expect(atual()).toHaveTextContent("ALICE");
  });

  it("atestados (D42): lista quem está sem documento e baixa o ZIP; sem atestado não há botão", async () => {
    const user = userEvent.setup();
    servidorFalso({
      ...rotasFolha(criarBancoFolha()),
      "GET /api/v1/folha/2026-12/atestados": () => ({
        status: 200,
        corpo: {
          competencia: "2026-12",
          versao: null,
          arquivos: [],
          faltando: [{ ocorrencia_id: "o-1", vinculo_id: "v-1", pessoa_id: "p-1", nome: "Alice Fictícia", inicio: "2026-12-08", fim: "2026-12-09" }],
        },
      }),
      "GET /api/v1/folha/2026-12/atestados.zip": () => ({ status: 422, corpo: { erro: "sem_atestados", mensagem: "não há atestados" } }),
    });
    render(<App app={criarApp(createMemoryHistory({ initialEntries: ["/folha?competencia=2026-12"] }))} />);
    const faltando = await screen.findByRole("region", { name: "Atestados sem documento" });
    expect(within(faltando).getByRole("link", { name: "Alice Fictícia · 08/12 a 09/12" })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Atestados (ZIP)" }));
    expect(await screen.findByText("não há atestados")).toBeInTheDocument();
  });

  it("menu: Folha do mês tem item próprio e é o único marcado na tela", async () => {
    await abrir();
    const menu = screen.getByRole("navigation", { name: "Principal" });
    expect(within(menu).getByRole("link", { name: /Folha do mês/ })).toHaveAttribute("aria-current", "page");
    expect(within(menu).getByRole("link", { name: /Benefícios do mês/ })).not.toHaveAttribute("aria-current");
  });

  it("Rubricas da folha: muda rótulo, código e ordem e grava as seis colunas", async () => {
    const user = userEvent.setup();
    const b = criarBancoFolha();
    servidorFalso(rotasFolha(b));
    render(<App app={criarApp(createMemoryHistory({ initialEntries: ["/folha?competencia=2026-12&config=rubricas"] }))} />);
    const lista = await screen.findByRole("list", { name: "Colunas da folha" });
    await user.clear(within(lista).getByLabelText("Rótulo da coluna 1"));
    await user.click(screen.getByRole("button", { name: "Salvar" }));
    expect(await screen.findByText("Informe o rótulo.")).toBeInTheDocument();
    await user.type(within(lista).getByLabelText("Rótulo da coluna 1"), "Noturno novo");
    await user.clear(within(lista).getByLabelText("Código de Noturno novo"));
    await user.click(within(lista).getByRole("button", { name: "Descer Noturno novo" }));
    await user.click(screen.getByRole("button", { name: "Salvar" }));
    await waitFor(() => expect(b.colunas[1]).toEqual({ medida: "adicional_noturno", rotulo: "Noturno novo", codigo: null }));
    expect(b.colunas).toHaveLength(6);
  });
});
