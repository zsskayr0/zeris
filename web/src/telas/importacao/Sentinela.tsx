// Assistente de importação do Sentinela (F2, fatia 1b; ZERIS-FRONTEND §9; D33/D34): arquivo → análise → decisões →
// prévia → aplicar → relatório. O servidor lê a planilha, casa os nomes e recalcula a prévia a cada leitura
// (`ImportacaoVista`); a interface mostra e manda as decisões, gravadas na hora: dá para parar e voltar (a importação fica
// na URL e na lista "Em andamento"). Nunca a planilha real em desenvolvimento (ADR 0016).
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate, useSearch } from "@tanstack/react-router";
import { ArrowLeft, Check, CircleAlert, Download, FileSpreadsheet, Undo2 } from "lucide-react";
import { type KeyboardEvent, type ReactNode, useMemo, useRef, useState } from "react";
import { ErroApi } from "@/api/cliente";
import { salvarArquivo } from "@/api/exportacao";
import { consultaTiposOcorrencia } from "@/api/ficha";
import {
  aplicarImportacao,
  baixarRelatorio,
  cancelarImportacao,
  chavesImportacao,
  consultaImportacao,
  consultaImportacoesAbertas,
  decidirImportacao,
  desfazerImportacao,
  enviarSentinela,
  type Importacao,
  type LinhaImportada,
  type NomeImportado,
  type PedidoDecisoes,
} from "@/api/importacao";
import { consultaPessoas } from "@/api/pessoas";
import { AreaArquivo } from "@/componentes/ui/arquivo";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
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
const decisoesPendentes = (i: Importacao) => i.pendencias.nomes + i.pendencias.sem_tipo + i.pendencias.sem_vinculo;
const proibido = (e: unknown) => e instanceof ErroApi && e.status === 403;

export function TelaImportarSentinela() {
  const busca = useSearch({ strict: false }) as BuscaImportacao;
  const navigate = useNavigate();
  const ir = (s: BuscaImportacao) => void navigate({ to: "/ocorrencias/importar", search: s } as never);
  const imp = useQuery({ ...consultaImportacao(busca.lote ?? ""), enabled: !!busca.lote });
  const estado = imp.data?.estado;
  const indice = !busca.lote ? 0 : estado === "aplicado" ? 4 : busca.etapa === "previa" ? 3 : busca.etapa === "decisoes" ? 2 : 1;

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
      {!busca.lote ? (
        <EtapaArquivo aoAbrir={(id) => ir({ lote: id })} />
      ) : imp.isPending ? (
        <span className="esqueleto h-40 rounded-3xl" />
      ) : imp.isError ? (
        <Aviso tom={proibido(imp.error) ? "aviso" : "perigo"}>{mensagemDeErro(imp.error)}</Aviso>
      ) : imp.data.estado === "cancelado" ? (
        <Aviso tom="info" titulo="Importação cancelada">
          <p>
            Nada desta importação está nas ocorrências. <Link to="/ocorrencias/importar">Enviar um arquivo</Link>
          </p>
        </Aviso>
      ) : imp.data.estado === "aplicado" ? (
        <EtapaRelatorio imp={imp.data} />
      ) : indice === 1 ? (
        <EtapaAnalise imp={imp.data} aoSeguir={(etapa) => ir({ lote: imp.data.id, etapa })} />
      ) : indice === 2 ? (
        <EtapaDecisoes imp={imp.data} aoVoltar={() => ir({ lote: imp.data.id })} aoSeguir={() => ir({ lote: imp.data.id, etapa: "previa" })} />
      ) : (
        <EtapaPrevia imp={imp.data} aoVoltar={() => ir({ lote: imp.data.id, etapa: "decisoes" })} />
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
  const abertas = useQuery(consultaImportacoesAbertas);
  const enviar = useMutation({
    mutationFn: enviarSentinela,
    onSuccess: ({ importacao: i, reaberta }) => {
      qc.setQueryData(chavesImportacao.uma(i.id), i);
      void qc.invalidateQueries({ queryKey: chavesImportacao.abertas });
      if (reaberta)
        avisar(
          i.estado === "aplicado" ? "Este arquivo já foi importado: abrimos o relatório daquela vez." : "Este arquivo já tinha sido enviado: reabrimos a mesma importação.",
          "info",
        );
      aoAbrir(i.id);
    },
  });
  // A interface não deduz quem importa: o servidor recusa (403) e a tela mostra o motivo.
  if (proibido(abertas.error)) return <Aviso tom="aviso">{mensagemDeErro(abertas.error)}</Aviso>;
  return (
    <div className="grid gap-5 lg:grid-cols-5">
      <Cartao titulo="Planilha do Sentinela" className="lg:col-span-3">
        <AreaArquivo
          accept={XLSX}
          icone={FileSpreadsheet}
          rotuloBotao="Escolher a planilha"
          recusa="Envie a planilha do Sentinela em .xlsx."
          textoArraste="Arraste a planilha do Sentinela para cá"
          dica="O arquivo original fica guardado. São lidas as abas de eventos interno e externo."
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
        {abertas.isPending ? (
          <span className="esqueleto h-12 rounded-xl" />
        ) : abertas.isError ? (
          <Aviso tom="perigo">{mensagemDeErro(abertas.error)}</Aviso>
        ) : abertas.data.length === 0 ? (
          <p className="text-sm text-texto-suave">Nenhuma importação parada no meio.</p>
        ) : (
          <ul className="flex flex-col gap-2">
            {abertas.data.map((l) => (
              <li key={l.id}>
                <button
                  type="button"
                  onClick={() => aoAbrir(l.id)}
                  className="flex w-full items-center gap-3 rounded-2xl px-3 py-2.5 text-left transition-colors hover:bg-texto/6"
                >
                  <FileSpreadsheet aria-hidden className="size-5 shrink-0 text-primaria" />
                  <span className="flex min-w-0 flex-1 flex-col">
                    <span className="truncate font-medium">Continuar {l.nome_arquivo ?? "a importação"}</span>
                    <span className="text-sm text-texto-suave">
                      {[formatarDataHora(l.criado_em), l.criado_por, plural(l.linhas, "linha", "linhas")].filter(Boolean).join(" · ")}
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

function EtapaAnalise({ imp, aoSeguir }: { imp: Importacao; aoSeguir: (etapa: Etapa) => void }) {
  const pend = decisoesPendentes(imp);
  const erros = imp.linhas.filter((l) => l.situacao === "erro");
  const r = imp.resumo;
  return (
    <div className="flex flex-col gap-5">
      <div className="grid gap-5 lg:grid-cols-2">
        <Cartao titulo="O que foi lido">
          <dl className="grid grid-cols-3 gap-x-6 gap-y-2 text-sm">
            <dt className="text-texto-suave">Arquivo</dt>
            <dd className="col-span-2 font-medium break-all">{imp.nome_arquivo}</dd>
            {imp.abas.map((a) => (
              <FragmentoAba key={a.nome} nome={a.nome} linhas={a.linhas} />
            ))}
            {imp.periodo && (
              <>
                <dt className="text-texto-suave">Período</dt>
                <dd className="col-span-2 tabular-nums">
                  {formatarData(imp.periodo.inicio)} a {formatarData(imp.periodo.fim)}
                </dd>
              </>
            )}
            <dt className="text-texto-suave">Situação</dt>
            <dd className="col-span-2">
              {[
                plural(r.novas, "nova", "novas"),
                r.iguais > 0 && `${r.iguais} já no ZERIS`,
                r.ignoradas > 0 && plural(r.ignoradas, "ignorada", "ignoradas"),
                r.pendentes > 0 && plural(r.pendentes, "pendente", "pendentes"),
                r.erros > 0 && `${r.erros} com erro`,
              ]
                .filter(Boolean)
                .join(" · ")}
            </dd>
          </dl>
          <p className="text-sm text-texto-suave">A coluna Check servia só para filtrar a planilha e não é lida.</p>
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
              {imp.por_tipo.map((t) => (
                <tr key={`${t.tipo_legado}|${t.tipo_nome}`}>
                  <td className="py-2">{t.tipo_legado ?? <span className="text-texto-fraco">(escolhido na importação)</span>}</td>
                  <td className="py-2">{t.tipo_nome ?? "—"}</td>
                  <td className="py-2 text-right tabular-nums">{t.novas + t.iguais}</td>
                </tr>
              ))}
            </tbody>
          </table>
          {imp.pendencias.sem_tipo > 0 && (
            <p className="text-sm text-aviso">{plural(imp.pendencias.sem_tipo, "linha está", "linhas estão")} com o evento em branco: o tipo é escolhido nas decisões.</p>
          )}
        </Cartao>
      </div>
      {erros.length > 0 && (
        <Cartao titulo="Linhas que não entram">
          <p className="text-sm text-texto-suave">Sem data ou sem nome na planilha. Para trazê-las, corrija a planilha e envie de novo.</p>
          <ul className="flex flex-col gap-1 text-sm">
            {erros.map((l) => (
              <li key={l.n}>
                {l.aba}, linha {l.linha}: {l.motivo ?? "linha incompleta"}
              </li>
            ))}
          </ul>
        </Cartao>
      )}
      <Cartao>
        <div className="flex flex-wrap items-center justify-between gap-4">
          <div className="flex items-center gap-3">
            {pend > 0 ? <CircleAlert aria-hidden className="size-5 text-aviso" /> : <Check aria-hidden className="size-5 text-sucesso" />}
            <p>
              {pend === 0
                ? "Nada para decidir: a planilha casou inteira."
                : [
                    imp.pendencias.nomes && plural(imp.pendencias.nomes, "nome sem correspondência", "nomes sem correspondência"),
                    imp.pendencias.sem_tipo && plural(imp.pendencias.sem_tipo, "linha sem tipo", "linhas sem tipo"),
                    imp.pendencias.sem_vinculo && plural(imp.pendencias.sem_vinculo, "linha sem vínculo na data", "linhas sem vínculo na data"),
                  ]
                    .filter(Boolean)
                    .join(" · ")}
            </p>
          </div>
          <div className="flex gap-2">
            <Cancelar imp={imp} />
            <Botao onClick={() => aoSeguir(pend === 0 ? "previa" : "decisoes")}>{pend === 0 ? "Ver a prévia" : "Decidir"}</Botao>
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

function Cancelar({ imp }: { imp: Importacao }) {
  const qc = useQueryClient();
  const [confirmando, setConfirmando] = useState(false);
  const cancelar = useMutation({
    mutationFn: () => cancelarImportacao(imp.id),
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

type Aba = "nomes" | "linhas" | "repetidas";
type Gravar = (pedido: Omit<PedidoDecisoes, "versao">) => Promise<boolean>;
const linhaPendente = (l: LinhaImportada) => l.pendencia === "sem_tipo" || l.pendencia === "sem_vinculo";
/** Linha que pede decisão própria (não de nome): sem tipo na planilha ou sem vínculo na data; as repetidas têm aba própria. */
const linhaDecidivel = (l: LinhaImportada) => !l.duplicata && l.situacao !== "erro" && (linhaPendente(l) || l.decisao === "ignorar" || (!l.tipo_legado && !!l.tipo_id));

function EtapaDecisoes({ imp, aoVoltar, aoSeguir }: { imp: Importacao; aoVoltar: () => void; aoSeguir: () => void }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const fila = useRef<Promise<unknown>>(Promise.resolve());
  const pendLinhas = imp.pendencias.sem_tipo + imp.pendencias.sem_vinculo;
  const repetidas = imp.linhas.filter((l) => l.duplicata);
  const [aba, setAba] = useState<Aba>(imp.pendencias.nomes > 0 ? "nomes" : pendLinhas > 0 ? "linhas" : "repetidas");
  const pendentes = decisoesPendentes(imp);

  /** Uma decisão por vez, sempre com a versão mais nova (o servidor recusa versão velha com 409). */
  const gravar: Gravar = (pedido) => {
    const vez = fila.current.then(async () => {
      const chave = chavesImportacao.uma(imp.id);
      const atual = qc.getQueryData<Importacao>(chave) ?? imp;
      try {
        qc.setQueryData(chave, await decidirImportacao(imp.id, { ...pedido, versao: atual.versao }));
        return true;
      } catch (e) {
        avisar(mensagemDeErro(e) ?? "Não foi possível gravar a decisão.", "perigo");
        await qc.invalidateQueries({ queryKey: chave });
        return false;
      }
    });
    fila.current = vez;
    return vez;
  };

  return (
    <div className="flex flex-col gap-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <Segmentos
          rotulo="Decisões"
          opcoes={[
            { valor: "nomes", rotulo: `Nomes (${imp.pendencias.nomes})` },
            { valor: "linhas", rotulo: `Linhas (${pendLinhas})` },
            { valor: "repetidas", rotulo: `Repetidas (${repetidas.length})` },
          ]}
          valor={aba}
          aoMudar={setAba}
        />
        <p className="text-sm text-texto-suave">Cada decisão é gravada na hora: dá para sair e continuar depois.</p>
      </div>
      {aba === "nomes" ? (
        <DecisoesNomes nomes={imp.nomes} gravar={gravar} />
      ) : aba === "linhas" ? (
        <DecisoesLinhas imp={imp} gravar={gravar} />
      ) : (
        <DecisoesRepetidas linhas={repetidas} gravar={gravar} />
      )}
      <div className="flex flex-wrap items-center justify-end gap-2">
        <Botao variante="fantasma" onClick={aoVoltar}>
          Voltar à análise
        </Botao>
        <Botao onClick={aoSeguir} disabled={pendentes > 0}>
          {pendentes === 1 ? "Falta 1 decisão" : pendentes > 1 ? `Faltam ${pendentes} decisões` : "Ver a prévia"}
        </Botao>
      </div>
    </div>
  );
}

function DecisoesNomes({ nomes, gravar }: { nomes: NomeImportado[]; gravar: Gravar }) {
  const lista = useRef<HTMLUListElement>(null);
  // Os mais incertos primeiro (sem nenhuma sugestão, depois os com menos); a ordem é fixada ao abrir, para nada pular de
  // lugar enquanto se decide.
  const [ordem] = useState(() =>
    nomes
      .filter((n) => n.situacao !== "reconhecido")
      .sort((a, b) => Number(!!a.decisao) - Number(!!b.decisao) || a.sugestoes.length - b.sugestoes.length || a.nome.localeCompare(b.nome))
      .map((n) => n.nome_busca),
  );
  const ordenados = ordem.map((c) => nomes.find((n) => n.nome_busca === c)).filter((n): n is NomeImportado => !!n);
  const reconhecidos = nomes.filter((n) => n.situacao === "reconhecido").length;

  function proximo(busca: string) {
    const i = ordenados.findIndex((n) => n.nome_busca === busca);
    const prox = ordenados.slice(i + 1).find((n) => !n.decisao) ?? ordenados.find((n) => !n.decisao && n.nome_busca !== busca);
    if (prox) requestAnimationFrame(() => lista.current?.querySelector<HTMLElement>(`[data-nome="${CSS.escape(prox.nome_busca)}"]`)?.focus());
  }

  if (ordenados.length === 0) return <Vazio>Todos os nomes casaram com pessoas cadastradas.</Vazio>;
  return (
    <Cartao>
      <p className="text-sm text-texto-suave">
        {reconhecidos > 0 && `${plural(reconhecidos, "nome casou", "nomes casaram")} sozinhos. `}
        Teclas no item: <Kbd>1</Kbd> <Kbd>2</Kbd> escolhem a sugestão, <Kbd>N</Kbd> cria pessoa externa, <Kbd>I</Kbd> ignora as linhas.
      </p>
      <ul ref={lista} className="flex flex-col gap-2">
        {ordenados.map((n) => (
          <ItemNome
            key={n.nome_busca}
            n={n}
            gravar={async (pedido) => {
              if (pedido.nomes?.length) proximo(n.nome_busca);
              return gravar(pedido);
            }}
          />
        ))}
      </ul>
    </Cartao>
  );
}

function ItemNome({ n, gravar }: { n: NomeImportado; gravar: Gravar }) {
  const [outra, setOutra] = useState(false);
  const [externo, setExterno] = useState(false);
  const pessoas = useQuery({ ...consultaPessoas({ visao: "todos" }), enabled: outra });
  const opcoesPessoa = useMemo(
    () => [{ valor: "", rotulo: "Escolha a pessoa" }, ...(pessoas.data ?? []).map((p) => ({ valor: p.id, rotulo: p.apelido ? `${p.nome} (${p.apelido})` : p.nome }))],
    [pessoas.data],
  );
  const d = n.decisao;
  const pessoa = (pessoa_id: string) => void gravar({ nomes: [{ nome_busca: n.nome_busca, acao: "pessoa", pessoa_id }] });
  const ignorar = () => void gravar({ nomes: [{ nome_busca: n.nome_busca, acao: "ignorar" }] });

  function teclas(e: KeyboardEvent<HTMLLIElement>) {
    if (e.target !== e.currentTarget || d) return;
    const k = e.key.toLowerCase();
    const s = /^[1-9]$/.test(k) ? n.sugestoes[Number(k) - 1] : undefined;
    if (s) pessoa(s.id);
    else if (k === "n") setExterno(true);
    else if (k === "i") ignorar();
    else return;
    e.preventDefault();
  }

  return (
    <li
      // biome-ignore lint/a11y/noNoninteractiveTabindex: item com atalhos de teclado (1/2/N/I)
      tabIndex={0}
      data-nome={n.nome_busca}
      onKeyDown={teclas}
      aria-label={`${n.nome}, ${plural(n.linhas, "linha", "linhas")}`}
      className={cn(
        "flex flex-col gap-3 rounded-2xl border border-borda p-4 outline-none focus-visible:border-primaria focus-visible:ring-3 focus-visible:ring-primaria/25",
        d && "border-transparent bg-texto/4",
      )}
    >
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <span className="font-semibold">“{n.nome}”</span>
        <span className="text-sm text-texto-suave">
          {plural(n.linhas, "linha", "linhas")}
          {n.primeira_data && ` · desde ${formatarData(n.primeira_data)}`}
          {n.situacao === "ambiguo" && " · mais de uma pessoa com este nome"}
        </span>
      </div>
      {d ? (
        <div className="flex flex-wrap items-center justify-between gap-2 text-sm">
          <span className="flex items-center gap-2">
            <Check aria-hidden className="size-4 text-sucesso" />
            {d.acao === "pessoa" ? `É ${n.pessoa?.nome ?? "a pessoa escolhida"}` : d.acao === "externo" ? "Criar pessoa externa com este nome" : "Ignorar estas linhas"}
          </span>
          <Botao variante="fantasma" tamanho="pequeno" onClick={() => void gravar({ nomes_desfeitos: [n.nome_busca] })}>
            <Undo2 aria-hidden className="size-3.5" />
            Mudar
          </Botao>
        </div>
      ) : externo ? (
        <FormExterno nome={n.nome} aoCancelar={() => setExterno(false)} aoCriar={(telefone, pix_chave) => gravar({ nomes: [{ nome_busca: n.nome_busca, acao: "externo", telefone, pix_chave }] })} />
      ) : (
        <div className="flex flex-wrap items-center gap-2">
          {n.sugestoes.slice(0, 9).map((s, i) => (
            <Botao key={s.id} variante="secundaria" tamanho="pequeno" onClick={() => pessoa(s.id)}>
              <Kbd>{i + 1}</Kbd>
              {s.nome}
            </Botao>
          ))}
          {n.sugestoes.length === 0 && <span className="text-sm text-texto-suave">Nenhum nome parecido entre as pessoas cadastradas.</span>}
          {outra ? (
            <Seletor rotulo={`Outra pessoa para ${n.nome}`} opcoes={opcoesPessoa} valor="" aoMudar={(id) => id && pessoa(id)} busca className="min-w-56" />
          ) : (
            <Botao variante="fantasma" tamanho="pequeno" onClick={() => setOutra(true)}>
              Outra pessoa…
            </Botao>
          )}
          <Botao variante="fantasma" tamanho="pequeno" onClick={() => setExterno(true)}>
            <Kbd>N</Kbd>
            Criar externo
          </Botao>
          <Botao variante="fantasma" tamanho="pequeno" onClick={ignorar}>
            <Kbd>I</Kbd>
            Ignorar
          </Botao>
        </div>
      )}
    </li>
  );
}

/** O externo precisa de telefone e chave PIX (D31: é por onde o extra é pago); sem eles, ignore o nome ou cadastre antes. */
function FormExterno({ nome, aoCancelar, aoCriar }: { nome: string; aoCancelar: () => void; aoCriar: (telefone: string, pix: string) => Promise<boolean> }) {
  const [telefone, setTelefone] = useState("");
  const [pix, setPix] = useState("");
  const [faltando, setFaltando] = useState(false);
  const [gravando, setGravando] = useState(false);
  return (
    <form
      noValidate
      aria-label={`Criar pessoa externa ${nome}`}
      className="flex flex-col gap-3"
      onSubmit={async (e) => {
        e.preventDefault();
        if (!telefone.trim() || !pix.trim()) return setFaltando(true);
        setGravando(true);
        const ok = await aoCriar(telefone.trim(), pix.trim());
        setGravando(false);
        if (!ok) setFaltando(false);
      }}
    >
      <p className="text-sm text-texto-suave">A pessoa externa “{nome}” é criada ao aplicar. Telefone e chave PIX são obrigatórios.</p>
      <div className="grid gap-3 sm:grid-cols-2">
        <Campo rotulo="Telefone" inputMode="tel" autoComplete="off" value={telefone} onChange={(e) => setTelefone(e.target.value)} erro={faltando && !telefone.trim() ? "Informe o telefone." : undefined} />
        <Campo rotulo="Chave PIX" autoComplete="off" value={pix} onChange={(e) => setPix(e.target.value)} erro={faltando && !pix.trim() ? "Informe a chave PIX." : undefined} />
      </div>
      <div className="flex justify-end gap-2">
        <Botao type="button" variante="fantasma" tamanho="pequeno" onClick={aoCancelar}>
          Voltar
        </Botao>
        <Botao type="submit" tamanho="pequeno" carregando={gravando}>
          Criar externo
        </Botao>
      </div>
    </form>
  );
}

function DecisoesLinhas({ imp, gravar }: { imp: Importacao; gravar: Gravar }) {
  const { data: tipos = [] } = useQuery(consultaTiposOcorrencia);
  const opcoes = useMemo(() => [{ valor: "", rotulo: "Escolha o tipo" }, ...tipos.filter((t) => t.ativo).map((t) => ({ valor: t.id, rotulo: t.nome }))], [tipos]);
  // O conjunto fica fixo desde a abertura (mais as que ficarem pendentes depois), para a linha decidida não sumir da tela.
  const [vistas] = useState(() => new Set(imp.linhas.filter(linhaDecidivel).map((l) => l.n)));
  const linhas = imp.linhas.filter((l) => vistas.has(l.n) || linhaPendente(l));
  const pessoaDe = (l: LinhaImportada) => imp.nomes.find((n) => n.nome_busca === l.nome_busca)?.pessoa ?? null;
  if (linhas.length === 0) return <Vazio>Nenhuma linha pede decisão: todas têm tipo e vínculo na data.</Vazio>;
  return (
    <Cartao>
      <p className="text-sm text-texto-suave">
        Linhas com o evento em branco (escolha o tipo ou ignore) e linhas de alguém sem vínculo naquela data (corrija o cadastro ou ignore).
      </p>
      <ul className="flex flex-col gap-2">
        {linhas.map((l) => {
          const semTipo = !l.tipo_legado;
          const ignorada = l.decisao === "ignorar";
          const pessoa = pessoaDe(l);
          return (
            <li key={l.n} className={cn("flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-borda p-4", !linhaPendente(l) && "border-transparent bg-texto/4")}>
              <span className="flex flex-col">
                <span className="font-medium">
                  {l.data ? formatarData(l.data) : "sem data"} · {l.nome} {l.tipo_legado && `· ${l.tipo_legado}`}
                </span>
                <span className="text-sm text-texto-suave">
                  {l.aba}, linha {l.linha}
                  {l.pendencia === "sem_vinculo" && ` · ${l.motivo ?? "sem vínculo na data"}`}
                </span>
              </span>
              <div className="flex flex-wrap items-center gap-2">
                {semTipo && (
                  <Seletor
                    rotulo={`Tipo da linha ${l.linha}`}
                    opcoes={opcoes}
                    valor={l.tipo_id ?? ""}
                    aoMudar={(id) => void gravar({ linhas: [{ n: l.n, acao: null, tipo_id: id || null }] })}
                    className="min-w-48"
                  />
                )}
                {l.pendencia === "sem_vinculo" && pessoa && (
                  <Link to="/pessoas/$id" params={{ id: pessoa.id }} className="text-sm font-medium text-primaria hover:underline">
                    Abrir a ficha
                  </Link>
                )}
                <Alternar
                  ligado={ignorada}
                  aoClicar={() => void gravar({ linhas: [{ n: l.n, acao: ignorada ? null : "ignorar", tipo_id: semTipo ? (l.tipo_id ?? null) : null }] })}
                >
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

function DecisoesRepetidas({ linhas, gravar }: { linhas: LinhaImportada[]; gravar: Gravar }) {
  if (linhas.length === 0) return <Vazio>Nenhuma linha repetida.</Vazio>;
  return (
    <Cartao>
      <p className="text-sm text-texto-suave">
        Linhas iguais a uma anterior na planilha (mesma aba, data, pessoa e evento). Em geral é digitação repetida: a primeira entra e as repetidas
        ficam de fora, a não ser que você marque.
      </p>
      <ul className="flex flex-col gap-2">
        {linhas.map((l) => {
          const importar = l.decisao === "importar";
          return (
            <li key={l.n} className={cn("flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-borda p-4", !importar && "border-transparent bg-texto/4")}>
              <span className="flex flex-col">
                <span className="font-medium">
                  {l.data && formatarData(l.data)} · {l.nome} · {l.tipo_legado ?? "sem tipo"}
                </span>
                <span className="text-sm text-texto-suave">
                  {l.aba}, linha {l.linha} · {importar ? "entra também" : "fica de fora"}
                </span>
              </span>
              <Alternar ligado={importar} aoClicar={() => void gravar({ linhas: [{ n: l.n, acao: importar ? null : "importar", tipo_id: null }] })}>
                Importar também
              </Alternar>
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

type LinhaContagem = { chave: string; legado: string | null; tipo: string | null; novas: number; iguais: number };

function TabelaContagens({ linhas, rotulo, rotuloNovas }: { linhas: LinhaContagem[]; rotulo: string; rotuloNovas: string }) {
  const soma = (k: "novas" | "iguais") => linhas.reduce((t, l) => t + l[k], 0);
  return (
    <table aria-label={rotulo} className="w-full text-sm">
      <thead>
        <tr className="text-left text-xs tracking-wide text-texto-fraco uppercase">
          <th className="pb-2 font-semibold">Na planilha</th>
          <th className="pb-2 font-semibold">No ZERIS</th>
          <th className="pb-2 text-right font-semibold">{rotuloNovas}</th>
          <th className="pb-2 text-right font-semibold">Já no ZERIS</th>
        </tr>
      </thead>
      <tbody className="divide-y divide-texto/6 tabular-nums">
        {linhas.map((t) => (
          <tr key={t.chave}>
            <td className="py-2">{t.legado ?? <span className="text-texto-fraco">(em branco; tipo escolhido)</span>}</td>
            <td className="py-2">{t.tipo ?? "—"}</td>
            <td className="py-2 text-right font-medium">{t.novas}</td>
            <td className="py-2 text-right text-texto-suave">{t.iguais}</td>
          </tr>
        ))}
      </tbody>
      <tfoot className="border-t border-borda font-semibold tabular-nums">
        <tr>
          <td className="pt-2" colSpan={2}>
            Total
          </td>
          <td className="pt-2 text-right">{soma("novas")}</td>
          <td className="pt-2 text-right">{soma("iguais")}</td>
        </tr>
      </tfoot>
    </table>
  );
}

function EtapaPrevia({ imp, aoVoltar }: { imp: Importacao; aoVoltar: () => void }) {
  const qc = useQueryClient();
  const [confirmando, setConfirmando] = useState(false);
  const [pago, setPago] = useState<boolean | null>(null);
  const chave = useRef(crypto.randomUUID());
  const aplicar = useMutation({
    mutationFn: () => aplicarImportacao(imp.id, imp.versao, imp.resumo.pago_sem_data > 0 ? pago : null, chave.current),
    onSuccess: (i) => {
      setConfirmando(false);
      qc.setQueryData(chavesImportacao.uma(imp.id), i);
      void qc.invalidateQueries({ queryKey: chavesImportacao.abertas });
      void qc.invalidateQueries({ queryKey: ["ocorrencias"] });
      void qc.invalidateQueries({ queryKey: ["pessoas"] });
    },
  });
  const r = imp.resumo;
  const faltaPago = r.pago_sem_data > 0 && pago === null;
  const contagens = imp.por_tipo.map((t) => ({ chave: `${t.tipo_legado}|${t.tipo_nome}`, legado: t.tipo_legado ?? null, tipo: t.tipo_nome ?? null, novas: t.novas, iguais: t.iguais }));

  return (
    <div className="flex flex-col gap-5">
      <div className="grid gap-5 lg:grid-cols-5">
        <Cartao titulo="O que será gravado" className="lg:col-span-3">
          <TabelaContagens linhas={contagens} rotulo="Contagens por tipo" rotuloNovas="Novas" />
          <p className="text-sm text-texto-suave">
            {[
              r.ignoradas > 0 && `${plural(r.ignoradas, "linha ignorada", "linhas ignoradas")} por decisão ou repetição`,
              r.erros > 0 && `${plural(r.erros, "linha", "linhas")} com erro ficam de fora`,
              r.externos_a_criar > 0 && `${plural(r.externos_a_criar, "pessoa externa será criada", "pessoas externas serão criadas")}`,
            ]
              .filter(Boolean)
              .join(" · ")}
          </p>
          {imp.por_competencia.length > 0 && (
            <p className="text-sm text-texto-suave">Novas por mês: {imp.por_competencia.map((c) => `${rotuloCompetencia(c.competencia)} ${c.novas}`).join(" · ")}</p>
          )}
        </Cartao>
        <Cartao titulo="Para confirmar" className="lg:col-span-2">
          {imp.hipoteses.length > 0 && (
            <ul className="flex list-disc flex-col gap-1 pl-5 text-sm">
              {imp.hipoteses.map((h) => (
                <li key={h}>{h}</li>
              ))}
            </ul>
          )}
          {r.pago_sem_data > 0 && (
            <>
              {/* O texto da hipótese vem do servidor (acima); aqui, só a resposta, que vai junto com o aplicar. */}
              <p className="text-sm font-medium">
                Coluna Pago ({plural(r.pago_sem_data, "extra marcado", "extras marcados")} com 1):
              </p>
              <div role="group" aria-label="O que fazer com a coluna Pago" className="flex flex-col gap-2">
                <Alternar ligado={pago === true} aoClicar={() => setPago(true)}>
                  Registrar como pagos, sem data
                </Alternar>
                <Alternar ligado={pago === false} aoClicar={() => setPago(false)}>
                  Não registrar o pagamento
                </Alternar>
              </div>
            </>
          )}
          {imp.hipoteses.length === 0 && r.pago_sem_data === 0 && <p className="text-sm text-texto-suave">Nada a confirmar.</p>}
        </Cartao>
      </div>
      <div className="flex flex-wrap items-center justify-end gap-2">
        <Botao variante="fantasma" onClick={aoVoltar}>
          Voltar às decisões
        </Botao>
        <Botao onClick={() => setConfirmando(true)} disabled={!imp.pode_aplicar || faltaPago || r.novas === 0}>
          {r.novas === 0 ? "Nada novo para gravar" : faltaPago ? "Confirme a coluna Pago" : `Aplicar ${plural(r.novas, "ocorrência", "ocorrências")}`}
        </Botao>
      </div>
      <Dialogo aberto={confirmando} aoFechar={() => setConfirmando(false)} titulo={`Aplicar ${plural(r.novas, "ocorrência", "ocorrências")}?`} className="md:w-md">
        <div className="flex flex-col gap-4">
          <p className="text-texto-suave">
            Tudo é gravado de uma vez: ou entra a importação inteira, ou nada. O servidor guarda uma cópia do banco antes, e dá para desfazer pelo
            relatório. Reenviar o mesmo arquivo depois não duplica nada.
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

function EtapaRelatorio({ imp }: { imp: Importacao }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const [baixando, setBaixando] = useState(false);
  const [desfazendo, setDesfazendo] = useState(false);
  const desfazer = useMutation({
    mutationFn: () => desfazerImportacao(imp.id),
    onSuccess: () => {
      setDesfazendo(false);
      void qc.invalidateQueries({ queryKey: chavesImportacao.todas });
      void qc.invalidateQueries({ queryKey: ["ocorrencias"] });
    },
  });
  const r = imp.resumo;
  // O relatório conta o que de fato entrou: as linhas "importada" (e as iguais, que já estavam), por tipo e por mês.
  const contagens = useMemo(() => {
    const m = new Map<string, LinhaContagem>();
    for (const l of imp.linhas) {
      if (l.situacao !== "importada" && l.situacao !== "igual") continue;
      const chave = `${l.tipo_legado}|${l.tipo_nome}`;
      const c = m.get(chave) ?? { chave, legado: l.tipo_legado ?? null, tipo: l.tipo_nome ?? null, novas: 0, iguais: 0 };
      if (l.situacao === "igual") c.iguais++;
      else c.novas++;
      m.set(chave, c);
    }
    return [...m.values()];
  }, [imp.linhas]);
  const porMes = useMemo(() => {
    const m = new Map<string, number>();
    for (const l of imp.linhas) if (l.situacao === "importada" && l.data) m.set(l.data.slice(0, 7), (m.get(l.data.slice(0, 7)) ?? 0) + 1);
    return [...m].sort(([a], [b]) => a.localeCompare(b));
  }, [imp.linhas]);

  return (
    <div className="grid gap-5 lg:grid-cols-5">
      <Cartao titulo="Importação aplicada" className="lg:col-span-3">
        <p className="text-sm text-texto-suave">
          {[imp.nome_arquivo, imp.aplicado_em && formatarDataHora(imp.aplicado_em), imp.aplicado_por].filter(Boolean).join(" · ")}
        </p>
        <p className="font-display text-2xl font-semibold tabular-nums">
          {plural(r.importadas, "importada", "importadas")}, {plural(r.iguais, "igual", "iguais")}
          {r.ignoradas > 0 && `, ${plural(r.ignoradas, "ignorada", "ignoradas")}`}
          {r.erros > 0 && `, ${r.erros} com erro`}
        </p>
        <TabelaContagens linhas={contagens} rotulo="Relatório por tipo" rotuloNovas="Importadas" />
        {imp.pago_sem_data != null && (
          <p className="text-sm text-texto-suave">
            Coluna Pago: {imp.pago_sem_data ? "extras marcados registrados como pagos, sem data." : "pagamento dos extras não registrado."}
          </p>
        )}
        <div className="flex flex-wrap gap-2">
          <Botao
            variante="secundaria"
            carregando={baixando}
            onClick={() => {
              setBaixando(true);
              baixarRelatorio(imp.id)
                .then(({ arquivo, nome }) => salvarArquivo(arquivo, nome))
                .catch((e) => avisar(mensagemDeErro(e) ?? "Não foi possível baixar o relatório.", "perigo"))
                .finally(() => setBaixando(false));
            }}
          >
            <Download aria-hidden className="size-4" />
            Baixar relatório (CSV)
          </Botao>
          <Botao variante="fantasma" onClick={() => setDesfazendo(true)}>
            <Undo2 aria-hidden className="size-4" />
            Desfazer a importação
          </Botao>
        </div>
      </Cartao>
      {porMes.length > 0 && (
        <Cartao titulo="Conferir na grade" className="lg:col-span-2">
          <ul className="flex flex-col gap-1">
            {porMes.map(([competencia, n]) => (
              <li key={competencia}>
                <Link
                  to="/ocorrencias"
                  search={{ competencia } as never}
                  className="flex items-center justify-between rounded-xl px-3 py-2 transition-colors hover:bg-texto/6"
                >
                  <span>{rotuloCompetencia(competencia)}</span>
                  <span className="text-sm text-texto-suave tabular-nums">{plural(n, "importada", "importadas")}</span>
                </Link>
              </li>
            ))}
          </ul>
        </Cartao>
      )}
      <Dialogo aberto={desfazendo} aoFechar={() => setDesfazendo(false)} titulo="Desfazer esta importação?" className="md:w-md">
        <div className="flex flex-col gap-4">
          <p className="text-texto-suave">
            As {plural(r.importadas, "ocorrência importada sai", "ocorrências importadas saem")} da grade (fica o registro na auditoria). As pessoas
            externas criadas continuam cadastradas. Depois, o mesmo arquivo pode ser enviado de novo.
          </p>
          {desfazer.isError && <Aviso tom="perigo">{mensagemDeErro(desfazer.error)}</Aviso>}
          <div className="flex justify-end gap-2">
            <Botao variante="fantasma" onClick={() => setDesfazendo(false)}>
              Voltar
            </Botao>
            <Botao variante="perigo" carregando={desfazer.isPending} onClick={() => desfazer.mutate()}>
              Desfazer
            </Botao>
          </div>
        </div>
      </Dialogo>
    </div>
  );
}
