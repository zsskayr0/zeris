// F3, fatia 4: pacote Onvio (tabela, copiar célula/coluna/datas, lançado, meia tela com ↓).
import { createMemoryHistory } from "@tanstack/react-router";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { App, criarApp } from "@/app";
import { criarBancoOnvio, criarComplemento, rotasOnvio } from "@/teste/onvio-ficticio";
import { servidorFalso } from "@/teste/servidor";

async function abrir() {
  const user = userEvent.setup();
  const copiar = vi.spyOn(navigator.clipboard, "writeText");
  const b = criarBancoOnvio();
  servidorFalso(rotasOnvio(b));
  render(<App app={criarApp(createMemoryHistory({ initialEntries: ["/beneficios/onvio?competencia=2026-12"] }))} />);
  const tabela = await screen.findByRole("table", { name: /Lançamento de rubricas/ });
  return { user, copiar, b, tabela };
}

describe("Pacote Onvio", () => {
  it("retificada depois de enviada: a aba Complemento mostra só o que mudou e a diferença é o que se copia", async () => {
    const user = userEvent.setup();
    const copiar = vi.spyOn(navigator.clipboard, "writeText");
    const marcas: number[] = [];
    const complemento = criarComplemento();
    servidorFalso(rotasOnvio(criarBancoOnvio(), { complemento, marcas }));
    render(<App app={criarApp(createMemoryHistory({ initialEntries: ["/beneficios/onvio?competencia=2026-12"] }))} />);
    await user.click(await screen.findByRole("radio", { name: "Complemento" }));
    const tabela = await screen.findByRole("table", { name: /^Complemento/ });
    expect(within(tabela).getAllByRole("row")).toHaveLength(2);
    expect(within(tabela).getByText("014:00 → 007:00")).toBeInTheDocument();
    expect(within(tabela).getByText("+ 12/12/2026")).toBeInTheDocument();
    await user.click(within(tabela).getByRole("button", { name: "Copiar 25 de ALICE FICTÍCIA: -007:00" }));
    expect(copiar).toHaveBeenLastCalledWith("-007:00");
    await user.click(within(tabela).getByRole("button", { name: "Copiar as datas das faltas de ALICE FICTÍCIA" }));
    expect(copiar).toHaveBeenLastCalledWith("12/12/2026");
    await user.click(within(tabela).getByRole("checkbox", { name: "Lançado no Onvio: ALICE FICTÍCIA" }));
    await waitFor(() => expect(marcas).toEqual([2]));
  });

  it("sem retificação depois do envio não há aba", async () => {
    await abrir();
    expect(screen.queryByRole("radio", { name: "Complemento" })).not.toBeInTheDocument();
  });

  it("colunas na ordem do Onvio, rascunho avisado e cópia por célula, coluna e datas", async () => {
    const { user, copiar, tabela } = await abrir();
    const cabecalhos = within(tabela).getAllByRole("columnheader").map((c) => c.textContent);
    expect(cabecalhos.map((c) => c!.match(/^\d+/)?.[0]).filter(Boolean)).toEqual(["25", "200", "8792", "8069", "160", "326"]);
    expect(screen.getByText("Rascunho")).toBeInTheDocument();
    await user.click(within(tabela).getByRole("button", { name: "Copiar 25 de ALICE FICTÍCIA: 014:00" }));
    expect(copiar).toHaveBeenLastCalledWith("014:00");
    await user.click(within(tabela).getByRole("button", { name: "Copiar a coluna 160" }));
    expect(copiar).toHaveBeenLastCalledWith("\n012:00");
    await user.click(within(tabela).getByRole("button", { name: "Copiar as datas das faltas de ALICE FICTÍCIA" }));
    expect(copiar).toHaveBeenLastCalledWith("08/12/2026\n10/12/2026");
    await user.click(within(tabela).getByRole("button", { name: /^Como chegou: 25/ }));
    expect(await screen.findByText("02/12/2026")).toBeInTheDocument();
  });

  it("marca lançado; meia tela e ↓ passam para a próxima linha", async () => {
    const { user, b, tabela } = await abrir();
    await user.click(within(tabela).getByRole("checkbox", { name: "Lançado no Onvio: ALICE FICTÍCIA" }));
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
});
