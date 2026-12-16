// Ocorrências do mês em lista (no lugar da tabela): cada item mostra o ícone do tipo e a data ou o período à esquerda,
// a pessoa e o que aconteceu no centro, o impacto e o anexo à direita. Agrupa por dia; o que começou antes do mês e
// continua nele vai para "Em andamento", recolhido. Clicar abre o popup de edição. Sem valores de VA/VT/folha.
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { ArrowLeftRight, ChevronRight, Link2, Paperclip } from "lucide-react";
import { useMemo, useState } from "react";
import { consultaGrade, type FiltroGrade, type LinhaGrade } from "@/api/ocorrencias";
import { Avatar } from "@/componentes/Avatar";
import { Perdao } from "@/componentes/concessoes/Perdao";
import { Aviso } from "@/componentes/ui/aviso";
import { formatarDataCurta } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { IconeDoTipo } from "@/lib/ocorrencia-visual";
import { cn } from "@/lib/utils";
import { ddmm, diaSemanaCurto, rotuloCompetencia, textoImpacto } from "@/telas/ocorrencias/entrada";
import { editavelNoPopup } from "@/telas/ocorrencias/Popup";
import { Impacto, rotuloExtra, SeloLegado } from "@/telas/ocorrencias/Grade";

/** "03/12" no ano da competência; "15/07/25" em outro ano. */
export function dataNaLista(d: string, competencia: string): string {
  return d.slice(0, 4) === competencia.slice(0, 4) ? ddmm(d) : formatarDataCurta(d);
}

/** "03/12", "03/12 → 05/12" ou "15/07/25 → sem volta". */
export function periodoNaLista(l: LinhaGrade, competencia: string): string {
  const ini = dataNaLista(l.inicio, competencia);
  if (!l.fim) return l.efeito === "afastamento" ? `${ini} → sem volta` : ini;
  return l.fim === l.inicio ? ini : `${ini} → ${dataNaLista(l.fim, competencia)}`;
}

/** Quantos dias ou plantões o servidor contou; "sem volta" no afastamento aberto. */
export function quantidadeNaLista(l: LinhaGrade): string {
  const n = l.impacto.dias.length;
  if (n === 0) return !l.fim && l.efeito === "afastamento" ? "sem volta" : l.impacto.sem_escala ? "sem escala" : "";
  const plantao = l.impacto.dias.every((d) => d.tipo === "plantao");
  return `${n} ${plantao ? (n === 1 ? "plantão" : "plantões") : n === 1 ? "dia" : "dias"}`;
}

export function ListaOcorrencias({ filtro, podeEditar, aoAbrir }: { filtro: FiltroGrade; podeEditar: boolean; aoAbrir: (l: LinhaGrade) => void }) {
  const pagina = useQuery({ ...consultaGrade(filtro), placeholderData: keepPreviousData });
  const [andamento, setAndamento] = useState(false);
  const competencia = filtro.competencia;
  const itens = pagina.data?.itens ?? [];
  const { antes, dias } = useMemo(() => {
    const comeco = `${competencia}-01`;
    const antes = itens.filter((l) => l.inicio < comeco);
    const porDia = new Map<string, LinhaGrade[]>();
    for (const l of itens.filter((x) => x.inicio >= comeco)) porDia.set(l.inicio, [...(porDia.get(l.inicio) ?? []), l]);
    return { antes, dias: [...porDia].sort(([a], [b]) => a.localeCompare(b)) };
  }, [itens, competencia]);

  if (pagina.isPending) return <span className="esqueleto h-64 rounded-3xl" />;
  if (pagina.isError) return <Aviso tom="perigo">{mensagemDeErro(pagina.error)}</Aviso>;

  const item = (l: LinhaGrade) => <Item key={l.id} l={l} competencia={competencia} editavel={podeEditar && editavelNoPopup(l)} aoAbrir={aoAbrir} />;
  return (
    <div className="flex flex-col gap-4" aria-busy={pagina.isFetching || undefined}>
      {antes.length > 0 && (
        <section aria-label="Em andamento" className="rounded-3xl bg-superficie shadow-suave">
          <button
            type="button"
            aria-expanded={andamento}
            onClick={() => setAndamento((a) => !a)}
            className="flex w-full items-center gap-2 rounded-3xl px-5 py-3 text-left font-medium outline-none focus-visible:ring-2 focus-visible:ring-foco"
          >
            <ChevronRight aria-hidden className={cn("size-4 text-texto-suave transition-transform", andamento && "rotate-90")} />
            {antes.length} em andamento
            <span className="text-sm font-normal text-texto-suave">começaram antes de {rotuloCompetencia(competencia)}</span>
          </button>
          {andamento && <ul aria-label="Ocorrências em andamento" className="flex flex-col px-2 pb-2">{antes.map(item)}</ul>}
        </section>
      )}
      {dias.length === 0 && antes.length === 0 && <p className="px-1 text-texto-suave">Nenhuma ocorrência em {rotuloCompetencia(competencia)}.</p>}
      {dias.map(([dia, ls]) => (
        <section key={dia} aria-label={`${diaSemanaCurto(dia)}, ${ddmm(dia)}`} className="rounded-3xl bg-superficie p-2 shadow-suave">
          <h3 className="flex items-baseline gap-2 px-3 pt-2 pb-1 text-sm font-semibold text-texto-suave">
            <span className="tabular-nums">{diaSemanaCurto(dia)}, {ddmm(dia)}</span>
            <span className="font-normal text-texto-fraco">{ls.length}</span>
          </h3>
          <ul aria-label={`Ocorrências de ${ddmm(dia)}`} className="flex flex-col">{ls.map(item)}</ul>
        </section>
      ))}
    </div>
  );
}

function Item({ l, competencia, editavel, aoAbrir }: { l: LinhaGrade; competencia: string; editavel: boolean; aoAbrir: (l: LinhaGrade) => void }) {
  const nome = l.pessoa_nome ?? l.extra?.fornecedor_nome ?? "—";
  const extra = rotuloExtra(l);
  const qtd = quantidadeNaLista(l);
  const corpo = (
    <>
      <span className="flex w-52 shrink-0 items-center gap-3 max-sm:w-auto">
        <IconeDoTipo efeito={l.efeito} />
        <span className="flex min-w-0 flex-col leading-tight">
          <span className="text-sm font-medium whitespace-nowrap tabular-nums">{periodoNaLista(l, competencia)}</span>
          <span className="text-xs whitespace-nowrap text-texto-fraco">
            {diaSemanaCurto(l.inicio)}
            {qtd && ` · ${qtd}`}
          </span>
        </span>
      </span>
      <span className="flex min-w-0 flex-1 items-center gap-3">
        {l.pessoa_id ? <Avatar nome={nome} login={l.pessoa_id} matiz={null} simbolo={null} className="size-9 text-xs" /> : <span aria-hidden className="size-9 shrink-0" />}
        <span className="flex min-w-0 flex-col">
          <span className="flex items-center gap-2">
            <span className="truncate font-medium">{nome}</span>
            {l.matricula != null && <span className="font-mono text-xs text-texto-fraco">#{l.matricula}</span>}
            {l.equipe_codigo && <span className="rounded-md bg-texto/6 px-1.5 text-xs text-texto-suave">{l.equipe_codigo}</span>}
          </span>
          <span className="flex flex-wrap items-center gap-x-2 text-sm text-texto-suave">
            <span>{l.tipo_nome}</span>
            {l.minutos != null && <span>{l.minutos} min</span>}
            {extra && <span className="text-texto-fraco">{extra}</span>}
            {l.observacao && <span className="max-w-64 truncate text-texto-fraco">“{l.observacao}”</span>}
            {l.cobre && (
              <span className="flex items-center gap-1">
                <Link2 aria-hidden className="size-3.5" />
                cobre {l.cobre.tipo_nome} {ddmm(l.cobre.inicio)}
              </span>
            )}
            {l.troca && (
              <span className="flex items-center gap-1">
                <ArrowLeftRight aria-hidden className="size-3.5" />
                Troca com {l.troca.substituto_nome}
              </span>
            )}
          </span>
        </span>
      </span>
    </>
  );
  return (
    <li className="flex items-center gap-3 rounded-2xl px-3 py-2 transition-colors hover:bg-texto/4 max-sm:flex-wrap">
      {editavel ? (
        <button
          type="button"
          onClick={() => aoAbrir(l)}
          aria-label={`${l.tipo_nome} de ${nome}, ${periodoNaLista(l, competencia)}`}
          className="flex min-w-0 flex-1 items-center gap-3 rounded-xl text-left outline-none focus-visible:ring-2 focus-visible:ring-foco max-sm:flex-wrap"
        >
          {corpo}
        </button>
      ) : (
        <div className="flex min-w-0 flex-1 items-center gap-3 max-sm:flex-wrap">{corpo}</div>
      )}
      <span className="flex w-64 shrink-0 items-center justify-end gap-3 text-right text-xs text-texto-suave max-sm:w-full max-sm:justify-between max-sm:text-left">
        <span className="flex min-w-0 flex-col items-end max-sm:items-start">
          <Impacto texto={textoImpacto(l.impacto)} avisos={l.avisos} />
          <Perdao linha={l} />
        </span>
        <span className="flex shrink-0 items-center gap-1">
          {l.anexos > 0 ? (
            <span className="flex items-center gap-1">
              <Paperclip aria-hidden className="size-4" />
              <span className="tabular-nums">{l.anexos}</span>
              <span className="sr-only">{l.anexos === 1 ? "anexo" : "anexos"}</span>
            </span>
          ) : l.importacao ? (
            <SeloLegado l={l} />
          ) : l.sem_anexo ? (
            <span className="whitespace-nowrap text-aviso">sem anexo</span>
          ) : null}
        </span>
      </span>
    </li>
  );
}
