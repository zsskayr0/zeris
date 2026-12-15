// Ícone e cor de cada tipo de ocorrência (pelo efeito), iguais na lista e no popup. Só apresentação.
import { Ban, CalendarClock, CalendarOff, CircleHelp, FileText, Gavel, HeartPulse, NotebookPen, Palmtree, Repeat, Star, TriangleAlert, UserRoundPlus } from "lucide-react";
import type { ComponentType } from "react";
import type { EfeitoOcorrencia } from "@/api/ocorrencias";
import { cn } from "@/lib/utils";

type Visual = { Icone: ComponentType<{ className?: string; "aria-hidden"?: boolean }>; tom: string };

const VISUAL: Record<EfeitoOcorrencia, Visual> = {
  falta: { Icone: CalendarOff, tom: "bg-perigo-fundo text-perigo" },
  falta_parcial: { Icone: CalendarClock, tom: "bg-perigo-fundo text-perigo" },
  atestado: { Icone: HeartPulse, tom: "bg-aviso-fundo text-aviso" },
  afastamento: { Icone: Ban, tom: "bg-aviso-fundo text-aviso" },
  ferias: { Icone: Palmtree, tom: "bg-sucesso-fundo text-sucesso" },
  extra: { Icone: UserRoundPlus, tom: "bg-sucesso-fundo text-sucesso" },
  extra_externo: { Icone: UserRoundPlus, tom: "bg-sucesso-fundo text-sucesso" },
  feriado_trabalhado: { Icone: Star, tom: "bg-info-fundo text-info" },
  troca: { Icone: Repeat, tom: "bg-info-fundo text-info" },
  aviso_previo: { Icone: FileText, tom: "bg-texto/8 text-texto-suave" },
  advertencia: { Icone: TriangleAlert, tom: "bg-aviso-fundo text-aviso" },
  suspensao: { Icone: Gavel, tom: "bg-perigo-fundo text-perigo" },
  anotacao: { Icone: NotebookPen, tom: "bg-texto/8 text-texto-suave" },
};

export const visualDoEfeito = (e: EfeitoOcorrencia | null | undefined): Visual => (e ? VISUAL[e] : undefined) ?? { Icone: CircleHelp, tom: "bg-texto/8 text-texto-suave" };

/** O quadradinho colorido com o ícone do tipo. */
export function IconeDoTipo({ efeito, className }: { efeito: EfeitoOcorrencia | null | undefined; className?: string }) {
  const { Icone, tom } = visualDoEfeito(efeito);
  return (
    <span aria-hidden className={cn("grid size-9 shrink-0 place-items-center rounded-xl", tom, className)}>
      <Icone aria-hidden className="size-4.5" />
    </span>
  );
}
