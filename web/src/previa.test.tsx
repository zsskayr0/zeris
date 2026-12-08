// Prévia de documentos (F1, fatia 3; ADR 0003): o protocolo com a página isolada e os controles na página-mãe.
// O desenho em si (pdf.js, docx-preview, canvas) roda no iframe e é conferido no navegador real (e2e). Só dados fictícios.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { Previa } from "@/componentes/documentos/Previa";
import { girar, lerDaPrevia, proximoZoom, tipoDePrevia } from "@/previa/protocolo";

const DOCX = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

describe("protocolo da prévia", () => {
  it("o que tem prévia: PDF, imagens comuns e DOCX; HEIC e o resto não", () => {
    expect(tipoDePrevia("application/pdf")).toBe("pdf");
    expect(tipoDePrevia("image/jpeg")).toBe("imagem");
    expect(tipoDePrevia("image/png; charset=binary")).toBe("imagem");
    expect(tipoDePrevia("image/webp")).toBe("imagem");
    expect(tipoDePrevia(DOCX)).toBe("docx");
    expect(tipoDePrevia("image/heic")).toBe("indisponivel");
    expect(tipoDePrevia("image/heif")).toBe("indisponivel");
    expect(tipoDePrevia("application/zip")).toBe("indisponivel");
  });

  it("zoom em passos, girar em 90°", () => {
    expect(proximoZoom(1, 1)).toBe(1.25);
    expect(proximoZoom(1, -1)).toBe(0.75);
    expect(proximoZoom(4, 1)).toBe(4);
    expect(proximoZoom(0.5, -1)).toBe(0.5);
    expect(girar(270)).toBe(0);
  });

  it("mensagens da prévia têm a forma conferida (ela roda código de terceiros)", () => {
    expect(lerDaPrevia({ tipo: "aberta", paginas: 3 })).toEqual({ tipo: "aberta", paginas: 3 });
    expect(lerDaPrevia({ tipo: "aberta", paginas: "3" })).toBeNull();
    expect(lerDaPrevia({ tipo: "aberta", paginas: 0 })).toBeNull();
    expect(lerDaPrevia({ tipo: "erro", motivo: "<script>" })).toEqual({ tipo: "erro", motivo: "falha" });
    expect(lerDaPrevia({ tipo: "navegar", url: "https://exemplo.invalid" })).toBeNull();
    expect(lerDaPrevia("pronta")).toBeNull();
  });
});

function montar(mime: string, resposta: () => Response = () => new Response(new Uint8Array([37, 80, 68, 70]), { headers: { "content-type": mime } })) {
  const fetchFalso = vi.fn(async () => resposta());
  vi.stubGlobal("fetch", fetchFalso);
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <Previa documentoId="doc-1" versao={2} mime={mime} nome="Atestado fictício" />
    </QueryClientProvider>,
  );
  return fetchFalso;
}

/** O iframe e o que a página-mãe manda para ele. */
function quadro() {
  const iframe = document.querySelector("iframe")!;
  const enviar = vi.spyOn(iframe.contentWindow!, "postMessage").mockImplementation(() => undefined);
  const daPrevia = (data: unknown, source: MessageEventSource | null = iframe.contentWindow) =>
    act(() => {
      window.dispatchEvent(new MessageEvent("message", { data, source }));
    });
  return { iframe, enviar, daPrevia };
}

describe("prévia", () => {
  it("HEIC: 'Prévia indisponível' e Baixar, sem buscar o arquivo", () => {
    const f = montar("image/heic");
    expect(screen.getByText("Prévia indisponível")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Baixar Atestado fictício" })).toHaveAttribute("href", "/api/v1/documentos/doc-1/arquivo?versao=2&baixar=true");
    expect(document.querySelector("iframe")).toBeNull();
    expect(f).not.toHaveBeenCalled();
  });

  it("PDF: o iframe é isolado; os bytes vão quando ele avisa que está pronto; os controles mudam a vista", async () => {
    const user = userEvent.setup();
    const f = montar("application/pdf");
    const { iframe, enviar, daPrevia } = quadro();
    expect(iframe).toHaveAttribute("sandbox", "allow-scripts");
    expect(iframe).toHaveAttribute("src", "/previa.html");
    expect(f).toHaveBeenCalledWith("/api/v1/documentos/doc-1/arquivo?versao=2", { credentials: "same-origin" });
    await vi.waitFor(() => expect(f).toHaveBeenCalled());
    // Mensagem de outra janela é ignorada.
    daPrevia({ tipo: "pronta" }, window);
    expect(enviar).not.toHaveBeenCalled();
    daPrevia({ tipo: "pronta" });
    await vi.waitFor(() => expect(enviar).toHaveBeenCalledTimes(1));
    const [abrir, alvo, transferidos] = enviar.mock.calls[0]! as unknown as [{ tipo: string; bytes: ArrayBuffer; mime: string }, string, ArrayBuffer[]];
    expect(abrir).toMatchObject({ tipo: "abrir", mime: "application/pdf", vista: { pagina: 1, rotacao: 0, zoom: 1 } });
    expect(new Uint8Array(abrir.bytes)).toEqual(new Uint8Array([37, 80, 68, 70]));
    expect(alvo).toBe("*");
    expect(transferidos).toEqual([abrir.bytes]);

    daPrevia({ tipo: "aberta", paginas: 2 });
    expect(await screen.findByText("pág. 1/2")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Próxima página" }));
    await user.click(screen.getByRole("button", { name: "Girar 90°" }));
    await user.click(screen.getByRole("button", { name: "Aumentar" }));
    expect(screen.getByText("125%")).toBeInTheDocument();
    expect(enviar).toHaveBeenLastCalledWith({ tipo: "vista", vista: { pagina: 2, rotacao: 90, zoom: 1.25 } }, "*", []);
    expect(screen.getByRole("button", { name: "Próxima página" })).toBeDisabled();
    await user.click(screen.getByRole("button", { name: "Ver a folha inteira" }));
    expect(screen.getByText("100%")).toBeInTheDocument();
  });

  it("DOCX: sem Girar (texto reflui)", async () => {
    montar(DOCX);
    const { daPrevia } = quadro();
    daPrevia({ tipo: "pronta" });
    daPrevia({ tipo: "aberta", paginas: 1 });
    expect(await screen.findByRole("toolbar", { name: "Controles da prévia" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Girar 90°" })).not.toBeInTheDocument();
    expect(screen.queryByText(/pág\./)).not.toBeInTheDocument();
  });

  it("arquivo que não abre na prévia: indisponível, com Baixar", async () => {
    montar("image/png");
    const { daPrevia } = quadro();
    daPrevia({ tipo: "pronta" });
    daPrevia({ tipo: "erro", motivo: "falha" });
    expect(await screen.findByText("Prévia indisponível")).toBeInTheDocument();
    expect(screen.getByText(/pode estar danificado/)).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Baixar Atestado fictício" })).toBeInTheDocument();
  });

  it("documento que o papel não vê (404): diz o motivo e não mostra quadro", async () => {
    montar("application/pdf", () => new Response(JSON.stringify({ erro: "nao_encontrado", mensagem: "Documento não encontrado." }), { status: 404 }));
    expect(await screen.findByText("Documento não encontrado.")).toBeInTheDocument();
    expect(document.querySelector("iframe")).toBeNull();
  });
});
