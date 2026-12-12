// Ficha completa (F1, fatia 1b, D29), sobre o contrato gerado (schema.d.ts, commit 1bfaaaa do Backend).
// Como em pessoas.ts: nenhum tipo de API escrito à mão; os nomes abaixo são apelidos dos esquemas gerados.
import { queryOptions } from "@tanstack/react-query";
import { api, chamar, type Esquemas } from "./cliente";

export type Uf = Esquemas["Uf"];
export type Genero = Esquemas["Genero"];
export type EstadoCivil = Esquemas["EstadoCivil"];
export type Escolaridade = Esquemas["Escolaridade"];
export type CorRaca = Esquemas["CorRaca"];
export type CategoriaCnh = Esquemas["CategoriaCnh"];
export type TipoConta = Esquemas["TipoConta"];
export type TipoChavePix = Esquemas["TipoChavePix"];
export type RelacaoDependente = Esquemas["RelacaoDependente"];
export type SituacaoContribuicao = Esquemas["SituacaoContribuicao"];
export type TipoBeneficio = Esquemas["TipoBeneficio"];
export type TipoAdicional = Esquemas["TipoAdicional"];
export type EfeitoOcorrencia = Esquemas["EfeitoOcorrencia"];
export type ClasseSensibilidade = Esquemas["ClasseSensibilidade"];

// Listas de domínio: o código vai para a API; o rótulo fica aqui, como em ROTULO_VINCULO (os mesmos de GET /listas).
// O `satisfies` faz o build quebrar se o servidor mudar um código.
export const ROTULO_UF = {
  AC: "Acre",
  AL: "Alagoas",
  AP: "Amapá",
  AM: "Amazonas",
  BA: "Bahia",
  CE: "Ceará",
  DF: "Distrito Federal",
  ES: "Espírito Santo",
  GO: "Goiás",
  MA: "Maranhão",
  MT: "Mato Grosso",
  MS: "Mato Grosso do Sul",
  MG: "Minas Gerais",
  PA: "Pará",
  PB: "Paraíba",
  PR: "Paraná",
  PE: "Pernambuco",
  PI: "Piauí",
  RJ: "Rio de Janeiro",
  RN: "Rio Grande do Norte",
  RS: "Rio Grande do Sul",
  RO: "Rondônia",
  RR: "Roraima",
  SC: "Santa Catarina",
  SP: "São Paulo",
  SE: "Sergipe",
  TO: "Tocantins",
} as const satisfies Record<Uf, string>;

export const ROTULO_GENERO = { feminino: "Feminino", masculino: "Masculino", outro: "Outro", nao_informado: "Prefere não informar" } as const satisfies Record<Genero, string>;

export const ROTULO_ESTADO_CIVIL = {
  solteiro: "Solteiro(a)",
  casado: "Casado(a)",
  divorciado: "Divorciado(a)",
  separado: "Separado(a) judicialmente",
  viuvo: "Viúvo(a)",
} as const satisfies Record<EstadoCivil, string>;

/** Grau de instrução do eSocial (códigos 01 a 12; a fonte é citada pelo Backend em zeris_dominio::ficha). */
export const ROTULO_ESCOLARIDADE = {
  "01": "Analfabeto",
  "02": "Até o 5º ano incompleto do ensino fundamental",
  "03": "5º ano completo do ensino fundamental",
  "04": "Do 6º ao 9º ano incompleto do ensino fundamental",
  "05": "Ensino fundamental completo",
  "06": "Ensino médio incompleto",
  "07": "Ensino médio completo",
  "08": "Educação superior incompleta",
  "09": "Educação superior completa",
  "10": "Pós-graduação completa",
  "11": "Mestrado completo",
  "12": "Doutorado completo",
} as const satisfies Record<Escolaridade, string>;

export const ROTULO_COR_RACA = {
  branca: "Branca",
  preta: "Preta",
  parda: "Parda",
  amarela: "Amarela",
  indigena: "Indígena",
  nao_informado: "Não informado",
} as const satisfies Record<CorRaca, string>;

export const ROTULO_CNH = {
  ACC: "ACC (ciclomotor)",
  A: "A",
  B: "B",
  C: "C",
  D: "D",
  E: "E",
  AB: "AB",
  AC: "AC",
  AD: "AD",
  AE: "AE",
} as const satisfies Record<CategoriaCnh, string>;

export const ROTULO_TIPO_CONTA = { corrente: "Conta corrente", poupanca: "Conta poupança", salario: "Conta salário" } as const satisfies Record<TipoConta, string>;

export const ROTULO_PIX = { cpf: "CPF", telefone: "Telefone", email: "E-mail", aleatoria: "Chave aleatória" } as const satisfies Record<TipoChavePix, string>;

export const ROTULO_RELACAO = { filho: "Filho(a)", conjuge: "Cônjuge", outro: "Outro" } as const satisfies Record<RelacaoDependente, string>;

/** Só o que a casa informa [PENDENTE: regra de contribuição sindical, D29]. */
export const ROTULO_CONTRIBUICAO = { autorizada: "Autorizada", nao_autorizada: "Não autorizada", nao_informado: "Não informado" } as const satisfies Record<SituacaoContribuicao, string>;

export const ROTULO_BENEFICIO = { va: "Vale-alimentação", vt: "Vale-transporte", outro: "Outro" } as const satisfies Record<TipoBeneficio, string>;

/** Só registro [PENDENTE: o cálculo de cada adicional fica para a F3, verificado com fonte apropriada]. */
export const ROTULO_ADICIONAL = {
  insalubridade: "Insalubridade",
  quinquenio: "Quinquênio",
  salario_familia: "Salário-família",
  adiantamento: "Elegível a adiantamento",
} as const satisfies Record<TipoAdicional, string>;

/** País de nascimento: o servidor guarda o nome (texto). Brasil primeiro; os demais em ordem alfabética. */
export const PAISES = [
  "Brasil",
  "Angola",
  "Argentina",
  "Bolívia",
  "Cabo Verde",
  "Chile",
  "China",
  "Colômbia",
  "Cuba",
  "Equador",
  "Espanha",
  "Estados Unidos",
  "França",
  "Guiné-Bissau",
  "Haiti",
  "Itália",
  "Japão",
  "Moçambique",
  "Paraguai",
  "Peru",
  "Portugal",
  "República Dominicana",
  "Senegal",
  "Síria",
  "Uruguai",
  "Venezuela",
] as const;

/** Opções do seletor a partir de um mapa de rótulos. */
export function opcoesDe<K extends string>(m: Record<K, string>, descricaoPeloCodigo = false) {
  return (Object.keys(m) as K[]).map((k) => ({ valor: k, rotulo: m[k], ...(descricaoPeloCodigo ? { descricao: k } : {}) }));
}

export type Ref = { id: string; nome: string };
export type Identificacao = Esquemas["Identificacao"];
export type Formacao = Esquemas["Formacao"];
export type DocumentosTrabalho = Esquemas["DocumentosTrabalho"];
export type EnderecoEstruturado = Esquemas["EnderecoEstruturado"];
export type ContatoExtra = Esquemas["ContatoExtra"];
export type SensivelInformado = Esquemas["SensivelInformado"];
export type DadosSensiveis = Esquemas["DadosSensiveis"];
export type Pendencia = Esquemas["Pendencia"];
export type ContatoEmergencia = Esquemas["ContatoEmergencia"];
export type DadosContato = Esquemas["DadosContato"];
export type Dependente = Esquemas["Dependente"];
export type DadosDependente = Esquemas["DadosDependente"];
export type Contribuicao = Esquemas["Contribuicao"];
export type LinhaDepartamento = Esquemas["LinhaDepartamento"];
export type Prorrogacao = Esquemas["Prorrogacao"];
export type Experiencia = Esquemas["ExperienciaVista"];
export type Beneficio = Esquemas["BeneficioVista"];
export type DadosBeneficio = Esquemas["DadosBeneficio"];
export type Adicional = Esquemas["AdicionalVista"];
export type DadosAdicional = Esquemas["DadosAdicional"];
export type DadosFerias = Esquemas["DadosFerias"];
export type Ocorrencia = Esquemas["OcorrenciaVista"];
export type DadosOcorrencia = Esquemas["DadosOcorrencia"];
export type TipoOcorrencia = Esquemas["OcorrenciaTipoVista"];
export type CategoriaDocumento = Esquemas["CategoriaVista"];
export type VersaoDocumento = Esquemas["VersaoDocumento"];
export type Documento = Esquemas["DocumentoVista"];
export type NovoDocumento = Esquemas["NovoDocumento"];
export type Departamento = Esquemas["DepartamentoVista"];
export type Sindicato = Esquemas["SindicatoVista"];
export type Visibilidade = Esquemas["Visibilidade"];
export type CampoVinculo = Esquemas["CampoVinculo"];
export type ValorCampo = Esquemas["ValorCampo"];
/** O perfil e o vínculo da 1b já são os gerados; os nomes ficam para as telas da ficha. */
export type PerfilCompleto = Esquemas["PessoaPerfil"];
export type VinculoCompleto = Esquemas["VinculoVista"];
/** Campos da ficha no PATCH de pessoa: o mesmo `CampoPessoa`. */
export type CampoFicha = Esquemas["CampoPessoa"];

const caminho = (id: string) => ({ path: { id } });
const comChave = (id: string, chave: string) => ({ path: { id }, header: { "Idempotency-Key": chave } });

/** PATCH de pessoa com valor tipado (sim/não, número, lista). */
export const alterarCampoFicha = (pessoaId: string, campo: CampoFicha, valor: ValorCampo | null, versao: number) =>
  chamar(api.PATCH("/api/v1/pessoas/{id}", { params: caminho(pessoaId), body: { campo, valor, versao } }));
/** PATCH de vínculo (conflito por campo): devolve o perfil inteiro. */
export const alterarCampoVinculo = (vinculoId: string, campo: CampoVinculo, valor: ValorCampo | null, versao: number) =>
  chamar(api.PATCH("/api/v1/vinculos/{id}", { params: caminho(vinculoId), body: { campo, valor, versao } }));

/** Revela PIS, dados sensíveis ou CPF de dependente; o servidor registra o acesso. */
export const revelarFicha = (pessoaId: string, campo: "pis" | "sensivel" | "dependente_cpf", dependenteId?: string) =>
  chamar(
    api.POST("/api/v1/pessoas/{id}/revelar", {
      params: caminho(pessoaId),
      body: dependenteId ? { campo, dependente_id: dependenteId } : { campo },
    }),
  );

export const criarContato = (pessoaId: string, c: DadosContato, chave: string) =>
  chamar(api.POST("/api/v1/pessoas/{id}/contatos-emergencia", { params: comChave(pessoaId, chave), body: c }));
export const excluirContato = (id: string) => chamar(api.DELETE("/api/v1/contatos-emergencia/{id}", { params: caminho(id) }));
export const criarDependente = (pessoaId: string, d: DadosDependente, chave: string) =>
  chamar(api.POST("/api/v1/pessoas/{id}/dependentes", { params: comChave(pessoaId, chave), body: d }));
export const excluirDependente = (id: string) => chamar(api.DELETE("/api/v1/dependentes/{id}", { params: caminho(id) }));

export const definirExperiencia = (vinculoId: string, e: Esquemas["DadosExperiencia"]) =>
  chamar(api.PUT("/api/v1/vinculos/{id}/experiencia", { params: caminho(vinculoId), body: e }));
export const prorrogar = (vinculoId: string, p: Esquemas["NovaProrrogacao"], chave: string) =>
  chamar(api.POST("/api/v1/vinculos/{id}/experiencia/prorrogacoes", { params: comChave(vinculoId, chave), body: p }));
export const excluirProrrogacao = (id: string) => chamar(api.DELETE("/api/v1/prorrogacoes/{id}", { params: caminho(id) }));

export const criarBeneficio = (vinculoId: string, b: DadosBeneficio, chave: string) =>
  chamar(api.POST("/api/v1/vinculos/{id}/beneficios", { params: comChave(vinculoId, chave), body: b }));
/** Alterar manda o benefício inteiro (com `fim` para encerrar) e a versão lida. */
export const alterarBeneficio = (id: string, b: DadosBeneficio) => chamar(api.PATCH("/api/v1/beneficios/{id}", { params: caminho(id), body: b }));
export const excluirBeneficio = (id: string) => chamar(api.DELETE("/api/v1/beneficios/{id}", { params: caminho(id) }));

export const criarAdicional = (vinculoId: string, a: DadosAdicional, chave: string) =>
  chamar(api.POST("/api/v1/vinculos/{id}/adicionais", { params: comChave(vinculoId, chave), body: a }));
export const alterarAdicional = (id: string, a: DadosAdicional) => chamar(api.PATCH("/api/v1/adicionais/{id}", { params: caminho(id), body: a }));
export const excluirAdicional = (id: string) => chamar(api.DELETE("/api/v1/adicionais/{id}", { params: caminho(id) }));

export const criarOcorrencia = (vinculoId: string, o: DadosOcorrencia, chave: string) =>
  chamar(api.POST("/api/v1/vinculos/{id}/ocorrencias", { params: comChave(vinculoId, chave), body: o }));
export const excluirOcorrencia = (id: string) => chamar(api.DELETE("/api/v1/ocorrencias/{id}", { params: caminho(id) }));

/** Documento em dois passos (ADR 0003): os bytes vão para `/arquivos` e voltam como SHA-256 (reservado por 24 h); depois, o registro. */
export const enviarArquivo = (arquivo: Blob) =>
  chamar(
    api.POST("/api/v1/arquivos", {
      body: arquivo as unknown as number[],
      bodySerializer: (b) => b as unknown as BodyInit,
      headers: { "Content-Type": "application/octet-stream" },
    }),
  );
export const criarDocumento = (pessoaId: string, d: NovoDocumento, chave: string) =>
  chamar(api.POST("/api/v1/pessoas/{id}/documentos", { params: comChave(pessoaId, chave), body: d }));
export const documentoParaLixeira = (id: string, versao: number) =>
  chamar(api.POST("/api/v1/documentos/{id}/lixeira", { params: caminho(id), body: { versao } }));
export const urlDocumento = (id: string) => `/api/v1/documentos/${id}/arquivo`;

export const chavesFicha = {
  documentos: (pessoaId: string) => ["pessoas", "documentos", pessoaId] as const,
  categorias: ["documento-categorias"] as const,
  tiposOcorrencia: ["ocorrencia-tipos"] as const,
  departamentos: ["departamentos"] as const,
  sindicatos: ["sindicatos"] as const,
};
export const consultaDocumentos = (pessoaId: string) =>
  queryOptions({
    queryKey: chavesFicha.documentos(pessoaId),
    queryFn: () => chamar(api.GET("/api/v1/pessoas/{id}/documentos", { params: caminho(pessoaId) })),
  });
export type MunicipioVista = Esquemas["MunicipioVista"];
export type EnderecoCep = Esquemas["EnderecoCep"];
/** Endereço pelo CEP (o servidor consulta o ViaCEP; o navegador nunca fala com ele). */
export const buscarCep = (cep: string) => chamar(api.GET("/api/v1/cep/{cep}", { params: { path: { cep } } }));
/** Municípios da UF (até 20), pelo nome sem acento; sem termo, os primeiros da UF. */
export const consultaMunicipios = (uf: string, q: string) =>
  queryOptions({
    queryKey: ["municipios", uf, q.trim()] as const,
    queryFn: () => chamar(api.GET("/api/v1/municipios", { params: { query: { uf, ...(q.trim() ? { q: q.trim() } : {}) } } })),
    staleTime: 5 * 60_000,
  });
export const consultaCategorias = queryOptions({
  queryKey: chavesFicha.categorias,
  queryFn: () => chamar(api.GET("/api/v1/documento-categorias")),
  staleTime: 60_000,
});
export const consultaTiposOcorrencia = queryOptions({
  queryKey: chavesFicha.tiposOcorrencia,
  queryFn: () => chamar(api.GET("/api/v1/ocorrencia-tipos")),
  staleTime: 60_000,
});

// Cadastros da instituição (GET para todos; criar e alterar só Direção).
export const consultaDepartamentos = queryOptions({
  queryKey: chavesFicha.departamentos,
  queryFn: () => chamar(api.GET("/api/v1/departamentos")),
  staleTime: 60_000,
});
export const consultaSindicatos = queryOptions({
  queryKey: chavesFicha.sindicatos,
  queryFn: () => chamar(api.GET("/api/v1/sindicatos")),
  staleTime: 60_000,
});
export const criarDepartamento = (d: Esquemas["NovoDepartamento"]) => chamar(api.POST("/api/v1/departamentos", { body: d }));
export const alterarDepartamento = (id: string, d: Esquemas["AlteracaoDepartamento"]) =>
  chamar(api.PATCH("/api/v1/departamentos/{id}", { params: caminho(id), body: d }));
export const criarSindicato = (s: Esquemas["NovoSindicato"]) => chamar(api.POST("/api/v1/sindicatos", { body: s }));
export const alterarSindicato = (id: string, s: Esquemas["AlteracaoSindicato"]) =>
  chamar(api.PATCH("/api/v1/sindicatos/{id}", { params: caminho(id), body: s }));
export const mudarDepartamento = (vinculoId: string, m: Esquemas["AlteracaoDepartamentoVinculo"]) =>
  chamar(api.POST("/api/v1/vinculos/{id}/departamento", { params: caminho(vinculoId), body: m }));
