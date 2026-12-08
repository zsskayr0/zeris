import { useQuery } from "@tanstack/react-query";
import { Link, useNavigate, useSearch } from "@tanstack/react-router";
import { CalendarDays, CalendarOff, Clock3, MessageCircle, Moon, Phone, PhoneOff, Sun, UserRoundX } from "lucide-react";
import { type ReactNode, type Ref, useEffect, useRef, useState } from "react";
import {
  consultaAgora,
  consultaEscalaDia,
  type ExpedienteDia,
  instanteLocal,
  linkTelefone,
  numeroWhatsapp,
  type PessoaNaEscala,
  type Plantao,
} from "@/api/escala";
import { Matricula } from "@/componentes/pessoas/etiquetas";
import { Aviso } from "@/componentes/ui/aviso";
import { Balao } from "@/componentes/ui/balao";
import { classeBotao } from "@/componentes/ui/botao";
import { Calendario } from "@/componentes/ui/data";
import { type DataIso, formatarDataCurta, somarDias } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { cn } from "@/lib/utils";

/** Relógio do aparelho, que anda sozinho: a tela "Agora" se atualiza a cada virada de minuto. */
function useRelogio(passo = 15_000): Date {
  const [agora, setAgora] = useState(() => new Date());
  useEffect(() => {
    const t = setInterval(() => setAgora(new Date()), passo);
    return () => clearInterval(t);
  }, [passo]);
  return agora;
}

const extenso = new Intl.DateTimeFormat("pt-BR", { timeZone: "UTC", weekday: "long", day: "numeric", month: "long" });
/** "terça-feira, 8 de dezembro" (a data já está no fuso da casa). */
export function diaPorExtenso(d: DataIso): string {
  return extenso.format(new Date(`${d}T12:00:00Z`));
}

/** "hoje às 19:00", "ontem às 19:00", "amanhã às 07:00" ou "12/12 às 07:00", relativo ao dia de referência. */
export function quando(instante: string, referencia: DataIso): string {
  const dia = instante.slice(0, 10);
  const hora = instante.slice(11, 16);
  const nome =
    dia === referencia
      ? "hoje"
      : dia === somarDias(referencia, -1)
        ? "ontem"
        : dia === somarDias(referencia, 1)
          ? "amanhã"
          : formatarDataCurta(dia).slice(0, 5);
  return `${nome} às ${hora}`;
}

/** Ligar e WhatsApp como links (um toque até o discador). Sem número, diz isso em vez de um botão morto. */
function Contatos({ p, grande = false }: { p: PessoaNaEscala; grande?: boolean }) {
  const zap = p.whatsapp ? numeroWhatsapp(p.whatsapp) : null;
  if (!p.telefone && !zap)
    return (
      <span className={cn("flex items-center gap-1.5 text-sm text-texto-fraco", grande && "py-2")}>
        <PhoneOff aria-hidden className="size-4" />
        Sem telefone cadastrado
      </span>
    );
  if (grande)
    return (
      <div className="grid grid-cols-2 gap-2">
        {p.telefone ? (
          <a href={linkTelefone(p.telefone)} className={classeBotao({ className: "h-14 rounded-2xl text-lg" })} aria-label={`Ligar para ${p.nome}`}>
            <Phone aria-hidden className="size-5" />
            Ligar
          </a>
        ) : (
          <span className="grid h-14 place-items-center rounded-2xl bg-texto/4 text-sm text-texto-fraco">Sem telefone</span>
        )}
        {zap ? (
          <a
            href={`https://wa.me/${zap}`}
            target="_blank"
            rel="noopener noreferrer"
            className={classeBotao({ variante: "secundaria", className: "h-14 rounded-2xl text-lg" })}
            aria-label={`WhatsApp de ${p.nome}`}
          >
            <MessageCircle aria-hidden className="size-5" />
            WhatsApp
          </a>
        ) : (
          <span className="grid h-14 place-items-center rounded-2xl bg-texto/4 text-sm text-texto-fraco">Sem WhatsApp</span>
        )}
      </div>
    );
  const icone = "grid size-11 shrink-0 place-items-center rounded-full transition-all duration-200 ease-mola active:scale-95";
  return (
    <div className="flex shrink-0 gap-1.5">
      {p.telefone && (
        <a href={linkTelefone(p.telefone)} aria-label={`Ligar para ${p.nome}`} className={cn(icone, "bg-primaria-fundo text-primaria hover:bg-primaria/20")}>
          <Phone aria-hidden className="size-5" />
        </a>
      )}
      {zap && (
        <a
          href={`https://wa.me/${zap}`}
          target="_blank"
          rel="noopener noreferrer"
          aria-label={`WhatsApp de ${p.nome}`}
          className={cn(icone, "bg-texto/8 text-texto hover:bg-texto/12")}
        >
          <MessageCircle aria-hidden className="size-5" />
        </a>
      )}
    </div>
  );
}

function Ausencia({ texto }: { texto: string }) {
  return (
    <span className="inline-flex items-center gap-1 rounded-full bg-aviso-fundo px-2 py-0.5 text-xs font-medium text-aviso">
      <CalendarOff aria-hidden className="size-3" />
      {texto}
    </span>
  );
}

function NomePessoa({ p, grande = false }: { p: PessoaNaEscala; grande?: boolean }) {
  return (
    <span className="flex min-w-0 flex-col">
      <Link
        to="/pessoas/$id"
        params={{ id: p.pessoa_id }}
        className={cn("truncate font-semibold hover:underline hover:underline-offset-2", grande ? "text-xl tracking-tight" : "text-base")}
      >
        {p.nome}
      </Link>
      <span className="flex flex-wrap items-center gap-x-2 gap-y-1 text-sm text-texto-suave">
        {p.apelido && <span>“{p.apelido}”</span>}
        {p.matricula != null && <Matricula n={p.matricula} className="text-texto-fraco" />}
        {p.ausencia && <Ausencia texto={p.ausencia} />}
      </span>
    </span>
  );
}

/** Um plantão: a líder em destaque no topo (Ligar e WhatsApp grandes) e os membros embaixo. */
function CartaoPlantao({ p, referencia, destaque }: { p: Plantao; referencia: DataIso; destaque: boolean }) {
  const noturno = p.equipe.turno === "N";
  const Turno = noturno ? Moon : Sun;
  const tituloId = `plantao-${p.equipe.id}-${p.dia}`;
  return (
    <section aria-labelledby={tituloId} className={cn("anima-item flex flex-col gap-4 rounded-3xl bg-superficie p-4 shadow-suave md:p-5", destaque && "ring-1 ring-primaria/30")}>
      <header className="flex items-start gap-3">
        <span aria-hidden className={cn("grid size-10 shrink-0 place-items-center rounded-2xl", noturno ? "bg-info-fundo text-info" : "bg-aviso-fundo text-aviso")}>
          <Turno className="size-5" />
        </span>
        <div className="flex min-w-0 flex-col">
          <h3 id={tituloId} className="flex flex-wrap items-baseline gap-x-2 text-lg font-semibold tracking-tight">
            <span className="font-mono">{p.equipe.codigo}</span>
            <span className="text-base font-medium text-texto-suave">
              {noturno ? "Noturno" : "Diurno"}
              {p.equipe.nome ? ` · ${p.equipe.nome}` : ""}
            </span>
          </h3>
          <p className="text-sm text-texto-suave">
            {destaque ? "Começou" : "Começa"} {quando(p.inicio, referencia)} · termina {quando(p.fim, referencia)}
          </p>
          <p className="text-xs text-texto-fraco">
            Plantão de dia {p.paridade === "par" ? "par" : "ímpar"}
            {p.feriado ? ` · feriado: ${p.feriado}` : ""}
          </p>
        </div>
      </header>

      {p.lider ? (
        <div className="flex flex-col gap-3 rounded-2xl bg-texto/5 p-3">
          <div className="flex flex-col gap-0.5">
            <span className="text-xs font-semibold tracking-wide text-primaria uppercase">Líder</span>
            <NomePessoa p={p.lider} grande />
          </div>
          <Contatos p={p.lider} grande />
        </div>
      ) : (
        <p className="flex items-center gap-2 rounded-2xl bg-texto/5 px-3 py-3 text-sm text-texto-suave">
          <UserRoundX aria-hidden className="size-5 text-aviso" />
          Equipe sem líder cadastrada.
        </p>
      )}

      {p.membros.length > 0 ? (
        <ul aria-label={`Equipe ${p.equipe.codigo}`} className="flex flex-col">
          {p.membros.map((m) => (
            <li key={m.pessoa_id} className="flex items-center gap-3 border-t border-borda py-2.5 first:border-t-0">
              <span className="min-w-0 flex-1">
                <NomePessoa p={m} />
              </span>
              <Contatos p={m} />
            </li>
          ))}
        </ul>
      ) : (
        <p className="text-sm text-texto-fraco">Ninguém mais escalado neste plantão.</p>
      )}
    </section>
  );
}

function Expediente({ e, titulo }: { e: ExpedienteDia; titulo: string }) {
  return (
    <section aria-labelledby="expediente" className="flex flex-col gap-2">
      <h2 id="expediente" className="px-1 text-sm font-semibold text-texto-suave">
        {titulo}
      </h2>
      {e.feriados.length > 0 && (
        <p className="flex items-center gap-2 px-1 text-sm text-aviso">
          <CalendarOff aria-hidden className="size-4" />
          Feriado: {e.feriados.map((f) => f.nome).join(", ")}
        </p>
      )}
      {!e.dia_util ? (
        <p className="rounded-3xl bg-superficie px-5 py-4 text-texto-suave shadow-suave">Sem expediente neste dia.</p>
      ) : e.membros.length === 0 ? (
        <p className="rounded-3xl bg-superficie px-5 py-4 text-texto-suave shadow-suave">Ninguém com expediente neste dia.</p>
      ) : (
        <ul className="flex flex-col rounded-3xl bg-superficie px-4 py-1 shadow-suave">
          {e.membros.map((m) => (
            <li key={m.pessoa_id} className="flex items-center gap-3 border-t border-borda py-2.5 first:border-t-0">
              <span className="min-w-0 flex-1">
                <NomePessoa p={m} />
              </span>
              <Contatos p={m} />
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

function Secao({ id, titulo, children }: { id: string; titulo: string; children: ReactNode }) {
  return (
    <section aria-labelledby={id} className="flex flex-col gap-2">
      <h2 id={id} className="px-1 text-sm font-semibold text-texto-suave">
        {titulo}
      </h2>
      {children}
    </section>
  );
}

function Esqueleto() {
  return (
    <div aria-hidden className="flex flex-col gap-3">
      <div className="h-64 animate-pulse rounded-3xl bg-superficie" />
      <div className="h-24 animate-pulse rounded-3xl bg-superficie" />
    </div>
  );
}

function Erro({ erro }: { erro: unknown }) {
  return (
    <Aviso tom="perigo" titulo="Não foi possível carregar a escala.">
      <p>{mensagemDeErro(erro) ?? "Tente de novo em instantes."}</p>
    </Aviso>
  );
}

/** O que está em curso no instante, o próximo plantão e o expediente de hoje. */
function VistaAgora({ instante }: { instante: string }) {
  const { data, error, isPending } = useQuery(consultaAgora(instante));
  if (isPending) return <Esqueleto />;
  if (error || !data) return <Erro erro={error} />;
  const hoje = instante.slice(0, 10);
  return (
    <>
      <Secao id="em-curso" titulo="Em plantão agora">
        {data.em_curso.length === 0 ? (
          <p className="rounded-3xl bg-superficie px-5 py-4 text-texto-suave shadow-suave">Nenhum plantão em curso.</p>
        ) : (
          data.em_curso.map((p) => <CartaoPlantao key={`${p.equipe.id}-${p.dia}`} p={p} referencia={hoje} destaque />)
        )}
      </Secao>
      {data.a_seguir.length > 0 && (
        <Secao id="a-seguir" titulo="A seguir">
          {data.a_seguir.map((p) => (
            <CartaoPlantao key={`${p.equipe.id}-${p.dia}`} p={p} referencia={hoje} destaque={false} />
          ))}
        </Secao>
      )}
      <Expediente e={data.expediente} titulo="Expediente de hoje" />
    </>
  );
}

/** A escala de um dia: os plantões que começam nele e o expediente. */
function VistaDia({ dia }: { dia: DataIso }) {
  const { data, error, isPending } = useQuery(consultaEscalaDia(dia));
  if (isPending) return <Esqueleto />;
  if (error || !data) return <Erro erro={error} />;
  return (
    <>
      <Secao id="plantoes-dia" titulo="Plantões">
        {data.plantoes.length === 0 ? (
          <p className="rounded-3xl bg-superficie px-5 py-4 text-texto-suave shadow-suave">Nenhum plantão começa neste dia.</p>
        ) : (
          data.plantoes.map((p) => <CartaoPlantao key={`${p.equipe.id}-${p.dia}`} p={p} referencia={dia} destaque={false} />)
        )}
      </Secao>
      <Expediente e={data.expediente} titulo="Expediente" />
    </>
  );
}

type Modo = "agora" | "amanha" | "data";

function BotaoModo({ ativo, onClick, icone, children, ref }: { ativo: boolean; onClick: () => void; icone: ReactNode; children: ReactNode; ref?: Ref<HTMLButtonElement> }) {
  return (
    <button
      ref={ref}
      type="button"
      aria-pressed={ativo}
      onClick={onClick}
      className={cn(
        "flex h-11 min-w-0 flex-1 items-center justify-center gap-1.5 rounded-xl px-2 text-sm font-semibold whitespace-nowrap transition-all duration-200 ease-mola active:scale-97",
        ativo ? "bg-primaria text-sobre-primaria" : "bg-texto/6 text-texto-suave hover:bg-texto/10 hover:text-texto",
      )}
    >
      {/* No celular estreito, só o texto: os três cabem sem cortar "Escolher data". */}
      <span className="contents max-sm:hidden">{icone}</span>
      <span className="truncate">{children}</span>
    </button>
  );
}

/**
 * "Agora" (ZERIS-FRONTEND §5.2): quem está de plantão e como falar com a líder. Pensada para o celular: alvos
 * grandes, a líder no topo e Ligar a um toque. O instante é o relógio do aparelho, no fuso da casa.
 */
export function TelaAgora() {
  const { dia } = useSearch({ from: "/app/agora" });
  const navigate = useNavigate({ from: "/agora" });
  const relogio = useRelogio();
  const instante = instanteLocal(relogio);
  const hoje = instante.slice(0, 10);
  const amanha = somarDias(hoje, 1);
  const modo: Modo = !dia ? "agora" : dia === amanha ? "amanha" : "data";
  const [calendario, setCalendario] = useState(false);
  const ancora = useRef<HTMLButtonElement>(null);
  const ir = (d: DataIso | undefined) => void navigate({ search: (s) => ({ ...s, dia: d }) });

  return (
    <div className="mx-auto flex max-w-2xl flex-col gap-5">
      <div className="flex flex-col gap-1">
        <h1 className="text-3xl font-bold tracking-tight">{modo === "agora" ? "Agora" : modo === "amanha" ? "Amanhã" : "Escala do dia"}</h1>
        <p className="text-texto-suave first-letter:uppercase">
          {modo === "agora" ? `${diaPorExtenso(hoje)} · ${instante.slice(11)}` : diaPorExtenso(dia!)}
        </p>
      </div>
      <div role="group" aria-label="Quando" className="flex gap-2">
        <BotaoModo ativo={modo === "agora"} onClick={() => ir(undefined)} icone={<Clock3 aria-hidden className="size-4" />}>
          Agora
        </BotaoModo>
        <BotaoModo ativo={modo === "amanha"} onClick={() => ir(amanha)} icone={<Sun aria-hidden className="size-4" />}>
          Amanhã
        </BotaoModo>
        <BotaoModo ref={ancora} ativo={modo === "data"} onClick={() => setCalendario((a) => !a)} icone={<CalendarDays aria-hidden className="size-4" />}>
          {modo === "data" ? formatarDataCurta(dia!).slice(0, 5) : "Escolher data"}
        </BotaoModo>
      </div>
      <Balao ancora={ancora} aberto={calendario} aoFechar={() => setCalendario(false)} rotulo="Escolher data" lado="abaixo-fim">
        <Calendario
          valor={dia ?? hoje}
          aoEscolher={(d) => {
            setCalendario(false);
            ir(d === hoje ? undefined : d);
          }}
        />
      </Balao>
      {modo === "agora" ? <VistaAgora instante={instante} /> : <VistaDia dia={dia!} />}
    </div>
  );
}
