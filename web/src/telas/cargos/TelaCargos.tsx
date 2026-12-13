// Configurações › Cargos (F1, fatia 4a): a tabela da casa (ordem da planilha, que se muda arrastando, e ordenação por
// coluna) e o cargo completo em três grupos: Identificação, Jornada e Salário. Os padrões são só registro: o vínculo
// novo herda o vínculo padrão (a tela preenche) e o regime (o servidor). Só a Direção grava; o servidor recusa o resto.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ArrowDown, ArrowUp, ChevronRight, GripVertical, Plus, Search } from "lucide-react";
import { type CSSProperties, type KeyboardEvent, type PointerEvent as EventoPonteiro, type ReactNode, useId, useRef, useState } from "react";
import { eErroApi } from "@/api/cliente";
import { consultaDepartamentos } from "@/api/ficha";
import {
  alterarCargo,
  type Cargo,
  chavesPessoas,
  consultaCargos,
  criarCargo,
  mudarSalarioCargo,
  ROTULO_VINCULO,
  type TipoEscala,
  type TipoVinculo,
} from "@/api/pessoas";
import { Cabecalho } from "@/componentes/config/pecas";
import { formatarReais, lerReais } from "@/componentes/pessoas/edicao";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { CampoData } from "@/componentes/ui/data";
import { Dialogo } from "@/componentes/ui/dialogo";
import { Interruptor } from "@/componentes/ui/interruptor";
import { Segmentos } from "@/componentes/ui/segmentos";
import { normalizarBusca, Seletor } from "@/componentes/ui/seletor";
import {
  type ColunaCargo,
  type ErrosCargo,
  type FormCargo,
  formDoCargo,
  normalizarHora,
  novasOrdens,
  type Ordenacao,
  ordenarCargos,
  padroesDoForm,
  reordenar,
  resumoCarga,
  resumoHorario,
  ROTULO_REGIME,
  SUGESTOES_DIAS,
  validarCargo,
} from "@/lib/cargo";
import { formatarData, hoje, primeiroDoMes } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { cn } from "@/lib/utils";
import { AlterarPorData, atalhosData, ErroLista, Situacao, Trilha } from "@/telas/Cadastros";

type Filtro = "ativos" | "desativados" | "todos";

export function TelaCargos() {
  const cargos = useQuery(consultaCargos);
  const [busca, setBusca] = useState("");
  const [filtro, setFiltro] = useState<Filtro>("ativos");
  const [ordenacao, setOrdenacao] = useState<Ordenacao>({ coluna: "ordem", direcao: "asc" });
  const [novo, setNovo] = useState(false);
  const [aberto, setAberto] = useState<string | null>(null);
  const cargo = cargos.data?.find((c) => c.id === aberto) ?? null;

  const t = normalizarBusca(busca.trim());
  const visiveis = ordenarCargos(
    (cargos.data ?? []).filter(
      (c) =>
        (filtro === "todos" || c.ativo === (filtro === "ativos")) &&
        (!t || normalizarBusca(`${c.nome} ${c.padroes.codigo ?? ""} ${c.cbo ?? ""}`).includes(t)),
    ),
    ordenacao,
  );

  return (
    <div className="flex flex-col gap-6">
      <Cabecalho titulo="Cargos">
        <Botao tamanho="pequeno" onClick={() => setNovo(true)}>
          <Plus aria-hidden className="size-3.5" />
          Novo cargo
        </Botao>
      </Cabecalho>
      {cargos.isError ? (
        <ErroLista erro={cargos.error} />
      ) : (
        <>
          <div className="flex flex-wrap items-center gap-2">
            <div className="flex h-10 min-w-48 flex-1 items-center gap-2 rounded-xl bg-texto/6 px-3 transition-colors focus-within:bg-texto/10 sm:max-w-72">
              <Search aria-hidden className="size-4 shrink-0 text-texto-fraco" />
              <input
                type="search"
                aria-label="Buscar cargo"
                placeholder="Nome, código ou CBO"
                value={busca}
                onChange={(e) => setBusca(e.target.value)}
                className="h-full min-w-0 flex-1 bg-transparent outline-none placeholder:text-texto-fraco"
              />
            </div>
            <Segmentos
              rotulo="Situação dos cargos"
              opcoes={[
                { valor: "ativos", rotulo: "Ativos" },
                { valor: "desativados", rotulo: "Desativados" },
                { valor: "todos", rotulo: "Todos" },
              ]}
              valor={filtro}
              aoMudar={setFiltro}
            />
          </div>
          <TabelaCargos
            cargos={visiveis}
            todos={cargos.data ?? []}
            carregando={cargos.isPending}
            ordenacao={ordenacao}
            aoOrdenar={(coluna) =>
              setOrdenacao((o) => (o.coluna === coluna ? { coluna, direcao: o.direcao === "asc" ? "desc" : "asc" } : { coluna, direcao: "asc" }))
            }
            aoAbrir={setAberto}
          />
          {!cargos.isPending && visiveis.length === 0 && (
            <p className="rounded-3xl bg-superficie px-5 py-8 text-center text-texto-suave">
              {cargos.data?.length ? "Nenhum cargo com esses filtros." : "Nenhum cargo ainda. Comece por “Novo cargo”."}
            </p>
          )}
        </>
      )}
      <Dialogo aberto={novo} aoFechar={() => setNovo(false)} titulo="Novo cargo" className="md:w-2xl">
        {novo && <FormularioCargo cargo={null} proximaOrdem={proximaOrdem(cargos.data ?? [])} aoFechar={() => setNovo(false)} />}
      </Dialogo>
      <Dialogo aberto={cargo !== null} aoFechar={() => setAberto(null)} titulo={cargo?.nome ?? ""} descricao="Cargo" className="md:w-2xl">
        {cargo && <FormularioCargo key={cargo.id} cargo={cargo} proximaOrdem={null} aoFechar={() => setAberto(null)} />}
      </Dialogo>
    </div>
  );
}

/** Cargo novo entra no fim da lista. */
const proximaOrdem = (cs: Cargo[]) => Math.min(9999, Math.max(0, ...cs.map((c) => c.padroes.ordem ?? 0)) + 10);

// ── Tabela ───────────────────────────────────────────────────────────────────────────────────────────────────────

// As colunas somem pela largura da própria tabela (container), não da tela: ela vive dentro da janela de Configurações.
const COLUNAS: ReadonlyArray<{ id: ColunaCargo | null; titulo: string; className?: string }> = [
  { id: "ordem", titulo: "Ordem", className: "w-20" },
  { id: "codigo", titulo: "Código", className: "w-16 @max-lg:hidden" },
  { id: "nome", titulo: "Cargo" },
  { id: "regime", titulo: "Regime" },
  { id: null, titulo: "Jornada", className: "@max-3xl:hidden" },
  { id: "carga", titulo: "Carga", className: "@max-2xl:hidden" },
  { id: "salario", titulo: "Salário", className: "text-right @max-xl:hidden" },
];

function useReordenar() {
  const qc = useQueryClient();
  const avisar = useAvisar();
  return useMutation({
    mutationFn: async (lista: Cargo[]) => {
      // Um PATCH por cargo cuja ordem mudou (`padroes` substitui todos os padrões: vai completo).
      for (const { cargo, ordem } of novasOrdens(lista)) await alterarCargo(cargo.id, { padroes: { ...cargo.padroes, ordem } });
    },
    onMutate: (lista) => {
      const ordens = new Map(novasOrdens(lista).map((x) => [x.cargo.id, x.ordem]));
      qc.setQueryData<Cargo[]>(chavesPessoas.cargos, (l) =>
        l?.map((c) => (ordens.has(c.id) ? { ...c, padroes: { ...c.padroes, ordem: ordens.get(c.id)! } } : c)),
      );
    },
    onError: (e) => avisar(mensagemDeErro(e) ?? "Não foi possível salvar a ordem.", "perigo"),
    onSettled: () => qc.invalidateQueries({ queryKey: chavesPessoas.cargos }),
  });
}

function TabelaCargos({
  cargos,
  todos,
  carregando,
  ordenacao,
  aoOrdenar,
  aoAbrir,
}: {
  cargos: Cargo[];
  todos: Cargo[];
  carregando: boolean;
  ordenacao: Ordenacao;
  aoOrdenar: (c: ColunaCargo) => void;
  aoAbrir: (id: string) => void;
}) {
  const reordenarM = useReordenar();
  const corpo = useRef<HTMLTableSectionElement>(null);
  const [arraste, setArraste] = useState<{ id: string; para: number } | null>(null);
  const [anuncio, setAnuncio] = useState("");
  const idDica = useId();
  const podeArrastar = ordenacao.coluna === "ordem" && ordenacao.direcao === "asc";

  // Durante o arrastar, a lista já aparece na ordem nova.
  const de = arraste ? cargos.findIndex((c) => c.id === arraste.id) : -1;
  const linhas = arraste && de >= 0 ? reordenar(cargos, de, arraste.para) : cargos;

  /** Aplica a ordem visível à lista completa (os cargos fora do filtro ficam onde estão) e salva. */
  function confirmar(visivel: Cargo[], movido: Cargo) {
    const completa = ordenarCargos(todos, { coluna: "ordem", direcao: "asc" }).filter((c) => c.id !== movido.id);
    const i = visivel.findIndex((c) => c.id === movido.id);
    const depois = visivel[i + 1];
    const antes = visivel[i - 1];
    const pos = depois ? completa.findIndex((c) => c.id === depois.id) : antes ? completa.findIndex((c) => c.id === antes.id) + 1 : 0;
    completa.splice(pos, 0, movido);
    reordenarM.mutate(completa);
    setAnuncio(`${movido.nome} na posição ${i + 1} de ${visivel.length}.`);
  }

  function iniciar(e: EventoPonteiro<HTMLButtonElement>, c: Cargo) {
    if (!podeArrastar || e.button !== 0) return;
    e.preventDefault();
    const origem = cargos.findIndex((x) => x.id === c.id);
    let para = origem;
    setArraste({ id: c.id, para });
    const mover = (ev: PointerEvent) => {
      const trs = [...(corpo.current?.querySelectorAll<HTMLElement>("tr[data-cargo]") ?? [])];
      // Posição pelo meio de cada linha (sem contar a que está sendo arrastada).
      const outras = trs.filter((tr) => tr.dataset.cargo !== c.id);
      const n = outras.filter((tr) => {
        const r = tr.getBoundingClientRect();
        return ev.clientY > r.top + r.height / 2;
      }).length;
      if (n !== para) {
        para = n;
        setArraste({ id: c.id, para });
      }
    };
    const fim = (ok: boolean) => {
      window.removeEventListener("keydown", tecla, true);
      window.removeEventListener("pointermove", mover);
      window.removeEventListener("pointerup", soltar);
      window.removeEventListener("pointercancel", cancelar);
      setArraste(null);
      if (ok && para !== origem) confirmar(reordenar(cargos, origem, para), c);
    };
    const soltar = () => fim(true);
    const cancelar = () => fim(false);
    const tecla = (ev: globalThis.KeyboardEvent) => {
      if (ev.key !== "Escape") return;
      ev.preventDefault();
      ev.stopPropagation(); // não fecha a janela de Configurações
      fim(false);
    };
    window.addEventListener("keydown", tecla, true);
    window.addEventListener("pointermove", mover);
    window.addEventListener("pointerup", soltar);
    window.addEventListener("pointercancel", cancelar);
  }

  function teclas(e: KeyboardEvent<HTMLButtonElement>, c: Cargo, i: number) {
    if (!podeArrastar || (e.key !== "ArrowUp" && e.key !== "ArrowDown")) return;
    e.preventDefault();
    const para = i + (e.key === "ArrowUp" ? -1 : 1);
    if (para < 0 || para >= cargos.length) return;
    confirmar(reordenar(cargos, i, para), c);
    // O foco acompanha o cargo depois que a lista se reordena.
    requestAnimationFrame(() => corpo.current?.querySelector<HTMLElement>(`tr[data-cargo="${c.id}"] [data-alca]`)?.focus());
  }

  const cabecalho = (col: (typeof COLUNAS)[number]) => {
    const ativa = col.id !== null && ordenacao.coluna === col.id;
    return (
      <th
        key={col.titulo}
        scope="col"
        aria-sort={ativa ? (ordenacao.direcao === "asc" ? "ascending" : "descending") : undefined}
        className={cn("px-3 py-2.5 text-left text-xs font-semibold tracking-wide text-texto-fraco uppercase first:pl-4", col.className)}
      >
        {col.id ? (
          <button type="button" onClick={() => aoOrdenar(col.id!)} className="group inline-flex items-center gap-1 uppercase hover:text-texto">
            {col.titulo}
            {ativa ? (
              ordenacao.direcao === "asc" ? (
                <ArrowUp aria-hidden className="size-3.5" />
              ) : (
                <ArrowDown aria-hidden className="size-3.5" />
              )
            ) : (
              <ArrowUp aria-hidden className="size-3.5 opacity-0 transition-opacity group-hover:opacity-50" />
            )}
          </button>
        ) : (
          col.titulo
        )}
      </th>
    );
  };

  const celula = "px-3 py-2.5 align-middle transition-colors group-hover:bg-texto/4";
  return (
    <div className="@container overflow-x-auto rounded-3xl bg-superficie p-2 shadow-suave">
      <p id={idDica} className="sr-only">
        {podeArrastar ? "Arraste, ou use as setas para cima e para baixo, para mudar a ordem." : "Para mudar a ordem, ordene pela coluna Ordem."}
      </p>
      <p aria-live="polite" className="sr-only">
        {anuncio}
      </p>
      <table className="w-full border-separate border-spacing-0" aria-label="Cargos" aria-busy={carregando || undefined}>
        <thead>
          <tr>
            {COLUNAS.map(cabecalho)}
            <th aria-hidden className="w-8" />
          </tr>
        </thead>
        <tbody ref={corpo}>
          {carregando
            ? Array.from({ length: 5 }, (_, i) => (
                <tr key={i} aria-hidden>
                  <td colSpan={COLUNAS.length + 1} className="px-3 py-2">
                    <div className="esqueleto h-10 rounded-xl" style={{ animationDelay: `${i * 80}ms` }} />
                  </td>
                </tr>
              ))
            : linhas.map((c, i) => {
                const p = c.padroes;
                const movendo = arraste?.id === c.id;
                const td = (extra?: string) => cn(celula, extra, movendo && "bg-primaria-fundo");
                return (
                  <tr
                    key={c.id}
                    data-cargo={c.id}
                    onClick={(e) => {
                      if (!(e.target as HTMLElement).closest("button")) aoAbrir(c.id);
                    }}
                    className={cn(
                      "group cursor-pointer transition-transform duration-200 ease-mola",
                      movendo && "relative z-10 scale-101",
                      !c.ativo && "text-texto-suave",
                    )}
                    style={{ "--i": i } as CSSProperties}
                  >
                    <td className={td("rounded-l-2xl pl-1")}>
                      <span className="flex items-center gap-1">
                        <button
                          type="button"
                          data-alca
                          aria-label={`Reordenar ${c.nome}`}
                          aria-describedby={idDica}
                          aria-disabled={!podeArrastar || undefined}
                          onPointerDown={(e) => iniciar(e, c)}
                          onKeyDown={(e) => teclas(e, c, i)}
                          className={cn(
                            "grid size-8 touch-none place-items-center rounded-lg text-texto-fraco transition-colors",
                            podeArrastar ? "cursor-grab hover:bg-texto/8 hover:text-texto active:cursor-grabbing" : "cursor-not-allowed opacity-40",
                          )}
                        >
                          <GripVertical aria-hidden className="size-4" />
                        </button>
                        <span className="text-sm text-texto-fraco tabular-nums">{podeArrastar ? i + 1 : (p.ordem ?? "—")}</span>
                      </span>
                    </td>
                    <td className={td("font-mono text-sm @max-lg:hidden")}>{p.codigo ?? <Vazio />}</td>
                    <td className={td()}>
                      <button
                        type="button"
                        onClick={() => aoAbrir(c.id)}
                        aria-label={`Editar ${c.nome}`}
                        className="flex min-w-0 flex-col items-start rounded-lg text-left outline-none focus-visible:ring-2 focus-visible:ring-foco"
                      >
                        <span className="font-medium">{c.nome}</span>
                        <span className="text-xs text-texto-fraco">
                          {[c.cbo ? `CBO ${c.cbo}` : null, c.em_uso === 1 ? "1 pessoa" : `${c.em_uso} pessoas`].filter(Boolean).join(" · ")}
                          {!c.ativo && " · "}
                          {!c.ativo && <Situacao ativo={false} />}
                        </span>
                      </button>
                    </td>
                    <td className={td()}>
                      <span className="flex flex-col items-start gap-1">
                        {p.regime ? <EtiquetaRegime regime={p.regime} /> : <Vazio />}
                        {p.vinculo_padrao && <span className="text-xs text-texto-fraco">{ROTULO_VINCULO[p.vinculo_padrao]}</span>}
                      </span>
                    </td>
                    <td className={td("text-sm @max-3xl:hidden")}>
                      {p.dias_trabalho || p.hora_inicio ? (
                        <span className="flex flex-col">
                          <span>{p.dias_trabalho}</span>
                          <span className="whitespace-nowrap text-texto-suave tabular-nums">{resumoHorario(p)}</span>
                        </span>
                      ) : (
                        <Vazio />
                      )}
                    </td>
                    <td className={td("text-sm whitespace-nowrap tabular-nums @max-2xl:hidden")}>{resumoCarga(p.carga_horaria) || <Vazio />}</td>
                    <td className={td("text-right whitespace-nowrap tabular-nums @max-xl:hidden")}>
                      {c.salario_centavos != null ? formatarReais(c.salario_centavos) : <Vazio />}
                    </td>
                    <td className={td("rounded-r-2xl pr-2")}>
                      <ChevronRight aria-hidden className="size-4 text-texto-fraco" />
                    </td>
                  </tr>
                );
              })}
        </tbody>
      </table>
    </div>
  );
}

const Vazio = () => (
  <span aria-label="não informado" className="text-texto-fraco">
    —
  </span>
);

/** Regime com cor fixa por tipo (matiz do avatar, contraste conferido). */
const MATIZ_REGIME: Record<TipoEscala, number> = { expediente_5x2: 184, jornada_programada: 280, plantao_12x36: 30 };
function EtiquetaRegime({ regime }: { regime: TipoEscala }) {
  return (
    <span
      className="avatar inline-flex rounded-full px-2 py-0.5 text-xs font-semibold whitespace-nowrap"
      style={{ "--avatar-matiz": MATIZ_REGIME[regime] } as CSSProperties}
    >
      {ROTULO_REGIME[regime]}
    </span>
  );
}

// ── Formulário ───────────────────────────────────────────────────────────────────────────────────────────────────

/** Escolha única em chips; clicar no escolhido de novo limpa (quando `limpavel`). Setas movem, como rádios. */
function Chips<V extends string>({
  rotulo,
  opcoes,
  valor,
  aoMudar,
  limpavel = true,
}: {
  rotulo: string;
  opcoes: ReadonlyArray<{ valor: V; rotulo: string }>;
  valor: V | null;
  aoMudar: (v: V | null) => void;
  limpavel?: boolean;
}) {
  const grupo = useRef<HTMLDivElement>(null);
  const atual = opcoes.findIndex((o) => o.valor === valor);
  function teclas(e: KeyboardEvent) {
    const d = e.key === "ArrowRight" || e.key === "ArrowDown" ? 1 : e.key === "ArrowLeft" || e.key === "ArrowUp" ? -1 : 0;
    if (!d) return;
    e.preventDefault();
    const prox = (Math.max(0, atual) + d + opcoes.length) % opcoes.length;
    aoMudar(opcoes[prox]!.valor);
    grupo.current?.querySelectorAll<HTMLElement>('[role="radio"]')[prox]?.focus();
  }
  return (
    <div className="flex flex-col gap-1.5">
      <span className="text-sm font-medium text-texto-suave">{rotulo}</span>
      <div ref={grupo} role="radiogroup" aria-label={rotulo} onKeyDown={teclas} className="flex flex-wrap gap-2">
        {opcoes.map((o, i) => {
          const marcado = o.valor === valor;
          return (
            <button
              key={o.valor}
              type="button"
              role="radio"
              aria-checked={marcado}
              tabIndex={marcado || (atual < 0 && i === 0) ? 0 : -1}
              onClick={() => aoMudar(marcado && limpavel ? null : o.valor)}
              className={cn(
                "h-9 rounded-full border px-3.5 text-sm font-medium transition-all duration-200 ease-mola active:scale-97",
                marcado ? "border-primaria bg-primaria-fundo text-primaria" : "border-borda text-texto-suave hover:bg-texto/6 hover:text-texto",
              )}
            >
              {o.rotulo}
            </button>
          );
        })}
      </div>
    </div>
  );
}

function Secao({ titulo, children, fim }: { titulo: string; children: ReactNode; fim?: ReactNode }) {
  const id = useId();
  return (
    <section aria-labelledby={id} className="flex flex-col gap-4 rounded-2xl border border-borda p-4">
      <div className="flex items-center justify-between gap-2">
        <h3 id={id} className="text-xs font-semibold tracking-wide text-texto-fraco uppercase">
          {titulo}
        </h3>
        {fim}
      </div>
      {children}
    </section>
  );
}

function AreaTexto({ rotulo, valor, aoMudar, dica }: { rotulo: string; valor: string; aoMudar: (v: string) => void; dica?: string }) {
  const id = useId();
  return (
    <div className="flex flex-col gap-1.5">
      <label htmlFor={id} className="text-sm font-medium text-texto-suave">
        {rotulo}
      </label>
      <textarea
        id={id}
        rows={2}
        value={valor}
        onChange={(e) => aoMudar(e.target.value)}
        aria-describedby={dica ? `${id}-dica` : undefined}
        className="min-h-20 resize-y rounded-xl border border-borda-controle bg-campo px-3.5 py-2.5 text-base text-texto transition-all duration-200 placeholder:text-texto-fraco focus-visible:border-primaria focus-visible:ring-3 focus-visible:ring-primaria/25 focus-visible:outline-none"
      />
      {dica && (
        <p id={`${id}-dica`} className="text-sm text-texto-fraco">
          {dica}
        </p>
      )}
    </div>
  );
}

const VINCULOS: ReadonlyArray<{ valor: TipoVinculo; rotulo: string }> = (["clt", "informal", "contrato", "externo_extra"] as const).map((v) => ({
  valor: v,
  rotulo: ROTULO_VINCULO[v],
}));
const REGIMES: ReadonlyArray<{ valor: TipoEscala; rotulo: string }> = (["expediente_5x2", "jornada_programada", "plantao_12x36"] as const).map((v) => ({
  valor: v,
  rotulo: ROTULO_REGIME[v],
}));

function FormularioCargo({ cargo, proximaOrdem, aoFechar }: { cargo: Cargo | null; proximaOrdem: number | null; aoFechar: () => void }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const [f, setF] = useState<FormCargo>(() => formDoCargo(cargo));
  const { data: departamentos } = useQuery(consultaDepartamentos);
  const [salario, setSalario] = useState("");
  const [desde, setDesde] = useState(primeiroDoMes(hoje()));
  const [erros, setErros] = useState<ErrosCargo & { salario?: string; geral?: string }>({});
  const [salvando, setSalvando] = useState(false);
  const [reajustando, setReajustando] = useState(false);
  const mudar = <K extends keyof FormCargo>(k: K, v: FormCargo[K]) => setF((x) => ({ ...x, [k]: v }));
  const original = useRef(JSON.stringify(formDoCargo(cargo)));
  const alterado = JSON.stringify(f) !== original.current;

  const atualizar = (c: Cargo) => {
    qc.setQueryData<Cargo[]>(chavesPessoas.cargos, (l) => l?.map((x) => (x.id === c.id ? c : x)));
    void qc.invalidateQueries({ queryKey: chavesPessoas.todas }); // o nome do cargo aparece nas pessoas
  };

  async function enviar() {
    const e: typeof erros = validarCargo(f);
    const centavos = salario.trim() ? lerReais(salario) : null;
    if (salario.trim() && centavos === null) e.salario = "Valor inválido. Use, por exemplo, 2.450,00.";
    setErros(e);
    if (Object.keys(e).length) return;
    setSalvando(true);
    try {
      if (cargo) {
        atualizar(
          await alterarCargo(cargo.id, { nome: f.nome.trim(), cbo: f.cbo.trim(), padroes: padroesDoForm(f, cargo.padroes.ordem) }),
        );
        original.current = JSON.stringify(f);
        avisar("Cargo salvo.");
        aoFechar();
      } else {
        await criarCargo({
          nome: f.nome.trim(),
          cbo: f.cbo.trim() || null,
          salario_centavos: centavos,
          a_partir_de: centavos === null ? null : desde,
          padroes: padroesDoForm(f, proximaOrdem),
        });
        void qc.invalidateQueries({ queryKey: chavesPessoas.cargos });
        aoFechar();
        avisar("Cargo criado.");
      }
    } catch (x) {
      if (eErroApi(x, 409, "cargo_existente")) setErros({ nome: "Já existe um cargo com este nome." });
      else if (eErroApi(x, 409, "codigo_existente")) setErros({ codigo: "Já existe um cargo com este código." });
      else setErros({ geral: mensagemDeErro(x) ?? undefined });
    } finally {
      setSalvando(false);
    }
  }

  async function ativar(ativo: boolean) {
    try {
      atualizar(await alterarCargo(cargo!.id, { ativo }));
      avisar(ativo ? "Cargo reativado." : "Cargo desativado.");
    } catch (x) {
      setErros({ geral: mensagemDeErro(x) ?? undefined });
    }
  }

  const comHorario = f.regime !== "jornada_programada";
  const idForm = useId();
  return (
    <div className="flex flex-col gap-4">
      {/* O reajuste (cargo existente) tem o próprio formulário: fica fora deste, e os botões apontam para ele por `form`. */}
      <form
        id={idForm}
        noValidate
        onSubmit={(e) => {
          e.preventDefault();
          void enviar();
        }}
        className="flex flex-col gap-4"
      >
        <Secao titulo="Identificação">
          <Campo
            rotulo="Nome"
            data-autofocus={!cargo || undefined}
            autoComplete="off"
            value={f.nome}
            erro={erros.nome}
            onChange={(e) => mudar("nome", e.target.value)}
          />
          <div className="grid gap-4 sm:grid-cols-2">
            <Campo
              rotulo="Código (opcional)"
              autoComplete="off"
              placeholder="13"
              value={f.codigo}
              erro={erros.codigo}
              onChange={(e) => mudar("codigo", e.target.value)}
              className="font-mono"
            />
            <Campo
              rotulo="CBO (opcional)"
              inputMode="numeric"
              autoComplete="off"
              placeholder="5162-10"
              value={f.cbo}
              erro={erros.cbo}
              onChange={(e) => mudar("cbo", e.target.value)}
              className="font-mono"
            />
          </div>
          <Chips rotulo="Vínculo padrão" opcoes={VINCULOS} valor={f.vinculoPadrao} aoMudar={(v) => mudar("vinculoPadrao", v)} />
          <div className="flex flex-col gap-1.5">
            <span aria-hidden className="text-sm font-medium text-texto-suave">
              Departamento padrão
            </span>
            <Seletor
              rotulo="Departamento padrão"
              opcoes={[
                { valor: "", rotulo: "Nenhum" },
                ...(departamentos ?? []).filter((d) => d.ativo || d.id === f.departamentoPadrao).map((d) => ({ valor: d.id, rotulo: d.nome })),
              ]}
              valor={f.departamentoPadrao}
              aoMudar={(v) => mudar("departamentoPadrao", v)}
            />
          </div>
          <div className="flex items-center justify-between gap-3">
            <span aria-hidden className="font-medium">
              Extra em holerite
            </span>
            <Interruptor rotulo="Extra em holerite" ligado={f.extraEmHolerite} aoMudar={(v) => mudar("extraEmHolerite", v)} />
          </div>
          {cargo?.ativo !== undefined && (
            <label className="flex items-center justify-between gap-3">
              <span className="flex flex-col">
                <span className="font-medium">Ativo</span>
                <span className="text-sm text-texto-suave">Desativado, some das escolhas novas; quem já tem o cargo continua com ele.</span>
              </span>
              <Interruptor rotulo="Ativo" ligado={cargo.ativo} aoMudar={(a) => void ativar(a)} />
            </label>
          )}
        </Secao>

        <Secao titulo="Jornada">
          <div className="flex flex-col gap-1.5">
            <Chips rotulo="Regime" opcoes={REGIMES} valor={f.regime} aoMudar={(v) => mudar("regime", v)} />
          </div>
          <div className="flex flex-col gap-2">
            <Campo rotulo="Dias de trabalho" autoComplete="off" placeholder="Segunda a Sexta" value={f.dias} onChange={(e) => mudar("dias", e.target.value)} />
            <div className="flex flex-wrap gap-1.5" role="group" aria-label="Sugestões de dias">
              {SUGESTOES_DIAS.map((s) => (
                <button
                  key={s}
                  type="button"
                  onClick={() => mudar("dias", s)}
                  aria-pressed={f.dias === s}
                  className={cn(
                    "h-8 rounded-full px-3 text-sm transition-colors",
                    f.dias === s ? "bg-primaria-fundo text-primaria" : "bg-texto/6 text-texto-suave hover:bg-texto/10 hover:text-texto",
                  )}
                >
                  {s}
                </button>
              ))}
            </div>
          </div>
          {comHorario && (
            <div className="grid grid-cols-2 gap-4">
              <Campo
                rotulo="Início"
                inputMode="numeric"
                autoComplete="off"
                placeholder="07:00"
                value={f.horaInicio}
                erro={erros.horaInicio}
                onChange={(e) => mudar("horaInicio", e.target.value)}
                onBlur={() => mudar("horaInicio", normalizarHora(f.horaInicio))}
                className="tabular-nums"
              />
              <Campo
                rotulo="Fim"
                inputMode="numeric"
                autoComplete="off"
                placeholder="17:00"
                value={f.horaFim}
                erro={erros.horaFim}
                onChange={(e) => mudar("horaFim", e.target.value)}
                onBlur={() => mudar("horaFim", normalizarHora(f.horaFim))}
                className="tabular-nums"
              />
            </div>
          )}
          <div className="grid items-end gap-4 sm:grid-cols-2">
            <Campo
              rotulo="Carga horária (horas)"
              inputMode="decimal"
              autoComplete="off"
              placeholder="44"
              value={f.carga}
              erro={erros.carga}
              onChange={(e) => mudar("carga", e.target.value)}
              className="tabular-nums"
            />
            <Segmentos
              rotulo="Carga por"
              opcoes={[
                { valor: "semanal", rotulo: "Semana" },
                { valor: "mensal", rotulo: "Mês" },
              ]}
              valor={f.unidade}
              aoMudar={(u) => mudar("unidade", u)}
              className="h-11"
            />
          </div>
          <AreaTexto rotulo="Observação (opcional)" valor={f.observacao} aoMudar={(v) => mudar("observacao", v)} />
        </Secao>

        {!cargo && (
          <Secao titulo="Salário">
            <div className="grid gap-4 sm:grid-cols-2">
              <Campo
                rotulo="Salário (opcional)"
                inputMode="decimal"
                autoComplete="off"
                placeholder="0,00"
                value={salario}
                erro={erros.salario}
                onChange={(e) => setSalario(e.target.value)}
                className="tabular-nums"
              />
              {salario.trim() && <CampoData rotulo="Vigente desde" valor={desde} aoMudar={setDesde} atalhos={atalhosData(hoje())} />}
            </div>
          </Secao>
        )}
      </form>
      {cargo && (
        <Secao
          titulo="Salário"
          fim={
            !reajustando && (
              <Botao variante="secundaria" tamanho="pequeno" onClick={() => setReajustando(true)}>
                Reajustar
              </Botao>
            )
          }
        >
          <Trilha itens={cargo.salarios.map((l) => ({ ...l, texto: formatarReais(l.valor_centavos) }))} />
          {reajustando && (
            <AlterarPorData<number>
              rotuloNovo="Novo salário (R$)"
              rotuloSalvar="Salvar reajuste"
              tipoValor="reais"
              versao={cargo.versao_salarios}
              ler={lerReais}
              motivoNaCorrecao
              salvar={(c) => mudarSalarioCargo(cargo.id, c).then(atualizar)}
              aoConcluir={(c) => {
                setReajustando(false);
                avisar(
                  c.tipo === "correcao"
                    ? "Salário corrigido."
                    : c.a_partir_de > hoje()
                      ? `Reajuste agendado para ${formatarData(c.a_partir_de)}.`
                      : `Salário alterado a partir de ${formatarData(c.a_partir_de)}.`,
                );
              }}
            />
          )}
        </Secao>
      )}
      {erros.geral && <Aviso tom="perigo">{erros.geral}</Aviso>}
      {/* Editando, os botões aparecem quando algo muda (fechar é o X da janela). */}
      {(!cargo || alterado) && (
        <div className="flex justify-end gap-2">
          <Botao variante="fantasma" onClick={aoFechar}>
            Cancelar
          </Botao>
          <Botao type="submit" form={idForm} carregando={salvando}>
            {cargo ? "Salvar" : "Criar cargo"}
          </Botao>
        </div>
      )}
    </div>
  );
}
