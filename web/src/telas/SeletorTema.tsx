import { type LucideIcon, Moon, Sun, SunMoon } from "lucide-react";
import { type KeyboardEvent, useRef } from "react";
import { flushSync } from "react-dom";
import type { Tema } from "@/lib/preferencias";
import { cn } from "@/lib/utils";

const OPCOES: { tema: Tema; rotulo: string; dica: string; Icone: LucideIcon }[] = [
  { tema: "escuro", rotulo: "Escuro", dica: "Sempre escuro", Icone: Moon },
  { tema: "sistema", rotulo: "Automático", dica: "Do aparelho", Icone: SunMoon },
  { tema: "claro", rotulo: "Claro", dica: "Tom azulado", Icone: Sun },
];

type DocumentoComTransicao = Document & { startViewTransition?: (cb: () => void) => { ready: Promise<void>; finished: Promise<void> } };

/**
 * Seletor de tema: segmentado de largura total, com realce que desliza e um ícone que se anima ao ser
 * escolhido. A troca surge com um fade curto (View Transitions), se houver suporte e o movimento não estiver reduzido.
 */
export function SeletorTema({ tema, aoEscolher }: { tema: Tema; aoEscolher: (t: Tema) => void }) {
  const celulas = useRef<(HTMLButtonElement | null)[]>([]);
  const indice = Math.max(0, OPCOES.findIndex((o) => o.tema === tema));

  function escolher(novo: Tema) {
    if (novo === tema) return;
    const doc = document as DocumentoComTransicao;
    const raiz = document.documentElement;
    if (!doc.startViewTransition || raiz.dataset.movimento === "reduzido") {
      aoEscolher(novo);
      return;
    }
    // Sem as transições de cor de cada elemento por baixo do fade.
    raiz.dataset.trocandoTema = "";
    const soltar = () => delete raiz.dataset.trocandoTema;
    const transicao = doc.startViewTransition(() => flushSync(() => aoEscolher(novo)));
    void transicao.finished.then(soltar, soltar);
    void transicao.ready
      .then(() => raiz.animate({ opacity: [0, 1] }, { duration: 220, easing: "ease-out", pseudoElement: "::view-transition-new(root)" }))
      .catch(() => undefined);
  }

  function teclas(e: KeyboardEvent) {
    const passo = e.key === "ArrowRight" || e.key === "ArrowDown" ? 1 : e.key === "ArrowLeft" || e.key === "ArrowUp" ? -1 : 0;
    if (!passo) return;
    e.preventDefault();
    const proximo = (indice + passo + OPCOES.length) % OPCOES.length;
    escolher(OPCOES[proximo]!.tema);
    celulas.current[proximo]?.focus();
  }

  return (
    <section data-config="tema" className="scroll-mt-4">
      <h3 className="mb-2 text-xs font-semibold tracking-wide text-texto-fraco uppercase">Tema</h3>
      <div className="rounded-2xl border border-borda bg-superficie p-2">
        <div role="radiogroup" aria-label="Tema" onKeyDown={teclas} className="trilho relative grid grid-cols-3 overflow-hidden rounded-xl p-1">
          <span
            aria-hidden
            className="trilho-realce absolute inset-y-1 left-1 rounded-lg border border-borda shadow-suave transition-transform duration-500 ease-saida"
            style={{ width: "calc((100% - 0.5rem) / 3)", transform: `translateX(${indice * 100}%)` }}
          />
          {OPCOES.map(({ tema: t, rotulo, dica, Icone }, i) => {
            const ativo = t === tema;
            return (
              <button
                key={t}
                ref={(el) => {
                  celulas.current[i] = el;
                }}
                type="button"
                role="radio"
                aria-label={rotulo}
                aria-checked={ativo}
                tabIndex={ativo ? 0 : -1}
                onClick={() => escolher(t)}
                className={cn(
                  "relative z-10 flex min-h-16 flex-col items-center justify-center gap-0.5 rounded-lg px-1 py-2 text-center transition-colors",
                  ativo ? "text-texto" : "text-texto-fraco hover:text-texto-suave",
                )}
              >
                <Icone
                  aria-hidden
                  strokeWidth={1.75}
                  className={cn(
                    "mb-0.5 size-5 transition-all duration-500 ease-mola",
                    ativo && "scale-110",
                    ativo && t === "claro" && "rotate-90 text-aviso",
                    ativo && t === "escuro" && "-rotate-12 text-info",
                    ativo && t === "sistema" && "text-primaria",
                  )}
                />
                <span className="font-medium">{rotulo}</span>
                <span className="text-2xs text-texto-fraco">{dica}</span>
              </button>
            );
          })}
        </div>
      </div>
    </section>
  );
}
