// Livro de pagamentos, extras e avulsos, elegibilidade a benefícios e prévia de impacto dos valores (F3, fatia 1).
// Valor, sinal, quitação e data sugerida são regra do servidor: a tela mostra e manda o que a pessoa escolheu.
import { queryOptions } from "@tanstack/react-query";
import { api, chamar, ErroApi, ErroDeRede, type Esquemas, type UsuarioSessao } from "@/api/cliente";
import { nomeDoArquivo } from "@/api/exportacao";

export type Natureza = Esquemas["Natureza"];
export type Meio = Esquemas["Meio"];
export type LancamentoVista = Esquemas["LancamentoVista"];
export type NovoLancamento = Esquemas["NovoLancamento"];
export type Extrato = Esquemas["Extrato"];
export type CompetenciaExtrato = Esquemas["CompetenciaExtrato"];
export type AbaExtras = Esquemas["AbaExtras"];
export type ListaExtras = Esquemas["ListaExtras"];
export type GrupoExtras = Esquemas["GrupoExtras"];
export type ExtraLinha = Esquemas["ExtraLinha"];
export type Beneficiario = Esquemas["Beneficiario"];
export type PedidoQuitacao = Esquemas["PedidoQuitacao"];
export type Elegibilidade = Esquemas["Elegibilidade"];
export type LinhaElegibilidade = Esquemas["LinhaElegibilidade"];
export type AlteracaoElegibilidade = Esquemas["AlteracaoElegibilidadeVinculo"];
export type NovoArquivo = Esquemas["NovoArquivo"];
export type CalculoHolerite = Esquemas["CalculoHolerite"];

/** Quem vê valores e quem lança. Sem capacidade própria no contrato: ler = editar dados; lançar = Direção. */
export function permissoesPagamento(eu: UsuarioSessao | null | undefined) {
  return { ver: eu?.capacidades.editar_dados === true, lancar: eu?.capacidades.administrar_plataforma === true };
}

export const chavesPagamentos = {
  todos: ["pagamentos"] as const,
  extras: (aba: AbaExtras) => ["pagamentos", "extras", aba] as const,
  extrato: (pessoa: string) => ["pagamentos", "extrato", pessoa] as const,
  impacto: (chave: string, em: string) => ["pagamentos", "impacto", chave, em] as const,
};

export const consultaExtras = (aba: AbaExtras) =>
  queryOptions({ queryKey: chavesPagamentos.extras(aba), queryFn: () => chamar(api.GET("/api/v1/extras", { params: { query: { aba } } })) });

export const consultaExtrato = (pessoa: string) =>
  queryOptions({
    queryKey: chavesPagamentos.extrato(pessoa),
    queryFn: () => chamar(api.GET("/api/v1/pessoas/{id}/extrato", { params: { path: { id: pessoa } } })),
  });

export const consultaImpacto = (chave: Esquemas["Chave"], em: string) =>
  queryOptions({
    queryKey: chavesPagamentos.impacto(chave, em),
    queryFn: () => chamar(api.GET("/api/v1/parametros/{chave}/impacto", { params: { path: { chave }, query: { a_partir_de: em } } })),
    staleTime: 30_000,
  });

export const lancar = (d: NovoLancamento, chave: string) =>
  chamar(api.POST("/api/v1/lancamentos", { params: { header: { "Idempotency-Key": chave } }, body: d }));
export const estornar = (id: string, motivo: string, chave: string) =>
  chamar(api.POST("/api/v1/lancamentos/{id}/estorno", { params: { path: { id }, header: { "Idempotency-Key": chave } }, body: { motivo } }));
export const quitarExtras = (p: PedidoQuitacao, chave: string) =>
  chamar(api.POST("/api/v1/extras/quitacoes", { params: { header: { "Idempotency-Key": chave } }, body: p }));
/** Devolve o perfil inteiro, como as outras séries de vigência do vínculo. */
export const alterarElegibilidade = (vinculo: string, a: AlteracaoElegibilidade) =>
  chamar(api.POST("/api/v1/vinculos/{id}/elegibilidade", { params: { path: { id: vinculo } }, body: a }));

/** CSV ou XLSX do extrato (o servidor neutraliza fórmulas e registra o acesso). */
export async function exportarExtrato(pessoa: string, formato: "csv" | "xlsx"): Promise<{ arquivo: Blob; nome: string }> {
  let r: Response;
  try {
    r = await globalThis.fetch(
      new Request(`${globalThis.location?.origin ?? ""}/api/v1/pessoas/${encodeURIComponent(pessoa)}/extrato/exportar?formato=${formato}`, {
        credentials: "same-origin",
      }),
    );
  } catch {
    throw new ErroDeRede();
  }
  if (!r.ok) {
    const e = (await r.json().catch(() => ({}))) as { erro?: string; mensagem?: string };
    throw new ErroApi(r.status, e.erro ?? "desconhecido", e.mensagem ?? `O servidor respondeu ${r.status}.`, e);
  }
  return { arquivo: await r.blob(), nome: nomeDoArquivo(r.headers.get("Content-Disposition"), formato) };
}

export const ROTULO_MEIO: Record<Meio, string> = { flash: "Flash", gvbus: "GVBus", holerite: "Contracheque", pix: "PIX", dinheiro: "Dinheiro" };

/** Naturezas do "Lançar" avulso, na ordem do menu, com o meio mais comum de cada uma. */
export const NATUREZAS: Array<{ valor: Natureza; rotulo: string; meio: Meio }> = [
  { valor: "credito_va", rotulo: "Crédito de VA", meio: "flash" },
  { valor: "credito_vt", rotulo: "Crédito de VT", meio: "gvbus" },
  { valor: "adiantamento", rotulo: "Adiantamento", meio: "pix" },
  { valor: "valor_depositado", rotulo: "Valor já depositado", meio: "pix" },
  { valor: "vale_antecipado", rotulo: "Vale antecipado", meio: "pix" },
  { valor: "diferenca_deposito", rotulo: "Diferença de depósito", meio: "pix" },
  { valor: "desconto_marmita", rotulo: "Desconto de marmita", meio: "holerite" },
  { valor: "extra_holerite", rotulo: "Extra no contracheque", meio: "holerite" },
  { valor: "extra_por_fora", rotulo: "Extra por fora", meio: "pix" },
  { valor: "pagamento_contratado", rotulo: "Pagamento a contratado", meio: "pix" },
];
/** "Compensação" só nasce pela pendência: não entra no "Lançar" avulso. */
export const rotuloNatureza = (n: Natureza) => (n === "compensacao" ? "Compensação" : (NATUREZAS.find((x) => x.valor === n)?.rotulo ?? n));

/** Motivo do estorno feito pelo "Desfazer" do aviso, logo depois de pagar. */
export const MOTIVO_DESFAZER = "Desfeito logo após o pagamento.";
