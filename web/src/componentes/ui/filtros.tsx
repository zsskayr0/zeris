// Filtros em chips (Pessoas, Ocorrências): "Campo é A, B" com ✕ para tirar, e "+ Filtro" para escolher campo e valores.
import { Check, ChevronRight, ListFilter, X } from "lucide-react";
import { useRef, useState } from "react";
import { Balao } from "@/componentes/ui/balao";
import { cn } from "@/lib/utils";

export function ListaEscolha({
  itens,
  escolhidos,
  aoMudar,
  rotulo,
}: {
  itens: Array<{ valor: string; rotulo: string }>;
  escolhidos: string[];
  aoMudar: (v: string[]) => void;
  rotulo: string;
}) {
  return (
    <div role="group" aria-label={rotulo} className="flex min-w-48 flex-col gap-0.5">
      {itens.map((i) => {
        const marcado = escolhidos.includes(i.valor);
        return (
          <button
            key={i.valor}
            type="button"
            role="checkbox"
            aria-checked={marcado}
            onClick={() => aoMudar(marcado ? escolhidos.filter((x) => x !== i.valor) : [...escolhidos, i.valor])}
            className="flex h-9 items-center gap-2.5 rounded-lg px-2 text-left transition-colors hover:bg-texto/6"
          >
            <span
              aria-hidden
              className={cn(
                "grid size-4.5 place-items-center rounded-md transition-all duration-150 ease-mola",
                marcado ? "scale-100 bg-primaria text-sobre-primaria" : "bg-texto/10",
              )}
            >
              {marcado && <Check className="size-3.5" strokeWidth={3} />}
            </span>
            {i.rotulo}
          </button>
        );
      })}
    </div>
  );
}

export function ChipFiltro({
  titulo,
  itens,
  escolhidos,
  aoMudar,
}: {
  titulo: string;
  itens: Array<{ valor: string; rotulo: string }>;
  escolhidos: string[];
  aoMudar: (v: string[]) => void;
}) {
  const [aberto, setAberto] = useState(false);
  const ancora = useRef<HTMLDivElement>(null);
  const rotulos = escolhidos.map((v) => itens.find((i) => i.valor === v)?.rotulo ?? v).join(", ");
  return (
    <div ref={ancora} className="anima-item flex h-8 items-center rounded-full bg-primaria-fundo text-sm text-primaria">
      <button
        type="button"
        aria-haspopup="dialog"
        aria-expanded={aberto}
        onClick={() => setAberto((a) => !a)}
        className="flex h-full items-center gap-1 rounded-l-full pr-1 pl-3"
      >
        <span className="font-normal text-texto-suave">{titulo} é</span>
        <span className="max-w-48 truncate font-semibold">{rotulos}</span>
      </button>
      <button
        type="button"
        aria-label={`Tirar o filtro ${titulo}`}
        onClick={() => aoMudar([])}
        className="mr-1 grid size-6 place-items-center rounded-full transition-colors hover:bg-primaria/15"
      >
        <X aria-hidden className="size-3.5" />
      </button>
      <Balao ancora={ancora} aberto={aberto} aoFechar={() => setAberto(false)} rotulo={`Filtro: ${titulo}`}>
        <ListaEscolha rotulo={titulo} itens={itens} escolhidos={escolhidos} aoMudar={aoMudar} />
      </Balao>
    </div>
  );
}

export function NovoFiltro<C extends string>({
  campos,
  ativos,
  aoEscolher,
}: {
  campos: Record<C, { titulo: string; itens: Array<{ valor: string; rotulo: string }> }>;
  ativos: C[];
  aoEscolher: (c: C, v: string[]) => void;
}) {
  const [aberto, setAberto] = useState(false);
  const [campo, setCampo] = useState<C | null>(null);
  const ancora = useRef<HTMLButtonElement>(null);
  const livres = (Object.keys(campos) as C[]).filter((c) => !ativos.includes(c));
  if (livres.length === 0) return null;
  return (
    <>
      <button
        ref={ancora}
        type="button"
        aria-haspopup="dialog"
        aria-expanded={aberto}
        onClick={() => {
          setCampo(null);
          setAberto((a) => !a);
        }}
        className="flex h-8 items-center gap-1.5 rounded-full bg-texto/6 px-3 text-sm font-medium text-texto-suave transition-colors hover:bg-texto/10 hover:text-texto"
      >
        <ListFilter aria-hidden className="size-4" />
        Filtro
      </button>
      <Balao ancora={ancora} aberto={aberto} aoFechar={() => setAberto(false)} rotulo="Novo filtro">
        {campo === null ? (
          <div className="flex min-w-48 flex-col gap-0.5">
            {livres.map((c) => (
              <button
                key={c}
                type="button"
                onClick={() => setCampo(c)}
                className="flex h-9 items-center justify-between gap-3 rounded-lg px-2 text-left transition-colors hover:bg-texto/6"
              >
                {campos[c].titulo}
                <ChevronRight aria-hidden className="size-4 text-texto-fraco" />
              </button>
            ))}
          </div>
        ) : (
          <div className="anima-painel flex flex-col gap-1">
            <p className="px-2 pb-1 text-xs font-semibold tracking-wide text-texto-fraco uppercase">{campos[campo].titulo}</p>
            <ListaEscolha
              rotulo={campos[campo].titulo}
              itens={campos[campo].itens}
              escolhidos={[]}
              aoMudar={(v) => {
                aoEscolher(campo, v);
                setAberto(false);
              }}
            />
          </div>
        )}
      </Balao>
    </>
  );
}
