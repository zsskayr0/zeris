// Edição direta de vínculos e das linhas das séries (D53): PATCH/DELETE do vínculo, PUT da série inteira, excluir uma
// linha escolhendo o que fazer com o espaço, e a leitura dos erros que trazem a oferta de ajuste em `dados`.
import { api, chamar, type Esquemas, ErroApi } from "@/api/cliente";

export type DatasEditadas = Esquemas["DatasEditadas"];
export type EdicaoVinculo = Esquemas["AlteracaoCampoVinculo"];
export type LinhaFinal = Esquemas["LinhaFinal"];
export type ValorLinha = Esquemas["ValorLinha"];
export type Lacuna = Esquemas["LacunaDto"];

/** As séries que o PUT aceita, e a tabela de cada uma para excluir uma linha. */
export type SerieEditavel = "cargo" | "escala" | "salario" | "departamento" | "elegibilidade";
export const TABELA_DA_SERIE: Record<SerieEditavel, string> = {
  cargo: "vinculo_cargo",
  escala: "vinculo_escala",
  salario: "vinculo_salario_excecao",
  departamento: "vinculo_departamento",
  elegibilidade: "vinculo_elegibilidade",
};

/** Altera o vínculo (tipo, datas, matrícula). Devolve o perfil da pessoa. */
export const editarVinculo = (id: string, corpo: EdicaoVinculo) => chamar(api.PATCH("/api/v1/vinculos/{id}", { params: { path: { id } }, body: corpo }));

export const excluirVinculo = (id: string) => chamar(api.DELETE("/api/v1/vinculos/{id}", { params: { path: { id } } }));

/** Troca a lista final de linhas da série; só o resultado é validado. Devolve o perfil. */
export function substituirSerie(vinculoId: string, serie: SerieEditavel, corpo: Esquemas["SubstituicaoSerie"]) {
  const params = { path: { id: vinculoId } };
  if (serie === "cargo") return chamar(api.PUT("/api/v1/vinculos/{id}/cargo", { params, body: corpo }));
  if (serie === "escala") return chamar(api.PUT("/api/v1/vinculos/{id}/escala", { params, body: corpo }));
  if (serie === "salario") return chamar(api.PUT("/api/v1/vinculos/{id}/salario", { params, body: corpo }));
  if (serie === "departamento") return chamar(api.PUT("/api/v1/vinculos/{id}/departamento", { params, body: corpo }));
  return chamar(api.PUT("/api/v1/vinculos/{id}/elegibilidade", { params, body: corpo }));
}

/** Exclui uma linha da série; `lacuna` diz quem cobre o espaço que fica. */
export const excluirLinha = (serie: SerieEditavel, id: string, lacuna: Lacuna, motivo?: string, versao?: string) =>
  chamar(api.DELETE("/api/v1/vigencias/{tabela}/{id}", { params: { path: { tabela: TABELA_DA_SERIE[serie], id }, query: { lacuna, ...(motivo ? { motivo } : {}), ...(versao ? { versao } : {}) } } }));

/** A oferta de ajuste que o servidor manda junto do erro (`dados`), com o código. */
export type ErroComOferta = {
  codigo: string;
  mensagem: string;
  dados: Record<string, unknown>;
  status: number;
};

export function ofertaDe(e: unknown): ErroComOferta | null {
  if (!(e instanceof ErroApi)) return null;
  const dados = (e.corpo as { dados?: Record<string, unknown> | null } | undefined)?.dados;
  return { codigo: e.codigo, mensagem: e.message, dados: dados ?? {}, status: e.status };
}

/** Uma linha que seria apagada (`confirmar_apagar`). */
export type LinhaAApagar = { serie: string; id: string; inicio: string | null; fim: string | null; valor: string; texto: string };
export const linhasAApagar = (o: ErroComOferta): LinhaAApagar[] => (Array.isArray(o.dados.apagar) ? (o.dados.apagar as LinhaAApagar[]) : []);

/** O vínculo que coincide, nos erros `vinculos_sobrepostos` e `vinculo_aberto`. */
export type OutroVinculo = { id: string; tipo: string; matricula: number | null; datas: DatasEditadas };
export const outroVinculo = (o: ErroComOferta): OutroVinculo | null => (o.dados.vinculo as OutroVinculo | undefined) ?? null;
export const ajusteDe = (o: ErroComOferta): Record<string, string | null> => (o.dados.ajuste as Record<string, string | null> | undefined) ?? {};

/** O bloco de datas do vínculo como está hoje (o PATCH recebe o bloco inteiro). */
export const datasDoVinculo = (v: { inicio?: string | null; encerramento?: string | null; encerramento_desconhecido: boolean; ultima_informacao?: string | null; motivo_encerramento?: string | null }): DatasEditadas => ({
  inicio: v.inicio ?? null,
  encerramento: v.encerramento ?? null,
  encerramento_desconhecido: v.encerramento_desconhecido,
  ultima_informacao: v.ultima_informacao ?? null,
  motivo_encerramento: v.motivo_encerramento ?? null,
});
