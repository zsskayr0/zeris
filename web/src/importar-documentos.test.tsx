// F4, fatia 1: "A classificar" em massa por pasta (prévia, desfazer, Alt+setas), Importações e o cruzamento.
import { createMemoryHistory } from "@tanstack/react-router";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { App, criarApp } from "@/app";
import { criarBancoImportados, rotasImportados } from "@/teste/importar-documentos-ficticio";
import { servidorFalso } from "@/teste/servidor";

function abrir(caminho: string) {
  const b = criarBancoImportados();
  servidorFalso(rotasImportados(b));
  render(<App app={criarApp(createMemoryHistory({ initialEntries: [caminho] }))} />);
  return b;
}

// A fila é virtualizada e no jsdom não há altura para montar linhas: aqui todas são montadas.
vi.mock("@tanstack/react-virtual", () => ({
  useVirtualizer: ({ count, estimateSize }: { count: number; estimateSize: (i: number) => number }) => ({
    getTotalSize: () => count * 64,
    getVirtualItems: () => Array.from({ length: count }, (_, index) => ({ index, key: index, start: index * 64, size: estimateSize(index) })),
  }),
}));

const fila = () => screen.findByRole("list", { name: "Fila" });

describe("A classificar por pasta", () => {
  it("Aceitar sugestões da pasta: prévia, desmarcar, aplicar e desfazer", async () => {
    const user = userEvent.setup();
    const b = abrir("/documentos/a-classificar");
    const lista = await fila();
    await user.click(within(lista).getAllByRole("button", { name: "Aceitar sugestões" })[0]!);
    const dlg = await screen.findByRole("dialog", { name: "Aceitar sugestões" });
    await within(dlg).findByText("contrato.pdf");
    await user.click(within(dlg).getByRole("checkbox", { name: /contrato\.pdf/ }));
    await user.click(within(dlg).getByRole("button", { name: "Aceitar 1" }));
    expect(await screen.findByText("1 documento classificado.")).toBeInTheDocument();
    expect(b.aceitos).toEqual([{ id: "d-1", versao: 1 }]);
    await waitFor(() => expect(within(lista).queryByText("atestado março.pdf")).not.toBeInTheDocument());
    await user.click(screen.getByRole("button", { name: "Desfazer" }));
    expect(await screen.findByText("Desfeito.")).toBeInTheDocument();
    expect(b.desfeitos).toEqual(["lt-1"]);
    await waitFor(() => expect(within(lista).getByText("atestado março.pdf")).toBeInTheDocument());
  });

  it("mostra o aviso e quantos ficam sem sugestão; marcar a pasta seleciona todos", async () => {
    const user = userEvent.setup();
    abrir("/documentos/a-classificar");
    const lista = await fila();
    await user.click(within(lista).getByRole("checkbox", { name: "Selecionar a pasta Alice" }));
    expect(screen.getByText("2 selecionados")).toBeInTheDocument();
    await user.click(within(lista).getAllByRole("button", { name: "Aceitar sugestões" })[0]!);
    const dlg = await screen.findByRole("dialog", { name: "Aceitar sugestões" });
    expect(await within(dlg).findByText(/exige validade/)).toBeInTheDocument();
    await user.click(within(dlg).getByRole("button", { name: "Cancelar" }));
    await user.click(within(lista).getAllByRole("button", { name: "Aceitar sugestões" })[1]!);
    const outro = await screen.findByRole("dialog", { name: "Aceitar sugestões" });
    expect(await within(outro).findByText("1 sem sugestão")).toBeInTheDocument();
    expect(within(outro).getByRole("button", { name: "Aceitar 0" })).toBeDisabled();
  });

  it("Alt+↓ anda na fila sem classificar", async () => {
    const user = userEvent.setup();
    abrir("/documentos/a-classificar");
    const lista = await fila();
    await user.keyboard("{Alt>}{ArrowDown}{/Alt}");
    await waitFor(() => expect(within(lista).getByRole("button", { current: true })).toHaveTextContent("contrato.pdf"));
  });
});

describe("Importações e cruzamento", () => {
  it("lista o lote com o progresso e o relatório", async () => {
    const user = userEvent.setup();
    abrir("/documentos/importacoes");
    const lote = await screen.findByRole("button", { name: /Drive fictício/ });
    expect(screen.getByText("2 de 5")).toBeInTheDocument();
    await user.click(lote);
    expect(screen.getByText("Alice/planilha.xlsx")).toBeInTheDocument();
    expect(screen.getByText("Sem pessoa")).toBeInTheDocument();
  });

  it("atestado sem ocorrência: cria a ocorrência, liga e some da lista", async () => {
    const user = userEvent.setup();
    const b = abrir("/documentos/cruzamento");
    const lista = await screen.findByRole("list", { name: "Atestados sem ocorrência" });
    await user.click(within(lista).getByRole("button", { name: "Criar ocorrência" }));
    const dlg = await screen.findByRole("dialog", { name: "Criar ocorrência" });
    await waitFor(() => expect(within(dlg).getByRole("button", { name: "Criar" })).toBeEnabled());
    await user.click(within(dlg).getByRole("button", { name: "Criar" }));
    expect(await screen.findByText("Tudo ligado.")).toBeInTheDocument();
    expect(b.ocorrencias[0]).toMatchObject({ pessoa_id: "p-1", tipo_id: "t-atestado", inicio: "2026-11-05" });
    expect(b.ligados).toEqual([{ documento: "d-9", ocorrencia: "o-novo" }]);
  });

  it("documento sem data: não preenche com a data do arquivo e pede a data", async () => {
    const user = userEvent.setup();
    const b = abrir("/documentos/cruzamento");
    b.semData = true;
    await user.click(await screen.findByRole("button", { name: "Criar ocorrência" }));
    const dlg = await screen.findByRole("dialog", { name: "Criar ocorrência" });
    expect(within(dlg).getByRole("textbox", { name: "De" })).toHaveValue("");
    expect(within(dlg).getByRole("button", { name: "Criar" })).toBeDisabled();
  });

  it("ocorrência sem atestado: anexa um documento da pessoa", async () => {
    const user = userEvent.setup();
    const b = abrir("/documentos/cruzamento");
    await user.click(await screen.findByRole("radio", { name: /^Ocorrências sem atestado/ }));
    await user.click(await screen.findByRole("button", { name: "Anexar documento" }));
    const dlg = await screen.findByRole("dialog", { name: "Anexar documento" });
    await user.click(await within(dlg).findByRole("button", { name: "Anexar atestado bruno.pdf" }));
    expect(await screen.findByText("Tudo ligado.")).toBeInTheDocument();
    expect(b.ligados).toEqual([{ documento: "d-8", ocorrencia: "o-9" }]);
  });
});
