// Datas de calendário (sem hora) como texto `YYYY-MM-DD`, a convenção do servidor. "Hoje" é o dia no fuso da casa.
import { FUSO } from "@/lib/formato";

export type DataIso = string;

const partesHoje = new Intl.DateTimeFormat("en-CA", { timeZone: FUSO, year: "numeric", month: "2-digit", day: "2-digit" });

/** Hoje no fuso da casa, `YYYY-MM-DD`. */
export function hoje(agora: Date = new Date()): DataIso {
  return partesHoje.format(agora);
}

function partes(d: DataIso): [number, number, number] {
  const [a, m, dia] = d.split("-").map(Number) as [number, number, number];
  return [a, m, dia];
}

function montar(a: number, m: number, d: number): DataIso {
  return `${String(a).padStart(4, "0")}-${String(m).padStart(2, "0")}-${String(d).padStart(2, "0")}`;
}

export function diasNoMes(ano: number, mes: number): number {
  return new Date(Date.UTC(ano, mes, 0)).getUTCDate();
}

/** Data válida no calendário (rejeita 31/02, por exemplo). */
export function dataValida(d: string): boolean {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(d)) return false;
  const [a, m, dia] = partes(d);
  return a >= 1900 && a <= 2200 && m >= 1 && m <= 12 && dia >= 1 && dia <= diasNoMes(a, m);
}

export function somarDias(d: DataIso, n: number): DataIso {
  const [a, m, dia] = partes(d);
  const x = new Date(Date.UTC(a, m - 1, dia + n));
  return montar(x.getUTCFullYear(), x.getUTCMonth() + 1, x.getUTCDate());
}

export function somarMeses(d: DataIso, n: number): DataIso {
  const [a, m, dia] = partes(d);
  const total = a * 12 + (m - 1) + n;
  const ano = Math.floor(total / 12);
  const mes = (total % 12) + 1;
  return montar(ano, mes, Math.min(dia, diasNoMes(ano, mes)));
}

export function primeiroDoMes(d: DataIso): DataIso {
  const [a, m] = partes(d);
  return montar(a, m, 1);
}

export function primeiroDoProximoMes(d: DataIso): DataIso {
  return somarMeses(primeiroDoMes(d), 1);
}

/** Dia da semana, 0 = domingo. */
export function diaDaSemana(d: DataIso): number {
  const [a, m, dia] = partes(d);
  return new Date(Date.UTC(a, m - 1, dia)).getUTCDay();
}

/** "03/12/2026" */
export function formatarData(d: DataIso | null | undefined): string {
  if (!d) return "—";
  const [a, m, dia] = partes(d);
  return `${String(dia).padStart(2, "0")}/${String(m).padStart(2, "0")}/${a}`;
}

/** "03/12/26" (grades). */
export function formatarDataCurta(d: DataIso | null | undefined): string {
  if (!d) return "—";
  const [a, m, dia] = partes(d);
  return `${String(dia).padStart(2, "0")}/${String(m).padStart(2, "0")}/${String(a % 100).padStart(2, "0")}`;
}

const MESES = ["janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro"];

/** "dezembro de 2026" */
export function nomeDoMes(ano: number, mes: number): string {
  return `${MESES[mes - 1]} de ${ano}`;
}

/** "3 de dez. de 2026" */
export function formatarDataExtenso(d: DataIso): string {
  const [a, m, dia] = partes(d);
  return `${dia} de ${MESES[m - 1]!.slice(0, 3)}. de ${a}`;
}

/**
 * Lê o que a pessoa digitou: `dd/mm/aaaa`, `dd/mm/aa`, `ddmmaaaa`, `dd/mm` (ano de referência) e os atalhos
 * "hoje", "ontem" e "amanhã". Devolve `null` se não for uma data válida.
 */
export function lerData(texto: string, referencia: DataIso = hoje()): DataIso | null {
  const t = texto.trim().toLocaleLowerCase("pt-BR");
  if (t === "hoje" || t === "h") return referencia;
  if (t === "ontem") return somarDias(referencia, -1);
  if (t === "amanhã" || t === "amanha") return somarDias(referencia, 1);
  let m = t.match(/^(\d{1,2})[/.-](\d{1,2})(?:[/.-](\d{2}|\d{4}))?$/);
  if (!m && /^\d{8}$/.test(t)) m = ["", t.slice(0, 2), t.slice(2, 4), t.slice(4)] as unknown as RegExpMatchArray;
  if (!m) return null;
  const [ref] = partes(referencia);
  let ano = m[3] === undefined ? ref : Number(m[3]);
  if (m[3]?.length === 2) ano = ano + (ano > (ref % 100) + 10 ? 1900 : 2000);
  const d = montar(ano, Number(m[2]), Number(m[1]));
  return dataValida(d) ? d : null;
}

/** Anos e meses completos entre duas datas: "2a 3m", "8m", "menos de 1 mês". */
export function tempoEntre(inicio: DataIso, fim: DataIso): string {
  const [a1, m1, d1] = partes(inicio);
  const [a2, m2, d2] = partes(fim);
  let meses = (a2 - a1) * 12 + (m2 - m1) - (d2 < d1 ? 1 : 0);
  if (meses < 1) return "menos de 1 mês";
  const anos = Math.floor(meses / 12);
  meses %= 12;
  if (anos === 0) return `${meses} ${meses === 1 ? "mês" : "meses"}`;
  return meses === 0 ? `${anos} ${anos === 1 ? "ano" : "anos"}` : `${anos}a ${meses}m`;
}

/** Idade completa em anos numa data. */
export function idade(nascimento: DataIso, em: DataIso): number {
  const [a1, m1, d1] = partes(nascimento);
  const [a2, m2, d2] = partes(em);
  return a2 - a1 - (m2 < m1 || (m2 === m1 && d2 < d1) ? 1 : 0);
}
