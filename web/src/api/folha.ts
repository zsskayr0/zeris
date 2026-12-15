// Folha do mês (F3; D40, D44): as células a digitar e as colunas configuradas. Horas, datas e ordem vêm do servidor.
import { queryOptions } from "@tanstack/react-query";
import { api, chamar, type Esquemas } from "@/api/cliente";
import { baixarArquivo } from "@/api/exportacao";

export type FolhaDoMes = Esquemas["FolhaDoMes"];
export type LinhaFolha = Esquemas["LinhaFolha"];
export type AjusteCelula = Esquemas["AjusteCelula"];
export type CelulaHoras = Esquemas["CelulaHoras"];
export type ParcelaFolha = Esquemas["ParcelaFolha"];
export type ColunaFolha = Esquemas["ColunaFolha"];
export type RubricasFolha = Esquemas["RubricasFolha"];
export type ComplementoFolha = Esquemas["ComplementoFolha"];
export type LinhaComplemento = Esquemas["LinhaComplemento"];
export type AtestadosDaFolha = Esquemas["AtestadosDaFolha"];

export const chavesFolha = {
  todos: ["folha"] as const,
  competencia: (c: string) => ["folha", c] as const,
  rubricas: ["folha", "rubricas"] as const,
};

export const consultaFolha = (competencia: string) =>
  queryOptions({
    queryKey: chavesFolha.competencia(competencia),
    queryFn: () => chamar(api.GET("/api/v1/folha/{competencia}", { params: { path: { competencia } } })),
  });

export const marcarLancado = (competencia: string, vinculo_id: string, lancado: boolean) =>
  chamar(api.PUT("/api/v1/folha/{competencia}/linhas/{vinculo_id}", { params: { path: { competencia, vinculo_id } }, body: { lancado } }));

export const consultaComplemento = (competencia: string) =>
  queryOptions({
    queryKey: [...chavesFolha.competencia(competencia), "complemento"] as const,
    queryFn: () => chamar(api.GET("/api/v1/folha/{competencia}/complemento", { params: { path: { competencia } } })),
  });

/** `versao` é a da tela: se o servidor já tiver outra, responde 409 `versao_mudou`. */
export const marcarComplemento = (competencia: string, vinculo_id: string, lancado: boolean, versao: number) =>
  chamar(api.PUT("/api/v1/folha/{competencia}/complemento/{vinculo_id}", { params: { path: { competencia, vinculo_id } }, body: { lancado, versao } }));

/** O que o ZIP de atestados terá e os que estão sem documento (D42). */
export const consultaAtestados = (competencia: string) =>
  queryOptions({
    queryKey: [...chavesFolha.competencia(competencia), "atestados"] as const,
    queryFn: () => chamar(api.GET("/api/v1/folha/{competencia}/atestados", { params: { path: { competencia } } })),
  });

export const baixarAtestados = (competencia: string) => baixarArquivo(`/api/v1/folha/${encodeURIComponent(competencia)}/atestados.zip`);

export const consultaRubricas = queryOptions({
  queryKey: chavesFolha.rubricas,
  queryFn: () => chamar(api.GET("/api/v1/folha-rubricas")),
});

/** A ordem do array é a ordem das colunas. */
export const salvarRubricas = (body: RubricasFolha) => chamar(api.PUT("/api/v1/folha-rubricas", { body }));
