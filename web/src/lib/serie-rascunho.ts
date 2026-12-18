// Rascunho de uma série de linhas com vigência (cargo, escala, departamento, salário individual, elegibilidade): a
// tabela que o usuário edita antes de salvar com o PUT, e os ajustes que o servidor oferece quando o resultado não vale.
import { somarDias } from "@/lib/datas";

export type Rascunho = {
  /** Chave só da tela. */
  chave: string;
  /** Presente nas linhas que já existem; sem ele, a linha é nova. */
  id?: string | undefined;
  inicio: string;
  /** Último dia (inclusive); vazio = em aberto. */
  ultimo: string;
  /** O valor como o campo da tela o guarda (id do cargo, opção de escala, reais em texto…). */
  valor: string;
  /** Cargo de confiança, preservado ao salvar. */
  confianca?: boolean | undefined;
  /** Elegibilidade (VA, VT, adiantamento). */
  eleg?: { va: boolean; vt: boolean; adiantamento: boolean; vt_passagens_dia?: number | null } | undefined;
};

/** `fim` da API (exclusivo) → último dia inclusivo. */
export const ultimoDe = (fim: string | null | undefined): string => (fim ? somarDias(fim, -1) : "");
/** Último dia inclusivo → `fim` da API (exclusivo). */
export const fimDe = (ultimo: string): string | null => (ultimo ? somarDias(ultimo, 1) : null);

let contador = 0;
export const novaChave = () => `r${++contador}`;

const porInicio = (a: Rascunho, b: Rascunho) => a.inicio.localeCompare(b.inicio);

/** O que o botão de ajuste faz com o rascunho; `null` se este erro não se resolve por aqui. */
export function aplicarAjuste(linhas: Rascunho[], codigo: string, dados: Record<string, unknown>, fimDoVinculo: string | null): Rascunho[] | null {
  const ajuste = (dados.ajuste ?? {}) as Record<string, string | null>;
  const ordenadas = [...linhas].sort(porInicio);
  if (codigo === "vigencias_sobrepostas" && ajuste.encurtar_linha_que_comeca_em && ajuste.ultimo_dia) {
    return linhas.map((l) => (l.inicio === ajuste.encurtar_linha_que_comeca_em ? { ...l, ultimo: ajuste.ultimo_dia! } : l));
  }
  if (codigo === "serie_com_buraco") {
    const de = dados.de as string | undefined;
    if (!de) return null;
    const ate = (ajuste.estender_linha_anterior_ate ?? null) as string | null;
    const anterior = ordenadas.filter((l) => l.ultimo && somarDias(l.ultimo, 1) === de).at(-1);
    if (anterior) return linhas.map((l) => (l === anterior ? { ...l, ultimo: ate ? somarDias(ate, -1) : "" } : l));
    // O buraco é antes da primeira linha: ela passa a começar onde o espaço começa.
    return ordenadas[0] ? linhas.map((l) => (l === ordenadas[0] ? { ...l, inicio: de } : l)) : null;
  }
  if (codigo === "fora_do_periodo") {
    const corte = fimDoVinculo ? somarDias(fimDoVinculo, 1) : (ajuste.cortar_em ?? null);
    if (!corte) return null;
    return linhas
      .filter((l) => l.inicio < corte)
      .map((l) => (!l.ultimo || somarDias(l.ultimo, 1) > corte ? { ...l, ultimo: somarDias(corte, -1) } : l));
  }
  if (codigo === "antes_da_admissao" && ajuste.ou_linha_comecar_em) {
    const primeira = ordenadas[0];
    return primeira ? linhas.map((l) => (l === primeira ? { ...l, inicio: ajuste.ou_linha_comecar_em! } : l)) : null;
  }
  if (codigo === "serie_sem_valor" && ajuste.primeira_linha_comecar_em) return null;
  return null;
}
