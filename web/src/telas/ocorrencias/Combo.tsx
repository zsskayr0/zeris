// Combobox de célula da grade de ocorrências (padrão ARIA combobox + listbox, D26: nada nativo). A lista abre ao digitar
// (ou Alt+↓); aberta, ↑/↓ escolhem a opção e Enter/Tab confirmam; fechada, as setas ficam para a grade mudar de linha.
import { type CSSProperties, forwardRef, type KeyboardEvent, type ReactNode, useEffect, useId, useImperativeHandle, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { usePosicao } from "@/componentes/ui/flutuante";
import { destinoPortal, subirCamada } from "@/componentes/ui/portal";
import { cn } from "@/lib/utils";

export type OpcaoCombo = {
  chave: string;
  rotulo: ReactNode;
  /** Texto da opção para leitor de tela (quando o rótulo não é texto puro). */
  texto?: string;
  detalhe?: ReactNode;
  /** Tecla de atalho mostrada à direita. */
  atalho?: string | null;
  destaque?: boolean;
};

export type ControleCombo = { focar: () => void; abrir: () => void };

export const Combo = forwardRef<
  ControleCombo,
  {
    rotulo: string;
    texto: string;
    aoMudarTexto: (t: string) => void;
    opcoes: OpcaoCombo[];
    aoEscolher: (chave: string) => void;
    placeholder?: string;
    invalido?: boolean;
    desativado?: boolean;
    /** Tecla digitada com o campo vazio; `true` = consumida (ex.: atalho do tipo). */
    aoTeclaVazio?: (tecla: string) => boolean;
    vazio?: ReactNode;
    className?: string;
    "data-coluna"?: number;
  }
>(function Combo({ rotulo, texto, aoMudarTexto, opcoes, aoEscolher, placeholder, invalido, desativado, aoTeclaVazio, vazio, className, ...resto }, ref) {
  const [aberto, setAberto] = useState(false);
  const [ativo, setAtivo] = useState(0);
  const campo = useRef<HTMLInputElement>(null);
  const lista = useRef<HTMLDivElement>(null);
  const id = useId();
  const pos = usePosicao(campo, aberto, "abaixo-inicio", 6);
  useImperativeHandle(ref, () => ({ focar: () => campo.current?.focus(), abrir: () => setAberto(true) }), []);

  useEffect(() => setAtivo(0), [opcoes.length, texto]);
  useEffect(() => {
    if (!aberto) return;
    const fora = (e: PointerEvent) => {
      const alvo = e.target as Node;
      if (!lista.current?.contains(alvo) && !campo.current?.contains(alvo)) setAberto(false);
    };
    document.addEventListener("pointerdown", fora);
    return () => document.removeEventListener("pointerdown", fora);
  }, [aberto]);
  useEffect(() => {
    const l = lista.current;
    const item = l?.querySelector<HTMLElement>(`[data-indice="${ativo}"]`);
    if (!l || !item) return;
    if (item.offsetTop < l.scrollTop) l.scrollTop = item.offsetTop;
    else if (item.offsetTop + item.offsetHeight > l.scrollTop + l.clientHeight) l.scrollTop = item.offsetTop + item.offsetHeight - l.clientHeight;
  }, [ativo]);

  function escolher(i: number) {
    const o = opcoes[i];
    if (!o) return false;
    aoEscolher(o.chave);
    setAberto(false);
    return true;
  }

  function teclas(e: KeyboardEvent<HTMLInputElement>) {
    if (e.ctrlKey || e.metaKey) return;
    if (!texto && e.key.length === 1 && aoTeclaVazio?.(e.key)) {
      e.preventDefault();
      return;
    }
    if (e.key === "ArrowDown" && e.altKey) {
      e.preventDefault();
      setAberto(true);
      return;
    }
    if (!aberto) return;
    const n = opcoes.length;
    if (e.key === "ArrowDown") setAtivo((a) => Math.min(n - 1, a + 1));
    else if (e.key === "ArrowUp") setAtivo((a) => Math.max(0, a - 1));
    else if (e.key === "Escape") setAberto(false);
    else if (e.key === "Enter" || e.key === "Tab") {
      // Confirma a opção e deixa o Enter/Tab seguir: a linha avança para a próxima célula.
      escolher(ativo);
      return;
    } else return;
    e.preventDefault();
    e.stopPropagation();
  }

  const idOpcao = (i: number) => `${id}-op-${i}`;
  const mostrar = aberto && pos && (opcoes.length > 0 || vazio);
  return (
    <>
      <input
        ref={campo}
        type="text"
        role="combobox"
        aria-label={rotulo}
        aria-expanded={!!mostrar}
        aria-controls={id}
        aria-autocomplete="list"
        aria-activedescendant={mostrar && opcoes.length ? idOpcao(ativo) : undefined}
        aria-invalid={invalido || undefined}
        autoComplete="off"
        spellCheck={false}
        disabled={desativado}
        placeholder={placeholder}
        value={texto}
        data-campo
        onChange={(e) => {
          aoMudarTexto(e.target.value);
          setAberto(e.target.value.trim().length > 0);
        }}
        onKeyDown={teclas}
        onBlur={() => setAberto(false)}
        className={cn(
          "h-9 w-full min-w-0 rounded-lg bg-transparent px-2 text-texto outline-none placeholder:text-texto-fraco focus:bg-campo",
          invalido && "text-perigo",
          className,
        )}
        {...resto}
      />
      {mostrar &&
        createPortal(
          <div ref={subirCamada} data-flutuante className="fixed z-50" style={{ top: pos.top, left: pos.left, minWidth: Math.max(260, campo.current?.offsetWidth ?? 0) }}>
            <div
              ref={lista}
              id={id}
              role="listbox"
              aria-label={rotulo}
              // Clicar na lista não tira o foco do campo.
              onPointerDown={(e) => e.preventDefault()}
              className="vidro-elevado anima-painel flex max-h-80 flex-col overflow-y-auto rounded-2xl p-1.5 shadow-elevada"
              style={{ "--origem": "top left" } as CSSProperties}
            >
              {opcoes.length === 0 && <div className="px-3 py-2 text-sm text-texto-fraco">{vazio}</div>}
              {opcoes.map((o, i) => (
                <div
                  key={o.chave}
                  id={idOpcao(i)}
                  data-indice={i}
                  role="option"
                  aria-selected={i === ativo}
                  aria-label={o.texto}
                  onPointerMove={() => setAtivo(i)}
                  onClick={() => escolher(i)}
                  className={cn("flex cursor-pointer items-center gap-3 rounded-xl px-3 py-1.5", i === ativo && "bg-texto/8", o.destaque && "text-primaria")}
                >
                  <span className="flex min-w-0 flex-1 flex-col">
                    <span className="truncate font-medium">{o.rotulo}</span>
                    {o.detalhe && <span className="truncate text-xs text-texto-fraco">{o.detalhe}</span>}
                  </span>
                  {o.atalho && <kbd className="rounded-md bg-texto/8 px-1.5 font-mono text-xs text-texto-suave uppercase">{o.atalho}</kbd>}
                </div>
              ))}
            </div>
          </div>,
          destinoPortal(campo.current),
        )}
    </>
  );
});
