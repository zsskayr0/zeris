// Ficha › Pagamentos (F3, fatia 1): o extrato da pessoa por competência, do livro de lançamentos (só acréscimo).
// Estorno é um lançamento novo ligado ao original: os dois aparecem, o original riscado e o estorno logo abaixo.
// "Lançar" registra um avulso no vínculo aberto; o sinal (desconto negativo) é do servidor.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { Download, FileSpreadsheet, FileText, Paperclip, Plus, Undo2 } from "lucide-react";
import { useRef, useState } from "react";
import { consultaPrevisto, type PrevistoDaPessoa, ROTULO_RUBRICA } from "@/api/apuracao";
import { consultaEu } from "@/api/consultas";
import { consultaCompensacoesDaPessoa } from "@/api/fechamento";
import { salvarArquivo } from "@/api/exportacao";
import { type PerfilCompleto, urlDocumento } from "@/api/ficha";
import {
  chavesPagamentos,
  consultaExtrato,
  estornar,
  exportarExtrato,
  type LancamentoVista,
  lancar,
  type Meio,
  type Natureza,
  NATUREZAS,
  permissoesPagamento,
  ROTULO_MEIO,
  type NovoArquivo,
} from "@/api/pagamentos";
import { formatarReais, lerReais } from "@/componentes/pessoas/edicao";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { CampoData } from "@/componentes/ui/data";
import { Dialogo } from "@/componentes/ui/dialogo";
import { ItemMenu, Menu } from "@/componentes/ui/menu";
import { Segmentos } from "@/componentes/ui/segmentos";
import { Seletor } from "@/componentes/ui/seletor";
import { formatarData, hoje } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { cn } from "@/lib/utils";
import { SeletorCompetencia } from "@/telas/ocorrencias/Competencia";
import { ddmm, rotuloCompetencia } from "@/telas/ocorrencias/entrada";
import { Compensacoes } from "@/telas/beneficios/Fechamento";
import { BotaoComoChegou } from "@/componentes/apuracao/ComoChegou";
import { SeloAjustado } from "@/componentes/concessoes/Concessoes";
import { Comprovante, Valor } from "@/telas/pagamentos/pecas";
import { Bloco, Vazio } from "./comum";

/** Ordem de leitura: cada estorno logo depois do original (na mesma competência). */
export function ordenarComEstornos(ls: LancamentoVista[]): LancamentoVista[] {
  const estornos = new Map(ls.filter((l) => l.estorno_de).map((l) => [l.estorno_de!, l]));
  const saida: LancamentoVista[] = [];
  for (const l of ls) {
    if (l.estorno_de && ls.some((o) => o.id === l.estorno_de)) continue;
    saida.push(l);
    const e = estornos.get(l.id);
    if (e) saida.push(e);
  }
  return saida;
}

export function PagamentosDaPessoa({ p }: { p: PerfilCompleto }) {
  const { data: eu } = useQuery(consultaEu);
  const pode = permissoesPagamento(eu);
  const q = useQuery({ ...consultaExtrato(p.id), enabled: pode.ver });
  const previsto = useQuery({ ...consultaPrevisto(p.id), enabled: pode.ver });
  const compensacoes = useQuery({ ...consultaCompensacoesDaPessoa(p.id), enabled: pode.ver, retry: false });
  const [lancando, setLancando] = useState(false);
  const [estornando, setEstornando] = useState<LancamentoVista | null>(null);
  const avisar = useAvisar();
  const vinculo = p.vinculos.find((v) => v.encerramento == null && !v.encerramento_desconhecido) ?? p.vinculos[0] ?? null;

  async function exportar(formato: "csv" | "xlsx") {
    try {
      const { arquivo, nome } = await exportarExtrato(p.id, formato);
      salvarArquivo(arquivo, nome);
    } catch (x) {
      avisar(mensagemDeErro(x) ?? "Não foi possível exportar.", "perigo");
    }
  }

  if (!pode.ver)
    return (
      <Bloco titulo="Pagamentos">
        <Vazio>Seu acesso não inclui os pagamentos.</Vazio>
      </Bloco>
    );
  const comps = q.data?.competencias ?? [];
  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-center justify-end gap-2">
        {comps.length > 0 && (
          <Menu
            rotulo="Exportar"
            botao={
              <Botao variante="secundaria" tamanho="pequeno">
                <Download aria-hidden className="size-4" />
                Exportar
              </Botao>
            }
          >
            <ItemMenu icone={<FileSpreadsheet className="size-4" />} aoEscolher={() => void exportar("xlsx")}>
              Planilha (XLSX)
            </ItemMenu>
            <ItemMenu icone={<FileText className="size-4" />} aoEscolher={() => void exportar("csv")}>
              CSV
            </ItemMenu>
          </Menu>
        )}
        {pode.lancar && vinculo && (
          <Botao tamanho="pequeno" onClick={() => setLancando(true)}>
            <Plus aria-hidden className="size-4" />
            Lançar
          </Botao>
        )}
      </div>
      {compensacoes.data && <Compensacoes lista={compensacoes.data} dirige={pode.lancar} comNome={false} />}
      {previsto.data && previsto.data.competencias.length > 0 && <PrevistoCreditado d={previsto.data} />}
      {q.isError ? (
        <Aviso tom="perigo">{mensagemDeErro(q.error)}</Aviso>
      ) : !q.data ? (
        <div className="esqueleto h-40 rounded-3xl" />
      ) : comps.length === 0 ? (
        <Bloco titulo="Pagamentos">
          <Vazio>Nenhum lançamento.</Vazio>
        </Bloco>
      ) : (
        comps.map((c) => (
          <Bloco key={c.competencia} titulo={rotuloCompetencia(c.competencia)} acao={<Valor centavos={c.total_centavos} className="text-lg" />}>
            <ul aria-label={`Lançamentos de ${rotuloCompetencia(c.competencia)}`} className="flex flex-col">
              {ordenarComEstornos(c.lancamentos).map((l) => (
                <LinhaLancamento key={l.id} l={l} todos={c.lancamentos} pessoa={p} aoEstornar={pode.lancar ? () => setEstornando(l) : null} />
              ))}
            </ul>
          </Bloco>
        ))
      )}
      <Dialogo aberto={lancando} aoFechar={() => setLancando(false)} titulo="Lançar" descricao={p.nome} className="md:w-lg">
        {lancando && vinculo && <FormLancar vinculoId={vinculo.id} aoFechar={() => setLancando(false)} />}
      </Dialogo>
      <Dialogo aberto={estornando !== null} aoFechar={() => setEstornando(null)} titulo="Estornar lançamento" className="md:w-md">
        {estornando && <FormEstorno l={estornando} aoFechar={() => setEstornando(null)} />}
      </Dialogo>
    </div>
  );
}

/** Previsto (apuração) × creditado (livro), por competência e rubrica; a diferença é do servidor. */
function PrevistoCreditado({ d }: { d: PrevistoDaPessoa }) {
  const th = "px-3 py-2 text-right text-xs font-semibold tracking-wide text-texto-fraco uppercase";
  return (
    <Bloco titulo="Previsto × creditado">
      <div className="-mx-2 overflow-x-auto">
        <table className="w-full text-sm">
          <thead>
            <tr>
              <th scope="col" className={cn(th, "text-left")}>
                Competência
              </th>
              <th scope="col" className={cn(th, "text-left")}>
                Rubrica
              </th>
              <th scope="col" className={th}>
                Previsto
              </th>
              <th scope="col" className={th}>
                Creditado
              </th>
              <th scope="col" className={th}>
                Diferença
              </th>
            </tr>
          </thead>
          <tbody className="divide-y divide-borda">
            {d.competencias.flatMap((c) =>
              c.itens.map((i, n) => (
                <tr key={`${c.competencia}-${i.rubrica}-${i.vinculo_id}`}>
                  <td className="px-3 py-1.5 whitespace-nowrap">
                    {n === 0 && (
                      <Link to="/beneficios" search={{ competencia: c.competencia }} className="font-medium text-primaria hover:underline">
                        {rotuloCompetencia(c.competencia)}
                      </Link>
                    )}
                  </td>
                  <td className="px-3 py-1.5">{ROTULO_RUBRICA[i.rubrica]}</td>
                  <td className="px-3 py-1.5 text-right whitespace-nowrap">
                    {i.pendente ? (
                      <span className="font-medium text-aviso">Pendente</span>
                    ) : i.previsto_centavos != null ? (
                      <span className="inline-flex items-center gap-1.5">
                        <Valor centavos={i.previsto_centavos} />
                        {i.ajustado && (
                          // O detalhe (calculado, motivo, quem) está no "Como chegou" da competência.
                          <Link to="/beneficios" search={{ competencia: c.competencia }}>
                            <SeloAjustado />
                          </Link>
                        )}
                      </span>
                    ) : (
                      <span className="text-texto-fraco">—</span>
                    )}
                  </td>
                  <td className="px-3 py-1.5 text-right whitespace-nowrap">
                    <Valor centavos={i.creditado_centavos} />
                  </td>
                  <td className="px-3 py-1.5 text-right whitespace-nowrap">
                    {i.diferenca_centavos != null ? (
                      <Valor centavos={i.diferenca_centavos} className={i.diferenca_centavos !== 0 ? "font-bold" : "text-texto-fraco"} />
                    ) : (
                      <span className="text-texto-fraco">—</span>
                    )}
                  </td>
                </tr>
              )),
            )}
          </tbody>
        </table>
      </div>
    </Bloco>
  );
}

function LinhaLancamento({
  l,
  todos,
  pessoa,
  aoEstornar,
}: {
  l: LancamentoVista;
  todos: LancamentoVista[];
  pessoa: PerfilCompleto;
  aoEstornar: (() => void) | null;
}) {
  const original = l.estorno_de ? todos.find((o) => o.id === l.estorno_de) : null;
  const estorno = l.estornado_por ? todos.find((o) => o.id === l.estornado_por) : null;
  return (
    <li className={cn("flex items-center gap-3 border-t border-texto/6 py-2 first:border-t-0", l.estorno_de && "pl-6")}>
      <span className="w-12 shrink-0 font-medium tabular-nums">{ddmm(l.data)}</span>
      <span className="flex min-w-0 flex-1 flex-col">
        <span className={cn("truncate", l.estornado_por && "text-texto-fraco line-through")}>
          {l.estorno_de ? (
            <span className="inline-flex items-center gap-1.5">
              <Undo2 aria-hidden className="size-3.5 text-texto-fraco" />
              Estorno{original ? ` de ${original.natureza_rotulo.toLocaleLowerCase("pt-BR")} de ${ddmm(original.data)}` : ""}
            </span>
          ) : (
            l.natureza_rotulo
          )}
        </span>
        <span className="truncate text-xs text-texto-fraco">
          {[
            // Do fechamento aprovado (D41): a versão que gravou, em vez do meio.
            l.do_fechamento ? `Fechamento v${l.fechamento_versao ?? 1}` : ROTULO_MEIO[l.meio],
            l.ocorrencias.length > 0 && (l.ocorrencias.length === 1 ? "1 extra" : `${l.ocorrencias.length} extras`),
            estorno && `estornado em ${ddmm(estorno.data)}`,
            l.observacao,
          ]
            .filter(Boolean)
            .join(" · ")}
        </span>
      </span>
      {l.documento_id && (
        <a
          href={urlDocumento(l.documento_id)}
          target="_blank"
          rel="noreferrer"
          aria-label="Comprovante"
          className="grid size-8 place-items-center rounded-full text-texto-fraco hover:bg-texto/8 hover:text-texto"
        >
          <Paperclip aria-hidden className="size-4" />
        </a>
      )}
      {l.item ? (
        <BotaoComoChegou
          item={l.item}
          nome={pessoa.nome}
          pessoaId={pessoa.id}
          className="shrink-0"
          gatilho={
            <span className="inline-flex items-center gap-1.5">
              <Valor centavos={l.valor_centavos} />
              {l.item.ajustado && <SeloAjustado />}
            </span>
          }
        />
      ) : (
        <Valor centavos={l.valor_centavos} riscado={!!l.estornado_por} className="shrink-0" />
      )}
      {aoEstornar && !l.estorno_de && !l.estornado_por && !l.do_fechamento ? (
        <Botao variante="fantasma" tamanho="pequeno" aria-label={`Estornar ${l.natureza_rotulo} de ${ddmm(l.data)}`} onClick={aoEstornar}>
          <Undo2 aria-hidden className="size-4" />
        </Botao>
      ) : (
        aoEstornar && <span aria-hidden className="w-11 shrink-0" />
      )}
    </li>
  );
}

function FormLancar({ vinculoId, aoFechar }: { vinculoId: string; aoFechar: () => void }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const hj = hoje();
  const [natureza, setNatureza] = useState<Natureza | "">("");
  const [meio, setMeio] = useState<Meio>("pix");
  const [valor, setValor] = useState("");
  const [competencia, setCompetencia] = useState(hj.slice(0, 7));
  const [data, setData] = useState<string | null>(hj);
  const [comprovante, setComprovante] = useState<NovoArquivo | null>(null);
  const [observacao, setObservacao] = useState("");
  const [erros, setErros] = useState<{ natureza?: string; valor?: string; data?: string; geral?: string }>({});
  const [salvando, setSalvando] = useState(false);
  const chave = useRef(crypto.randomUUID());

  async function enviar() {
    const centavos = lerReais(valor);
    const e: typeof erros = {};
    if (!natureza) e.natureza = "Escolha a natureza.";
    if (!centavos) e.valor = "Informe o valor.";
    if (!data) e.data = "Informe a data.";
    setErros(e);
    if (Object.keys(e).length || !natureza || !centavos || !data) return;
    setSalvando(true);
    try {
      const l = await lancar(
        { vinculo_id: vinculoId, natureza, meio, competencia, data, valor_centavos: centavos, observacao: observacao.trim() || null, comprovante },
        chave.current,
      );
      void qc.invalidateQueries({ queryKey: chavesPagamentos.todos });
      aoFechar();
      avisar(`${l.natureza_rotulo}: ${formatarReais(Math.abs(l.valor_centavos))} em ${rotuloCompetencia(l.competencia)}.`);
    } catch (x) {
      setErros({ geral: mensagemDeErro(x) ?? "Não foi possível lançar." });
    } finally {
      setSalvando(false);
    }
  }

  return (
    <form
      noValidate
      onSubmit={(e) => {
        e.preventDefault();
        void enviar();
      }}
      className="flex flex-col gap-4"
    >
      <div className="flex flex-col gap-1.5">
        <span aria-hidden className="text-sm font-medium text-texto-suave">
          Natureza
        </span>
        <Seletor
          rotulo="Natureza"
          opcoes={NATUREZAS.map((n) => ({ valor: n.valor, rotulo: n.rotulo }))}
          valor={natureza}
          aoMudar={(v) => {
            setNatureza(v as Natureza);
            setMeio(NATUREZAS.find((n) => n.valor === v)?.meio ?? "pix");
          }}
          busca
        />
        {erros.natureza && (
          <p role="alert" className="text-sm text-perigo">
            {erros.natureza}
          </p>
        )}
      </div>
      <div className="grid gap-4 sm:grid-cols-2">
        <Campo rotulo="Valor (R$)" inputMode="decimal" autoComplete="off" placeholder="0,00" value={valor} erro={erros.valor} onChange={(e) => setValor(e.target.value)} />
        <CampoData rotulo="Data" valor={data} aoMudar={setData} erro={erros.data ?? null} />
      </div>
      <div className="flex flex-col gap-1.5">
        <span aria-hidden className="text-sm font-medium text-texto-suave">
          Competência
        </span>
        <SeletorCompetencia competencia={competencia} aoMudar={setCompetencia} />
      </div>
      <Segmentos
        rotulo="Meio"
        opcoes={(Object.keys(ROTULO_MEIO) as Meio[]).map((m) => ({ valor: m, rotulo: ROTULO_MEIO[m] }))}
        valor={meio}
        aoMudar={setMeio}
        className="w-full"
      />
      <Comprovante valor={comprovante} aoMudar={setComprovante} />
      <Campo rotulo="Observação (opcional)" autoComplete="off" value={observacao} onChange={(e) => setObservacao(e.target.value)} />
      {erros.geral && <Aviso tom="perigo">{erros.geral}</Aviso>}
      <div className="flex justify-end gap-2">
        <Botao variante="fantasma" onClick={aoFechar}>
          Cancelar
        </Botao>
        <Botao type="submit" carregando={salvando}>
          Lançar
        </Botao>
      </div>
    </form>
  );
}

function FormEstorno({ l, aoFechar }: { l: LancamentoVista; aoFechar: () => void }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const [motivo, setMotivo] = useState("");
  const [erro, setErro] = useState<string | null>(null);
  const [salvando, setSalvando] = useState(false);
  const chave = useRef(crypto.randomUUID());
  async function confirmar() {
    if (!motivo.trim()) return setErro("Informe o motivo.");
    setSalvando(true);
    setErro(null);
    try {
      await estornar(l.id, motivo.trim(), chave.current);
      void qc.invalidateQueries({ queryKey: chavesPagamentos.todos });
      aoFechar();
      avisar("Lançamento estornado.");
    } catch (x) {
      setErro(mensagemDeErro(x));
    } finally {
      setSalvando(false);
    }
  }
  return (
    <form
      noValidate
      onSubmit={(e) => {
        e.preventDefault();
        void confirmar();
      }}
      className="flex flex-col gap-4"
    >
      <p>
        {l.natureza_rotulo} de {formatarData(l.data)} · <Valor centavos={l.valor_centavos} />
      </p>
      <Campo rotulo="Motivo" autoComplete="off" data-autofocus value={motivo} onChange={(e) => setMotivo(e.target.value)} />
      {erro && <Aviso tom="perigo">{erro}</Aviso>}
      <div className="flex justify-end gap-2">
        <Botao variante="fantasma" onClick={aoFechar}>
          Cancelar
        </Botao>
        <Botao type="submit" variante="perigo" carregando={salvando}>
          Estornar
        </Botao>
      </div>
    </form>
  );
}
