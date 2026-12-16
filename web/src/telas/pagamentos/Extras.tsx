// Extras e avulsos (F3, fatia 1): os extras a pagar, agrupados por beneficiário, e os pagos. Escolher vários do mesmo
// beneficiário → um PIX com data (a sugerida vem do servidor, D31). Desfazer = estorno: os dois lançamentos ficam no
// livro e os extras voltam para "A pagar". Valor gravado no extra, totais e quitação são do servidor.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useSearch } from "@tanstack/react-router";
import { Building2, HandCoins, Undo2, UserRound } from "lucide-react";
import { type ReactNode, useRef, useState } from "react";
import { consultaEu } from "@/api/consultas";
import { MODALIDADES } from "@/api/ocorrencias";
import {
  type Beneficiario as TipoBeneficiario,
  chavesPagamentos,
  consultaExtras,
  estornar,
  type ExtraLinha,
  type GrupoExtras,
  type CalculoHolerite,
  type ListaExtras,
  MOTIVO_DESFAZER,
  type NovoArquivo,
  permissoesPagamento,
  quitarExtras,
} from "@/api/pagamentos";
import { formatarReais } from "@/componentes/pessoas/edicao";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { CampoData } from "@/componentes/ui/data";
import { Dialogo } from "@/componentes/ui/dialogo";
import { Segmentos } from "@/componentes/ui/segmentos";
import { formatarData } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { ddmm, formatarPercentual } from "@/telas/ocorrencias/entrada";
import { CaixaSelecao } from "@/telas/pessoas/Lote";
import { Comprovante, Valor } from "./pecas";

export type BuscaExtras = { aba?: "pagos" | undefined };

export function TelaExtras() {
  const busca = useSearch({ strict: false }) as BuscaExtras;
  const navigate = useNavigate();
  const { data: eu } = useQuery(consultaEu);
  const { lancar } = permissoesPagamento(eu);
  const aba = busca.aba ?? "a_pagar";
  return (
    <div className="flex flex-col gap-5">
      <h1 className="text-3xl font-bold tracking-tight">Extras e avulsos</h1>
      <Segmentos
        rotulo="Situação"
        opcoes={[
          { valor: "a_pagar", rotulo: "A pagar" },
          { valor: "pagos", rotulo: "Pagos" },
        ]}
        valor={aba}
        aoMudar={(v) => void navigate({ to: "/extras", search: { aba: v === "pagos" ? "pagos" : undefined }, replace: true } as never)}
        className="self-start"
      />
      {aba === "pagos" ? <Pagos lancar={lancar} /> : <APagar lancar={lancar} />}
    </div>
  );
}

const emAberto = (e: ExtraLinha) => e.situacao === "a_pagar" || e.situacao === "a_pagar_holerite";
/** `impedimento` (D52): externo sem telefone ou chave PIX não é pago até completar o cadastro. */
const pagavel = (e: ExtraLinha) => emAberto(e) && !e.impedimento && e.valor_sugerido_centavos != null;
/** Holerite e PIX não se quitam juntos (o servidor recusa `meios_diferentes`). */
type MeioExtra = "holerite" | "pix";
const meioDo = (e: ExtraLinha): MeioExtra => (e.situacao === "a_pagar_holerite" ? "holerite" : "pix");
const soma = (es: ExtraLinha[]) => es.reduce((t, e) => t + (pagavel(e) ? e.valor_sugerido_centavos! : 0), 0);
const rotuloModalidade = (e: ExtraLinha) => MODALIDADES.find((m) => m.valor === e.modalidade)?.rotulo ?? "Extra";

// ── A pagar ─────────────────────────────────────────────────────────────────────────────────────────────────────────

function APagar({ lancar }: { lancar: boolean }) {
  const q = useQuery(consultaExtras("a_pagar"));
  const [selecao, setSelecao] = useState<Selecao>(null);
  const [pagando, setPagando] = useState<Pagando | null>(null);
  // O diálogo fica montado mesmo com a lista vazia (o aviso do pagamento nasce dentro dele) e guarda os extras escolhidos.
  const dialogo = (
    <Dialogo aberto={pagando !== null} aoFechar={() => setPagando(null)} titulo={pagando ? `Pagar ${pagando.beneficiario.nome}` : ""} className="md:w-md">
      {pagando && (
        <FormPagar
          {...pagando}
          aoFechar={(pago) => {
            setPagando(null);
            if (pago) setSelecao(null);
          }}
        />
      )}
    </Dialogo>
  );
  return (
    <>
      {q.isError ? (
        <Aviso tom="perigo">{mensagemDeErro(q.error)}</Aviso>
      ) : !q.data ? (
        <div className="esqueleto h-40 rounded-3xl" />
      ) : q.data.grupos.length === 0 ? (
        <Vazio>Nenhum extra a pagar.</Vazio>
      ) : (
        <ListaAPagar lista={q.data} lancar={lancar} selecao={selecao} setSelecao={setSelecao} aoPagar={setPagando} />
      )}
      {dialogo}
    </>
  );
}

type Pagando = { beneficiario: TipoBeneficiario; extras: ExtraLinha[]; meio: MeioExtra; dataSugerida: string };
type Selecao = { beneficiario: string; meio: MeioExtra; ids: string[] } | null;

function ListaAPagar({
  lista: { grupos, data_sugerida },
  lancar,
  selecao,
  setSelecao,
  aoPagar,
}: {
  lista: ListaExtras;
  lancar: boolean;
  selecao: Selecao;
  setSelecao: (f: (s: Selecao) => Selecao) => void;
  aoPagar: (p: Pagando) => void;
}) {
  const grupoEscolhido = grupos.find((g) => g.beneficiario.id === selecao?.beneficiario);
  const escolhidos = grupoEscolhido?.extras.filter((e) => selecao!.ids.includes(e.ocorrencia_id)) ?? [];

  // Escolher de outro beneficiário ou de outro meio recomeça a escolha.
  function marcar(g: GrupoExtras, meio: MeioExtra, ids: string[], marcar: boolean) {
    setSelecao((s) => {
      const atuais = s?.beneficiario === g.beneficiario.id && s.meio === meio ? s.ids : [];
      const novos = marcar ? [...new Set([...atuais, ...ids])] : atuais.filter((i) => !ids.includes(i));
      return novos.length ? { beneficiario: g.beneficiario.id, meio, ids: novos } : null;
    });
  }

  return (
    <div className="flex flex-col gap-4">
      <ul aria-label="A pagar" className="flex flex-col gap-3">
        {grupos.map((g) => {
          const marcados = selecao?.beneficiario === g.beneficiario.id ? selecao.ids : [];
          // "Todos" é do meio já escolhido no grupo, ou do primeiro extra pagável.
          const meioGrupo = selecao?.beneficiario === g.beneficiario.id ? selecao.meio : g.extras.find(pagavel) && meioDo(g.extras.find(pagavel)!);
          const pagaveis = g.extras.filter((e) => pagavel(e) && meioDo(e) === meioGrupo).map((e) => e.ocorrencia_id);
          return (
            <li key={g.beneficiario.id} aria-label={g.beneficiario.nome} className="anima-item rounded-3xl bg-superficie px-3 py-3 shadow-suave sm:px-4">
              <div className="flex items-center gap-2 pb-1">
                {lancar &&
                  (pagaveis.length > 0 ? (
                    <CaixaSelecao
                      rotulo={`Escolher todos de ${g.beneficiario.nome}`}
                      marcada={marcados.length === 0 ? false : marcados.length === pagaveis.length ? true : "algumas"}
                      aoMudar={(m) => marcar(g, meioGrupo!, pagaveis, m)}
                    />
                  ) : (
                    <span aria-hidden className="size-8 shrink-0" />
                  ))}
                <Beneficiario b={g.beneficiario} />
                {g.extras.some(pagavel) && <Valor centavos={g.total_centavos} className="ml-auto pr-1 text-lg" />}
              </div>
              <ul className="flex flex-col">
                {g.extras.map((e) => (
                  <LinhaExtra key={e.ocorrencia_id} e={e}>
                    {lancar && pagavel(e) ? (
                      <CaixaSelecao
                        rotulo={`Escolher o extra de ${ddmm(e.data)}`}
                        marcada={marcados.includes(e.ocorrencia_id)}
                        aoMudar={(m) => marcar(g, meioDo(e), [e.ocorrencia_id], m)}
                      />
                    ) : (
                      lancar && <span aria-hidden className="size-8 shrink-0" />
                    )}
                  </LinhaExtra>
                ))}
              </ul>
            </li>
          );
        })}
      </ul>
      {escolhidos.length > 0 && grupoEscolhido && (
        <div className="sticky bottom-4 z-10 flex items-center gap-3 self-center rounded-full bg-superficie-elevada py-2 pr-2 pl-5 shadow-suave max-md:bottom-20 max-md:self-stretch">
          <span className="text-sm tabular-nums">
            {escolhidos.length === 1 ? "1 extra" : `${escolhidos.length} extras`} · <span className="font-semibold">{formatarReais(soma(escolhidos))}</span>
          </span>
          <Botao className="ml-auto" onClick={() => aoPagar({ beneficiario: grupoEscolhido.beneficiario, extras: escolhidos, meio: selecao!.meio, dataSugerida: data_sugerida })}>
            <HandCoins aria-hidden className="size-4" />
            Pagar
          </Botao>
        </div>
      )}
    </div>
  );
}

function Beneficiario({ b }: { b: TipoBeneficiario }) {
  const Icone = b.tipo === "fornecedor" ? Building2 : UserRound;
  return (
    <span className="flex min-w-0 items-center gap-2">
      <Icone aria-hidden className="size-4 shrink-0 text-texto-fraco" />
      <span className="truncate font-semibold">{b.nome}</span>
      {(b.tipo === "fornecedor" || b.externo) && <span className="shrink-0 text-sm text-texto-fraco">{b.tipo === "fornecedor" ? "Empresa" : "Externo"}</span>}
    </span>
  );
}

function LinhaExtra({ e, children }: { e: ExtraLinha; children?: ReactNode }) {
  const [comoChegou, setComoChegou] = useState(false);
  const detalhe = [e.cobre_nome && `cobriu ${e.cobre_nome}`, e.observacao].filter(Boolean).join(" · ");
  return (
    <li className="flex flex-col border-t border-texto/6 py-1.5 first:border-t-0">
      <div className="flex items-center gap-2">
      {children}
      <span className="w-12 shrink-0 font-medium tabular-nums">{ddmm(e.data)}</span>
      <span className="flex min-w-0 flex-1 flex-col">
        <span className="truncate text-sm">{rotuloModalidade(e)}</span>
        {detalhe && <span className="truncate text-xs text-texto-fraco">{detalhe}</span>}
        {e.situacao === "a_pagar_holerite" && e.holerite_a_definir && <span className="text-xs text-aviso">{e.holerite_a_definir}</span>}
        {emAberto(e) && e.impedimento && <span className="text-xs text-aviso">{e.impedimento}</span>}
      </span>
      {e.calculo_holerite && (
        <Botao variante="fantasma" tamanho="pequeno" aria-expanded={comoChegou} onClick={() => setComoChegou((c) => !c)}>
          Como chegou
        </Botao>
      )}
      {e.situacao === "a_pagar_holerite" && e.valor_sugerido_centavos == null ? (
        <span className="shrink-0 rounded-full bg-aviso-fundo px-2 py-0.5 text-xs font-medium text-aviso">A definir</span>
      ) : e.situacao === "pago_legado" ? (
        <span className="shrink-0 rounded-full bg-texto/8 px-2 py-0.5 text-xs font-medium text-texto-suave">Pago (legado)</span>
      ) : (e.pagamento?.valor_centavos ?? e.valor_sugerido_centavos) != null ? (
        <Valor centavos={(e.pagamento?.valor_centavos ?? e.valor_sugerido_centavos)!} className="shrink-0 pr-1" />
      ) : (
        <span className="shrink-0 pr-1 text-sm text-texto-fraco">Sem valor</span>
      )}
      </div>
      {comoChegou && e.calculo_holerite && <ComoChegou c={e.calculo_holerite} />}
    </li>
  );
}

/** Memória do cálculo do extra no contracheque (D36), como o servidor gravou. */
function ComoChegou({ c }: { c: CalculoHolerite }) {
  return (
    <p className="ml-14 pt-1 text-sm text-texto-suave tabular-nums">
      {c.cargo_nome}: {formatarReais(c.salario_centavos)} ÷ {c.divisor} × {c.horas} h × (1 + {formatarPercentual(c.adicional)}) ={" "}
      <span className="font-medium text-texto">{formatarReais(c.valor_centavos)}</span>
    </p>
  );
}

function FormPagar({ extras, beneficiario, meio, dataSugerida, aoFechar }: Pagando & { aoFechar: (pago: boolean) => void }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const [data, setData] = useState<string | null>(dataSugerida);
  const [comprovante, setComprovante] = useState<NovoArquivo | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  const [salvando, setSalvando] = useState(false);
  const chave = useRef(crypto.randomUUID());
  const total = soma(extras);

  async function pagar() {
    if (!data) return setErro("Informe a data.");
    setSalvando(true);
    setErro(null);
    try {
      const l = await quitarExtras({ data, itens: extras.map((e) => ({ ocorrencia_id: e.ocorrencia_id })), comprovante }, chave.current);
      void qc.invalidateQueries({ queryKey: chavesPagamentos.todos });
      aoFechar(true);
      avisar(`${formatarReais(l.valor_centavos)} pagos a ${beneficiario.nome}.`, "sucesso", {
        acao: {
          rotulo: "Desfazer",
          aoClicar: () =>
            void estornar(l.id, MOTIVO_DESFAZER, crypto.randomUUID())
              .then(() => {
                void qc.invalidateQueries({ queryKey: chavesPagamentos.todos });
                avisar("Pagamento estornado.");
              })
              .catch((x) => avisar(mensagemDeErro(x) ?? "Não foi possível estornar.", "perigo")),
        },
      });
    } catch (x) {
      setErro(mensagemDeErro(x));
      void qc.invalidateQueries({ queryKey: chavesPagamentos.extras("a_pagar") });
    } finally {
      setSalvando(false);
    }
  }

  return (
    <form
      noValidate
      onSubmit={(e) => {
        e.preventDefault();
        void pagar();
      }}
      className="flex flex-col gap-4"
    >
      <ul aria-label="Extras" className="flex flex-col rounded-2xl bg-texto/4 px-3">
        {extras.map((e) => (
          <LinhaExtra key={e.ocorrencia_id} e={e} />
        ))}
      </ul>
      <div className="flex items-baseline justify-between gap-3">
        <span className="min-w-0 truncate text-sm text-texto-suave">
          {meio === "holerite" ? "Contracheque" : beneficiario.pix_chave ? `PIX · ${beneficiario.pix_chave}` : "PIX"}
        </span>
        <Valor centavos={total} className="text-2xl" />
      </div>
      <CampoData rotulo={meio === "holerite" ? "Data" : "Data do PIX"} valor={data} aoMudar={setData} />
      <Comprovante valor={comprovante} aoMudar={setComprovante} />
      {erro && <Aviso tom="perigo">{erro}</Aviso>}
      <div className="flex justify-end gap-2">
        <Botao variante="fantasma" onClick={() => aoFechar(false)}>
          Cancelar
        </Botao>
        <Botao type="submit" carregando={salvando} disabled={!data}>
          Pagar {formatarReais(total)}
        </Botao>
      </div>
    </form>
  );
}

// ── Pagos ───────────────────────────────────────────────────────────────────────────────────────────────────────────

type Pagamento = { id: string; data: string; total: number; extras: ExtraLinha[] };

/** Os extras pagos de um beneficiário, juntos por lançamento (um PIX), do mais novo ao mais antigo. */
function porLancamento(g: GrupoExtras): Pagamento[] {
  const m = new Map<string, Pagamento>();
  for (const e of g.extras) {
    if (!e.pagamento) continue;
    const p = m.get(e.pagamento.lancamento_id) ?? { id: e.pagamento.lancamento_id, data: e.pagamento.data, total: 0, extras: [] };
    p.total += e.pagamento.valor_centavos;
    p.extras.push(e);
    m.set(p.id, p);
  }
  return [...m.values()].sort((a, b) => b.data.localeCompare(a.data));
}

function Pagos({ lancar }: { lancar: boolean }) {
  const q = useQuery(consultaExtras("pagos"));
  const [estornando, setEstornando] = useState<{ nome: string; p: Pagamento } | null>(null);
  // O diálogo fica montado mesmo com a lista vazia: o aviso do estorno nasce dentro dele.
  const dialogo = (
    <Dialogo aberto={estornando !== null} aoFechar={() => setEstornando(null)} titulo="Estornar pagamento" className="md:w-md">
      {estornando && <FormEstorno nome={estornando.nome} p={estornando.p} aoFechar={() => setEstornando(null)} />}
    </Dialogo>
  );
  return (
    <>
      {q.isError ? (
        <Aviso tom="perigo">{mensagemDeErro(q.error)}</Aviso>
      ) : !q.data ? (
        <div className="esqueleto h-40 rounded-3xl" />
      ) : q.data.grupos.length === 0 ? (
        <Vazio>Nenhum extra pago.</Vazio>
      ) : (
        <ListaPagos lista={q.data} lancar={lancar} aoEstornar={setEstornando} />
      )}
      {dialogo}
    </>
  );
}

function ListaPagos({ lista, lancar, aoEstornar }: { lista: ListaExtras; lancar: boolean; aoEstornar: (e: { nome: string; p: Pagamento }) => void }) {
  return (
      <ul aria-label="Pagos" className="flex flex-col gap-3">
        {lista.grupos.map((g) => {
          const legado = g.extras.filter((e) => !e.pagamento);
          return (
            <li key={g.beneficiario.id} aria-label={g.beneficiario.nome} className="anima-item rounded-3xl bg-superficie px-4 py-3 shadow-suave">
              <div className="flex items-center gap-2 pb-1">
                <Beneficiario b={g.beneficiario} />
                <Valor centavos={g.total_centavos} className="ml-auto text-lg" />
              </div>
              {porLancamento(g).map((p) => (
                <section key={p.id} aria-label={`PIX de ${formatarData(p.data)}`} className="border-t border-texto/6 pt-1">
                  <div className="flex items-center gap-2 py-1">
                    <span className="text-sm text-texto-suave tabular-nums">PIX em {formatarData(p.data)}</span>
                    {lancar && (
                      <Botao variante="fantasma" tamanho="pequeno" className="ml-auto" onClick={() => aoEstornar({ nome: g.beneficiario.nome, p })}>
                        <Undo2 aria-hidden className="size-4" />
                        Estornar
                      </Botao>
                    )}
                  </div>
                  <ul className="flex flex-col">
                    {p.extras.map((e) => (
                      <LinhaExtra key={e.ocorrencia_id} e={e} />
                    ))}
                  </ul>
                </section>
              ))}
              {legado.length > 0 && (
                <ul className="flex flex-col border-t border-texto/6">
                  {legado.map((e) => (
                    <LinhaExtra key={e.ocorrencia_id} e={e} />
                  ))}
                </ul>
              )}
            </li>
          );
        })}
      </ul>
  );
}

function FormEstorno({ nome, p, aoFechar }: { nome: string; p: Pagamento; aoFechar: () => void }) {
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
      await estornar(p.id, motivo.trim(), chave.current);
      void qc.invalidateQueries({ queryKey: chavesPagamentos.todos });
      aoFechar();
      avisar(p.extras.length === 1 ? "Estornado. O extra voltou para A pagar." : "Estornado. Os extras voltaram para A pagar.");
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
        {nome} · PIX de {formatarData(p.data)} · <Valor centavos={p.total} />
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

function Vazio({ children }: { children: ReactNode }) {
  return <p className="rounded-3xl bg-superficie px-5 py-10 text-center text-texto-suave shadow-suave">{children}</p>;
}
