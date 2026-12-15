import { type KeyboardEvent, type ReactNode, useRef } from "react";
import { Dica } from "@/componentes/ui/dica";
import { cn } from "@/lib/utils";

/**
 * Controle segmentado: células de largura igual e um realce que desliza entre elas.
 * Semântica de grupo de rádios: setas mudam a escolha, só o item ativo recebe Tab.
 */
export function Segmentos<V extends string>({
  rotulo,
  opcoes,
  valor,
  aoMudar,
  className,
  soIcone = false,
}: {
  rotulo: string;
  opcoes: ReadonlyArray<{ valor: V; rotulo: string; icone?: ReactNode }>;
  valor: V;
  aoMudar: (v: V) => void;
  className?: string;
  /** Só o ícone na célula; o rótulo vira nome acessível e dica (exige `icone` em todas). */
  soIcone?: boolean;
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
      className={cn("trilho relative inline-grid max-w-full auto-cols-fr grid-flow-col overflow-hidden rounded-lg border border-borda p-1", className)}
    >
      <span
        aria-hidden
        className="trilho-realce absolute inset-y-1 left-1 rounded-md border border-borda shadow-suave transition-transform duration-500 ease-saida"
        style={{ width: `calc((100% - 0.5rem) / ${opcoes.length})`, transform: `translateX(${indice * 100}%)` }}
      />
      {opcoes.map((o) => {
        const ativo = o.valor === valor;
        const botao = (
          <button
            key={o.valor}
            type="button"
            role="radio"
            aria-checked={ativo}
            aria-label={soIcone ? o.rotulo : undefined}
            tabIndex={ativo ? 0 : -1}
            onClick={() => aoMudar(o.valor)}
            className={cn(
              "relative z-10 flex h-8 items-center justify-center gap-1.5 rounded-md px-2.5 text-xs font-medium whitespace-nowrap transition-colors",
              ativo ? "text-texto" : "text-texto-fraco hover:text-texto-suave",
            )}
          >
            {o.icone}
            {soIcone ? null : o.rotulo}
          </button>
        );
        return soIcone ? (
          <Dica key={o.valor} texto={o.rotulo} lado="abaixo-inicio">
            {botao}
          </Dica>
        ) : (
          botao
        );
      })}
    </div>
  );
}
