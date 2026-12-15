// Escala por dia (padrão da tela Escala): duas colunas, Diurno e Noturno, com os plantões do dia agrupados e quem
// muda o dia (falta, atestado, troca, extra, férias, afastamento). Os dados são os de `GET /escala/{dia}`, a mesma
// fonte do "Agora": quem trabalha é regra do servidor, a tela só mostra.
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { ArrowLeftRight, CalendarDays, ChevronLeft, ChevronRight, Moon, Star, Sun, UserRoundPlus, Briefcase } from "lucide-react";
import { type ReactNode, useRef, useState } from "react";
import { comEfeito, consultaEscalaDia, type EntradaPlantao, type PessoaNaEscala, type Plantao, soFacultativos } from "@/api/escala";
import { Avatar } from "@/componentes/Avatar";
import { Matricula } from "@/componentes/pessoas/etiquetas";
import { Aviso } from "@/componentes/ui/aviso";
import { Balao } from "@/componentes/ui/balao";
import { Botao } from "@/componentes/ui/botao";
import { Calendario } from "@/componentes/ui/data";
import { type DataIso, formatarData, hoje, somarDias } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { cn } from "@/lib/utils";
import { Marca, nomeEntrada, rotuloSaida } from "@/telas/escala/Calendario";
import { diaPorExtenso } from "@/telas/Agora";

const noturno = (p: Plantao) => p.equipe.turno === "N";

function Selo({ tom, icone, children }: { tom: string; icone?: ReactNode; children: ReactNode }) {
  return (
    <span className={cn("inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-xs font-medium whitespace-nowrap", tom)}>
      {icone}
      {children}
    </span>
  );
}

/** Uma pessoa: avatar, nome, matrícula, cargo e o que muda o dia dela. */
function Linha({ p, dia, lider = false, saida = true, selos }: { p: PessoaNaEscala; dia: DataIso; lider?: boolean; saida?: boolean; selos?: ReactNode }) {
  const s = saida ? p.saida : null;
  const trocado = s?.motivo === "troca";
  return (
    <li className={cn("flex items-center gap-3 py-2", s && "text-texto-suave")}>
      <Avatar nome={p.nome} login={p.pessoa_id} matiz={null} simbolo={null} className="size-9" />
      <span className="flex min-w-0 flex-1 flex-col">
        <span className="flex flex-wrap items-center gap-x-2 gap-y-0.5">
          <Link to="/pessoas/$id" params={{ id: p.pessoa_id }} className={cn("truncate font-semibold hover:underline hover:underline-offset-2", trocado && "line-through")}>
            {p.nome}
          </Link>
          {lider && (
            <Selo tom="bg-primaria-fundo text-primaria" icone={<Star aria-hidden className="size-3" />}>
              Líder
            </Selo>
          )}
        </span>
        <span className="flex flex-wrap items-center gap-x-2 text-sm text-texto-suave">
          <Matricula n={p.matricula} className="text-texto-fraco" />
          {p.cargo && <span className="truncate">{p.cargo}</span>}
        </span>
      </span>
      <span className="flex shrink-0 flex-col items-end gap-1">
        {s && (
          <span className="inline-flex items-center gap-1.5 text-sm">
            <Marca motivo={s.motivo} />
            {rotuloSaida(s, dia)}
          </span>
        )}
        {selos}
      </span>
    </li>
  );
}

/** Quem entrou: troca ("cobrindo" quem cedeu) ou extra, com o plantão que cobre. */
function LinhaEntrada({ n, dia }: { n: EntradaPlantao; dia: DataIso }) {
  const extra = n.motivo === "extra";
  const cobre = n.no_lugar_de?.nome;
  const selo = (
    <Selo tom={extra ? "bg-sucesso-fundo text-sucesso" : "bg-info-fundo text-info"} icone={extra ? <UserRoundPlus aria-hidden className="size-3" /> : <ArrowLeftRight aria-hidden className="size-3" />}>
      {extra ? (cobre ? "extra, cobrindo" : "extra") : "cobrindo"}
      {cobre && ` ${cobre}`}
    </Selo>
  );
  return n.pessoa ? (
    <Linha p={n.pessoa} dia={dia} saida={false} selos={selo} />
  ) : (
    <li className="flex items-center gap-3 py-2">
      <span aria-hidden className="size-9 shrink-0" />
      <span className="min-w-0 flex-1 font-semibold">{nomeEntrada(n)}</span>
      {selo}
    </li>
  );
}

function GrupoPlantao({ dia, titulo, subtitulo, efetivo, lider, membros, entradas }: { dia: DataIso; titulo: string; subtitulo?: string | undefined; efetivo: number; lider?: PessoaNaEscala | null; membros: PessoaNaEscala[]; entradas: EntradaPlantao[] }) {
  return (
    <section aria-label={titulo} className="flex flex-col">
      <h3 className="flex items-baseline gap-2 border-b border-borda pb-1.5 text-sm font-semibold">
        <span className="font-mono">{titulo}</span>
        {subtitulo && <span className="font-normal text-texto-suave">{subtitulo}</span>}
        <span className="ml-auto font-normal text-texto-suave tabular-nums">{efetivo}</span>
      </h3>
      <ul className="flex flex-col divide-y divide-borda">
        {lider && <Linha p={lider} dia={dia} lider />}
        {membros.map((m) => (
          <Linha key={m.pessoa_id} p={m} dia={dia} />
        ))}
        {entradas.map((n) => (
          <LinhaEntrada key={n.ocorrencia_id} n={n} dia={dia} />
        ))}
      </ul>
    </section>
  );
}

function Coluna({ titulo, icone, horario, total, children }: { titulo: string; icone: ReactNode; horario?: string | undefined; total: number; children: ReactNode }) {
  const nome = titulo.toLowerCase();
  return (
    <section aria-label={titulo} className="flex min-w-0 flex-1 flex-col gap-4 rounded-3xl bg-superficie p-4 shadow-suave md:p-5">
      <header className="flex items-center gap-3">
        <span aria-hidden className={cn("grid size-10 shrink-0 place-items-center rounded-2xl", titulo === "Noturno" ? "bg-info-fundo text-info" : "bg-aviso-fundo text-aviso")}>
          {icone}
        </span>
        <div className="flex flex-col">
          <h2 className="text-lg font-semibold tracking-tight">
            {titulo}
            {horario && <span className="ml-2 font-mono text-sm font-normal text-texto-suave">{horario}</span>}
          </h2>
          <p className="text-sm text-texto-suave">
            {total} no {nome}
          </p>
        </div>
      </header>
      {children}
    </section>
  );
}

const horarioDe = (ps: Plantao[]) => (ps[0] ? `${ps[0].hora_inicio}–${ps[0].hora_fim}` : undefined);

export function DiaEscala({ dia, aoMudar }: { dia: DataIso; aoMudar: (d: DataIso) => void }) {
  const { data, error, isPending } = useQuery(consultaEscalaDia(dia));
  const [calendario, setCalendario] = useState(false);
  const ancora = useRef<HTMLButtonElement>(null);
  const hj = hoje();

  const plantoes = data?.plantoes ?? [];
  const diurnos = plantoes.filter((p) => !noturno(p));
  const noturnos = plantoes.filter(noturno);
  const exp = data?.expediente;
  const expedienteAtivo = !!exp?.dia_util && exp.membros.length + exp.entradas.length > 0;
  const efetivoExp = exp ? exp.membros.filter((m) => !m.saida).length + exp.entradas.length : 0;
  const totalDiurno = diurnos.reduce((s, p) => s + p.efetivo, 0) + (expedienteAtivo ? efetivoExp : 0);
  const totalNoturno = noturnos.reduce((s, p) => s + p.efetivo, 0);

  return (
    <div className="flex flex-col gap-5">
      <div className="flex flex-wrap items-center gap-3">
        <div role="group" aria-label="Dia" className="flex items-center gap-1 rounded-full bg-superficie p-1 shadow-suave">
          <button type="button" aria-label="Dia anterior" onClick={() => aoMudar(somarDias(dia, -1))} className="grid size-9 place-items-center rounded-full text-texto-suave hover:bg-texto/8 hover:text-texto">
            <ChevronLeft aria-hidden className="size-4.5" />
          </button>
          <button
            ref={ancora}
            type="button"
            aria-label="Escolher data"
            onClick={() => setCalendario((a) => !a)}
            className="flex min-w-36 items-center justify-center gap-2 rounded-full px-3 py-1 font-display text-lg font-semibold tabular-nums hover:bg-texto/8"
          >
            <CalendarDays aria-hidden className="size-4 text-texto-suave" />
            {formatarData(dia)}
          </button>
          <button type="button" aria-label="Dia seguinte" onClick={() => aoMudar(somarDias(dia, 1))} className="grid size-9 place-items-center rounded-full text-texto-suave hover:bg-texto/8 hover:text-texto">
            <ChevronRight aria-hidden className="size-4.5" />
          </button>
        </div>
        <Botao variante="secundaria" tamanho="pequeno" disabled={dia === hj} onClick={() => aoMudar(hj)}>
          Hoje
        </Botao>
        <p className="text-lg text-texto-suave first-letter:uppercase">{diaPorExtenso(dia)}</p>
        {exp && comEfeito(exp.feriados).length > 0 && (
          <span className="inline-flex items-center gap-1 text-sm text-aviso">
            <Star aria-hidden className="size-3.5" />
            {comEfeito(exp.feriados).map((f) => f.nome).join(", ")}
          </span>
        )}
        {exp && soFacultativos(exp.feriados).length > 0 && (
          <span className="inline-flex items-center gap-1.5 text-sm text-texto-fraco">
            {soFacultativos(exp.feriados).map((f) => f.nome).join(", ")}
            <span className="rounded-md bg-texto/6 px-1.5 text-xs">facultativo</span>
          </span>
        )}
      </div>
      <Balao ancora={ancora} aberto={calendario} aoFechar={() => setCalendario(false)} rotulo="Escolher data" lado="abaixo-inicio">
        <Calendario
          valor={dia}
          aoEscolher={(d) => {
            setCalendario(false);
            aoMudar(d);
          }}
        />
      </Balao>
      {isPending ? (
        <span className="esqueleto h-96 rounded-3xl" />
      ) : error || !data ? (
        <Aviso tom="perigo">{mensagemDeErro(error)}</Aviso>
      ) : (
        <>
          <div className="flex flex-col gap-4 md:flex-row md:items-start">
            <Coluna titulo="Diurno" icone={<Sun className="size-5" />} horario={horarioDe(diurnos)} total={totalDiurno}>
              {diurnos.map((p) => (
                <GrupoPlantao key={p.equipe.id} dia={dia} titulo={p.equipe.codigo} efetivo={p.efetivo} lider={p.lider} membros={p.membros} entradas={p.entradas} />
              ))}
              {expedienteAtivo && exp && <GrupoPlantao dia={dia} titulo="Expediente" subtitulo="5x2" efetivo={efetivoExp} membros={exp.membros} entradas={exp.entradas} />}
              {diurnos.length === 0 && !expedienteAtivo && <p className="text-sm text-texto-fraco">Ninguém neste turno.</p>}
            </Coluna>
            <Coluna titulo="Noturno" icone={<Moon className="size-5" />} horario={horarioDe(noturnos)} total={totalNoturno}>
              {noturnos.map((p) => (
                <GrupoPlantao key={p.equipe.id} dia={dia} titulo={p.equipe.codigo} efetivo={p.efetivo} lider={p.lider} membros={p.membros} entradas={p.entradas} />
              ))}
              {noturnos.length === 0 && <p className="text-sm text-texto-fraco">Ninguém neste turno.</p>}
            </Coluna>
          </div>
          {data.extras_sem_plantao.length > 0 && (
            <section aria-label="Extras sem plantão" className="flex flex-col gap-1 rounded-3xl bg-superficie p-4 shadow-suave md:p-5">
              <h2 className="flex items-center gap-2 text-sm font-semibold text-texto-suave">
                <Briefcase aria-hidden className="size-4" />
                Extras sem plantão
              </h2>
              <ul className="flex flex-col divide-y divide-borda">
                {data.extras_sem_plantao.map((n) => (
                  <LinhaEntrada key={n.ocorrencia_id} n={n} dia={dia} />
                ))}
              </ul>
            </section>
          )}
        </>
      )}
    </div>
  );
}
