// Competência ‹ nov/2026 › (Ocorrências e Perfil › Ocorrências).
import { ChevronLeft, ChevronRight } from "lucide-react";
import { rotuloCompetencia, somarCompetencia } from "@/telas/ocorrencias/entrada";

export function SeletorCompetencia({ competencia, aoMudar }: { competencia: string; aoMudar: (c: string) => void }) {
  return (
    <div role="group" aria-label="Competência" className="flex items-center gap-1 rounded-full bg-superficie p-1 shadow-suave">
      <button
        type="button"
        aria-label="Mês anterior"
        onClick={() => aoMudar(somarCompetencia(competencia, -1))}
        className="grid size-9 place-items-center rounded-full text-texto-suave hover:bg-texto/8 hover:text-texto"
      >
        <ChevronLeft aria-hidden className="size-4.5" />
      </button>
      <span aria-live="polite" className="min-w-24 text-center font-display text-lg font-semibold tabular-nums">
        {rotuloCompetencia(competencia)}
      </span>
      <button
        type="button"
        aria-label="Mês seguinte"
        onClick={() => aoMudar(somarCompetencia(competencia, 1))}
        className="grid size-9 place-items-center rounded-full text-texto-suave hover:bg-texto/8 hover:text-texto"
      >
        <ChevronRight aria-hidden className="size-4.5" />
      </button>
    </div>
  );
}
