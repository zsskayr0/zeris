import { type ForwardedRef, forwardRef, type InputHTMLAttributes, type Ref, useId } from "react";
import { cn } from "@/lib/utils";

export type Opcao<V extends string> = { valor: V; rotulo: string; descricao?: string };

type Props<V extends string> = Omit<InputHTMLAttributes<HTMLInputElement>, "type" | "value"> & {
  legenda: string;
  opcoes: readonly Opcao<V>[];
  erro?: string | undefined;
};

/**
 * Escolha única entre poucas opções, todas à vista e com descrição (no lugar da caixa de seleção nativa).
 * Recebe o `register` do React Hook Form, aplicado a cada rádio.
 */
function OpcoesInterno<V extends string>(
  { legenda, opcoes, erro, className, ...entrada }: Props<V>,
  ref: ForwardedRef<HTMLInputElement>,
) {
  const id = useId();
  return (
    <fieldset className={cn("flex flex-col gap-2", className)} aria-describedby={erro ? `${id}-erro` : undefined}>
      <legend className="mb-1 text-sm font-semibold">{legenda}</legend>
      {opcoes.map((o) => (
        <label
          key={o.valor}
          className="flex cursor-pointer gap-3 rounded-xl border border-borda-controle bg-campo px-3 py-2.5 transition-colors hover:bg-superficie-forte has-checked:border-primaria has-checked:bg-primaria-fundo"
        >
          <input ref={ref} type="radio" value={o.valor} className="mt-1 accent-primaria" {...entrada} />
          <span className="flex flex-col">
            <span className="font-medium">{o.rotulo}</span>
            {o.descricao && <span className="text-sm text-texto-suave">{o.descricao}</span>}
          </span>
        </label>
      ))}
      {erro && (
        <p id={`${id}-erro`} className="text-sm text-perigo">
          {erro}
        </p>
      )}
    </fieldset>
  );
}

export const Opcoes = forwardRef(OpcoesInterno) as <V extends string>(
  p: Props<V> & { ref?: Ref<HTMLInputElement> },
) => ReturnType<typeof OpcoesInterno>;
