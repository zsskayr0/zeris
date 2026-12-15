// Competência em paralelo (F4, fatia 2; D43): a planilha de Cálculo de Benefícios comparada com o ZERIS. Só a Direção.
// A comparação, o casamento de nomes e as sugestões são do servidor; toda mudança devolve a vista refeita.
import { queryOptions } from "@tanstack/react-query";
import { api, chamar, ErroApi, ErroDeRede, type Esquemas } from "@/api/cliente";
import { baixarArquivo } from "@/api/exportacao";

export type ParaleloVista = Esquemas["ParaleloVista"];
export type AbaParalelo = Esquemas["AbaParalelo"];
export type LinhaParalelo = Esquemas["LinhaParalelo"];
export type ComponenteParalelo = Esquemas["ComponenteParalelo"];
export type ClasseDiferenca = Esquemas["ClasseDiferenca"];
export type ItemClassificacao = Esquemas["ItemClassificacao"];
export type Beneficio = Esquemas["Beneficio"];

export const ROTULO_BENEFICIO: Record<Beneficio, string> = { va: "VA", vt: "VT" };
export const ROTULO_CLASSE: Record<ClasseDiferenca, string> = {
  bug_zeris: "Bug do ZERIS",
  bug_planilha: "Bug da planilha",
  ajuste_manual: "Ajuste manual",
  regra_nova: "Regra nova",
};

export const consultaParalelo = (competencia: string) =>
  queryOptions({
    queryKey: ["paralelo", competencia] as const,
    queryFn: () => chamar(api.GET("/api/v1/paralelo/{competencia}", { params: { path: { competencia } } })),
  });

export async function enviarPlanilha(competencia: string, arquivo: File): Promise<ParaleloVista> {
  const pedido = api.POST("/api/v1/paralelo/{competencia}/arquivo", {
    params: { path: { competencia }, query: { nome: arquivo.name } },
    body: arquivo as unknown as number[],
    bodySerializer: (b) => b as unknown as BodyInit,
    headers: { "Content-Type": "application/octet-stream" },
  });
  let r: Awaited<typeof pedido>;
  try {
    r = await pedido;
  } catch {
    throw new ErroDeRede();
  }
  if (!r.response.ok || !r.data) {
    const e = r.error as Partial<Esquemas["CorpoErro"]> | undefined;
    throw new ErroApi(r.response.status, e?.erro ?? "desconhecido", e?.mensagem ?? `O servidor respondeu ${r.response.status}.`, r.error);
  }
  return r.data;
}

export const mapearColuna = (competencia: string, body: Esquemas["MapearColuna"]) =>
  chamar(api.PUT("/api/v1/paralelo/{competencia}/colunas", { params: { path: { competencia } }, body }));

export const casarNome = (competencia: string, body: Esquemas["CasarNome"]) =>
  chamar(api.PUT("/api/v1/paralelo/{competencia}/casamentos", { params: { path: { competencia } }, body }));

export const classificarDiferencas = (competencia: string, itens: ItemClassificacao[]) =>
  chamar(api.PUT("/api/v1/paralelo/{competencia}/classificacoes", { params: { path: { competencia } }, body: { itens } }));

export const baixarDiferencas = (competencia: string) => baixarArquivo(`/api/v1/paralelo/${encodeURIComponent(competencia)}/diferencas.csv`);
