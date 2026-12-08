// Documentos (F1, fatia 3): data do EXIF lida no navegador, período do atestado, texto do "afeta" e a captura com estados
// honestos (progresso, sem conexão com a mesma chave ao tentar de novo, Consulta só envia). Só dados fictícios.
import { createMemoryHistory } from "@tanstack/react-router";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App, criarApp } from "@/app";
import { dataDoTextoExif, dataExif } from "@/lib/exif";
import { intervaloDoPeriodo, textoAfeta } from "@/telas/Capturar";
import { pronto, servidorFalso, usuario } from "@/teste/servidor";

/** JPEG mínimo com EXIF: SOI, APP1 "Exif" com IFD0 → ponteiro ExifIFD → DateTimeOriginal. */
function jpegComExif(data: string, le = true): ArrayBuffer {
  const tiff: number[] = [];
  const u16 = (v: number) => (le ? [v & 0xff, v >> 8] : [v >> 8, v & 0xff]);
  const u32 = (v: number) => (le ? [v & 0xff, (v >> 8) & 0xff, (v >> 16) & 0xff, v >>> 24] : [v >>> 24, (v >> 16) & 0xff, (v >> 8) & 0xff, v & 0xff]);
  // Cabeçalho (8) + IFD0 com 1 entrada (2+12+4=18) → ExifIFD em 26 com 1 entrada (18) → texto em 44.
  tiff.push(...(le ? [0x49, 0x49] : [0x4d, 0x4d]), ...u16(42), ...u32(8));
  tiff.push(...u16(1), ...u16(0x8769), ...u16(4), ...u32(1), ...u32(26), ...u32(0));
  tiff.push(...u16(1), ...u16(0x9003), ...u16(2), ...u32(20), ...u32(44), ...u32(0));
  tiff.push(...[...`${data}\0`].map((c) => c.charCodeAt(0)));
  const app1 = [0x45, 0x78, 0x69, 0x66, 0, 0, ...tiff];
  return new Uint8Array([0xff, 0xd8, 0xff, 0xe1, (app1.length + 2) >> 8, (app1.length + 2) & 0xff, ...app1, 0xff, 0xd9]).buffer;
}

describe("data do EXIF", () => {
  it("lê DateTimeOriginal de JPEG nas duas ordens de bytes", () => {
    expect(dataExif(jpegComExif("2026:12:07 14:03:11"))).toBe("2026-12-07");
    expect(dataExif(jpegComExif("2025:01:31 08:00:00", false))).toBe("2025-01-31");
  });
  it("sem EXIF, EXIF quebrado ou data impossível: null", () => {
    expect(dataExif(new Uint8Array([0xff, 0xd8, 0xff, 0xd9]).buffer)).toBeNull();
    expect(dataExif(new Uint8Array([1, 2, 3]).buffer)).toBeNull();
    expect(dataExif(jpegComExif("2026:02:30 10:00:00"))).toBeNull();
    expect(dataExif(jpegComExif("0000:00:00 00:00:00"))).toBeNull();
    expect(dataDoTextoExif("lixo")).toBeNull();
    // Truncado no meio do IFD: não lança.
    expect(dataExif(jpegComExif("2026:12:07 14:03:11").slice(0, 30))).toBeNull();
  });
});

describe("período e efeito do atestado", () => {
  it("Hoje, Ontem, 2 e 3 dias (a partir de hoje) e De…até", () => {
    const h = "2026-12-08";
    expect(intervaloDoPeriodo("hoje", h, null, null)).toEqual({ inicio: h, fim: h });
    expect(intervaloDoPeriodo("ontem", h, null, null)).toEqual({ inicio: "2026-12-07", fim: "2026-12-07" });
    expect(intervaloDoPeriodo("2", h, null, null)).toEqual({ inicio: h, fim: "2026-12-09" });
    expect(intervaloDoPeriodo("3", h, null, null)).toEqual({ inicio: h, fim: "2026-12-10" });
    expect(intervaloDoPeriodo("intervalo", h, "2026-12-01", "2026-12-03")).toEqual({ inicio: "2026-12-01", fim: "2026-12-03" });
    expect(intervaloDoPeriodo("intervalo", h, "2026-12-03", "2026-12-01")).toBeNull();
  });
  it("afeta N plantões com as datas, sem valores", () => {
    const dia = (data: string, tipo: "plantao" | "expediente") => ({ data, tipo });
    expect(textoAfeta({ n: 2, dias: [dia("2026-12-08", "plantao"), dia("2026-12-10", "plantao")] })).toBe("Afeta 2 plantões: 08/12 e 10/12.");
    expect(textoAfeta({ n: 1, dias: [dia("2026-12-08", "expediente")] })).toBe("Afeta 1 dia de expediente: 08/12.");
    expect(textoAfeta({ n: 0, dias: [] })).toBe("Pela escala, não afeta nenhum dia de trabalho.");
  });
});

/** XHR falso para o envio com progresso: cada `send` vira um item da fila e responde quando o teste mandar. */
class XhrFalso {
  static pedidos: XhrFalso[] = [];
  static modo: "ok" | "sem_rede" = "ok";
  upload = { onprogress: null as ((e: { lengthComputable: boolean; loaded: number; total: number }) => void) | null };
  onload: (() => void) | null = null;
  onerror: (() => void) | null = null;
  onabort: (() => void) | null = null;
  status = 0;
  responseText = "";
  withCredentials = false;
  open() {}
  setRequestHeader() {}
  abort() {}
  send(corpo: Blob) {
    XhrFalso.pedidos.push(this);
    queueMicrotask(() => {
      this.upload.onprogress?.({ lengthComputable: true, loaded: corpo.size / 2, total: corpo.size });
      if (XhrFalso.modo === "sem_rede") return this.onerror?.();
      this.status = 201;
      this.responseText = JSON.stringify({ sha256: `sha-${XhrFalso.pedidos.length}`, mime: corpo.type, tamanho: corpo.size, duplicata_de: [] });
      this.onload?.();
    });
  }
}

function abrir(papel: "direcao" | "consulta", caminho = "/capturar?modo=atestado") {
  XhrFalso.pedidos = [];
  XhrFalso.modo = "ok";
  vi.stubGlobal("XMLHttpRequest", XhrFalso);
  vi.stubGlobal("caches", { open: async () => ({ keys: async () => [], match: async () => undefined, delete: async () => true }) });
  const chaves: string[] = [];
  const corpos: unknown[] = [];
  servidorFalso({
    "GET /health/ready": pronto,
    "GET /api/v1/eu": () => ({ status: 200, corpo: { ...usuario(papel), foto: null } }),
    "GET /api/v1/sistema/protecao": () => ({ status: 200, corpo: { situacao: "em_dia", protegido_ate: null } }),
    "GET /api/v1/pessoas": () => ({
      status: 200,
      corpo: [
        { id: "p-1", nome: "Rita Fictícia", agendadas: [] },
        { id: "p-2", nome: "Ana Fictícia", agendadas: [] },
      ],
    }),
    "GET /api/v1/escala/:dia": (_r, { dia }) => ({
      status: 200,
      corpo: { dia, plantoes: [], expediente: { dia, dia_util: true, feriados: [], membros: [{ pessoa_id: "p-1", nome: "Rita Fictícia" }] } },
    }),
    "POST /api/v1/atestados": async (req) => {
      chaves.push(req.headers.get("Idempotency-Key") ?? "");
      corpos.push(await req.json());
      return {
        status: 201,
        corpo: { ocorrencia_id: "o-1", documento_id: "d-1", duplicata_de: [], afeta: { n: 1, dias: [{ data: "2026-12-08", tipo: "expediente" }] } },
      };
    },
    "POST /api/v1/documentos/a-classificar": async (req) => {
      corpos.push(await req.json());
      return { status: 201, corpo: { id: "d-2", duplicata_de: [] } };
    },
    "GET /api/v1/documentos/:id": () => ({ status: 200, corpo: { selo_backup: { protegido: false, protegido_em: null, texto: "Salvo, ainda não protegido" } } }),
  });
  render(<App app={criarApp(createMemoryHistory({ initialEntries: [caminho] }))} />);
  return { chaves, corpos };
}

afterEach(() => vi.unstubAllGlobals());

describe("captura", () => {
  it("sem conexão: a foto fica, diz isso, e Tentar de novo usa a mesma chave", async () => {
    const user = userEvent.setup();
    const { chaves, corpos } = abrir("direcao");
    await screen.findByRole("heading", { name: "Atestado" });
    await user.upload(screen.getAllByTestId("entrada-arquivo")[0]!, new File(["foto"], "camera.jpg", { type: "image/jpeg" }));
    await user.click(await screen.findByRole("button", { name: "Rita Fictícia" }));
    await user.click(screen.getByRole("radio", { name: "2 dias" }));

    XhrFalso.modo = "sem_rede";
    await user.click(screen.getByRole("button", { name: "Salvar" }));
    expect(await screen.findByText("Não enviado: sem conexão.")).toBeInTheDocument();
    expect(screen.getByText(/A foto continua aqui; não feche esta tela\./)).toBeInTheDocument();
    expect(screen.getByText("1 página")).toBeInTheDocument();
    expect(chaves).toEqual([]);

    XhrFalso.modo = "ok";
    await user.click(screen.getByRole("button", { name: "Tentar de novo" }));
    expect(await screen.findByText("Guardado ✓")).toBeInTheDocument();
    expect(screen.getByText("Afeta 1 dia de expediente: 08/12.")).toBeInTheDocument();
    expect(await screen.findByText("Salvo, ainda não protegido")).toBeInTheDocument();
    expect(corpos[0]).toMatchObject({ pessoa_id: "p-1", arquivos: [{ sha256: "sha-2", nome_original: "camera.jpg" }], origem: "celular" });
    expect(chaves).toHaveLength(1);
  });

  it("sem pessoa, Salvar pede a pessoa e nada é enviado", async () => {
    const user = userEvent.setup();
    abrir("direcao");
    await screen.findByRole("heading", { name: "Atestado" });
    await user.upload(screen.getAllByTestId("entrada-arquivo")[0]!, new File(["foto"], "camera.jpg", { type: "image/jpeg" }));
    await user.click(await screen.findByRole("button", { name: "Salvar" }));
    expect(screen.getByText("Escolha a pessoa.")).toBeInTheDocument();
    expect(XhrFalso.pedidos).toHaveLength(0);
  });

  it("Só guardar o documento: várias páginas viram um documento a classificar", async () => {
    const user = userEvent.setup();
    const { corpos } = abrir("direcao", "/capturar");
    await screen.findByRole("heading", { name: "Enviar documento" });
    await user.upload(screen.getAllByTestId("entrada-arquivo")[1]!, [
      new File(["a"], "pag1.png", { type: "image/png" }),
      new File(["b"], "pag2.png", { type: "image/png" }),
    ]);
    await user.click(await screen.findByRole("button", { name: "Só guardar o documento" }));
    expect(await screen.findByText("Guardado ✓")).toBeInTheDocument();
    expect(corpos[0]).toMatchObject({ arquivo_sha256: "sha-1", nome_original: "pag1.png", mais_paginas: [{ sha256: "sha-2", nome_original: "pag2.png" }], origem: "upload" });
  });

  it("Consulta: só Enviar, sem pessoa nem período", async () => {
    const user = userEvent.setup();
    const { corpos } = abrir("consulta", "/capturar");
    await screen.findByRole("heading", { name: "Enviar documento" });
    await user.upload(screen.getAllByTestId("entrada-arquivo")[0]!, new File(["foto"], "ficha.jpg", { type: "image/jpeg" }));
    expect(screen.queryByText("De quem é?")).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Salvar" })).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Enviar" }));
    expect(await screen.findByText("A Direção ou o Administrativo vão classificar.")).toBeInTheDocument();
    expect(corpos[0]).toMatchObject({ arquivo_sha256: "sha-1", origem: "celular" });
  });

  it("Consulta que abre Documentos vai para a captura, e o menu só tem Enviar documento", async () => {
    abrir("consulta", "/documentos");
    expect(await screen.findByRole("heading", { name: "Enviar documento" })).toBeInTheDocument();
    const menu = screen.getByRole("navigation", { name: "Principal" });
    expect(menu).toHaveTextContent("Enviar documento");
    expect(menu).not.toHaveTextContent("Documentos");
  });
});
