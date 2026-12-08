// Conversa entre a página e a prévia de documentos (ADR 0003). A prévia roda em `previa.html`, dentro de um `iframe`
// com `sandbox="allow-scripts"`: origem opaca, sem cookie, sem API e sem acesso à página. Ela só recebe os bytes do
// arquivo por mensagem e devolve o estado (páginas, erro). Os controles (página, girar, zoom, baixar) ficam na página.

export type TipoPrevia = "pdf" | "imagem" | "docx" | "indisponivel";

const IMAGENS = new Set(["image/jpeg", "image/png", "image/webp", "image/gif"]);
const DOCX = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

/** O que a prévia sabe mostrar. HEIC/HEIF (o navegador não decodifica) e o resto: "Prévia indisponível" + Baixar. */
export function tipoDePrevia(mime: string): TipoPrevia {
  const m = mime.split(";")[0]!.trim().toLowerCase();
  if (m === "application/pdf") return "pdf";
  if (IMAGENS.has(m)) return "imagem";
  if (m === DOCX) return "docx";
  return "indisponivel";
}

/** Girar só faz sentido em PDF e imagem (DOCX é texto que reflui). */
export const podeGirar = (t: TipoPrevia) => t === "pdf" || t === "imagem";

export type Rotacao = 0 | 90 | 180 | 270;

/** Como mostrar: página (1…N), rotação e zoom (1 = a folha inteira à vista). */
export type Vista = { pagina: number; rotacao: Rotacao; zoom: number };

export const ZOOM_MIN = 0.5;
export const ZOOM_MAX = 4;
export const PASSOS_ZOOM = [0.5, 0.75, 1, 1.25, 1.5, 2, 3, 4] as const;

export function proximoZoom(atual: number, direcao: 1 | -1): number {
  const passos = direcao === 1 ? PASSOS_ZOOM : [...PASSOS_ZOOM].reverse();
  return passos.find((p) => (direcao === 1 ? p > atual + 1e-6 : p < atual - 1e-6)) ?? atual;
}

export const girar = (r: Rotacao): Rotacao => (((r + 90) % 360) as Rotacao);

/** Da página para a prévia. `abrir` transfere os bytes (não copia). */
export type ParaPrevia = { tipo: "abrir"; bytes: ArrayBuffer; mime: string; vista: Vista } | { tipo: "vista"; vista: Vista };

/** Da prévia para a página. */
export type DaPrevia = { tipo: "pronta" } | { tipo: "aberta"; paginas: number } | { tipo: "erro"; motivo: "formato" | "falha" };

const TIPOS_DA_PREVIA = new Set(["pronta", "aberta", "erro"]);

/** Confere a forma de uma mensagem vinda da prévia (que roda código de terceiros sobre um arquivo não confiável). */
export function lerDaPrevia(dado: unknown): DaPrevia | null {
  if (typeof dado !== "object" || dado === null) return null;
  const d = dado as Record<string, unknown>;
  if (typeof d.tipo !== "string" || !TIPOS_DA_PREVIA.has(d.tipo)) return null;
  if (d.tipo === "aberta") return Number.isInteger(d.paginas) && (d.paginas as number) >= 1 && (d.paginas as number) <= 100_000 ? { tipo: "aberta", paginas: d.paginas as number } : null;
  if (d.tipo === "erro") return { tipo: "erro", motivo: d.motivo === "formato" ? "formato" : "falha" };
  return { tipo: "pronta" };
}
