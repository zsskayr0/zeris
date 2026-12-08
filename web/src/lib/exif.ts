// Data da foto (F1, fatia 3): o navegador lê só a data do EXIF e a manda como `data_sugerida` (o servidor não abre o
// arquivo, ADR 0003). Leitura limitada aos primeiros 256 KB e só das etiquetas de data; nada mais do EXIF é usado.
import type { DataIso } from "@/lib/datas";

const LIMITE = 256 * 1024;
const DATA_ORIGINAL = 0x9003;
const DATA_DIGITALIZADA = 0x9004;
const DATA = 0x0132;
const PONTEIRO_EXIF = 0x8769;

/** "2026:12:07 14:03:11" → "2026-12-07"; o resto (ou data impossível) → null. */
export function dataDoTextoExif(t: string): DataIso | null {
  const m = /^(\d{4}):(\d{2}):(\d{2})/.exec(t);
  if (!m) return null;
  const [, a, mes, d] = m;
  const iso = `${a}-${mes}-${d}`;
  const dt = new Date(`${iso}T12:00:00Z`);
  return Number.isNaN(dt.getTime()) || dt.toISOString().slice(0, 10) !== iso || Number(a) < 1990 ? null : iso;
}

/** Lê as etiquetas de data de um bloco TIFF (o miolo do EXIF). */
export function dataDoTiff(v: DataView, inicio: number): DataIso | null {
  if (inicio + 8 > v.byteLength) return null;
  const ordem = v.getUint16(inicio);
  const le = ordem === 0x4949;
  if (!le && ordem !== 0x4d4d) return null;
  const u16 = (o: number) => v.getUint16(o, le);
  const u32 = (o: number) => v.getUint32(o, le);
  const texto = (entrada: number) => {
    const n = u32(entrada + 4);
    const pos = n > 4 ? inicio + u32(entrada + 8) : entrada + 8;
    if (n < 10 || pos + 10 > v.byteLength) return null;
    let s = "";
    for (let i = 0; i < Math.min(n, 19); i++) s += String.fromCharCode(v.getUint8(pos + i));
    return dataDoTextoExif(s);
  };
  const ler = (ifd: number): { datas: Map<number, DataIso>; exif: number | null } => {
    const datas = new Map<number, DataIso>();
    let exif: number | null = null;
    if (ifd + 2 > v.byteLength) return { datas, exif };
    const n = Math.min(u16(ifd), 512);
    for (let i = 0; i < n; i++) {
      const e = ifd + 2 + i * 12;
      if (e + 12 > v.byteLength) break;
      const tag = u16(e);
      if (tag === PONTEIRO_EXIF) exif = inicio + u32(e + 8);
      else if (tag === DATA_ORIGINAL || tag === DATA_DIGITALIZADA || tag === DATA) {
        const d = texto(e);
        if (d) datas.set(tag, d);
      }
    }
    return { datas, exif };
  };
  const ifd0 = ler(inicio + u32(inicio + 4));
  const sub = ifd0.exif != null && ifd0.exif < v.byteLength ? ler(ifd0.exif).datas : new Map<number, DataIso>();
  return sub.get(DATA_ORIGINAL) ?? sub.get(DATA_DIGITALIZADA) ?? ifd0.datas.get(DATA) ?? null;
}

/** Data do EXIF de JPEG (segmento APP1) ou PNG (bloco eXIf); outros formatos ou sem EXIF: null. */
export function dataExif(bytes: ArrayBuffer): DataIso | null {
  const v = new DataView(bytes, 0, Math.min(bytes.byteLength, LIMITE));
  try {
    if (v.byteLength > 4 && v.getUint16(0) === 0xffd8) {
      let o = 2;
      while (o + 4 <= v.byteLength) {
        const marca = v.getUint16(o);
        const tamanho = v.getUint16(o + 2);
        if ((marca & 0xff00) !== 0xff00 || marca === 0xffda) break;
        // "Exif\0\0"
        if (marca === 0xffe1 && v.getUint32(o + 4) === 0x45786966 && v.getUint16(o + 8) === 0) return dataDoTiff(v, o + 10);
        o += 2 + tamanho;
      }
      return null;
    }
    if (v.byteLength > 8 && v.getUint32(0) === 0x89504e47) {
      let o = 8;
      while (o + 8 <= v.byteLength) {
        const n = v.getUint32(o);
        const tipo = v.getUint32(o + 4);
        if (tipo === 0x65584966) return dataDoTiff(v, o + 8); // "eXIf"
        if (tipo === 0x49444154 || tipo === 0x49454e44) return null; // IDAT/IEND: o EXIF vem antes
        o += 12 + n;
      }
    }
  } catch {
    /* EXIF malformado: sem data */
  }
  return null;
}

const diaLocal = (ms: number): DataIso => {
  const d = new Date(ms);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
};

/** Data sugerida para o servidor: a do EXIF; sem ela, a data do arquivo. */
export async function dataSugerida(arquivo: File): Promise<{ data: DataIso; origem: "exif" | "arquivo" } | null> {
  if (arquivo.type === "image/jpeg" || arquivo.type === "image/png") {
    const d = dataExif(await arquivo.slice(0, LIMITE).arrayBuffer());
    if (d) return { data: d, origem: "exif" };
  }
  return arquivo.lastModified ? { data: diaLocal(arquivo.lastModified), origem: "arquivo" } : null;
}
