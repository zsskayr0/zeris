import {
  type CSSProperties,
  type KeyboardEvent,
  type ReactElement,
  type ReactNode,
  type Ref,
  cloneElement,
  createContext,
  useCallback,
  useContext,
  useEffect,
  useId,
  useRef,
  useState,
} from "react";
import { createPortal } from "react-dom";
import { type Lado, TRANSLADO, usePosicao } from "@/componentes/ui/flutuante";
import { destinoPortal, subirCamada } from "@/componentes/ui/portal";
import { cn } from "@/lib/utils";

const Fechar = createContext<() => void>(() => {});

type Botao = ReactElement<{
  ref?: Ref<HTMLElement>;
  onClick?: () => void;
  "aria-haspopup"?: "menu";
  "aria-expanded"?: boolean;
  "aria-controls"?: string;
}>;

/**
 * Menu suspenso próprio (D26: nada de sobreposição nativa). Setas, Home/End, Esc e Tab como num menu de
 * sistema; clique fora fecha; o foco volta ao botão que abriu.
 */
export function Menu({
  botao,
  lado = "abaixo-fim",
  rotulo,
  children,
  className,
}: {
  botao: Botao;
  lado?: Lado;
  rotulo: string;
  children: ReactNode;
  className?: string;
}) {
  const [aberto, setAberto] = useState(false);
  const ancora = useRef<HTMLElement | null>(null);
  const painel = useRef<HTMLDivElement>(null);
  const id = useId();
  const pos = usePosicao(ancora, aberto, lado);

  const fechar = useCallback((devolverFoco = true) => {
    setAberto(false);
    if (devolverFoco) ancora.current?.focus();
  }, []);

  const itens = () => [...(painel.current?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? [])];

  useEffect(() => {
    if (!aberto) return;
    itens()[0]?.focus();
    const fora = (e: PointerEvent) => {
      const alvo = e.target as Node;
      if (!painel.current?.contains(alvo) && !ancora.current?.contains(alvo)) fechar(false);
    };
    document.addEventListener("pointerdown", fora);
    return () => document.removeEventListener("pointerdown", fora);
  }, [aberto, fechar, pos]);

  function teclas(e: KeyboardEvent) {
    const lista = itens();
    const atual = lista.indexOf(document.activeElement as HTMLElement);
    const ir = (i: number) => lista[(i + lista.length) % lista.length]?.focus();
    if (e.key === "ArrowDown") ir(atual + 1);
    else if (e.key === "ArrowUp") ir(atual - 1);
    else if (e.key === "Home") ir(0);
    else if (e.key === "End") ir(lista.length - 1);
    else if (e.key === "Escape") fechar();
    else if (e.key === "Tab") fechar(false);
    else return;
    if (e.key !== "Tab") e.preventDefault();
  }

  const gatilho = cloneElement(botao, {
    ref: (el: HTMLElement | null) => {
      ancora.current = el;
    },
    onClick: () => setAberto((a) => !a),
    "aria-haspopup": "menu",
    "aria-expanded": aberto,
    "aria-controls": aberto ? id : undefined,
  });

  return (
    <>
      {gatilho}
      {aberto &&
        pos &&
        createPortal(
          <div ref={subirCamada} data-flutuante className="fixed z-50" style={{ top: pos.top, left: pos.left, transform: TRANSLADO[lado] }}>
            <div
              ref={painel}
              id={id}
              role="menu"
              aria-label={rotulo}
              onKeyDown={teclas}
              className={cn(
                "anima-menu flex w-64 flex-col rounded-xl border border-borda bg-superficie p-1.5 text-texto shadow-nav",
                className,
              )}
              style={{ "--origem": pos.origem } as CSSProperties}
            >
              <Fechar.Provider value={() => fechar()}>{children}</Fechar.Provider>
            </div>
          </div>,
          destinoPortal(ancora.current),
        )}
    </>
  );
}

/** Item do menu: executa a ação e fecha. */
export function ItemMenu({
  icone,
  children,
  aoEscolher,
  perigo,
}: {
  icone?: ReactNode;
  children: ReactNode;
  aoEscolher: () => void;
  perigo?: boolean;
}) {
  const fechar = useContext(Fechar);
  return (
    <button
      type="button"
      role="menuitem"
      tabIndex={-1}
      onClick={() => {
        fechar();
        aoEscolher();
      }}
      className={cn(
        "flex min-h-10 items-center gap-3 rounded-lg px-3 text-left outline-none transition-colors",
        perigo
          ? "text-perigo hover:bg-perigo/10 focus-visible:bg-perigo/10"
          : "text-texto-suave hover:bg-superficie-forte/60 hover:text-texto focus-visible:bg-superficie-forte/60 focus-visible:text-texto",
      )}
    >
      {icone && <span className="grid size-4 place-items-center">{icone}</span>}
      {children}
    </button>
  );
}

/** Separação por espaço e tom, sem linha forte. */
export function SeparadorMenu() {
  return <div role="separator" className="my-1 h-px bg-borda" />;
}
