// Competência em paralelo (F4, fatia 2; D43): envia a planilha, casa os nomes que sobraram, mapeia a coluna que faltar e
// classifica cada diferença. Os números (e o que é sugestão) vêm do servidor; a tela só mostra e manda a escolha.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate, useSearch } from "@tanstack/react-router";
import { ArrowLeft, Download, FileSpreadsheet } from "lucide-react";
import { useState } from "react";
import { salvarArquivo } from "@/api/exportacao";
import {
  baixarDiferencas,
  casarNome,
  type ClasseDiferenca,
  classificarDiferencas,
  type ComponenteParalelo,
  consultaParalelo,
  enviarPlanilha,
  type ItemClassificacao,
  type LinhaParalelo,
  mapearColuna,
  type ParaleloVista,
  ROTULO_BENEFICIO,
  ROTULO_CLASSE,
} from "@/api/paralelo";
import { consultaPessoas } from "@/api/pessoas";
import { AreaArquivo } from "@/componentes/ui/arquivo";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { Dialogo } from "@/componentes/ui/dialogo";
import { Segmentos } from "@/componentes/ui/segmentos";
import { normalizarBusca, Seletor } from "@/componentes/ui/seletor";
import { formatarData, hoje } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { cn } from "@/lib/utils";
import { SeletorCompetencia } from "@/telas/ocorrencias/Competencia";
import { rotuloCompetencia } from "@/telas/ocorrencias/entrada";
import { Valor } from "@/telas/pagamentos/pecas";

type Fazer = (pedido: () => Promise<ParaleloVista>, ok?: string) => Promise<boolean>;

/** Envia o pedido e troca a vista na tela pela que o servidor devolveu. */
function useMudanca(competencia: string): { fazer: Fazer; ocupado: boolean } {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const [ocupado, setOcupado] = useState(false);
  return {
    ocupado,
    fazer: async (pedido, ok) => {
      setOcupado(true);
      try {
        qc.setQueryData(consultaParalelo(competencia).queryKey, await pedido());
        if (ok) avisar(ok);
        return true;
      } catch (e) {
        avisar(mensagemDeErro(e) ?? "Não foi possível salvar.", "perigo");
        // 409: a diferença mudou desde que a tela foi lida.
        void qc.invalidateQueries({ queryKey: consultaParalelo(competencia).queryKey });
        return false;
      } finally {
        setOcupado(false);
      }
    },
  };
}

export function TelaParalelo() {
  const busca = useSearch({ strict: false }) as { competencia?: string };
  const navigate = useNavigate();
  const competencia = busca.competencia ?? hoje().slice(0, 7);
  const q = useQuery(consultaParalelo(competencia));
  const d = q.data;
  const { fazer, ocupado } = useMudanca(competencia);
  const avisar = useAvisar();

  const enviar = (arquivo: File) => void fazer(() => enviarPlanilha(competencia, arquivo), "Planilha enviada.");
  async function exportar() {
    try {
      const { arquivo, nome } = await baixarDiferencas(competencia);
      salvarArquivo(arquivo, nome);
    } catch (e) {
      avisar(mensagemDeErro(e) ?? "Não foi possível exportar.", "perigo");
    }
  }
  const escolher = {
    accept: ".xlsx",
    recusa: "Envie a planilha em .xlsx.",
    aoEscolher: enviar,
    desativado: ocupado,
    icone: FileSpreadsheet,
    textoArraste: "Arraste a planilha para cá ou",
    textoSoltar: "Solte para enviar.",
  };

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-col gap-2">
        <Link to="/beneficios" search={{ competencia }} className="flex items-center gap-1 self-start text-sm font-semibold text-texto-suave hover:text-texto">
          <ArrowLeft aria-hidden className="size-4" />
          Benefícios do mês
        </Link>
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex flex-wrap items-center gap-3">
            <h1 className="text-3xl font-bold tracking-tight">Competência em paralelo</h1>
            {d?.resumo.reconciliada && <span className="rounded-full bg-sucesso/15 px-2.5 py-0.5 text-sm font-semibold text-sucesso">Reconciliada</span>}
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <SeletorCompetencia
              competencia={competencia}
              aoMudar={(c) => void navigate({ to: "/paralelo", search: { competencia: c }, replace: true } as never)}
            />
            {d?.arquivo && (
              <>
                <AreaArquivo {...escolher} rotuloBotao="Enviar outra" compacto />
                <Botao tamanho="pequeno" variante="secundaria" onClick={() => void exportar()}>
                  <Download aria-hidden className="size-4" />
                  CSV
                </Botao>
              </>
            )}
          </div>
        </div>
      </div>

      {q.isError ? (
        <Aviso tom="perigo">{mensagemDeErro(q.error)}</Aviso>
      ) : !d ? (
        <div className="esqueleto h-60 rounded-3xl" />
      ) : !d.arquivo ? (
        <section className="rounded-3xl bg-superficie p-5 shadow-suave">
          <AreaArquivo {...escolher} rotuloBotao="Escolher planilha" />
        </section>
      ) : (
        <>
          <p className="text-sm text-texto-suave">
            {[d.arquivo.nome_arquivo, `${formatarData(d.arquivo.enviado_em.slice(0, 10))}`, d.arquivo.enviado_por].filter(Boolean).join(" · ")}
          </p>
          <p className="font-semibold">
            {d.resumo.iguais} de {d.resumo.linhas} {d.resumo.linhas === 1 ? "linha igual" : "linhas iguais"} · {d.resumo.diferencas} {d.resumo.diferencas === 1 ? "diferença" : "diferenças"} ·{" "}
            {d.resumo.classificadas} {d.resumo.classificadas === 1 ? "classificada" : "classificadas"}
          </p>
          {d.avisos.map((a) => (
            <Aviso key={a} tom="aviso">
              {a}
            </Aviso>
          ))}
          <Colunas d={d} fazer={fazer} />
          <Nomes d={d} fazer={fazer} ocupado={ocupado} />
          <Diferencas key={competencia} d={d} fazer={fazer} ocupado={ocupado} />
        </>
      )}
    </div>
  );
}

/** Coluna que o servidor não achou pelo cabeçalho: escolhe-se uma vez e fica lembrada. */
function Colunas({ d, fazer }: { d: ParaleloVista; fazer: Fazer }) {
  return d.abas
    .filter((a) => a.falta_mapear)
    .map((a) => (
      <section key={a.beneficio} aria-label={`Colunas do ${ROTULO_BENEFICIO[a.beneficio]}`} className="flex flex-col gap-3 rounded-3xl bg-superficie p-5 shadow-suave">
        <h2 className="font-semibold">
          Colunas do {ROTULO_BENEFICIO[a.beneficio]} <span className="font-normal text-texto-fraco">{a.aba}</span>
        </h2>
        <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
          {a.colunas
            .filter((c) => c.obrigatoria && c.coluna == null)
            .map((c) => (
              <div key={c.campo} className="flex flex-col gap-1.5">
                <span aria-hidden className="text-sm font-medium text-texto-suave">
                  {c.rotulo}
                </span>
                <Seletor
                  rotulo={c.rotulo}
                  opcoes={[{ valor: "", rotulo: "Escolher" }, ...a.cabecalho.map((h) => ({ valor: String(h.coluna), rotulo: h.texto }))]}
                  valor=""
                  aoMudar={(v) => {
                    if (v) void fazer(() => mapearColuna(d.competencia, { beneficio: a.beneficio, campo: c.campo, coluna: Number(v) }));
                  }}
                />
              </div>
            ))}
        </div>
      </section>
    ));
}

/** Nomes da planilha sem par no ZERIS, e os marcados como "não é funcionário". */
function Nomes({ d, fazer, ocupado }: { d: ParaleloVista; fazer: Fazer; ocupado: boolean }) {
  const pessoas = useQuery({ ...consultaPessoas({ visao: "todos" }), enabled: d.sem_correspondencia.length > 0 });
  const opcoes = [{ valor: "", rotulo: "Outra pessoa" }, ...(pessoas.data ?? []).map((p) => ({ valor: p.id, rotulo: p.nome }))];
  if (!d.sem_correspondencia.length && !d.ignorados.length) return null;
  return (
    <section aria-label="Nomes da planilha" className="flex flex-col gap-3 rounded-3xl bg-superficie p-5 shadow-suave">
      {d.sem_correspondencia.length > 0 && (
        <>
          <h2 className="font-semibold">Sem correspondência</h2>
          <ul className="flex flex-col divide-y divide-borda">
            {d.sem_correspondencia.map((s) => (
              <li key={`${s.nome}-${s.motivo}`} className="flex flex-wrap items-center gap-2 py-2">
                <span className="min-w-48 flex-1">
                  <span className="font-medium">{s.nome}</span>
                  <span className="block text-xs text-texto-fraco">
                    {s.beneficios.map((b) => ROTULO_BENEFICIO[b]).join(" e ")} · {s.motivo}
                  </span>
                </span>
                {s.sugestoes.map((p) => (
                  <Botao
                    key={p.id}
                    tamanho="pequeno"
                    variante="secundaria"
                    disabled={ocupado}
                    aria-label={`${s.nome} é ${p.nome}`}
                    onClick={() => void fazer(() => casarNome(d.competencia, { nome: s.nome, pessoa_id: p.id }))}
                  >
                    {p.nome}
                  </Botao>
                ))}
                <Seletor
                  rotulo={`Pessoa de ${s.nome}`}
                  opcoes={opcoes}
                  valor=""
                  busca
                  aoMudar={(v) => {
                    if (v) void fazer(() => casarNome(d.competencia, { nome: s.nome, pessoa_id: v }));
                  }}
                  className="w-52"
                />
                <Botao
                  tamanho="pequeno"
                  variante="fantasma"
                  disabled={ocupado}
                  aria-label={`${s.nome} não é funcionário`}
                  onClick={() => void fazer(() => casarNome(d.competencia, { nome: s.nome, ignorar: true }))}
                >
                  Não é funcionário
                </Botao>
              </li>
            ))}
          </ul>
        </>
      )}
      {d.ignorados.length > 0 && (
        <div className="flex flex-wrap items-center gap-2 text-sm">
          <span className="text-texto-fraco">Não são funcionários:</span>
          {d.ignorados.map((n) => (
            <span key={n} className="flex items-center gap-1 rounded-full bg-texto/8 py-0.5 pr-1 pl-3">
              {n}
              <button
                type="button"
                aria-label={`Desfazer ${n}`}
                disabled={ocupado}
                onClick={() => void fazer(() => casarNome(d.competencia, { nome: n }))}
                className="rounded-full px-2 font-semibold text-primaria hover:bg-primaria/12"
              >
                Desfazer
              </button>
            </span>
          ))}
        </div>
      )}
    </section>
  );
}

type Item = { chave: string; l: LinhaParalelo; c: ComponenteParalelo };
type Mostrar = "diferencas" | "abertas" | "tudo";

const difere = (c: ComponenteParalelo) => c.diferenca != null && c.diferenca !== 0;
const itemDe = (i: Item) => ({ pessoa_id: i.l.pessoa_id, beneficio: i.l.beneficio, componente: i.c.componente });

/** Quantidades vêm em centésimos. */
function Medida({ c, v }: { c: ComponenteParalelo; v: number }) {
  return c.unidade === "reais" ? <Valor centavos={v} /> : <span className="tabular-nums">{(v / 100).toLocaleString("pt-BR")}</span>;
}

function Diferencas({ d, fazer, ocupado }: { d: ParaleloVista; fazer: Fazer; ocupado: boolean }) {
  const [mostrar, setMostrar] = useState<Mostrar>("diferencas");
  const [marcadas, setMarcadas] = useState<ReadonlySet<string>>(new Set());
  const [classificando, setClassificando] = useState(false);
  const todos: Item[] = d.linhas.flatMap((l) => l.componentes.map((c) => ({ chave: `${l.pessoa_id}-${l.beneficio}-${c.componente}`, l, c })));
  const visiveis = todos.filter((i) =>
    mostrar === "tudo" ? true : mostrar === "diferencas" ? difere(i.c) || i.l.pendente : (difere(i.c) && !i.c.classificacao) || i.l.pendente,
  );
  const selecionaveis = visiveis.filter((i) => difere(i.c));
  const selecionadas = selecionaveis.filter((i) => marcadas.has(i.chave));

  // Sugestões iguais aceitas de uma vez: a mesma regra explica várias pessoas.
  const sugestoes = new Map<string, { classe: ClasseDiferenca; texto: string; itens: Item[] }>();
  for (const i of todos) {
    const s = i.c.sugestao;
    if (!s || i.c.classificacao || !difere(i.c)) continue;
    const k = `${s.classe}|${s.texto}`;
    const g = sugestoes.get(k) ?? { ...s, itens: [] };
    g.itens.push(i);
    sugestoes.set(k, g);
  }

  const gravar = (itens: ItemClassificacao[]) => fazer(() => classificarDiferencas(d.competencia, itens), "Salvo.");
  const marcar = (chaves: string[], sim: boolean) =>
    setMarcadas((a) => {
      const n = new Set(a);
      for (const k of chaves) if (sim) n.add(k);
      else n.delete(k);
      return n;
    });

  const th = "px-2 py-2 text-xs font-semibold tracking-wide text-texto-fraco uppercase";
  return (
    <>
      {sugestoes.size > 0 && (
        <section aria-label="Sugestões" className="flex flex-wrap items-center gap-2">
          <span className="text-sm font-medium text-texto-suave">Aceitar:</span>
          {[...sugestoes.values()].map((g) => (
            <Botao
              key={`${g.classe}|${g.texto}`}
              tamanho="pequeno"
              variante="secundaria"
              disabled={ocupado}
              onClick={() => void gravar(g.itens.map((i) => ({ ...itemDe(i), classe: g.classe, texto: g.texto })))}
            >
              {ROTULO_CLASSE[g.classe]} · {g.texto} ({g.itens.length})
            </Botao>
          ))}
        </section>
      )}
      <div className="flex flex-wrap items-center justify-between gap-2">
        <Segmentos
          rotulo="Mostrar"
          opcoes={[
            { valor: "diferencas", rotulo: "Diferenças" },
            { valor: "abertas", rotulo: "Não classificadas" },
            { valor: "tudo", rotulo: "Tudo" },
          ]}
          valor={mostrar}
          aoMudar={setMostrar}
        />
        {selecionadas.length > 0 && (
          <Botao tamanho="pequeno" onClick={() => setClassificando(true)}>
            Classificar ({selecionadas.length})
          </Botao>
        )}
      </div>
      {visiveis.length === 0 ? (
        <p className="rounded-3xl bg-superficie px-5 py-10 text-center text-texto-suave shadow-suave">
          {todos.length === 0 ? "Nada para comparar." : mostrar === "abertas" ? "Tudo classificado." : "Sem diferenças."}
        </p>
      ) : (
        <div className="overflow-x-auto rounded-3xl bg-superficie px-3 py-2 shadow-suave">
          <table aria-label={`Diferenças de ${rotuloCompetencia(d.competencia)}`} className="w-full text-sm">
            <thead>
              <tr className="border-b border-borda">
                <th scope="col" className={th}>
                  <input
                    type="checkbox"
                    aria-label="Selecionar todas"
                    checked={selecionaveis.length > 0 && selecionadas.length === selecionaveis.length}
                    onChange={(e) => marcar(selecionaveis.map((i) => i.chave), e.target.checked)}
                    className="size-4 accent-primaria"
                  />
                </th>
                {["Pessoa", "Benefício", "Componente"].map((t) => (
                  <th key={t} scope="col" className={cn(th, "text-left")}>
                    {t}
                  </th>
                ))}
                {["Planilha", "ZERIS", "Diferença"].map((t) => (
                  <th key={t} scope="col" className={cn(th, "text-right")}>
                    {t}
                  </th>
                ))}
                <th scope="col" className={cn(th, "text-left")}>
                  Classificação
                </th>
              </tr>
            </thead>
            <tbody className="divide-y divide-borda">
              {visiveis.map((i) => {
                const { l, c } = i;
                const outro = l.nome_na_planilha && normalizarBusca(l.nome_na_planilha) !== normalizarBusca(l.nome) ? l.nome_na_planilha : null;
                const rotulo = `${c.rotulo} do ${ROTULO_BENEFICIO[l.beneficio]} de ${l.nome}`;
                return (
                  <tr key={i.chave}>
                    <td className="px-2 py-1.5 text-center">
                      {difere(c) && (
                        <input
                          type="checkbox"
                          aria-label={`Selecionar ${rotulo}`}
                          checked={marcadas.has(i.chave)}
                          onChange={(e) => marcar([i.chave], e.target.checked)}
                          className="size-4 accent-primaria"
                        />
                      )}
                    </td>
                    <th scope="row" className="px-2 py-1.5 text-left font-semibold">
                      <Link to="/pessoas/$id" params={{ id: l.pessoa_id }} className="hover:underline">
                        {l.nome}
                      </Link>
                      {outro && (
                        <span className="block text-xs font-normal text-texto-fraco">
                          {outro}{" "}
                          <button
                            type="button"
                            aria-label={`Desfazer ${outro}`}
                            onClick={() => void fazer(() => casarNome(d.competencia, { nome: outro }))}
                            className="font-semibold text-primaria hover:underline"
                          >
                            Desfazer
                          </button>
                        </span>
                      )}
                    </th>
                    <td className="px-2 py-1.5">{ROTULO_BENEFICIO[l.beneficio]}</td>
                    <td className="px-2 py-1.5">{c.rotulo}</td>
                    <td className="px-2 py-1.5 text-right whitespace-nowrap">
                      <Medida c={c} v={c.planilha} />
                    </td>
                    <td className="px-2 py-1.5 text-right whitespace-nowrap">
                      {c.zeris == null ? <span className="font-medium text-aviso">Pendente</span> : <Medida c={c} v={c.zeris} />}
                    </td>
                    <td className={cn("px-2 py-1.5 text-right whitespace-nowrap", difere(c) ? "font-bold" : "text-texto-fraco")}>
                      {c.diferenca == null ? "—" : <Medida c={c} v={c.diferenca} />}
                    </td>
                    <td className="px-2 py-1.5">
                      {c.classificacao ? (
                        <span>
                          <span className="font-medium">{ROTULO_CLASSE[c.classificacao.classe]}</span>
                          <span className="block text-xs text-texto-suave">
                            {c.classificacao.texto}
                            {c.classificacao.por ? ` · ${c.classificacao.por}` : ""}
                          </span>
                        </span>
                      ) : c.sugestao ? (
                        <span className="flex flex-wrap items-center gap-2 text-texto-fraco">
                          <span>
                            {ROTULO_CLASSE[c.sugestao.classe]}
                            <span className="block text-xs">{c.sugestao.texto}</span>
                          </span>
                          <button
                            type="button"
                            aria-label={`Aceitar em ${rotulo}`}
                            disabled={ocupado}
                            onClick={() => void gravar([{ ...itemDe(i), classe: c.sugestao!.classe, texto: c.sugestao!.texto }])}
                            className="rounded-full px-2 py-0.5 font-semibold text-primaria hover:bg-primaria/12"
                          >
                            Aceitar
                          </button>
                        </span>
                      ) : (
                        <span className="text-texto-fraco">—</span>
                      )}
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      )}
      <Dialogo aberto={classificando} aoFechar={() => setClassificando(false)} titulo="Classificar" className="md:w-md">
        {classificando && (
          <FormClassificar
            itens={selecionadas}
            aoFechar={() => setClassificando(false)}
            gravar={async (itens) => {
              if (await gravar(itens)) {
                setMarcadas(new Set());
                setClassificando(false);
              }
            }}
            ocupado={ocupado}
          />
        )}
      </Dialogo>
    </>
  );
}

function FormClassificar({
  itens,
  gravar,
  aoFechar,
  ocupado,
}: {
  itens: Item[];
  gravar: (itens: ItemClassificacao[]) => Promise<void>;
  aoFechar: () => void;
  ocupado: boolean;
}) {
  const [classe, setClasse] = useState<ClasseDiferenca | "">("");
  const [texto, setTexto] = useState("");
  const [erros, setErros] = useState<{ classe?: string; texto?: string }>({});
  const classificadas = itens.filter((i) => i.c.classificacao);
  return (
    <form
      noValidate
      className="flex flex-col gap-4"
      onSubmit={(e) => {
        e.preventDefault();
        const x = { ...(classe ? {} : { classe: "Escolha o tipo." }), ...(texto.trim() ? {} : { texto: "Informe o porquê." }) };
        setErros(x);
        if (!classe || !texto.trim()) return;
        void gravar(itens.map((i) => ({ ...itemDe(i), classe, texto: texto.trim() })));
      }}
    >
      <div className="flex flex-col gap-1.5">
        <span aria-hidden className="text-sm font-medium text-texto-suave">
          Tipo
        </span>
        <Seletor
          rotulo="Tipo"
          opcoes={[
            { valor: "", rotulo: "Escolher" },
            ...(Object.keys(ROTULO_CLASSE) as ClasseDiferenca[]).map((k) => ({ valor: k, rotulo: ROTULO_CLASSE[k] })),
          ]}
          valor={classe}
          aoMudar={(v) => setClasse(v as ClasseDiferenca | "")}
        />
        {erros.classe && (
          <p role="alert" className="text-sm text-perigo">
            {erros.classe}
          </p>
        )}
      </div>
      <Campo rotulo="Porquê" autoComplete="off" maxLength={200} value={texto} onChange={(e) => setTexto(e.target.value)} erro={erros.texto} />
      <div className="flex flex-wrap justify-end gap-2">
        {classificadas.length > 0 && (
          <Botao variante="fantasma" className="mr-auto" disabled={ocupado} onClick={() => void gravar(classificadas.map(itemDe))}>
            Tirar classificação
          </Botao>
        )}
        <Botao variante="fantasma" onClick={aoFechar}>
          Cancelar
        </Botao>
        <Botao type="submit" carregando={ocupado}>
          Salvar
        </Botao>
      </div>
    </form>
  );
}
