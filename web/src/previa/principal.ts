// Página da prévia (previa.html), dentro do `iframe sandbox="allow-scripts"`: origem opaca, sem rede para a API.
// Recebe os bytes do arquivo da página-mãe e desenha: PDF com pdf.js (sem worker, sem eval), imagem num canvas
// (respeitando a orientação do EXIF) e DOCX com docx-preview. pdf.js e docx-preview só carregam quando preciso.
import "./previa.css";
import { type DaPrevia, type ParaPrevia, type TipoPrevia, tipoDePrevia, type Vista } from "./protocolo";

const raiz = document.getElementById("previa")!;
const mae = window.parent;

function avisar(m: DaPrevia) {
  // A página-mãe confere a origem pelo `source`; a prévia tem origem opaca e não sabe a da mãe.
  mae.postMessage(m, "*");
}

type Aberto =
  | { tipo: "pdf"; doc: import("pdfjs-dist").PDFDocumentProxy }
  | { tipo: "imagem"; bitmap: ImageBitmap }
  | { tipo: "docx"; paginas: HTMLElement[] };

let aberto: Aberto | null = null;
let vista: Vista = { pagina: 1, rotacao: 0, zoom: 1 };
let tarefa: { cancel(): void } | null = null;
let geracao = 0;

/** Escala que cabe inteira na área (zoom 1 = a folha toda à vista; maior que 1, rola). */
const caber = (w: number, h: number) => Math.min((Math.max(200, raiz.clientWidth - 32)) / w, Math.max(200, window.innerHeight - 32) / h);

function canvasNovo(w: number, h: number) {
  const dpr = window.devicePixelRatio || 1;
  const c = document.createElement("canvas");
  c.width = Math.round(w * dpr);
  c.height = Math.round(h * dpr);
  c.style.width = `${Math.round(w)}px`;
  c.style.height = `${Math.round(h)}px`;
  c.className = "folha";
  return { c, dpr };
}

async function desenhar() {
  const minha = ++geracao;
  if (!aberto) return;
  if (aberto.tipo === "docx") {
    raiz.style.setProperty("--zoom", String(vista.zoom));
    aberto.paginas[vista.pagina - 1]?.scrollIntoView({ block: "start" });
    return;
  }
  let canvas: HTMLCanvasElement;
  if (aberto.tipo === "pdf") {
    tarefa?.cancel();
    const pagina = await aberto.doc.getPage(Math.min(vista.pagina, aberto.doc.numPages));
    if (minha !== geracao) return;
    const base = pagina.getViewport({ scale: 1, rotation: vista.rotacao });
    const escala = caber(base.width, base.height) * vista.zoom;
    const vp = pagina.getViewport({ scale: escala, rotation: vista.rotacao });
    const { c, dpr } = canvasNovo(vp.width, vp.height);
    const t = pagina.render({ canvas: c, viewport: vp, transform: dpr === 1 ? undefined : [dpr, 0, 0, dpr, 0, 0] });
    tarefa = t;
    try {
      await t.promise;
    } catch {
      return; // cancelada por uma vista mais nova
    }
    canvas = c;
  } else {
    const b = aberto.bitmap;
    const deitada = vista.rotacao === 90 || vista.rotacao === 270;
    const [bw, bh] = deitada ? [b.height, b.width] : [b.width, b.height];
    const escala = Math.min(1, caber(bw, bh)) * vista.zoom;
    const { c, dpr } = canvasNovo(bw * escala, bh * escala);
    const ctx = c.getContext("2d")!;
    ctx.setTransform(dpr * escala, 0, 0, dpr * escala, 0, 0);
    ctx.translate(bw / 2, bh / 2);
    ctx.rotate((vista.rotacao * Math.PI) / 180);
    ctx.drawImage(b, -b.width / 2, -b.height / 2);
    canvas = c;
  }
  if (minha !== geracao) return;
  raiz.replaceChildren(canvas);
}

async function abrir(bytes: ArrayBuffer, mime: string) {
  const tipo: TipoPrevia = tipoDePrevia(mime);
  raiz.replaceChildren();
  raiz.dataset.tipo = tipo;
  if (tipo === "pdf") {
    const pdfjs = await import("pdfjs-dist");
    // Sem worker: a origem opaca não cria um. O pdf.js 6 não usa `eval`.
    (globalThis as { pdfjsWorker?: unknown }).pdfjsWorker = await import("pdfjs-dist/build/pdf.worker.mjs");
    const doc = await pdfjs.getDocument({ data: new Uint8Array(bytes), enableXfa: false }).promise;
    aberto = { tipo: "pdf", doc };
    return doc.numPages;
  }
  if (tipo === "imagem") {
    aberto = { tipo: "imagem", bitmap: await createImageBitmap(new Blob([bytes], { type: mime }), { imageOrientation: "from-image" }) };
    return 1;
  }
  if (tipo === "docx") {
    const { renderAsync } = await import("docx-preview");
    const estilos = document.createElement("div");
    const corpo = document.createElement("div");
    corpo.className = "docx-corpo";
    raiz.replaceChildren(estilos, corpo);
    await renderAsync(bytes, corpo, estilos, {
      inWrapper: true,
      ignoreLastRenderedPageBreak: false,
      renderHeaders: true,
      renderFooters: true,
      renderFootnotes: true,
      experimental: false,
      useBase64URL: false,
    });
    const paginas = [...corpo.querySelectorAll<HTMLElement>("section.docx")];
    aberto = { tipo: "docx", paginas };
    return Math.max(1, paginas.length);
  }
  throw new Error("formato");
}

window.addEventListener("message", (e: MessageEvent<ParaPrevia>) => {
  if (e.source !== mae) return;
  const m = e.data;
  if (m?.tipo === "abrir" && m.bytes instanceof ArrayBuffer && typeof m.mime === "string") {
    vista = m.vista;
    aberto = null;
    abrir(m.bytes, m.mime)
      .then((paginas) => {
        avisar({ tipo: "aberta", paginas });
        return desenhar();
      })
      .catch((x: unknown) => {
        aberto = null;
        raiz.replaceChildren();
        avisar({ tipo: "erro", motivo: x instanceof Error && x.message === "formato" ? "formato" : "falha" });
      });
  } else if (m?.tipo === "vista") {
    vista = m.vista;
    void desenhar();
  }
});

let espera: number | undefined;
new ResizeObserver(() => {
  clearTimeout(espera);
  espera = window.setTimeout(() => void desenhar(), 120);
}).observe(raiz);

avisar({ tipo: "pronta" });
