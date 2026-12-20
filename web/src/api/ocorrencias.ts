// Grade de ocorrências (F2, fatia 1): lista por competência, prévia de impacto, criar/editar/excluir/desfazer por linha,
// sugestão de pessoa, colar linhas, anexos, fornecedores e parâmetros dos extras (D31). Nunca valores de VA/VT/folha.
import { api, chamar, ErroApi, ErroDeRede, type Esquemas } from "@/api/cliente";
import { baixarArquivo, nomeDoArquivo } from "@/api/exportacao";

export type EfeitoOcorrencia = Esquemas["EfeitoOcorrencia"];
export type TipoOcorrencia = Esquemas["OcorrenciaTipoVista"];
export type ModalidadeExtra = Esquemas["ModalidadeExtra"];
export type SituacaoPagamento = Esquemas["SituacaoPagamento"];
export type AvisoOcorrencia = Esquemas["AvisoOcorrencia"];
export type DadosExtra = Esquemas["DadosExtra"];
export type DadosOcorrencia = Esquemas["DadosOcorrencia"];
export type DiaAfetado = Esquemas["DiaAfetado"];
export type Impacto = Esquemas["Impacto"];
export type RefOcorrencia = Esquemas["RefOcorrencia"];
export type ExtraVista = Esquemas["ExtraVista"];
export type LinhaGrade = Esquemas["LinhaGrade"];
export type PaginaGrade = Esquemas["PaginaGrade"];
export type NovoExterno = Esquemas["NovoExterno"];
export type PreviaOcorrencia = Esquemas["PreviaOcorrencia"];
export type OcorrenciaGravada = Esquemas["OcorrenciaGravada"];
export type Desfeita = Esquemas["Desfeita"];
export type PessoaSugerida = Esquemas["PessoaSugerida"];
export type Fornecedor = Esquemas["FornecedorVista"];
export type Parametro = Esquemas["ParametroVista"];
export type ChaveParametro = Esquemas["Chave"];

export type FiltroGrade = {
  competencia: string;
  tipo?: string[] | undefined;
  efeito?: EfeitoOcorrencia[] | undefined;
  equipe?: string[] | undefined;
  origem?: string[] | undefined;
  pessoa?: string | undefined;
  sem_anexo?: boolean | undefined;
};

const lista = (v: string[] | undefined) => (v?.length ? v.join(",") : undefined);

export const chavesOcorrencias = {
  todas: ["ocorrencias"] as const,
  grade: (f: FiltroGrade) => ["ocorrencias", "grade", f] as const,
  sugestoes: (texto: string, data: string) => ["ocorrencias", "sugestoes", texto, data] as const,
  fornecedores: ["fornecedores"] as const,
  parametros: ["parametros"] as const,
};

export const consultaGrade = (f: FiltroGrade) => ({
  queryKey: chavesOcorrencias.grade(f),
  queryFn: () =>
    chamar(
      api.GET("/api/v1/ocorrencias", {
        params: {
          query: {
            competencia: f.competencia,
            tipo: lista(f.tipo),
            efeito: lista(f.efeito),
            equipe: lista(f.equipe),
            origem: lista(f.origem),
            pessoa: f.pessoa,
            sem_anexo: f.sem_anexo || undefined,
            por_pagina: 500,
          },
        },
      }),
    ),
});

export const consultaSugestoes = (texto: string, data: string) => ({
  queryKey: chavesOcorrencias.sugestoes(texto, data),
  queryFn: () => chamar(api.GET("/api/v1/ocorrencias/sugestoes", { params: { query: { texto, data } } })),
  staleTime: 30_000,
});

export const consultaFornecedores = {
  queryKey: chavesOcorrencias.fornecedores,
  queryFn: () => chamar(api.GET("/api/v1/fornecedores")),
  staleTime: 60_000,
};

export const consultaParametros = {
  queryKey: chavesOcorrencias.parametros,
  queryFn: () => chamar(api.GET("/api/v1/parametros")),
  staleTime: 60_000,
};

export const previaOcorrencia = (dados: DadosOcorrencia, ocorrencia_id?: string) =>
  chamar(api.POST("/api/v1/ocorrencias/previa", { body: { dados, ...(ocorrencia_id ? { ocorrencia_id } : {}) } }));

export const criarOcorrencia = (dados: DadosOcorrencia, externo_novo: NovoExterno | null, chave: string) =>
  chamar(
    api.POST("/api/v1/ocorrencias", { params: { header: { "Idempotency-Key": chave } }, body: { ...dados, ...(externo_novo ? { externo_novo } : {}) } }),
  );

export const alterarOcorrencia = (id: string, dados: DadosOcorrencia) =>
  chamar(api.PUT("/api/v1/ocorrencias/{id}", { params: { path: { id } }, body: dados }));

export const excluirOcorrenciaGrade = (id: string) => chamar(api.POST("/api/v1/ocorrencias/{id}/excluir", { params: { path: { id } } }));

export const desfazerOcorrencia = (id: string) => chamar(api.POST("/api/v1/ocorrencias/{id}/desfazer", { params: { path: { id } } }));

/** Rótulos dos tipos de extra (D31), na ordem em que aparecem. */
export const MODALIDADES: Array<{ valor: ModalidadeExtra; rotulo: string; curto: string; externo: boolean }> = [
  { valor: "interno_holerite", rotulo: "Interno no contracheque", curto: "No contracheque", externo: false },
  { valor: "interno_por_fora", rotulo: "Interno por fora", curto: "Por fora", externo: false },
  { valor: "externo_conhecido", rotulo: "Externo conhecido", curto: "Externo conhecido", externo: true },
  { valor: "externo_emergencia", rotulo: "Externo na emergência", curto: "Emergência", externo: true },
  { valor: "terceirizado", rotulo: "Terceirizado", curto: "Terceirizado", externo: true },
];

/** Parâmetro do valor padrão de cada modalidade (o do contracheque é percentual). */
export const PARAMETRO_DA_MODALIDADE: Record<ModalidadeExtra, ChaveParametro> = {
  interno_holerite: "extra_interno_holerite_percentual",
  interno_por_fora: "extra_interno_por_fora",
  externo_conhecido: "extra_externo_conhecido",
  externo_emergencia: "extra_externo_emergencia",
  terceirizado: "extra_terceirizado",
};

export const ehExtra = (e: EfeitoOcorrencia | undefined | null) => e === "extra" || e === "extra_externo";
/** Efeitos que um extra pode cobrir. */
export const COBRIVEIS: EfeitoOcorrencia[] = ["falta", "falta_parcial", "atestado", "afastamento"];

/** Ocorrências da competência, com os filtros da grade, em CSV ou XLSX (só Direção e Administrativo). */
export function exportarOcorrencias(f: FiltroGrade, formato: "csv" | "xlsx", quem?: string) {
  const q = new URLSearchParams({ competencia: f.competencia, formato });
  if (quem) q.set("quem", quem);
  const listas: Array<[string, string | undefined]> = [
    ["tipo", lista(f.tipo)],
    ["efeito", lista(f.efeito)],
    ["equipe", lista(f.equipe)],
    ["origem", lista(f.origem)],
    ["pessoa", f.pessoa],
  ];
  for (const [k, v] of listas) if (v) q.set(k, v);
  if (f.sem_anexo) q.set("sem_anexo", "true");
  return baixarArquivo(`/api/v1/ocorrencias/exportar?${q.toString()}`);
}

/** ZIP dos anexos dos atestados da competência (o servidor registra o acesso com os ids). */
export async function baixarAnexosAtestados(competencia: string): Promise<{ arquivo: Blob; nome: string }> {
  let r: Response;
  try {
    r = await globalThis.fetch(
      new Request(`${globalThis.location?.origin ?? ""}/api/v1/ocorrencias/atestados/anexos?competencia=${encodeURIComponent(competencia)}`, {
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
  return { arquivo: await r.blob(), nome: nomeDoArquivo(r.headers.get("Content-Disposition"), "zip" as never) };
}

// ---------- colar linhas ----------

export type LinhaColada = Esquemas["LinhaColada"];
export type PreviaColagem = Esquemas["PreviaColagem"];
export type LinhaColadaPrevia = Esquemas["LinhaColadaPrevia"];

/** Resolve pessoa e tipo de cada linha colada (datas em dd/mm usam o `ano`); não grava nada. */
export const previaColagem = (ano: number, linhas: LinhaColada[]) => chamar(api.POST("/api/v1/ocorrencias/colar/previa", { body: { ano, linhas } }));

/** Tudo ou nada (até 200 linhas); desfaz pelo lote. */
export const gravarColagem = (linhas: DadosOcorrencia[], chave: string) =>
  chamar(api.POST("/api/v1/ocorrencias/colar", { params: { header: { "Idempotency-Key": chave } }, body: { linhas } }));

// ---------- anexo por linha ----------

/** Liga arquivos já enviados (`POST /arquivos`) à ocorrência: o documento nasce classificado. */
export const anexarOcorrencia = (id: string, arquivos: Array<{ sha256: string; nome_original: string }>, chave: string) =>
  chamar(api.POST("/api/v1/ocorrencias/{id}/anexos", { params: { path: { id }, header: { "Idempotency-Key": chave } }, body: { arquivos } }));

// ---------- configurações: tipos, fornecedores e valores de extra ----------

export type NovoTipoOcorrencia = Esquemas["NovoOcorrenciaTipo"];
export type AlteracaoTipoOcorrencia = Esquemas["AlteracaoOcorrenciaTipo"];
export type ClasseSensibilidade = Esquemas["ClasseSensibilidade"];

export const criarTipoOcorrencia = (d: NovoTipoOcorrencia) => chamar(api.POST("/api/v1/ocorrencia-tipos", { body: d }));
/** O efeito só muda enquanto o tipo não tem uso (o servidor recusa depois). */
export const alterarTipoOcorrencia = (id: string, d: AlteracaoTipoOcorrencia) => chamar(api.PATCH("/api/v1/ocorrencia-tipos/{id}", { params: { path: { id } }, body: d }));

export const criarFornecedor = (d: Esquemas["NovoFornecedor"]) => chamar(api.POST("/api/v1/fornecedores", { body: d }));
export const alterarFornecedor = (id: string, d: Esquemas["AlteracaoFornecedor"]) => chamar(api.PATCH("/api/v1/fornecedores/{id}", { params: { path: { id } }, body: d }));

/** Novo valor a partir de uma data (fecha a linha vigente e abre outra); só a Direção. */
export const alterarParametro = (chave: ChaveParametro, d: Esquemas["NovoValorParametro"]) =>
  chamar(api.PUT("/api/v1/parametros/{chave}", { params: { path: { chave } }, body: d }));

/** Rótulos dos efeitos (o que o tipo faz no fechamento). */
export const ROTULO_EFEITO: Record<EfeitoOcorrencia, string> = {
  falta: "Falta",
  falta_parcial: "Falta parcial",
  atestado: "Atestado",
  afastamento: "Afastamento",
  ferias: "Férias",
  extra: "Extra",
  extra_externo: "Extra externo",
  feriado_trabalhado: "Feriado trabalhado",
  troca: "Troca de plantão",
  aviso_previo: "Aviso prévio",
  advertencia: "Advertência",
  suspensao: "Suspensão",
  anotacao: "Anotação (sem efeito)",
};
