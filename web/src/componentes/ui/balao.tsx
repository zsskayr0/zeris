import { type CSSProperties, type KeyboardEvent, type ReactNode, type RefObject, useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { type Lado, TRANSLADO, usePosicao } from "@/componentes/ui/flutuante";
import { destinoPortal, subirCamada } from "@/componentes/ui/portal";
import { cn } from "@/lib/utils";

/**
 * Balão flutuante próprio (popover não modal), preso a um elemento âncora: filtros, colunas, calendário, vigência.
 * Esc e clique fora fecham e o foco volta para a âncora; Tab circula dentro. Nada nativo do navegador (D26).
 * No celular (tela estreita), vira um painel que sobe da base.
 */
const MARGEM = 12;

export function Balao({
  ancora,
  aberto,
  aoFechar,
  rotulo,
  lado = "abaixo-inicio",
  children,
  className,
}: {
  ancora: RefObject<HTMLElement | null>;
  aberto: boolean;
  aoFechar: () => void;
  rotulo: string;
  lado?: Lado;
  children: ReactNode;
  className?: string;
}) {
  const painel = useRef<HTMLDivElement>(null);
  const pos = usePosicao(ancora, aberto, lado);
  const id = useId();
  const celular = globalThis.matchMedia?.("(max-width: 47.99rem)").matches === true;

  // Altura do painel, para que um balão alto (vigência, calendário) suba e caiba na janela em vez de vazar embaixo.
  const [altura, setAltura] = useState(0);
  useLayoutEffect(() => {
    const p = painel.current;
    if (!p || typeof ResizeObserver === "undefined") return;
    const o = new ResizeObserver(() => setAltura(p.offsetHeight));
    o.observe(p);
    setAltura(p.offsetHeight);
    return () => o.disconnect();
  });

  const fecharRef = useRef(aoFechar);
  fecharRef.current = aoFechar;
  const visivel = aberto && (pos !== null || celular);

  // Ao abrir: foco no campo marcado com `data-autofocus`, senão no primeiro controle.
  useEffect(() => {
    if (!visivel) return;
    const p = painel.current;
    const alvo = p?.querySelector<HTMLElement>("[data-autofocus]") ?? p?.querySelector<HTMLElement>("input, button, [tabindex='0']");
    alvo?.focus({ preventScroll: true });
  }, [visivel]);

  useEffect(() => {
    if (!aberto) return;
    const fora = (e: PointerEvent) => {
      const t = e.target as Node;
      if (painel.current?.contains(t) || ancora.current?.contains(t)) return;
      // Outra camada flutuante (a lista de um seletor, o calendário de um campo de data) aberta de dentro deste
      // balão fica num portal fora dele: clicar nela não é "clicar fora".
      if (t instanceof Element && t.closest("[data-flutuante]")) return;
      fecharRef.current();
    };
    document.addEventListener("pointerdown", fora);
    return () => document.removeEventListener("pointerdown", fora);
  }, [aberto, ancora]);

  if (!visivel) return null;

  function teclas(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.stopPropagation();
      e.preventDefault();
      aoFechar();
      ancora.current?.focus();
      return;
    }
    if (e.key !== "Tab") return;
    const focaveis = [
      ...(painel.current?.querySelectorAll<HTMLElement>("input:not([disabled]), button:not([disabled]), [tabindex='0']") ?? []),
    ];
    const primeiro = focaveis[0];
    const ultimo = focaveis.at(-1);
    if (e.shiftKey && document.activeElement === primeiro) {
      e.preventDefault();
      ultimo?.focus();
    } else if (!e.shiftKey && document.activeElement === ultimo) {
      e.preventDefault();
      primeiro?.focus();
    }
  }

  const conteudo = (
    <div
      ref={painel}
      id={id}
      role="dialog"
      aria-label={rotulo}
      onKeyDown={teclas}
      className={cn(
        "vidro-elevado flex flex-col rounded-2xl text-texto shadow-elevada ring-1 ring-texto/10",
        celular ? "anima-subir balao-folha w-full overflow-y-auto rounded-b-none p-4 area-segura-inferior" : "anima-painel balao-limite overflow-y-auto p-3",
        className,
      )}
      style={pos ? ({ "--origem": pos.origem } as CSSProperties) : undefined}
    >
      {children}
    </div>
  );

  return createPortal(
    celular ? (
      <div ref={subirCamada} data-flutuante className="fixed inset-x-0 bottom-0 z-50 flex">
        {conteudo}
      </div>
    ) : (
      <div
        ref={subirCamada}
        data-flutuante
        className="fixed z-50"
        style={{
          top: lado.startsWith("abaixo") ? Math.max(MARGEM, Math.min(pos!.top, window.innerHeight - MARGEM - altura)) : pos!.top,
          left: pos!.left,
          transform: TRANSLADO[lado],
        }}
      >
        {conteudo}
      </div>
    ),
    destinoPortal(ancora.current),
  );
}
