import { X } from "lucide-react";
import { type ReactNode, useEffect, useId, useRef } from "react";
import { useTravaRolagem } from "@/lib/trava-rolagem";
import { cn } from "@/lib/utils";

/**
 * Diálogo modal sobre o `<dialog>` (foco preso, Esc e foco devolvido ficam com o navegador), com aparência
 * própria: vidro sobre véu desfocado; no celular, painel que sobe de baixo. Nada da moldura nativa aparece.
 * O conteúdo só existe enquanto está aberto, então cada abertura começa do zero.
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
  useTravaRolagem(aberto);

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
      onClick={(e) => {
        // Clique no véu (fora da caixa) fecha, como nos painéis do sistema.
        if (e.target === e.currentTarget) aoFechar();
      }}
      className={cn(
        "dialogo vidro-elevado w-full max-w-lg overflow-hidden p-0 text-texto shadow-elevada",
        "max-sm:mx-0 max-sm:mt-auto max-sm:mb-0 max-sm:max-w-none max-sm:rounded-t-3xl sm:m-auto sm:rounded-3xl",
        className,
      )}
    >
      {aberto && (
        <div className="flex max-h-dvh flex-col max-sm:area-segura-inferior">
          <div aria-hidden className="mx-auto mt-2 h-1.5 w-10 rounded-full bg-texto/20 sm:hidden" />
          <header className="flex items-start justify-between gap-4 px-6 pt-5 pb-2">
            <div className="flex flex-col gap-1">
              <h2 id={idTitulo} className="text-xl font-semibold tracking-tight">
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
              className="grid size-8 shrink-0 place-items-center rounded-full bg-texto/8 text-texto-suave transition-colors hover:bg-texto/14 hover:text-texto"
              aria-label="Fechar"
            >
              <X aria-hidden className="size-4" />
            </button>
          </header>
          <div className="flex flex-col gap-5 overflow-y-auto overscroll-contain px-6 pt-2 pb-6">{children}</div>
        </div>
      )}
    </dialog>
  );
}
