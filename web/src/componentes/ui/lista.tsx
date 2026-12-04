import { Search, X } from "lucide-react";
import { type CSSProperties, type ReactNode, useMemo, useState } from "react";
import { normalizarBusca } from "@/componentes/ui/seletor";
import { cn } from "@/lib/utils";

export type Filtro<T> = { id: string; rotulo: string; aceita: (item: T) => boolean };

/**
 * Lista dinâmica (D26): busca sem acento, filtros em pílulas, itens que entram em cascata e estados de vazio e
 * de carregando próprios. Para as listas do ZERIS (dezenas de itens) não precisa de virtualização.
 */
export function Lista<T>({
  rotulo,
  itens,
  chave,
  textoBusca,
  filtros = [],
  carregando = false,
  vazio,
  children,
  acao,
}: {
  rotulo: string;
  itens: readonly T[] | undefined;
  chave: (item: T) => string;
  /** Texto em que a busca procura; sem ele, a lista não tem busca. */
  textoBusca?: (item: T) => string;
  filtros?: readonly Filtro<T>[];
  carregando?: boolean;
  /** O que mostrar quando não há nenhum item (sem busca nem filtro). */
  vazio: ReactNode;
  children: (item: T) => ReactNode;
  /** Botão ao lado da busca (ex.: "Convidar"). */
  acao?: ReactNode;
}) {
  const [termo, setTermo] = useState("");
  const [filtro, setFiltro] = useState<string | null>(null);

  const visiveis = useMemo(() => {
    const t = normalizarBusca(termo.trim());
    const f = filtros.find((x) => x.id === filtro);
    return (itens ?? []).filter(
      (i) => (!f || f.aceita(i)) && (!t || !textoBusca || normalizarBusca(textoBusca(i)).includes(t)),
    );
  }, [itens, termo, filtro, filtros, textoBusca]);

  const total = itens?.length ?? 0;
  const procurando = termo.trim() !== "" || filtro !== null;

  return (
    <div className="flex flex-col gap-3">
      {(textoBusca || acao) && (
        <div className="flex items-center gap-2">
          {textoBusca && (
            <div className="flex h-10 flex-1 items-center gap-2 rounded-xl bg-texto/6 px-3 transition-colors focus-within:bg-texto/10">
              <Search aria-hidden className="size-4 shrink-0 text-texto-fraco" />
              <input
                type="text"
                inputMode="search"
                aria-label={`Buscar em ${rotulo}`}
                placeholder="Buscar"
                value={termo}
                onChange={(e) => setTermo(e.target.value)}
                onKeyDown={(e) => e.key === "Escape" && setTermo("")}
                className="h-full min-w-0 flex-1 bg-transparent text-texto outline-none placeholder:text-texto-fraco"
              />
              {termo && (
                <button
                  type="button"
                  onClick={() => setTermo("")}
                  aria-label="Limpar busca"
                  className="grid size-5 place-items-center rounded-full bg-texto-fraco/40 text-superficie"
                >
                  <X aria-hidden className="size-3" strokeWidth={3} />
                </button>
              )}
            </div>
          )}
          {acao}
        </div>
      )}
      {filtros.length > 0 && (
        <div role="group" aria-label="Filtros" className="sem-barra -mx-1 flex gap-1.5 overflow-x-auto px-1 sm:flex-wrap">
          {[{ id: null, rotulo: "Todos" }, ...filtros].map((f) => (
            <button
              key={f.id ?? "todos"}
              type="button"
              aria-pressed={filtro === f.id}
              onClick={() => setFiltro(f.id)}
              className={cn(
                "h-8 shrink-0 rounded-full px-3.5 text-sm font-medium transition-all duration-200 ease-mola active:scale-95",
                filtro === f.id ? "bg-texto text-fundo" : "bg-texto/6 text-texto-suave hover:bg-texto/10 hover:text-texto",
              )}
            >
              {f.rotulo}
            </button>
          ))}
        </div>
      )}
      {carregando ? (
        <ul aria-label={`${rotulo} (carregando)`} aria-busy className="flex flex-col gap-1">
          {[0, 1, 2].map((i) => (
            <li key={i} className="flex items-center gap-3 rounded-2xl px-3 py-3">
              <span className="size-10 animate-pulse rounded-full bg-texto/8" />
              <span className="flex flex-1 flex-col gap-2">
                <span className="h-3 w-1/3 animate-pulse rounded-full bg-texto/8" />
                <span className="h-3 w-1/5 animate-pulse rounded-full bg-texto/6" />
              </span>
            </li>
          ))}
        </ul>
      ) : total === 0 ? (
        <div className="anima-item flex flex-col items-center gap-2 rounded-2xl px-6 py-10 text-center text-texto-suave">
          {vazio}
        </div>
      ) : visiveis.length === 0 ? (
        <p className="anima-item rounded-2xl px-6 py-10 text-center text-texto-suave">
          Nada encontrado{procurando && termo.trim() ? ` para “${termo.trim()}”` : ""}.
        </p>
      ) : (
        <ul aria-label={rotulo} className="flex flex-col gap-0.5">
          {visiveis.map((item, i) => (
            <li key={chave(item)} className="anima-item" style={{ "--i": i } as CSSProperties}>
              {children(item)}
            </li>
          ))}
        </ul>
      )}
      {procurando && visiveis.length > 0 && (
        <p aria-live="polite" className="px-1 text-sm text-texto-fraco">
          {visiveis.length} de {total}
        </p>
      )}
    </div>
  );
}

/** Linha padrão de uma lista: ícone ou avatar, título, detalhe e o que vier à direita. */
export function ItemLista({
  inicio,
  titulo,
  detalhe,
  fim,
}: {
  inicio?: ReactNode;
  titulo: ReactNode;
  detalhe?: ReactNode;
  fim?: ReactNode;
}) {
  return (
    <div className="flex items-center gap-3 rounded-2xl px-3 py-2.5 transition-colors hover:bg-texto/4">
      {inicio}
      <div className="flex min-w-0 flex-1 flex-col">
        <span className="truncate font-medium">{titulo}</span>
        {detalhe && <span className="truncate text-sm text-texto-suave">{detalhe}</span>}
      </div>
      {fim}
    </div>
  );
}
