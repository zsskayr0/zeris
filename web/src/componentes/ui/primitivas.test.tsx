// Primitivas v2 (D26): nada nativo do navegador aparece; teclado e leitor de tela funcionam.
import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";
import { ProvedorAvisos, useAvisar } from "@/componentes/ui/avisos";
import { Interruptor } from "@/componentes/ui/interruptor";
import { ItemLista, Lista } from "@/componentes/ui/lista";
import { normalizarBusca, Seletor } from "@/componentes/ui/seletor";

const CORES = [
  { valor: "agua", rotulo: "Água" },
  { valor: "jade", rotulo: "Jade" },
  { valor: "limao", rotulo: "Limão" },
  { valor: "mar", rotulo: "Mar" },
] as const;

function SeletorTeste({ busca }: { busca?: boolean }) {
  const [v, setV] = useState<(typeof CORES)[number]["valor"]>("jade");
  return (
    <>
      <Seletor rotulo="Cor" opcoes={CORES} valor={v} aoMudar={setV} busca={busca} />
      <output>{v}</output>
    </>
  );
}

describe("Seletor", () => {
  it("abre uma lista própria (sem <select>), escolhe pelo teclado e devolve o foco", async () => {
    const u = userEvent.setup();
    const { container } = render(<SeletorTeste />);
    expect(container.querySelector("select")).toBeNull();
    const botao = screen.getByRole("button", { name: "Cor: Jade" });
    await u.click(botao);
    const lista = screen.getByRole("listbox", { name: "Cor" });
    expect(within(lista).getByRole("option", { name: "Jade" })).toHaveAttribute("aria-selected", "true");
    await u.keyboard("{ArrowDown}{Enter}");
    expect(screen.queryByRole("listbox")).toBeNull();
    expect(screen.getByRole("button", { name: "Cor: Limão" })).toHaveFocus();
    expect(screen.getByText("limao", { selector: "output" })).toBeInTheDocument();
  });

  it("busca sem acento e Esc fecha sem mudar", async () => {
    const u = userEvent.setup();
    render(<SeletorTeste busca />);
    await u.click(screen.getByRole("button", { name: "Cor: Jade" }));
    await u.keyboard("agu");
    expect(screen.getAllByRole("option").map((o) => o.textContent)).toEqual(["Água"]);
    await u.keyboard("{Escape}");
    expect(screen.queryByRole("listbox")).toBeNull();
    expect(screen.getByText("jade", { selector: "output" })).toBeInTheDocument();
  });

  it("normaliza a busca", () => {
    expect(normalizarBusca("João Ação")).toBe("joao acao");
  });
});

function Avisador() {
  const avisar = useAvisar();
  return (
    <>
      <button type="button" onClick={() => avisar("Link copiado.")}>
        ok
      </button>
      <button type="button" onClick={() => avisar("Falhou.", "perigo")}>
        erro
      </button>
    </>
  );
}

describe("avisos", () => {
  it("anuncia, some sozinho e o erro fica até fechar", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      const u = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
      render(
        <ProvedorAvisos>
          <Avisador />
        </ProvedorAvisos>,
      );
      await u.click(screen.getByRole("button", { name: "ok" }));
      expect(screen.getByRole("status")).toHaveTextContent("Link copiado.");
      await u.click(screen.getByRole("button", { name: "erro" }));
      expect(screen.getByRole("alert")).toHaveTextContent("Falhou.");
      act(() => vi.advanceTimersByTime(5000));
      expect(screen.queryByRole("status")).toBeNull();
      expect(screen.getByRole("alert")).toBeInTheDocument();
      await u.click(screen.getByRole("button", { name: "Fechar aviso" }));
      act(() => vi.advanceTimersByTime(300));
      expect(screen.queryByRole("alert")).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("Interruptor", () => {
  it("é um switch com nome e alterna", async () => {
    const u = userEvent.setup();
    const aoMudar = vi.fn();
    render(<Interruptor rotulo="Menu recolhido" ligado={false} aoMudar={aoMudar} />);
    const s = screen.getByRole("switch", { name: "Menu recolhido" });
    expect(s).toHaveAttribute("aria-checked", "false");
    await u.click(s);
    expect(aoMudar).toHaveBeenCalledWith(true);
  });
});

type Pessoa = { id: string; nome: string; ativo: boolean };
const PESSOAS: Pessoa[] = [
  { id: "1", nome: "Ana Sintética", ativo: true },
  { id: "2", nome: "Bruno Exemplo", ativo: false },
  { id: "3", nome: "Cláudia Teste", ativo: true },
];

describe("Lista", () => {
  function desenhar(itens: Pessoa[] | undefined, carregando = false) {
    return render(
      <Lista
        rotulo="Pessoas"
        itens={itens}
        chave={(p) => p.id}
        textoBusca={(p) => p.nome}
        filtros={[{ id: "inativos", rotulo: "Inativos", aceita: (p) => !p.ativo }]}
        carregando={carregando}
        vazio={<p>Ninguém ainda.</p>}
      >
        {(p) => <ItemLista titulo={p.nome} />}
      </Lista>,
    );
  }

  it("busca sem acento, filtra e conta", async () => {
    const u = userEvent.setup();
    desenhar(PESSOAS);
    const lista = () => screen.getByRole("list", { name: "Pessoas" });
    expect(within(lista()).getAllByRole("listitem")).toHaveLength(3);
    await u.type(screen.getByRole("textbox", { name: "Buscar em Pessoas" }), "claudia");
    expect(within(lista()).getAllByRole("listitem").map((l) => l.textContent)).toEqual(["Cláudia Teste"]);
    expect(screen.getByText("1 de 3")).toBeInTheDocument();
    await u.click(screen.getByRole("button", { name: "Limpar busca" }));
    await u.click(screen.getByRole("button", { name: "Inativos" }));
    expect(screen.getByRole("button", { name: "Inativos" })).toHaveAttribute("aria-pressed", "true");
    expect(within(lista()).getAllByRole("listitem").map((l) => l.textContent)).toEqual(["Bruno Exemplo"]);
    await u.type(screen.getByRole("textbox", { name: "Buscar em Pessoas" }), "zzz");
    expect(screen.getByText("Nada encontrado para “zzz”.")).toBeInTheDocument();
  });

  it("mostra carregando e vazio próprios", () => {
    const { rerender } = desenhar(undefined, true);
    expect(screen.getByRole("list", { name: "Pessoas (carregando)" })).toHaveAttribute("aria-busy", "true");
    rerender(
      <Lista rotulo="Pessoas" itens={[]} chave={(p: Pessoa) => p.id} vazio={<p>Ninguém ainda.</p>}>
        {(p) => <ItemLista titulo={p.nome} />}
      </Lista>,
    );
    expect(screen.getByText("Ninguém ainda.")).toBeInTheDocument();
  });
});
