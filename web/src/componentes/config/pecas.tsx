import type { LucideIcon } from "lucide-react";
import { type ReactNode, useId } from "react";
import { ancoraDe } from "@/lib/busca-config";
import { cn } from "@/lib/utils";

/** Peças comuns das telas de Configurações: cabeçalho, grupo e linha de configuração. */

export function Cabecalho({ titulo, children }: { titulo: string; children?: ReactNode }) {
  return (
    <div className="flex min-h-8 flex-wrap items-center justify-between gap-2">
      <h2 className="font-display text-xl">{titulo}</h2>
      {children}
    </div>
  );
}

/** Título pequeno em maiúsculas e, abaixo, o grupo: as linhas se separam por um fio quase invisível. */
export function Secao({ titulo, children, className }: { titulo: string; children: ReactNode; className?: string }) {
  const id = useId();
  return (
    <section aria-labelledby={id} data-config={ancoraDe(titulo)} className="scroll-mt-4">
      <h3 id={id} className="mb-2 text-xs font-semibold tracking-wide text-texto-fraco uppercase">
        {titulo}
      </h3>
      <div className={cn("divide-y divide-borda rounded-2xl border border-borda bg-superficie", className)}>{children}</div>
    </section>
  );
}

/** Rótulo à esquerda, controle à direita. Sem espaço (celular), o controle desce para a linha de baixo. */
export function Linha({
  Icone,
  titulo,
  descricao,
  children,
}: {
  Icone: LucideIcon;
  titulo: string;
  descricao?: ReactNode;
  children?: ReactNode;
}) {
  return (
    <div data-config={ancoraDe(titulo)} className="flex min-h-14 scroll-mt-4 flex-wrap items-center gap-x-3 gap-y-2 px-4 py-2.5">
      <Icone aria-hidden className="size-4.5 shrink-0 text-primaria" strokeWidth={1.75} />
      <span className="flex min-w-32 flex-1 flex-col">
        <span className="font-medium">{titulo}</span>
        {descricao && <span className="text-xs text-texto-fraco">{descricao}</span>}
      </span>
      {children && <div className="flex max-w-full items-center justify-end gap-2">{children}</div>}
    </div>
  );
}
