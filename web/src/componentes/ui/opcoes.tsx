import { type ForwardedRef, forwardRef, type InputHTMLAttributes, type Ref, useId } from "react";
import { cn } from "@/lib/utils";

export type Opcao<V extends string> = { valor: V; rotulo: string; descricao?: string };

type Props<V extends string> = Omit<InputHTMLAttributes<HTMLInputElement>, "type" | "value"> & {
  legenda: string;
  opcoes: readonly Opcao<V>[];
  erro?: string | undefined;
};

/**
 * Escolha única entre poucas opções, em linhas compactas (no lugar da caixa de seleção nativa); a descrição
 * aparece só na escolhida.
 * Recebe o `register` do React Hook Form, aplicado a cada rádio.
 */
function OpcoesInterno<V extends string>(
  { legenda, opcoes, erro, className, ...entrada }: Props<V>,
  ref: ForwardedRef<HTMLInputElement>,
) {
  const id = useId();
  return (
    <fieldset className={cn("flex flex-col gap-2", className)} aria-describedby={erro ? `${id}-erro` : undefined}>
      <legend className="mb-2 text-xs font-semibold tracking-wide text-texto-fraco uppercase">{legenda}</legend>
      <div className="divide-y divide-borda rounded-xl border border-borda bg-superficie">
      {opcoes.map((o) => (
        <label
          key={o.valor}
          className="group relative flex min-h-10 cursor-pointer items-center gap-3 px-3 py-2 transition-colors first:rounded-t-xl last:rounded-b-xl hover:bg-texto/6 has-focus-visible:outline-2 has-focus-visible:-outline-offset-2 has-focus-visible:outline-foco"
        >
          {/* Rádio próprio: o nativo fica invisível por cima do cartão, para o clique, o teclado e o leitor de tela. */}
          <input ref={ref} type="radio" value={o.valor} className="peer absolute inset-0 size-full cursor-pointer appearance-none opacity-0" {...entrada} />
          <span
            aria-hidden
            className="grid size-4 shrink-0 place-items-center rounded-full border-2 border-borda-controle transition-colors peer-checked:border-primaria peer-checked:bg-primaria"
          >
            <span className="size-1.5 rounded-full bg-sobre-primaria opacity-0 group-has-checked:opacity-100" />
          </span>
          <span className="flex flex-col">
            <span className="font-medium">{o.rotulo}</span>
            {o.descricao && <span className="hidden text-xs text-texto-suave group-has-checked:block">{o.descricao}</span>}
          </span>
        </label>
      ))}
      </div>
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
