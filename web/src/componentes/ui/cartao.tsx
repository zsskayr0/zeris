import type { ReactNode } from "react";
import { cn } from "@/lib/utils";

export function Cartao({ titulo, acao, children, className }: {
  titulo?: ReactNode;
  acao?: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  return (
    <section className={cn("rounded-2xl border border-borda bg-superficie", className)}>
      {(titulo || acao) && (
        <header className="flex items-center justify-between gap-4 border-b border-borda px-5 py-4">
          {titulo && <h2 className="text-lg font-semibold">{titulo}</h2>}
          {acao}
        </header>
      )}
      <div className="px-5 py-4">{children}</div>
    </section>
  );
}
