// Gráfico da linha do tempo (estilo Gantt): uma linha por pessoa, o tempo na horizontal. Em cada linha, de cima para
// baixo: férias e afastamento (em destaque), vínculo (faixa base), cargo (uma cor por cargo) e escala. O desligamento é
// um marcador. Arrastar navega, Ctrl + roda (ou os botões) muda o zoom, clicar leva à ficha. Só desenha o que o servidor
// mandou (`/linha-do-tempo/faixas`); nenhuma regra é derivada aqui.
import { useNavigate } from "@tanstack/react-router";
import { Minus, Plus } from "lucide-react";
import { type CSSProperties, type PointerEvent, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { Avatar } from "@/componentes/Avatar";
import { Link } from "@tanstack/react-router";
import { formatarDataCurta, hoje as hojeIso } from "@/lib/datas";
import { barra, diaN, type Faixa, janela, matizDe, meses, NIVEIS, nomeMesCurto, ORDEM_NIVEIS, type Nivel, type PessoaFaixas } from "@/lib/gantt";
import { cn } from "@/lib/utils";

const COLUNA_NOME = 224;
const ALTURA_LINHA = 56;
const ALTURA_LINHA_ESCALA = 44;
const ALTURA_CABECALHO = 44;

/** Fundo de uma faixa de cargo: matiz do nome, luminosidade do tema (`--serie-l`). */
const corDoCargo = (nome: string): CSSProperties => ({
  backgroundColor: `oklch(var(--serie-l) 0.07 ${matizDe(nome)})`,
  borderColor: `oklch(calc(var(--serie-l) + 0.18) 0.1 ${matizDe(nome)})`,
});

/** "Plantão 12x36 PL1D" → "PL1D"; o resto fica como veio. */
const rotuloEscala = (valor: string) => valor.replace(/^Plantão 12x36 /, "");

const periodo = (f: Faixa) => {
  const ini = f.inicio ? formatarDataCurta(f.inicio) : "admissão a confirmar";
  if (f.fim) return `${ini} a ${formatarDataCurta(f.fim)}`;
  return f.tipo === "afastamento" ? `${ini}, sem volta` : `${ini}, até hoje`;
};
const ROTULO_TIPO: Record<string, string> = { vinculo: "Vínculo", cargo: "Cargo", escala: "Escala", ferias: "Férias", afastamento: "Afastamento", departamento: "Departamento", salario: "Salário" };
const dica = (f: Faixa) => `${ROTULO_TIPO[f.tipo] ?? f.tipo} · ${f.valor} — ${periodo(f)}`;

export type GrupoGantt = { titulo: string; pessoas: readonly PessoaFaixas[] };

/**
 * `variante="escala"`: o foco é a escala (barras rotuladas) com férias e afastamento por cima; `grupos` separa as
 * linhas em blocos com título (a Escala agrupa por plantão). Sem `grupos`, uma linha por pessoa, na ordem dada.
 */
export function Gantt({
  pessoas,
  de,
  rotulo = "Linha do tempo em gráfico",
  variante = "pessoa",
  grupos,
}: {
  pessoas: readonly PessoaFaixas[];
  de?: string | undefined;
  rotulo?: string;
  variante?: "pessoa" | "escala";
  grupos?: readonly GrupoGantt[] | undefined;
}) {
  const navigate = useNavigate();
  const hoje = hojeIso();
  const [nivel, setNivel] = useState<Nivel>(variante === "escala" ? "mes" : "ano");
  const [tip, setTip] = useState<{ x: number; y: number; texto: string } | null>(null);
  const area = useRef<HTMLDivElement>(null);
  const arrasto = useRef<{ x: number; y: number; sx: number; sy: number; moveu: boolean } | null>(null);
  const ancora = useRef<number | null>(null);
  const iniciou = useRef(false);

  const pxDia = NIVEIS[nivel];
  const { ini, fim } = useMemo(() => janela(pessoas, hoje, de), [pessoas, hoje, de]);
  const largura = (fim - ini) * pxDia;
  const grade = useMemo(() => meses(ini, fim), [ini, fim]);
  const anos = useMemo(() => {
    const m = new Map<number, { x: number; w: number }>();
    for (const g of grade) {
      const x = (g.dia - ini) * pxDia;
      const w = g.dias * pxDia;
      const a = m.get(g.ano);
      m.set(g.ano, a ? { x: a.x, w: a.w + w } : { x, w });
    }
    return [...m.entries()];
  }, [grade, ini, pxDia]);
  const xHoje = (diaN(hoje) - ini + 0.5) * pxDia;

  // Na 1ª vez, mostra o "hoje" perto do fim da janela visível; ao mudar o zoom, mantém o dia do centro.
  useLayoutEffect(() => {
    const el = area.current;
    if (!el) return;
    const visivel = el.clientWidth - COLUNA_NOME;
    if (!iniciou.current && pessoas.length > 0) {
      iniciou.current = true;
      el.scrollLeft = Math.max(0, xHoje - visivel * 0.8);
    } else if (ancora.current != null) {
      el.scrollLeft = Math.max(0, (ancora.current - ini) * pxDia - visivel / 2);
      ancora.current = null;
    }
  }, [pxDia, pessoas.length, ini, xHoje]);

  function mudarNivel(novo: Nivel, diaCentro?: number) {
    const el = area.current;
    if (novo === nivel || !el) return;
    ancora.current = diaCentro ?? ini + (el.scrollLeft + (el.clientWidth - COLUNA_NOME) / 2) / pxDia;
    setNivel(novo);
  }
  const passo = (d: 1 | -1, diaCentro?: number) => {
    const i = ORDEM_NIVEIS.indexOf(nivel) + d;
    const n = ORDEM_NIVEIS[i];
    if (n) mudarNivel(n, diaCentro);
  };

  // Ctrl + roda: zoom. Escuta nativa (não passiva) para segurar o zoom da página.
  const aoRoda = useRef((_e: WheelEvent) => {});
  aoRoda.current = (e) => {
    const el = area.current;
    if (!e.ctrlKey || !el) return;
    e.preventDefault();
    const r = el.getBoundingClientRect();
    passo(e.deltaY < 0 ? 1 : -1, ini + (el.scrollLeft + e.clientX - r.left - COLUNA_NOME) / pxDia);
  };
  useEffect(() => {
    const el = area.current;
    if (!el) return;
    const f = (e: WheelEvent) => aoRoda.current(e);
    el.addEventListener("wheel", f, { passive: false });
    return () => el.removeEventListener("wheel", f);
  }, []);
  function descer(e: PointerEvent<HTMLDivElement>) {
    if (e.button !== 0 || (e.target as HTMLElement).closest("a,button")) return;
    const el = area.current!;
    arrasto.current = { x: e.clientX, y: e.clientY, sx: el.scrollLeft, sy: el.scrollTop, moveu: false };
  }
  function mover(e: PointerEvent<HTMLDivElement>) {
    const a = arrasto.current;
    const el = area.current;
    if (a && el) {
      const dx = e.clientX - a.x;
      const dy = e.clientY - a.y;
      if (!a.moveu && Math.abs(dx) + Math.abs(dy) > 4) {
        a.moveu = true;
        setTip(null);
      }
      if (a.moveu) {
        el.scrollLeft = a.sx - dx;
        el.scrollTop = a.sy - dy;
        return;
      }
    }
    const alvo = (e.target as HTMLElement).closest<HTMLElement>("[data-dica]");
    setTip(alvo ? { x: e.clientX, y: e.clientY, texto: alvo.dataset.dica! } : null);
  }
  function soltar() {
    // `moveu` fica até o clique que vem logo depois (para não abrir a ficha ao arrastar).
    const a = arrasto.current;
    arrasto.current = null;
    if (a?.moveu) {
      suprimir.current = true;
      setTimeout(() => (suprimir.current = false), 0);
    }
  }
  const suprimir = useRef(false);
  const abrir = (id: string) => {
    if (!suprimir.current) void navigate({ to: "/pessoas/$id", params: { id } } as never);
  };

  return (
    <div className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center gap-3">
        <div role="group" aria-label="Zoom" className="flex items-center gap-1 rounded-xl bg-superficie-elevada p-1 shadow-suave">
          <button type="button" aria-label="Afastar" disabled={nivel === "ano"} onClick={() => passo(-1)} className="grid size-8 place-items-center rounded-lg hover:bg-texto/8 disabled:opacity-40">
            <Minus aria-hidden className="size-4" />
          </button>
          <span className="w-24 text-center text-sm">{{ ano: "Ano", trimestre: "Trimestre", mes: "Mês" }[nivel]}</span>
          <button type="button" aria-label="Aproximar" disabled={nivel === "mes"} onClick={() => passo(1)} className="grid size-8 place-items-center rounded-lg hover:bg-texto/8 disabled:opacity-40">
            <Plus aria-hidden className="size-4" />
          </button>
        </div>
        <Legenda foco={variante === "escala"} />
      </div>
      <div
        ref={area}
        role="group"
        aria-label={rotulo}
        onPointerDown={descer}
        onPointerMove={mover}
        onPointerUp={soltar}
        onPointerLeave={() => {
          arrasto.current = null;
          setTip(null);
        }}
        className="relative max-h-176 cursor-grab overflow-auto rounded-3xl bg-superficie shadow-suave select-none"
      >
        <div style={{ width: COLUNA_NOME + largura }} className="relative">
          <div className="sticky top-0 z-20 flex bg-superficie" style={{ height: ALTURA_CABECALHO }}>
            <div className="sticky left-0 z-30 shrink-0 bg-superficie" style={{ width: COLUNA_NOME }} />
            <div className="relative" style={{ width: largura }}>
              {anos.map(([ano, p]) => (
                <div key={ano} className="absolute top-0 flex h-5 items-center border-l border-texto/10 pl-2 text-xs font-semibold" style={{ left: p.x, width: p.w }}>
                  {p.w > 40 ? ano : ""}
                </div>
              ))}
              {grade.map((g) => (
                <div key={g.dia} className="absolute top-5 flex h-5 items-center border-l border-texto/6 pl-1" style={{ left: (g.dia - ini) * pxDia, width: g.dias * pxDia }}>
                  {g.dias * pxDia >= 28 && <span className="text-xs text-texto-fraco">{nomeMesCurto(g.mes)}</span>}
                </div>
              ))}
            </div>
          </div>
          <div className="relative">
            <div aria-hidden className="pointer-events-none absolute top-0 bottom-0 z-10 w-px bg-primaria" style={{ left: COLUNA_NOME + xHoje }} />
            {(grupos ?? [{ titulo: "", pessoas }]).map((g) => (
              <div key={g.titulo} role={g.titulo ? "group" : undefined} aria-label={g.titulo || undefined}>
                {g.titulo && (
                  <div className="flex h-8 border-t border-texto/6 bg-superficie-forte">
                    <div className="sticky left-0 z-10 flex shrink-0 items-center gap-2 bg-superficie-forte px-3 text-sm font-semibold" style={{ width: COLUNA_NOME }}>
                      {g.titulo}
                      <span className="text-xs font-normal text-texto-fraco">{g.pessoas.length}</span>
                    </div>
                  </div>
                )}
                {g.pessoas.map((p) => (
                  <Linha key={p.pessoa.id} p={p} ini={ini} pxDia={pxDia} largura={largura} hoje={hoje} aoAbrir={abrir} variante={variante} />
                ))}
              </div>
            ))}
          </div>
        </div>
      </div>
      {tip && (
        <div role="tooltip" className="pointer-events-none fixed z-50 max-w-72 rounded-lg bg-superficie-forte px-3 py-2 text-sm shadow-elevada ring-1 ring-borda" style={{ left: tip.x + 14, top: tip.y + 14 }}>
          {tip.texto}
        </div>
      )}
    </div>
  );
}

function Linha({ p, ini, pxDia, largura, hoje, aoAbrir, variante }: { p: PessoaFaixas; ini: number; pxDia: number; largura: number; hoje: string; aoAbrir: (id: string) => void; variante: "pessoa" | "escala" }) {
  const foco = variante === "escala";
  const por = (t: Faixa["tipo"]) => p.faixas.filter((f) => f.tipo === t).map((f) => barra(f, ini, pxDia, hoje));
  const xDeslig = p.desligamento ? (diaN(p.desligamento) + 1 - ini) * pxDia : null;
  return (
    <div className="group flex border-t border-texto/6" style={{ height: foco ? ALTURA_LINHA_ESCALA : ALTURA_LINHA }}>
      <div className="sticky left-0 z-10 flex shrink-0 items-center gap-2 bg-superficie px-3 group-hover:bg-superficie-elevada" style={{ width: COLUNA_NOME }}>
        <Avatar nome={p.pessoa.nome} login={p.pessoa.nome} matiz={null} simbolo={null} className="size-7 text-xs" />
        <Link to="/pessoas/$id" params={{ id: p.pessoa.id }} className="flex min-w-0 flex-col rounded-md leading-tight hover:underline">
          <span className="truncate text-sm font-medium">{p.pessoa.nome}</span>
          {p.pessoa.matricula != null && <span className="font-mono text-xs text-texto-fraco">#{p.pessoa.matricula}</span>}
        </Link>
      </div>
      <div className="relative cursor-pointer" style={{ width: largura }} onClick={() => aoAbrir(p.pessoa.id)}>
        {!foco && por("vinculo").map((b, i) => (
          <div
            key={`v${i}`}
            role="img"
            aria-label={dica(b.faixa)}
            data-dica={dica(b.faixa)}
            className={cn("absolute rounded-full bg-texto/20", b.semInicio && "border-l-2 border-dashed border-texto/40")}
            style={{ left: b.x, width: b.largura, top: 17, height: 5 }}
          />
        ))}
        {!foco && por("cargo").map((b, i) => (
          <div
            key={`c${i}`}
            role="img"
            aria-label={dica(b.faixa)}
            data-dica={dica(b.faixa)}
            className="absolute flex items-center overflow-clip rounded-md border px-1.5 text-xs whitespace-nowrap"
            style={{ left: b.x, width: b.largura, top: 24, height: 18, ...corDoCargo(b.faixa.valor) }}
          >
            {/* O nome acompanha a rolagem: fica visível mesmo quando o começo da faixa saiu da tela. */}
            {b.largura > 70 && (
              <span className="sticky truncate" style={{ left: COLUNA_NOME + 6 }}>
                {b.faixa.valor}
              </span>
            )}
          </div>
        ))}
        {por("escala").map((b, i) =>
          foco ? (
            <div
              key={`e${i}`}
              role="img"
              aria-label={dica(b.faixa)}
              data-dica={dica(b.faixa)}
              className="absolute flex items-center overflow-clip rounded-md bg-info/30 px-1.5 text-xs whitespace-nowrap"
              style={{ left: b.x, width: b.largura, top: 19, height: 20 }}
            >
              {b.largura > 60 && (
                <span className="sticky truncate" style={{ left: COLUNA_NOME + 6 }}>
                  {rotuloEscala(b.faixa.valor)}
                </span>
              )}
            </div>
          ) : (
            <div key={`e${i}`} role="img" aria-label={dica(b.faixa)} data-dica={dica(b.faixa)} className="absolute rounded-full bg-info/45" style={{ left: b.x, width: b.largura, top: 45, height: 6 }} />
          ),
        )}
        {por("ferias").map((b, i) => (
          <div key={`f${i}`} role="img" aria-label={dica(b.faixa)} data-dica={dica(b.faixa)} className="absolute rounded-md bg-sucesso/70" style={{ left: b.x, width: b.largura, top: 3, height: 11 }} />
        ))}
        {por("afastamento").map((b, i) => (
          <div
            key={`a${i}`}
            role="img"
            aria-label={dica(b.faixa)}
            data-dica={dica(b.faixa)}
            className={cn("absolute rounded-md bg-aviso/70", b.aberta && "border-2 border-dashed border-aviso bg-aviso/25")}
            style={{ left: b.x, width: b.largura, top: 3, height: 11 }}
          />
        ))}
        {xDeslig != null && (
          <div
            role="img"
            aria-label={`Desligamento — ${formatarDataCurta(p.desligamento)}`}
            data-dica={`Desligamento — ${formatarDataCurta(p.desligamento)}`}
            className="absolute size-3 rotate-45 bg-perigo"
            style={{ left: xDeslig - 6, top: 15 }}
          />
        )}
      </div>
    </div>
  );
}

function Legenda({ foco }: { foco: boolean }) {
  const item = (cls: string, rotulo: string, estilo?: CSSProperties) => (
    <li className="flex items-center gap-1.5">
      <span aria-hidden className={cn("inline-block h-2.5 w-5 rounded-sm", cls)} style={estilo} />
      {rotulo}
    </li>
  );
  return (
    <ul aria-label="Legenda" className="flex flex-wrap items-center gap-x-4 gap-y-1 text-xs text-texto-suave">
      {!foco && item("bg-texto/20", "Vínculo")}
      {!foco && item("border", "Cargo (uma cor por cargo)", corDoCargo("Cargo"))}
      {item("bg-info/45", "Escala")}
      {item("bg-sucesso/70", "Férias")}
      {item("bg-aviso/70", "Afastamento")}
      {item("border-2 border-dashed border-aviso bg-aviso/25", "Afastamento sem volta")}
      {!foco && (
        <li className="flex items-center gap-1.5">
          <span aria-hidden className="inline-block size-2.5 rotate-45 bg-perigo" />
          Desligamento
        </li>
      )}
      <li className="flex items-center gap-1.5">
        <span aria-hidden className="inline-block h-3 w-px bg-primaria" />
        Hoje
      </li>
    </ul>
  );
}
