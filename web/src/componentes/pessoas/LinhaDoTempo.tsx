// Linha do tempo vertical: marcos datados, do mais recente para o mais antigo, agrupados por ano. Serve à aba
// Histórico da ficha (uma pessoa) e à tela "Linha do tempo" (todos, com avatar, nome e matrícula).
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { Briefcase, CalendarClock, DoorClosed, DoorOpen, Layers, LogOut, Palmtree, RotateCcw, Stethoscope, Wallet } from "lucide-react";
import { type ReactNode, useState } from "react";
import { consultaFaixas, consultaLinhaDoTempo, type EventoLinhaDoTempo, type TipoEvento } from "@/api/linhaDoTempo";
import { Avatar } from "@/componentes/Avatar";
import { Gantt } from "@/componentes/pessoas/Gantt";
import { Segmentos } from "@/componentes/ui/segmentos";
import { formatarDataCurta } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { cn } from "@/lib/utils";

const ICONE: Record<TipoEvento, ReactNode> = {
  admissao: <DoorOpen />,
  readmissao: <RotateCcw />,
  desligamento: <LogOut />,
  cargo: <Briefcase />,
  escala: <CalendarClock />,
  departamento: <Layers />,
  salario: <Wallet />,
  ferias_inicio: <Palmtree />,
  ferias_fim: <Palmtree />,
  afastamento_inicio: <Stethoscope />,
  afastamento_fim: <DoorClosed />,
};

export const ROTULO_EVENTO: Record<TipoEvento, string> = {
  admissao: "Admissão",
  readmissao: "Readmissão",
  desligamento: "Desligamento",
  cargo: "Cargo",
  escala: "Escala",
  departamento: "Departamento",
  salario: "Salário",
  ferias_inicio: "Início das férias",
  ferias_fim: "Fim das férias",
  afastamento_inicio: "Início do afastamento",
  afastamento_fim: "Fim do afastamento",
};

/** Um marco. Com `comPessoa`, leva avatar, nome, #matrícula e o link para a ficha. */
export function Marco({ e, comPessoa = false }: { e: EventoLinhaDoTempo; comPessoa?: boolean }) {
  const troca = e.antes || e.depois ? `${e.antes ?? "—"} → ${e.depois ?? "—"}` : null;
  return (
    <li className="relative flex gap-3 py-2.5">
      <span aria-hidden className={cn("mt-0.5 grid size-7 shrink-0 place-items-center rounded-full [&>svg]:size-4", e.futuro ? "bg-info/15 text-info" : "bg-texto/8 text-texto-suave")}>
        {ICONE[e.tipo]}
      </span>
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        {comPessoa && (
          <Link to="/pessoas/$id" params={{ id: e.pessoa.id }} className="flex items-center gap-2 self-start rounded-md font-medium hover:underline">
            <Avatar nome={e.pessoa.nome} login={e.pessoa.nome} matiz={null} simbolo={null} className="size-6 text-xs" />
            <span>{e.pessoa.nome}</span>
            {e.pessoa.matricula != null && <span className="font-mono text-xs text-texto-fraco">#{e.pessoa.matricula}</span>}
          </Link>
        )}
        <span className="flex flex-wrap items-baseline gap-x-2">
          <span className="font-medium tabular-nums">{formatarDataCurta(e.data)}</span>
          <span>{e.texto}</span>
          {e.futuro && <span className="text-xs text-info">Agendado</span>}
        </span>
        {troca && <span className="text-sm text-texto-suave">{troca}</span>}
      </div>
    </li>
  );
}

/** Agrupa por ano, mantendo a ordem recebida (mais recente primeiro). */
export function LinhaDoTempo({ eventos, comPessoa = false }: { eventos: readonly EventoLinhaDoTempo[]; comPessoa?: boolean }) {
  const anos: Array<{ ano: string; itens: EventoLinhaDoTempo[] }> = [];
  for (const e of eventos) {
    const ano = e.data.slice(0, 4);
    const ultimo = anos.at(-1);
    if (ultimo?.ano === ano) ultimo.itens.push(e);
    else anos.push({ ano, itens: [e] });
  }
  return (
    <div className="flex flex-col gap-5">
      {anos.map((g) => (
        <section key={g.ano} aria-label={g.ano} className="flex flex-col">
          <h3 className="text-xs font-semibold tracking-wide text-texto-fraco uppercase">{g.ano}</h3>
          <ol className="flex flex-col divide-y divide-texto/6 border-l-2 border-texto/10 pl-4">
            {g.itens.map((e) => (
              <Marco key={e.id} e={e} comPessoa={comPessoa} />
            ))}
          </ol>
        </section>
      ))}
    </div>
  );
}

/** A trajetória de uma pessoa (aba Histórico › Linha do tempo): Gráfico (o padrão) ou Lista. */
export function TrajetoriaDaPessoa({ pessoaId }: { pessoaId: string }) {
  const [vista, setVista] = useState<"grafico" | "lista">("grafico");
  return (
    <div className="flex flex-col gap-4">
      <Segmentos
        rotulo="Visão da linha do tempo"
        opcoes={[
          { valor: "grafico", rotulo: "Gráfico" },
          { valor: "lista", rotulo: "Lista" },
        ]}
        valor={vista}
        aoMudar={setVista}
        className="self-start"
      />
      {vista === "grafico" ? <GraficoDaPessoa pessoaId={pessoaId} /> : <ListaDaPessoa pessoaId={pessoaId} />}
    </div>
  );
}

function GraficoDaPessoa({ pessoaId }: { pessoaId: string }) {
  const q = useQuery(consultaFaixas({ pessoa: pessoaId, tipos: ["vinculo", "cargo", "escala", "ferias", "afastamento"] }));
  if (q.isPending) return <p className="py-4 text-center text-texto-suave">Carregando…</p>;
  if (q.error) return <p role="alert" className="py-4 text-center text-perigo">{mensagemDeErro(q.error)}</p>;
  if (q.data.pessoas.length === 0) return <p className="py-4 text-center text-texto-suave">Nada registrado ainda.</p>;
  return <Gantt pessoas={q.data.pessoas} />;
}

function ListaDaPessoa({ pessoaId }: { pessoaId: string }) {
  const q = useQuery(consultaLinhaDoTempo({ pessoa: pessoaId, porPagina: 200 }));
  if (q.isPending) return <p className="py-4 text-center text-texto-suave">Carregando…</p>;
  if (q.error) return <p role="alert" className="py-4 text-center text-perigo">{mensagemDeErro(q.error)}</p>;
  if (q.data.itens.length === 0) return <p className="py-4 text-center text-texto-suave">Nada registrado ainda.</p>;
  return (
    <section className="anima-item rounded-3xl bg-superficie px-5 py-4 shadow-suave">
      <LinhaDoTempo eventos={q.data.itens} />
    </section>
  );
}
