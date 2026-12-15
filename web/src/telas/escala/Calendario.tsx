// Calendário da escala (F2, fatia 2; ZERIS-FRONTEND §5.1): o mês × dias, uma linha por equipe com os membros, e as
// exceções por cima da escala-base (falta, atestado, afastamento, férias, suspensão, extra, troca e feriado). Clicar no
// plantão abre o detalhe, com "Lançar falta", "Lançar extra" e "Registrar troca". Quem trabalha é regra do servidor
// (`saida`, `entradas`, `efetivo`): a tela só mostra. No celular, vira uma lista por dia.
import { useQueries, useQuery } from "@tanstack/react-query";
import { useNavigate, useSearch } from "@tanstack/react-router";
import { ArrowLeftRight, Briefcase, CalendarX2, ChevronLeft, ChevronRight, Flag, Moon, Plus, Star, Sun, UserRoundPlus } from "lucide-react";
import { type ReactNode, useMemo, useState } from "react";
import { type CalendarioMes, consultaCalendario } from "@/api/calendario";
import { consultaEu } from "@/api/consultas";
import { comEfeito, type EntradaPlantao, type MotivoSaida, type PessoaNaEscala, type SaidaPlantao, soFacultativos } from "@/api/escala";
import { consultaTiposOcorrencia } from "@/api/ficha";
import { Aviso } from "@/componentes/ui/aviso";
import { Botao } from "@/componentes/ui/botao";
import { Segmentos } from "@/componentes/ui/segmentos";
import { Dialogo } from "@/componentes/ui/dialogo";
import { hoje } from "@/lib/datas";
import { competencias, iniciaisDe, intervalo, mover, ROTULO_VISAO, rotuloIntervalo, VISOES, type Visao } from "@/lib/escala-periodo";
import { mensagemDeErro } from "@/lib/erros";
import { cn } from "@/lib/utils";
import { DiaEscala } from "@/telas/escala/Dia";
import { LinhaDoTempoEscala } from "@/telas/escala/Linha";
import { SemanaEscala } from "@/telas/escala/Semana";
import { FormTroca } from "@/telas/escala/Troca";
import { FormSimples, useCelular } from "@/telas/ocorrencias/Celular";
import { SeletorCompetencia } from "@/telas/ocorrencias/Competencia";
import { ddmm, diaSemanaCurto, rotuloCompetencia } from "@/telas/ocorrencias/entrada";

export type BuscaEscala = { visao?: Visao | undefined; /** Só para links antigos: o mês, quando não há `dia`. */ mes?: string | undefined; dia?: string | undefined; equipe?: string | undefined };

/** Letra e tom de cada motivo de saída (a legenda explica; o texto inteiro vai para o leitor de tela e o detalhe). */
export const MARCA: Record<MotivoSaida, { letra: string; nome: string; tom: string }> = {
  falta: { letra: "F", nome: "Falta", tom: "bg-perigo-fundo text-perigo" },
  atestado: { letra: "A", nome: "Atestado", tom: "bg-aviso-fundo text-aviso" },
  afastamento: { letra: "Af", nome: "Afastamento", tom: "bg-aviso-fundo text-aviso" },
  ferias: { letra: "Fé", nome: "Férias", tom: "bg-info-fundo text-info" },
  suspensao: { letra: "S", nome: "Suspensão", tom: "bg-perigo-fundo text-perigo" },
  troca: { letra: "T", nome: "Troca", tom: "bg-info-fundo text-info" },
  ausencia: { letra: "Au", nome: "Ausência", tom: "bg-aviso-fundo text-aviso" },
};

/** "Atestado até 16/12": o rótulo vem do servidor; o último dia completa, se for depois deste ("Falta", não "Falta até hoje"). */
export const rotuloSaida = (s: SaidaPlantao, dia: string) => (s.ate && s.ate > dia ? `${s.rotulo} até ${ddmm(s.ate)}` : s.rotulo);
export const nomeEntrada = (n: EntradaPlantao) => n.pessoa?.nome ?? n.fornecedor ?? "Terceirizado";
export const detalheEntrada = (n: EntradaPlantao) =>
  [n.motivo === "extra" ? "extra" : "troca", n.no_lugar_de && `${n.motivo === "extra" ? "cobrindo" : "no lugar de"} ${n.no_lugar_de.nome}`].filter(Boolean).join(" · ");

// ---------- o mês, reorganizado por equipe (o contrato vem por dia) ----------

type Celula = { dia: string; lider: string | null; grupo: PessoaNaEscala[]; entradas: EntradaPlantao[]; efetivo: number };
type Bloco = { id: string; codigo: string; turno: "D" | "N" | "E"; horas: string | null; titulo: string; membros: Array<{ id: string; nome: string }>; porDia: Map<string, Celula> };

export const EXPEDIENTE = "expediente";

function montarBlocos(cal: CalendarioMes): Bloco[] {
  const blocos = new Map<string, Bloco & { ordem: string }>();
  const pegar = (id: string, novo: () => Bloco & { ordem: string }) => blocos.get(id) ?? blocos.set(id, novo()).get(id)!;
  for (const d of cal.dias) {
    for (const p of d.plantoes) {
      const horas = `${p.hora_inicio}–${p.hora_fim}`;
      const turno = p.equipe.turno === "N" ? "N" : "D";
      const b = pegar(p.equipe.id, () => ({
        id: p.equipe.id,
        codigo: p.equipe.codigo,
        turno,
        horas,
        titulo: `${p.equipe.codigo} · ${turno === "N" ? "Noturno" : "Diurno"} ${horas}`,
        membros: [],
        porDia: new Map(),
        ordem: `${p.hora_inicio} ${p.equipe.codigo}`,
      }));
      b.porDia.set(d.dia, { dia: d.dia, lider: p.lider?.pessoa_id ?? null, grupo: [...(p.lider ? [p.lider] : []), ...p.membros], entradas: p.entradas, efetivo: p.efetivo });
    }
    const e = d.expediente;
    if (e?.dia_util && (e.membros.length > 0 || e.entradas.length > 0)) {
      const b = pegar(EXPEDIENTE, () => ({ id: EXPEDIENTE, codigo: "Expediente", turno: "E", horas: null, titulo: "Expediente", membros: [], porDia: new Map(), ordem: "" }));
      b.porDia.set(d.dia, { dia: d.dia, lider: null, grupo: e.membros, entradas: e.entradas, efetivo: e.membros.filter((m) => !m.saida).length + e.entradas.length });
    }
  }
  for (const b of blocos.values()) {
    const vistos = new Map<string, string>();
    for (const c of b.porDia.values()) for (const m of c.grupo) vistos.set(m.pessoa_id, m.nome);
    b.membros = [...vistos].map(([id, nome]) => ({ id, nome })).sort((x, y) => x.nome.localeCompare(y.nome, "pt-BR"));
  }
  // Plantões pela hora de início; o expediente por último.
  return [...blocos.values()].sort((x, y) => Number(x.id === EXPEDIENTE) - Number(y.id === EXPEDIENTE) || x.ordem.localeCompare(y.ordem));
}

/** Quem pode entrar numa troca: as pessoas da escala do mês (externos só aparecem como entrada, nunca no grupo). */
const pessoasDaEscala = (blocos: Bloco[]) => {
  const m = new Map<string, string>();
  for (const b of blocos) for (const x of b.membros) m.set(x.id, x.nome);
  return [...m].map(([pessoa_id, nome]) => ({ pessoa_id, nome }));
};

export function resumoCelula(c: Celula): string {
  const extras = c.entradas.filter((e) => e.motivo === "extra").length;
  const trocas = c.entradas.filter((e) => e.motivo === "troca").length;
  const ausencias = c.grupo.filter((m) => m.saida && m.saida.motivo !== "troca").length;
  const plural = (n: number, um: string, muitos: string) => `${n} ${n === 1 ? um : muitos}`;
  return [
    plural(c.efetivo, "pessoa", "pessoas"),
    ausencias > 0 && plural(ausencias, "ausência", "ausências"),
    extras > 0 && plural(extras, "extra", "extras"),
    trocas > 0 && plural(trocas, "troca", "trocas"),
  ]
    .filter(Boolean)
    .join(", ");
}

const feriadoDo = (cal: CalendarioMes, dia: string) => comEfeito(cal.dias.find((d) => d.dia === dia)?.feriados ?? [])[0]?.nome ?? null;

// ---------- tela ----------

export function TelaEscala() {
  const busca = useSearch({ strict: false }) as BuscaEscala;
  const navigate = useNavigate();
  const hj = hoje();
  const visao = busca.visao ?? "dia";
  const ancora = busca.dia ?? (busca.mes ? `${busca.mes}-01` : hj);
  /** Navega mantendo a visão e a âncora, trocando só o que vier em `b`. */
  const ir = (b: BuscaEscala = {}) => {
    const v = "visao" in b ? b.visao : visao;
    const d = "dia" in b ? b.dia : ancora;
    void navigate({ to: "/escala", search: { visao: v === "dia" ? undefined : v, dia: d === hj && !b.equipe ? undefined : d, equipe: b.equipe } } as never);
  };
  const { data: eu } = useQuery(consultaEu);
  const podeEditar = !!eu?.capacidades.editar_dados;
  const celular = useCelular();
  const grade = visao === "semana" || visao === "quinzena" || visao === "mes";
  const { de, ate } = intervalo(grade ? visao : "mes", ancora);
  const cal = useCalendario(de, ate, grade);
  const blocos = useMemo(() => (cal.data ? montarBlocos(cal.data) : []), [cal.data]);
  const [trocando, setTrocando] = useState<string | null>(null);
  const bloco = busca.equipe ? blocos.find((b) => b.id === busca.equipe) : undefined;
  const celula = bloco && busca.dia ? bloco.porDia.get(busca.dia) : undefined;
  const abrir = (equipe: string, dia: string) => ir({ dia, equipe });
  const opcoes = VISOES.filter((v) => !(celular && v === "linha")).map((v) => ({ valor: v, rotulo: ROTULO_VISAO[v] }));

  return (
    <div className="flex flex-col gap-6">
      <div className="flex flex-wrap items-end justify-between gap-4">
        <div className="flex flex-col gap-1">
          <h1 className="text-3xl font-bold tracking-tight">Escala</h1>
        </div>
        <div className="flex max-w-full flex-wrap items-center gap-3">
          {grade && podeEditar && !celular && (
            <Botao variante="secundaria" tamanho="pequeno" onClick={() => setTrocando(hj >= de && hj <= ate ? hj : de)}>
              <ArrowLeftRight aria-hidden className="size-4" />
              Registrar troca
            </Botao>
          )}
          <Segmentos rotulo="Visão" valor={visao} aoMudar={(v) => ir({ visao: v, equipe: undefined })} opcoes={opcoes} />
        </div>
      </div>
      {visao === "dia" ? (
        <DiaEscala dia={ancora} aoMudar={(d) => ir({ dia: d })} />
      ) : visao === "linha" ? (
        <LinhaDoTempoEscala />
      ) : (
        <>
          {visao === "mes" ? (
            <div>
              <SeletorCompetencia competencia={ancora.slice(0, 7)} aoMudar={(c) => ir({ dia: `${c}-01` })} />
            </div>
          ) : (
            <NavegadorPeriodo
              rotulo={rotuloIntervalo(de, ate)}
              aoMover={(n) => ir({ dia: mover(visao, ancora, n) })}
              aoHoje={() => ir({ dia: hj })}
              hojeNoPeriodo={hj >= de && hj <= ate}
            />
          )}
          {!cal.data ? (
            cal.isError ? <Aviso tom="perigo">{mensagemDeErro(cal.error)}</Aviso> : <span className="esqueleto h-96 rounded-3xl" />
          ) : celular ? (
            <ListaDias cal={cal.data} blocos={blocos} aoAbrir={abrir} />
          ) : visao === "semana" ? (
            <SemanaEscala cal={cal.data} aoAbrir={abrir} />
          ) : (
            <>
              <Legenda />
              <GradeMes cal={cal.data} blocos={blocos} aoAbrir={abrir} largo={visao === "quinzena"} />
            </>
          )}
        </>
      )}
      <Dialogo
        aberto={!!celula}
        aoFechar={() => ir({ equipe: undefined })}
        titulo={bloco?.titulo ?? ""}
        descricao={celula ? `${diaSemanaCurto(celula.dia)}, ${ddmm(celula.dia)}` : undefined}
        className="md:w-xl"
      >
        {celula && cal.data && (
          <DetalhePlantao
            celula={celula}
            feriado={feriadoDo(cal.data, celula.dia)}
            podeEditar={podeEditar}
            aoTrocar={() => {
              setTrocando(celula.dia);
              ir({ equipe: undefined });
            }}
          />
        )}
      </Dialogo>
      <Dialogo aberto={!!trocando} aoFechar={() => setTrocando(null)} titulo="Registrar troca" className="md:w-xl">
        {trocando && <FormTroca pessoas={pessoasDaEscala(blocos)} diaInicial={trocando} aoFechar={() => setTrocando(null)} />}
      </Dialogo>
    </div>
  );
}

/** Os dias de `de` a `ate`, juntando os meses que o intervalo toca (uma consulta por mês, a mesma da grade do mês). */
function useCalendario(de: string, ate: string, ativo: boolean): { data: CalendarioMes | undefined; isPending: boolean; isError: boolean; error: unknown } {
  const comps = competencias(de, ate);
  const rs = useQueries({ queries: comps.map((c) => ({ ...consultaCalendario({ competencia: c }), enabled: ativo, placeholderData: (a: CalendarioMes | undefined) => a })) });
  const pronto = ativo && rs.every((r) => r.data);
  const data = useMemo(
    () => (pronto ? { competencia: comps[0]!, dias: rs.flatMap((r) => r.data!.dias).filter((d) => d.dia >= de && d.dia <= ate) } : undefined),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [pronto, de, ate, ...rs.map((r) => r.data)],
  );
  const erro = rs.find((r) => r.isError);
  return { data, isPending: ativo && !data && !erro, isError: !!erro && !data, error: erro?.error };
}

/** ‹ período › e "Hoje", para semana e quinzena. */
function NavegadorPeriodo({ rotulo, aoMover, aoHoje, hojeNoPeriodo }: { rotulo: string; aoMover: (n: 1 | -1) => void; aoHoje: () => void; hojeNoPeriodo: boolean }) {
  const botao = "grid size-9 place-items-center rounded-full text-texto-suave hover:bg-texto/8 hover:text-texto";
  return (
    <div className="flex flex-wrap items-center gap-3">
      <div role="group" aria-label="Período" className="flex items-center gap-1 rounded-full bg-superficie p-1 shadow-suave">
        <button type="button" aria-label="Período anterior" onClick={() => aoMover(-1)} className={botao}>
          <ChevronLeft aria-hidden className="size-4.5" />
        </button>
        <span aria-live="polite" className="min-w-40 text-center font-display text-lg font-semibold tabular-nums">
          {rotulo}
        </span>
        <button type="button" aria-label="Próximo período" onClick={() => aoMover(1)} className={botao}>
          <ChevronRight aria-hidden className="size-4.5" />
        </button>
      </div>
      <Botao variante="secundaria" tamanho="pequeno" disabled={hojeNoPeriodo} onClick={aoHoje}>
        Hoje
      </Botao>
    </div>
  );
}

function Legenda() {
  return (
    <ul aria-label="Legenda" className="flex flex-wrap items-center gap-x-4 gap-y-2 text-sm text-texto-suave">
      <li className="flex items-center gap-1.5">
        <span aria-hidden className="size-1.5 rounded-full bg-primaria" />
        trabalha
      </li>
      {(["falta", "atestado", "afastamento", "ferias", "suspensao", "troca"] as const).map((m) => (
        <li key={m} className="flex items-center gap-1.5">
          <Marca motivo={m} />
          {MARCA[m].nome.toLowerCase()}
        </li>
      ))}
      <li className="flex items-center gap-1.5">
        <Chip tom="bg-sucesso-fundo text-sucesso">+</Chip>
        extra
      </li>
      <li className="flex items-center gap-1.5">
        <Star aria-hidden className="size-3.5 text-aviso" />
        feriado
      </li>
      <li className="flex items-center gap-1.5">
        <Flag aria-hidden className="size-3.5 text-texto-fraco" />
        facultativo
      </li>
    </ul>
  );
}

export const Chip = ({ tom, children }: { tom: string; children: ReactNode }) => (
  <span aria-hidden className={cn("inline-grid h-5 min-w-5 place-items-center rounded-md px-1 text-xs leading-none font-semibold 2xl:h-6 2xl:min-w-6 2xl:text-sm", tom)}>
    {children}
  </span>
);
export const Marca = ({ motivo }: { motivo: MotivoSaida }) => <Chip tom={MARCA[motivo].tom}>{MARCA[motivo].letra}</Chip>;

// ---------- desktop: mês × dias ----------

function GradeMes({ cal, blocos, aoAbrir, largo = false }: { cal: CalendarioMes; blocos: Bloco[]; aoAbrir: (equipe: string, dia: string) => void; largo?: boolean }) {
  const hj = hoje();
  const colunaDia = (dia: string) =>
    cn("border-b border-texto/6 px-0.5 text-center", dia === hj && "bg-primaria-fundo", feriadoDo(cal, dia) && dia !== hj && "bg-aviso-fundo/40");
  const semPlantao = cal.dias.some((d) => d.extras_sem_plantao.length > 0);
  if (blocos.length === 0) return <Aviso tom="info">Ninguém na escala neste mês.</Aviso>;
  return (
    <div className="overflow-x-auto rounded-3xl bg-superficie shadow-suave">
      <table
        aria-label={largo ? `Escala de ${rotuloIntervalo(cal.dias[0]!.dia, cal.dias.at(-1)!.dia)}` : `Escala de ${rotuloCompetencia(cal.competencia)}`}
        className={cn("w-full table-fixed border-separate border-spacing-0 text-sm", largo ? "min-w-180" : "min-w-244")}
      >
        <thead>
          <tr className="text-xs text-texto-fraco">
            <th scope="col" className="sticky left-0 z-10 w-56 min-w-56 border-b border-texto/6 bg-superficie px-4 py-2 text-left font-semibold 2xl:w-64 2xl:min-w-64">
              Plantão e pessoas
            </th>
            {cal.dias.map(({ dia, feriados }) => (
              <th key={dia} scope="col" className={cn(colunaDia(dia), "min-w-6.5 py-2 font-normal 2xl:text-sm")}>
                <span className={cn("block font-semibold tabular-nums", dia === hj ? "text-primaria" : "text-texto-suave")}>{dia.slice(8)}</span>
                <span className="block">{diaSemanaCurto(dia).slice(0, 1).toUpperCase()}</span>
                {comEfeito(feriados)[0] && (
                  <span className="mt-0.5 flex justify-center">
                    <Star aria-hidden className="size-3 text-aviso" />
                    <span className="sr-only">feriado: {comEfeito(feriados)[0]!.nome}</span>
                  </span>
                )}
                {soFacultativos(feriados)[0] && (
                  <span className="mt-0.5 flex justify-center">
                    <Flag aria-hidden className="size-3 text-texto-fraco" />
                    <span className="sr-only">facultativo: {soFacultativos(feriados)[0]!.nome}</span>
                  </span>
                )}
              </th>
            ))}
          </tr>
        </thead>
        {blocos.map((b) => (
          <LinhasBloco key={b.id} b={b} cal={cal} colunaDia={colunaDia} aoAbrir={aoAbrir} largo={largo} />
        ))}
        {semPlantao && (
          <tbody>
            <tr>
              <th scope="row" className="sticky left-0 z-10 border-b border-texto/6 bg-superficie px-4 py-1.5 text-left text-xs font-normal text-texto-suave">
                Extras sem plantão
              </th>
              {cal.dias.map(({ dia, extras_sem_plantao: x }) => (
                <td key={dia} className={cn(colunaDia(dia), "py-1 2xl:py-1.5")}>
                  {x.length > 0 && (
                    <>
                      <Chip tom="bg-sucesso-fundo text-sucesso">+{x.length > 1 ? x.length : ""}</Chip>
                      <span className="sr-only">{x.map(nomeEntrada).join(", ")}</span>
                    </>
                  )}
                </td>
              ))}
            </tr>
          </tbody>
        )}
      </table>
    </div>
  );
}

function LinhasBloco({
  b,
  cal,
  colunaDia,
  aoAbrir,
  largo,
}: {
  largo: boolean;
  b: Bloco;
  cal: CalendarioMes;
  colunaDia: (dia: string) => string;
  aoAbrir: (equipe: string, dia: string) => void;
}) {
  const entraram = [...b.porDia.values()].some((c) => c.entradas.length > 0);
  const Icone = b.turno === "N" ? Moon : b.turno === "E" ? Briefcase : Sun;
  return (
    <tbody>
      <tr className="bg-texto/4">
        <th scope="row" className="sticky left-0 z-10 border-b border-texto/6 bg-superficie-forte px-4 py-1.5 text-left">
          <span className="flex items-center gap-2">
            <Icone aria-hidden className="size-4 shrink-0 text-texto-suave" />
            <span className="flex flex-col">
              <span className="font-semibold">{b.codigo}</span>
              {b.horas && (
                <span className="text-xs font-normal whitespace-nowrap text-texto-suave">
                  <span className="sr-only">{b.turno === "N" ? "Noturno " : "Diurno "}</span>
                  {b.horas}
                </span>
              )}
            </span>
          </span>
        </th>
        {cal.dias.map(({ dia }) => {
          const c = b.porDia.get(dia);
          return (
            <td key={dia} className={cn(colunaDia(dia), "py-1 2xl:py-1.5")}>
              {c && (
                <button
                  type="button"
                  onClick={() => aoAbrir(b.id, dia)}
                  aria-label={`${b.codigo}, ${ddmm(dia)}: ${resumoCelula(c)}`}
                  className="relative mx-auto grid h-7 w-6 place-items-center rounded-lg bg-primaria/15 text-xs font-semibold 2xl:h-9 2xl:w-9 2xl:text-sm text-primaria tabular-nums transition-colors outline-none hover:bg-primaria/25 focus-visible:ring-2 focus-visible:ring-foco"
                >
                  {c.efetivo}
                  <span aria-hidden className="absolute -top-0.5 -right-0.5 flex gap-px 2xl:-top-1 2xl:-right-1">
                    {c.grupo.some((m) => m.saida && m.saida.motivo !== "troca") && <span className="size-1.5 rounded-full bg-perigo 2xl:size-2" />}
                    {c.entradas.some((n) => n.motivo === "extra") && <span className="size-1.5 rounded-full bg-sucesso 2xl:size-2" />}
                    {c.entradas.some((n) => n.motivo === "troca") && <span className="size-1.5 rounded-full bg-info 2xl:size-2" />}
                  </span>
                </button>
              )}
            </td>
          );
        })}
      </tr>
      {b.membros.map(({ id, nome }) => (
        <tr key={id}>
          <th scope="row" className="sticky left-0 z-10 truncate border-b border-texto/6 bg-superficie px-4 py-1 text-left font-normal whitespace-nowrap 2xl:py-1.5">
            {nome}
          </th>
          {cal.dias.map(({ dia }) => {
            const m = b.porDia.get(dia)?.grupo.find((x) => x.pessoa_id === id);
            return (
              <td key={dia} className={cn(colunaDia(dia), "py-1 2xl:py-1.5")}>
                {m?.saida ? (
                  <>
                    <Marca motivo={m.saida.motivo} />
                    <span className="sr-only">{rotuloSaida(m.saida, dia)}</span>
                  </>
                ) : m ? (
                  <>
                    {largo ? (
                      <span aria-hidden className="mx-auto grid h-6 w-9 place-items-center rounded-md bg-primaria/15 text-xs font-semibold text-primaria">
                        {iniciaisDe(nome)}
                      </span>
                    ) : (
                      <span aria-hidden className="mx-auto block size-1.5 rounded-full bg-primaria 2xl:size-2" />
                    )}
                    <span className="sr-only">trabalha</span>
                  </>
                ) : null}
              </td>
            );
          })}
        </tr>
      ))}
      {entraram && (
        <tr>
          <th scope="row" className="sticky left-0 z-10 border-b border-texto/6 bg-superficie px-4 py-1 text-left text-xs font-normal text-texto-suave">
            Entraram
          </th>
          {cal.dias.map(({ dia }) => {
            const n = b.porDia.get(dia)?.entradas ?? [];
            const extras = n.filter((x) => x.motivo === "extra").length;
            const trocas = n.filter((x) => x.motivo === "troca").length;
            return (
              <td key={dia} className={cn(colunaDia(dia), "py-1 2xl:py-1.5")}>
                <span className="flex flex-col items-center gap-0.5">
                  {extras > 0 && <Chip tom="bg-sucesso-fundo text-sucesso">+{extras > 1 ? extras : ""}</Chip>}
                  {trocas > 0 && <Chip tom="bg-info-fundo text-info">T</Chip>}
                </span>
                {n.length > 0 && <span className="sr-only">{n.map((x) => `${nomeEntrada(x)} (${x.motivo})`).join(", ")}</span>}
              </td>
            );
          })}
        </tr>
      )}
    </tbody>
  );
}

// ---------- detalhe do plantão ----------

function DetalhePlantao({ celula: c, feriado, podeEditar, aoTrocar }: { celula: Celula; feriado: string | null; podeEditar: boolean; aoTrocar: () => void }) {
  const navigate = useNavigate();
  const { data: tipos = [] } = useQuery(consultaTiposOcorrencia);
  const [lancando, setLancando] = useState(false);
  const falta = tipos.find((t) => t.ativo && t.efeito === "falta");
  const ficam = c.grupo.filter((m) => !m.saida);
  const sairam = c.grupo.filter((m) => m.saida);

  if (lancando)
    return <FormSimples aoFechar={() => setLancando(false)} competencia={c.dia.slice(0, 7)} pessoaFixa={null} dataInicial={c.dia} tipoInicial={falta?.id ?? ""} />;
  return (
    <div className="flex flex-col gap-5">
      <p className="text-sm text-texto-suave">
        {resumoCelula(c)}
        {feriado && (
          <span className="ml-2 inline-flex items-center gap-1 text-aviso">
            <Star aria-hidden className="size-3.5" />
            {feriado}
          </span>
        )}
      </p>
      <Secao titulo="Trabalham">
        {ficam.map((m) => (
          <Pessoa
            key={m.pessoa_id}
            nome={m.nome}
            detalhe={[m.pessoa_id === c.lider && "líder", m.feriado_trabalhado && "feriado trabalhado"].filter(Boolean).join(" · ") || undefined}
          />
        ))}
        {c.entradas.map((n) => (
          <Pessoa
            key={n.ocorrencia_id}
            nome={nomeEntrada(n)}
            icone={n.motivo === "extra" ? <UserRoundPlus aria-hidden className="size-4 text-sucesso" /> : <ArrowLeftRight aria-hidden className="size-4 text-info" />}
            detalhe={detalheEntrada(n)}
          />
        ))}
        {ficam.length + c.entradas.length === 0 && <li className="px-2 py-1.5 text-sm text-texto-suave">Ninguém.</li>}
      </Secao>
      {sairam.length > 0 && (
        <Secao titulo="Saíram">
          {sairam.map((m) => (
            <Pessoa key={m.pessoa_id} nome={m.nome} icone={<Marca motivo={m.saida!.motivo} />} detalhe={rotuloSaida(m.saida!, c.dia)} />
          ))}
        </Secao>
      )}
      {podeEditar && (
        <div className="flex flex-wrap justify-end gap-2 border-t border-texto/6 pt-4">
          <Botao variante="fantasma" tamanho="pequeno" onClick={() => setLancando(true)}>
            <CalendarX2 aria-hidden className="size-4" />
            Lançar falta
          </Botao>
          <Botao variante="fantasma" tamanho="pequeno" onClick={() => void navigate({ to: "/ocorrencias", search: { competencia: c.dia.slice(0, 7) } } as never)}>
            <Plus aria-hidden className="size-4" />
            Lançar extra
          </Botao>
          <Botao variante="secundaria" tamanho="pequeno" onClick={aoTrocar}>
            <ArrowLeftRight aria-hidden className="size-4" />
            Registrar troca
          </Botao>
        </div>
      )}
    </div>
  );
}

function Secao({ titulo, children }: { titulo: string; children: ReactNode }) {
  return (
    <section aria-label={titulo} className="flex flex-col gap-1.5">
      <h3 className="text-xs font-semibold tracking-wide text-texto-fraco uppercase">{titulo}</h3>
      <ul className="flex flex-col">{children}</ul>
    </section>
  );
}

function Pessoa({ nome, detalhe, icone }: { nome: string; detalhe?: string | undefined; icone?: ReactNode }) {
  return (
    <li className="flex items-center gap-2 rounded-xl px-2 py-1.5">
      {icone ?? <span aria-hidden className="mx-1.5 size-1.5 rounded-full bg-primaria" />}
      <span className="font-medium">{nome}</span>
      {detalhe && <span className="text-sm text-texto-suave">{detalhe}</span>}
    </li>
  );
}

// ---------- celular: lista por dia ----------

function ListaDias({ cal, blocos, aoAbrir }: { cal: CalendarioMes; blocos: Bloco[]; aoAbrir: (equipe: string, dia: string) => void }) {
  return (
    <ol aria-label={`Escala de ${rotuloCompetencia(cal.competencia)}`} className="flex flex-col gap-3">
      {cal.dias.map(({ dia, feriados, extras_sem_plantao: soltos }) => {
        const doDia = blocos.flatMap((b) => {
          const c = b.porDia.get(dia);
          return c ? [{ b, c }] : [];
        });
        return (
          <li key={dia} className={cn("flex flex-col gap-2 rounded-3xl bg-superficie p-4 shadow-suave", dia === hoje() && "ring-2 ring-primaria/40")}>
            <span className="flex items-center gap-2 font-semibold">
              {diaSemanaCurto(dia)}, {ddmm(dia)}
              {comEfeito(feriados)[0] && (
                <span className="flex items-center gap-1 text-sm font-normal text-aviso">
                  <Star aria-hidden className="size-3.5" />
                  {comEfeito(feriados)[0]!.nome}
                </span>
              )}
              {soFacultativos(feriados)[0] && (
                <span className="flex items-center gap-1.5 text-sm font-normal text-texto-fraco">
                  {soFacultativos(feriados)[0]!.nome}
                  <span className="rounded-md bg-texto/6 px-1.5 text-xs">facultativo</span>
                </span>
              )}
            </span>
            {doDia.map(({ b, c }) => (
              <button
                key={b.id}
                type="button"
                onClick={() => aoAbrir(b.id, dia)}
                className="flex flex-col gap-1 rounded-2xl bg-texto/4 px-3 py-2.5 text-left transition-colors hover:bg-texto/8"
              >
                <span className="flex items-center justify-between gap-2">
                  <span className="font-medium">{b.titulo}</span>
                  <span className="text-sm text-texto-suave tabular-nums">{c.efetivo}</span>
                </span>
                {c.grupo
                  .filter((m) => m.saida)
                  .map((m) => (
                    <span key={m.pessoa_id} className="flex items-center gap-1.5 text-sm">
                      <Marca motivo={m.saida!.motivo} />
                      {m.nome} · {rotuloSaida(m.saida!, dia)}
                    </span>
                  ))}
                {c.entradas.map((n) => (
                  <span key={n.ocorrencia_id} className="flex items-center gap-1.5 text-sm">
                    {n.motivo === "extra" ? <Chip tom="bg-sucesso-fundo text-sucesso">+</Chip> : <Chip tom="bg-info-fundo text-info">T</Chip>}
                    {nomeEntrada(n)} · {detalheEntrada(n)}
                  </span>
                ))}
              </button>
            ))}
            {soltos.map((n) => (
              <span key={n.ocorrencia_id} className="flex items-center gap-1.5 px-3 text-sm">
                <Chip tom="bg-sucesso-fundo text-sucesso">+</Chip>
                {nomeEntrada(n)} · extra sem plantão
              </span>
            ))}
          </li>
        );
      })}
    </ol>
  );
}
