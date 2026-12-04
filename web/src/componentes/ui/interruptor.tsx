import { useId } from "react";
import { cn } from "@/lib/utils";

/** Interruptor liga/desliga (estilo Apple), com rótulo e ajuda curta opcional. */
export function Interruptor({
  rotulo,
  ajuda,
  ligado,
  aoMudar,
}: {
  rotulo: string;
  ajuda?: string;
  ligado: boolean;
  aoMudar: (v: boolean) => void;
}) {
  const id = useId();
  return (
    <div className="flex items-center justify-between gap-4">
      <div className="flex flex-col">
        <span id={id} className="font-medium">
          {rotulo}
        </span>
        {ajuda && <span className="text-sm text-texto-suave">{ajuda}</span>}
      </div>
      <button
        type="button"
        role="switch"
        aria-checked={ligado}
        aria-labelledby={id}
        onClick={() => aoMudar(!ligado)}
        className={cn(
          "relative h-7 w-12 shrink-0 rounded-full transition-colors duration-300",
          ligado ? "bg-primaria" : "bg-texto/20",
        )}
      >
        <span
          aria-hidden
          className={cn(
            "absolute top-0.5 left-0.5 size-6 rounded-full bg-sobre-primaria shadow-suave transition-transform duration-300 ease-mola",
            ligado && "translate-x-5",
            !ligado && "bg-superficie-elevada",
          )}
        />
      </button>
    </div>
  );
}
