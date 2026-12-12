// Quadro de equipes (F1, fatia 4a): o modelo que as duas visões (colunas e organograma) desenham, montado a partir de
// `GET /quadro?em=` (equipes ativas com membros, equipes vazias e "sem equipe").
import type { Turno } from "@/api/pessoas";
import type { MembroQuadro, QuadroVista } from "@/api/quadro";
import { normalizarBusca } from "@/componentes/ui/seletor";

export type CartaoQuadro = {
  pessoaId: string;
  vinculoId: string;
  nome: string;
  apelido: string | null;
  matricula: number | null;
  cargo: string | null;
  /** `matiz`: cor da etiqueta, distinta entre os departamentos do quadro. */
  departamento: { nome: string; matiz: number } | null;
  equipeId: string | null;
  lider: boolean;
  /** Versão da série de escala lida, mandada no movimento (se alguém mexeu antes, o servidor responde 409). */
  versaoEscala: string;
};

export type ColunaQuadro = {
  /** `null` = "Sem equipe" (expediente, jornada ou sem escala). */
  equipeId: string | null;
  codigo: string;
  nome: string | null;
  turno: Turno | null;
  horario: string | null;
  versaoLideres: string | null;
  lider: CartaoQuadro | null;
  membros: CartaoQuadro[];
};

/** Matizes bem separados (ângulo áureo), na ordem alfabética dos departamentos: a mesma cor em todas as visões. */
export function matizesDeDepartamento(nomes: string[]): Map<string, number> {
  const unicos = [...new Set(nomes)].sort((a, b) => a.localeCompare(b, "pt-BR"));
  return new Map(unicos.map((d, i) => [d, Math.round((200 + i * 137.508) % 360)]));
}

/** Uma coluna por equipe ativa (mesmo vazia), na ordem do servidor, e "Sem equipe" no fim. */
export function montarQuadro(q: QuadroVista): ColunaQuadro[] {
  const todos = [...q.equipes.flatMap((e) => e.membros), ...q.sem_equipe];
  const matizes = matizesDeDepartamento(todos.flatMap((m) => (m.departamento ? [m.departamento] : [])));
  const cartao = (m: MembroQuadro, equipeId: string | null): CartaoQuadro => ({
    pessoaId: m.pessoa_id,
    vinculoId: m.vinculo_id,
    nome: m.nome,
    apelido: m.apelido ?? null,
    matricula: m.matricula ?? null,
    cargo: m.cargo ?? null,
    departamento: m.departamento ? { nome: m.departamento, matiz: matizes.get(m.departamento) ?? 184 } : null,
    equipeId,
    lider: m.lider,
    versaoEscala: m.versao_escala,
  });
  const colunas: ColunaQuadro[] = q.equipes.map((e) => {
    const membros = e.membros.map((m) => cartao(m, e.equipe_id));
    const lider = membros.find((c) => c.lider) ?? null;
    return {
      equipeId: e.equipe_id,
      codigo: e.codigo,
      nome: e.nome ?? null,
      turno: e.turno,
      horario: `${e.hora_inicio}–${e.hora_fim}`,
      versaoLideres: e.versao_lideres,
      lider,
      membros: membros.filter((c) => c !== lider),
    };
  });
  colunas.push({
    equipeId: null,
    codigo: "Sem plantão",
    nome: null,
    turno: null,
    horario: null,
    versaoLideres: null,
    lider: null,
    membros: q.sem_equipe.map((m) => cartao(m, null)),
  });
  return colunas;
}

export type FiltrosQuadro = { busca?: string; departamento?: string; cargo?: string };

/** Filtra os cartões (a coluna fica, para ainda servir de destino ao arrastar). */
export function filtrarQuadro(colunas: ColunaQuadro[], f: FiltrosQuadro): ColunaQuadro[] {
  const t = normalizarBusca(f.busca?.trim() ?? "");
  const passa = (c: CartaoQuadro) =>
    (!t || normalizarBusca(`${c.nome} ${c.apelido ?? ""} #${c.matricula ?? ""}`).includes(t)) &&
    (!f.departamento || c.departamento?.nome === f.departamento) &&
    (!f.cargo || c.cargo === f.cargo);
  return colunas.map((c) => ({ ...c, lider: c.lider && passa(c.lider) ? c.lider : null, membros: c.membros.filter(passa) }));
}

/** Opções dos filtros, tiradas de quem está no quadro. */
export function opcoesDoQuadro(colunas: ColunaQuadro[]) {
  const cartoes = colunas.flatMap((c) => (c.lider ? [c.lider, ...c.membros] : c.membros));
  const unicos = (xs: (string | null | undefined)[]) =>
    [...new Set(xs.filter((x): x is string => !!x))].sort((a, b) => a.localeCompare(b, "pt-BR"));
  return { departamentos: unicos(cartoes.map((c) => c.departamento?.nome)), cargos: unicos(cartoes.map((c) => c.cargo)) };
}

/** O que soltar um cartão quer dizer: trocar de equipe ou tornar líder da equipe onde caiu. */
export type Movimento = { tipo: "equipe" | "lider"; cartao: CartaoQuadro; destino: ColunaQuadro };

export function movimentoValido(m: Movimento): boolean {
  if (m.destino.equipeId === null) return false; // "Sem equipe" não é destino: a escala de expediente é pela ficha.
  if (m.tipo === "equipe") return m.cartao.equipeId !== m.destino.equipeId;
  return !m.cartao.lider || m.cartao.equipeId !== m.destino.equipeId;
}

/** Versões atuais num quadro devolvido pelo servidor (para encadear dois movimentos ou desfazer). */
export function versaoEscalaEm(q: QuadroVista, vinculoId: string): string | null {
  return [...q.equipes.flatMap((e) => e.membros), ...q.sem_equipe].find((x) => x.vinculo_id === vinculoId)?.versao_escala ?? null;
}
export const versaoLideresEm = (q: QuadroVista, equipeId: string) => q.equipes.find((e) => e.equipe_id === equipeId)?.versao_lideres ?? null;
