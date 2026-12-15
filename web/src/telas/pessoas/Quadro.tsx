// Quadro (F1, fatia 4a; D35): agrupado por departamento (padrão) ou por plantão, em duas visões.
// - Colunas: uma por departamento ou plantão (com a líder no topo), e a de quem está sem.
// - Organograma: superfície que se arrasta e aproxima; instituição → departamentos ou plantões → membros.
// Arrastar um cartão para outra coluna (ou, no plantão, para o lugar da líder) abre a confirmação: "a partir de",
// mudança ou correção e motivo. Nada muda sem confirmar, e o aviso traz Desfazer. Também por teclado ("Mover para…")
// e, no celular, por toque longo. O mesmo menu leva a "Trocar um plantão…" (F2, fatia 2) para quem é 12x36.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { ArrowLeftRight, ChevronDown, ChevronUp, Crown, Expand, Maximize2, Minimize2, Minus, Scan, MoveRight, Plus, Search, UsersRound, X } from "lucide-react";
import { type CSSProperties, createContext, type PointerEvent as EventoPonteiro, type ReactNode, useContext, useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { consultaEu, consultaInstalacao } from "@/api/consultas";
import { chavesPessoas, ROTULO_TURNO } from "@/api/pessoas";
import { type Agrupamento, chavesQuadro, consultaQuadro, moverNoQuadro, type QuadroVista } from "@/api/quadro";
import { Avatar } from "@/componentes/Avatar";
import { useAvisar } from "@/componentes/ui/avisos";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { CampoData } from "@/componentes/ui/data";
import { Dialogo } from "@/componentes/ui/dialogo";
import { ItemMenu, Menu, SeparadorMenu } from "@/componentes/ui/menu";
import { Segmentos } from "@/componentes/ui/segmentos";
import { Seletor } from "@/componentes/ui/seletor";
import { type DataIso, formatarData } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { useTravaRolagem } from "@/lib/trava-rolagem";
import {
  type CartaoQuadro,
  type ColunaQuadro,
  colunaDoCartao,
  filtrarQuadro,
  montarQuadro,
  type Movimento,
  movimentoValido,
  opcoesDoQuadro,
  versaoDepartamentoEm,
  versaoEscalaEm,
  versaoLideresEm,
} from "@/lib/quadro";
import { cn } from "@/lib/utils";
import { FormTroca } from "@/telas/escala/Troca";

export type VisaoQuadro = "colunas" | "organograma";

// ── Cartão ────────────────────────────────────────────────────────────────────────────────────────────────────────

/** Etiqueta do departamento: a cor sai do id (mesma regra e contraste do avatar). */
function EtiquetaDepartamento({ d }: { d: CartaoQuadro["departamento"] }) {
  if (!d) return null;
  return (
    <span
      className="avatar inline-flex max-w-full items-center self-start truncate rounded-full px-2 py-0.5 text-xs font-semibold"
      style={{ "--avatar-matiz": d.matiz } as CSSProperties}
    >
      {d.nome}
    </span>
  );
}

type Arraste = {
  iniciar: (e: EventoPonteiro, c: CartaoQuadro) => void;
  arrastandoId: string | null;
};

/** "Trocar um plantão…" no menu do cartão: só quando quem vê pode editar (o Quadro fornece). */
const TrocaNoQuadro = createContext<((c: CartaoQuadro) => void) | null>(null);

function CartaoPessoa({
  c,
  colunas,
  arraste,
  aoMover,
  compacto = false,
}: {
  c: CartaoQuadro;
  colunas: ColunaQuadro[];
  arraste: Arraste;
  aoMover: (m: Movimento) => void;
  compacto?: boolean;
}) {
  const agrupar = colunas[0]?.agrupar ?? "plantao";
  const porDepartamento = agrupar === "departamento";
  const destinos = colunas.filter((d) => (porDepartamento ? d.ativo : d.id) && d.id !== colunaDoCartao(c, agrupar));
  const propria = porDepartamento ? undefined : colunas.find((d) => d.id && d.id === c.equipeId);
  const lider = c.lider && !porDepartamento;
  const aoTrocar = useContext(TrocaNoQuadro);
  return (
    <div
      data-cartao={c.pessoaId}
      onPointerDown={(e) => arraste.iniciar(e, c)}
      className={cn(
        "group relative flex cursor-grab touch-pan-y items-center gap-3 rounded-2xl bg-superficie-elevada p-3 shadow-suave ring-1 ring-borda transition-all duration-200 ease-mola select-none",
        "hover:-translate-y-0.5 hover:shadow-elevada",
        lider && "ring-2 ring-primaria/60",
        arraste.arrastandoId === c.pessoaId && "opacity-40",
        compacto ? "w-68" : "w-full",
      )}
    >
      <span className="relative">
        <Avatar nome={c.nome} login={c.pessoaId} matiz={null} simbolo={null} className="size-10" />
        {lider && (
          <span className="absolute -right-1 -bottom-1 grid size-5 place-items-center rounded-full bg-primaria text-sobre-primaria">
            <Crown aria-label="Líder" className="size-3" />
          </span>
        )}
      </span>
      <span className="flex min-w-0 flex-1 flex-col gap-0.5">
        <Link to="/pessoas/$id" params={{ id: c.pessoaId }} className="truncate font-semibold hover:underline" draggable={false}>
          {c.nome}
        </Link>
        {c.apelido && <span className="-mt-0.5 truncate text-xs text-texto-fraco">“{c.apelido}”</span>}
        <span className="truncate text-xs text-texto-suave">
          {c.matricula != null && <span className="font-mono tabular-nums">#{c.matricula} · </span>}
          {c.cargo ?? "Sem cargo"}
        </span>
        <EtiquetaDepartamento d={c.departamento} />
      </span>
      <Menu
        rotulo={`Mover ${c.nome}`}
        botao={
          <button
            type="button"
            aria-label={`Mover ${c.nome} para…`}
            className="grid size-8 shrink-0 place-items-center rounded-lg text-texto-fraco transition-colors hover:bg-texto/8 hover:text-texto"
          >
            <MoveRight aria-hidden className="size-4" />
          </button>
        }
      >
        <p className="px-3 pt-2 pb-1 text-xs font-semibold tracking-wide text-texto-fraco uppercase">Mover para</p>
        {destinos.map((d) => (
          <ItemMenu
            key={d.id ?? "sem"}
            icone={<UsersRound aria-hidden className="size-4" />}
            aoEscolher={() => aoMover({ tipo: porDepartamento ? "departamento" : "equipe", cartao: c, destino: d })}
          >
            {d.codigo}
            {d.nome ? ` · ${d.nome}` : ""}
          </ItemMenu>
        ))}
        {propria && !c.lider && (
          <>
            <SeparadorMenu />
            <ItemMenu icone={<Crown aria-hidden className="size-4" />} aoEscolher={() => aoMover({ tipo: "lider", cartao: c, destino: propria })}>
              Tornar líder de {propria.codigo}
            </ItemMenu>
          </>
        )}
        {aoTrocar && c.doze && (
          <>
            <SeparadorMenu />
            <ItemMenu icone={<ArrowLeftRight aria-hidden className="size-4" />} aoEscolher={() => aoTrocar(c)}>
              Trocar um plantão…
            </ItemMenu>
          </>
        )}
      </Menu>
    </div>
  );
}

// ── Arrastar (mouse, toque longo) ─────────────────────────────────────────────────────────────────────────────────

/** `colunaId`: id da coluna, ou `SEM` para "Sem departamento". */
type Alvo = { colunaId: string; tipo: "coluna" | "lider" };
const SEM = "-";
const chaveColuna = (c: ColunaQuadro) => c.id ?? SEM;
/** Pode receber cartões: departamento ativo (ou "Sem departamento"), plantão (não "Sem plantão"). */
const recebe = (c: ColunaQuadro) => (c.agrupar === "departamento" ? c.ativo : !!c.id);

/** Alvo sob o ponteiro: `data-alvo-lider` (topo da coluna) vence `data-alvo-coluna`. */
function alvoEm(x: number, y: number): Alvo | null {
  const el = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-alvo-lider], [data-alvo-coluna]");
  if (!el) return null;
  if (el.dataset.alvoLider) return { colunaId: el.dataset.alvoLider, tipo: "lider" };
  return el.dataset.alvoColuna ? { colunaId: el.dataset.alvoColuna, tipo: "coluna" } : null;
}

function useArrastar(colunas: ColunaQuadro[], aoSoltar: (m: Movimento) => void) {
  const [estado, setEstado] = useState<{ cartao: CartaoQuadro; x: number; y: number; alvo: Alvo | null } | null>(null);
  const colunasRef = useRef(colunas);
  colunasRef.current = colunas;

  function iniciar(e: EventoPonteiro, cartao: CartaoQuadro) {
    if (e.button !== 0 || (e.target as HTMLElement).closest("button, a")) return;
    const toque = e.pointerType === "touch";
    const inicio = { x: e.clientX, y: e.clientY };
    let ativo = false;
    let espera: ReturnType<typeof setTimeout> | undefined;
    const ativar = (x: number, y: number) => {
      ativo = true;
      navigator.vibrate?.(15);
      setEstado({ cartao, x, y, alvo: alvoEm(x, y) });
    };
    if (toque) espera = setTimeout(() => ativar(inicio.x, inicio.y), 400);
    const mover = (ev: PointerEvent) => {
      if (!ativo) {
        const longe = Math.hypot(ev.clientX - inicio.x, ev.clientY - inicio.y) > 6;
        if (toque && longe) return fim(); // rolou a tela antes do toque longo
        if (!toque && longe) ativar(ev.clientX, ev.clientY);
        return;
      }
      ev.preventDefault();
      setEstado((s) => s && { ...s, x: ev.clientX, y: ev.clientY, alvo: alvoEm(ev.clientX, ev.clientY) });
    };
    const soltar = (ev: PointerEvent) => {
      if (ativo) {
        const alvo = alvoEm(ev.clientX, ev.clientY);
        const destino = alvo && colunasRef.current.find((c) => chaveColuna(c) === alvo.colunaId);
        if (alvo && destino) {
          const tipo = alvo.tipo === "lider" ? "lider" : destino.agrupar === "departamento" ? "departamento" : "equipe";
          const m: Movimento = { tipo, cartao, destino };
          if (movimentoValido(m)) aoSoltar(m);
        }
      }
      fim();
    };
    const tecla = (ev: KeyboardEvent) => ev.key === "Escape" && fim();
    const semMenu = (ev: Event) => ativo && ev.preventDefault();
    function fim() {
      clearTimeout(espera);
      window.removeEventListener("pointermove", mover);
      window.removeEventListener("pointerup", soltar);
      window.removeEventListener("pointercancel", fim);
      window.removeEventListener("keydown", tecla);
      window.removeEventListener("contextmenu", semMenu);
      setEstado(null);
    }
    window.addEventListener("pointermove", mover, { passive: false });
    window.addEventListener("pointerup", soltar);
    window.addEventListener("pointercancel", fim);
    window.addEventListener("keydown", tecla);
    window.addEventListener("contextmenu", semMenu);
  }

  const fantasma =
    estado &&
    createPortal(
      <div
        aria-hidden
        className="pointer-events-none fixed top-0 left-0 z-50 flex w-56 items-center gap-2 rounded-2xl bg-superficie-elevada p-3 shadow-elevada ring-2 ring-primaria"
        style={{ transform: `translate(${estado.x - 24}px, ${estado.y - 24}px) rotate(-2deg)` }}
      >
        <Avatar nome={estado.cartao.nome} login={estado.cartao.pessoaId} matiz={null} simbolo={null} className="size-8" />
        <span className="truncate text-sm font-semibold">{estado.cartao.nome}</span>
      </div>,
      document.body,
    );

  return { arraste: { iniciar, arrastandoId: estado?.cartao.pessoaId ?? null }, alvo: estado?.alvo ?? null, fantasma };
}

// ── Visão em colunas ──────────────────────────────────────────────────────────────────────────────────────────────

/** "Diurno · 07:00–19:00", "Responsável: Ana", "Desativado". */
function subtitulo(c: ColunaQuadro): string {
  if (c.agrupar === "plantao") return c.turno ? `${ROTULO_TURNO[c.turno]} · ${c.horario}` : "Expediente, externos e sem escala";
  if (!c.ativo) return "Desativado";
  return c.responsavel ? `Responsável: ${c.responsavel}` : "";
}

function CabecalhoColuna({ c }: { c: ColunaQuadro }) {
  const n = c.membros.length + (c.lider ? 1 : 0);
  return (
    <div className="flex items-baseline justify-between gap-2 px-1">
      <span className="flex min-w-0 flex-col">
        <span className="truncate font-display text-lg font-bold">{c.codigo}</span>
        {subtitulo(c) && <span className="truncate text-xs text-texto-fraco">{subtitulo(c)}</span>}
      </span>
      <span className="rounded-full bg-texto/8 px-2 text-sm text-texto-suave tabular-nums">{n}</span>
    </div>
  );
}

function VagaLider({ c, alvo, children }: { c: ColunaQuadro; alvo: Alvo | null; children: ReactNode }) {
  const sobre = alvo?.tipo === "lider" && alvo.colunaId === c.id;
  return (
    <div
      data-alvo-lider={c.id ?? undefined}
      className={cn("flex flex-col gap-1 rounded-2xl transition-all duration-200", sobre && "bg-primaria-fundo ring-2 ring-primaria")}
    >
      <span className="flex items-center gap-1 px-1 text-xs font-semibold tracking-wide text-texto-fraco uppercase">
        <Crown aria-hidden className="size-3.5" />
        Líder
      </span>
      {children ?? (
        <span className={cn("grid h-14 place-items-center rounded-2xl border border-dashed border-borda text-sm text-texto-fraco", sobre && "border-primaria")}>
          {sobre ? "Soltar para tornar líder" : "Sem líder"}
        </span>
      )}
    </div>
  );
}

function VisaoColunas({ colunas, todas, arraste, alvo, aoMover }: { colunas: ColunaQuadro[]; todas: ColunaQuadro[]; arraste: Arraste; alvo: Alvo | null; aoMover: (m: Movimento) => void }) {
  return (
    <div className="-mx-4 overflow-x-auto px-4 pb-3 md:-mx-8 md:px-8">
      <ol aria-label={colunas[0]?.agrupar === "departamento" ? "Departamentos" : "Plantões"} className="flex items-start gap-4">
        {colunas.map((c) => {
          const sobre = alvo?.tipo === "coluna" && alvo.colunaId === chaveColuna(c);
          return (
            <li
              key={chaveColuna(c)}
              aria-label={c.codigo}
              data-alvo-coluna={recebe(c) ? chaveColuna(c) : undefined}
              className={cn(
                "anima-item flex w-72 shrink-0 flex-col gap-3 rounded-3xl bg-superficie p-3 shadow-suave transition-all duration-200",
                sobre && "bg-primaria-fundo ring-2 ring-primaria",
                (!c.id || !c.ativo) && "bg-texto/4 shadow-none",
              )}
            >
              <CabecalhoColuna c={c} />
              {c.agrupar === "plantao" && c.id && (
                <VagaLider c={c} alvo={alvo}>
                  {c.lider && <CartaoPessoa c={c.lider} colunas={todas} arraste={arraste} aoMover={aoMover} />}
                </VagaLider>
              )}
              <ul className="flex min-h-16 flex-col gap-2">
                {c.membros.map((m) => (
                  <li key={m.pessoaId}>
                    <CartaoPessoa c={m} colunas={todas} arraste={arraste} aoMover={aoMover} />
                  </li>
                ))}
                {c.membros.length === 0 && <li className="grid h-16 place-items-center text-sm text-texto-fraco">{sobre ? "Soltar aqui" : "Ninguém"}</li>}
              </ul>
            </li>
          );
        })}
      </ol>
    </div>
  );
}

// ── Organograma ───────────────────────────────────────────────────────────────────────────────────────────────────

const ZOOM_MIN = 0.4;
const ZOOM_MAX = 1.6;

function VisaoOrganograma({ colunas, todas, arraste, alvo, aoMover, cheia = false, aoAlternarCheia }: { colunas: ColunaQuadro[]; todas: ColunaQuadro[]; arraste: Arraste; alvo: Alvo | null; aoMover: (m: Movimento) => void; cheia?: boolean; aoAlternarCheia: () => void }) {
  const { data: instalacao } = useQuery(consultaInstalacao);
  const area = useRef<HTMLDivElement>(null);
  const conteudo = useRef<HTMLDivElement>(null);
  const [vista, setVista] = useState({ x: 24, y: 24, zoom: 1 });

  /** Ajusta para caber tudo na largura (até 100%). */
  function ajustar() {
    const a = area.current?.getBoundingClientRect();
    const c = conteudo.current;
    if (!a || !c) return;
    const zoom = Math.max(ZOOM_MIN, Math.min(1, (a.width - 48) / c.scrollWidth));
    setVista({ x: Math.max(24, (a.width - c.scrollWidth * zoom) / 2), y: 24, zoom });
  }
  useEffect(ajustar, []);

  function aproximar(fator: number, cx?: number, cy?: number) {
    const a = area.current?.getBoundingClientRect();
    setVista((v) => {
      const zoom = Math.min(ZOOM_MAX, Math.max(ZOOM_MIN, v.zoom * fator));
      const px = cx ?? (a ? a.width / 2 : 0);
      const py = cy ?? (a ? a.height / 2 : 0);
      // Mantém parado o ponto sob o cursor.
      return { zoom, x: px - ((px - v.x) * zoom) / v.zoom, y: py - ((py - v.y) * zoom) / v.zoom };
    });
  }

  useEffect(() => {
    const el = area.current;
    if (!el) return;
    const roda = (e: WheelEvent) => {
      e.preventDefault();
      const r = el.getBoundingClientRect();
      if (e.ctrlKey || e.metaKey || Math.abs(e.deltaY) > Math.abs(e.deltaX) * 2) aproximar(Math.exp(-e.deltaY * 0.0015), e.clientX - r.left, e.clientY - r.top);
      else setVista((v) => ({ ...v, x: v.x - e.deltaX, y: v.y - e.deltaY }));
    };
    el.addEventListener("wheel", roda, { passive: false });
    return () => el.removeEventListener("wheel", roda);
  }, []);

  function arrastarFundo(e: EventoPonteiro<HTMLDivElement>) {
    if (e.button !== 0 || (e.target as HTMLElement).closest("[data-cartao], button, a")) return;
    const inicio = { x: e.clientX, y: e.clientY, vx: vista.x, vy: vista.y };
    const el = e.currentTarget;
    el.setPointerCapture(e.pointerId);
    const mover = (ev: PointerEvent) => setVista((v) => ({ ...v, x: inicio.vx + ev.clientX - inicio.x, y: inicio.vy + ev.clientY - inicio.y }));
    const fim = () => {
      el.removeEventListener("pointermove", mover);
      el.removeEventListener("pointerup", fim);
      el.removeEventListener("pointercancel", fim);
    };
    el.addEventListener("pointermove", mover);
    el.addEventListener("pointerup", fim);
    el.addEventListener("pointercancel", fim);
  }

  function teclas(e: React.KeyboardEvent) {
    const passo = 60;
    const mapa: Record<string, () => void> = {
      ArrowLeft: () => setVista((v) => ({ ...v, x: v.x + passo })),
      ArrowRight: () => setVista((v) => ({ ...v, x: v.x - passo })),
      ArrowUp: () => setVista((v) => ({ ...v, y: v.y + passo })),
      ArrowDown: () => setVista((v) => ({ ...v, y: v.y - passo })),
      "+": () => aproximar(1.2),
      "=": () => aproximar(1.2),
      "-": () => aproximar(1 / 1.2),
      "0": ajustar,
    };
    if (e.target === e.currentTarget && mapa[e.key]) {
      e.preventDefault();
      mapa[e.key]!();
    }
  }

  const equipes = colunas.filter((c) => c.id);
  const sem = colunas.find((c) => !c.id);

  return (
    <div className={cn("relative", cheia && "h-full")}>
      <div className="absolute top-3 right-3 z-10 flex items-center gap-1 rounded-xl bg-superficie-elevada p-1 shadow-suave">
        <button type="button" aria-label="Afastar" onClick={() => aproximar(1 / 1.2)} className="grid size-8 place-items-center rounded-lg hover:bg-texto/8">
          <Minus aria-hidden className="size-4" />
        </button>
        <span className="w-12 text-center text-sm tabular-nums">{Math.round(vista.zoom * 100)}%</span>
        <button type="button" aria-label="Aproximar" onClick={() => aproximar(1.2)} className="grid size-8 place-items-center rounded-lg hover:bg-texto/8">
          <Plus aria-hidden className="size-4" />
        </button>
        <button type="button" aria-label="Ver tudo" onClick={ajustar} className="grid size-8 place-items-center rounded-lg hover:bg-texto/8">
          <Scan aria-hidden className="size-4" />
        </button>
        <button type="button" aria-label={cheia ? "Restaurar" : "Maximizar"} onClick={aoAlternarCheia} className="grid size-8 place-items-center rounded-lg hover:bg-texto/8">
          {cheia ? <Minimize2 aria-hidden className="size-4" /> : <Maximize2 aria-hidden className="size-4" />}
        </button>
      </div>
      <div
        ref={area}
        role="application"
        aria-label="Organograma. Arraste o fundo para navegar; setas movem, + e − aproximam, 0 mostra tudo."
        tabIndex={0}
        onPointerDown={arrastarFundo}
        onKeyDown={teclas}
        className={cn("fundo-pontilhado relative cursor-grab touch-none overflow-hidden rounded-3xl bg-superficie shadow-suave active:cursor-grabbing", cheia ? "h-full min-h-96" : "h-176")}
      >
        <div
          ref={conteudo}
          className="absolute top-0 left-0 flex w-max origin-top-left flex-col items-center"
          style={{ transform: `translate(${vista.x}px, ${vista.y}px) scale(${vista.zoom})` }}
        >
          <div className="flex items-center gap-3 rounded-2xl bg-superficie-elevada px-5 py-3 shadow-suave ring-1 ring-borda">
            <UsersRound aria-hidden className="size-5 text-primaria" />
            <span className="font-display text-lg font-bold">{instalacao?.nome_instituicao ?? "Instituição"}</span>
          </div>
          <span aria-hidden className="h-8 w-px bg-borda" />
          <ol className="flex items-start">
            {equipes.map((c, i) => {
              const sobre = alvo?.tipo === "coluna" && alvo.colunaId === c.id;
              return (
                <li key={c.id} className="relative flex flex-col items-center px-5">
                  {/* Barra horizontal que liga as equipes (meia barra nas pontas). */}
                  <span aria-hidden className={cn("absolute top-0 h-px bg-borda", i === 0 ? "right-0 left-1/2" : i === equipes.length - 1 ? "right-1/2 left-0" : "inset-x-0")} />
                  <span aria-hidden className="h-6 w-px bg-borda" />
                  <div
                    data-alvo-coluna={recebe(c) ? c.id! : undefined}
                    className={cn("flex flex-col items-center gap-0 rounded-3xl p-2 transition-all duration-200", sobre && "bg-primaria-fundo ring-2 ring-primaria")}
                  >
                    <div className="flex w-68 flex-col rounded-2xl bg-texto/6 px-4 py-2 text-center">
                      <span className="font-display text-lg font-bold">{c.codigo}</span>
                      <span className="text-xs text-texto-fraco">{subtitulo(c)}</span>
                    </div>
                    {c.agrupar === "plantao" && (
                      <>
                        <span aria-hidden className="h-5 w-px bg-borda" />
                        <div data-alvo-lider={c.id!} className={cn("rounded-2xl", alvo?.tipo === "lider" && alvo.colunaId === c.id && "ring-2 ring-primaria")}>
                          {c.lider ? (
                            <CartaoPessoa c={c.lider} colunas={todas} arraste={arraste} aoMover={aoMover} compacto />
                          ) : (
                            <span className="grid h-16 w-68 place-items-center rounded-2xl border border-dashed border-borda text-sm text-texto-fraco">Sem líder</span>
                          )}
                        </div>
                      </>
                    )}
                    {c.membros.length > 0 && (
                      <ul className="relative mt-0 ml-8 flex flex-col gap-2 border-l border-borda pt-3 pl-5">
                        {c.membros.map((m) => (
                          <li key={m.pessoaId} className="relative">
                            <span aria-hidden className="absolute top-1/2 -left-5 h-px w-5 bg-borda" />
                            <CartaoPessoa c={m} colunas={todas} arraste={arraste} aoMover={aoMover} compacto />
                          </li>
                        ))}
                      </ul>
                    )}
                  </div>
                </li>
              );
            })}
          </ol>
          {sem && sem.membros.length > 0 && (
            <section
              aria-label={sem.codigo}
              data-alvo-coluna={recebe(sem) ? SEM : undefined}
              className={cn(
                "mt-10 flex max-w-5xl flex-col gap-3 rounded-3xl bg-texto/4 p-4 transition-all duration-200",
                alvo?.tipo === "coluna" && alvo.colunaId === SEM && "bg-primaria-fundo ring-2 ring-primaria",
              )}
            >
              <p className="text-sm font-semibold text-texto-suave">
                {sem.codigo} · {sem.membros.length}
              </p>
              <ul className="flex flex-wrap gap-2">
                {sem.membros.map((m) => (
                  <li key={m.pessoaId}>
                    <CartaoPessoa c={m} colunas={todas} arraste={arraste} aoMover={aoMover} compacto />
                  </li>
                ))}
              </ul>
            </section>
          )}
        </div>
      </div>
    </div>
  );
}

// ── Confirmação, desfazer ─────────────────────────────────────────────────────────────────────────────────────────

type Pedido = Movimento & { aPartirDe: DataIso; tipoAlteracao: "mudanca" | "correcao"; motivo: string };

type Opcoes = Pick<Pedido, "aPartirDe" | "tipoAlteracao" | "motivo">;

function useMover() {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const atualizar = () =>
    Promise.all([
      qc.invalidateQueries({ queryKey: chavesQuadro.todos }),
      qc.invalidateQueries({ queryKey: chavesPessoas.todas }),
      qc.invalidateQueries({ queryKey: chavesPessoas.equipes }),
      qc.invalidateQueries({ queryKey: ["escala"] }),
    ]);

  const trocarEquipe = (vinculoId: string, equipeId: string, versao: string | null, o: Opcoes) =>
    moverNoQuadro(
      {
        acao: "escala",
        vinculo_id: vinculoId,
        valor: { tipo: "plantao_12x36", equipe_id: equipeId },
        a_partir_de: o.aPartirDe,
        tipo: o.tipoAlteracao,
        motivo: o.motivo.trim() || null,
        versao,
      },
      crypto.randomUUID(),
    );
  const trocarDepartamento = (vinculoId: string, departamentoId: string | null, versao: string | null, o: Opcoes) =>
    moverNoQuadro(
      {
        acao: "departamento",
        vinculo_id: vinculoId,
        departamento_id: departamentoId,
        a_partir_de: o.aPartirDe,
        tipo: o.tipoAlteracao,
        motivo: o.motivo.trim() || null,
        versao,
      },
      crypto.randomUUID(),
    );
  const trocarLider = (equipeId: string, pessoaId: string | null, versao: string | null, o: Opcoes) =>
    moverNoQuadro(
      { acao: "lider", equipe_id: equipeId, pessoa_id: pessoaId, a_partir_de: o.aPartirDe, tipo: o.tipoAlteracao, motivo: o.motivo.trim() || null, versao },
      crypto.randomUUID(),
    );

  return useMutation({
    mutationFn: async (p: Pedido) => {
      const { cartao, destino } = p;
      if (p.tipo === "departamento") {
        const quadro = await trocarDepartamento(cartao.vinculoId, destino.id, cartao.versaoDepartamento, p);
        return { p, mudaEquipe: false, liderAnterior: null, quadro };
      }
      const mudaEquipe = cartao.equipeId !== destino.id;
      let quadro: QuadroVista | null = null;
      if (mudaEquipe) quadro = await trocarEquipe(cartao.vinculoId, destino.id!, cartao.versaoEscala, p);
      if (p.tipo === "lider") {
        const versao = quadro ? versaoLideresEm(quadro, destino.id!) : destino.versaoLideres;
        quadro = await trocarLider(destino.id!, cartao.pessoaId, versao, p);
      }
      return { p, mudaEquipe, liderAnterior: destino.lider?.pessoaId ?? null, quadro: quadro! };
    },
    onSuccess: async ({ p, mudaEquipe, liderAnterior, quadro }) => {
      await atualizar();
      const desfazer = async () => {
        try {
          // Desfazer é uma correção na mesma data: o histórico guarda as duas, e a vigência volta a ser a de antes.
          const corr: Opcoes = { aPartirDe: p.aPartirDe, tipoAlteracao: "correcao", motivo: "Desfeito no quadro" };
          let q = quadro;
          if (p.tipo === "departamento") await trocarDepartamento(p.cartao.vinculoId, p.cartao.departamentoId, versaoDepartamentoEm(q, p.cartao.vinculoId), corr);
          if (p.tipo === "lider") q = await trocarLider(p.destino.id!, liderAnterior, versaoLideresEm(q, p.destino.id!), corr);
          if (mudaEquipe && p.cartao.equipeId) await trocarEquipe(p.cartao.vinculoId, p.cartao.equipeId, versaoEscalaEm(q, p.cartao.vinculoId), corr);
          await atualizar();
          avisar("Desfeito.");
        } catch (e) {
          await atualizar();
          avisar(mensagemDeErro(e) ?? "Não foi possível desfazer.", "perigo");
        }
      };
      const texto =
        p.tipo === "lider"
          ? `${p.cartao.nome} é líder de ${p.destino.codigo} a partir de ${formatarData(p.aPartirDe)}.`
          : p.destino.id === null
            ? `${p.cartao.nome} fica sem departamento a partir de ${formatarData(p.aPartirDe)}.`
            : `${p.cartao.nome} está em ${p.destino.codigo} a partir de ${formatarData(p.aPartirDe)}.`;
      // Quem vem de "Sem plantão" tinha outra escala (expediente, jornada): voltar a ela é pela ficha.
      const podeDesfazer = !mudaEquipe || !!p.cartao.equipeId;
      avisar(texto, "sucesso", podeDesfazer ? { acao: { rotulo: "Desfazer", aoClicar: () => void desfazer() } } : {});
    },
    onError: () => void atualizar(),
  });
}

function Confirmacao({ m, em, todas, aoFechar }: { m: Movimento | null; em: DataIso; todas: ColunaQuadro[]; aoFechar: () => void }) {
  const [aPartirDe, setAPartirDe] = useState<DataIso | null>(em);
  const [tipo, setTipo] = useState<"mudanca" | "correcao">("mudanca");
  const [motivo, setMotivo] = useState("");
  const mover = useMover();
  useEffect(() => {
    if (m) {
      setAPartirDe(em);
      setTipo("mudanca");
      setMotivo("");
      mover.reset();
    }
  }, [m, em]); // eslint-disable-line react-hooks/exhaustive-deps
  if (!m)
    return (
      <Dialogo aberto={false} aoFechar={aoFechar} titulo="">
        {null}
      </Dialogo>
    );
  const tambemMove = m.tipo === "lider" && m.cartao.equipeId !== m.destino.id;
  const origem = todas.find((c) => c.id === colunaDoCartao(m.cartao, m.destino.agrupar)) ?? todas.find((c) => c.id === null);
  const titulo = m.tipo === "lider" ? `Tornar ${m.cartao.nome} líder` : `Mover ${m.cartao.nome}`;
  return (
    <Dialogo aberto aoFechar={aoFechar} titulo={titulo} className="md:w-lg">
      <form
        noValidate
        className="flex flex-col gap-4"
        onSubmit={(e) => {
          e.preventDefault();
          if (!aPartirDe) return;
          mover.mutate({ ...m, aPartirDe, tipoAlteracao: tipo, motivo }, { onSuccess: aoFechar });
        }}
      >
        <p>
          {m.tipo === "lider" ? (
            <>
              {tambemMove ? `Mover para ${m.destino.codigo} e tornar` : "Tornar"} <strong>{m.cartao.nome}</strong> líder de <strong>{m.destino.codigo}</strong>
              {m.destino.lider ? ` no lugar de ${m.destino.lider.nome}` : ""} a partir de:
            </>
          ) : (
            <>
              Mover <strong>{m.cartao.nome}</strong> de <strong>{origem?.codigo}</strong> para{" "}
              <strong>{m.destino.codigo}</strong> a partir de:
            </>
          )}
        </p>
        {m.tipo !== "departamento" && !m.cartao.equipeId && (
          <p className="rounded-xl bg-info-fundo px-3 py-2 text-sm text-info">
            A escala passa a ser plantão 12x36 em {m.destino.codigo}. Voltar à escala anterior é pela ficha.
          </p>
        )}
        <CampoData rotulo="A partir de" valor={aPartirDe} aoMudar={setAPartirDe} erro={aPartirDe ? null : "Escolha a data."} />
        <div className="flex flex-col gap-2">
          <Segmentos
            rotulo="Tipo de alteração"
            opcoes={[
              { valor: "mudanca", rotulo: "Mudança" },
              { valor: "correcao", rotulo: "Correção" },
            ]}
            valor={tipo}
            aoMudar={setTipo}
          />
          <p className="text-sm text-texto-suave">
            {tipo === "mudanca" ? "Daqui para a frente: antes da data, continua como estava." : "Estava errado: a partir da data, o registro é corrigido."}
          </p>
        </div>
        <Campo rotulo="Motivo (opcional)" value={motivo} onChange={(e) => setMotivo(e.target.value)} />
        {mover.error && <p className="text-sm text-perigo">{mensagemDeErro(mover.error)}</p>}
        <div className="flex justify-end gap-2">
          <Botao variante="fantasma" onClick={aoFechar}>
            Cancelar
          </Botao>
          <Botao type="submit" carregando={mover.isPending}>
            Confirmar
          </Botao>
        </div>
      </form>
    </Dialogo>
  );
}

// ── Tela ──────────────────────────────────────────────────────────────────────────────────────────────────────────

export function Quadro({
  em,
  visao,
  aoMudarVisao,
  agrupar,
  aoMudarAgrupar,
  filtroEm,
}: {
  em: DataIso;
  visao: VisaoQuadro;
  aoMudarVisao: (v: VisaoQuadro) => void;
  agrupar: Agrupamento;
  aoMudarAgrupar: (a: Agrupamento) => void;
  /** "Quadro em" (data), que fica com os demais controles. */
  filtroEm?: ReactNode;
}) {
  const quadro = useQuery(consultaQuadro(em, agrupar));
  const [busca, setBusca] = useState("");
  const [departamento, setDepartamento] = useState("");
  const [cargo, setCargo] = useState("");
  const [movimento, setMovimento] = useState<Movimento | null>(null);
  const [trocando, setTrocando] = useState<CartaoQuadro | null>(null);
  const { data: eu } = useQuery(consultaEu);

  const todas = useMemo(() => (quadro.data ? montarQuadro(quadro.data) : []), [quadro.data]);
  const { departamentos, cargos } = useMemo(() => opcoesDoQuadro(todas), [todas]);
  const colunas = useMemo(() => filtrarQuadro(todas, { busca, departamento, cargo }), [todas, busca, departamento, cargo]);
  const { arraste, alvo, fantasma } = useArrastar(todas, setMovimento);

  const [cheia, setCheia] = useState(false);
  useTravaRolagem(cheia);
  const [recolhido, setRecolhido] = useState(false);
  const botaoCheia = useRef<HTMLButtonElement>(null);

  // A sobreposição fixa é o modo; a tela cheia nativa do navegador é só um extra (pode ser recusada, sem problema).
  // `requestFullscreen` roda dentro do clique, sem await antes.
  const entrarNaCheia = () => {
    setCheia(true);
    void document.documentElement.requestFullscreen?.().catch(() => undefined);
  };
  const sairDaCheia = () => {
    setCheia(false);
    if (document.fullscreenElement) void document.exitFullscreen().catch(() => undefined);
    requestAnimationFrame(() => botaoCheia.current?.focus());
  };
  // Esc na tela cheia nativa fecha só ela (o navegador não entrega a tecla à página): a sobreposição acompanha.
  useEffect(() => {
    if (!cheia) return;
    const mudou = () => {
      if (!document.fullscreenElement) setCheia(false);
    };
    document.addEventListener("fullscreenchange", mudou);
    return () => document.removeEventListener("fullscreenchange", mudou);
  }, [cheia]);

  // Esc sai da tela cheia (a não ser que o Esc seja de um menu ou diálogo aberto, que o tratam antes).
  useEffect(() => {
    if (!cheia) return;
    const tecla = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented || document.querySelector("dialog[open], [data-flutuante]")) return;
      sairDaCheia();
    };
    document.addEventListener("keydown", tecla);
    return () => document.removeEventListener("keydown", tecla);
  }, [cheia]);

  const controles = (compacto: boolean) => (
    <>
      {filtroEm}
      <Segmentos
        rotulo="Agrupar por"
        opcoes={[
          { valor: "departamento", rotulo: "Departamento" },
          { valor: "plantao", rotulo: "Plantão" },
        ]}
        valor={agrupar}
        aoMudar={(a) => {
          setDepartamento("");
          aoMudarAgrupar(a);
        }}
        className={compacto ? "w-full" : undefined}
      />
      <Segmentos
        rotulo="Visão do quadro"
        opcoes={[
          { valor: "colunas", rotulo: "Colunas" },
          { valor: "organograma", rotulo: "Organograma" },
        ]}
        valor={visao}
        aoMudar={aoMudarVisao}
        className={compacto ? "w-full" : undefined}
      />
      <div className={cn("flex h-10 items-center gap-2 rounded-xl bg-texto/6 px-3 transition-colors focus-within:bg-texto/10", compacto ? "w-full" : "min-w-48 flex-1 md:max-w-64")}>
        <Search aria-hidden className="size-4 shrink-0 text-texto-fraco" />
        <input
          type="search"
          aria-label="Buscar no quadro"
          placeholder="Nome ou #matrícula"
          value={busca}
          onChange={(e) => setBusca(e.target.value)}
          className="h-full min-w-0 flex-1 bg-transparent outline-none placeholder:text-texto-fraco"
        />
      </div>
      {agrupar === "plantao" && (
        <Seletor
          rotulo="Departamento"
          opcoes={[{ valor: "", rotulo: "Departamento: todos" }, ...departamentos.map((d) => ({ valor: d, rotulo: d }))]}
          valor={departamento}
          aoMudar={setDepartamento}
          className={compacto ? "w-full" : "w-auto"}
        />
      )}
      <Seletor
        rotulo="Cargo"
        opcoes={[{ valor: "", rotulo: "Cargo: todos" }, ...cargos.map((c) => ({ valor: c, rotulo: c }))]}
        valor={cargo}
        aoMudar={setCargo}
        className={compacto ? "w-full" : "w-auto"}
      />
    </>
  );

  const erro = quadro.error;
  const grafico = (alta: boolean) =>
    erro ? (
      <p role="alert" className="text-perigo">
        {mensagemDeErro(erro)}
      </p>
    ) : quadro.isPending ? (
      <div aria-busy="true" aria-label="Carregando o quadro" className="h-96 animate-pulse rounded-3xl bg-texto/6" />
    ) : (
      <TrocaNoQuadro value={eu?.capacidades.editar_dados ? setTrocando : null}>
        {visao === "colunas" ? (
          <VisaoColunas colunas={colunas} todas={todas} arraste={arraste} alvo={alvo} aoMover={setMovimento} />
        ) : (
          <VisaoOrganograma colunas={colunas} todas={todas} arraste={arraste} alvo={alvo} aoMover={setMovimento} cheia={alta} aoAlternarCheia={alta ? sairDaCheia : entrarNaCheia} />
        )}
      </TrocaNoQuadro>
    );

  return (
    <div className="flex flex-col gap-4">
      {cheia ? (
        createPortal(
          <div role="dialog" aria-label="Quadro em tela cheia" className="fixed inset-0 z-40 flex flex-col bg-fundo">
            <div className="relative min-h-0 flex-1 overflow-auto p-3">{grafico(true)}</div>
            <div className="absolute top-5 left-5 z-20 flex w-72 flex-col gap-2 rounded-2xl bg-superficie-elevada/95 p-2 shadow-elevada ring-1 ring-borda backdrop-blur">
              <div className="flex items-center justify-between gap-2 pl-2">
                <span className="font-display text-sm font-semibold">Quadro</span>
                <span className="flex gap-1">
                  <button
                    type="button"
                    aria-label={recolhido ? "Mostrar controles" : "Recolher controles"}
                    aria-expanded={!recolhido}
                    onClick={() => setRecolhido((r) => !r)}
                    className="grid size-8 place-items-center rounded-lg hover:bg-texto/8"
                  >
                    {recolhido ? <ChevronDown aria-hidden className="size-4" /> : <ChevronUp aria-hidden className="size-4" />}
                  </button>
                  <button
                    type="button"
                    aria-label="Sair da tela cheia"
                    onClick={sairDaCheia}
                    className="grid size-8 place-items-center rounded-lg hover:bg-texto/8"
                  >
                    <X aria-hidden className="size-4" />
                  </button>
                </span>
              </div>
              {!recolhido && <div className="flex max-h-96 flex-col gap-2 overflow-y-auto p-1">{controles(true)}</div>}
            </div>
          </div>,
          document.body,
        )
      ) : (
        <>
          <div className="flex flex-wrap items-center gap-2">
            {controles(false)}
            <Botao ref={botaoCheia} variante="secundaria" className="ml-auto" onClick={entrarNaCheia}>
              <Expand aria-hidden className="size-4" />
              Tela cheia
            </Botao>
          </div>
          {grafico(false)}
        </>
      )}
      {fantasma}
      <Confirmacao m={movimento} em={em} todas={todas} aoFechar={() => setMovimento(null)} />
      <Dialogo aberto={!!trocando} aoFechar={() => setTrocando(null)} titulo="Registrar troca" className="md:w-xl">
        {trocando && (
          <FormTroca
            pessoas={todas
              .flatMap((t) => [...(t.lider ? [t.lider] : []), ...t.membros])
              .filter((x) => x.doze)
              .map((x) => ({ pessoa_id: x.pessoaId, nome: x.nome }))}
            pessoaInicial={trocando.pessoaId}
            diaInicial={em}
            aoFechar={() => setTrocando(null)}
          />
        )}
      </Dialogo>
    </div>
  );
}
