// Assistente de importação do Sentinela (F2, fatia 1b; ZERIS-FRONTEND §9; D33/D34): arquivo → análise → decisões →
// prévia → aplicar → relatório. Cada decisão é gravada na hora, no lote do servidor: dá para parar e voltar (o lote fica
// na URL e na lista de importações em andamento). O servidor analisa, casa nomes e decide o que já existe; a interface
// mostra e pede as decisões. Nunca a planilha real em desenvolvimento (ADR 0016).
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate, useSearch } from "@tanstack/react-router";
import { ArrowLeft, Check, CircleAlert, Download, FileSpreadsheet, Undo2 } from "lucide-react";
import { type KeyboardEvent, type ReactNode, useMemo, useRef, useState } from "react";
import { consultaEu } from "@/api/consultas";
import { salvarArquivo } from "@/api/exportacao";
import { consultaTiposOcorrencia, enviarArquivo } from "@/api/ficha";
import {
  aplicarImportacao,
  baixarRelatorio,
  cancelarImportacao,
  chavesImportacao,
  consultaDecisoes,
  consultaLote,
  consultaLotesAbertos,
  consultaPreviaImportacao,
  type Decisao,
  type DecisaoPago,
  type Decisoes,
  decidir,
  decidirPago,
  enviarSentinela,
  type Lote,
  type NomeSemCorrespondencia,
  type Previa,
} from "@/api/importacao";
import { consultaPessoas } from "@/api/pessoas";
import { AreaArquivo } from "@/componentes/ui/arquivo";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Botao } from "@/componentes/ui/botao";
import { Dialogo } from "@/componentes/ui/dialogo";
import { Segmentos } from "@/componentes/ui/segmentos";
import { Seletor } from "@/componentes/ui/seletor";
import { formatarData } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { formatarDataHora } from "@/lib/formato";
import { cn } from "@/lib/utils";
import { rotuloCompetencia } from "@/telas/ocorrencias/entrada";

type Etapa = "decisoes" | "previa";
export type BuscaImportacao = { lote?: string | undefined; etapa?: Etapa | undefined };

const XLSX = ".xlsx,application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
const ETAPAS = ["Arquivo", "Análise", "Decisões", "Prévia", "Relatório"] as const;
const plural = (n: number, um: string, muitos: string) => `${n} ${n === 1 ? um : muitos}`;

export function TelaImportarSentinela() {
  const busca = useSearch({ strict: false }) as BuscaImportacao;
  const navigate = useNavigate();
  const { data: eu } = useQuery(consultaEu);
  const ir = (s: BuscaImportacao) => void navigate({ to: "/ocorrencias/importar", search: s } as never);
  const lote = useQuery({ ...consultaLote(busca.lote ?? ""), enabled: !!busca.lote });
  const indice = !busca.lote ? 0 : lote.data?.relatorio ? 4 : busca.etapa === "previa" ? 3 : busca.etapa === "decisoes" ? 2 : 1;

  return (
    <div className="flex flex-col gap-6">
      <Link
        to="/ocorrencias"
        className="-ml-2 flex w-fit items-center gap-1.5 rounded-lg px-2 py-1 text-sm font-medium text-texto-suave transition-colors hover:bg-texto/6 hover:text-texto"
      >
        <ArrowLeft aria-hidden className="size-4" />
        Ocorrências
      </Link>
      <div className="flex flex-col gap-1">
        <h1 className="text-3xl font-bold tracking-tight">Importar do Sentinela</h1>
        <p className="max-w-2xl text-texto-suave">
          Traz o histórico de faltas, atestados e extras da planilha antiga. Nada é gravado até você aplicar; dá para parar e continuar depois.
        </p>
      </div>
      <Passos atual={indice} />
      {eu && !eu.capacidades.editar_dados ? (
        <Aviso tom="aviso">Só quem edita dados importa ocorrências.</Aviso>
      ) : !busca.lote ? (
        <EtapaArquivo aoAbrir={(id) => ir({ lote: id })} />
      ) : lote.isPending ? (
        <span className="esqueleto h-40 rounded-3xl" />
      ) : lote.isError ? (
        <Aviso tom="perigo">{mensagemDeErro(lote.error)}</Aviso>
      ) : lote.data.estado === "cancelado" ? (
        <Aviso tom="info" titulo="Importação cancelada">
          <p>
            Nada foi gravado. <Link to="/ocorrencias/importar">Enviar outro arquivo</Link>
          </p>
        </Aviso>
      ) : lote.data.relatorio ? (
        <EtapaRelatorio lote={lote.data} relatorio={lote.data.relatorio} />
      ) : indice === 1 ? (
        <EtapaAnalise lote={lote.data} aoSeguir={(etapa) => ir({ lote: lote.data.id, etapa })} />
      ) : indice === 2 ? (
        <EtapaDecisoes lote={lote.data} aoVoltar={() => ir({ lote: lote.data.id })} aoSeguir={() => ir({ lote: lote.data.id, etapa: "previa" })} />
      ) : (
        <EtapaPrevia lote={lote.data} aoVoltar={() => ir({ lote: lote.data.id, etapa: "decisoes" })} />
      )}
    </div>
  );
}

function Passos({ atual }: { atual: number }) {
  return (
    <ol aria-label="Etapas da importação" className="flex flex-wrap items-center gap-x-2 gap-y-1 text-sm">
      {ETAPAS.map((e, i) => (
        <li key={e} aria-current={i === atual ? "step" : undefined} className="flex items-center gap-2">
          {i > 0 && <span aria-hidden className="h-px w-5 bg-borda" />}
          <span
            className={cn(
              "flex items-center gap-1.5 rounded-full px-3 py-1",
              i === atual ? "bg-primaria-fundo font-semibold text-primaria" : i < atual ? "text-texto-suave" : "text-texto-fraco",
            )}
          >
            {i < atual ? <Check aria-hidden className="size-3.5" /> : <span className="tabular-nums">{i + 1}.</span>}
            {e}
          </span>
        </li>
      ))}
    </ol>
  );
}

function Cartao({ titulo, children, className }: { titulo?: string; children: ReactNode; className?: string }) {
  return (
    <section aria-label={titulo} className={cn("flex flex-col gap-4 rounded-3xl bg-superficie p-5 shadow-suave", className)}>
      {titulo && <h2 className="font-display text-lg font-semibold">{titulo}</h2>}
      {children}
    </section>
  );
}

// ---------- 1. arquivo ----------

function EtapaArquivo({ aoAbrir }: { aoAbrir: (id: string) => void }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const abertos = useQuery(consultaLotesAbertos);
  const enviar = useMutation({
    mutationFn: async (arquivo: File) => {
      const e = await enviarArquivo(arquivo);
      return enviarSentinela(e.sha256, arquivo.name);
    },
    onSuccess: (l) => {
      qc.setQueryData(chavesImportacao.lote(l.id), l);
      void qc.invalidateQueries({ queryKey: chavesImportacao.abertos });
      if (l.reaberto)
        avisar(l.relatorio ? "Este arquivo já foi importado: abrimos o relatório daquela vez." : "Este arquivo já tinha sido enviado: reabrimos a mesma importação.", "info");
      aoAbrir(l.id);
    },
  });
  return (
    <div className="grid gap-5 lg:grid-cols-5">
      <Cartao titulo="Planilha do Sentinela" className="lg:col-span-3">
        <AreaArquivo
          accept={XLSX}
          icone={FileSpreadsheet}
          rotuloBotao="Escolher a planilha"
          recusa="Envie a planilha do Sentinela em .xlsx."
          textoArraste="Arraste a planilha do Sentinela para cá"
          dica="O arquivo original fica guardado. São lidas as abas Eventos - Interno e Eventos - Externo."
          desativado={enviar.isPending}
          aoEscolher={(a) => {
            enviar.reset();
            enviar.mutate(a);
          }}
        />
        {enviar.isPending && <p className="text-sm text-texto-suave">Enviando e analisando…</p>}
        {enviar.isError && <Aviso tom="perigo">{mensagemDeErro(enviar.error)}</Aviso>}
      </Cartao>
      <Cartao titulo="Em andamento" className="lg:col-span-2">
        {abertos.isPending ? (
          <span className="esqueleto h-12 rounded-xl" />
        ) : abertos.isError ? (
          <Aviso tom="perigo">{mensagemDeErro(abertos.error)}</Aviso>
        ) : abertos.data.length === 0 ? (
          <p className="text-sm text-texto-suave">Nenhuma importação parada no meio.</p>
        ) : (
          <ul className="flex flex-col gap-2">
            {abertos.data.map((l) => (
              <li key={l.id}>
                <button
                  type="button"
                  onClick={() => aoAbrir(l.id)}
                  className="flex w-full items-center gap-3 rounded-2xl px-3 py-2.5 text-left transition-colors hover:bg-texto/6"
                >
                  <FileSpreadsheet aria-hidden className="size-5 shrink-0 text-primaria" />
                  <span className="flex min-w-0 flex-1 flex-col">
                    <span className="truncate font-medium">Continuar {l.arquivo_nome}</span>
                    <span className="text-sm text-texto-suave">
                      {formatarDataHora(l.enviado_em)} · {l.enviado_por} · {l.pendencias === 0 ? "pronta para a prévia" : plural(l.pendencias, "decisão pendente", "decisões pendentes")}
                    </span>
                  </span>
                </button>
              </li>
            ))}
          </ul>
        )}
      </Cartao>
    </div>
  );
}

// ---------- 2. análise ----------

function EtapaAnalise({ lote, aoSeguir }: { lote: Lote; aoSeguir: (etapa: Etapa) => void }) {
  const total = lote.pendencias.nomes + lote.pendencias.duplicatas + lote.pendencias.sem_tipo;
  return (
    <div className="flex flex-col gap-5">
      <div className="grid gap-5 lg:grid-cols-2">
        <Cartao titulo="O que foi lido">
          <dl className="grid grid-cols-3 gap-x-6 gap-y-2 text-sm">
            <dt className="text-texto-suave">Arquivo</dt>
            <dd className="col-span-2 font-medium break-all">{lote.arquivo_nome}</dd>
            {lote.abas.map((a) => (
              <FragmentoAba key={a.nome} nome={a.nome} linhas={a.linhas} />
            ))}
            {lote.periodo && (
              <>
                <dt className="text-texto-suave">Período</dt>
                <dd className="col-span-2 tabular-nums">
                  {formatarData(lote.periodo.inicio)} a {formatarData(lote.periodo.fim)}
                </dd>
              </>
            )}
          </dl>
          {lote.ignoradas_check > 0 && (
            <p className="text-sm text-texto-suave">
              A coluna Check servia só para filtrar a planilha e não é importada ({plural(lote.ignoradas_check, "linha marcada", "linhas marcadas")}).
            </p>
          )}
        </Cartao>
        <Cartao titulo="Tipos da planilha">
          <table className="w-full text-sm">
            <thead>
              <tr className="text-left text-xs tracking-wide text-texto-fraco uppercase">
                <th className="pb-2 font-semibold">Na planilha</th>
                <th className="pb-2 font-semibold">No ZERIS</th>
                <th className="pb-2 text-right font-semibold">Linhas</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-texto/6">
              {lote.tipos.map((t) => (
                <tr key={t.legado}>
                  <td className="py-2">{t.legado || <span className="text-texto-fraco">(vazio)</span>}</td>
                  <td className="py-2">{t.tipo_nome ?? <span className="text-aviso">decidir linha a linha</span>}</td>
                  <td className="py-2 text-right tabular-nums">{t.linhas}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </Cartao>
      </div>
      <Cartao>
        <div className="flex flex-wrap items-center justify-between gap-4">
          <div className="flex items-center gap-3">
            {total > 0 ? <CircleAlert aria-hidden className="size-5 text-aviso" /> : <Check aria-hidden className="size-5 text-sucesso" />}
            <p>
              {total === 0
                ? "Nada para decidir: a planilha casou inteira."
                : [
                    lote.pendencias.nomes && plural(lote.pendencias.nomes, "nome sem correspondência", "nomes sem correspondência"),
                    lote.pendencias.duplicatas && plural(lote.pendencias.duplicatas, "grupo de duplicatas", "grupos de duplicatas"),
                    lote.pendencias.sem_tipo && plural(lote.pendencias.sem_tipo, "linha sem tipo", "linhas sem tipo"),
                  ]
                    .filter(Boolean)
                    .join(" · ")}
            </p>
          </div>
          <div className="flex gap-2">
            <Cancelar lote={lote} />
            <Botao onClick={() => aoSeguir(total === 0 ? "previa" : "decisoes")}>{total === 0 ? "Ver a prévia" : "Decidir"}</Botao>
          </div>
        </div>
      </Cartao>
    </div>
  );
}

function FragmentoAba({ nome, linhas }: { nome: string; linhas: number }) {
  return (
    <>
      <dt className="text-texto-suave">{nome}</dt>
      <dd className="col-span-2 tabular-nums">{plural(linhas, "linha", "linhas")}</dd>
    </>
  );
}

function Cancelar({ lote }: { lote: Lote }) {
  const qc = useQueryClient();
  const [confirmando, setConfirmando] = useState(false);
  const cancelar = useMutation({
    mutationFn: () => cancelarImportacao(lote.id),
    onSuccess: () => {
      setConfirmando(false);
      void qc.invalidateQueries({ queryKey: chavesImportacao.todas });
    },
  });
  return (
    <>
      <Botao variante="fantasma" onClick={() => setConfirmando(true)}>
        Cancelar importação
      </Botao>
      <Dialogo aberto={confirmando} aoFechar={() => setConfirmando(false)} titulo="Cancelar esta importação?" className="md:w-md">
        <div className="flex flex-col gap-4">
          <p className="text-texto-suave">As decisões tomadas até aqui se perdem. Nada foi gravado nas ocorrências.</p>
          {cancelar.isError && <Aviso tom="perigo">{mensagemDeErro(cancelar.error)}</Aviso>}
          <div className="flex justify-end gap-2">
            <Botao variante="fantasma" onClick={() => setConfirmando(false)}>
              Voltar
            </Botao>
            <Botao variante="perigo" carregando={cancelar.isPending} onClick={() => cancelar.mutate()}>
              Cancelar importação
            </Botao>
          </div>
        </div>
      </Dialogo>
    </>
  );
}

// ---------- 3. decisões ----------

type Aba = "nomes" | "duplicatas" | "sem_tipo";

function EtapaDecisoes({ lote, aoVoltar, aoSeguir }: { lote: Lote; aoVoltar: () => void; aoSeguir: () => void }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const decisoes = useQuery(consultaDecisoes(lote.id));
  const d = decisoes.data;
  const falta = (k: Aba) => d?.[k].filter((x) => !x.decisao).length ?? 0;
  const [aba, setAba] = useState<Aba>(lote.pendencias.nomes > 0 ? "nomes" : lote.pendencias.duplicatas > 0 ? "duplicatas" : "sem_tipo");
  const pendentes = falta("nomes") + falta("duplicatas") + falta("sem_tipo");

  /** Grava na hora (otimista); em erro, recarrega e avisa. */
  async function gravar(chave: string, decisao: Decisao) {
    qc.setQueryData(chavesImportacao.decisoes(lote.id), (atual: Decisoes | undefined) =>
      atual && {
        nomes: atual.nomes.map((x) => (x.chave === chave ? { ...x, decisao: decisao as never } : x)),
        duplicatas: atual.duplicatas.map((x) => (x.chave === chave ? { ...x, decisao: decisao as never } : x)),
        sem_tipo: atual.sem_tipo.map((x) => (x.chave === chave ? { ...x, decisao: decisao as never } : x)),
      },
    );
    try {
      await decidir(lote.id, chave, decisao);
    } catch (e) {
      avisar(mensagemDeErro(e) ?? "Não foi possível gravar a decisão.", "perigo");
    } finally {
      void qc.invalidateQueries({ queryKey: chavesImportacao.decisoes(lote.id) });
      void qc.invalidateQueries({ queryKey: chavesImportacao.lote(lote.id) });
      void qc.invalidateQueries({ queryKey: chavesImportacao.abertos });
    }
  }

  return (
    <div className="flex flex-col gap-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <Segmentos
          rotulo="Decisões"
          opcoes={[
            { valor: "nomes", rotulo: `Nomes (${falta("nomes")})` },
            { valor: "duplicatas", rotulo: `Duplicatas (${falta("duplicatas")})` },
            { valor: "sem_tipo", rotulo: `Sem tipo (${falta("sem_tipo")})` },
          ]}
          valor={aba}
          aoMudar={setAba}
        />
        <p className="text-sm text-texto-suave">Cada decisão é gravada na hora: dá para sair e continuar depois.</p>
      </div>
      {decisoes.isPending ? (
        <span className="esqueleto h-40 rounded-3xl" />
      ) : decisoes.isError ? (
        <Aviso tom="perigo">{mensagemDeErro(decisoes.error)}</Aviso>
      ) : aba === "nomes" ? (
        <DecisoesNomes nomes={decisoes.data.nomes} gravar={gravar} />
      ) : aba === "duplicatas" ? (
        <DecisoesDuplicatas grupos={decisoes.data.duplicatas} gravar={gravar} />
      ) : (
        <DecisoesSemTipo linhas={decisoes.data.sem_tipo} gravar={gravar} />
      )}
      <div className="flex flex-wrap items-center justify-end gap-2">
        <Botao variante="fantasma" onClick={aoVoltar}>
          Voltar à análise
        </Botao>
        <Botao onClick={aoSeguir} disabled={!d || pendentes > 0}>
          {pendentes > 0 ? `Faltam ${plural(pendentes, "decisão", "decisões")}` : "Ver a prévia"}
        </Botao>
      </div>
    </div>
  );
}

const confiancaMax = (n: NomeSemCorrespondencia) => Math.max(-1, ...n.candidatos.map((c) => c.confianca));

function DecisoesNomes({ nomes, gravar }: { nomes: NomeSemCorrespondencia[]; gravar: (chave: string, d: Decisao) => Promise<void> }) {
  const lista = useRef<HTMLUListElement>(null);
  // Os mais incertos primeiro (sem candidato, depois a menor confiança); a ordem é fixada ao abrir, para nada pular de lugar.
  const [ordem] = useState(() => [...nomes].sort((a, b) => confiancaMax(a) - confiancaMax(b)).map((n) => n.chave));
  const ordenados = ordem.map((c) => nomes.find((n) => n.chave === c)).filter((n): n is NomeSemCorrespondencia => !!n);
  const seguros = nomes.filter((n) => !n.decisao && n.candidatos[0] && n.candidatos[0].confianca >= 90);

  function proximo(chave: string) {
    const i = ordenados.findIndex((n) => n.chave === chave);
    const prox = ordenados.slice(i + 1).find((n) => !n.decisao) ?? ordenados.find((n) => !n.decisao && n.chave !== chave);
    if (prox) requestAnimationFrame(() => lista.current?.querySelector<HTMLElement>(`[data-chave="${CSS.escape(prox.chave)}"]`)?.focus());
  }

  if (nomes.length === 0) return <Vazio>Todos os nomes casaram com pessoas cadastradas.</Vazio>;
  return (
    <Cartao>
      <div className="flex flex-wrap items-center justify-between gap-3">
        <p className="text-sm text-texto-suave">
          Teclas no item: <Kbd>1</Kbd> <Kbd>2</Kbd> escolhem o candidato, <Kbd>N</Kbd> cria pessoa externa, <Kbd>I</Kbd> ignora as linhas.
        </p>
        {seguros.length > 0 && (
          <Botao
            variante="secundaria"
            tamanho="pequeno"
            onClick={() => void Promise.all(seguros.map((n) => gravar(n.chave, { tipo: "pessoa", pessoa_id: n.candidatos[0]!.pessoa_id })))}
          >
            Aceitar {plural(seguros.length, "sugestão", "sugestões")} com 90% ou mais
          </Botao>
        )}
      </div>
      <ul ref={lista} className="flex flex-col gap-2">
        {ordenados.map((n) => (
          <ItemNome
            key={n.chave}
            n={n}
            gravar={async (d) => {
              if (d) proximo(n.chave);
              await gravar(n.chave, d);
            }}
          />
        ))}
      </ul>
    </Cartao>
  );
}

function ItemNome({ n, gravar }: { n: NomeSemCorrespondencia; gravar: (d: Decisao) => Promise<void> }) {
  const [outra, setOutra] = useState(false);
  const pessoas = useQuery({ ...consultaPessoas({ visao: "todos" }), enabled: outra });
  const opcoesPessoa = useMemo(
    () => [{ valor: "", rotulo: "Escolha a pessoa" }, ...(pessoas.data ?? []).map((p) => ({ valor: p.id, rotulo: p.apelido ? `${p.nome} (${p.apelido})` : p.nome }))],
    [pessoas.data],
  );
  const decidido = n.decisao;
  const escolhido = decidido?.tipo === "pessoa" ? (n.candidatos.find((c) => c.pessoa_id === decidido.pessoa_id)?.nome ?? pessoas.data?.find((p) => p.id === decidido.pessoa_id)?.nome ?? "pessoa escolhida") : null;

  function teclas(e: KeyboardEvent<HTMLLIElement>) {
    if (e.target !== e.currentTarget || decidido) return;
    const k = e.key.toLowerCase();
    const c = /^[1-9]$/.test(k) ? n.candidatos[Number(k) - 1] : undefined;
    if (c) void gravar({ tipo: "pessoa", pessoa_id: c.pessoa_id });
    else if (k === "n") void gravar({ tipo: "externo" });
    else if (k === "i") void gravar({ tipo: "ignorar" });
    else return;
    e.preventDefault();
  }

  return (
    <li
      // biome-ignore lint/a11y/noNoninteractiveTabindex: item com atalhos de teclado (1/2/N/I)
      tabIndex={0}
      data-chave={n.chave}
      onKeyDown={teclas}
      aria-label={`${n.nome}, ${plural(n.linhas, "linha", "linhas")}`}
      className={cn(
        "flex flex-col gap-3 rounded-2xl border border-borda p-4 outline-none focus-visible:border-primaria focus-visible:ring-3 focus-visible:ring-primaria/25",
        decidido && "border-transparent bg-texto/4",
      )}
    >
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <span className="font-semibold">“{n.nome}”</span>
        <span className="text-sm text-texto-suave">
          {plural(n.linhas, "linha", "linhas")} · {n.abas.join(", ")}
        </span>
      </div>
      {decidido ? (
        <div className="flex flex-wrap items-center justify-between gap-2 text-sm">
          <span className="flex items-center gap-2">
            <Check aria-hidden className="size-4 text-sucesso" />
            {decidido.tipo === "pessoa" ? `É ${escolhido}` : decidido.tipo === "externo" ? "Criar pessoa externa com este nome" : "Ignorar estas linhas"}
          </span>
          <Botao variante="fantasma" tamanho="pequeno" onClick={() => void gravar(null)}>
            <Undo2 aria-hidden className="size-3.5" />
            Mudar
          </Botao>
        </div>
      ) : (
        <div className="flex flex-wrap items-center gap-2">
          {n.candidatos.slice(0, 9).map((c, i) => (
            <Botao key={c.pessoa_id} variante="secundaria" tamanho="pequeno" onClick={() => void gravar({ tipo: "pessoa", pessoa_id: c.pessoa_id })}>
              <Kbd>{i + 1}</Kbd>
              {c.nome}
              <span className="font-normal text-texto-suave">
                {c.confianca}% · {c.externo ? "externo" : c.situacao}
              </span>
            </Botao>
          ))}
          {n.candidatos.length === 0 && <span className="text-sm text-texto-suave">Nenhum nome parecido entre as pessoas cadastradas.</span>}
          {outra ? (
            <Seletor
              rotulo={`Outra pessoa para ${n.nome}`}
              opcoes={opcoesPessoa}
              valor=""
              aoMudar={(id) => id && void gravar({ tipo: "pessoa", pessoa_id: id })}
              busca
              className="min-w-56"
            />
          ) : (
            <Botao variante="fantasma" tamanho="pequeno" onClick={() => setOutra(true)}>
              Outra pessoa…
            </Botao>
          )}
          <Botao variante="fantasma" tamanho="pequeno" onClick={() => void gravar({ tipo: "externo" })}>
            <Kbd>N</Kbd>
            Criar externo
          </Botao>
          <Botao variante="fantasma" tamanho="pequeno" onClick={() => void gravar({ tipo: "ignorar" })}>
            <Kbd>I</Kbd>
            Ignorar
          </Botao>
        </div>
      )}
    </li>
  );
}

function DecisoesDuplicatas({ grupos, gravar }: { grupos: Decisoes["duplicatas"]; gravar: (chave: string, d: Decisao) => Promise<void> }) {
  if (grupos.length === 0) return <Vazio>Nenhuma linha repetida.</Vazio>;
  return (
    <Cartao>
      <p className="text-sm text-texto-suave">Linhas iguais na planilha (mesma data, pessoa e evento). Em geral é digitação repetida.</p>
      <ul className="flex flex-col gap-2">
        {grupos.map((g) => (
          <li key={g.chave} className={cn("flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-borda p-4", g.decisao && "border-transparent bg-texto/4")}>
            <span className="flex flex-col">
              <span className="font-medium">
                {formatarData(g.data)} · {g.nome} · {g.evento}
              </span>
              <span className="text-sm text-texto-suave">
                {g.aba}, linhas {g.linhas.join(", ")}
              </span>
            </span>
            <div role="group" aria-label={`Duplicata de ${g.nome} em ${formatarData(g.data)}`} className="flex gap-2">
              <Alternar ligado={g.decisao === "manter_uma"} aoClicar={() => void gravar(g.chave, g.decisao === "manter_uma" ? null : "manter_uma")}>
                Manter uma
              </Alternar>
              <Alternar ligado={g.decisao === "manter_todas"} aoClicar={() => void gravar(g.chave, g.decisao === "manter_todas" ? null : "manter_todas")}>
                Manter {g.linhas.length}
              </Alternar>
            </div>
          </li>
        ))}
      </ul>
    </Cartao>
  );
}

function DecisoesSemTipo({ linhas, gravar }: { linhas: Decisoes["sem_tipo"]; gravar: (chave: string, d: Decisao) => Promise<void> }) {
  const { data: tipos = [] } = useQuery(consultaTiposOcorrencia);
  const opcoes = useMemo(() => [{ valor: "", rotulo: "Escolha o tipo" }, ...tipos.filter((t) => t.ativo).map((t) => ({ valor: t.id, rotulo: t.nome }))], [tipos]);
  if (linhas.length === 0) return <Vazio>Todas as linhas têm tipo.</Vazio>;
  return (
    <Cartao>
      <p className="text-sm text-texto-suave">Linhas com o evento em branco na planilha. Escolha o tipo ou ignore a linha.</p>
      <ul className="flex flex-col gap-2">
        {linhas.map((l) => {
          const escolhido = l.decisao?.tipo === "tipo" ? l.decisao.tipo_id : "";
          return (
            <li key={l.chave} className={cn("flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-borda p-4", l.decisao && "border-transparent bg-texto/4")}>
              <span className="flex flex-col">
                <span className="font-medium">
                  {formatarData(l.data)} · {l.nome}
                </span>
                <span className="text-sm text-texto-suave">
                  {l.aba}, linha {l.linha}
                </span>
              </span>
              <div className="flex flex-wrap items-center gap-2">
                <Seletor
                  rotulo={`Tipo da linha ${l.linha}`}
                  opcoes={opcoes}
                  valor={escolhido}
                  aoMudar={(id) => void gravar(l.chave, id ? { tipo: "tipo", tipo_id: id } : null)}
                  className="min-w-48"
                />
                <Alternar ligado={l.decisao?.tipo === "ignorar"} aoClicar={() => void gravar(l.chave, l.decisao?.tipo === "ignorar" ? null : { tipo: "ignorar" })}>
                  Ignorar
                </Alternar>
              </div>
            </li>
          );
        })}
      </ul>
    </Cartao>
  );
}

function Alternar({ ligado, aoClicar, children }: { ligado: boolean; aoClicar: () => void; children: ReactNode }) {
  return (
    <Botao variante={ligado ? "primaria" : "secundaria"} tamanho="pequeno" aria-pressed={ligado} onClick={aoClicar}>
      {ligado && <Check aria-hidden className="size-3.5" />}
      {children}
    </Botao>
  );
}

const Kbd = ({ children }: { children: ReactNode }) => (
  <kbd className="rounded-md bg-texto/8 px-1.5 font-mono text-xs text-texto-suave uppercase">{children}</kbd>
);
const Vazio = ({ children }: { children: ReactNode }) => (
  <Cartao>
    <p className="flex items-center gap-2 text-texto-suave">
      <Check aria-hidden className="size-4 text-sucesso" />
      {children}
    </p>
  </Cartao>
);

// ---------- 4. prévia e aplicar ----------

function TabelaContagens({ previa, rotulo }: { previa: Previa; rotulo: string }) {
  return (
    <table aria-label={rotulo} className="w-full text-sm">
      <thead>
        <tr className="text-left text-xs tracking-wide text-texto-fraco uppercase">
          <th className="pb-2 font-semibold">Tipo</th>
          <th className="pb-2 text-right font-semibold">Novas</th>
          <th className="pb-2 text-right font-semibold">Já no ZERIS</th>
          <th className="pb-2 text-right font-semibold">Ignoradas</th>
        </tr>
      </thead>
      <tbody className="divide-y divide-texto/6 tabular-nums">
        {previa.por_tipo.map((t) => (
          <tr key={t.tipo_nome}>
            <td className="py-2">{t.tipo_nome}</td>
            <td className="py-2 text-right font-medium">{t.novos}</td>
            <td className="py-2 text-right text-texto-suave">{t.iguais}</td>
            <td className="py-2 text-right text-texto-suave">{t.ignorados}</td>
          </tr>
        ))}
      </tbody>
      <tfoot className="border-t border-borda font-semibold tabular-nums">
        <tr>
          <td className="pt-2">Total</td>
          <td className="pt-2 text-right">{previa.total.novos}</td>
          <td className="pt-2 text-right">{previa.total.iguais}</td>
          <td className="pt-2 text-right">{previa.total.ignorados}</td>
        </tr>
      </tfoot>
    </table>
  );
}

function EtapaPrevia({ lote, aoVoltar }: { lote: Lote; aoVoltar: () => void }) {
  const qc = useQueryClient();
  const previa = useQuery(consultaPreviaImportacao(lote.id));
  const [confirmando, setConfirmando] = useState(false);
  const chave = useRef(crypto.randomUUID());
  const pago = useMutation({
    mutationFn: (d: DecisaoPago) => decidirPago(lote.id, d),
    onSuccess: (l) => qc.setQueryData(chavesImportacao.lote(lote.id), l),
  });
  const aplicar = useMutation({
    mutationFn: () => aplicarImportacao(lote.id, chave.current),
    onSuccess: (r) => {
      setConfirmando(false);
      qc.setQueryData(chavesImportacao.lote(lote.id), { ...lote, estado: "aplicado", relatorio: r });
      void qc.invalidateQueries({ queryKey: chavesImportacao.todas });
      void qc.invalidateQueries({ queryKey: ["ocorrencias"] });
    },
  });
  const decisaoPago = pago.variables && pago.isPending ? pago.variables : lote.pago.decisao;
  const faltaPago = lote.pago.linhas > 0 && !decisaoPago;
  const novos = previa.data?.total.novos ?? 0;

  return (
    <div className="flex flex-col gap-5">
      {previa.isPending ? (
        <span className="esqueleto h-40 rounded-3xl" />
      ) : previa.isError ? (
        <Aviso tom="perigo">{mensagemDeErro(previa.error)}</Aviso>
      ) : (
        <div className="grid gap-5 lg:grid-cols-5">
          <Cartao titulo="O que será gravado" className="lg:col-span-3">
            <TabelaContagens previa={previa.data} rotulo="Contagens por tipo" />
            {previa.data.por_competencia.length > 0 && (
              <p className="text-sm text-texto-suave">
                Novas por mês: {previa.data.por_competencia.map((c) => `${rotuloCompetencia(c.competencia)} ${c.novos}`).join(" · ")}
              </p>
            )}
          </Cartao>
          {lote.pago.linhas > 0 && (
            <Cartao titulo="Coluna “Pago” dos extras externos" className="lg:col-span-2">
              <p className="text-sm">
                {plural(lote.pago.linhas, "extra de externo está marcado", "extras de externos estão marcados")} com Pago = 1. A suposição é que
                isso quer dizer <strong className="font-semibold">extra já pago, sem data conhecida</strong>. Confirme antes de aplicar:
              </p>
              <div role="group" aria-label="O que fazer com a coluna Pago" className="flex flex-col gap-2">
                <Alternar ligado={decisaoPago === "pago_sem_data"} aoClicar={() => pago.mutate("pago_sem_data")}>
                  Registrar como pagos, sem data
                </Alternar>
                <Alternar ligado={decisaoPago === "ignorar"} aoClicar={() => pago.mutate("ignorar")}>
                  Não registrar: ficam a pagar
                </Alternar>
              </div>
              {pago.isError && <Aviso tom="perigo">{mensagemDeErro(pago.error)}</Aviso>}
            </Cartao>
          )}
        </div>
      )}
      <div className="flex flex-wrap items-center justify-end gap-2">
        <Botao variante="fantasma" onClick={aoVoltar}>
          Voltar às decisões
        </Botao>
        <Botao onClick={() => setConfirmando(true)} disabled={!previa.data || faltaPago || novos === 0}>
          {novos === 0 && previa.data ? "Nada novo para gravar" : `Aplicar ${plural(novos, "ocorrência", "ocorrências")}`}
        </Botao>
      </div>
      <Dialogo aberto={confirmando} aoFechar={() => setConfirmando(false)} titulo={`Aplicar ${plural(novos, "ocorrência", "ocorrências")}?`} className="md:w-md">
        <div className="flex flex-col gap-4">
          <p className="text-texto-suave">
            Tudo é gravado de uma vez: ou entra a importação inteira, ou nada. O servidor guarda uma cópia do banco antes. Reenviar o mesmo arquivo
            depois não duplica nada.
          </p>
          {aplicar.isError && <Aviso tom="perigo">{mensagemDeErro(aplicar.error)}</Aviso>}
          <div className="flex justify-end gap-2">
            <Botao variante="fantasma" onClick={() => setConfirmando(false)}>
              Voltar
            </Botao>
            <Botao carregando={aplicar.isPending} onClick={() => aplicar.mutate()}>
              Aplicar
            </Botao>
          </div>
        </div>
      </Dialogo>
    </div>
  );
}

// ---------- 5. relatório ----------

function EtapaRelatorio({ lote, relatorio }: { lote: Lote; relatorio: NonNullable<Lote["relatorio"]> }) {
  const avisar = useAvisar();
  const [baixando, setBaixando] = useState(false);
  return (
    <div className="grid gap-5 lg:grid-cols-5">
      <Cartao titulo="Importação aplicada" className="lg:col-span-3">
        <p className="text-sm text-texto-suave">
          {lote.arquivo_nome} · {formatarDataHora(relatorio.aplicado_em)} · {relatorio.aplicado_por}
        </p>
        <p className="font-display text-2xl font-semibold tabular-nums">
          {plural(relatorio.total.novos, "nova", "novas")}, {plural(relatorio.total.iguais, "igual", "iguais")}
          {relatorio.total.ignorados > 0 && `, ${plural(relatorio.total.ignorados, "ignorada", "ignoradas")}`}
        </p>
        <TabelaContagens previa={relatorio} rotulo="Relatório por tipo" />
        <Botao
          variante="secundaria"
          className="self-start"
          carregando={baixando}
          onClick={() => {
            setBaixando(true);
            baixarRelatorio(lote.id)
              .then(({ arquivo, nome }) => salvarArquivo(arquivo, nome))
              .catch((e) => avisar(mensagemDeErro(e) ?? "Não foi possível baixar o relatório.", "perigo"))
              .finally(() => setBaixando(false));
          }}
        >
          <Download aria-hidden className="size-4" />
          Baixar relatório (CSV)
        </Botao>
      </Cartao>
      {relatorio.por_competencia.length > 0 && (
        <Cartao titulo="Conferir na grade" className="lg:col-span-2">
          <ul className="flex flex-col gap-1">
            {relatorio.por_competencia.map((c) => (
              <li key={c.competencia}>
                <Link
                  to="/ocorrencias"
                  search={{ competencia: c.competencia } as never}
                  className="flex items-center justify-between rounded-xl px-3 py-2 transition-colors hover:bg-texto/6"
                >
                  <span>{rotuloCompetencia(c.competencia)}</span>
                  <span className="text-sm text-texto-suave tabular-nums">{plural(c.novos, "nova", "novas")}</span>
                </Link>
              </li>
            ))}
          </ul>
        </Cartao>
      )}
    </div>
  );
}
