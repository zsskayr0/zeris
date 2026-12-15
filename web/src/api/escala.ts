// Escala-base, "Agora", líder da equipe e feriados (F1, fatia 2), sobre o contrato gerado (schema.d.ts).
import { keepPreviousData, queryOptions } from "@tanstack/react-query";
import { FUSO } from "@/lib/formato";
import { api, chamar, type Esquemas } from "./cliente";

export type Agora = Esquemas["Agora"];
export type Plantao = Esquemas["Plantao"];
export type PessoaNaEscala = Esquemas["PessoaNaEscala"];
export type ExpedienteDia = Esquemas["ExpedienteDia"];
export type EscalaDia = Esquemas["EscalaDia"];
export type SaidaPlantao = Esquemas["SaidaPlantao"];
export type EntradaPlantao = Esquemas["EntradaPlantao"];
export type MotivoSaida = Esquemas["MotivoSaida"];
export type ParidadeDia = Esquemas["ParidadeDia"];
export type LinhaLider = Esquemas["LinhaLider"];
export type AlteracaoLider = Esquemas["AlteracaoLider"];
export type Feriado = Esquemas["FeriadoVista"];
export type NovoFeriado = Esquemas["NovoFeriado"];
export type AlteracaoFeriado = Esquemas["AlteracaoFeriado"];
export type SugestaoFeriado = Esquemas["SugestaoFeriado"];
export type AbrangenciaFeriado = Esquemas["AbrangenciaFeriado"];
export type TipoFeriado = Esquemas["TipoFeriado"];

/** Só `tipo = feriado` tem efeito (tira o dia útil, paga o plantão); o facultativo é registro, com selo. */
export const comEfeito = <F extends { tipo: string }>(fs: readonly F[]) => fs.filter((f) => f.tipo !== "facultativo");
export const soFacultativos = <F extends { tipo: string }>(fs: readonly F[]) => fs.filter((f) => f.tipo === "facultativo");
export const ROTULO_TIPO_FERIADO = { feriado: "Feriado", facultativo: "Facultativo" } as const;

export const ROTULO_ABRANGENCIA = { nacional: "Nacional", estadual: "Estadual", municipal: "Municipal" } as const satisfies Record<
  AbrangenciaFeriado,
  string
>;

/** Instante local `YYYY-MM-DDTHH:MM` no fuso da casa (arquitetura §5), a partir do relógio do aparelho. */
export function instanteLocal(d: Date = new Date()): string {
  const partes = Object.fromEntries(
    new Intl.DateTimeFormat("en-CA", {
      timeZone: FUSO,
      year: "numeric",
      month: "2-digit",
      day: "2-digit",
      hour: "2-digit",
      minute: "2-digit",
      hourCycle: "h23",
    })
      .formatToParts(d)
      .map((p) => [p.type, p.value]),
  );
  return `${partes.year}-${partes.month}-${partes.day}T${partes.hour}:${partes.minute}`;
}

export const chavesEscala = {
  agora: (em: string) => ["escala", "agora", em] as const,
  dia: (dia: string) => ["escala", "dia", dia] as const,
  feriados: (ano: number) => ["feriados", ano] as const,
  sugestoes: (ano: number) => ["feriados", "sugestoes", ano] as const,
};

/** O "Agora" num instante local. A tela manda sempre o instante (o relógio do aparelho, no fuso da casa). */
export const consultaAgora = (em: string) =>
  queryOptions({
    queryKey: chavesEscala.agora(em),
    queryFn: () => chamar(api.GET("/api/v1/agora", { params: { query: { em } } })),
    placeholderData: keepPreviousData,
  });

export const consultaEscalaDia = (dia: string) =>
  queryOptions({
    queryKey: chavesEscala.dia(dia),
    queryFn: () => chamar(api.GET("/api/v1/escala/{dia}", { params: { path: { dia } } })),
    placeholderData: keepPreviousData,
  });

export const consultaFeriados = (ano: number) =>
  queryOptions({
    queryKey: chavesEscala.feriados(ano),
    queryFn: () => chamar(api.GET("/api/v1/feriados", { params: { query: { ano } } })),
    placeholderData: keepPreviousData,
  });

export const consultaSugestoesFeriados = (ano: number) =>
  queryOptions({
    queryKey: chavesEscala.sugestoes(ano),
    queryFn: () => chamar(api.GET("/api/v1/feriados/sugestoes", { params: { query: { ano } } })),
  });

export const definirLider = (equipeId: string, a: AlteracaoLider) =>
  chamar(api.POST("/api/v1/equipes/{id}/lider", { params: { path: { id: equipeId } }, body: a }));

export type LocalInstituicao = Esquemas["LocalInstituicao"];
export type Uf = Esquemas["Uf"];
export const UFS: readonly Uf[] = ["AC", "AL", "AP", "AM", "BA", "CE", "DF", "ES", "GO", "MA", "MT", "MS", "MG", "PA", "PB", "PR", "PE", "PI", "RJ", "RN", "RS", "RO", "RR", "SC", "SP", "SE", "TO"];
/** UF e município da casa (feriados estaduais e municipais); qualquer papel lê, só a Direção grava. */
export const consultaLocal = queryOptions({
  queryKey: ["instituicao", "local"] as const,
  queryFn: () => chamar(api.GET("/api/v1/instituicao/local")),
});
/** O corpo substitui os dois campos (vazio apaga). */
export const alterarLocal = (l: { uf?: string | null; municipio_ibge?: string | null }) => chamar(api.PATCH("/api/v1/instituicao/local", { body: l as LocalInstituicao }));

export const criarFeriado = (f: NovoFeriado) => chamar(api.POST("/api/v1/feriados", { body: f }));
export const alterarFeriado = (id: string, f: AlteracaoFeriado) => chamar(api.PATCH("/api/v1/feriados/{id}", { params: { path: { id } }, body: f }));
export const excluirFeriado = (id: string) => chamar(api.DELETE("/api/v1/feriados/{id}", { params: { path: { id } } }));

/** Só dígitos, com o 55 do Brasil quando o número vem sem ele (formato do `wa.me`). */
export function numeroWhatsapp(numero: string): string | null {
  const d = numero.replace(/\D/g, "");
  if (d.length < 10) return null;
  return d.length <= 11 ? `55${d}` : d;
}

/** Discador: `tel:` com os dígitos (e o `+` se o número vier com ele). */
export function linkTelefone(numero: string): string {
  const mais = numero.trim().startsWith("+") ? "+" : "";
  return `tel:${mais}${numero.replace(/\D/g, "")}`;
}
