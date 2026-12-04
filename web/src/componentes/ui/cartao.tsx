import type { ReactNode } from "react";
import { cn } from "@/lib/utils";

export function Cartao({ titulo, acao, children, className }: {
  titulo?: ReactNode;
  acao?: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  return (
    <section className={cn("rounded-lg border border-borda bg-fundo", className)}>
      {(titulo || acao) && (
        <header className="flex items-center justify-between gap-4 border-b border-borda px-4 py-3">
          {titulo && <h2 className="text-lg font-semibold">{titulo}</h2>}
          {acao}
        </header>
      )}
      <div className="px-4 py-3">{children}</div>
    </section>
  );
}
