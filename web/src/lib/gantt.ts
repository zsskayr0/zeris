// Geometria do gráfico da linha do tempo (Gantt): só posição e ordem; a regra de negócio vem pronta do servidor.
import type { Esquemas } from "@/api/cliente";

export type PessoaFaixas = Esquemas["PessoaFaixas"];
export type Faixa = Esquemas["Faixa"];

const DIA_MS = 86_400_000;
/** Número do dia (inteiro) de uma data `AAAA-MM-DD`, para contas de posição. */
export const diaN = (d: string): number => Math.floor(Date.parse(`${d}T00:00:00Z`) / DIA_MS);
export const dataDeDia = (n: number): string => new Date(n * DIA_MS).toISOString().slice(0, 10);

/** Pixels por dia em cada nível de zoom. */
export const NIVEIS = { ano: 0.8, trimestre: 2.2, mes: 6 } as const;
export type Nivel = keyof typeof NIVEIS;
export const ORDEM_NIVEIS: Nivel[] = ["ano", "trimestre", "mes"];

export type Barra = { faixa: Faixa; x: number; largura: number; aberta: boolean; semInicio: boolean };

/** Janela do eixo: do primeiro início conhecido (ou `de`) até um mês depois de hoje. Devolve números de dia. */
export function janela(pessoas: readonly PessoaFaixas[], hoje: string, de?: string): { ini: number; fim: number } {
  let ini = Infinity;
  let fim = diaN(hoje) + 45;
  for (const p of pessoas)
    for (const f of p.faixas) {
      if (f.inicio) ini = Math.min(ini, diaN(f.inicio));
      if (f.fim) fim = Math.max(fim, diaN(f.fim) + 15);
    }
  if (de) ini = Math.max(Number.isFinite(ini) ? ini : diaN(de), diaN(de));
  if (!Number.isFinite(ini)) ini = diaN(hoje) - 365;
  // Começa no 1º dia do mês, para a grade de meses fechar certinho.
  const d = new Date(ini * DIA_MS);
  return { ini: Math.floor(Date.UTC(d.getUTCFullYear(), d.getUTCMonth(), 1) / DIA_MS), fim };
}

/** Posição de uma faixa. `fim` é o último dia (inclusive); aberta vai até hoje; sem início começa na borda esquerda. */
export function barra(f: Faixa, ini: number, pxDia: number, hoje: string): Barra {
  const a = f.inicio ? diaN(f.inicio) : ini;
  const z = f.fim ? diaN(f.fim) + 1 : Math.max(diaN(hoje) + 1, a + 1);
  return { faixa: f, x: (a - ini) * pxDia, largura: Math.max(2, (z - a) * pxDia), aberta: !f.fim, semInicio: !f.inicio };
}

export type OrdemGantt = "nome" | "admissao" | "departamento";

export function ordenar(pessoas: readonly PessoaFaixas[], ordem: OrdemGantt): PessoaFaixas[] {
  const nome = (a: PessoaFaixas, b: PessoaFaixas) => a.pessoa.nome.localeCompare(b.pessoa.nome, "pt-BR");
  const copia = [...pessoas];
  if (ordem === "admissao")
    return copia.sort((a, b) => (a.admissao ?? "9999").localeCompare(b.admissao ?? "9999") || nome(a, b));
  if (ordem === "departamento")
    return copia.sort((a, b) => (a.departamento ?? "\uffff").localeCompare(b.departamento ?? "\uffff", "pt-BR") || nome(a, b));
  return copia.sort(nome);
}

/** Matiz estável por nome (cada cargo, a sua cor). */
export function matizDe(texto: string): number {
  let h = 0;
  for (const c of texto) h = (h * 31 + c.charCodeAt(0)) >>> 0;
  return (h % 12) * 30 + 15;
}

const MESES = ["jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez"];
export const nomeMesCurto = (m: number) => MESES[m]!;

/** Meses cobertos pela janela: início (dia), duração e rótulos, para o cabeçalho. */
export function meses(ini: number, fim: number): Array<{ dia: number; dias: number; mes: number; ano: number }> {
  const saida: Array<{ dia: number; dias: number; mes: number; ano: number }> = [];
  const d = new Date(ini * DIA_MS);
  let ano = d.getUTCFullYear();
  let mes = d.getUTCMonth();
  for (;;) {
    const dia = Math.floor(Date.UTC(ano, mes, 1) / DIA_MS);
    if (dia >= fim) break;
    const prox = Math.floor(Date.UTC(ano, mes + 1, 1) / DIA_MS);
    saida.push({ dia, dias: prox - dia, mes, ano });
    mes += 1;
    if (mes > 11) {
      mes = 0;
      ano += 1;
    }
  }
  return saida;
}
