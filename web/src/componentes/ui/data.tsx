import { CalendarDays, ChevronLeft, ChevronRight } from "lucide-react";
import { type KeyboardEvent, useEffect, useId, useRef, useState } from "react";
import { Balao } from "@/componentes/ui/balao";
import {
  type DataIso,
  diaDaSemana,
  formatarData,
  hoje,
  lerData,
  nomeDoMes,
  somarDias,
  somarMeses,
} from "@/lib/datas";
import { cn } from "@/lib/utils";

export type Atalho = { rotulo: string; data: DataIso };

const SEMANA = ["D", "S", "T", "Q", "Q", "S", "S"];
const SEMANA_LONGA = ["domingo", "segunda", "terça", "quarta", "quinta", "sexta", "sábado"];
const MESES_CURTOS = ["jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez"];

/** Máscara enquanto digita: só dígitos viram `dd/mm/aaaa`; letras ficam (atalhos como "hoje"). */
function mascarar(t: string): string {
  if (/[a-zà-ú]/i.test(t)) return t;
  const d = t.replace(/\D/g, "").slice(0, 8);
  return [d.slice(0, 2), d.slice(2, 4), d.slice(4)].filter(Boolean).join("/");
}

/**
 * Campo de data próprio (D26: nada do calendário nativo). Digita-se `dd/mm/aaaa` (ou "hoje", `dd/mm`), com o
 * calendário num balão: setas andam por dia/semana, PageUp/PageDown por mês, Enter escolhe. Atalhos opcionais.
 */
export function CampoData({
  rotulo,
  valor,
  aoMudar,
  atalhos = [],
  erro,
  ocultarRotulo = false,
  className,
  autoFoco = false,
}: {
  rotulo: string;
  valor: DataIso | null;
  aoMudar: (d: DataIso) => void;
  atalhos?: readonly Atalho[];
  erro?: string | null;
  ocultarRotulo?: boolean;
  className?: string;
  autoFoco?: boolean;
}) {
  const id = useId();
  const [texto, setTexto] = useState(valor ? formatarData(valor) : "");
  const [invalida, setInvalida] = useState(false);
  const [aberto, setAberto] = useState(false);
  const caixa = useRef<HTMLDivElement>(null);
  const entrada = useRef<HTMLInputElement>(null);

  useEffect(() => {
    setTexto(valor ? formatarData(valor) : "");
    setInvalida(false);
  }, [valor]);

  function confirmar() {
    if (texto.trim() === "") return;
    const d = lerData(texto);
    setInvalida(d === null);
    if (d) {
      setTexto(formatarData(d));
      if (d !== valor) aoMudar(d);
    }
  }

  const mensagem = erro ?? (invalida ? "Data inválida. Use dd/mm/aaaa." : null);

  return (
    <div className={cn("flex flex-col gap-1.5", className)}>
      <label htmlFor={id} className={cn("text-sm font-medium text-texto-suave", ocultarRotulo && "sr-only")}>
        {rotulo}
      </label>
      <div
        ref={caixa}
        className={cn(
          "flex h-10 items-center rounded-xl bg-texto/6 pr-1 pl-3 ring-1 ring-transparent transition-colors focus-within:bg-texto/10 focus-within:ring-foco",
          mensagem && "ring-perigo",
        )}
      >
        <input
          ref={entrada}
          id={id}
          type="text"
          inputMode="numeric"
          autoComplete="off"
          placeholder="dd/mm/aaaa"
          data-autofocus={autoFoco || undefined}
          aria-invalid={!!mensagem || undefined}
          aria-describedby={mensagem ? `${id}-erro` : undefined}
          value={texto}
          onChange={(e) => {
            setTexto(mascarar(e.target.value));
            setInvalida(false);
          }}
          onBlur={confirmar}
          onKeyDown={(e) => {
            if (e.key === "Enter") confirmar();
            if (e.key === "ArrowDown" && e.altKey) {
              e.preventDefault();
              setAberto(true);
            }
          }}
          className="h-full min-w-0 flex-1 bg-transparent tabular-nums outline-none placeholder:text-texto-fraco"
        />
        <button
          type="button"
          aria-label={`Abrir calendário: ${rotulo}`}
          aria-haspopup="dialog"
          aria-expanded={aberto}
          onClick={() => setAberto((a) => !a)}
          className="grid size-8 place-items-center rounded-lg text-texto-fraco transition-colors hover:bg-texto/8 hover:text-texto"
        >
          <CalendarDays aria-hidden className="size-4.5" strokeWidth={1.75} />
        </button>
      </div>
      {atalhos.length > 0 && (
        <div className="flex flex-wrap gap-1.5">
          {atalhos.map((a) => (
            <button
              key={a.rotulo}
              type="button"
              onClick={() => aoMudar(a.data)}
              aria-pressed={a.data === valor}
              className={cn(
                "h-7 rounded-full px-2.5 text-xs font-medium transition-colors",
                a.data === valor ? "bg-primaria-fundo text-primaria" : "bg-texto/6 text-texto-suave hover:bg-texto/10 hover:text-texto",
              )}
            >
              {a.rotulo}
            </button>
          ))}
        </div>
      )}
      {mensagem && (
        <p id={`${id}-erro`} role="alert" className="text-sm text-perigo">
          {mensagem}
        </p>
      )}
      <Balao ancora={caixa} aberto={aberto} aoFechar={() => setAberto(false)} rotulo={`Calendário: ${rotulo}`} lado="abaixo-inicio">
        <Calendario
          valor={valor}
          aoEscolher={(d) => {
            aoMudar(d);
            setAberto(false);
            entrada.current?.focus();
          }}
        />
      </Balao>
    </div>
  );
}

/** Calendário mensal (padrão ARIA de grade de datas). */
export function Calendario({ valor, aoEscolher }: { valor: DataIso | null; aoEscolher: (d: DataIso) => void }) {
  const hj = hoje();
  const [foco, setFoco] = useState<DataIso>(valor ?? hj);
  const [modo, setModo] = useState<"dias" | "meses">("dias");
  const grade = useRef<HTMLDivElement>(null);
  const [ano, mes] = foco.split("-").map(Number) as [number, number];
  const inicioGrade = somarDias(`${foco.slice(0, 7)}-01`, -diaDaSemana(`${foco.slice(0, 7)}-01`));
  const dias = Array.from({ length: 42 }, (_, i) => somarDias(inicioGrade, i));
  const semanas = Array.from({ length: 6 }, (_, i) => dias.slice(i * 7, i * 7 + 7)).filter(
    (s, i) => i < 5 || s[0]!.slice(0, 7) === foco.slice(0, 7),
  );
  const moverFoco = useRef(false);

  useEffect(() => {
    if (!moverFoco.current) return;
    moverFoco.current = false;
    grade.current?.querySelector<HTMLElement>(`[data-dia="${foco}"]`)?.focus();
  }, [foco]);

  function teclas(e: KeyboardEvent) {
    const passos: Record<string, () => DataIso> = {
      ArrowLeft: () => somarDias(foco, -1),
      ArrowRight: () => somarDias(foco, 1),
      ArrowUp: () => somarDias(foco, -7),
      ArrowDown: () => somarDias(foco, 7),
      PageUp: () => somarMeses(foco, e.shiftKey ? -12 : -1),
      PageDown: () => somarMeses(foco, e.shiftKey ? 12 : 1),
      Home: () => somarDias(foco, -diaDaSemana(foco)),
      End: () => somarDias(foco, 6 - diaDaSemana(foco)),
    };
    const passo = passos[e.key];
    if (passo) {
      e.preventDefault();
      moverFoco.current = true;
      setFoco(passo());
    } else if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      aoEscolher(foco);
    }
  }

  return (
    <div className="flex w-72 max-w-full flex-col gap-2 max-md:w-full">
      <div className="flex items-center gap-1">
        <button
          type="button"
          onClick={() => setModo((m) => (m === "dias" ? "meses" : "dias"))}
          aria-label={modo === "dias" ? `${nomeDoMes(ano, mes)}: escolher mês e ano` : "Voltar aos dias"}
          className="flex-1 rounded-lg px-2 py-1 text-left font-semibold transition-colors first-letter:uppercase hover:bg-texto/6"
        >
          {modo === "dias" ? nomeDoMes(ano, mes) : ano}
        </button>
        <button
          type="button"
          aria-label={modo === "dias" ? "Mês anterior" : "Ano anterior"}
          onClick={() => setFoco(somarMeses(foco, modo === "dias" ? -1 : -12))}
          className="grid size-8 place-items-center rounded-lg text-texto-suave hover:bg-texto/8 hover:text-texto"
        >
          <ChevronLeft aria-hidden className="size-4" />
        </button>
        <button
          type="button"
          aria-label={modo === "dias" ? "Próximo mês" : "Próximo ano"}
          onClick={() => setFoco(somarMeses(foco, modo === "dias" ? 1 : 12))}
          className="grid size-8 place-items-center rounded-lg text-texto-suave hover:bg-texto/8 hover:text-texto"
        >
          <ChevronRight aria-hidden className="size-4" />
        </button>
      </div>

      {modo === "meses" ? (
        <div className="anima-painel grid grid-cols-3 gap-1">
          {MESES_CURTOS.map((m, i) => (
            <button
              key={m}
              type="button"
              onClick={() => {
                setFoco(`${ano}-${String(i + 1).padStart(2, "0")}-01`);
                setModo("dias");
              }}
              className={cn(
                "h-10 rounded-lg text-sm capitalize transition-colors",
                i + 1 === mes ? "bg-primaria text-sobre-primaria" : "hover:bg-texto/8",
              )}
            >
              {m}
            </button>
          ))}
        </div>
      ) : (
        <div ref={grade} role="grid" aria-label={nomeDoMes(ano, mes)} onKeyDown={teclas} className="flex flex-col gap-0.5">
          <div role="row" className="grid grid-cols-7">
            {SEMANA.map((s, i) => (
              <span key={SEMANA_LONGA[i]} role="columnheader" aria-label={SEMANA_LONGA[i]} className="py-1 text-center text-xs text-texto-fraco">
                {s}
              </span>
            ))}
          </div>
          {semanas.map((semana) => (
            <div key={semana[0]} role="row" className="grid grid-cols-7">
              {semana.map((d) => {
                const fora = d.slice(0, 7) !== foco.slice(0, 7);
                const escolhido = d === valor;
                return (
                  <button
                    key={d}
                    type="button"
                    role="gridcell"
                    data-dia={d}
                    tabIndex={d === foco ? 0 : -1}
                    data-autofocus={d === foco || undefined}
                    aria-selected={escolhido}
                    aria-label={formatarData(d)}
                    aria-current={d === hj ? "date" : undefined}
                    onClick={() => aoEscolher(d)}
                    className={cn(
                      "mx-auto grid size-9 place-items-center rounded-full text-sm tabular-nums transition-all duration-150 ease-mola outline-none",
                      "focus-visible:ring-2 focus-visible:ring-foco",
                      escolhido
                        ? "bg-primaria font-semibold text-sobre-primaria"
                        : d === hj
                          ? "font-semibold text-primaria hover:bg-texto/8"
                          : fora
                            ? "text-texto-fraco hover:bg-texto/6"
                            : "hover:bg-texto/8 active:scale-90",
                    )}
                  >
                    {Number(d.slice(8))}
                  </button>
                );
              })}
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
