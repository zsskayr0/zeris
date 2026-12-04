import type { CSSProperties } from "react";
import { cn } from "@/lib/utils";

/**
 * Logo provisório do ZERIS (D25): um bonequinho genérico — cabeça e ombros —, até existir um logo de verdade.
 * Desenhado em 64×64; as duas partes são caminhos fechados, para a versão animada poder traçá-las.
 */
export const PARTES_DA_MARCA = [
  "M 32 7 C 38.6 7 44 12.4 44 19 C 44 25.6 38.6 31 32 31 C 25.4 31 20 25.6 20 19 C 20 12.4 25.4 7 32 7 Z",
  "M 9 57 C 9 44.5 19.3 35.5 32 35.5 C 44.7 35.5 55 44.5 55 57 C 55 58.7 53.7 60 52 60 L 12 60 C 10.3 60 9 58.7 9 57 Z",
] as const;

/** Marca parada, na cor do texto atual (`currentColor`). */
export function Marca({ className }: { className?: string }) {
  return (
    <svg viewBox="0 0 64 64" aria-hidden className={className} fill="currentColor">
      {PARTES_DA_MARCA.map((d) => (
        <path key={d} d={d} />
      ))}
    </svg>
  );
}

/** Selo da marca: o bonequinho num quadrado arredondado na cor de destaque. */
export function SeloMarca({ className }: { className?: string }) {
  return (
    <span className={cn("grid size-9 shrink-0 place-items-center rounded-xl bg-primaria text-sobre-primaria", className)}>
      <Marca className="size-3/5" />
    </span>
  );
}

/**
 * Marca animada da tela de entrada: cada parte é traçada, preenche,
 * respira, apaga e recomeça. Com "reduzir movimento" fica só a marca parada.
 */
export function MarcaAnimada({ tamanho = 72, className }: { tamanho?: number; className?: string }) {
  return (
    <svg viewBox="0 0 64 64" width={tamanho} height={tamanho} aria-hidden className={cn("marca-animada", className)}>
      <defs>
        <linearGradient id="marca-animada-grad" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0" className="marca-grad-inicio" />
          <stop offset="1" className="marca-grad-fim" />
        </linearGradient>
      </defs>
      {PARTES_DA_MARCA.map((d, i) => (
        <g key={d} className="marca-animada-parte" style={{ "--i": i } as CSSProperties}>
          <path d={d} pathLength={1} className="marca-animada-preenchimento" fill="url(#marca-animada-grad)" />
          <path d={d} pathLength={1} className="marca-animada-traco marca-traco" fill="none" strokeWidth={1.2} strokeLinejoin="round" />
        </g>
      ))}
    </svg>
  );
}
