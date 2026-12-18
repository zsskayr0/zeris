// Ocorrências › vista Mês: o calendário do mês (segunda a domingo) com um chip por ocorrência, ou, no computador, a
// tabela "por pessoa" (linhas = pessoas, colunas = dias, a letra do tipo na célula). No celular, mini-calendário com
// pontos e a lista do dia escolhido embaixo. Usa a mesma lista do mês que a vista Lista; nada novo no servidor.
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { useMemo, useState } from "react";
import { consultaFeriados } from "@/api/escala";
import { consultaTiposOcorrencia } from "@/api/ficha";
import { consultaGrade, type FiltroGrade, type LinhaGrade } from "@/api/ocorrencias";
import { Aviso } from "@/componentes/ui/aviso";
import { Dialogo } from "@/componentes/ui/dialogo";
import { hoje, somarDias } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { visualDoEfeito } from "@/lib/ocorrencia-visual";
import { iniciais } from "@/lib/preferencias";
import { cn } from "@/lib/utils";
import { ddmm, diaSemanaCurto, rotuloCompetencia } from "@/telas/ocorrencias/entrada";

const SEMANA = ["seg", "ter", "qua", "qui", "sex", "sáb", "dom"];
const MAX_CHIPS = 3;

const nomeDe = (l: LinhaGrade) => l.pessoa_nome ?? l.extra?.fornecedor_nome ?? "Terceirizado";
const rotuloLinha = (l: LinhaGrade, d: string) => `${l.tipo_nome} de ${nomeDe(l)}, ${ddmm(d)}`;
/** Segunda = 0 … domingo = 6. */
const colunaDaSemana = (d: string) => (new Date(`${d}T12:00:00`).getDay() + 6) % 7;
/** A ocorrência vale no dia: dentro do período; afastamento sem volta segue até o fim. */
const cobre = (l: LinhaGrade, d: string) => l.inicio <= d && (l.fim ?? (l.efeito === "afastamento" ? "9999-12-31" : l.inicio)) >= d;

function diasDoMes(competencia: string): string[] {
  const primeiro = `${competencia}-01`;
  const dias: string[] = [];
  for (let d = primeiro; d.slice(0, 7) === competencia; d = somarDias(d, 1)) dias.push(d);
  return dias;
}

export function MesOcorrencias({
  filtro,
  visivel,
  modo,
  celular,
  aoAbrir,
}: {
  filtro: FiltroGrade;
  visivel: ((l: LinhaGrade) => boolean) | undefined;
  /** "pessoa" só vale no computador. */
  modo: "pessoa" | undefined;
  celular: boolean;
  aoAbrir: (l: LinhaGrade) => void;
}) {
  const competencia = filtro.competencia;
  const pagina = useQuery({ ...consultaGrade(filtro), placeholderData: keepPreviousData });
  const { data: feriados } = useQuery(consultaFeriados(Number(competencia.slice(0, 4))));
  const [dia, setDia] = useState<string | null>(null);
  const dias = useMemo(() => diasDoMes(competencia), [competencia]);
  const linhas = useMemo(() => (pagina.data?.itens ?? []).filter((l) => !visivel || visivel(l)), [pagina.data, visivel]);
  const porDia = useMemo(() => new Map(dias.map((d) => [d, linhas.filter((l) => cobre(l, d))])), [dias, linhas]);
  const feriadoDe = useMemo(() => new Map((feriados ?? []).map((f) => [f.data, f])), [feriados]);

  if (pagina.isPending) return <span className="esqueleto h-96 rounded-3xl" />;
  if (pagina.isError) return <Aviso tom="perigo">{mensagemDeErro(pagina.error)}</Aviso>;

  const abrir = (l: LinhaGrade) => {
    setDia(null);
    aoAbrir(l);
  };
  const comum = { dias, porDia, feriadoDe, aoAbrir: abrir };
  return (
    <div className="flex flex-col gap-4" aria-busy={pagina.isFetching || undefined}>
      <h2 className="sr-only">Ocorrências de {rotuloCompetencia(competencia)}, por mês</h2>
      {celular ? (
        <MesCelular {...comum} competencia={competencia} />
      ) : modo === "pessoa" ? (
        <MesPorPessoa {...comum} linhas={linhas} />
      ) : (
        <MesCalendario {...comum} aoDia={setDia} />
      )}
      <Dialogo aberto={!!dia} aoFechar={() => setDia(null)} titulo={dia ? `Ocorrências de ${diaSemanaCurto(dia)}, ${ddmm(dia)}` : ""} descricao={dia ? feriadoDe.get(dia)?.nome : undefined}>
        {dia && <ItensDoDia itens={porDia.get(dia) ?? []} dia={dia} aoAbrir={abrir} className="p-4" />}
      </Dialogo>
    </div>
  );
}

type Comum = {
  dias: string[];
  porDia: Map<string, LinhaGrade[]>;
  feriadoDe: Map<string, { nome: string; tipo: string }>;
  aoAbrir: (l: LinhaGrade) => void;
};

function Chip({ l, dia, aoAbrir }: { l: LinhaGrade; dia: string; aoAbrir: (l: LinhaGrade) => void }) {
  const { Icone, tom } = visualDoEfeito(l.efeito);
  return (
    <button
      type="button"
      onClick={() => aoAbrir(l)}
      aria-label={rotuloLinha(l, dia)}
      className={cn("flex h-6 min-w-0 items-center gap-1 rounded-md px-1.5 text-xs font-semibold outline-none focus-visible:ring-2 focus-visible:ring-foco", tom)}
    >
      <Icone aria-hidden className="size-3 shrink-0" />
      <span className="truncate">{iniciais(nomeDe(l))}</span>
    </button>
  );
}

function MesCalendario({ dias, porDia, feriadoDe, aoAbrir, aoDia }: Comum & { aoDia: (d: string) => void }) {
  const vazios = colunaDaSemana(dias[0]!);
  return (
    <div role="grid" aria-label="Calendário do mês" className="overflow-hidden rounded-3xl bg-superficie shadow-suave">
      <div role="row" className="grid grid-cols-7 border-b border-texto/8">
        {SEMANA.map((s) => (
          <div key={s} role="columnheader" className="px-2 py-2 text-center text-xs font-semibold tracking-wide text-texto-fraco uppercase">
            {s}
          </div>
        ))}
      </div>
      <div className="grid grid-cols-7">
        {Array.from({ length: vazios }, (_, i) => (
          <div key={`v${i}`} role="gridcell" aria-hidden className="min-h-28 border-r border-b border-texto/6 bg-texto/2" />
        ))}
        {dias.map((d) => {
          const itens = porDia.get(d) ?? [];
          const fer = feriadoDe.get(d);
          const folga = colunaDaSemana(d) >= 5;
          return (
            <div key={d} role="gridcell" className={cn("flex min-h-28 min-w-0 flex-col gap-1 border-r border-b border-texto/6 p-1.5", folga && "bg-texto/3", fer?.tipo === "feriado" && "bg-info-fundo")}>
              <div className="flex items-center justify-between gap-1">
                <button
                  type="button"
                  onClick={() => aoDia(d)}
                  aria-label={`Ocorrências de ${ddmm(d)}`}
                  className="grid size-6 place-items-center rounded-full text-xs font-semibold text-texto-suave outline-none hover:bg-texto/8 focus-visible:ring-2 focus-visible:ring-foco"
                >
                  {Number(d.slice(8))}
                </button>
                {fer && <span className={cn("truncate text-xs", fer.tipo === "feriado" ? "font-medium text-info" : "text-texto-fraco")}>{fer.nome}</span>}
              </div>
              {itens.slice(0, MAX_CHIPS).map((l) => (
                <Chip key={l.id} l={l} dia={d} aoAbrir={aoAbrir} />
              ))}
              {itens.length > MAX_CHIPS && (
                <button type="button" onClick={() => aoDia(d)} className="self-start rounded px-1 text-xs font-medium text-primaria hover:underline">
                  +{itens.length - MAX_CHIPS}
                </button>
              )}
            </div>
          );
        })}
      </div>
    </div>
  );
}

function ItensDoDia({ itens, dia, aoAbrir, className }: { itens: LinhaGrade[]; dia: string; aoAbrir: (l: LinhaGrade) => void; className?: string }) {
  if (itens.length === 0) return <p className={cn("text-texto-suave", className)}>Nenhuma ocorrência neste dia.</p>;
  return (
    <ul aria-label={`Ocorrências de ${ddmm(dia)}`} className={cn("flex flex-col gap-1", className)}>
      {itens.map((l) => {
        const { Icone, tom } = visualDoEfeito(l.efeito);
        return (
          <li key={l.id}>
            <button
              type="button"
              onClick={() => aoAbrir(l)}
              aria-label={rotuloLinha(l, dia)}
              className="flex min-h-11 w-full items-center gap-3 rounded-xl px-2 text-left outline-none hover:bg-texto/6 focus-visible:ring-2 focus-visible:ring-foco"
            >
              <span aria-hidden className={cn("grid size-8 shrink-0 place-items-center rounded-lg", tom)}>
                <Icone className="size-4" />
              </span>
              <span className="flex min-w-0 flex-col">
                <span className="truncate font-medium">{nomeDe(l)}</span>
                <span className="text-sm text-texto-suave">{l.tipo_nome}</span>
              </span>
            </button>
          </li>
        );
      })}
    </ul>
  );
}

/** Celular: mini-calendário com pontos (um por ocorrência, até três) e a lista do dia escolhido embaixo. */
function MesCelular({ dias, porDia, feriadoDe, aoAbrir, competencia }: Comum & { competencia: string }) {
  const hj = hoje();
  const [escolhido, setEscolhido] = useState<string | null>(null);
  const dia = escolhido && dias.includes(escolhido) ? escolhido : dias.includes(hj) ? hj : dias[0]!;
  const vazios = colunaDaSemana(dias[0]!);
  return (
    <div className="flex flex-col gap-3">
      <div role="group" aria-label={`Calendário de ${rotuloCompetencia(competencia)}`} className="rounded-3xl bg-superficie p-2 shadow-suave">
        <div className="grid grid-cols-7">
          {SEMANA.map((s) => (
            <span key={s} className="py-1 text-center text-xs font-semibold text-texto-fraco uppercase">
              {s[0]}
            </span>
          ))}
          {Array.from({ length: vazios }, (_, i) => (
            <span key={`v${i}`} aria-hidden />
          ))}
          {dias.map((d) => {
            const itens = porDia.get(d) ?? [];
            const fer = feriadoDe.get(d);
            return (
              <button
                key={d}
                type="button"
                aria-label={`${diaSemanaCurto(d)}, ${ddmm(d)}${itens.length ? `, ${itens.length} ${itens.length === 1 ? "ocorrência" : "ocorrências"}` : ""}${fer ? `, ${fer.nome}` : ""}`}
                aria-pressed={d === dia}
                onClick={() => setEscolhido(d)}
                className={cn(
                  "flex h-12 flex-col items-center justify-center gap-0.5 rounded-xl text-sm outline-none focus-visible:ring-2 focus-visible:ring-foco",
                  d === dia ? "bg-primaria-fundo font-semibold text-primaria" : colunaDaSemana(d) >= 5 ? "text-texto-fraco" : "text-texto",
                  fer?.tipo === "feriado" && d !== dia && "bg-info-fundo",
                )}
              >
                {Number(d.slice(8))}
                <span aria-hidden className="flex h-1.5 gap-0.5">
                  {itens.slice(0, 3).map((l) => (
                    <span key={l.id} className={cn("size-1.5 rounded-full", visualDoEfeito(l.efeito).tom.split(" ")[1]?.replace("text-", "bg-"))} />
                  ))}
                </span>
              </button>
            );
          })}
        </div>
      </div>
      <h3 className="px-1 text-sm font-semibold text-texto-suave">
        {diaSemanaCurto(dia)}, {ddmm(dia)}
        {feriadoDe.get(dia) && ` · ${feriadoDe.get(dia)!.nome}`}
      </h3>
      <div className="rounded-3xl bg-superficie p-2 shadow-suave">
        <ItensDoDia itens={porDia.get(dia) ?? []} dia={dia} aoAbrir={aoAbrir} />
      </div>
    </div>
  );
}

/** Computador: uma linha por pessoa, uma coluna por dia, a letra do tipo na célula (bom para bater o fechamento). */
function MesPorPessoa({ dias, porDia, feriadoDe, aoAbrir, linhas }: Comum & { linhas: LinhaGrade[] }) {
  const { data: tipos } = useQuery(consultaTiposOcorrencia);
  const letra = (l: LinhaGrade) => tipos?.find((t) => t.id === l.tipo_id)?.atalho ?? l.tipo_nome[0]!.toUpperCase();
  const pessoas = useMemo(() => {
    const m = new Map<string, { chave: string; nome: string }>();
    for (const l of linhas) m.set(l.pessoa_id ?? `x:${nomeDe(l)}`, { chave: l.pessoa_id ?? `x:${nomeDe(l)}`, nome: nomeDe(l) });
    return [...m.values()].sort((a, b) => a.nome.localeCompare(b.nome, "pt-BR"));
  }, [linhas]);
  const legenda = useMemo(() => {
    const m = new Map<string, string>();
    for (const l of linhas) m.set(letra(l), l.tipo_nome);
    return [...m].sort(([a], [b]) => a.localeCompare(b, "pt-BR"));
    // biome-ignore lint/correctness/useExhaustiveDependencies: `letra` só depende de `tipos`
  }, [linhas, tipos]);
  if (pessoas.length === 0) return <p className="px-1 text-texto-suave">Nenhuma ocorrência neste mês.</p>;
  const chaveDe = (l: LinhaGrade) => l.pessoa_id ?? `x:${nomeDe(l)}`;
  return (
    <div className="flex flex-col gap-3">
      <div className="overflow-x-auto rounded-3xl bg-superficie shadow-suave">
        <table aria-label="Ocorrências por pessoa" className="border-collapse text-sm">
          <thead>
            <tr>
              <th scope="col" className="sticky left-0 z-10 w-48 min-w-48 bg-superficie px-3 py-2 text-left font-semibold text-texto-suave">
                Pessoa
              </th>
              {dias.map((d) => (
                <th key={d} scope="col" className={cn("min-w-8 px-0.5 py-1 text-center text-xs font-semibold text-texto-fraco", colunaDaSemana(d) >= 5 && "bg-texto/3", feriadoDe.get(d)?.tipo === "feriado" && "bg-info-fundo")}>
                  <span className="block">{Number(d.slice(8))}</span>
                  <span className="block font-normal">{SEMANA[colunaDaSemana(d)]![0]}</span>
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {pessoas.map((p) => (
              <tr key={p.chave} className="border-t border-texto/6">
                <th scope="row" className="sticky left-0 z-10 max-w-48 truncate bg-superficie px-3 py-1 text-left font-medium">
                  {p.nome}
                </th>
                {dias.map((d) => {
                  const itens = (porDia.get(d) ?? []).filter((l) => chaveDe(l) === p.chave);
                  const l = itens[0];
                  return (
                    <td key={d} className={cn("p-0.5 text-center", colunaDaSemana(d) >= 5 && "bg-texto/3", feriadoDe.get(d)?.tipo === "feriado" && "bg-info-fundo")}>
                      {l && (
                        <button
                          type="button"
                          onClick={() => aoAbrir(l)}
                          aria-label={itens.length > 1 ? `${itens.length} ocorrências de ${p.nome}, ${ddmm(d)}` : rotuloLinha(l, d)}
                          className={cn("h-7 min-w-7 rounded-md px-1 text-xs font-bold outline-none focus-visible:ring-2 focus-visible:ring-foco", visualDoEfeito(l.efeito).tom)}
                        >
                          {letra(l)}
                          {itens.length > 1 && "+"}
                        </button>
                      )}
                    </td>
                  );
                })}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <dl aria-label="Legenda" className="flex flex-wrap gap-x-4 gap-y-1 px-1 text-sm text-texto-suave">
        {legenda.map(([sigla, nome]) => (
          <div key={sigla} className="flex gap-1.5">
            <dt className="font-bold text-texto">{sigla}</dt>
            <dd>{nome}</dd>
          </div>
        ))}
      </dl>
    </div>
  );
}
