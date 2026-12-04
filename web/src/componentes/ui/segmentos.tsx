import { type KeyboardEvent, type ReactNode, useRef } from "react";
import { cn } from "@/lib/utils";

/**
 * Controle segmentado (estilo Apple): escolha única entre poucas opções, numa pílula com o item ativo destacado.
 * Semântica de grupo de rádios: setas mudam a escolha, só o item ativo recebe Tab.
 */
export function Segmentos<V extends string>({
  rotulo,
  opcoes,
  valor,
  aoMudar,
  className,
}: {
  rotulo: string;
  opcoes: ReadonlyArray<{ valor: V; rotulo: string; icone?: ReactNode }>;
  valor: V;
  aoMudar: (v: V) => void;
  className?: string;
}) {
  const grupo = useRef<HTMLDivElement>(null);
  const indice = Math.max(0, opcoes.findIndex((o) => o.valor === valor));

  function teclas(e: KeyboardEvent) {
    const delta = e.key === "ArrowRight" || e.key === "ArrowDown" ? 1 : e.key === "ArrowLeft" || e.key === "ArrowUp" ? -1 : 0;
    if (!delta) return;
    e.preventDefault();
    const proximo = (indice + delta + opcoes.length) % opcoes.length;
    aoMudar(opcoes[proximo]!.valor);
    grupo.current?.querySelectorAll<HTMLElement>('[role="radio"]')[proximo]?.focus();
  }

  return (
    <div
      ref={grupo}
      role="radiogroup"
      aria-label={rotulo}
      onKeyDown={teclas}
      className={cn("relative inline-grid auto-cols-fr grid-flow-col rounded-xl bg-texto/8 p-1", className)}
    >
      {opcoes.map((o) => {
        const ativo = o.valor === valor;
        return (
          <button
            key={o.valor}
            type="button"
            role="radio"
            aria-checked={ativo}
            tabIndex={ativo ? 0 : -1}
            onClick={() => aoMudar(o.valor)}
            className={cn(
              "flex items-center justify-center gap-2 rounded-lg px-3 py-1.5 text-sm font-semibold whitespace-nowrap transition-all duration-300 ease-mola",
              ativo ? "bg-superficie-elevada text-texto shadow-suave" : "text-texto-suave hover:text-texto",
            )}
          >
            {o.icone}
            {o.rotulo}
          </button>
        );
      })}
    </div>
  );
}
