// Leitura do vínculo, comum à ficha e ao painel da lista.
import { type Cargo, type Equipe, type Escala, type PessoaPerfil, ROTULO_ESCALA, ROTULO_TURNO, type Vinculo } from "@/api/pessoas";
import { formatarDataCurta, somarDias } from "@/lib/datas";

/** `inicio` nulo: desde a admissão, ainda não informada (D47). */
type LinhaVigencia = { inicio?: string | null; fim?: string | null };
export const vigenteEm = <L extends LinhaVigencia>(lista: L[], d: string) => lista.find((x) => (x.inicio == null || x.inicio <= d) && (x.fim == null || d < x.fim));
export const futuras = <L extends LinhaVigencia>(lista: L[], d: string) => lista.filter((x): x is L & { inicio: string } => x.inicio != null && x.inicio > d);

/** Sem data de encerramento e sem "encerramento desconhecido". */
export const emAberto = (v: Vinculo) => v.encerramento == null && !v.encerramento_desconhecido;

/** O vínculo que importa hoje: o aberto; senão, o mais recente (o servidor manda do mais recente ao mais antigo). */
export function vinculoAtual(p: PessoaPerfil): Vinculo | undefined {
  return p.vinculos.find(emAberto) ?? p.vinculos[0];
}

/** "PL2D · Plantão 12x36", "Expediente 5x2 · diurno" (trilhas e agendamentos). */
export function textoEscala(e: Escala): string {
  if (e.equipe) return `${e.equipe.codigo} · ${ROTULO_ESCALA[e.tipo]}`;
  return e.turno ? `${ROTULO_ESCALA[e.tipo]} · ${ROTULO_TURNO[e.turno]}` : ROTULO_ESCALA[e.tipo];
}

/** "07:00" → "07"; "07:30" fica. */
const horaCurta = (h: string) => (h.endsWith(":00") ? h.slice(0, 2) : h);

/** Linha "Escala" da ficha: "Plantão PLD1 · 07–19" ou "Expediente · Segunda a Sexta 08–17" (dias e horário do cargo). */
export function linhaEscala(e: Escala, equipes: Equipe[] | undefined, cargo: Cargo | undefined): string {
  if (e.equipe) {
    const q = equipes?.find((x) => x.id === e.equipe!.id);
    return q ? `Plantão ${e.equipe.codigo} · ${horaCurta(q.hora_inicio)}–${horaCurta(q.hora_fim)}` : `Plantão ${e.equipe.codigo}`;
  }
  if (e.tipo === "expediente_5x2") {
    const pc = cargo?.padroes;
    const horas = pc?.hora_inicio && pc.hora_fim ? `${horaCurta(pc.hora_inicio)}–${horaCurta(pc.hora_fim)}` : null;
    const partes = [pc?.dias_trabalho, horas].filter(Boolean).join(" ");
    return partes ? `Expediente · ${partes}` : "Expediente";
  }
  return textoEscala(e);
}

/**
 * O último dia que a admissão pode ter sem atravessar uma linha que já tem data de fim (ou o encerramento), ou `null`
 * se nada a limita. As primeiras linhas de cada série são as que começam na admissão atual.
 */
export function limiteDaAdmissao(v: Vinculo): string | null {
  const primeiras = [v.cargo, v.escala, v.departamento, v.salario_excecao, v.elegibilidade, v.adicionais]
    .flatMap((serie): LinhaVigencia[] => serie)
    .filter((x) => (x.inicio ?? null) === (v.inicio ?? null) && x.fim != null)
    .map((x) => somarDias(x.fim!, -1));
  return [...primeiras, ...(v.encerramento ? [v.encerramento] : [])].sort()[0] ?? null;
}

/**
 * O período por extenso curto. Sem início, ele começa na admissão que ainda falta informar (D47): não é uma pendência
 * à parte. `ultimo` é o último dia (inclusive).
 */
export function textoPeriodo(inicio: string | null | undefined, ultimo: string | null | undefined): string {
  if (!inicio) return ultimo ? `desde a admissão até ${formatarDataCurta(ultimo)}` : "desde a admissão";
  return `${formatarDataCurta(inicio)} – ${ultimo ? formatarDataCurta(ultimo) : "hoje"}`;
}
