// Leitura do vínculo, comum à ficha e ao painel da lista.
import { type Cargo, type Equipe, type Escala, type PessoaPerfil, ROTULO_ESCALA, ROTULO_TURNO, type Vinculo } from "@/api/pessoas";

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
