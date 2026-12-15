// Prévia do "Adicionar período": aplica o período às linhas da série como o servidor faz (corta, parte, funde).
// `fim` das linhas é o 1º dia fora (meio-aberto); `inicio` nulo = desde sempre (D47).
import { somarDias } from "@/lib/datas";

export type LinhaPeriodo = { id: string; chave: string; texto: string; inicio: string | null; fim: string | null; novo?: boolean };

export type Periodo = {
  inicio: string;
  /** Último dia, inclusive; `null` = até hoje (sem fim). */
  ultimoDia: string | null;
  /** `null` = o intervalo fica sem valor (salário individual vazio). */
  valor: { chave: string; texto: string } | null;
};

export function aplicarPeriodo(linhas: readonly LinhaPeriodo[], p: Periodo): LinhaPeriodo[] {
  const a = p.inicio;
  const b = p.ultimoDia ? somarDias(p.ultimoDia, 1) : null;
  const pedacos: LinhaPeriodo[] = [];
  for (const l of linhas) {
    const antes = l.inicio == null || l.inicio < a;
    const depois = b != null && (l.fim == null || l.fim > b);
    // Totalmente fora do período: fica como está.
    if ((l.fim != null && l.fim <= a) || (b != null && l.inicio != null && l.inicio >= b)) {
      pedacos.push(l);
      continue;
    }
    if (antes) pedacos.push({ ...l, fim: a });
    if (depois) pedacos.push({ ...l, id: `${l.id}-depois`, inicio: b });
  }
  if (p.valor) pedacos.push({ id: "novo", chave: p.valor.chave, texto: p.valor.texto, inicio: a, fim: b, novo: true });
  pedacos.sort((x, y) => (x.inicio ?? "").localeCompare(y.inicio ?? ""));
  // Vizinhas de mesmo valor, sem vão entre elas, viram uma só.
  const fundidas: LinhaPeriodo[] = [];
  for (const l of pedacos) {
    const ultima = fundidas.at(-1);
    if (ultima && ultima.chave === l.chave && ultima.fim != null && ultima.fim === l.inicio) {
      fundidas[fundidas.length - 1] = { ...ultima, fim: l.fim, novo: ultima.novo || l.novo };
    } else fundidas.push(l);
  }
  return fundidas;
}
