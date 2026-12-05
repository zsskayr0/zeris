import { cn } from "@/lib/utils";

/** Interruptor liga/desliga. O rótulo visível é o da linha; aqui ele vira o nome acessível. */
export function Interruptor({ rotulo, ligado, aoMudar }: { rotulo: string; ligado: boolean; aoMudar: (v: boolean) => void }) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={ligado}
      aria-label={rotulo}
      onClick={() => aoMudar(!ligado)}
      className={cn(
        "relative h-5 w-9 shrink-0 overflow-hidden rounded-full border transition-colors duration-200",
        ligado ? "border-primaria bg-primaria" : "border-borda-controle bg-superficie-forte",
      )}
    >
      <span
        aria-hidden
        className={cn(
          "absolute top-1/2 left-0.5 size-3 -translate-y-1/2 rounded-full transition-all duration-200 ease-saida",
          ligado ? "translate-x-4 bg-sobre-primaria" : "translate-x-0 bg-texto-fraco",
        )}
      />
    </button>
  );
}
