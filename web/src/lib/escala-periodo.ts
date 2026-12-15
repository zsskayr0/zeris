// Períodos da tela Escala: dia, semana (segunda a domingo), quinzena (1–15 e 16–fim), mês e a linha do tempo.
// Só aritmética de calendário; quem trabalha em cada dia é do servidor.
import { type DataIso, diasNoMes, diaDaSemana, somarDias, somarMeses } from "@/lib/datas";

export const VISOES = ["dia", "semana", "quinzena", "mes", "linha"] as const;
export type Visao = (typeof VISOES)[number];
export const ROTULO_VISAO: Record<Visao, string> = { dia: "Dia", semana: "Semana", quinzena: "Quinzena", mes: "Mês", linha: "Linha do tempo" };

const fimDoMes = (d: DataIso) => `${d.slice(0, 8)}${String(diasNoMes(Number(d.slice(0, 4)), Number(d.slice(5, 7)))).padStart(2, "0")}`;

/** Primeiro e último dia (inclusive) do período que contém a âncora. */
export function intervalo(visao: Exclude<Visao, "linha">, ancora: DataIso): { de: DataIso; ate: DataIso } {
  if (visao === "dia") return { de: ancora, ate: ancora };
  if (visao === "semana") {
    const de = somarDias(ancora, -((diaDaSemana(ancora) + 6) % 7));
    return { de, ate: somarDias(de, 6) };
  }
  if (visao === "quinzena") return Number(ancora.slice(8)) <= 15 ? { de: `${ancora.slice(0, 8)}01`, ate: `${ancora.slice(0, 8)}15` } : { de: `${ancora.slice(0, 8)}16`, ate: fimDoMes(ancora) };
  return { de: `${ancora.slice(0, 8)}01`, ate: fimDoMes(ancora) };
}

/** A âncora `n` períodos depois (ou antes, se negativo). Quinzena e mês voltam ao começo do período. */
export function mover(visao: Exclude<Visao, "linha">, ancora: DataIso, n: number): DataIso {
  if (visao === "dia") return somarDias(ancora, n);
  if (visao === "semana") return somarDias(ancora, 7 * n);
  const { de } = intervalo(visao, ancora);
  if (visao === "mes") return somarMeses(de, n);
  // Quinzenas: duas por mês.
  const segunda = Number(de.slice(8)) === 16;
  const indice = (segunda ? 1 : 0) + n;
  const meses = Math.floor(indice / 2);
  const base = somarMeses(`${de.slice(0, 8)}01`, meses);
  return indice - meses * 2 === 1 ? `${base.slice(0, 8)}16` : base;
}

/** Competências `AAAA-MM` tocadas pelo intervalo. */
export function competencias(de: DataIso, ate: DataIso): string[] {
  const saida: string[] = [];
  for (let d = `${de.slice(0, 8)}01`; d <= ate; d = somarMeses(d, 1)) saida.push(d.slice(0, 7));
  return saida;
}

const MESES = ["jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez"];
const mes = (d: DataIso) => MESES[Number(d.slice(5, 7)) - 1]!;

/** "14–20 dez/2026", "28 dez–3 jan/2027", "1–15 dez/2026". */
export function rotuloIntervalo(de: DataIso, ate: DataIso): string {
  const dia = (d: DataIso) => String(Number(d.slice(8)));
  if (de.slice(0, 7) === ate.slice(0, 7)) return `${dia(de)}–${dia(ate)} ${mes(ate)}/${ate.slice(0, 4)}`;
  const ano = de.slice(0, 4) === ate.slice(0, 4) ? "" : `/${de.slice(0, 4)}`;
  return `${dia(de)} ${mes(de)}${ano}–${dia(ate)} ${mes(ate)}/${ate.slice(0, 4)}`;
}

/** "Fábio Imaginário Souza" → "Fábio I. S."; nomes curtos ficam como estão. */
export function nomeCurto(nome: string): string {
  const [primeiro, ...resto] = nome.trim().split(/\s+/);
  const iniciais = resto.filter((p) => p.length > 2).map((p) => `${p[0]!.toUpperCase()}.`);
  return [primeiro, ...iniciais.slice(0, 1)].join(" ");
}

/** "FI": as iniciais do primeiro e do último nome. */
export function iniciaisDe(nome: string): string {
  const p = nome.trim().split(/\s+/);
  return `${p[0]![0] ?? ""}${p.length > 1 ? p.at(-1)![0] : ""}`.toUpperCase();
}
