import { CircleAlert, CircleCheck, Info, X } from "lucide-react";
import { createContext, type ReactNode, useCallback, useContext, useLayoutEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { cn } from "@/lib/utils";

type Tom = "sucesso" | "info" | "perigo";
type Acao = { rotulo: string; aoClicar: () => void };
type Aviso = { id: number; tom: Tom; texto: string; saindo: boolean; acao?: Acao | undefined };
type Avisar = (texto: string, tom?: Tom, opcoes?: { acao?: Acao }) => void;

const Contexto = createContext<Avisar>(() => {});

const ICONES = { sucesso: CircleCheck, info: Info, perigo: CircleAlert } as const;
const CORES = { sucesso: "text-sucesso", info: "text-info", perigo: "text-perigo" } as const;
const DURACAO = 4000;
/** Com ação (ex.: "Desfazer"), o aviso fica mais tempo (ZERIS-FRONTEND §3.2: 10 s). */
const DURACAO_COM_ACAO = 10_000;
/** Janela em que um diálogo que abre depois de outro sair conta como o mesmo, remontado (ms). */
const REMONTAGEM = 1000;

/**
 * Onde os avisos aparecem: no diálogo modal de cima, se houver. Um `<dialog>` modal fica na camada de cima do
 * navegador e deixa o resto inerte (até um `popover` de fora dele): no `body`, o aviso ficaria atrás da janela de
 * Configurações, sem clique.
 */
function camadaDeCima(): Element {
  const abertos = [...document.querySelectorAll("dialog[open]")];
  const modais = abertos.filter((d) => {
    try {
      return d.matches(":modal");
    } catch {
      return false;
    }
  });
  // Sem `:modal` (navegador antigo, jsdom): qualquer diálogo aberto.
  return (modais.length > 0 ? modais : abertos).at(-1) ?? document.body;
}

/**
 * Avisos passageiros (toast) próprios, em vidro, embaixo e no centro (acima da barra do celular), na frente de
 * qualquer diálogo aberto. Anunciados por leitor de tela; erros ficam até a pessoa fechar.
 */
export function ProvedorAvisos({ children }: { children: ReactNode }) {
  const [avisos, setAvisos] = useState<Aviso[]>([]);
  const proximo = useRef(1);
  // Um nó só, criado aqui e nunca recriado: o React desenha os avisos nele (portal) e ele muda de lugar sozinho.
  // Diálogo que fecha, desmonta ou remonta não leva o aviso junto: o nó vai para a camada de cima da vez.
  const [caixa] = useState(() => document.createElement("div"));
  // Quando o nó perdeu a camada (o diálogo dele fechou ou saiu). Um diálogo que abre logo depois é a remontagem:
  // o aviso vai junto. Um diálogo que abre por cima de um aviso vivo, não: dentro da caixa do diálogo, o aviso
  // cobriria os botões dela; ele fica embaixo até sumir.
  const orfaoEm = useRef(Number.NEGATIVE_INFINITY);
  const realojar = useCallback(
    (porAviso = false) => {
      const alvo = camadaDeCima();
      const atual = caixa.parentElement;
      if (atual === alvo) return;
      const vivo = !!atual?.isConnected && (atual === document.body || (atual instanceof HTMLDialogElement && atual.open));
      if (!porAviso && vivo && performance.now() - orfaoEm.current > REMONTAGEM) return;
      if (!vivo) orfaoEm.current = performance.now();
      alvo.appendChild(caixa);
    },
    [caixa],
  );
  useLayoutEffect(() => {
    realojar();
    const observador = new MutationObserver(() => realojar());
    observador.observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ["open"] });
    return () => {
      observador.disconnect();
      caixa.remove();
    };
  }, [caixa, realojar]);

  const remover = useCallback((id: number) => {
    setAvisos((l) => l.map((a) => (a.id === id ? { ...a, saindo: true } : a)));
    setTimeout(() => setAvisos((l) => l.filter((a) => a.id !== id)), 200);
  }, []);

  const avisar = useCallback(
    (texto: string, tom: Tom = "sucesso", opcoes: { acao?: Acao } = {}) => {
      const id = proximo.current++;
      realojar(true);
      setAvisos((l) => [...l.slice(-2), { id, tom, texto, saindo: false, acao: opcoes.acao }]);
      if (tom !== "perigo") setTimeout(() => remover(id), opcoes.acao ? DURACAO_COM_ACAO : DURACAO);
    },
    [remover, realojar],
  );

  const valor = useMemo(() => avisar, [avisar]);
  return (
    <Contexto.Provider value={valor}>
      {children}
      {createPortal(
        <div
          aria-live="polite"
          className="pointer-events-none fixed inset-x-0 bottom-24 z-50 flex flex-col items-center gap-2 px-4 md:bottom-6"
        >
          {avisos.map((a) => {
            const Icone = ICONES[a.tom];
            return (
              <div
                key={a.id}
                role={a.tom === "perigo" ? "alert" : "status"}
                className={cn(
                  "vidro-elevado pointer-events-auto flex max-w-md items-center gap-3 rounded-2xl py-2.5 pr-2 pl-4 shadow-elevada",
                  a.saindo ? "animate-none opacity-0 transition-opacity duration-200" : "anima-subir",
                )}
              >
                <Icone aria-hidden className={cn("size-5 shrink-0", CORES[a.tom])} />
                <p className="font-medium">{a.texto}</p>
                {a.acao && (
                  <button
                    type="button"
                    onClick={() => {
                      a.acao!.aoClicar();
                      remover(a.id);
                    }}
                    className="h-7 rounded-full px-2.5 text-sm font-semibold text-primaria transition-colors hover:bg-primaria/12"
                  >
                    {a.acao.rotulo}
                  </button>
                )}
                <button
                  type="button"
                  onClick={() => remover(a.id)}
                  aria-label="Fechar aviso"
                  className="grid size-7 place-items-center rounded-full text-texto-fraco hover:bg-texto/8 hover:text-texto"
                >
                  <X aria-hidden className="size-4" />
                </button>
              </div>
            );
          })}
        </div>,
        caixa,
      )}
    </Contexto.Provider>
  );
}

/**
 * `avisar("Link copiado.")`, com tom: `avisar("Não foi possível…", "perigo")`, ou com ação:
 * `avisar("Salvo.", "sucesso", { acao: { rotulo: "Desfazer", aoClicar } })`.
 */
export function useAvisar() {
  return useContext(Contexto);
}
