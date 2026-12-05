// Foto de perfil: endereço, recorte quadrado e envio (servidor: PUT/DELETE /api/v1/eu/foto, GET /usuarios/{id}/foto).
import { api, chamar } from "@/api/cliente";

/** Tipos que o servidor aceita (confere pelo conteúdo). Também é o `accept` do seletor de arquivo. */
export const TIPOS_FOTO = "image/jpeg,image/png,image/webp";
/** Lado do quadrado enviado. O servidor guarda até 512 px; enviar já recortado evita o limite de 8 MB. */
export const LADO_ENVIO = 512;
export const ZOOM_MAXIMO = 4;

/** `src` da foto; o `?v=` muda quando a foto muda (o servidor ignora e revalida pelo ETag). */
export function urlFoto(id: string, foto: string | null | undefined): string | null {
  return foto ? `/api/v1/usuarios/${encodeURIComponent(id)}/foto?v=${encodeURIComponent(foto)}` : null;
}

/** Enquadramento: zoom (1 = a imagem cobre o quadrado) e deslocamento do centro, em px da moldura. */
export type Enquadramento = { zoom: number; x: number; y: number };

/** Escala (px da moldura por px da imagem) com o zoom dado. */
export function escala(largura: number, altura: number, moldura: number, zoom: number): number {
  return (moldura / Math.min(largura, altura)) * zoom;
}

/** Mantém o zoom na faixa e a imagem cobrindo a moldura inteira (nada de borda vazia no recorte). */
export function limitar(e: Enquadramento, largura: number, altura: number, moldura: number): Enquadramento {
  const zoom = Math.min(ZOOM_MAXIMO, Math.max(1, e.zoom));
  const s = escala(largura, altura, moldura, zoom);
  const folgaX = Math.max(0, (largura * s - moldura) / 2);
  const folgaY = Math.max(0, (altura * s - moldura) / 2);
  return { zoom, x: Math.min(folgaX, Math.max(-folgaX, e.x)), y: Math.min(folgaY, Math.max(-folgaY, e.y)) };
}

/** O quadrado visível, em coordenadas da imagem. */
export function areaRecortada(e: Enquadramento, largura: number, altura: number, moldura: number) {
  const s = escala(largura, altura, moldura, e.zoom);
  const lado = moldura / s;
  return { x: largura / 2 - (moldura / 2 + e.x) / s, y: altura / 2 - (moldura / 2 + e.y) / s, lado };
}

/** Desenha o recorte num canvas quadrado e devolve um JPEG (transparência sobre branco, como o servidor). */
export function recortar(imagem: HTMLImageElement, e: Enquadramento, moldura: number): Promise<Blob> {
  const { naturalWidth: largura, naturalHeight: altura } = imagem;
  const area = areaRecortada(e, largura, altura, moldura);
  const canvas = document.createElement("canvas");
  canvas.width = LADO_ENVIO;
  canvas.height = LADO_ENVIO;
  const ctx = canvas.getContext("2d");
  if (!ctx) return Promise.reject(new Error("Este navegador não conseguiu preparar a foto."));
  ctx.fillStyle = "white";
  ctx.fillRect(0, 0, LADO_ENVIO, LADO_ENVIO);
  ctx.imageSmoothingQuality = "high";
  ctx.drawImage(imagem, area.x, area.y, area.lado, area.lado, 0, 0, LADO_ENVIO, LADO_ENVIO);
  return new Promise((ok, falha) =>
    canvas.toBlob((b) => (b ? ok(b) : falha(new Error("Este navegador não conseguiu preparar a foto."))), "image/jpeg", 0.92),
  );
}

/** Envia os bytes como estão (o contrato tipa o corpo como `number[]`; o openapi-fetch não deve serializar). */
export function enviarFoto(foto: Blob) {
  return chamar(
    api.PUT("/api/v1/eu/foto", {
      body: foto as unknown as number[],
      bodySerializer: (b) => b as unknown as BodyInit,
      headers: { "Content-Type": "application/octet-stream" },
    }),
  );
}

export function removerFoto() {
  return chamar(api.DELETE("/api/v1/eu/foto"));
}
