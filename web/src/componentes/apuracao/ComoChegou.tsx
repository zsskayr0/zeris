// "Como chegou a este valor" (F3, fatia 2): a conta do item da apuração, linha a linha, e de onde veio cada número
// (escala, ocorrências do mês anterior com link, lançamentos, parâmetros com "desde"). Tudo vem da memória gravada pelo
// servidor; a tela não refaz conta. Um componente só: Benefícios do mês hoje, o fechamento depois.
import { Link } from "@tanstack/react-router";
import { CircleAlert, Hand, Info, TriangleAlert } from "lucide-react";
import { type ReactNode, useRef, useState } from "react";
import { type BaseMemoria, type ItemApuracao, ROTULO_RUBRICA } from "@/api/apuracao";
import { origemDoValor } from "@/api/fechamento";
import { ROTULO_MEIO, rotuloNatureza, type Meio, type Natureza } from "@/api/pagamentos";
import type { ConcessaoAplicada } from "@/api/concessoes";
import { ROTULO_ESCALA } from "@/api/pessoas";
import { BlocoAjustado, DialogoRevogar, SeloAjustado } from "@/componentes/concessoes/Concessoes";
import { Balao } from "@/componentes/ui/balao";
import { formatarData } from "@/lib/datas";
import { cn } from "@/lib/utils";
import { ddmm, formatarPercentual, rotuloCompetencia } from "@/telas/ocorrencias/entrada";
import { Valor } from "@/telas/pagamentos/pecas";

const ROTULO_REGRA_BASE: Record<string, string> = { dias_uteis_5x2: "dias úteis", base_12x36_escala: "dias da escala" };
/** A conta do servidor cita a regra pelo código; na tela, pelo nome. */
const legivel = (conta: string) => conta.replace(/dias_uteis_5x2|base_12x36_escala/g, (c) => ROTULO_REGRA_BASE[c] ?? c);
const rotuloEscala = (e: string) => (ROTULO_ESCALA as Record<string, string>)[e] ?? e;
const valorParametro = (chave: string, v: number) => (chave.endsWith("_percentual") ? formatarPercentual(v) : <Valor centavos={v} />);
const periodo = (inicio: string, fim: string) => (inicio === fim ? ddmm(inicio) : `${ddmm(inicio)} a ${ddmm(fim)}`);

/** O valor que vale (final), "Pendente" sem valor, e as marcas de ajuste e de base que mudou. */
export function ValorDoItem({ item, className }: { item: ItemApuracao; className?: string }) {
  return (
    <span className={cn("inline-flex items-center gap-1.5", className)}>
      {item.valor_final == null ? (
        <span className="font-medium text-aviso">Pendente</span>
      ) : (
        <Valor centavos={item.valor_final} className={item.valor_final < 0 ? "font-bold" : undefined} />
      )}
      {(item.ajustado || origemDoValor(item) === "ajustado") && <SeloAjustado />}
      {origemDoValor(item) === "manual" && <Hand aria-label="manual" className="size-3.5 shrink-0 text-texto-suave" />}
      {item.base_mudou && <TriangleAlert aria-label={item.manual_convertido ? "revisar" : "base mudou"} className="size-3.5 shrink-0 text-aviso" />}
    </span>
  );
}

/**
 * Botão com o valor do item; abre o "Como chegou" num balão. `acao` (ex.: "Ajustar") aparece no rodapé do balão e o
 * fecha antes de agir.
 */
export function BotaoComoChegou({
  item,
  nome,
  pessoaId,
  acao,
  podeRevogar = false,
  gatilho,
  className,
}: {
  item: ItemApuracao;
  nome: string;
  pessoaId: string;
  acao?: { rotulo: string; aoClicar: () => void } | undefined;
  podeRevogar?: boolean;
  /** O que se toca para abrir, quando não é o valor do item. */
  gatilho?: ReactNode;
  className?: string;
}) {
  const [revogando, setRevogando] = useState<ConcessaoAplicada | null>(null);
  const ancora = useRef<HTMLButtonElement>(null);
  const [aberto, setAberto] = useState(false);
  const titulo = `${ROTULO_RUBRICA[item.rubrica]} de ${nome}`;
  return (
    <>
      <button
        ref={ancora}
        type="button"
        aria-label={titulo}
        aria-expanded={aberto}
        onClick={() => setAberto((a) => !a)}
        className={cn("-mx-1.5 -my-0.5 rounded-lg px-1.5 py-0.5 text-left transition-colors hover:bg-texto/8", className)}
      >
        {gatilho ?? <ValorDoItem item={item} />}
      </button>
      <Balao ancora={ancora} aberto={aberto} aoFechar={() => setAberto(false)} rotulo={`Como chegou: ${titulo}`} lado="abaixo-fim" className="md:w-md">
        <ComoChegou
          item={item}
          titulo={titulo}
          pessoaId={pessoaId}
          aoRevogar={
            podeRevogar
              ? (c) => {
                  setAberto(false);
                  setRevogando(c);
                }
              : undefined
          }
        />
        {acao && (
          <div className="mt-3 flex justify-end border-t border-borda pt-3">
            <button
              type="button"
              onClick={() => {
                setAberto(false);
                acao.aoClicar();
              }}
              className="h-8 rounded-full px-3 text-sm font-semibold text-primaria transition-colors hover:bg-primaria/12"
            >
              {acao.rotulo}
            </button>
          </div>
        )}
      </Balao>
      <DialogoRevogar alvo={revogando} aoFechar={() => setRevogando(null)} />
    </>
  );
}

export function ComoChegou({
  item,
  titulo,
  pessoaId,
  aoRevogar,
}: {
  item: ItemApuracao;
  titulo: string;
  pessoaId: string;
  aoRevogar?: ((c: ConcessaoAplicada) => void) | undefined;
}) {
  const m = item.memoria;
  const semConcessoes = m.sem_concessoes ?? item.valor_calculado;
  const linhas = m.linhas.filter((l) => l.rotulo !== "Resultado");
  const resultado = m.linhas.find((l) => l.rotulo === "Resultado");
  return (
    <div className="flex flex-col gap-4 text-sm">
      <div>
        <p className="font-display text-base font-semibold">{titulo}</p>
        <p className="text-texto-fraco">{rotuloCompetencia(item.competencia)}</p>
      </div>

      {item.pendencias.length > 0 && (
        <ul className="flex flex-col gap-1">
          {item.pendencias.map((p) => (
            <li key={p} className="flex items-start gap-2 text-aviso">
              <CircleAlert aria-hidden className="mt-0.5 size-4 shrink-0" />
              {p}
            </li>
          ))}
        </ul>
      )}

      {(item.ajustado || m.concessoes.length > 0) && (
        <BlocoAjustado
          calculado={semConcessoes == null ? "—" : <Valor centavos={semConcessoes} />}
          concedido={item.valor_final == null ? "—" : <Valor centavos={item.valor_final} />}
          concessoes={m.concessoes}
          aoRevogar={aoRevogar}
        />
      )}

      {(linhas.length > 0 || resultado || item.ajuste) && (
        <dl aria-label="Conta" className="flex flex-col divide-y divide-borda">
          {linhas.map((l) => (
            <Linha key={l.rotulo} rotulo={l.rotulo} conta={legivel(l.conta)} valor={<Valor centavos={l.valor_centavos} />} />
          ))}
          {resultado && (
            <Linha rotulo={resultado.valor_centavos === semConcessoes || !m.concessoes.length ? "Calculado" : "Com os dias concedidos"} conta={legivel(resultado.conta)} valor={<Valor centavos={resultado.valor_centavos} />} forte={!item.ajuste} />
          )}
          {item.ajuste && item.ajuste.valor_concedido == null && (
            <>
              <Linha
                rotulo={item.valor_calculado == null ? "Valor manual" : "Ajuste"}
                conta={`${item.ajuste.motivo} · ${item.ajuste.autor ? `${item.ajuste.autor}, ` : ""}${formatarData(item.ajuste.em.slice(0, 10))}`}
                valor={<Valor centavos={item.ajuste.valor_centavos} />}
              />
              {item.valor_final != null && <Linha rotulo="Final" valor={<Valor centavos={item.valor_final} />} forte />}
            </>
          )}
        </dl>
      )}
      {item.base_mudou && (
        <p className="flex items-start gap-2 text-aviso">
          <TriangleAlert aria-hidden className="mt-0.5 size-4 shrink-0" />
          {item.manual_convertido ? "O valor digitado à mão passou a ter cálculo: revise o ajuste." : "O calculado mudou depois do ajuste."}
        </p>
      )}

      {m.base && <Base titulo={`Base de ${rotuloCompetencia(m.base.competencia)}`} b={m.base} />}

      {m.ocorrencias.length > 0 && (
        <Secao titulo={m.base_anterior ? `Ocorrências de ${rotuloCompetencia(m.base_anterior.competencia)}` : "Ocorrências"}>
          {m.ocorrencias.map((o) => (
            <li key={o.id} className="flex items-baseline justify-between gap-3">
              <Link
                to="/pessoas/$id"
                params={{ id: pessoaId }}
                search={{ aba: "ocorrencias", competencia: o.mes }}
                className="font-medium text-primaria hover:underline"
              >
                {o.tipo} · {periodo(o.inicio, o.fim)}
              </Link>
              <span className={cn("shrink-0 tabular-nums", o.efeito === "ignorada" && "text-texto-fraco")}>
                {/* A falta parcial vai para a folha, mas não desconta VA/VT (D39). */}
                {o.efeito === "soma" ? `+${o.dias}` : o.efeito === "desconta" ? `−${o.dias}` : /falta parcial/i.test(o.tipo) ? "não desconta" : "sem efeito"}
                {o.efeito !== "ignorada" && (o.dias === 1 ? " dia" : " dias")}
              </span>
            </li>
          ))}
        </Secao>
      )}

      {m.lancamentos.length > 0 && (
        <Secao titulo="Lançamentos">
          {m.lancamentos.map((l) => (
            <li key={l.id} className="flex items-baseline justify-between gap-3">
              <span>
                {rotuloNatureza(l.natureza as Natureza)} · {ROTULO_MEIO[l.meio as Meio] ?? l.meio} · {formatarData(l.data)}
              </span>
              <Valor centavos={l.valor_centavos} />
            </li>
          ))}
        </Secao>
      )}

      {(m.parametros.length > 0 || m.salario) && (
        <Secao titulo="Valores">
          {m.parametros.map((p) => (
            <li key={p.parametro_id} className="flex items-baseline justify-between gap-3">
              <span>
                {p.rotulo} <span className="text-texto-fraco">desde {formatarData(p.desde)}</span>
              </span>
              <span className="tabular-nums">{valorParametro(p.chave, p.valor)}</span>
            </li>
          ))}
          {m.salario && (
            <li className="flex items-baseline justify-between gap-3">
              <span>
                Salário <span className="text-texto-fraco">{m.salario.origem === "cargo" ? (m.salario.cargo ?? "do cargo") : "individual"}</span>
              </span>
              <Valor centavos={m.salario.valor_centavos} />
            </li>
          )}
        </Secao>
      )}

      {m.avisos.length > 0 && (
        <ul className="flex flex-col gap-1 text-texto-suave">
          {m.avisos.map((a) => (
            <li key={a} className="flex items-start gap-2">
              <Info aria-hidden className="mt-0.5 size-4 shrink-0" />
              {a}
            </li>
          ))}
        </ul>
      )}
      <p className="font-mono text-xs text-texto-fraco">
        {item.regra} · referência {formatarData(m.referencia)}
      </p>
    </div>
  );
}

function Linha({ rotulo, conta, valor, forte }: { rotulo: string; conta?: string; valor: ReactNode; forte?: boolean }) {
  return (
    <div className={cn("flex items-baseline justify-between gap-3 py-1.5", forte && "font-semibold")}>
      <dt className="min-w-0">
        {rotulo}
        {conta && <span className="block text-xs font-normal text-texto-suave">{conta}</span>}
      </dt>
      <dd className="shrink-0 tabular-nums">{valor}</dd>
    </div>
  );
}

function Secao({ titulo, children }: { titulo: string; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-1.5">
      <h3 className="text-xs font-semibold tracking-wide text-texto-fraco uppercase">{titulo}</h3>
      <ul className="flex flex-col gap-1">{children}</ul>
    </section>
  );
}

function Base({ titulo, b }: { titulo: string; b: BaseMemoria }) {
  const partes = [
    `${b.dias} ${b.regra_rotulo ?? ROTULO_REGRA_BASE[b.regra] ?? b.regra}`,
    rotuloEscala(b.escala),
    b.equipe ? `equipe ${b.equipe}` : null,
    b.ancora ? `âncora ${formatarData(b.ancora)}${b.ancora_desde ? ` (desde ${formatarData(b.ancora_desde)})` : ""}` : null,
  ].filter(Boolean);
  return (
    <Secao titulo={titulo}>
      <li>{partes.join(" · ")}</li>
      {b.feriados.length > 0 && (
        <li className="text-texto-suave">Feriados: {b.feriados.map((f) => `${ddmm(f.data)} ${f.nome}`).join(", ")}</li>
      )}
    </Secao>
  );
}
