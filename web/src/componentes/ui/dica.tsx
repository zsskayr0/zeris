import { type CSSProperties, cloneElement, type FocusEvent, type MouseEvent, type ReactElement, type Ref, useId, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { type Lado, TRANSLADO, usePosicao } from "@/componentes/ui/flutuante";
import { destinoPortal, subirCamada } from "@/componentes/ui/portal";
import { cn } from "@/lib/utils";

type Gatilho = ReactElement<{
  ref?: Ref<HTMLElement>;
  onMouseEnter?: (e: MouseEvent) => void;
  onMouseLeave?: (e: MouseEvent) => void;
  onFocus?: (e: FocusEvent) => void;
  onBlur?: (e: FocusEvent) => void;
  "aria-describedby"?: string;
}>;

/**
 * Balão de dica próprio (nunca o `title` nativo, D26). Aparece no hover e no foco pelo teclado; o texto também
 * fica como descrição acessível do gatilho. Com `desligada`, o gatilho segue sem balão (ex.: menu expandido).
 */
export function Dica({
  texto,
  lado = "direita",
  desligada = false,
  children,
}: {
  texto: string;
  lado?: Lado;
  desligada?: boolean;
  children: Gatilho;
}) {
  const [aberta, setAberta] = useState(false);
  const ancora = useRef<HTMLElement | null>(null);
  const id = useId();
  const visivel = aberta && !desligada;
  const pos = usePosicao(ancora, visivel, lado);
  const p = children.props;
  const gatilho = cloneElement(children, {
    ref: (el: HTMLElement | null) => {
      ancora.current = el;
      // Mantém o ref do próprio gatilho (ex.: âncora de um balão).
      if (typeof p.ref === "function") p.ref(el);
      else if (p.ref) (p.ref as { current: HTMLElement | null }).current = el;
    },
    onMouseEnter: (e: MouseEvent) => {
      setAberta(true);
      p.onMouseEnter?.(e);
    },
    onMouseLeave: (e: MouseEvent) => {
      setAberta(false);
      p.onMouseLeave?.(e);
    },
    onFocus: (e: FocusEvent) => {
      if ((e.target as HTMLElement).matches(":focus-visible")) setAberta(true);
      p.onFocus?.(e);
    },
    onBlur: (e: FocusEvent) => {
      setAberta(false);
      p.onBlur?.(e);
    },
    "aria-describedby": visivel ? id : p["aria-describedby"],
  });
  return (
    <>
      {gatilho}
      {visivel &&
        pos &&
        createPortal(
          <div ref={subirCamada} data-flutuante className="pointer-events-none fixed z-50" style={{ top: pos.top, left: pos.left, transform: TRANSLADO[lado] }}>
            <div
              id={id}
              role="tooltip"
              className={cn(
                "vidro-elevado anima-painel rounded-lg px-2.5 py-1 text-sm font-medium text-texto shadow-elevada",
                // Explicações longas (o `ƒ` dos campos calculados) quebram linha; rótulos curtos, não.
                texto.length > 40 ? "w-max max-w-72" : "whitespace-nowrap",
              )}
              style={{ "--origem": pos.origem } as CSSProperties}
            >
              {texto}
            </div>
          </div>,
          destinoPortal(ancora.current),
        )}
    </>
  );
}
