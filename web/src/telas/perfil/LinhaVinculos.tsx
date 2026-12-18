// Linha do tempo dos vínculos da pessoa: uma barra por vínculo, em ordem de data. Aviso na própria barra quando dois
// vínculos da casa (CLT, informal, contrato) coincidem no tempo; "desligado sem data" vai até a última informação, tracejado.
import { TriangleAlert } from "lucide-react";
import type { PerfilCompleto } from "@/api/ficha";
import { ROTULO_VINCULO } from "@/api/pessoas";
import { textoPeriodo } from "@/componentes/pessoas/vinculo";
import { formatarData, hoje } from "@/lib/datas";
import { cn } from "@/lib/utils";

type Vinculo = PerfilCompleto["vinculos"][number];

const DA_CASA = new Set(["clt", "informal", "contrato"]);
const dia = (d: string) => new Date(`${d}T12:00:00Z`).getTime();

/** Primeiro e último dia que o vínculo cobre; `null` se não dá para saber (sem data nenhuma). */
export function periodoDoVinculo(v: Vinculo): { de: string; ate: string; aberto: boolean; tracejado: boolean } | null {
  const hj = hoje();
  if (v.encerramento_desconhecido) {
    if (!v.ultima_informacao) return null;
    return { de: v.inicio ?? v.ultima_informacao, ate: v.ultima_informacao, aberto: false, tracejado: true };
  }
  if (!v.inicio && !v.encerramento) return { de: hj, ate: hj, aberto: true, tracejado: false };
  return { de: v.inicio ?? v.encerramento!, ate: v.encerramento ?? hj, aberto: !v.encerramento, tracejado: false };
}

/** Vínculos da casa que se sobrepõem a este (dias inclusivos; sem início, só dois em aberto se sobrepõem). */
export function sobrepostos(v: Vinculo, todos: Vinculo[]): Vinculo[] {
  if (!DA_CASA.has(v.tipo)) return [];
  const a = periodoDoVinculo(v);
  if (!a) return [];
  return todos.filter((o) => {
    if (o.id === v.id || !DA_CASA.has(o.tipo)) return false;
    const b = periodoDoVinculo(o);
    if (!b) return false;
    if (!v.inicio || !o.inicio) return !v.encerramento && !o.encerramento && !v.encerramento_desconhecido && !o.encerramento_desconhecido;
    return a.de <= b.ate && b.de <= a.ate;
  });
}

const porData = (a: Vinculo, b: Vinculo) => (a.inicio ?? "9999").localeCompare(b.inicio ?? "9999");

export function LinhaVinculos({ p }: { p: PerfilCompleto }) {
  const vinculos = [...p.vinculos].sort(porData);
  const periodos = vinculos.map((v) => periodoDoVinculo(v));
  const datas = periodos.flatMap((x) => (x ? [x.de, x.ate] : []));
  if (vinculos.length === 0 || datas.length === 0) return null;
  const min = dia([...datas].sort()[0]!);
  const max = Math.max(dia([...datas].sort().at(-1)!), min + 86_400_000 * 30);
  const pos = (d: string) => ((dia(d) - min) / (max - min)) * 100;
  return (
    <section aria-label="Linha do tempo dos vínculos" className="rounded-3xl bg-superficie p-5 shadow-suave">
      <ol className="flex flex-col gap-3">
        {vinculos.map((v, i) => {
          const per = periodos[i];
          const outros = sobrepostos(v, vinculos);
          const esq = per ? pos(per.de) : 0;
          const larg = per ? Math.max(pos(per.ate) - esq, 1.5) : 100;
          return (
            <li key={v.id} className="flex flex-col gap-1">
              <div className="flex flex-wrap items-baseline gap-x-2 text-sm">
                <span className="font-semibold">{ROTULO_VINCULO[v.tipo]}</span>
                {v.matricula != null && <span className="font-mono text-texto-suave">#{v.matricula}</span>}
                <span className="text-texto-suave tabular-nums">
                  {v.encerramento_desconhecido
                    ? `${v.inicio ? formatarData(v.inicio) : "desde a admissão"} · saída sem data${v.ultima_informacao ? `, última informação em ${formatarData(v.ultima_informacao)}` : ""}`
                    : textoPeriodo(v.inicio, v.encerramento)}
                </span>
                {outros.length > 0 && (
                  <span className="flex items-center gap-1 text-aviso">
                    <TriangleAlert aria-hidden className="size-4" />
                    Coincide com {outros.map((o) => (o.matricula != null ? `#${o.matricula}` : ROTULO_VINCULO[o.tipo])).join(", ")}
                  </span>
                )}
              </div>
              <div aria-hidden className="relative h-3 rounded-full bg-texto/6">
                {per && (
                  <span
                    style={{ left: `${esq}%`, width: `${larg}%` }}
                    className={cn("absolute inset-y-0 rounded-full", outros.length > 0 ? "bg-aviso" : v.tipo === "externo_extra" ? "bg-info" : "bg-primaria", per.tracejado && "border-2 border-dashed border-aviso bg-transparent", per.aberto && "rounded-r-sm")}
                  />
                )}
              </div>
            </li>
          );
        })}
      </ol>
    </section>
  );
}
