// Calendário da escala (F2, fatia 2; ZERIS-FRONTEND §5.1): o mês × dias, uma linha por equipe com os membros, e as
// exceções por cima da escala-base (falta, atestado, afastamento, férias, extra, troca e feriado). Clicar no plantão abre
// o detalhe, com "Lançar falta", "Lançar extra" e "Registrar troca". Quem trabalha é regra do servidor: a tela só mostra.
// No celular, vira uma lista por dia.
import { useQuery } from "@tanstack/react-query";
import { useNavigate, useSearch } from "@tanstack/react-router";
import { ArrowLeftRight, CalendarX2, Moon, Plus, Star, Sun, TriangleAlert, UserRoundPlus } from "lucide-react";
import { type ReactNode, useMemo, useState } from "react";
import {
  type CalendarioEscala,
  consultaCalendario,
  type EquipeCalendario,
  type EquipeRef,
  type MotivoSaida,
  type PessoaCalendario,
  type PlantaoCalendario,
} from "@/api/calendario";
import { consultaEu } from "@/api/consultas";
import { consultaTiposOcorrencia } from "@/api/ficha";
import { Aviso } from "@/componentes/ui/aviso";
import { Botao } from "@/componentes/ui/botao";
import { Dialogo } from "@/componentes/ui/dialogo";
import { hoje } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { cn } from "@/lib/utils";
import { FormTroca } from "@/telas/escala/Troca";
import { FormSimples, useCelular } from "@/telas/ocorrencias/Celular";
import { SeletorCompetencia } from "@/telas/ocorrencias/Competencia";
import { ddmm, diaSemanaCurto, rotuloCompetencia } from "@/telas/ocorrencias/entrada";

export type BuscaEscala = { mes?: string | undefined; dia?: string | undefined; equipe?: string | undefined };

/** Letra e tom de cada motivo de saída (a legenda explica; o texto inteiro vai para o leitor de tela e o detalhe). */
const MARCA: Record<MotivoSaida, { letra: string; nome: string; tom: string }> = {
  falta: { letra: "F", nome: "Falta", tom: "bg-perigo-fundo text-perigo" },
  atestado: { letra: "A", nome: "Atestado", tom: "bg-aviso-fundo text-aviso" },
  afastamento: { letra: "Af", nome: "Afastamento", tom: "bg-aviso-fundo text-aviso" },
  ferias: { letra: "Fé", nome: "Férias", tom: "bg-info-fundo text-info" },
  troca: { letra: "T", nome: "Troca", tom: "bg-info-fundo text-info" },
  ausencia: { letra: "Au", nome: "Ausência", tom: "bg-aviso-fundo text-aviso" },
};

export const rotuloTurno = (e: EquipeRef) => `${e.turno === "N" ? "Noturno" : "Diurno"} ${e.hora_inicio}–${e.hora_fim}`;
const presentes = (p: PlantaoCalendario) => p.escalados.length - p.saidas.length + p.entradas.length;
const plural = (n: number, um: string, muitos: string) => `${n} ${n === 1 ? um : muitos}`;

export function resumoPlantao(p: PlantaoCalendario): string {
  const extras = p.entradas.filter((e) => e.motivo === "extra").length;
  const trocas = p.entradas.filter((e) => e.motivo === "troca").length;
  const ausencias = p.saidas.filter((s) => s.motivo !== "troca").length;
  return [
    plural(presentes(p), "pessoa", "pessoas"),
    ausencias > 0 && plural(ausencias, "ausência", "ausências"),
    extras > 0 && plural(extras, "extra", "extras"),
    trocas > 0 && plural(trocas, "troca", "trocas"),
  ]
    .filter(Boolean)
    .join(", ");
}

export function TelaEscala() {
  const busca = useSearch({ strict: false }) as BuscaEscala;
  const navigate = useNavigate();
  const mes = busca.mes ?? hoje().slice(0, 7);
  const ir = (b: BuscaEscala) => void navigate({ to: "/escala", search: b } as never);
  const { data: eu } = useQuery(consultaEu);
  const podeEditar = !!eu?.capacidades.editar_dados;
  const celular = useCelular();
  const cal = useQuery({ ...consultaCalendario({ mes }), placeholderData: (anterior) => anterior });
  const [trocando, setTrocando] = useState<string | null>(null);
  const aberto = busca.dia && busca.equipe ? acharPlantao(cal.data, busca.equipe, busca.dia) : null;

  return (
    <div className="flex flex-col gap-6">
      <div className="flex flex-wrap items-end justify-between gap-4">
        <div className="flex flex-col gap-1">
          <h1 className="text-3xl font-bold tracking-tight">Escala</h1>
          <p className="max-w-2xl text-texto-suave">Quem trabalha em cada plantão do mês, com faltas, atestados, extras e trocas por cima da escala.</p>
        </div>
        <div className="flex items-center gap-3">
          {podeEditar && !celular && (
            <Botao variante="secundaria" tamanho="pequeno" onClick={() => setTrocando(`${mes}-01` <= hoje() && hoje().startsWith(mes) ? hoje() : `${mes}-01`)}>
              <ArrowLeftRight aria-hidden className="size-4" />
              Registrar troca
            </Botao>
          )}
          <SeletorCompetencia competencia={mes} aoMudar={(c) => ir({ mes: c === hoje().slice(0, 7) ? undefined : c })} />
        </div>
      </div>
      {cal.isPending ? (
        <span className="esqueleto h-96 rounded-3xl" />
      ) : cal.isError ? (
        <Aviso tom="perigo">{mensagemDeErro(cal.error)}</Aviso>
      ) : celular ? (
        <ListaDias cal={cal.data} aoAbrir={(equipe, dia) => ir({ mes: busca.mes, dia, equipe })} />
      ) : (
        <>
          <Legenda />
          <GradeMes cal={cal.data} aoAbrir={(equipe, dia) => ir({ mes: busca.mes, dia, equipe })} />
        </>
      )}
      <Dialogo
        aberto={!!aberto}
        aoFechar={() => ir({ mes: busca.mes })}
        titulo={aberto ? `${aberto.equipe.equipe.codigo} · ${rotuloTurno(aberto.equipe.equipe)}` : ""}
        descricao={aberto ? `${diaSemanaCurto(aberto.plantao.dia)}, ${ddmm(aberto.plantao.dia)}` : undefined}
        className="md:w-xl"
      >
        {aberto && cal.data && (
          <DetalhePlantao
            cal={cal.data}
            equipe={aberto.equipe}
            plantao={aberto.plantao}
            podeEditar={podeEditar}
            aoTrocar={() => {
              setTrocando(aberto.plantao.dia);
              ir({ mes: busca.mes });
            }}
          />
        )}
      </Dialogo>
      <Dialogo aberto={!!trocando} aoFechar={() => setTrocando(null)} titulo="Registrar troca" className="md:w-xl">
        {trocando && cal.data && <FormTroca pessoas={cal.data.pessoas.filter((p) => !p.externo)} diaInicial={trocando} aoFechar={() => setTrocando(null)} />}
      </Dialogo>
    </div>
  );
}

function acharPlantao(cal: CalendarioEscala | undefined, equipeId: string, dia: string) {
  const equipe = cal?.equipes.find((e) => e.equipe.id === equipeId);
  const plantao = equipe?.plantoes.find((p) => p.dia === dia);
  return equipe && plantao ? { equipe, plantao } : null;
}

function Legenda() {
  return (
    <ul aria-label="Legenda" className="flex flex-wrap items-center gap-x-4 gap-y-2 text-sm text-texto-suave">
      <li className="flex items-center gap-1.5">
        <span aria-hidden className="size-1.5 rounded-full bg-primaria" />
        trabalha
      </li>
      {(["falta", "atestado", "afastamento", "ferias", "troca"] as const).map((m) => (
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
    </ul>
  );
}

const Chip = ({ tom, children }: { tom: string; children: ReactNode }) => (
  <span aria-hidden className={cn("inline-grid h-5 min-w-5 place-items-center rounded-md px-1 text-xs leading-none font-semibold", tom)}>
    {children}
  </span>
);
const Marca = ({ motivo }: { motivo: MotivoSaida }) => <Chip tom={MARCA[motivo].tom}>{MARCA[motivo].letra}</Chip>;

// ---------- desktop: mês × dias ----------

function GradeMes({ cal, aoAbrir }: { cal: CalendarioEscala; aoAbrir: (equipe: string, dia: string) => void }) {
  const hj = hoje();
  const pessoas = useMemo(() => new Map(cal.pessoas.map((p) => [p.pessoa_id, p])), [cal.pessoas]);
  const colunaDia = (dia: string, feriado: string | null) =>
    cn("border-b border-texto/6 px-0.5 text-center", dia === hj && "bg-primaria-fundo", feriado && dia !== hj && "bg-aviso-fundo/40");
  if (cal.equipes.length === 0) return <Aviso tom="info">Nenhuma equipe com plantão neste mês.</Aviso>;
  return (
    <div className="overflow-x-auto rounded-3xl bg-superficie shadow-suave">
      <table aria-label={`Escala de ${rotuloCompetencia(cal.mes)}`} className="w-full border-separate border-spacing-0 text-sm">
        <thead>
          <tr className="text-xs text-texto-fraco">
            <th scope="col" className="sticky left-0 z-10 w-44 border-b border-texto/6 bg-superficie px-4 py-2 text-left font-semibold">
              Equipe e pessoas
            </th>
            {cal.dias.map(({ dia, feriado }) => (
              <th key={dia} scope="col" className={cn(colunaDia(dia, feriado), "min-w-6.5 py-2 font-normal")}>
                <span className={cn("block font-semibold tabular-nums", dia === hj ? "text-primaria" : "text-texto-suave")}>{dia.slice(8)}</span>
                <span className="block">{diaSemanaCurto(dia).slice(0, 1).toUpperCase()}</span>
                {feriado && (
                  <span className="mt-0.5 flex justify-center">
                    <Star aria-hidden className="size-3 text-aviso" />
                    <span className="sr-only">feriado: {feriado}</span>
                  </span>
                )}
              </th>
            ))}
          </tr>
        </thead>
        {cal.equipes.map((e) => (
          <LinhasEquipe key={e.equipe.id} e={e} cal={cal} pessoas={pessoas} colunaDia={colunaDia} aoAbrir={aoAbrir} />
        ))}
      </table>
    </div>
  );
}

function LinhasEquipe({
  e,
  cal,
  pessoas,
  colunaDia,
  aoAbrir,
}: {
  e: EquipeCalendario;
  cal: CalendarioEscala;
  pessoas: Map<string, PessoaCalendario>;
  colunaDia: (dia: string, feriado: string | null) => string;
  aoAbrir: (equipe: string, dia: string) => void;
}) {
  const porDia = new Map(e.plantoes.map((p) => [p.dia, p]));
  const deFora = e.plantoes.some((p) => p.entradas.length > 0);
  const nome = (id: string | null) => (id ? (pessoas.get(id)?.nome ?? "?") : "Terceirizado");
  const Icone = e.equipe.turno === "N" ? Moon : Sun;
  return (
    <tbody>
      <tr className="bg-texto/4">
        <th scope="row" className="sticky left-0 z-10 border-b border-texto/6 bg-superficie-forte px-4 py-1.5 text-left">
          <span className="flex items-center gap-2">
            <Icone aria-hidden className="size-4 shrink-0 text-texto-suave" />
            <span className="flex flex-col">
              <span className="font-semibold">{e.equipe.codigo}</span>
              <span className="text-xs font-normal whitespace-nowrap text-texto-suave">
                <span className="sr-only">{e.equipe.turno === "N" ? "Noturno " : "Diurno "}</span>
                {e.equipe.hora_inicio}–{e.equipe.hora_fim}
              </span>
            </span>
          </span>
        </th>
        {cal.dias.map(({ dia, feriado }) => {
          const p = porDia.get(dia);
          return (
            <td key={dia} className={cn(colunaDia(dia, feriado), "py-1")}>
              {p && (
                <button
                  type="button"
                  onClick={() => aoAbrir(e.equipe.id, dia)}
                  aria-label={`${e.equipe.codigo}, ${ddmm(dia)}: ${resumoPlantao(p)}`}
                  className="relative mx-auto grid h-7 w-6 place-items-center rounded-lg bg-primaria/15 text-xs font-semibold text-primaria tabular-nums transition-colors outline-none hover:bg-primaria/25 focus-visible:ring-2 focus-visible:ring-foco"
                >
                  {presentes(p)}
                  <span aria-hidden className="absolute -top-0.5 -right-0.5 flex gap-px">
                    {p.saidas.some((s) => s.motivo !== "troca") && <span className="size-1.5 rounded-full bg-perigo" />}
                    {p.entradas.some((n) => n.motivo === "extra") && <span className="size-1.5 rounded-full bg-sucesso" />}
                    {p.entradas.some((n) => n.motivo === "troca") && <span className="size-1.5 rounded-full bg-info" />}
                  </span>
                </button>
              )}
            </td>
          );
        })}
      </tr>
      {e.membros.map((id) => (
        <tr key={id}>
          <th scope="row" className="sticky left-0 z-10 max-w-44 truncate border-b border-texto/6 bg-superficie px-4 py-1 text-left font-normal">
            {nome(id)}
          </th>
          {cal.dias.map(({ dia, feriado }) => {
            const p = porDia.get(dia);
            const saida = p?.saidas.find((s) => s.pessoa_id === id);
            const escalado = !!p?.escalados.includes(id);
            return (
              <td key={dia} className={cn(colunaDia(dia, feriado), "py-1")}>
                {saida ? (
                  <>
                    <Marca motivo={saida.motivo} />
                    <span className="sr-only">{saida.rotulo}</span>
                  </>
                ) : escalado ? (
                  <>
                    <span aria-hidden className="mx-auto block size-1.5 rounded-full bg-primaria" />
                    <span className="sr-only">trabalha</span>
                  </>
                ) : null}
              </td>
            );
          })}
        </tr>
      ))}
      {deFora && (
        <tr>
          <th scope="row" className="sticky left-0 z-10 border-b border-texto/6 bg-superficie px-4 py-1 text-left text-xs font-normal text-texto-suave">
            Entraram
          </th>
          {cal.dias.map(({ dia, feriado }) => {
            const p = porDia.get(dia);
            const extras = p?.entradas.filter((n) => n.motivo === "extra") ?? [];
            const trocas = p?.entradas.filter((n) => n.motivo === "troca") ?? [];
            return (
              <td key={dia} className={cn(colunaDia(dia, feriado), "py-1")}>
                <span className="flex flex-col items-center gap-0.5">
                  {extras.length > 0 && <Chip tom="bg-sucesso-fundo text-sucesso">+{extras.length > 1 ? extras.length : ""}</Chip>}
                  {trocas.length > 0 && <Chip tom="bg-info-fundo text-info">T</Chip>}
                </span>
                {(extras.length > 0 || trocas.length > 0) && (
                  <span className="sr-only">{[...extras, ...trocas].map((n) => `${n.nome} (${n.motivo})`).join(", ")}</span>
                )}
              </td>
            );
          })}
        </tr>
      )}
    </tbody>
  );
}

// ---------- detalhe do plantão ----------

function DetalhePlantao({
  cal,
  equipe,
  plantao: p,
  podeEditar,
  aoTrocar,
}: {
  cal: CalendarioEscala;
  equipe: EquipeCalendario;
  plantao: PlantaoCalendario;
  podeEditar: boolean;
  aoTrocar: () => void;
}) {
  const navigate = useNavigate();
  const { data: tipos = [] } = useQuery(consultaTiposOcorrencia);
  const [lancando, setLancando] = useState(false);
  const pessoa = (id: string | null) => (id ? cal.pessoas.find((x) => x.pessoa_id === id) : undefined);
  const nome = (id: string | null) => pessoa(id)?.nome ?? (id ? "?" : "Terceirizado");
  const feriado = cal.dias.find((d) => d.dia === p.dia)?.feriado;
  const falta = tipos.find((t) => t.ativo && t.efeito === "falta");
  const presentesIds = p.escalados.filter((id) => !p.saidas.some((s) => s.pessoa_id === id));

  if (lancando)
    return (
      <FormSimples
        aoFechar={() => setLancando(false)}
        competencia={p.dia.slice(0, 7)}
        pessoaFixa={null}
        dataInicial={p.dia}
        tipoInicial={falta?.id ?? ""}
      />
    );
  return (
    <div className="flex flex-col gap-5">
      <p className="text-sm text-texto-suave">
        {resumoPlantao(p)}
        {feriado && (
          <span className="ml-2 inline-flex items-center gap-1 text-aviso">
            <Star aria-hidden className="size-3.5" />
            {feriado}
          </span>
        )}
      </p>
      <Secao titulo="Trabalham">
        {presentesIds.map((id) => (
          <Pessoa key={id} nome={nome(id)} detalhe={id === p.lider ? "líder" : undefined} />
        ))}
        {p.entradas.map((n) => (
          <Pessoa
            key={`${n.pessoa_id}-${n.ocorrencia_id}`}
            nome={n.nome}
            icone={n.motivo === "extra" ? <UserRoundPlus aria-hidden className="size-4 text-sucesso" /> : <ArrowLeftRight aria-hidden className="size-4 text-info" />}
            detalhe={[
              n.motivo === "extra" ? "extra" : "troca",
              n.externo && "externa",
              n.cobre && `${n.motivo === "extra" ? "cobrindo" : "no lugar de"} ${nome(n.cobre)}`,
            ]
              .filter(Boolean)
              .join(" · ")}
          />
        ))}
      </Secao>
      {p.saidas.length > 0 && (
        <Secao titulo="Saíram">
          {p.saidas.map((s) => (
            <Pessoa key={`${s.pessoa_id}-${s.ocorrencia_id}`} nome={nome(s.pessoa_id)} icone={<Marca motivo={s.motivo} />} detalhe={s.rotulo} />
          ))}
        </Secao>
      )}
      {p.avisos.map((a) => (
        <Aviso key={a} tom="aviso">
          <span className="flex items-start gap-2">
            <TriangleAlert aria-hidden className="mt-0.5 size-4 shrink-0" />
            {a}
          </span>
        </Aviso>
      ))}
      {podeEditar && (
        <div className="flex flex-wrap justify-end gap-2 border-t border-texto/6 pt-4">
          <Botao variante="fantasma" tamanho="pequeno" onClick={() => setLancando(true)}>
            <CalendarX2 aria-hidden className="size-4" />
            Lançar falta
          </Botao>
          <Botao variante="fantasma" tamanho="pequeno" onClick={() => void navigate({ to: "/ocorrencias", search: { competencia: p.dia.slice(0, 7) } } as never)}>
            <Plus aria-hidden className="size-4" />
            Lançar extra
          </Botao>
          <Botao variante="secundaria" tamanho="pequeno" onClick={aoTrocar}>
            <ArrowLeftRight aria-hidden className="size-4" />
            Registrar troca
          </Botao>
        </div>
      )}
      <span className="sr-only">{equipe.equipe.codigo}</span>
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

function ListaDias({ cal, aoAbrir }: { cal: CalendarioEscala; aoAbrir: (equipe: string, dia: string) => void }) {
  const nome = (id: string | null) => (id ? (cal.pessoas.find((p) => p.pessoa_id === id)?.nome ?? "?") : "Terceirizado");
  return (
    <ol aria-label={`Escala de ${rotuloCompetencia(cal.mes)}`} className="flex flex-col gap-3">
      {cal.dias.map(({ dia, feriado }) => {
        const plantoes = cal.equipes.flatMap((e) => e.plantoes.filter((p) => p.dia === dia).map((p) => ({ e, p })));
        return (
          <li key={dia} className={cn("flex flex-col gap-2 rounded-3xl bg-superficie p-4 shadow-suave", dia === hoje() && "ring-2 ring-primaria/40")}>
            <span className="flex items-center gap-2 font-semibold">
              {diaSemanaCurto(dia)}, {ddmm(dia)}
              {feriado && (
                <span className="flex items-center gap-1 text-sm font-normal text-aviso">
                  <Star aria-hidden className="size-3.5" />
                  {feriado}
                </span>
              )}
            </span>
            {plantoes.map(({ e, p }) => (
              <button
                key={e.equipe.id}
                type="button"
                onClick={() => aoAbrir(e.equipe.id, dia)}
                className="flex flex-col gap-1 rounded-2xl bg-texto/4 px-3 py-2.5 text-left transition-colors hover:bg-texto/8"
              >
                <span className="flex items-center justify-between gap-2">
                  <span className="font-medium">
                    {e.equipe.codigo} · {rotuloTurno(e.equipe)}
                  </span>
                  <span className="text-sm text-texto-suave tabular-nums">{presentes(p)}</span>
                </span>
                {p.saidas.map((s) => (
                  <span key={`${s.pessoa_id}-${s.ocorrencia_id}`} className="flex items-center gap-1.5 text-sm">
                    <Marca motivo={s.motivo} />
                    {nome(s.pessoa_id)} · {s.rotulo}
                  </span>
                ))}
                {p.entradas.map((n) => (
                  <span key={`${n.pessoa_id}-${n.ocorrencia_id}`} className="flex items-center gap-1.5 text-sm">
                    {n.motivo === "extra" ? <Chip tom="bg-sucesso-fundo text-sucesso">+</Chip> : <Chip tom="bg-info-fundo text-info">T</Chip>}
                    {n.nome} · {n.motivo === "extra" ? "extra" : "troca"}
                    {n.cobre && `, ${n.motivo === "extra" ? "cobrindo" : "no lugar de"} ${nome(n.cobre)}`}
                  </span>
                ))}
              </button>
            ))}
          </li>
        );
      })}
    </ol>
  );
}
