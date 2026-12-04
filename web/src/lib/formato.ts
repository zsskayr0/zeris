// Formatação pt-BR. Horários do servidor chegam em UTC (RFC 3339) e são mostrados no fuso da casa.

export const FUSO = "America/Sao_Paulo";

const hora = new Intl.DateTimeFormat("pt-BR", { timeZone: FUSO, hour: "2-digit", minute: "2-digit" });
const dia = new Intl.DateTimeFormat("pt-BR", { timeZone: FUSO, day: "2-digit", month: "2-digit", year: "numeric" });

/** "04/12/2026 às 11:50" */
export function formatarDataHora(iso: string): string {
  const d = new Date(iso);
  return `${dia.format(d)} às ${hora.format(d)}`;
}

/** "11:50" se for hoje (no fuso da casa); senão "03/12/2026 às 11:50". */
export function formatarQuando(iso: string, agora: Date = new Date()): string {
  const d = new Date(iso);
  return dia.format(d) === dia.format(agora) ? hora.format(d) : formatarDataHora(iso);
}

const unidades = ["B", "KB", "MB", "GB", "TB"] as const;

/** Tamanho em base 1024, com vírgula decimal: "1,5 GB". */
export function formatarBytes(bytes: number): string {
  let valor = bytes;
  let i = 0;
  while (valor >= 1024 && i < unidades.length - 1) {
    valor /= 1024;
    i++;
  }
  const casas = i === 0 || valor >= 100 ? 0 : 1;
  return `${valor.toLocaleString("pt-BR", { minimumFractionDigits: casas, maximumFractionDigits: casas })} ${unidades[i]}`;
}

export function formatarInteiro(n: number): string {
  return n.toLocaleString("pt-BR");
}
