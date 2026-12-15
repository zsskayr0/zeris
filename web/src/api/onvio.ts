// F3, fatia 4: o pacote do "Lançamento de Rubricas" do Onvio. Horas, datas e ordem vêm do servidor.
import { queryOptions } from "@tanstack/react-query";
import { api, chamar, type Esquemas } from "@/api/cliente";

export type PacoteOnvio = Esquemas["PacoteOnvio"];
export type LinhaOnvio = Esquemas["LinhaOnvio"];
export type CelulaHoras = Esquemas["CelulaHoras"];
export type ParcelaOnvio = Esquemas["ParcelaOnvio"];

export const chavesOnvio = {
  todos: ["onvio"] as const,
  competencia: (c: string) => ["onvio", c] as const,
};

export const consultaOnvio = (competencia: string) =>
  queryOptions({
    queryKey: chavesOnvio.competencia(competencia),
    queryFn: () => chamar(api.GET("/api/v1/onvio/{competencia}", { params: { path: { competencia } } })),
  });

export const marcarLancado = (competencia: string, vinculo_id: string, lancado: boolean) =>
  chamar(api.PUT("/api/v1/onvio/{competencia}/linhas/{vinculo_id}", { params: { path: { competencia, vinculo_id } }, body: { lancado } }));

export type ComplementoOnvio = Esquemas["ComplementoOnvio"];
export type LinhaComplemento = Esquemas["LinhaComplemento"];

export const consultaComplemento = (competencia: string) =>
  queryOptions({
    queryKey: [...chavesOnvio.competencia(competencia), "complemento"] as const,
    queryFn: () => chamar(api.GET("/api/v1/onvio/{competencia}/complemento", { params: { path: { competencia } } })),
  });

/** `versao` é a da tela: se o servidor já tiver outra, responde 409 `versao_mudou`. */
export const marcarComplemento = (competencia: string, vinculo_id: string, lancado: boolean, versao: number) =>
  chamar(api.PUT("/api/v1/onvio/{competencia}/complemento/{vinculo_id}", { params: { path: { competencia, vinculo_id } }, body: { lancado, versao } }));
