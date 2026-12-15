import { CalendarClock, CircleCheck, CircleHelp, CircleMinus, CirclePause, Clock3 } from "lucide-react";
import { type Agendada, ROTULO_SITUACAO, ROTULO_VINCULO, type Situacao, type TipoVinculo } from "@/api/pessoas";
import { Dica } from "@/componentes/ui/dica";
import { formatarData, formatarDataCurta } from "@/lib/datas";
import { cn } from "@/lib/utils";

/** Vínculo sempre em texto (nunca só cor, ZERIS-FRONTEND §3.1). */
export function EtiquetaVinculo({ tipo, className }: { tipo: TipoVinculo; className?: string }) {
  return (
    <span
      className={cn(
        "inline-flex h-6 items-center rounded-md px-2 text-xs font-semibold tracking-wide whitespace-nowrap",
        tipo === "clt" ? "bg-primaria-fundo text-primaria" : tipo === "externo_extra" ? "bg-aviso-fundo text-aviso" : "bg-texto/8 text-texto-suave",
        className,
      )}
    >
      {ROTULO_VINCULO[tipo]}
    </span>
  );
}

const ICONE = {
  ativo: CircleCheck,
  afastado: CirclePause,
  desligado: CircleMinus,
  desconhecida: CircleHelp,
  antes: CalendarClock,
} as const;
const COR = {
  ativo: "text-sucesso",
  afastado: "text-info",
  desligado: "text-texto-fraco",
  desconhecida: "text-aviso",
  antes: "text-info",
} as const;

/** Sem situação na data: o vínculo ainda não tinha começado (admissão depois da data consultada). */
export const ROTULO_ANTES = "Antes da admissão";

export function rotuloSituacao(s: Situacao | null | undefined): string {
  return s ? ROTULO_SITUACAO[s] : ROTULO_ANTES;
}

/** Situação com ícone e texto (status nunca só por cor). `null` = antes da admissão. */
export function SeloSituacao({ situacao, className }: { situacao: Situacao | null | undefined; className?: string }) {
  const chave = situacao ?? "antes";
  const Icone = ICONE[chave];
  return (
    <span className={cn("inline-flex items-center gap-1.5 whitespace-nowrap", COR[chave], className)}>
      <Icone aria-hidden className="size-4 shrink-0" strokeWidth={2} />
      <span className={chave === "desligado" || chave === "antes" ? "text-texto-suave" : undefined}>{rotuloSituacao(situacao)}</span>
    </span>
  );
}

/** Situação de uma linha da lista: no afastado, o tipo e o período aparecem ao passar o mouse (ou focar). */
export function SituacaoDaLinha({
  situacao,
  afastamento,
  className,
}: {
  situacao: Situacao | null | undefined;
  afastamento?: { tipo: string; inicio: string; fim?: string | null } | null | undefined;
  className?: string;
}) {
  if (situacao !== "afastado" || !afastamento) return <SeloSituacao situacao={situacao} {...(className ? { className } : {})} />;
  const texto = `${afastamento.tipo} · desde ${formatarData(afastamento.inicio)}${afastamento.fim ? ` até ${formatarData(afastamento.fim)}` : ""}`;
  return (
    <Dica texto={texto} lado="acima">
      <span tabIndex={0} className="inline-flex rounded-md outline-none focus-visible:ring-2 focus-visible:ring-foco">
        <SeloSituacao situacao={situacao} {...(className ? { className } : {})} />
      </span>
    </Dica>
  );
}

/** Matrícula `#N` (D29), em fonte mono. */
export function Matricula({ n, className }: { n: number | null | undefined; className?: string }) {
  // Sem matrícula (vínculo sem número, ou pessoa sem vínculo): um traço, sem o "#".
  if (n == null) return <span className={cn("text-texto-fraco", className)}>—</span>;
  return <span className={cn("font-mono tabular-nums", className)}>#{n}</span>;
}

/** Mudança agendada como chip na célula: "→ Téc. de enfermagem em 01/01/27". */
export function ChipAgendada({ a }: { a: Agendada }) {
  return (
    <span className="inline-flex max-w-full items-center gap-1 rounded-full bg-info-fundo px-2 py-0.5 text-xs font-medium text-info">
      <Clock3 aria-hidden className="size-3 shrink-0" />
      <span className="truncate">
        <span className="sr-only">Mudança agendada: </span>→ {abreviar(a.valor)} em {formatarDataCurta(a.a_partir_de)}
      </span>
    </span>
  );
}

/** Nome de cargo mais curto para caber no chip. */
function abreviar(t: string): string {
  return t.replace("Técnico(a) de enfermagem", "Téc. enf.").replace("Cuidador(a) de idosos", "Cuidador(a)");
}
