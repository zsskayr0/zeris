// Cargo completo (F1, fatia 4a): identificação, jornada e salário, como na planilha da casa. Rótulos, resumos para a
// tabela, ordenação e validação do formulário, sobre `padroes` do contrato (`PadroesCargo`). Os padrões são só
// registro: nada é calculado com eles; o vínculo novo herda o vínculo padrão (pela tela) e o regime (pelo servidor).
import type { Esquemas } from "@/api/cliente";
import type { Cargo, TipoEscala, TipoVinculo } from "@/api/pessoas";

export type PadroesCargo = Esquemas["PadroesCargo"];
export type UnidadeCarga = Esquemas["UnidadeCarga"];

export const ROTULO_REGIME: Record<TipoEscala, string> = {
  expediente_5x2: "Expediente fixo",
  jornada_programada: "Jornada programada",
  plantao_12x36: "12x36",
};

/** Atalhos para os dias de trabalho (o campo é texto livre, como na planilha). */
export const SUGESTOES_DIAS = ["Segunda a Sexta", "Segunda a Sábado", "Dias alternados", "Todos os dias"] as const;

// ── Leitura para a tabela ────────────────────────────────────────────────────────────────────────────────────────

/** "44 h/semana", "7 h 20 min/semana", "220 h/mês". */
export function resumoCarga(c: PadroesCargo["carga_horaria"]): string {
  if (!c) return "";
  const h = Math.floor(c.minutos / 60);
  const m = c.minutos % 60;
  const qtd = m === 0 ? `${h} h` : h === 0 ? `${m} min` : `${h} h ${m} min`;
  return `${qtd}/${c.unidade === "mensal" ? "mês" : "semana"}`;
}

export const resumoHorario = (p: PadroesCargo) => (p.hora_inicio && p.hora_fim ? `${p.hora_inicio}–${p.hora_fim}` : "");

// ── Formulário ───────────────────────────────────────────────────────────────────────────────────────────────────

export const HORA = /^([01]\d|2[0-3]):[0-5]\d$/;

export type FormCargo = {
  nome: string;
  codigo: string;
  cbo: string;
  vinculoPadrao: TipoVinculo | null;
  /** Id do departamento herdado pelo vínculo novo sem departamento (D35); "" = nenhum. */
  departamentoPadrao: string;
  /** D36: o extra interno de quem tem o cargo sai no contracheque, com valor pela regra. */
  extraEmHolerite: boolean;
  regime: TipoEscala | null;
  dias: string;
  horaInicio: string;
  horaFim: string;
  carga: string;
  unidade: UnidadeCarga;
  observacao: string;
};

export type ErrosCargo = Partial<Record<"nome" | "codigo" | "cbo" | "horaInicio" | "horaFim" | "carga", string>>;

/** "44" ou "44:00" → "44"; "7:20" fica; minutos → texto do campo. */
export function textoDeMinutos(min: number): string {
  const h = Math.floor(min / 60);
  const m = min % 60;
  return m === 0 ? String(h) : `${h}:${String(m).padStart(2, "0")}`;
}

/** Lê horas "44", "7:20", "7,5" ou "7.5" em minutos; inválido ou fora de 1 min a 31 dias = `null`. */
export function lerCarga(t: string): number | null {
  const s = t.trim();
  let min: number;
  const hm = /^(\d{1,3}):([0-5]\d)$/.exec(s);
  if (hm) min = Number(hm[1]) * 60 + Number(hm[2]);
  else if (/^\d{1,3}([.,]\d{1,2})?$/.test(s)) min = Math.round(Number(s.replace(",", ".")) * 60);
  else return null;
  return min >= 1 && min <= 44_640 ? min : null;
}

/** Hora digitada "730", "7:30" ou "07:30" → "07:30"; deixa como está se não der para ler. */
export function normalizarHora(t: string): string {
  const m = /^(\d{1,2}):?(\d{2})$/.exec(t.trim());
  return m ? `${m[1]!.padStart(2, "0")}:${m[2]}` : t.trim();
}

export function formDoCargo(c: Cargo | null): FormCargo {
  const p = c?.padroes;
  return {
    nome: c?.nome ?? "",
    codigo: p?.codigo ?? "",
    cbo: c?.cbo ?? "",
    vinculoPadrao: c ? (p?.vinculo_padrao ?? null) : "clt",
    departamentoPadrao: p?.departamento_padrao_id ?? "",
    extraEmHolerite: p?.extra_em_holerite ?? false,
    regime: c ? (p?.regime ?? null) : "expediente_5x2",
    dias: p?.dias_trabalho ?? (c ? "" : "Segunda a Sexta"),
    horaInicio: p?.hora_inicio ?? "",
    horaFim: p?.hora_fim ?? "",
    carga: p?.carga_horaria ? textoDeMinutos(p.carga_horaria.minutos) : "",
    unidade: p?.carga_horaria?.unidade ?? "semanal",
    observacao: p?.observacao ?? "",
  };
}

export function validarCargo(f: FormCargo): ErrosCargo {
  const e: ErrosCargo = {};
  if (!f.nome.trim()) e.nome = "Informe o nome do cargo.";
  if (f.codigo.trim().length > 10) e.codigo = "No máximo 10 caracteres.";
  if (f.cbo.trim() && !/^\d{4}-?\d{2}$/.test(f.cbo.trim())) e.cbo = "O CBO tem 6 dígitos (ex.: 5162-10).";
  const ini = normalizarHora(f.horaInicio);
  const fim = normalizarHora(f.horaFim);
  if (ini && !HORA.test(ini)) e.horaInicio = "Use HH:MM.";
  if (fim && !HORA.test(fim)) e.horaFim = "Use HH:MM.";
  if (!e.horaInicio && !e.horaFim && !!ini !== !!fim) e[ini ? "horaFim" : "horaInicio"] = "Informe início e fim.";
  if (f.carga.trim() && lerCarga(f.carga) === null) e.carga = "Horas inválidas (ex.: 44, 7:20 ou 7,5).";
  return e;
}

/** `padroes` do formulário, completo: no PATCH ele substitui todos os padrões. A ordem vem da lista. */
export function padroesDoForm(f: FormCargo, ordem: number | null | undefined): PadroesCargo {
  const min = lerCarga(f.carga);
  return {
    codigo: f.codigo.trim() || null,
    ordem: ordem ?? null,
    vinculo_padrao: f.vinculoPadrao,
    departamento_padrao_id: f.departamentoPadrao || null,
    extra_em_holerite: f.extraEmHolerite,
    regime: f.regime,
    dias_trabalho: f.dias.trim() || null,
    hora_inicio: normalizarHora(f.horaInicio) || null,
    hora_fim: normalizarHora(f.horaFim) || null,
    carga_horaria: min === null ? null : { minutos: min, unidade: f.unidade },
    observacao: f.observacao.trim() || null,
  };
}

// ── Tabela ───────────────────────────────────────────────────────────────────────────────────────────────────────

export type ColunaCargo = "ordem" | "codigo" | "nome" | "vinculo" | "regime" | "carga" | "salario" | "em_uso";
export type Ordenacao = { coluna: ColunaCargo; direcao: "asc" | "desc" };

const SEMANAS_POR_MES = 30 / 7;

/** Ordena; vazios sempre no fim. "ordem" é a ordem da casa (a da planilha), que se muda arrastando. */
export function ordenarCargos(cargos: Cargo[], o: Ordenacao): Cargo[] {
  const chave = (c: Cargo): string | number | null => {
    const p = c.padroes;
    switch (o.coluna) {
      case "ordem":
        return p.ordem ?? null;
      case "codigo":
        return p.codigo ?? null;
      case "nome":
        return c.nome;
      case "vinculo":
        return p.vinculo_padrao ?? null;
      case "regime":
        return p.regime ? ROTULO_REGIME[p.regime] : null;
      case "carga":
        return p.carga_horaria ? p.carga_horaria.minutos / (p.carga_horaria.unidade === "mensal" ? SEMANAS_POR_MES : 1) : null;
      case "salario":
        return c.salario_centavos ?? null;
      case "em_uso":
        return c.em_uso;
    }
  };
  const sinal = o.direcao === "asc" ? 1 : -1;
  return [...cargos].sort((a, b) => {
    const x = chave(a);
    const y = chave(b);
    if (x === null || y === null) return x === y ? a.nome.localeCompare(b.nome, "pt-BR") : x === null ? 1 : -1;
    const c = typeof x === "number" && typeof y === "number" ? x - y : String(x).localeCompare(String(y), "pt-BR", { numeric: true });
    return c * sinal || a.nome.localeCompare(b.nome, "pt-BR");
  });
}

/** Move o item `de` para `para` (índices da lista) e devolve a lista nova. */
export function reordenar<T>(l: readonly T[], de: number, para: number): T[] {
  const r = [...l];
  const [x] = r.splice(de, 1);
  r.splice(Math.max(0, Math.min(r.length, para)), 0, x!);
  return r;
}

/**
 * Ordem nova depois de arrastar: numera 10, 20, 30… na ordem da lista e devolve só os cargos cuja ordem mudou
 * (cada um vira um PATCH de `padroes`).
 */
export function novasOrdens(lista: readonly Cargo[]): Array<{ cargo: Cargo; ordem: number }> {
  return lista.flatMap((c, i) => ((i + 1) * 10 === c.padroes.ordem ? [] : [{ cargo: c, ordem: (i + 1) * 10 }]));
}
