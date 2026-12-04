import { X } from "lucide-react";
import { type ReactNode, useEffect, useId, useRef } from "react";
import { cn } from "@/lib/utils";

/**
 * Diálogo modal sobre o `<dialog>` nativo: o navegador cuida do foco preso, do Esc e de devolver o foco a
 * quem abriu. O conteúdo só existe enquanto está aberto, então cada abertura começa do zero.
 */
export function Dialogo({
  aberto,
  aoFechar,
  titulo,
  descricao,
  children,
  className,
}: {
  aberto: boolean;
  aoFechar: () => void;
  titulo: ReactNode;
  descricao?: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const idTitulo = useId();
  const idDescricao = useId();

  useEffect(() => {
    const d = ref.current;
    if (!d) return;
    if (aberto && !d.open) {
      d.showModal();
      // O `autoFocus` do React roda antes de o diálogo abrir e se perde; `data-autofocus` marca o alvo.
      d.querySelector<HTMLElement>("[data-autofocus]")?.focus();
    }
    if (!aberto && d.open) d.close();
  }, [aberto]);

  return (
    <dialog
      ref={ref}
      aria-labelledby={idTitulo}
      aria-describedby={descricao ? idDescricao : undefined}
      onClose={aoFechar}
      className={cn(
        "m-auto w-full max-w-lg rounded-lg border border-borda bg-fundo p-0 text-texto backdrop:bg-texto/40",
        className,
      )}
    >
      {aberto && (
        <div className="flex max-h-dvh flex-col">
          <header className="flex items-start justify-between gap-4 border-b border-borda px-5 py-4">
            <div className="flex flex-col gap-1">
              <h2 id={idTitulo} className="text-lg font-semibold">
                {titulo}
              </h2>
              {descricao && (
                <p id={idDescricao} className="text-texto-suave">
                  {descricao}
                </p>
              )}
            </div>
            <button
              type="button"
              onClick={aoFechar}
              className="rounded-md p-1 text-texto-suave hover:bg-superficie-forte"
              aria-label="Fechar"
            >
              <X aria-hidden className="size-5" />
            </button>
          </header>
          <div className="flex flex-col gap-5 overflow-y-auto px-5 py-4">{children}</div>
        </div>
      )}
    </dialog>
  );
}
