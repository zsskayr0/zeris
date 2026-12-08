import { cva, type VariantProps } from "class-variance-authority";
import { LoaderCircle } from "lucide-react";
import type { ButtonHTMLAttributes, Ref } from "react";
import { cn } from "@/lib/utils";

const estilos = cva(
  "inline-flex items-center justify-center gap-2 rounded-xl font-semibold whitespace-nowrap transition-all duration-200 ease-mola active:scale-97 disabled:cursor-not-allowed disabled:opacity-60 disabled:active:scale-100",
  {
    variants: {
      variante: {
        primaria: "bg-primaria text-sobre-primaria hover:bg-primaria-forte",
        secundaria: "bg-texto/8 text-texto hover:bg-texto/12",
        fantasma: "text-texto-suave hover:bg-superficie-forte hover:text-texto",
        perigo: "bg-perigo text-sobre-primaria hover:opacity-90",
      },
      tamanho: {
        normal: "h-10 px-4 text-base",
        pequeno: "h-8 rounded-lg px-3 text-sm",
      },
    },
    defaultVariants: { variante: "primaria", tamanho: "normal" },
  },
);

/** As mesmas classes, para um link com cara de botão (ex.: `tel:` no "Agora"). */
export const classeBotao = estilos;

type Props = ButtonHTMLAttributes<HTMLButtonElement> & VariantProps<typeof estilos> & { carregando?: boolean; ref?: Ref<HTMLButtonElement> };

/** Botão primitivo único: todo botão da interface passa por aqui. */
export function Botao({ className, variante, tamanho, carregando, disabled, children, type, ...resto }: Props) {
  return (
    <button
      type={type ?? "button"}
      className={cn(estilos({ variante, tamanho }), className)}
      disabled={disabled || carregando}
      aria-busy={carregando || undefined}
      {...resto}
    >
      {carregando && <LoaderCircle aria-hidden className="size-4 animate-spin" />}
      {children}
    </button>
  );
}
