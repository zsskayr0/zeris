import { Check, ChevronsUpDown, Search } from "lucide-react";
import { type CSSProperties, type KeyboardEvent, type ReactNode, useEffect, useId, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { usePosicao } from "@/componentes/ui/flutuante";
import { cn } from "@/lib/utils";

export type OpcaoSeletor<V extends string> = {
  valor: V;
  rotulo: string;
  descricao?: string;
  icone?: ReactNode;
  /** Estilo do rótulo na lista (ex.: cada fonte escrita nela mesma). */
  estilo?: CSSProperties;
};

/** Sem acento e minúsculo, para a busca achar "joao" em "João". */
export function normalizarBusca(t: string): string {
  return t.normalize("NFD").replace(/\p{Diacritic}/gu, "").toLowerCase();
}

/**
 * Seletor próprio no lugar da caixa de seleção nativa (D26): botão com o valor atual e uma lista em vidro, com
 * busca quando há muitas opções. Teclado: setas, Home/End, Enter/Espaço escolhem, Esc fecha, letras saltam.
 */
export function Seletor<V extends string>({
  rotulo,
  opcoes,
  valor,
  aoMudar,
  busca = opcoes.length > 8,
  className,
}: {
  rotulo: string;
  opcoes: readonly OpcaoSeletor<V>[];
  valor: V;
  aoMudar: (v: V) => void;
  busca?: boolean;
  className?: string;
}) {
  const [aberto, setAberto] = useState(false);
  const [termo, setTermo] = useState("");
  const [ativo, setAtivo] = useState(0);
  const botao = useRef<HTMLButtonElement>(null);
  const lista = useRef<HTMLDivElement>(null);
  const campoBusca = useRef<HTMLInputElement>(null);
  const id = useId();
  const pos = usePosicao(botao, aberto, "abaixo-inicio", 6);
  const atual = opcoes.find((o) => o.valor === valor);

  const visiveis = useMemo(() => {
    const t = normalizarBusca(termo.trim());
    return t ? opcoes.filter((o) => normalizarBusca(`${o.rotulo} ${o.descricao ?? ""}`).includes(t)) : opcoes;
  }, [opcoes, termo]);

  function abrir() {
    setTermo("");
    setAtivo(Math.max(0, opcoes.findIndex((o) => o.valor === valor)));
    setAberto(true);
  }
  function fechar(devolver = true) {
    setAberto(false);
    if (devolver) botao.current?.focus();
  }
  function escolher(o: OpcaoSeletor<V> | undefined) {
    if (!o) return;
    aoMudar(o.valor);
    fechar();
  }

  useEffect(() => {
    if (!aberto) return;
    (busca ? campoBusca.current : lista.current)?.focus();
    const fora = (e: PointerEvent) => {
      const alvo = e.target as Node;
      if (!lista.current?.parentElement?.contains(alvo) && !botao.current?.contains(alvo)) fechar(false);
    };
    document.addEventListener("pointerdown", fora);
    return () => document.removeEventListener("pointerdown", fora);
  }, [aberto, busca, pos === null]);

  useEffect(() => {
    lista.current?.querySelector(`[data-indice="${ativo}"]`)?.scrollIntoView?.({ block: "nearest" });
  }, [ativo]);

  function teclas(e: KeyboardEvent) {
    const n = visiveis.length;
    if (e.key === "ArrowDown") setAtivo((a) => Math.min(n - 1, a + 1));
    else if (e.key === "ArrowUp") setAtivo((a) => Math.max(0, a - 1));
    else if (e.key === "Home") setAtivo(0);
    else if (e.key === "End") setAtivo(n - 1);
    else if (e.key === "Enter" || (e.key === " " && !busca)) escolher(visiveis[ativo]);
    else if (e.key === "Escape") fechar();
    else if (e.key === "Tab") fechar(false);
    else if (!busca && e.key.length === 1) {
      const i = visiveis.findIndex((o) => normalizarBusca(o.rotulo).startsWith(normalizarBusca(e.key)));
      if (i >= 0) setAtivo(i);
      return;
    } else return;
    if (e.key !== "Tab") e.preventDefault();
  }

  const idOpcao = (i: number) => `${id}-op-${i}`;
  return (
    <>
      <button
        ref={botao}
        type="button"
        aria-haspopup="listbox"
        aria-expanded={aberto}
        aria-label={`${rotulo}: ${atual?.rotulo ?? "nenhum"}`}
        onClick={() => (aberto ? fechar() : abrir())}
        onKeyDown={(e) => {
          if (e.key === "ArrowDown" || e.key === "ArrowUp") {
            e.preventDefault();
            abrir();
          }
        }}
        className={cn(
          "flex h-11 w-full items-center gap-2 rounded-xl bg-campo px-3 text-left text-texto transition-colors hover:bg-superficie-forte",
          className,
        )}
      >
        {atual?.icone}
        <span className="flex-1 truncate" style={atual?.estilo}>
          {atual?.rotulo ?? "Escolha"}
        </span>
        <ChevronsUpDown aria-hidden className="size-4 shrink-0 text-texto-fraco" />
      </button>
      {aberto &&
        pos &&
        createPortal(
          <div className="fixed z-50" style={{ top: pos.top, left: pos.left, minWidth: botao.current?.offsetWidth }}>
            <div
              className="vidro-elevado anima-painel flex max-h-80 flex-col overflow-hidden rounded-2xl shadow-elevada"
              style={{ "--origem": "top left" } as CSSProperties}
            >
              {busca && (
                <div className="flex items-center gap-2 px-3 pt-2.5 pb-1.5">
                  <Search aria-hidden className="size-4 text-texto-fraco" />
                  <input
                    ref={campoBusca}
                    type="text"
                    inputMode="search"
                    role="combobox"
                    aria-expanded
                    aria-controls={id}
                    aria-activedescendant={visiveis.length ? idOpcao(ativo) : undefined}
                    aria-label={`Buscar em ${rotulo}`}
                    placeholder="Buscar"
                    value={termo}
                    onChange={(e) => {
                      setTermo(e.target.value);
                      setAtivo(0);
                    }}
                    onKeyDown={teclas}
                    className="h-8 flex-1 bg-transparent text-texto outline-none"
                  />
                </div>
              )}
              <div
                ref={lista}
                id={id}
                role="listbox"
                aria-label={rotulo}
                tabIndex={busca ? -1 : 0}
                aria-activedescendant={!busca && visiveis.length ? idOpcao(ativo) : undefined}
                onKeyDown={teclas}
                className="flex flex-col overflow-y-auto p-1.5 outline-none"
              >
                {visiveis.length === 0 && <p className="px-3 py-2 text-texto-fraco">Nada encontrado.</p>}
                {visiveis.map((o, i) => {
                  const escolhido = o.valor === valor;
                  return (
                    <div
                      key={o.valor}
                      id={idOpcao(i)}
                      data-indice={i}
                      role="option"
                      aria-selected={escolhido}
                      onPointerMove={() => setAtivo(i)}
                      onClick={() => escolher(o)}
                      className={cn(
                        "flex cursor-pointer items-center gap-3 rounded-xl px-3 py-2",
                        i === ativo && "bg-texto/8",
                      )}
                    >
                      {o.icone}
                      <span className="flex min-w-0 flex-1 flex-col">
                        <span className="truncate font-medium" style={o.estilo}>
                          {o.rotulo}
                        </span>
                        {o.descricao && <span className="truncate text-sm text-texto-suave">{o.descricao}</span>}
                      </span>
                      <Check aria-hidden className={cn("size-4 shrink-0 text-primaria", !escolhido && "invisible")} />
                    </div>
                  );
                })}
              </div>
            </div>
          </div>,
          document.body,
        )}
    </>
  );
}
