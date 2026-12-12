// Quadro (F1, fatia 4a; D35): o modelo que as duas visões (colunas e organograma) desenham, montado a partir de
// `GET /quadro?em=&agrupar=`. Por departamento (padrão): uma coluna por departamento, vazias incluídas, e "Sem
// departamento". Por plantão: uma coluna por plantão 12x36, com a líder, e "Sem plantão".
import type { Turno } from "@/api/pessoas";
import type { Agrupamento, MembroQuadro, QuadroVista } from "@/api/quadro";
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
  departamentoId: string | null;
  /** Plantão onde o cartão está (só no quadro por plantão). */
  equipeId: string | null;
  /** Escala 12x36: pode trocar plantão. */
  doze: boolean;
  lider: boolean;
  /** Versões das séries lidas, mandadas no movimento (se alguém mexeu antes, o servidor responde 409). */
  versaoEscala: string;
  versaoDepartamento: string;
};

export type ColunaQuadro = {
  agrupar: Agrupamento;
  /** Plantão ou departamento; `null` = "Sem plantão" / "Sem departamento". */
  id: string | null;
  codigo: string;
  nome: string | null;
  turno: Turno | null;
  horario: string | null;
  /** Só no quadro por departamento. */
  responsavel: string | null;
  /** Departamento desativado aparece só enquanto tiver gente; não recebe ninguém. */
  ativo: boolean;
  versaoLideres: string | null;
  lider: CartaoQuadro | null;
  membros: CartaoQuadro[];
};

/** Matizes bem separados (ângulo áureo), na ordem alfabética dos departamentos: a mesma cor em todas as visões. */
export function matizesDeDepartamento(nomes: string[]): Map<string, number> {
  const unicos = [...new Set(nomes)].sort((a, b) => a.localeCompare(b, "pt-BR"));
  return new Map(unicos.map((d, i) => [d, Math.round((200 + i * 137.508) % 360)]));
}

const membrosDe = (q: QuadroVista) => [...q.equipes.flatMap((e) => e.membros), ...q.sem_equipe, ...q.departamentos.flatMap((d) => d.membros), ...q.sem_departamento];

/** Uma coluna por plantão ou departamento (mesmo vazio), na ordem do servidor, e a de quem está sem, no fim. */
export function montarQuadro(q: QuadroVista): ColunaQuadro[] {
  const agrupar = q.agrupar;
  const matizes = matizesDeDepartamento(membrosDe(q).flatMap((m) => (m.departamento ? [m.departamento] : [])));
  const cartao = (m: MembroQuadro, equipeId: string | null): CartaoQuadro => ({
    pessoaId: m.pessoa_id,
    vinculoId: m.vinculo_id,
    nome: m.nome,
    apelido: m.apelido ?? null,
    matricula: m.matricula ?? null,
    cargo: m.cargo ?? null,
    departamento: m.departamento ? { nome: m.departamento, matiz: matizes.get(m.departamento) ?? 184 } : null,
    departamentoId: m.departamento_id ?? null,
    equipeId,
    doze: m.tipo_escala === "plantao_12x36",
    lider: m.lider,
    versaoEscala: m.versao_escala,
    versaoDepartamento: m.versao_departamento,
  });
  const base = { agrupar, nome: null, turno: null, horario: null, responsavel: null, ativo: true, versaoLideres: null, lider: null };
  if (agrupar === "departamento") {
    return [
      ...q.departamentos.map((d) => ({
        ...base,
        id: d.departamento_id,
        codigo: d.nome,
        responsavel: d.responsavel_nome ?? null,
        ativo: d.ativo,
        membros: d.membros.map((m) => cartao(m, null)),
      })),
      { ...base, id: null, codigo: "Sem departamento", membros: q.sem_departamento.map((m) => cartao(m, null)) },
    ];
  }
  const colunas: ColunaQuadro[] = q.equipes.map((e) => {
    const membros = e.membros.map((m) => cartao(m, e.equipe_id));
    const lider = membros.find((c) => c.lider) ?? null;
    return {
      ...base,
      id: e.equipe_id,
      codigo: e.codigo,
      nome: e.nome ?? null,
      turno: e.turno,
      horario: `${e.hora_inicio}–${e.hora_fim}`,
      versaoLideres: e.versao_lideres,
      lider,
      membros: membros.filter((c) => c !== lider),
    };
  });
  colunas.push({ ...base, id: null, codigo: "Sem plantão", membros: q.sem_equipe.map((m) => cartao(m, null)) });
  return colunas;
}

/** A coluna onde o cartão está, conforme o agrupamento. */
export const colunaDoCartao = (c: CartaoQuadro, agrupar: Agrupamento) => (agrupar === "departamento" ? c.departamentoId : c.equipeId);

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

/** O que soltar um cartão quer dizer: trocar de plantão, tornar líder do plantão onde caiu, ou trocar de departamento. */
export type Movimento = { tipo: "equipe" | "lider" | "departamento"; cartao: CartaoQuadro; destino: ColunaQuadro };

export function movimentoValido(m: Movimento): boolean {
  if (m.tipo === "departamento") return m.destino.ativo && m.cartao.departamentoId !== m.destino.id;
  if (m.destino.id === null) return false; // "Sem plantão" não é destino: a escala de expediente é pela ficha.
  if (m.tipo === "equipe") return m.cartao.equipeId !== m.destino.id;
  return !m.cartao.lider || m.cartao.equipeId !== m.destino.id;
}

/** Versões atuais num quadro devolvido pelo servidor (para encadear dois movimentos ou desfazer). */
export function versaoEscalaEm(q: QuadroVista, vinculoId: string): string | null {
  return membrosDe(q).find((x) => x.vinculo_id === vinculoId)?.versao_escala ?? null;
}
export function versaoDepartamentoEm(q: QuadroVista, vinculoId: string): string | null {
  return membrosDe(q).find((x) => x.vinculo_id === vinculoId)?.versao_departamento ?? null;
}
export const versaoLideresEm = (q: QuadroVista, equipeId: string) => q.equipes.find((e) => e.equipe_id === equipeId)?.versao_lideres ?? null;
