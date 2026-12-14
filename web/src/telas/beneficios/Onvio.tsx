// Pacote Onvio (F3, fatia 4; D40): a mesma tabela do "Lançamento de Rubricas", para digitar lá. Cada célula e cada
// coluna copiam no formato `hhh:mm`; "Dias faltas" copia as datas; "lançado" não muda o fechamento. No modo meia tela a
// tabela ocupa a janela, com letra grande, e ↓/↑ andam de linha em linha.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useSearch } from "@tanstack/react-router";
import { CalendarDays, Check, Copy, Info, Maximize2, Minimize2, TriangleAlert } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { chavesOnvio, consultaOnvio, type LinhaOnvio, marcarLancado, type PacoteOnvio, type ParcelaOnvio } from "@/api/onvio";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Balao } from "@/componentes/ui/balao";
import { Botao } from "@/componentes/ui/botao";
import { formatarData, hoje } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { cn } from "@/lib/utils";
import { SeletorCompetencia } from "@/telas/ocorrencias/Competencia";
import { rotuloCompetencia } from "@/telas/ocorrencias/entrada";

/** As seis rubricas, na ordem da tela do Onvio. */
const COLUNAS = [
  { chave: "adicional_noturno", codigo: "25", nome: "Adicional noturno" },
  { chave: "horas_extras_100", codigo: "200", nome: "Horas extras 100%" },
  { chave: "dias_faltas", codigo: "8792", nome: "Dias faltas" },
  { chave: "horas_falta_parcial", codigo: "8069", nome: "Falta parcial" },
  { chave: "horas_extras_60", codigo: "160", nome: "Horas extras 60%" },
  { chave: "feriado_trabalhado", codigo: "326", nome: "Feriado trabalhado" },
] as const;
type Coluna = (typeof COLUNAS)[number];

/** O que se digita na célula; vazio quando é zero. */
function textoDaCelula(l: LinhaOnvio, c: Coluna): string {
  if (c.chave === "dias_faltas") return l.celulas.dias_faltas.dias ? String(l.celulas.dias_faltas.dias) : "";
  return l.celulas[c.chave].texto;
}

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

export function TelaOnvio() {
  const busca = useSearch({ strict: false }) as { competencia?: string };
  const navigate = useNavigate();
  const competencia = busca.competencia ?? hoje().slice(0, 7);
  const q = useQuery(consultaOnvio(competencia));
  const [meia, setMeia] = useState(false);
  const [atual, setAtual] = useState(0);
  const d = q.data;
  const tela = (
    <div className={cn("flex flex-col gap-4", meia && "fixed inset-0 z-40 overflow-auto bg-fundo p-4")}>
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex flex-wrap items-center gap-3">
          <h1 className={cn("font-bold tracking-tight", meia ? "text-xl" : "text-3xl")}>Pacote Onvio</h1>
          {d && (
            <span className={cn("rounded-full px-2.5 py-0.5 text-sm font-semibold", d.situacao === "aprovado" ? "bg-sucesso/15 text-sucesso" : "bg-aviso/15 text-aviso")}>
              {d.situacao === "aprovado" ? `Aprovado${d.versao ? ` v${d.versao}` : ""}` : "Rascunho"}
            </span>
          )}
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <SeletorCompetencia competencia={competencia} aoMudar={(c) => void navigate({ to: "/beneficios/onvio", search: { competencia: c }, replace: true } as never)} />
          <Botao variante="secundaria" aria-pressed={meia} onClick={() => setMeia((m) => !m)}>
            {meia ? <Minimize2 aria-hidden className="size-4" /> : <Maximize2 aria-hidden className="size-4" />}
            Meia tela
          </Botao>
        </div>
      </div>
      {q.isError ? (
        <Aviso tom="perigo">{mensagemDeErro(q.error)}</Aviso>
      ) : !d ? (
        <div className="esqueleto h-60 rounded-3xl" />
      ) : (
        <>
          {d.avisos.map((a) => (
            <Aviso key={a} tom="aviso">
              {a}
            </Aviso>
          ))}
          {d.linhas.length === 0 ? (
            <p className="rounded-3xl bg-superficie px-5 py-10 text-center text-texto-suave shadow-suave">Ninguém para lançar.</p>
          ) : (
            <Tabela d={d} grande={meia} atual={atual} setAtual={setAtual} />
          )}
        </>
      )}
    </div>
  );
  // A meia tela cobre a janela inteira: vai para o `body`, porque o conteúdo da casca prende o `position: fixed`.
  return meia ? createPortal(tela, document.body) : tela;
}

function Tabela({ d, grande, atual, setAtual }: { d: PacoteOnvio; grande: boolean; atual: number; setAtual: (f: (i: number) => number) => void }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const [copiado, setCopiado] = useState<string | null>(null);
  const corpo = useRef<HTMLTableSectionElement>(null);
  const n = d.linhas.length;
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
    mutationFn: ({ vinculo, lancado }: { vinculo: string; lancado: boolean }) => marcarLancado(d.competencia, vinculo, lancado),
    onSuccess: (p) => qc.setQueryData(chavesOnvio.competencia(p.competencia), p),
    onError: (e) => avisar(mensagemDeErro(e) ?? "Não foi possível marcar.", "perigo"),
    onSettled: () => setPedido(null),
  });

  // ↓ e ↑ andam de linha em linha (fora de balões e campos de texto).
  useEffect(() => {
    function tecla(e: KeyboardEvent) {
      if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
      if (e.altKey || e.ctrlKey || e.metaKey) return;
      if (e.target instanceof HTMLElement && e.target.closest("input[type=text], textarea, [data-flutuante], [role=listbox]")) return;
      e.preventDefault();
      setAtual((i) => Math.max(0, Math.min(n - 1, Math.min(i, n - 1) + (e.key === "ArrowDown" ? 1 : -1))));
    }
    window.addEventListener("keydown", tecla);
    return () => window.removeEventListener("keydown", tecla);
  }, [n]);
  useEffect(() => {
    corpo.current?.children[linha]?.scrollIntoView?.({ block: "nearest" });
  }, [linha]);

  const celula = cn("px-1.5 text-center tabular-nums", grande ? "py-3 text-xl font-semibold" : "py-1.5");
  return (
    <div className="overflow-x-auto rounded-3xl bg-superficie px-3 py-2 shadow-suave">
      <p role="status" className="sr-only">
        {copiado ? "Copiado." : ""}
      </p>
      <table aria-label={`Lançamento de rubricas de ${rotuloCompetencia(d.competencia)}`} className={cn("w-full", !grande && "text-sm")}>
        <thead>
          <tr className="border-b border-borda align-bottom text-xs text-texto-suave">
            <th scope="col" className="px-1.5 py-2 text-left font-semibold">
              Empregado
            </th>
            {COLUNAS.map((c) => (
              <th key={c.chave} scope="col" className="px-1.5 py-2 font-semibold">
                <span className="block text-base font-bold text-texto tabular-nums">{c.codigo}</span>
                <span className="block">{c.nome}</span>
                <button
                  type="button"
                  aria-label={`Copiar a coluna ${c.codigo}`}
                  onClick={() => void copiar(`col-${c.chave}`, d.linhas.map((l) => textoDaCelula(l, c)).join("\n"))}
                  className="mx-auto mt-1 flex size-7 items-center justify-center rounded-lg text-texto-fraco transition-colors hover:bg-texto/8 hover:text-texto"
                >
                  {copiado === `col-${c.chave}` ? <Check aria-hidden className="size-4 text-sucesso" /> : <Copy aria-hidden className="size-4" />}
                </button>
              </th>
            ))}
            <th scope="col" className="px-1.5 py-2 font-semibold">
              Lançado
            </th>
          </tr>
        </thead>
        <tbody ref={corpo} className="divide-y divide-borda">
          {d.linhas.map((l, i) => (
            <tr key={l.vinculo_id} aria-current={i === linha ? "true" : undefined} onClick={() => setAtual(() => i)} className={cn(i === linha && "bg-primaria-fundo")}>
              <th scope="row" className={cn("px-1.5 text-left font-semibold", grande ? "py-3 text-lg" : "py-1.5")}>
                {l.nome}
                <Observacoes l={l} />
              </th>
              {COLUNAS.map((c) => {
                const texto = textoDaCelula(l, c);
                const chave = `${l.vinculo_id}-${c.chave}`;
                const parcelas = c.chave === "dias_faltas" ? [] : l.celulas[c.chave].como_chegou;
                const datas = c.chave === "dias_faltas" ? l.celulas.dias_faltas.datas : [];
                return (
                  <td key={c.chave} className={celula}>
                    {texto === "" ? (
                      <span aria-label="nada" className="text-texto-fraco">
                        —
                      </span>
                    ) : (
                      <span className="inline-flex items-center gap-0.5">
                        <button
                          type="button"
                          aria-label={`Copiar ${c.codigo} de ${l.nome}: ${texto}`}
                          onClick={() => void copiar(chave, texto)}
                          className={cn("rounded-lg px-1.5 py-0.5 transition-colors hover:bg-texto/10", copiado === chave && "bg-sucesso/15 text-sucesso")}
                        >
                          {texto}
                        </button>
                        {datas.length > 0 && (
                          <button
                            type="button"
                            aria-label={`Copiar as datas das faltas de ${l.nome}`}
                            onClick={() => void copiar(`${chave}-datas`, datas.join("\n"))}
                            className="grid size-7 place-items-center rounded-lg text-texto-fraco transition-colors hover:bg-texto/10 hover:text-texto"
                          >
                            {copiado === `${chave}-datas` ? <Check aria-hidden className="size-4 text-sucesso" /> : <CalendarDays aria-hidden className="size-4" />}
                          </button>
                        )}
                        <ComoChegou titulo={`${c.codigo} ${c.nome} de ${l.nome}`} parcelas={parcelas} datas={datas} total={texto} />
                      </span>
                    )}
                  </td>
                );
              })}
              <td className={celula}>
                <input
                  type="checkbox"
                  aria-label={`Lançado no Onvio: ${l.nome}`}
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

/** Avisos da linha: o que o servidor apontou, mudança depois da aprovação e depois de lançar. */
function Observacoes({ l }: { l: LinhaOnvio }) {
  const todos = [
    l.lancado?.mudou && "Mudou depois de lançado: confira no Onvio.",
    l.mudou_depois_da_aprovacao && "Mudou depois da aprovação.",
    ...l.avisos,
  ].filter((x): x is string => !!x);
  if (!todos.length) return null;
  return (
    <span className="flex flex-col text-xs font-normal text-aviso">
      {todos.map((a) => (
        <span key={a} className="flex items-start gap-1">
          <TriangleAlert aria-hidden className="mt-0.5 size-3.5 shrink-0" />
          {a}
        </span>
      ))}
    </span>
  );
}

function ComoChegou({ titulo, parcelas, datas, total }: { titulo: string; parcelas: ParcelaOnvio[]; datas: string[]; total: string }) {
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
        </div>
      </Balao>
    </>
  );
}

const horas = (m: number) => `${Math.floor(m / 60)}:${String(m % 60).padStart(2, "0")}`;
