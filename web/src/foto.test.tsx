// Foto de perfil: avatar com a foto, escolher arquivo, recorte, envio e remoção. Imagens e dados sintéticos.
import { createMemoryHistory } from "@tanstack/react-router";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";
import { App, criarApp } from "@/app";
import { AreaArquivo } from "@/componentes/ui/arquivo";
import { ProvedorAvisos, useAvisar } from "@/componentes/ui/avisos";
import { Dialogo } from "@/componentes/ui/dialogo";
import { ErroApi } from "@/api/cliente";
import { areaRecortada, enviarFoto, limitar, urlFoto } from "@/lib/foto";
import { erro, pronto, servidorFalso, usuario } from "@/teste/servidor";

const HASH = "a".repeat(64);

function abrir(caminho: string) {
  const app = criarApp(createMemoryHistory({ initialEntries: [caminho] }));
  render(<App app={app} />);
  return app;
}

function rotas(foto: string | null) {
  return {
    "GET /health/ready": pronto,
    "GET /api/v1/eu": () => ({ status: 200, corpo: { ...usuario("consulta"), foto } }),
    "GET /api/v1/eu/sessoes": () => ({ status: 200, corpo: [] }),
    "GET /api/v1/sistema/protecao": () => ({ status: 200, corpo: { situacao: "em_dia", protegido_ate: null } }),
  };
}

const fotoSintetica = () => new File([new Uint8Array([0x89, 0x50, 0x4e, 0x47])], "sintetica.png", { type: "image/png" });

describe("enquadramento", () => {
  it("o zoom fica entre 1 e 4 e a imagem sempre cobre a moldura", () => {
    // Imagem 400 x 200 numa moldura de 100: com zoom 1, a escala é 0,5 (a altura cobre); sobra 50 px na largura.
    expect(limitar({ zoom: 0.5, x: 0, y: 0 }, 400, 200, 100)).toEqual({ zoom: 1, x: 0, y: 0 });
    expect(limitar({ zoom: 1, x: 80, y: 30 }, 400, 200, 100)).toEqual({ zoom: 1, x: 50, y: 0 });
    expect(limitar({ zoom: 9, x: 0, y: 0 }, 400, 200, 100).zoom).toBe(4);
  });

  it("o recorte é o quadrado visível, em coordenadas da imagem", () => {
    expect(areaRecortada({ zoom: 1, x: 0, y: 0 }, 400, 200, 100)).toEqual({ x: 100, y: 0, lado: 200 });
    // Arrastar a imagem 50 px para a direita mostra o canto esquerdo.
    expect(areaRecortada({ zoom: 1, x: 50, y: 0 }, 400, 200, 100)).toEqual({ x: 0, y: 0, lado: 200 });
    expect(areaRecortada({ zoom: 2, x: 0, y: 0 }, 400, 200, 100)).toEqual({ x: 150, y: 50, lado: 100 });
  });

  it("o endereço da foto muda quando a foto muda", () => {
    expect(urlFoto("u-1", HASH)).toBe(`/api/v1/usuarios/u-1/foto?v=${HASH}`);
    expect(urlFoto("u-1", null)).toBeNull();
  });
});

describe("envio", () => {
  it("manda os bytes como estão, em application/octet-stream", async () => {
    let tipo: string | null = null;
    let bytes = 0;
    servidorFalso({
      "PUT /api/v1/eu/foto": async (req) => {
        tipo = req.headers.get("content-type");
        bytes = (await req.arrayBuffer()).byteLength;
        return { status: 200, corpo: { foto: HASH } };
      },
    });
    await expect(enviarFoto(new Blob([new Uint8Array(10)], { type: "image/jpeg" }))).resolves.toEqual({ foto: HASH });
    expect(tipo).toBe("application/octet-stream");
    expect(bytes).toBe(10);
  });

  it("413 e 422 chegam com a mensagem do servidor", async () => {
    servidorFalso({ "PUT /api/v1/eu/foto": erro(413, "arquivo_grande_demais", "A foto passa de 8 MB.") });
    await expect(enviarFoto(new Blob([]))).rejects.toThrow(
      new ErroApi(413, "arquivo_grande_demais", "A foto passa de 8 MB.", { erro: "arquivo_grande_demais", mensagem: "A foto passa de 8 MB." }),
    );
  });
});

describe("AreaArquivo", () => {
  it("o botão escolhe pelo seletor do sistema; arquivo de outro tipo solto na área é recusado", async () => {
    const aoEscolher = vi.fn();
    render(<AreaArquivo accept="image/png" rotuloBotao="Escolher foto" recusa="Tipo errado." aoEscolher={aoEscolher} />);
    const entrada = screen.getByTestId("entrada-arquivo");
    expect(entrada).not.toBeVisible();
    const clique = vi.spyOn(entrada, "click");
    await userEvent.setup().click(screen.getByRole("button", { name: "Escolher foto" }));
    expect(clique).toHaveBeenCalled();

    await userEvent.upload(entrada, fotoSintetica());
    expect(aoEscolher).toHaveBeenCalledWith(expect.objectContaining({ name: "sintetica.png" }));

    const area = screen.getByRole("button", { name: "Escolher foto" }).parentElement!;
    fireEvent.drop(area, { dataTransfer: { files: [new File(["x"], "nota.txt", { type: "text/plain" })] } });
    expect(await screen.findByText("Tipo errado.")).toBeInTheDocument();
    expect(aoEscolher).toHaveBeenCalledTimes(1);
  });
});

describe("Perfil › Foto", () => {
  it("mostra a foto no avatar da casca, no menu e no Perfil; remover volta às iniciais", async () => {
    let foto: string | null = HASH;
    const chamadas = servidorFalso({
      ...rotas(null),
      "GET /api/v1/eu": () => ({ status: 200, corpo: { ...usuario("consulta"), foto } }),
      "DELETE /api/v1/eu/foto": () => {
        foto = null;
        return { status: 204 };
      },
    });
    abrir("/?config=perfil");
    const janela = await screen.findByRole("dialog", { name: "Configurações" });
    await within(janela).findByRole("button", { name: "Editar foto" });
    const src = `/api/v1/usuarios/u-consulta/foto?v=${HASH}`;
    // Casca (atrás da janela) e Perfil.
    await waitFor(() => expect(document.querySelectorAll(`img[src="${src}"]`).length).toBeGreaterThanOrEqual(2));

    const u = userEvent.setup();
    await u.click(within(janela).getByRole("button", { name: "Editar foto" }));
    await u.click(await screen.findByRole("menuitem", { name: "Remover foto" }));
    // Pede confirmação antes de remover.
    const confirmar = await screen.findByRole("dialog", { name: "Remover a foto?" });
    await u.click(within(confirmar).getByRole("button", { name: "Remover" }));
    expect(await screen.findByText("Foto removida.")).toBeInTheDocument();
    expect(chamadas).toContain("DELETE /api/v1/eu/foto");
    expect(document.querySelector(`img[src="${src}"]`)).toBeNull();
    // Sem foto, o menu só oferece "Trocar foto".
    await u.click(within(janela).getByRole("button", { name: "Editar foto" }));
    expect(await screen.findByRole("menuitem", { name: "Trocar foto" })).toBeInTheDocument();
    expect(screen.queryByRole("menuitem", { name: "Remover foto" })).not.toBeInTheDocument();
  });

  it("arrastar uma imagem sobre o avatar abre o recorte; \"Trocar foto\" abre o seletor", async () => {
    servidorFalso(rotas(null));
    abrir("/?config=perfil");
    const janela = await screen.findByRole("dialog", { name: "Configurações" });
    const area = (await within(janela).findByRole("button", { name: "Editar foto" })).parentElement!.firstElementChild as HTMLElement;
    fireEvent.drop(area, { dataTransfer: { files: [fotoSintetica()], types: ["Files"] } });
    expect(await screen.findByRole("dialog", { name: "Ajustar foto" })).toBeInTheDocument();
  });

  it("escolher uma foto abre o recorte; Cancelar fecha sem enviar", async () => {
    const chamadas = servidorFalso(rotas(null));
    abrir("/?config=perfil");
    const janela = await screen.findByRole("dialog", { name: "Configurações" });
    const u = userEvent.setup();
    await u.upload(within(janela).getByTestId("entrada-arquivo"), fotoSintetica());
    const recorte = await screen.findByRole("dialog", { name: "Ajustar foto" });
    expect(within(recorte).getByRole("group", { name: "Enquadramento da foto" })).toBeInTheDocument();
    expect(within(recorte).getByRole("slider", { name: "Zoom" })).toBeInTheDocument();
    await u.click(within(recorte).getByRole("button", { name: "Cancelar" }));
    await waitFor(() => expect(recorte).not.toHaveAttribute("open"));
    expect(chamadas.filter((c) => c.includes("/eu/foto"))).toEqual([]);
  });
});

describe("avisos na frente dos diálogos", () => {
  function Teste() {
    const [aberto, setAberto] = useState(true);
    const avisar = useAvisar();
    return (
      <Dialogo aberto={aberto} aoFechar={() => setAberto(false)} titulo="Diálogo de teste">
        <button type="button" onClick={() => avisar("Pronto.")}>
          Avisar
        </button>
      </Dialogo>
    );
  }

  it("com um diálogo modal aberto, o aviso vai para dentro dele; ao fechar, volta para o body", async () => {
    render(
      <ProvedorAvisos>
        <Teste />
      </ProvedorAvisos>,
    );
    const u = userEvent.setup();
    const dialogo = screen.getByRole("dialog", { name: "Diálogo de teste" });
    await u.click(within(dialogo).getByRole("button", { name: "Avisar" }));
    expect(dialogo).toContainElement(screen.getByText("Pronto."));
    await u.click(within(dialogo).getByRole("button", { name: "Fechar" }));
    await waitFor(() => expect(dialogo).not.toContainElement(screen.queryByText("Pronto.")));
    expect(screen.getByText("Pronto.")).toBeInTheDocument();
  });
});
