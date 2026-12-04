import { forwardRef, type InputHTMLAttributes, type ReactNode, useId } from "react";
import { cn } from "@/lib/utils";

type Props = InputHTMLAttributes<HTMLInputElement> & {
  rotulo: string;
  erro?: string | undefined;
  dica?: ReactNode;
};

/** Campo de texto com rótulo, dica e erro ligados por `aria-describedby`. */
export const Campo = forwardRef<HTMLInputElement, Props>(function Campo(
  { rotulo, erro, dica, className, id, ...resto },
  ref,
) {
  const gerado = useId();
  const idCampo = id ?? gerado;
  const idDica = `${idCampo}-dica`;
  const idErro = `${idCampo}-erro`;
  const descritores = [dica ? idDica : null, erro ? idErro : null].filter(Boolean).join(" ") || undefined;
  return (
    <div className="flex flex-col gap-1.5">
      <label htmlFor={idCampo} className="text-sm font-semibold">
        {rotulo}
      </label>
      <input
        ref={ref}
        id={idCampo}
        aria-invalid={erro ? true : undefined}
        aria-describedby={descritores}
        className={cn(
          "h-11 rounded-lg border border-borda-controle bg-campo px-3 text-base text-texto transition-colors focus-visible:border-primaria",
          erro && "border-perigo",
          className,
        )}
        {...resto}
      />
      {dica && (
        <p id={idDica} className="text-sm text-texto-fraco">
          {dica}
        </p>
      )}
      {erro && (
        <p id={idErro} className="text-sm text-perigo">
          {erro}
        </p>
      )}
    </div>
  );
});
