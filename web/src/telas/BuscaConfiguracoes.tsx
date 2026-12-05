import { type LucideIcon, Search, SearchX, X } from "lucide-react";
import type { Resultado, SecaoBuscavel } from "@/lib/busca-config";
import { cn } from "@/lib/utils";

/** Campo da busca das Configurações. Enter abre o primeiro resultado; Esc limpa. */
export function CampoBusca({
  valor,
  aoMudar,
  aoConfirmar,
  className,
}: {
  valor: string;
  aoMudar: (v: string) => void;
  aoConfirmar: () => void;
  className?: string;
}) {
  return (
    <div className={cn("relative", className)}>
      <Search aria-hidden className="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-texto-fraco" />
      <input
        type="search"
        value={valor}
        onChange={(e) => aoMudar(e.target.value)}
        placeholder="Buscar configuração"
        aria-label="Buscar nas configurações"
        autoComplete="off"
        spellCheck={false}
        onKeyDown={(e) => {
          if (e.key === "Enter") aoConfirmar();
          else if (e.key === "Escape" && valor) {
            e.preventDefault();
            aoMudar("");
          }
        }}
        className="sem-limpar-nativo h-10 w-full rounded-xl border border-borda bg-campo pr-9 pl-9 outline-none focus:border-borda-controle"
      />
      {valor && (
        <button
          type="button"
          aria-label="Limpar busca"
          onClick={() => aoMudar("")}
          className="absolute top-1/2 right-2 grid size-6 -translate-y-1/2 place-items-center rounded-md text-texto-fraco hover:bg-superficie-forte hover:text-texto"
        >
          <X aria-hidden className="size-3.5" />
        </button>
      )}
    </div>
  );
}

/** Opções encontradas: o nome da opção e, embaixo, em que grupo e seção ela mora. */
export function ResultadosBusca<S extends SecaoBuscavel & { Icone: LucideIcon }>({
  resultados,
  aoAbrir,
}: {
  resultados: Resultado<S>[];
  aoAbrir: (r: Resultado<S>) => void;
}) {
  if (!resultados.length) {
    return (
      <div role="status" className="flex flex-col items-center gap-2 px-3 py-8 text-center text-texto-fraco">
        <SearchX aria-hidden className="size-6" strokeWidth={1.5} />
        Nada encontrado. Tente “tema”, “senha” ou “fonte”.
      </div>
    );
  }
  return (
    <ul aria-label="Resultados da busca" className="flex flex-col gap-0.5 max-md:gap-0 max-md:divide-y max-md:divide-borda max-md:rounded-2xl max-md:bg-superficie">
      {resultados.map((r) => (
        <li key={r.chave}>
          <button
            type="button"
            onClick={() => aoAbrir(r)}
            className="flex w-full items-center gap-2.5 rounded-md px-3 py-1.5 text-left transition-colors hover:bg-superficie-forte/50 max-md:px-4 max-md:py-3"
          >
            <r.secao.Icone aria-hidden className="size-4 shrink-0 text-texto-suave" strokeWidth={1.75} />
            <span className="flex min-w-0 flex-1 flex-col">
              <span className="truncate">{r.titulo}</span>
              <span className="truncate text-xs text-texto-fraco">{r.onde}</span>
            </span>
          </button>
        </li>
      ))}
    </ul>
  );
}
