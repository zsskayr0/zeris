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
          className="group relative flex cursor-pointer items-start gap-3 rounded-2xl bg-texto/6 px-3.5 py-3 ring-primaria transition-all duration-200 hover:bg-texto/10 has-checked:bg-primaria-fundo has-checked:ring-2 has-focus-visible:outline-2 has-focus-visible:outline-offset-2 has-focus-visible:outline-foco active:scale-99"
        >
          {/* Rádio próprio: o nativo fica invisível por cima do cartão, para o clique, o teclado e o leitor de tela. */}
          <input ref={ref} type="radio" value={o.valor} className="peer absolute inset-0 size-full cursor-pointer appearance-none rounded-2xl opacity-0" {...entrada} />
          <span
            aria-hidden
            className="mt-0.5 grid size-5 shrink-0 place-items-center rounded-full border-2 border-borda-controle transition-colors peer-checked:border-primaria peer-checked:bg-primaria"
          >
            <span className="size-2 rounded-full bg-sobre-primaria opacity-0 group-has-checked:opacity-100" />
          </span>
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
