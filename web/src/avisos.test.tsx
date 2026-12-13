// Avisos (toast): ficam na camada de cima (o diálogo modal aberto, senão o body) e sobrevivem ao diálogo que fecha,
// desmonta ou remonta junto com o aviso.
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { describe, expect, it } from "vitest";
import { ProvedorAvisos, useAvisar } from "@/componentes/ui/avisos";
import { Dialogo } from "@/componentes/ui/dialogo";

function Tela() {
  const avisar = useAvisar();
  const [aberto, setAberto] = useState(true);
  const [versao, setVersao] = useState(0);
  return aberto ? (
    <div key={versao}>
      <Dialogo aberto titulo="Janela" aoFechar={() => setAberto(false)}>
        <button
          type="button"
          onClick={() => {
            avisar("Remontado.");
            setVersao((v) => v + 1);
          }}
        >
          Remontar
        </button>
        <button
          type="button"
          onClick={() => {
            avisar("Fechado.");
            setAberto(false);
          }}
        >
          Desmontar
        </button>
      </Dialogo>
    </div>
  ) : (
    <p>Sem janela</p>
  );
}

/** O aviso está no documento e, se dentro de um diálogo, num diálogo aberto e ligado ao documento. */
function naCamadaCerta(texto: string) {
  const aviso = screen.getByText(texto);
  expect(aviso.isConnected).toBe(true);
  const dialogo = aviso.closest("dialog");
  if (dialogo) expect(dialogo.open).toBe(true);
}

describe("avisos", () => {
  it("o aviso dado junto com a remontagem ou o fim do diálogo continua visível", async () => {
    const user = userEvent.setup();
    render(
      <ProvedorAvisos>
        <Tela />
      </ProvedorAvisos>,
    );
    await user.click(screen.getByRole("button", { name: "Remontar" }));
    await waitFor(() => naCamadaCerta("Remontado."));
    expect(screen.getByText("Remontado.").closest("dialog")).not.toBeNull(); // na janela nova, clicável

    await user.click(screen.getByRole("button", { name: "Desmontar" }));
    await screen.findByText("Sem janela");
    await waitFor(() => naCamadaCerta("Fechado."));
    expect(screen.getByText("Fechado.").closest("dialog")).toBeNull();
    naCamadaCerta("Remontado.");
  });

  it("um diálogo que abre por cima de um aviso vivo não o leva para dentro (cobriria os botões)", async () => {
    const user = userEvent.setup();
    function Outra() {
      const avisar = useAvisar();
      const [aberto, setAberto] = useState(false);
      return (
        <>
          <button type="button" onClick={() => avisar("Salvo.")}>
            Salvar
          </button>
          <button type="button" onClick={() => setAberto(true)}>
            Abrir
          </button>
          <Dialogo aberto={aberto} titulo="Confirmar" aoFechar={() => setAberto(false)}>
            <button type="button">Cancelar</button>
          </Dialogo>
        </>
      );
    }
    render(
      <ProvedorAvisos>
        <Outra />
      </ProvedorAvisos>,
    );
    await user.click(screen.getByRole("button", { name: "Salvar" }));
    await screen.findByText("Salvo.");
    await new Promise((r) => setTimeout(r, 1100)); // passa a janela da remontagem
    await user.click(screen.getByRole("button", { name: "Abrir" }));
    await screen.findByRole("dialog", { name: "Confirmar" });
    await new Promise((r) => setTimeout(r, 50));
    expect(screen.getByText("Salvo.").closest("dialog")).toBeNull();
  });
});
