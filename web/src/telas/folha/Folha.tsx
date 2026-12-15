// Folha do mês (F3; D40, D44): a tabela para digitar no sistema da folha, com as colunas (ordem, rótulo e código) que o
// servidor configura. Cada célula e cada coluna copiam no formato `hhh:mm`; as faltas copiam as datas; "lançado" não
// muda o fechamento. No modo meia tela a tabela ocupa a janela, com letra grande, e ↓/↑ andam de linha em linha.
// Retificada depois de enviada, a competência ganha a aba "Complemento": só quem mudou e só as células que mudaram,
// antes → agora, e a diferença (que é o que se digita).
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { consultaFechamento } from "@/api/fechamento";
import { Link, useNavigate, useSearch } from "@tanstack/react-router";
import { CalendarDays, Check, Copy, Download, Info, Maximize2, Minimize2, TriangleAlert } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import {
  baixarAtestados,
  chavesFolha,
  consultaAtestados,
  type AjusteCelula,
  type ColunaFolha,
  type ComplementoFolha,
  consultaComplemento,
  consultaFolha,
  type FolhaDoMes,
  type LinhaComplemento,
  type LinhaFolha,
  marcarComplemento,
  marcarLancado,
  type ParcelaFolha,
} from "@/api/folha";
import { salvarArquivo } from "@/api/exportacao";
import { conceder, type ConcessaoAplicada, relerAposConcessao } from "@/api/concessoes";
import { consultaEu } from "@/api/consultas";
import { BlocoAjustado, DialogoRevogar, SeloAjustado } from "@/componentes/concessoes/Concessoes";
import { Campo } from "@/componentes/ui/campo";
import { Dialogo } from "@/componentes/ui/dialogo";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Balao } from "@/componentes/ui/balao";
import { Botao } from "@/componentes/ui/botao";
import { Segmentos } from "@/componentes/ui/segmentos";
import { formatarData, hoje } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { useTravaRolagem } from "@/lib/trava-rolagem";
import { cn } from "@/lib/utils";
import { SeletorCompetencia } from "@/telas/ocorrencias/Competencia";
import { ddmm, rotuloCompetencia } from "@/telas/ocorrencias/entrada";

/** Como a coluna é chamada nos botões: o código, se houver. */
const curto = (c: ColunaFolha) => c.codigo ?? c.rotulo;
const completo = (c: ColunaFolha) => (c.codigo ? `${c.codigo} ${c.rotulo}` : c.rotulo);

async function paraAreaDeTransferencia(texto: string) {
  if (navigator.clipboard) return navigator.clipboard.writeText(texto);
  // Sem HTTPS (rede local), o navegador não tem `clipboard`.
  const t = document.createElement("textarea");
  t.value = texto;
  document.body.appendChild(t);
  t.select();
  const ok = document.execCommand("copy");
  t.remove();
  if (!ok) throw new Error("copiar");
}

type Aba = "folha" | "complemento";

export function TelaFolha() {
  const busca = useSearch({ strict: false }) as { competencia?: string; aba?: Aba };
  const navigate = useNavigate();
  const competencia = busca.competencia ?? hoje().slice(0, 7);
  const ir = (c: string, aba?: Aba) => void navigate({ to: "/folha", search: { competencia: c, aba }, replace: true } as never);
  const fechamento = useQuery({ ...consultaFechamento(competencia), retry: false }).data;
  const temComplemento = fechamento?.enviado_versao != null && (fechamento.versao ?? 0) > fechamento.enviado_versao;
  const aba: Aba = temComplemento ? (busca.aba ?? "folha") : "folha";
  const folha = useQuery({ ...consultaFolha(competencia), enabled: aba === "folha" });
  const complemento = useQuery({ ...consultaComplemento(competencia), enabled: aba === "complemento" });
  const q = aba === "folha" ? folha : complemento;
  const [meia, setMeia] = useState(false);
  useTravaRolagem(meia);
  const [atual, setAtual] = useState(0);
  const d = folha.data;
  const comp = complemento.data;
  const tela = (
    <div className={cn("flex flex-col gap-4", meia && "fixed inset-0 z-40 overflow-auto bg-fundo p-4")}>
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex flex-wrap items-center gap-3">
          <h1 className={cn("font-bold tracking-tight", meia ? "text-xl" : "text-3xl")}>Folha do mês</h1>
          {aba === "folha" && d && (
            <span className={cn("rounded-full px-2.5 py-0.5 text-sm font-semibold", d.situacao === "aprovado" ? "bg-sucesso/15 text-sucesso" : "bg-aviso/15 text-aviso")}>
              {d.situacao === "aprovado" ? `Aprovado${d.versao ? ` v${d.versao}` : ""}` : "Rascunho"}
            </span>
          )}
          {aba === "complemento" && comp?.versao != null && (
            <span className="rounded-full bg-aviso/15 px-2.5 py-0.5 text-sm font-semibold text-aviso">
              v{comp.versao_enviada} → v{comp.versao}
            </span>
          )}
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <SeletorCompetencia competencia={competencia} aoMudar={(c) => ir(c)} />
          {aba === "folha" && !meia && <BotaoAtestados competencia={competencia} />}
          <Botao variante="secundaria" aria-pressed={meia} onClick={() => setMeia((m) => !m)}>
            {meia ? <Minimize2 aria-hidden className="size-4" /> : <Maximize2 aria-hidden className="size-4" />}
            Meia tela
          </Botao>
        </div>
      </div>
      {aba === "folha" && !meia && <AtestadosFaltando competencia={competencia} />}
      {temComplemento && (
        <Segmentos
          rotulo="Parte"
          opcoes={[
            { valor: "folha", rotulo: "Folha" },
            { valor: "complemento", rotulo: "Complemento" },
          ]}
          valor={aba}
          aoMudar={(v) => {
            setAtual(0);
            ir(competencia, v === "complemento" ? v : undefined);
          }}
          className="self-start"
        />
      )}
      {q.isError ? (
        <Aviso tom="perigo">{mensagemDeErro(q.error)}</Aviso>
      ) : !q.data ? (
        <div className="esqueleto h-60 rounded-3xl" />
      ) : (
        <>
          {q.data.avisos.map((a) => (
            <Aviso key={a} tom="aviso">
              {a}
            </Aviso>
          ))}
          {q.data.linhas.length === 0 ? (
            <p className="rounded-3xl bg-superficie px-5 py-10 text-center text-texto-suave shadow-suave">Ninguém para lançar.</p>
          ) : aba === "folha" ? (
            <TabelaDaFolha d={d!} grande={meia} atual={atual} setAtual={setAtual} />
          ) : (
            <TabelaDoComplemento d={comp!} grande={meia} atual={atual} setAtual={setAtual} />
          )}
        </>
      )}
    </div>
  );
  // A meia tela cobre a janela inteira: vai para o `body`, porque o conteúdo da casca prende o `position: fixed`.
  return meia ? createPortal(tela, document.body) : tela;
}

/** ZIP dos atestados da competência (D42); sem nenhum atestado, não há botão. */
function BotaoAtestados({ competencia }: { competencia: string }) {
  const d = useQuery(consultaAtestados(competencia)).data;
  const avisar = useAvisar();
  const [baixando, setBaixando] = useState(false);
  if (!d || (!d.arquivos.length && !d.faltando.length)) return null;
  async function baixar() {
    setBaixando(true);
    try {
      const { arquivo, nome } = await baixarAtestados(competencia);
      salvarArquivo(arquivo, nome);
    } catch (e) {
      avisar(mensagemDeErro(e) ?? "Não foi possível baixar.", "perigo");
    } finally {
      setBaixando(false);
    }
  }
  return (
    <Botao variante="secundaria" carregando={baixando} onClick={() => void baixar()}>
      <Download aria-hidden className="size-4" />
      Atestados (ZIP)
    </Botao>
  );
}

function AtestadosFaltando({ competencia }: { competencia: string }) {
  const d = useQuery(consultaAtestados(competencia)).data;
  if (!d?.faltando.length) return null;
  return (
    <section aria-label="Atestados sem documento" className="flex flex-col gap-1 rounded-3xl bg-aviso/10 px-5 py-3 text-sm">
      <h2 className="flex items-center gap-2 font-semibold text-aviso">
        <TriangleAlert aria-hidden className="size-4" />
        Atestados sem documento
      </h2>
      <ul className="flex flex-col gap-0.5">
        {d.faltando.map((a) => (
          <li key={a.ocorrencia_id}>
            <Link
              to="/pessoas/$id"
              params={{ id: a.pessoa_id }}
              search={{ aba: "ocorrencias", competencia }}
              className="text-primaria hover:underline"
            >
              {a.nome} · {ddmm(a.inicio)}
              {a.fim && a.fim !== a.inicio ? ` a ${ddmm(a.fim)}` : ""}
            </Link>
          </li>
        ))}
      </ul>
    </section>
  );
}

/** Uma célula pronta para a tabela: o que se digita (e se copia), com o que a acompanha. */
type Celula = {
  texto: string;
  /** "antes → agora", no complemento. */
  resumo?: string;
  datas: string[];
  datasRemovidas?: string[];
  parcelas?: ParcelaFolha[];
  /** Concessão nesta célula (D46). */
  ajuste?: AjusteCelula | undefined;
};
type LinhaTabela = {
  vinculo_id: string;
  nome: string;
  avisos: string[];
  lancado: { em: string; por?: string | null } | null;
  /** Na ordem das colunas; nulo = nada a digitar. */
  celulas: Array<Celula | null>;
  /** Só na folha (o complemento não se ajusta). */
  ajustavel?: boolean;
};
type Posicao = { grande: boolean; atual: number; setAtual: (f: (i: number) => number) => void };

function celulaDaFolha(l: LinhaFolha, c: ColunaFolha): Celula | null {
  const ajuste = l.ajustes.find((a) => a.medida === c.medida);
  if (c.medida === "dias_faltas") {
    const f = l.celulas.dias_faltas;
    // Com concessão, a célula aparece mesmo zerada.
    return f.dias || ajuste ? { texto: String(f.dias), datas: f.datas, parcelas: [], ajuste } : null;
  }
  const h = l.celulas[c.medida];
  return h.texto || ajuste ? { texto: h.texto || "000:00", datas: [], parcelas: h.como_chegou, ajuste } : null;
}

function celulaDoComplemento(l: LinhaComplemento, c: ColunaFolha): Celula | null {
  if (c.medida === "dias_faltas") {
    const f = l.celulas.dias_faltas;
    return f ? { texto: String(f.diferenca_dias), resumo: `${f.antes_dias} → ${f.agora_dias}`, datas: f.datas_novas, datasRemovidas: f.datas_removidas } : null;
  }
  const h = l.celulas[c.medida];
  return h ? { texto: h.diferenca, resumo: `${h.antes} → ${h.agora}`, datas: [] } : null;
}

function TabelaDaFolha({ d, ...posicao }: Posicao & { d: FolhaDoMes }) {
  const qc = useQueryClient();
  const linhas: LinhaTabela[] = d.linhas.map((l) => ({
    vinculo_id: l.vinculo_id,
    nome: l.nome,
    avisos: [l.lancado?.mudou && "Mudou depois de lançado: confira na folha.", l.mudou_depois_da_aprovacao && "Mudou depois da aprovação.", ...l.avisos].filter(
      (x): x is string => !!x,
    ),
    lancado: l.lancado ?? null,
    celulas: d.colunas.map((c) => celulaDaFolha(l, c)),
    ajustavel: true,
  }));
  const [ajustando, setAjustando] = useState<AlvoFolha | null>(null);
  const [revogando, setRevogando] = useState<ConcessaoAplicada | null>(null);
  const { data: eu } = useQuery(consultaEu);
  const pode = eu?.capacidades.conceder_ajuste === true;
  return (
    <>
    <Tabela
      {...posicao}
      ajustar={pode ? (vinculo_id, nome, coluna, celula) => setAjustando({ vinculo_id, nome, coluna, celula, competencia: d.competencia }) : undefined}
      revogar={pode ? setRevogando : undefined}
      rotulo={`Folha de ${rotuloCompetencia(d.competencia)}`}
      colunas={d.colunas}
      linhas={linhas}
      marcar={async (vinculo, lancado) => {
        const p = await marcarLancado(d.competencia, vinculo, lancado);
        qc.setQueryData(consultaFolha(d.competencia).queryKey, p);
      }}
    />
      <Dialogo aberto={ajustando !== null} aoFechar={() => setAjustando(null)} titulo={ajustando ? `${completo(ajustando.coluna)} de ${ajustando.nome}` : ""} className="md:w-md">
        {ajustando && <FormValorFolha alvo={ajustando} aoFechar={() => setAjustando(null)} />}
      </Dialogo>
      <DialogoRevogar alvo={revogando} aoFechar={() => setRevogando(null)} />
    </>
  );
}

function TabelaDoComplemento({ d, ...posicao }: Posicao & { d: ComplementoFolha }) {
  const qc = useQueryClient();
  const linhas: LinhaTabela[] = d.linhas.map((l) => ({
    vinculo_id: l.vinculo_id,
    nome: l.nome,
    avisos: [],
    lancado: l.lancado ?? null,
    celulas: d.colunas.map((c) => celulaDoComplemento(l, c)),
  }));
  return (
    <Tabela
      {...posicao}
      rotulo={`Complemento de ${rotuloCompetencia(d.competencia)}`}
      colunas={d.colunas}
      linhas={linhas}
      marcar={async (vinculo, lancado) => {
        try {
          const c = await marcarComplemento(d.competencia, vinculo, lancado, d.versao!);
          qc.setQueryData(consultaComplemento(d.competencia).queryKey, c);
        } catch (e) {
          // 409: a versão mudou; relê antes de a pessoa digitar de novo.
          void qc.invalidateQueries({ queryKey: chavesFolha.competencia(d.competencia) });
          throw e;
        }
      }}
    />
  );
}

function Tabela({
  rotulo,
  colunas,
  linhas,
  marcar,
  ajustar,
  revogar,
  grande,
  atual,
  setAtual,
}: Posicao & {
  rotulo: string;
  colunas: ColunaFolha[];
  linhas: LinhaTabela[];
  marcar: (vinculo: string, lancado: boolean) => Promise<void>;
  ajustar?: ((vinculo: string, nome: string, coluna: ColunaFolha, celula: Celula | null) => void) | undefined;
  revogar?: ((c: ConcessaoAplicada) => void) | undefined;
}) {
  const avisar = useAvisar();
  const [copiado, setCopiado] = useState<string | null>(null);
  const corpo = useRef<HTMLTableSectionElement>(null);
  const n = linhas.length;
  const linha = Math.min(atual, n - 1);

  async function copiar(chave: string, texto: string) {
    try {
      await paraAreaDeTransferencia(texto);
      setCopiado(chave);
    } catch {
      avisar("Não deu para copiar.", "perigo");
    }
  }

  // O que acabou de ser clicado, antes de o servidor responder: estado local, para a caixa não voltar nem por um instante.
  const [pedido, setPedido] = useState<{ vinculo: string; lancado: boolean } | null>(null);
  const lancar = useMutation({
    mutationFn: ({ vinculo, lancado }: { vinculo: string; lancado: boolean }) => marcar(vinculo, lancado),
    onError: (e) => avisar(mensagemDeErro(e) ?? "Não foi possível marcar.", "perigo"),
    onSettled: () => setPedido(null),
  });

  // ↓ e ↑ andam de linha em linha (fora de balões e campos de texto).
  useEffect(() => {
    function tecla(e: KeyboardEvent) {
      if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
      if (e.altKey || e.ctrlKey || e.metaKey) return;
      if (e.target instanceof HTMLElement && e.target.closest("input[type=text], textarea, [data-flutuante], [role=listbox], [role=radiogroup]")) return;
      e.preventDefault();
      setAtual((i) => Math.max(0, Math.min(n - 1, Math.min(i, n - 1) + (e.key === "ArrowDown" ? 1 : -1))));
    }
    window.addEventListener("keydown", tecla);
    return () => window.removeEventListener("keydown", tecla);
  }, [n, setAtual]);
  useEffect(() => {
    corpo.current?.children[linha]?.scrollIntoView?.({ block: "nearest" });
  }, [linha]);

  const celula = cn("px-1.5 text-center tabular-nums", grande ? "py-3 text-xl font-semibold" : "py-1.5");
  return (
    <div className="overflow-x-auto rounded-3xl bg-superficie px-3 py-2 shadow-suave">
      <p role="status" className="sr-only">
        {copiado ? "Copiado." : ""}
      </p>
      <table aria-label={rotulo} className={cn("w-full", !grande && "text-sm")}>
        <thead>
          <tr className="border-b border-borda align-bottom text-xs text-texto-suave">
            <th scope="col" className="px-1.5 py-2 text-left font-semibold">
              Empregado
            </th>
            {colunas.map((c, j) => (
              <th key={c.medida} scope="col" className="px-1.5 py-2 font-semibold">
                {c.codigo && <span className="block text-base font-bold text-texto tabular-nums">{c.codigo}</span>}
                <span className={cn("block", !c.codigo && "text-sm font-bold text-texto")}>{c.rotulo}</span>
                <button
                  type="button"
                  aria-label={`Copiar a coluna ${curto(c)}`}
                  onClick={() => void copiar(`col-${c.medida}`, linhas.map((l) => l.celulas[j]?.texto ?? "").join("\n"))}
                  className="mx-auto mt-1 flex size-7 items-center justify-center rounded-lg text-texto-fraco transition-colors hover:bg-texto/8 hover:text-texto"
                >
                  {copiado === `col-${c.medida}` ? <Check aria-hidden className="size-4 text-sucesso" /> : <Copy aria-hidden className="size-4" />}
                </button>
              </th>
            ))}
            <th scope="col" className="px-1.5 py-2 font-semibold">
              Lançado
            </th>
          </tr>
        </thead>
        <tbody ref={corpo} className="divide-y divide-borda">
          {linhas.map((l, i) => (
            <tr key={l.vinculo_id} aria-current={i === linha ? "true" : undefined} onClick={() => setAtual(() => i)} className={cn(i === linha && "bg-primaria-fundo")}>
              <th scope="row" className={cn("px-1.5 text-left font-semibold", grande ? "py-3 text-lg" : "py-1.5")}>
                {l.nome}
                <Observacoes avisos={l.avisos} />
              </th>
              {colunas.map((c, j) => {
                const v = l.celulas[j];
                const chave = `${l.vinculo_id}-${c.medida}`;
                return (
                  <td key={c.medida} className={celula}>
                    {!v ? (
                      ajustar && l.ajustavel ? (
                        <button
                          type="button"
                          aria-label={`Ajustar ${curto(c)} de ${l.nome}`}
                          onClick={() => ajustar(l.vinculo_id, l.nome, c, null)}
                          className="rounded-lg px-2 text-texto-fraco transition-colors hover:bg-texto/10 hover:text-texto"
                        >
                          —
                        </button>
                      ) : (
                        <span aria-label="nada" className="text-texto-fraco">
                          —
                        </span>
                      )
                    ) : (
                      <span className="inline-flex flex-col items-center">
                        {v.resumo && <span className="text-xs font-normal text-texto-fraco">{v.resumo}</span>}
                        <span className="inline-flex items-center gap-0.5">
                          <button
                            type="button"
                            aria-label={`Copiar ${curto(c)} de ${l.nome}: ${v.texto}`}
                            onClick={() => void copiar(chave, v.texto)}
                            className={cn(
                              "rounded-lg px-1.5 py-0.5 transition-colors hover:bg-texto/10",
                              v.resumo && "bg-aviso/15 font-bold text-aviso",
                              copiado === chave && "bg-sucesso/15 text-sucesso",
                            )}
                          >
                            {v.texto}
                          </button>
                          {v.datas.length > 0 && (
                            <button
                              type="button"
                              aria-label={`Copiar as datas das faltas de ${l.nome}`}
                              onClick={() => void copiar(`${chave}-datas`, v.datas.join("\n"))}
                              className="grid size-7 place-items-center rounded-lg text-texto-fraco transition-colors hover:bg-texto/10 hover:text-texto"
                            >
                              {copiado === `${chave}-datas` ? <Check aria-hidden className="size-4 text-sucesso" /> : <CalendarDays aria-hidden className="size-4" />}
                            </button>
                          )}
                          {v.parcelas && (
                            <ComoChegou
                              titulo={`${completo(c)} de ${l.nome}`}
                              parcelas={v.parcelas}
                              datas={v.datas}
                              total={v.texto}
                              ajuste={v.ajuste}
                              dias={c.medida === "dias_faltas"}
                              aoAjustar={ajustar && l.ajustavel ? () => ajustar(l.vinculo_id, l.nome, c, v) : undefined}
                              aoRevogar={revogar}
                            />
                          )}
                        </span>
                        {v.ajuste && <SeloAjustado />}
                        {v.ajuste?.revisar && <span className="text-xs font-normal text-aviso">revisar</span>}
                        {v.resumo &&
                          v.datas.map((x) => (
                            <span key={x} className="text-xs font-normal">
                              + {x}
                            </span>
                          ))}
                        {v.datasRemovidas?.map((x) => (
                          <span key={x} className="text-xs font-normal text-texto-fraco">
                            − {x}
                          </span>
                        ))}
                      </span>
                    )}
                  </td>
                );
              })}
              <td className={celula}>
                <input
                  type="checkbox"
                  aria-label={`Lançado na folha: ${l.nome}`}
                  checked={pedido?.vinculo === l.vinculo_id ? pedido.lancado : !!l.lancado}
                  disabled={lancar.isPending}
                  onChange={(e) => {
                    const novo = { vinculo: l.vinculo_id, lancado: e.target.checked };
                    setPedido(novo);
                    lancar.mutate(novo);
                  }}
                  className={cn("accent-primaria", grande ? "size-6" : "size-4")}
                />
                {l.lancado && (
                  <span className="block text-xs font-normal text-texto-fraco">
                    {l.lancado.por ?? ""} {formatarData(l.lancado.em.slice(0, 10)).slice(0, 5)}
                  </span>
                )}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

/** Avisos da linha: o que o servidor apontou e o que mudou depois de aprovado ou lançado. */
function Observacoes({ avisos }: { avisos: string[] }) {
  if (!avisos.length) return null;
  return (
    <span className="flex flex-col text-xs font-normal text-aviso">
      {avisos.map((a) => (
        <span key={a} className="flex items-start gap-1">
          <TriangleAlert aria-hidden className="mt-0.5 size-3.5 shrink-0" />
          {a}
        </span>
      ))}
    </span>
  );
}

function ComoChegou({
  titulo,
  parcelas,
  datas,
  total,
  ajuste,
  dias,
  aoAjustar,
  aoRevogar,
}: {
  titulo: string;
  parcelas: ParcelaFolha[];
  datas: string[];
  total: string;
  ajuste?: AjusteCelula | undefined;
  dias: boolean;
  aoAjustar?: (() => void) | undefined;
  aoRevogar?: ((c: ConcessaoAplicada) => void) | undefined;
}) {
  const medida = (v: number) => (dias ? String(v) : hhhmm(v));
  const ancora = useRef<HTMLButtonElement>(null);
  const [aberto, setAberto] = useState(false);
  return (
    <>
      <button
        ref={ancora}
        type="button"
        aria-label={`Como chegou: ${titulo}`}
        aria-expanded={aberto}
        onClick={() => setAberto((a) => !a)}
        className="grid size-6 place-items-center rounded-md text-texto-fraco transition-colors hover:bg-texto/10 hover:text-texto"
      >
        <Info aria-hidden className="size-3.5" />
      </button>
      <Balao ancora={ancora} aberto={aberto} aoFechar={() => setAberto(false)} rotulo={`Como chegou: ${titulo}`} lado="abaixo-fim" className="md:w-md">
        <div className="flex flex-col gap-2 text-left text-sm font-normal">
          <p className="font-display text-base font-semibold">{titulo}</p>
          {ajuste && (
            <BlocoAjustado
              calculado={medida(ajuste.calculado)}
              concedido={medida(ajuste.valor)}
              concessoes={ajuste.concessoes}
              aoRevogar={
                aoRevogar &&
                ((c) => {
                  setAberto(false);
                  aoRevogar(c);
                })
              }
            />
          )}
          <ul className="flex flex-col divide-y divide-borda">
            {parcelas.map((p) => (
              <li key={`${p.data}-${p.texto}`} className="flex items-baseline justify-between gap-3 py-1.5">
                <span>
                  <span className="tabular-nums">{formatarData(p.data)}</span> <span className="text-texto-suave">{p.texto}</span>
                </span>
                <span className="shrink-0 tabular-nums">{horas(p.minutos)}</span>
              </li>
            ))}
            {datas.map((x) => (
              <li key={x} className="py-1.5 tabular-nums">
                {x}
              </li>
            ))}
          </ul>
          <p className="flex justify-between font-semibold">
            <span>Total</span>
            <span className="tabular-nums">{total}</span>
          </p>
          {aoAjustar && (
            <Botao
              tamanho="pequeno"
              variante="fantasma"
              className="self-end"
              onClick={() => {
                setAberto(false);
                aoAjustar();
              }}
            >
              Ajustar
            </Botao>
          )}
        </div>
      </Balao>
    </>
  );
}

const horas = (m: number) => `${Math.floor(m / 60)}:${String(m % 60).padStart(2, "0")}`;
/** O formato em que se digita na folha (`hhh:mm`). */
const hhhmm = (m: number) => `${m < 0 ? "-" : ""}${String(Math.floor(Math.abs(m) / 60)).padStart(3, "0")}:${String(Math.abs(m) % 60).padStart(2, "0")}`;

type AlvoFolha = { vinculo_id: string; nome: string; coluna: ColunaFolha; celula: Celula | null; competencia: string };

/** Valor final de uma célula da folha (D46): horas em `h:mm`, faltas em dias. */
function FormValorFolha({ alvo, aoFechar }: { alvo: AlvoFolha; aoFechar: () => void }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const dias = alvo.coluna.medida === "dias_faltas";
  const [texto, setTexto] = useState(alvo.celula?.texto ?? "");
  const [motivo, setMotivo] = useState("");
  const [erro, setErro] = useState<{ valor?: string; motivo?: string; geral?: string }>({});
  const [enviando, setEnviando] = useState(false);
  const chave = useRef(crypto.randomUUID());

  async function enviar() {
    const t = texto.trim();
    const h = /^(\d{1,3}):([0-5]\d)$/.exec(t);
    const valor = dias ? (/^\d{1,2}$/.test(t) ? Number(t) : null) : h ? Number(h[1]) * 60 + Number(h[2]) : null;
    const e = { ...(valor == null ? { valor: dias ? "Informe os dias." : "Use horas:minutos (ex.: 12:30)." } : {}), ...(!motivo.trim() ? { motivo: "Informe o motivo." } : {}) };
    setErro(e);
    if (Object.keys(e).length) return;
    setEnviando(true);
    try {
      await conceder(
        { tipo: "valor", vinculo_id: alvo.vinculo_id, competencia: alvo.competencia, medida: alvo.coluna.medida, valor: valor!, motivo: motivo.trim() },
        chave.current,
      );
      relerAposConcessao(qc);
      avisar("Ajuste salvo.");
      aoFechar();
    } catch (x) {
      setErro({ geral: mensagemDeErro(x) ?? "Não foi possível salvar." });
      chave.current = crypto.randomUUID();
    } finally {
      setEnviando(false);
    }
  }

  return (
    <form
      noValidate
      className="flex flex-col gap-4"
      onSubmit={(e) => {
        e.preventDefault();
        void enviar();
      }}
    >
      <Campo rotulo="Valor final" autoComplete="off" data-autofocus value={texto} onChange={(e) => setTexto(e.target.value)} erro={erro.valor} />
      <Campo rotulo="Motivo" autoComplete="off" value={motivo} onChange={(e) => setMotivo(e.target.value)} erro={erro.motivo} />
      {erro.geral && <Aviso tom="perigo">{erro.geral}</Aviso>}
      <div className="flex justify-end gap-2">
        <Botao variante="fantasma" onClick={aoFechar}>
          Cancelar
        </Botao>
        <Botao type="submit" carregando={enviando}>
          Salvar
        </Botao>
      </div>
    </form>
  );
}
