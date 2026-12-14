// Fechamento da competência (F3, fatia 3): estado (rascunho → aprovado → enviado), bloqueios, pendências com
// "ciente", a deriva depois da aprovação (diff e as duas resoluções) e as pendências de compensação. As regras, as
// frases do diff e a sugestão são do servidor: a tela mostra e manda a escolha.
import { queryOptions } from "@tanstack/react-query";
import { api, chamar, type Esquemas } from "@/api/cliente";

export type Fechamento = Esquemas["Fechamento"];
export type EstadoFechamento = Esquemas["EstadoFechamento"];
export type Deriva = Esquemas["Deriva"];
export type ItemDeriva = Esquemas["ItemDeriva"];
export type Resolucao = Esquemas["Resolucao"];
export type Compensacao = Esquemas["Compensacao"];

export const chavesFechamento = {
  todos: ["fechamento"] as const,
  competencia: (c: string) => ["fechamento", "competencia", c] as const,
  deriva: (c: string) => ["fechamento", "deriva", c] as const,
  compensacoes: ["fechamento", "compensacoes"] as const,
  daPessoa: (p: string) => ["fechamento", "compensacoes", p] as const,
};

const rota = (competencia: string) => ({ params: { path: { competencia } } });
/** Todo POST leva Idempotency-Key: um clique repetido não grava duas vezes. */
const escrita = (competencia: string) => ({ params: { path: { competencia }, header: { "Idempotency-Key": crypto.randomUUID() } } });

export const consultaFechamento = (c: string) =>
  queryOptions({ queryKey: chavesFechamento.competencia(c), queryFn: () => chamar(api.GET("/api/v1/fechamentos/{competencia}", rota(c))) });

export const consultaDeriva = (c: string) =>
  queryOptions({ queryKey: chavesFechamento.deriva(c), queryFn: () => chamar(api.GET("/api/v1/fechamentos/{competencia}/deriva", rota(c))) });

export const consultaCompensacoes = queryOptions({
  queryKey: chavesFechamento.compensacoes,
  queryFn: () => chamar(api.GET("/api/v1/compensacoes", { params: { query: { estado: "aberta" } } })),
});

export const consultaCompensacoesDaPessoa = (pessoa: string) =>
  queryOptions({
    queryKey: chavesFechamento.daPessoa(pessoa),
    queryFn: () => chamar(api.GET("/api/v1/compensacoes", { params: { query: { pessoa_id: pessoa } } })),
  });

export const aprovar = (c: string) => chamar(api.POST("/api/v1/fechamentos/{competencia}/aprovar", escrita(c)));

export const marcarCiente = (c: string, chave: string, ciente: boolean) =>
  chamar(api.POST("/api/v1/fechamentos/{competencia}/ciente", { ...escrita(c), body: { chave, ciente } }));

export const marcarEnviado = (c: string, data: string) =>
  chamar(api.POST("/api/v1/fechamentos/{competencia}/enviado", { ...escrita(c), body: { data } }));

export const retificar = (c: string, motivo: string, assinatura: string) =>
  chamar(api.POST("/api/v1/fechamentos/{competencia}/retificar", { ...escrita(c), body: { motivo, assinatura } }));

/** Sem `itens`, leva todos os que têm valor; devolve a deriva que sobrou. */
export const levar = (c: string, assinatura: string) =>
  chamar(api.POST("/api/v1/fechamentos/{competencia}/levar", { ...escrita(c), body: { assinatura } }));

export const lancarCompensacao = (id: string, body: Esquemas["PedidoLancarCompensacao"]) =>
  chamar(api.POST("/api/v1/compensacoes/{id}/lancar", { params: { path: { id }, header: { "Idempotency-Key": crypto.randomUUID() } }, body }));

export const dispensarCompensacao = (id: string, motivo: string) =>
  chamar(api.POST("/api/v1/compensacoes/{id}/dispensar", { params: { path: { id }, header: { "Idempotency-Key": crypto.randomUUID() } }, body: { motivo } }));

/** A célula da apuração: calculado, ajustado (diferença sobre o calculado) ou manual (pendente com valor dado). */
export const origemDoValor = (i: { valor_calculado?: number | null; ajuste?: unknown }) =>
  !i.ajuste ? "calculado" : i.valor_calculado == null ? "manual" : "ajustado";
