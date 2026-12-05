import { CircleAlert, CircleCheck, Info, X } from "lucide-react";
import { createContext, type ReactNode, useCallback, useContext, useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { cn } from "@/lib/utils";

type Tom = "sucesso" | "info" | "perigo";
type Aviso = { id: number; tom: Tom; texto: string; saindo: boolean };

const Contexto = createContext<(texto: string, tom?: Tom) => void>(() => {});

const ICONES = { sucesso: CircleCheck, info: Info, perigo: CircleAlert } as const;
const CORES = { sucesso: "text-sucesso", info: "text-info", perigo: "text-perigo" } as const;
const DURACAO = 4000;

/**
 * Onde os avisos aparecem: no diálogo modal de cima, se houver. Um `<dialog>` modal fica na camada de cima do
 * navegador e deixa o resto inerte; no `body`, o aviso ficaria atrás da janela de Configurações, sem clique.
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
  const [destino, setDestino] = useState<Element | null>(null);
  const proximo = useRef(1);

  // Fechou um diálogo: os avisos ainda abertos passam para a camada de baixo.
  useEffect(() => {
    const aoFechar = () => setDestino(camadaDeCima());
    document.addEventListener("close", aoFechar, true);
    return () => document.removeEventListener("close", aoFechar, true);
  }, []);

  const remover = useCallback((id: number) => {
    setAvisos((l) => l.map((a) => (a.id === id ? { ...a, saindo: true } : a)));
    setTimeout(() => setAvisos((l) => l.filter((a) => a.id !== id)), 200);
  }, []);

  const avisar = useCallback(
    (texto: string, tom: Tom = "sucesso") => {
      const id = proximo.current++;
      setDestino(camadaDeCima());
      setAvisos((l) => [...l.slice(-2), { id, tom, texto, saindo: false }]);
      if (tom !== "perigo") setTimeout(() => remover(id), DURACAO);
    },
    [remover],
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
        destino ?? document.body,
      )}
    </Contexto.Provider>
  );
}

/** `avisar("Link copiado.")`, ou com tom: `avisar("Não foi possível…", "perigo")`. */
export function useAvisar() {
  return useContext(Contexto);
}
