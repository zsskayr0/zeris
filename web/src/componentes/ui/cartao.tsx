import type { ReactNode } from "react";
import { cn } from "@/lib/utils";

export function Cartao({ titulo, acao, children, className }: {
  titulo?: ReactNode;
  acao?: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  return (
    <section className={cn("rounded-2xl bg-superficie shadow-suave", className)}>
      {(titulo || acao) && (
        <header className="flex items-center justify-between gap-4 px-5 pt-4 pb-1">
          {titulo && <h2 className="text-lg font-semibold tracking-tight">{titulo}</h2>}
          {acao}
        </header>
      )}
      <div className="px-5 py-4">{children}</div>
    </section>
  );
}
