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
});
