// Leitura e textos da linha de entrada da grade de ocorrências (ZERIS-FRONTEND §4). Funções puras, testadas à parte.
import type { DiaAfetado, Impacto } from "@/api/ocorrencias";
import { type DataIso, dataValida, diaDaSemana, lerData, somarDias } from "@/lib/datas";

const MESES = ["jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez"];
const SEMANA = ["dom", "seg", "ter", "qua", "qui", "sex", "sáb"];

/** "nov/2026". */
export const rotuloCompetencia = (c: string) => `${MESES[Number(c.slice(5, 7)) - 1]}/${c.slice(0, 4)}`;
/** "qui". */
export const diaSemanaCurto = (d: DataIso) => SEMANA[diaDaSemana(d)]!;
/** "12/11". */
export const ddmm = (d: DataIso) => `${d.slice(8, 10)}/${d.slice(5, 7)}`;
/** Competência vizinha: `somarCompetencia("2026-12", 1)` = "2027-01". */
export function somarCompetencia(c: string, n: number): string {
  const total = Number(c.slice(0, 4)) * 12 + Number(c.slice(5, 7)) - 1 + n;
  return `${Math.floor(total / 12)}-${String((total % 12) + 1).padStart(2, "0")}`;
}

/**
 * Data da linha: `12` (dia da competência), `12/11` (ano da competência), `12/11/2026`, `hoje`, `ontem`, `amanhã`, e
 * `+1`/`-1` a partir da data da linha anterior (ou de hoje). `null` = não entendi.
 */
export function lerDataLinha(texto: string, ctx: { competencia: string; anterior: DataIso | null; hoje: DataIso }): DataIso | null {
  const t = texto.trim().toLocaleLowerCase("pt-BR");
  if (!t) return null;
  const rel = t.match(/^([+-])\s*(\d{1,3})$/);
  if (rel) return somarDias(ctx.anterior ?? ctx.hoje, (rel[1] === "-" ? -1 : 1) * Number(rel[2]));
  if (/^\d{1,2}$/.test(t)) {
    const d = `${ctx.competencia}-${t.padStart(2, "0")}`;
    return dataValida(d) ? d : null;
  }
  // "hoje", "ontem" e "amanhã" contam de hoje; `dd/mm` usa o ano da competência (dezembro lançado em janeiro fica certo).
  if (["hoje", "h", "ontem", "amanhã", "amanha"].includes(t)) return lerData(t, ctx.hoje);
  return lerData(t, `${ctx.competencia}-01`);
}

/**
 * "Até": vazio = o mesmo dia; `16` = dia 16 (do mês do início; se for antes do início, do mês seguinte); `16/11`;
 * `+2` = dois dias depois do início. `null` = não entendi ou é antes do início.
 */
export function lerAte(texto: string, inicio: DataIso): DataIso | null | "mesmo_dia" {
  const t = texto.trim().toLocaleLowerCase("pt-BR");
  if (!t) return "mesmo_dia";
  let d: DataIso | null;
  const rel = t.match(/^\+\s*(\d{1,3})$/);
  if (rel) d = somarDias(inicio, Number(rel[1]));
  else if (/^\d{1,2}$/.test(t)) {
    d = `${inicio.slice(0, 7)}-${t.padStart(2, "0")}`;
    if (dataValida(d) && d < inicio) {
      const prox = somarDias(`${inicio.slice(0, 7)}-01`, 32).slice(0, 7);
      d = `${prox}-${t.padStart(2, "0")}`;
    }
    if (!dataValida(d)) d = null;
  } else d = lerData(t, inicio);
  return d && d >= inicio ? d : null;
}

const unidade = (dias: DiaAfetado[], n: number) =>
  dias.length > 0 && dias.every((d) => d.tipo === "plantao") ? (n === 1 ? "plantão" : "plantões") : n === 1 ? "dia" : "dias";

/** "3 plantões: 12, 14, 16/11"; cruzando o mês, "4 plantões: 28, 30/11, 02, 04/12". */
export function resumoDias(i: Impacto): string {
  const dias = [...i.dias].sort((a, b) => a.data.localeCompare(b.data));
  if (dias.length === 0) return i.sem_escala ? "sem escala" : "sem dias";
  // Extra, feriado trabalhado e anotações contam o período inteiro: basta a quantidade.
  if (dias.every((d) => d.origem === "periodo")) return `×${dias.length}`;
  const partes = dias.map((d, k) => (k === dias.length - 1 || dias[k + 1]!.data.slice(0, 7) !== d.data.slice(0, 7) ? ddmm(d.data) : d.data.slice(8)));
  return `${dias.length} ${unidade(dias, dias.length)}: ${partes.join(", ")}`;
}

/** "afeta nov/2026 · 3 plantões"; cruzando o mês, "nov: 1 · dez: 2". Nunca valores (F3). */
export function textoImpacto(i: Impacto): string {
  const c = i.por_competencia;
  if (c.length === 0) return "";
  if (c.length === 1) return `afeta ${rotuloCompetencia(c[0]!.competencia)} · ${c[0]!.n} ${unidade(i.dias, c[0]!.n)}`;
  return c.map((x) => `${MESES[Number(x.competencia.slice(5, 7)) - 1]}: ${x.n}`).join(" · ");
}

/** 6067 → "60,67%". */
export const formatarPercentual = (base10000: number) =>
  `${(base10000 / 100).toLocaleString("pt-BR", { minimumFractionDigits: 0, maximumFractionDigits: 2 })}%`;

/** "60,67" ou "60,67%" → 6067. */
export function lerPercentual(t: string): number | null {
  const limpo = t.replace(/[%\s]/g, "").replace(",", ".");
  if (!/^\d+(\.\d{1,2})?$/.test(limpo)) return null;
  return Math.round(Number(limpo) * 100);
}
