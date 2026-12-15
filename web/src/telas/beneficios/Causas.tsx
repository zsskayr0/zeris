// Bloqueios e avisos da apuração agrupados por causa: um bloco recolhível por causa, com as pessoas em chips (cada
// uma uma vez só, com os benefícios afetados juntos) e uma ação curta quando existir.
import { Link } from "@tanstack/react-router";
import { ChevronDown } from "lucide-react";
import { type ReactNode, useId, useState } from "react";
import { ROTULO_RUBRICA } from "@/api/apuracao";
import { cn } from "@/lib/utils";

export type PessoaDaCausa = { pessoa_id: string; nome: string; rubricas: string[] };
export type Causa = {
  chave: string;
  titulo: string;
  /** Só o que complementa o título: "14 pessoas", "PLN1, PLD2". */
  resumo: string;
  pessoas?: PessoaDaCausa[];
  /** Chips sem link (ex.: códigos de plantão). */
  itens?: string[];
  acao?: ReactNode;
};

type Origem = { pessoa_id: string; nome: string; rubrica: keyof typeof ROTULO_RUBRICA; texto: string };

const SEM_ESCALA = /^sem escala em (.+)$/;
const SEM_ANCORA = /^a equipe (.+) não tem âncora em (.+)$/;

const n = (q: number, um: string, varios: string) => `${q} ${q === 1 ? um : varios}`;

/** Junta os itens bloqueados por causa; a mesma pessoa entra uma vez, com "VA, VT". */
export function agruparCausas(bloqueios: Origem[]): Causa[] {
  const grupos = new Map<string, { titulo: string; pessoas: Map<string, PessoaDaCausa>; equipes: Set<string>; tipo: "escala" | "ancora" | "outra" }>();
  for (const b of bloqueios) {
    let chave = b.texto;
    let titulo = b.texto.charAt(0).toUpperCase() + b.texto.slice(1);
    let tipo: "escala" | "ancora" | "outra" = "outra";
    const equipes: string[] = [];
    const e = SEM_ESCALA.exec(b.texto);
    const a = SEM_ANCORA.exec(b.texto);
    if (e) {
      chave = `escala|${e[1]}`;
      titulo = `Sem escala em ${e[1]}`;
      tipo = "escala";
    } else if (a) {
      chave = `ancora|${a[2]}`;
      titulo = `Plantão sem âncora em ${a[2]}`;
      tipo = "ancora";
      equipes.push(a[1]!);
    }
    const g = grupos.get(chave) ?? { titulo, pessoas: new Map(), equipes: new Set<string>(), tipo };
    grupos.set(chave, g);
    for (const q of equipes) g.equipes.add(q);
    const p = g.pessoas.get(b.pessoa_id) ?? { pessoa_id: b.pessoa_id, nome: b.nome, rubricas: [] };
    const r = ROTULO_RUBRICA[b.rubrica];
    if (!p.rubricas.includes(r)) p.rubricas.push(r);
    g.pessoas.set(b.pessoa_id, p);
  }
  return [...grupos.entries()].map(([chave, g]) => {
    const pessoas = [...g.pessoas.values()];
    if (g.tipo === "ancora") {
      const codigos = [...g.equipes].sort();
      return { chave, titulo: g.titulo, resumo: codigos.join(", "), itens: codigos, pessoas };
    }
    return { chave, titulo: g.titulo, resumo: n(pessoas.length, "pessoa", "pessoas"), pessoas };
  });
}

/** Ação curta de cada causa: a pessoa (quando é uma só) ou a tela onde se resolve. */
export function acaoDaCausa(c: Causa): ReactNode {
  if (c.chave.startsWith("ancora|")) {
    return (
      <Link to="/" search={{ config: "equipes" }} className="font-medium text-primaria underline-offset-2 hover:underline">
        Abrir Plantões
      </Link>
    );
  }
  const unica = c.pessoas?.length === 1 ? c.pessoas[0]! : null;
  if (!unica) return null;
  return (
    <Link to="/pessoas/$id" params={{ id: unica.pessoa_id }} search={{ aba: "escala" }} className="font-medium text-primaria underline-offset-2 hover:underline">
      Abrir a pessoa
    </Link>
  );
}

const chip = "inline-flex items-center gap-1.5 rounded-full bg-texto/8 px-2.5 py-0.5 text-sm";

/** Bloco recolhível: título e resumo sempre à vista; os chips abrem e fecham. Começa aberto quando é curto. */
export function BlocoDeCausa({ causa, aberto: inicial }: { causa: Causa; aberto?: boolean }) {
  const total = (causa.pessoas?.length ?? 0) + (causa.itens?.length ?? 0);
  const [aberto, setAberto] = useState(inicial ?? total <= 4);
  const id = useId();
  const acao = causa.acao ?? acaoDaCausa(causa);
  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1">
        <button
          type="button"
          aria-expanded={aberto}
          aria-controls={id}
          onClick={() => setAberto((a) => !a)}
          className="flex min-w-0 items-center gap-1.5 rounded-lg text-left"
        >
          <ChevronDown aria-hidden className={cn("size-4 shrink-0 text-texto-fraco transition-transform", !aberto && "-rotate-90")} />
          <span>
            <span className="font-semibold">{causa.titulo}</span>
            <span className="text-texto-suave"> · {causa.resumo}</span>
          </span>
        </button>
        {acao && <span className="text-sm">{acao}</span>}
      </div>
      {aberto && (
        <ul id={id} className="flex flex-wrap gap-1.5 pl-5.5">
          {causa.itens?.map((i) => (
            <li key={i} className={cn(chip, "font-mono")}>
              {i}
            </li>
          ))}
          {causa.pessoas?.map((p) => (
            <li key={p.pessoa_id}>
              <Link to="/pessoas/$id" params={{ id: p.pessoa_id }} search={{ aba: "escala" }} className={cn(chip, "transition-colors hover:bg-texto/14")}>
                <span className="font-medium">{p.nome}</span>
                {p.rubricas.length > 0 && <span className="text-texto-fraco">{p.rubricas.join(", ")}</span>}
              </Link>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
