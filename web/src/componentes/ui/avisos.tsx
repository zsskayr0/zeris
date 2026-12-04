import { CircleAlert, CircleCheck, Info, X } from "lucide-react";
import { createContext, type ReactNode, useCallback, useContext, useMemo, useRef, useState } from "react";
import { cn } from "@/lib/utils";

type Tom = "sucesso" | "info" | "perigo";
type Aviso = { id: number; tom: Tom; texto: string; saindo: boolean };

const Contexto = createContext<(texto: string, tom?: Tom) => void>(() => {});

const ICONES = { sucesso: CircleCheck, info: Info, perigo: CircleAlert } as const;
const CORES = { sucesso: "text-sucesso", info: "text-info", perigo: "text-perigo" } as const;
const DURACAO = 4000;

/**
 * Avisos passageiros (toast) próprios, em vidro, embaixo e no centro (acima da barra do celular). Anunciados por
 * leitor de tela; erros ficam até a pessoa fechar.
 */
export function ProvedorAvisos({ children }: { children: ReactNode }) {
  const [avisos, setAvisos] = useState<Aviso[]>([]);
  const proximo = useRef(1);

  const remover = useCallback((id: number) => {
    setAvisos((l) => l.map((a) => (a.id === id ? { ...a, saindo: true } : a)));
    setTimeout(() => setAvisos((l) => l.filter((a) => a.id !== id)), 200);
  }, []);

  const avisar = useCallback(
    (texto: string, tom: Tom = "sucesso") => {
      const id = proximo.current++;
      setAvisos((l) => [...l.slice(-2), { id, tom, texto, saindo: false }]);
      if (tom !== "perigo") setTimeout(() => remover(id), DURACAO);
    },
    [remover],
  );

  const valor = useMemo(() => avisar, [avisar]);
  return (
    <Contexto.Provider value={valor}>
      {children}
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
      </div>
    </Contexto.Provider>
  );
}

/** `avisar("Link copiado.")`, ou com tom: `avisar("Não foi possível…", "perigo")`. */
export function useAvisar() {
  return useContext(Contexto);
}
