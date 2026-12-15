// Semana da escala: sete colunas (segunda a domingo), cada dia com Diurno e Noturno empilhados, os nomes à vista e o que
// muda o dia (falta, atestado, férias, afastamento, troca, extra). Clicar num plantão abre o detalhe, como na grade.
import { Flag, Moon, Star, Sun } from "lucide-react";
import type { ReactNode } from "react";
import type { CalendarioMes, DiaCalendario } from "@/api/calendario";
import { comEfeito, type EntradaPlantao, type PessoaNaEscala, type Plantao, soFacultativos } from "@/api/escala";
import { hoje } from "@/lib/datas";
import { nomeCurto } from "@/lib/escala-periodo";
import { cn } from "@/lib/utils";
import { Chip, Marca, nomeEntrada, rotuloSaida } from "@/telas/escala/Calendario";
import { diaSemanaCurto } from "@/telas/ocorrencias/entrada";

function Pessoa({ p, dia, lider }: { p: PessoaNaEscala; dia: string; lider: boolean }) {
  const s = p.saida;
  return (
    <li className={cn("flex items-center gap-1 text-xs leading-5", s && "text-texto-suave")}>
      {s ? <Marca motivo={s.motivo} /> : <span aria-hidden className="mx-1 size-1.5 shrink-0 rounded-full bg-primaria" />}
      <span className={cn("truncate", s?.motivo === "troca" && "line-through")}>{nomeCurto(p.nome)}</span>
      {lider && <Star aria-hidden className="size-3 shrink-0 text-primaria" />}
      {lider && <span className="sr-only">líder</span>}
      {s && <span className="sr-only">{rotuloSaida(s, dia)}</span>}
    </li>
  );
}

function Entrada({ n }: { n: EntradaPlantao }) {
  const extra = n.motivo === "extra";
  return (
    <li className="flex items-center gap-1 text-xs leading-5">
      <Chip tom={extra ? "bg-sucesso-fundo text-sucesso" : "bg-info-fundo text-info"}>{extra ? "+" : "T"}</Chip>
      <span className="truncate">{n.pessoa ? nomeCurto(n.pessoa.nome) : nomeEntrada(n)}</span>
      <span className="sr-only">{extra ? "extra" : "troca"}{n.no_lugar_de ? `, no lugar de ${n.no_lugar_de.nome}` : ""}</span>
    </li>
  );
}

function Grupo({ titulo, pessoas, lider, entradas, dia, aoAbrir }: { titulo: string; pessoas: PessoaNaEscala[]; lider?: PessoaNaEscala | null | undefined; entradas: EntradaPlantao[]; dia: string; aoAbrir?: (() => void) | undefined }) {
  const cab = <span className="font-mono text-xs font-semibold">{titulo}</span>;
  return (
    <section aria-label={`${titulo}, ${dia.slice(8)}/${dia.slice(5, 7)}`} className="flex flex-col gap-0.5">
      {aoAbrir ? (
        <button type="button" onClick={aoAbrir} className="self-start rounded-md px-1 text-left hover:bg-texto/8 focus-visible:ring-2 focus-visible:ring-foco focus-visible:outline-none">
          {cab}
        </button>
      ) : (
        <span className="px-1">{cab}</span>
      )}
      <ul className="flex flex-col">
        {lider && <Pessoa p={lider} dia={dia} lider />}
        {pessoas.map((p) => (
          <Pessoa key={p.pessoa_id} p={p} dia={dia} lider={false} />
        ))}
        {entradas.map((n) => (
          <Entrada key={n.ocorrencia_id} n={n} />
        ))}
      </ul>
    </section>
  );
}

function Turno({ icone, titulo, children }: { icone: ReactNode; titulo: string; children: ReactNode }) {
  return (
    <section aria-label={titulo} className="flex flex-col gap-1.5 border-t border-texto/6 px-2 py-2">
      <h4 className="flex items-center gap-1 text-2xs font-semibold tracking-wide text-texto-fraco uppercase">
        {icone}
        {titulo}
      </h4>
      {children}
    </section>
  );
}

function ColunaDia({ d, aoAbrir }: { d: DiaCalendario; aoAbrir: (equipe: string, dia: string) => void }) {
  const hj = hoje();
  const noturno = (p: Plantao) => p.equipe.turno === "N";
  const diurnos = d.plantoes.filter((p) => !noturno(p));
  const noturnos = d.plantoes.filter(noturno);
  const e = d.expediente;
  const temExpediente = !!e?.dia_util && e.membros.length + e.entradas.length > 0;
  const grupo = (p: Plantao) => <Grupo key={p.equipe.id} titulo={p.equipe.codigo} dia={d.dia} lider={p.lider} pessoas={p.membros} entradas={p.entradas} aoAbrir={() => aoAbrir(p.equipe.id, d.dia)} />;
  return (
    <li aria-label={`${diaSemanaCurto(d.dia)}, ${d.dia.slice(8)}/${d.dia.slice(5, 7)}`} className={cn("flex min-w-0 flex-col rounded-2xl bg-superficie-elevada", d.dia === hj && "ring-2 ring-primaria/40")}>
      <header className="flex items-center justify-between gap-1 px-2 py-2">
        <span className="flex flex-col leading-tight">
          <span className="text-xs text-texto-fraco">{diaSemanaCurto(d.dia)}</span>
          <span className={cn("font-display text-lg font-semibold tabular-nums", d.dia === hj && "text-primaria")}>{d.dia.slice(8)}</span>
        </span>
        {comEfeito(d.feriados)[0] && (
          <span className="flex items-center">
            <Star aria-hidden className="size-3.5 text-aviso" />
            <span className="sr-only">feriado: {comEfeito(d.feriados)[0]!.nome}</span>
          </span>
        )}
        {soFacultativos(d.feriados)[0] && (
          <span className="flex items-center">
            <Flag aria-hidden className="size-3 text-texto-fraco" />
            <span className="sr-only">facultativo: {soFacultativos(d.feriados)[0]!.nome}</span>
          </span>
        )}
      </header>
      <Turno icone={<Sun aria-hidden className="size-3" />} titulo="Diurno">
        {diurnos.map(grupo)}
        {temExpediente && e && <Grupo titulo="Expediente" dia={d.dia} pessoas={e.membros} entradas={e.entradas} />}
        {diurnos.length === 0 && !temExpediente && <span className="px-1 text-xs text-texto-fraco">—</span>}
      </Turno>
      <Turno icone={<Moon aria-hidden className="size-3" />} titulo="Noturno">
        {noturnos.map(grupo)}
        {noturnos.length === 0 && <span className="px-1 text-xs text-texto-fraco">—</span>}
      </Turno>
      {d.extras_sem_plantao.length > 0 && (
        <Turno icone={null} titulo="Extras sem plantão">
          <ul className="flex flex-col">
            {d.extras_sem_plantao.map((n) => (
              <Entrada key={n.ocorrencia_id} n={n} />
            ))}
          </ul>
        </Turno>
      )}
    </li>
  );
}

export function SemanaEscala({ cal, aoAbrir }: { cal: CalendarioMes; aoAbrir: (equipe: string, dia: string) => void }) {
  return (
    <div role="group" aria-label={`Semana de ${cal.dias[0]!.dia.slice(8)}/${cal.dias[0]!.dia.slice(5, 7)}`} className="overflow-x-auto">
      <ol className="grid min-w-244 grid-cols-7 items-start gap-2">
        {cal.dias.map((d) => (
          <ColunaDia key={d.dia} d={d} aoAbrir={aoAbrir} />
        ))}
      </ol>
    </div>
  );
}
