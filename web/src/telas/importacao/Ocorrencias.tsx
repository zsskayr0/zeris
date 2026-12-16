// Importar ocorrências pelo modelo do ZERIS (D51): arquivo → análise → decisões → prévia → aplicar → relatório. O
// servidor lê o arquivo, casa pessoas, tipos e fornecedores e recalcula a prévia a cada leitura (`ImportacaoVista`); a
// tela mostra e manda as decisões, gravadas na hora: dá para parar e voltar (a importação fica na URL e em "Em andamento").
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate, useSearch } from "@tanstack/react-router";
import { ArrowLeft, Check, CircleAlert, Download, FileSpreadsheet, Undo2 } from "lucide-react";
import { type KeyboardEvent, type ReactNode, useMemo, useRef, useState } from "react";
import { ErroApi } from "@/api/cliente";
import { salvarArquivo } from "@/api/exportacao";
import { consultaTiposOcorrencia } from "@/api/ficha";
import {
  aplicarImportacao,
  baixarModelo,
  baixarRelatorio,
  cancelarImportacao,
  chavesImportacao,
  consultaImportacao,
  consultaImportacoesAbertas,
  decidirImportacao,
  desfazerImportacao,
  enviarOcorrencias,
  type FornecedorImportado,
  type Importacao,
  type LinhaImportada,
  type ModalidadeExtra,
  type PedidoDecisoes,
  type PessoaImportada,
  type TipoImportado,
} from "@/api/importacao";
import { consultaFornecedores, MODALIDADES } from "@/api/ocorrencias";
import { consultaPessoas } from "@/api/pessoas";
import { AreaArquivo } from "@/componentes/ui/arquivo";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Botao } from "@/componentes/ui/botao";
import { Dialogo } from "@/componentes/ui/dialogo";
import { Interruptor } from "@/componentes/ui/interruptor";
import { Segmentos } from "@/componentes/ui/segmentos";
import { Seletor } from "@/componentes/ui/seletor";
import { formatarData } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { formatarDataHora } from "@/lib/formato";
import { cn } from "@/lib/utils";
import { rotuloCompetencia, somarCompetencia } from "@/telas/ocorrencias/entrada";

type Etapa = "decisoes" | "previa";
export type BuscaImportacao = { lote?: string | undefined; etapa?: Etapa | undefined };

const ARQUIVOS = ".xlsx,.csv,application/vnd.openxmlformats-officedocument.spreadsheetml.sheet,text/csv";
const ETAPAS = ["Arquivo", "Análise", "Decisões", "Prévia", "Relatório"] as const;
const plural = (n: number, um: string, muitos: string) => `${n} ${n === 1 ? um : muitos}`;
/** Linhas em data sem vínculo não são decisão: ficam de fora, com aviso. */
const decisoesPendentes = ({ pendencias: p }: Importacao) => p.pessoas + p.tipos + p.fornecedores + p.sem_modalidade;
const quem = (l: LinhaImportada) => l.pessoa_texto ?? l.fornecedor_texto ?? "sem pessoa";
const proibido = (e: unknown) => e instanceof ErroApi && e.status === 403;

export function TelaImportarOcorrencias() {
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
        <h1 className="text-3xl font-bold tracking-tight">Importar ocorrências</h1>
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
    mutationFn: enviarOcorrencias,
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
      <Cartao titulo="Arquivo" className="lg:col-span-3">
        <AreaArquivo
          accept={ARQUIVOS}
          icone={FileSpreadsheet}
          rotuloBotao="Escolher o arquivo"
          recusa="Envie um arquivo .xlsx ou .csv."
          textoArraste="Arraste o arquivo para cá ou"
          textoSoltar="Solte para enviar."
          desativado={enviar.isPending}
          aoEscolher={(a) => {
            enviar.reset();
            enviar.mutate(a);
          }}
        />
        {enviar.isPending && <p className="text-sm text-texto-suave">Enviando e analisando…</p>}
        {enviar.isError && <Aviso tom="perigo">{mensagemDeErro(enviar.error)}</Aviso>}
        <div className="flex flex-wrap gap-2">
          <Modelo formato="xlsx" />
          <Modelo formato="csv" />
        </div>
        <p className="text-sm text-texto-suave">Obrigatórias: Pessoa, Tipo, Início. Opcionais: Fim, Horas, Observação, Modalidade, Pago, Fornecedor.</p>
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

function Modelo({ formato }: { formato: "xlsx" | "csv" }) {
  const avisar = useAvisar();
  return (
    <Botao
      variante="fantasma"
      tamanho="pequeno"
      onClick={() =>
        void baixarModelo(formato)
          .then(({ arquivo, nome }) => salvarArquivo(arquivo, nome))
          .catch((e) => avisar(mensagemDeErro(e) ?? "Não foi possível baixar o modelo.", "perigo"))
      }
    >
      <Download aria-hidden className="size-4" />
      Baixar modelo ({formato.toUpperCase()})
    </Botao>
  );
}

// ---------- 2. análise ----------

function EtapaAnalise({ imp, aoSeguir }: { imp: Importacao; aoSeguir: (etapa: Etapa) => void }) {
  const pend = decisoesPendentes(imp);
  const fora = imp.linhas.filter((l) => l.situacao === "erro" || (l.situacao === "ignorada" && !l.repetida));
  const r = imp.resumo;
  const p = imp.pendencias;
  return (
    <div className="flex flex-col gap-5">
      {imp.avisos.map((a) => (
        <Aviso key={a} tom="aviso">
          {a}
        </Aviso>
      ))}
      <div className="grid gap-5 lg:grid-cols-2">
        <Cartao titulo="O que foi lido">
          <dl className="grid grid-cols-3 gap-x-6 gap-y-2 text-sm">
            <dt className="text-texto-suave">Arquivo</dt>
            <dd className="col-span-2 font-medium break-all">{imp.nome_arquivo}</dd>
            <dt className="text-texto-suave">Total de linhas</dt>
            <dd className="col-span-2 tabular-nums">{r.total}</dd>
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
        </Cartao>
        <Cartao titulo="Tipos do arquivo">
          <table className="w-full text-sm">
            <thead>
              <tr className="text-left text-xs tracking-wide text-texto-fraco uppercase">
                <th className="pb-2 font-semibold">No arquivo</th>
                <th className="pb-2 font-semibold">No ZERIS</th>
                <th className="pb-2 text-right font-semibold">Linhas</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-texto/6">
              {imp.tipos.map((t) => (
                <tr key={t.chave}>
                  <td className="py-2">{t.texto}</td>
                  <td className="py-2">{t.tipo_nome ?? <span className="text-aviso">não reconhecido</span>}</td>
                  <td className="py-2 text-right tabular-nums">{t.linhas}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </Cartao>
      </div>
      {fora.length > 0 && (
        <Cartao titulo="Linhas que não entram">
          <ul className="flex flex-col gap-1 text-sm">
            {fora.map((l) => (
              <li key={l.n}>
                {/* Alguns motivos do servidor já começam pelo nome. */}
                Linha {l.linha} · {!l.motivo?.startsWith(quem(l)) && `${quem(l)}: `}
                {l.motivo ?? "linha incompleta"}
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
                ? "Nada para decidir."
                : [
                    p.pessoas && plural(p.pessoas, "pessoa não reconhecida", "pessoas não reconhecidas"),
                    p.tipos && plural(p.tipos, "tipo desconhecido", "tipos desconhecidos"),
                    p.fornecedores && plural(p.fornecedores, "fornecedor desconhecido", "fornecedores desconhecidos"),
                    p.sem_modalidade && plural(p.sem_modalidade, "extra sem modalidade", "extras sem modalidade"),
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

type Aba = "pessoas" | "tipos" | "fornecedores" | "modalidade" | "repetidas";
type Gravar = (pedido: Omit<PedidoDecisoes, "versao">) => Promise<boolean>;

function EtapaDecisoes({ imp, aoVoltar, aoSeguir }: { imp: Importacao; aoVoltar: () => void; aoSeguir: () => void }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const fila = useRef<Promise<unknown>>(Promise.resolve());
  const p = imp.pendencias;
  const repetidas = imp.linhas.filter((l) => l.repetida);
  const abas = [
    { valor: "pessoas" as const, rotulo: "Pessoas", n: p.pessoas },
    { valor: "tipos" as const, rotulo: "Tipos", n: p.tipos },
    { valor: "fornecedores" as const, rotulo: "Fornecedores", n: p.fornecedores },
    { valor: "modalidade" as const, rotulo: "Modalidade", n: p.sem_modalidade },
    { valor: "repetidas" as const, rotulo: "Repetidas", n: repetidas.length },
  ];
  const [aba, setAba] = useState<Aba>(() => abas.find((a) => a.n > 0)?.valor ?? "pessoas");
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
        <Segmentos rotulo="Decisões" opcoes={abas.map((a) => ({ valor: a.valor, rotulo: `${a.rotulo} (${a.n})` }))} valor={aba} aoMudar={setAba} />
      </div>
      {aba === "pessoas" ? (
        <DecisoesPessoas pessoas={imp.pessoas} gravar={gravar} />
      ) : aba === "tipos" ? (
        <DecisoesTipos tipos={imp.tipos} gravar={gravar} />
      ) : aba === "fornecedores" ? (
        <DecisoesFornecedores fornecedores={imp.fornecedores} gravar={gravar} />
      ) : aba === "modalidade" ? (
        <DecisoesModalidade linhas={imp.linhas} gravar={gravar} />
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

/** O que foi decidido, com o "Mudar" que volta ao automático. */
function Decidido({ children, aoMudar }: { children: ReactNode; aoMudar: () => void }) {
  return (
    <div className="flex flex-wrap items-center justify-between gap-2 text-sm">
      <span className="flex items-center gap-2">
        <Check aria-hidden className="size-4 text-sucesso" />
        <span>{children}</span>
      </span>
      <Botao variante="fantasma" tamanho="pequeno" onClick={aoMudar}>
        <Undo2 aria-hidden className="size-3.5" />
        Mudar
      </Botao>
    </div>
  );
}

const ITEM = "flex flex-col gap-3 rounded-2xl border border-borda p-4";

function DecisoesPessoas({ pessoas, gravar }: { pessoas: PessoaImportada[]; gravar: Gravar }) {
  const lista = useRef<HTMLUListElement>(null);
  // Os mais incertos primeiro; a ordem é fixada ao abrir, para nada pular de lugar enquanto se decide.
  const [ordem] = useState(() =>
    pessoas
      .filter((n) => n.situacao !== "reconhecida")
      .sort((a, b) => Number(!!a.decisao) - Number(!!b.decisao) || a.sugestoes.length - b.sugestoes.length || a.texto.localeCompare(b.texto))
      .map((n) => n.chave),
  );
  const ordenadas = ordem.map((c) => pessoas.find((n) => n.chave === c)).filter((n): n is PessoaImportada => !!n);

  function proxima(chave: string) {
    const i = ordenadas.findIndex((n) => n.chave === chave);
    const prox = ordenadas.slice(i + 1).find((n) => !n.decisao) ?? ordenadas.find((n) => !n.decisao && n.chave !== chave);
    if (prox) requestAnimationFrame(() => lista.current?.querySelector<HTMLElement>(`[data-chave="${CSS.escape(prox.chave)}"]`)?.focus());
  }

  if (ordenadas.length === 0) return <Vazio>Todas as pessoas foram reconhecidas.</Vazio>;
  return (
    <Cartao>
      <p className="text-sm text-texto-suave">Quem não está no cadastro pode ser cadastrado em Pessoas antes de aplicar.</p>
      <ul ref={lista} className="flex flex-col gap-2">
        {ordenadas.map((n) => (
          <ItemPessoa
            key={n.chave}
            n={n}
            gravar={(pedido) => {
              if (pedido.pessoas?.length) proxima(n.chave);
              return gravar(pedido);
            }}
          />
        ))}
      </ul>
    </Cartao>
  );
}

function ItemPessoa({ n, gravar }: { n: PessoaImportada; gravar: Gravar }) {
  const [outra, setOutra] = useState(false);
  const pessoas = useQuery({ ...consultaPessoas({ visao: "todos" }), enabled: outra });
  const opcoes = useMemo(
    () => [{ valor: "", rotulo: "Escolha a pessoa" }, ...(pessoas.data ?? []).map((p) => ({ valor: p.id, rotulo: p.apelido ? `${p.nome} (${p.apelido})` : p.nome }))],
    [pessoas.data],
  );
  const d = n.decisao;
  const escolher = (pessoa_id: string) => void gravar({ pessoas: [{ chave: n.chave, acao: "pessoa", pessoa_id }] });
  const ignorar = () => void gravar({ pessoas: [{ chave: n.chave, acao: "ignorar" }] });

  function teclas(e: KeyboardEvent<HTMLLIElement>) {
    if (e.target !== e.currentTarget || d) return;
    const k = e.key.toLowerCase();
    const s = /^[1-9]$/.test(k) ? n.sugestoes[Number(k) - 1] : undefined;
    if (s) escolher(s.id);
    else if (k === "i") ignorar();
    else return;
    e.preventDefault();
  }

  return (
    <li
      // biome-ignore lint/a11y/noNoninteractiveTabindex: item com atalhos de teclado (1-9 e I)
      tabIndex={0}
      data-chave={n.chave}
      onKeyDown={teclas}
      aria-label={`${n.texto}, ${plural(n.linhas, "linha", "linhas")}`}
      className={cn(ITEM, "outline-none focus-visible:border-primaria focus-visible:ring-3 focus-visible:ring-primaria/25", d && "border-transparent bg-texto/4")}
    >
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <span className="font-semibold">“{n.texto}”</span>
        <span className="text-sm text-texto-suave">
          {plural(n.linhas, "linha", "linhas")}
          {n.primeira_data && ` · desde ${formatarData(n.primeira_data)}`}
          {n.situacao === "ambigua" && " · mais de uma pessoa"}
        </span>
      </div>
      {d ? (
        <Decidido aoMudar={() => void gravar({ pessoas_desfeitas: [n.chave] })}>{d.acao === "pessoa" ? `É ${n.pessoa?.nome ?? "a pessoa escolhida"}` : "Ignorar estas linhas"}</Decidido>
      ) : (
        <div className="flex flex-wrap items-center gap-2">
          {n.sugestoes.slice(0, 9).map((s, i) => (
            <Botao key={s.id} variante="secundaria" tamanho="pequeno" onClick={() => escolher(s.id)} aria-keyshortcuts={String(i + 1)}>
              {s.nome}
            </Botao>
          ))}
          {outra ? (
            <Seletor rotulo={`Outra pessoa para ${n.texto}`} opcoes={opcoes} valor="" aoMudar={(id) => id && escolher(id)} busca className="min-w-56" />
          ) : (
            <Botao variante="fantasma" tamanho="pequeno" onClick={() => setOutra(true)}>
              Outra pessoa…
            </Botao>
          )}
          <Botao variante="fantasma" tamanho="pequeno" onClick={ignorar} aria-keyshortcuts="I">
            Ignorar
          </Botao>
        </div>
      )}
    </li>
  );
}

function DecisoesTipos({ tipos, gravar }: { tipos: TipoImportado[]; gravar: Gravar }) {
  const { data: cadastrados = [] } = useQuery(consultaTiposOcorrencia);
  const opcoes = useMemo(() => [{ valor: "", rotulo: "Escolha o tipo" }, ...cadastrados.filter((t) => t.ativo).map((t) => ({ valor: t.id, rotulo: t.nome }))], [cadastrados]);
  const lista = tipos.filter((t) => !t.tipo_id || t.decidido);
  if (lista.length === 0) return <Vazio>Todos os tipos foram reconhecidos.</Vazio>;
  return (
    <Cartao>
      <ul className="flex flex-col gap-2">
        {lista.map((t) => (
          <li key={t.chave} className={cn(ITEM, t.tipo_id && "border-transparent bg-texto/4")}>
            <span className="font-semibold">
              “{t.texto}” <span className="text-sm font-normal text-texto-suave">· {plural(t.linhas, "linha", "linhas")}</span>
            </span>
            {t.tipo_id ? (
              <Decidido aoMudar={() => void gravar({ tipos_desfeitos: [t.chave] })}>É {t.tipo_nome}</Decidido>
            ) : (
              <Seletor rotulo={`Tipo para ${t.texto}`} opcoes={opcoes} valor="" aoMudar={(id) => id && void gravar({ tipos: [{ chave: t.chave, tipo_id: id }] })} className="min-w-56 self-start" />
            )}
          </li>
        ))}
      </ul>
    </Cartao>
  );
}

function DecisoesFornecedores({ fornecedores, gravar }: { fornecedores: FornecedorImportado[]; gravar: Gravar }) {
  const { data: cadastrados = [] } = useQuery(consultaFornecedores);
  const opcoes = useMemo(() => [{ valor: "", rotulo: "Escolha o fornecedor" }, ...cadastrados.filter((f) => f.ativo).map((f) => ({ valor: f.id, rotulo: f.nome }))], [cadastrados]);
  const lista = fornecedores.filter((f) => !f.fornecedor_id || f.decidido);
  if (lista.length === 0) return <Vazio>Todos os fornecedores foram reconhecidos.</Vazio>;
  return (
    <Cartao>
      <p className="text-sm text-texto-suave">Fornecedor novo é cadastrado nas configurações de Ocorrências.</p>
      <ul className="flex flex-col gap-2">
        {lista.map((f) => (
          <li key={f.chave} className={cn(ITEM, f.fornecedor_id && "border-transparent bg-texto/4")}>
            <span className="font-semibold">
              “{f.texto}” <span className="text-sm font-normal text-texto-suave">· {plural(f.linhas, "linha", "linhas")}</span>
            </span>
            {f.fornecedor_id ? (
              <Decidido aoMudar={() => void gravar({ fornecedores_desfeitos: [f.chave] })}>É {f.fornecedor_nome}</Decidido>
            ) : (
              <Seletor
                rotulo={`Fornecedor para ${f.texto}`}
                opcoes={opcoes}
                valor=""
                aoMudar={(id) => id && void gravar({ fornecedores: [{ chave: f.chave, fornecedor_id: id }] })}
                className="min-w-56 self-start"
              />
            )}
          </li>
        ))}
      </ul>
    </Cartao>
  );
}

function DecisoesModalidade({ linhas, gravar }: { linhas: LinhaImportada[]; gravar: Gravar }) {
  const pede = (l: LinhaImportada) => l.pendencia === "sem_modalidade";
  // O conjunto fica fixo desde a abertura, para a linha decidida não sumir da tela.
  const [vistas] = useState(() => new Set(linhas.filter(pede).map((l) => l.n)));
  const lista = linhas.filter((l) => vistas.has(l.n) || pede(l));
  const opcoes = useMemo(() => [{ valor: "", rotulo: "Escolha a modalidade" }, ...MODALIDADES.map((m) => ({ valor: m.valor as string, rotulo: m.rotulo }))], []);
  if (lista.length === 0) return <Vazio>Nenhum extra sem modalidade.</Vazio>;
  return (
    <Cartao>
      <ul className="flex flex-col gap-2">
        {lista.map((l) => {
          const ignorada = l.decisao === "ignorar";
          return (
            <li key={l.n} className={cn("flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-borda p-4", !pede(l) && "border-transparent bg-texto/4")}>
              <span className="flex flex-col">
                <span className="font-medium">
                  {l.inicio ? formatarData(l.inicio) : "sem data"} · {quem(l)} · {l.tipo_nome ?? l.tipo_texto}
                </span>
                <span className="text-sm text-texto-suave">
                  Linha {l.linha}
                  {pede(l) && l.motivo && ` · ${l.motivo}`}
                </span>
              </span>
              <div className="flex flex-wrap items-center gap-2">
                <Seletor
                  rotulo={`Modalidade da linha ${l.linha}`}
                  opcoes={opcoes}
                  valor={l.modalidade ?? ""}
                  aoMudar={(m) => m && void gravar({ linhas: [{ n: l.n, acao: null, modalidade: m as ModalidadeExtra }] })}
                  className="min-w-52"
                />
                <Alternar ligado={ignorada} aoClicar={() => void gravar({ linhas: [{ n: l.n, acao: ignorada ? null : "ignorar", modalidade: l.modalidade ?? null }] })}>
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
      <p className="text-sm text-texto-suave">A primeira entra; as repetidas ficam de fora, a não ser que você marque.</p>
      <ul className="flex flex-col gap-2">
        {linhas.map((l) => {
          const importar = l.decisao === "importar";
          return (
            <li key={l.n} className={cn("flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-borda p-4", !importar && "border-transparent bg-texto/4")}>
              <span className="flex flex-col">
                <span className="font-medium">
                  {l.inicio && formatarData(l.inicio)} · {quem(l)} · {l.tipo_nome ?? l.tipo_texto}
                </span>
                <span className="text-sm text-texto-suave">
                  Linha {l.linha} · {importar ? "entra também" : "fica de fora"}
                </span>
              </span>
              <Alternar ligado={importar} aoClicar={() => void gravar({ linhas: [{ n: l.n, acao: importar ? null : "importar", modalidade: l.modalidade ?? null }] })}>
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

const Vazio = ({ children }: { children: ReactNode }) => (
  <Cartao>
    <p className="flex items-center gap-2 text-texto-suave">
      <Check aria-hidden className="size-4 text-sucesso" />
      {children}
    </p>
  </Cartao>
);

// ---------- 4. prévia e aplicar ----------

type LinhaContagem = { tipo: string; novas: number; iguais: number };

function TabelaContagens({ linhas, rotulo, rotuloNovas }: { linhas: LinhaContagem[]; rotulo: string; rotuloNovas: string }) {
  const soma = (k: "novas" | "iguais") => linhas.reduce((t, l) => t + l[k], 0);
  return (
    <table aria-label={rotulo} className="w-full text-sm">
      <thead>
        <tr className="text-left text-xs tracking-wide text-texto-fraco uppercase">
          <th className="pb-2 font-semibold">Tipo</th>
          <th className="pb-2 text-right font-semibold">{rotuloNovas}</th>
          <th className="pb-2 text-right font-semibold">Já no ZERIS</th>
        </tr>
      </thead>
      <tbody className="divide-y divide-texto/6 tabular-nums">
        {linhas.map((t) => (
          <tr key={t.tipo}>
            <td className="py-2">{t.tipo}</td>
            <td className="py-2 text-right font-medium">{t.novas}</td>
            <td className="py-2 text-right text-texto-suave">{t.iguais}</td>
          </tr>
        ))}
      </tbody>
      <tfoot className="border-t border-borda font-semibold tabular-nums">
        <tr>
          <td className="pt-2">Total</td>
          <td className="pt-2 text-right">{soma("novas")}</td>
          <td className="pt-2 text-right">{soma("iguais")}</td>
        </tr>
      </tfoot>
    </table>
  );
}

/** Opção de lote (D51): os extras até o mês escolhido entram como pagos. O que a linha diz vale sobre ela. */
function ExtrasPagos({ imp, extras: e }: { imp: Importacao; extras: NonNullable<Importacao["extras"]> }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const gravar = useMutation({
    mutationFn: (extras_pagos: { marcado: boolean; ate: string }) => decidirImportacao(imp.id, { extras_pagos, versao: imp.versao }),
    onSuccess: (i) => qc.setQueryData(chavesImportacao.uma(imp.id), i),
    onError: (x) => {
      avisar(mensagemDeErro(x) ?? "Não foi possível gravar.", "perigo");
      void qc.invalidateQueries({ queryKey: chavesImportacao.uma(imp.id) });
    },
  });
  // Um ano para a frente e três para trás do padrão.
  const meses = Array.from({ length: 49 }, (_, i) => somarCompetencia(e.padrao, 12 - i));
  if (!meses.includes(e.pagos_ate)) meses.push(e.pagos_ate);
  return (
    <Cartao titulo="Extras" className="lg:col-span-2">
      <div className="flex flex-wrap items-center gap-3">
        <Interruptor rotulo="Marcar extras antigos como pagos" ligado={e.marcado} aoMudar={(marcado) => gravar.mutate({ marcado, ate: e.pagos_ate })} />
        <span className="text-sm font-medium">Extras até</span>
        <Seletor
          rotulo="Pagos até o mês"
          opcoes={meses.map((m) => ({ valor: m, rotulo: rotuloCompetencia(m) }))}
          valor={e.pagos_ate}
          aoMudar={(ate) => gravar.mutate({ marcado: e.marcado, ate })}
          className="min-w-32"
        />
        <span className="text-sm font-medium">já foram pagos</span>
      </div>
      <p className="text-sm text-texto-suave">Os extras pagos não aparecem como “a pagar” no Livro.</p>
      <p className="text-sm tabular-nums">
        {plural(e.pagos, "entra como pago", "entram como pagos")} · {e.a_pagar} a pagar
      </p>
    </Cartao>
  );
}

function EtapaPrevia({ imp, aoVoltar }: { imp: Importacao; aoVoltar: () => void }) {
  const qc = useQueryClient();
  const [confirmando, setConfirmando] = useState(false);
  const chave = useRef(crypto.randomUUID());
  const aplicar = useMutation({
    mutationFn: () => aplicarImportacao(imp.id, imp.versao, chave.current),
    onSuccess: (i) => {
      setConfirmando(false);
      qc.setQueryData(chavesImportacao.uma(imp.id), i);
      void qc.invalidateQueries({ queryKey: chavesImportacao.abertas });
      void qc.invalidateQueries({ queryKey: ["ocorrencias"] });
      void qc.invalidateQueries({ queryKey: ["pessoas"] });
    },
  });
  const r = imp.resumo;
  const contagens = imp.por_tipo.map((t) => ({ tipo: t.tipo_nome ?? "—", novas: t.novas, iguais: t.iguais }));

  return (
    <div className="flex flex-col gap-5">
      {imp.avisos.map((a) => (
        <Aviso key={a} tom="aviso">
          {a}
        </Aviso>
      ))}
      <div className="grid gap-5 lg:grid-cols-5">
        <Cartao titulo="O que será gravado" className="lg:col-span-3">
          <TabelaContagens linhas={contagens} rotulo="Contagens por tipo" rotuloNovas="Novas" />
          <p className="text-sm text-texto-suave">
            {[r.ignoradas > 0 && plural(r.ignoradas, "linha ignorada", "linhas ignoradas"), r.erros > 0 && `${plural(r.erros, "linha", "linhas")} com erro ficam de fora`]
              .filter(Boolean)
              .join(" · ")}
          </p>
          {imp.por_competencia.length > 0 && (
            <p className="text-sm text-texto-suave">Novas por mês: {imp.por_competencia.map((c) => `${rotuloCompetencia(c.competencia)} ${c.novas}`).join(" · ")}</p>
          )}
        </Cartao>
        {imp.extras && <ExtrasPagos imp={imp} extras={imp.extras} />}
      </div>
      <div className="flex flex-wrap items-center justify-end gap-2">
        <Botao variante="fantasma" onClick={aoVoltar}>
          Voltar às decisões
        </Botao>
        <Botao onClick={() => setConfirmando(true)} disabled={!imp.pode_aplicar}>
          {r.novas === 0 ? "Nada novo para gravar" : `Aplicar ${plural(r.novas, "ocorrência", "ocorrências")}`}
        </Botao>
      </div>
      <Dialogo aberto={confirmando} aoFechar={() => setConfirmando(false)} titulo={`Aplicar ${plural(r.novas, "ocorrência", "ocorrências")}?`} className="md:w-md">
        <div className="flex flex-col gap-4">
          <p className="text-texto-suave">Dá para desfazer depois.</p>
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
      const tipo = l.tipo_nome ?? "—";
      const c = m.get(tipo) ?? { tipo, novas: 0, iguais: 0 };
      if (l.situacao === "igual") c.iguais++;
      else c.novas++;
      m.set(tipo, c);
    }
    return [...m.values()];
  }, [imp.linhas]);
  const porMes = useMemo(() => {
    const m = new Map<string, number>();
    for (const l of imp.linhas) if (l.situacao === "importada" && l.inicio) m.set(l.inicio.slice(0, 7), (m.get(l.inicio.slice(0, 7)) ?? 0) + 1);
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
            As {plural(r.importadas, "ocorrência importada sai", "ocorrências importadas saem")} da grade. Depois, o mesmo
            arquivo pode ser enviado de novo.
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
