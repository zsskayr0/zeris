// Pessoas, vínculos e vigências (F1, fatia 1).
//
// PROVISÓRIO: o contrato do Backend ainda não existe. Estes tipos e caminhos são o rascunho do Frontend para
// montar as telas sobre o fetch falso (teste/pessoas-ficticias.ts). Quando o contrato chegar, este arquivo passa a
// reexportar os tipos gerados (schema.d.ts) e a usar o `api` tipado; as telas só importam daqui.
import { queryOptions } from "@tanstack/react-query";
import { ErroApi, ErroDeRede } from "./cliente";

export type TipoVinculo = "clt" | "informal" | "contrato" | "externo_extra";
export type Situacao = "ativo" | "desligado" | "desconhecida";
export type Visao = "equipe_atual" | "externos" | "desligados" | "todos";
export type TipoEscala = "plantao_12x36" | "expediente_5x2" | "jornada_programada";

export type Ref = { id: string; nome: string };
export type Cargo = { id: string; nome: string; salario_centavos: number | null };
export type Equipe = { id: string; codigo: string; turno: "D" | "N"; inicio: string; fim: string; ancora: string };

/** Mudança agendada (data futura), mostrada como chip na célula. */
export type Agendada = { campo: "cargo" | "escala" | "salario"; valor: string; a_partir_de: string };

export type PessoaLinha = {
  id: string;
  nome: string;
  apelido: string | null;
  situacao: Situacao;
  vinculo: { id: string; tipo: TipoVinculo; inicio: string | null; encerramento: string | null; numero: number } | null;
  cargo: Ref | null;
  equipe: { id: string; codigo: string; turno: "D" | "N" } | null;
  telefone: string | null;
  nascimento: string | null;
  /** Mascarado (`•••.•••.•12-34`) ou ausente para quem não pode ver; o valor só vem por `revelar`. */
  cpf_mascarado: string | null;
  agendadas: Agendada[];
};

export type Vigencia<T> = { id: string; inicio: string; fim: string | null; valor: T };
export type Escala = { tipo: TipoEscala; equipe: { id: string; codigo: string; turno: "D" | "N" } | null };

export type Vinculo = {
  id: string;
  tipo: TipoVinculo;
  numero: number;
  inicio: string | null;
  encerramento: string | null;
  encerramento_desconhecido: boolean;
  motivo_encerramento: string | null;
  matricula: string | null;
  cargo: Vigencia<Ref>[];
  escala: Vigencia<Escala>[];
  salario_excecao: Vigencia<{ valor_centavos: number; motivo: string | null }>[];
  /** Salário efetivo hoje (exceção individual vigente, senão o do cargo); ausente para quem não vê remuneração. */
  salario_efetivo: { valor_centavos: number; origem: "cargo" | "individual" } | null;
};

export type EventoHistorico = {
  id: string;
  /** Data do fato. */
  data: string;
  /** Momento do registro (UTC). */
  registrado_em: string;
  acao: "criacao" | "mudanca" | "correcao" | "desligamento" | "readmissao" | "agendada";
  campo: string;
  antes: string | null;
  depois: string | null;
  usuario: string;
  motivo: string | null;
};

export type CampoA = "nome" | "nome_social" | "apelido" | "telefone" | "email" | "endereco" | "rg" | "nascimento" | "observacao";

export type PessoaPerfil = {
  id: string;
  versao: number;
  nome: string;
  nome_social: string | null;
  apelido: string | null;
  nascimento: string | null;
  cpf_mascarado: string | null;
  rg: string | null;
  telefone: string | null;
  email: string | null;
  endereco: string | null;
  banco: { banco: string; agencia: string; conta: string; pix: string | null } | null;
  observacao: string | null;
  situacao: Situacao;
  vinculos: Vinculo[];
  historico: EventoHistorico[];
};

export type Candidato = {
  id: string;
  nome: string;
  situacao: Situacao;
  encerramento: string | null;
  ultimo_cargo: string | null;
  ultimo_tipo: TipoVinculo | null;
  /** Para pré-preencher o novo vínculo na readmissão. */
  ultimo_cargo_id: string | null;
  ultima_equipe_id: string | null;
};

export type NovaPessoa = {
  nome: string;
  cpf: string | null;
  tipo: TipoVinculo;
  inicio: string | null;
  cargo_id: string | null;
  equipe_id: string | null;
  tipo_escala: TipoEscala | null;
  telefone: string | null;
  /** Obrigatória no `contrato` (fisioterapia, nutrição…). */
  especialidade: string | null;
};

/** Readmissão: o novo vínculo; se o anterior ficou sem data de encerramento, a data (ou `null` = desconhecida). */
export type Readmissao = Omit<NovaPessoa, "nome" | "cpf" | "telefone"> & { encerramento_anterior?: string | null };

export type MudancaVigencia = {
  valor: string;
  a_partir_de: string;
  tipo: "mudanca" | "correcao";
  motivo: string | null;
};

export type FiltrosPessoas = {
  visao: Visao;
  em?: string | undefined;
  busca?: string | undefined;
  vinculo?: TipoVinculo[] | undefined;
  equipe?: string[] | undefined;
  situacao?: Situacao[] | undefined;
};

/** Conflito por campo (409): alguém alterou antes. */
export type Conflito = { campo: CampoA; valor_atual: string | null; alterado_por: string; alterado_em: string; versao: number };

async function requisitar<T>(metodo: string, caminho: string, corpo?: unknown, cabecalhos?: Record<string, string>): Promise<T> {
  let r: Response;
  try {
    r = await globalThis.fetch(new URL(caminho, globalThis.location?.origin ?? "http://localhost"), {
      method: metodo,
      credentials: "same-origin",
      headers: corpo === undefined ? cabecalhos : { "Content-Type": "application/json", ...cabecalhos },
      body: corpo === undefined ? undefined : JSON.stringify(corpo),
    });
  } catch {
    throw new ErroDeRede();
  }
  const texto = r.status === 204 ? "" : await r.text();
  const dado = texto ? (JSON.parse(texto) as unknown) : undefined;
  if (r.ok) return dado as T;
  const e = (dado ?? {}) as { erro?: string; mensagem?: string };
  const erro = new ErroApi(r.status, e.erro ?? "desconhecido", e.mensagem ?? `O servidor respondeu ${r.status}.`);
  (erro as ErroApi & { corpo?: unknown }).corpo = dado;
  throw erro;
}

export function corpoDoErro<T>(e: unknown): T | undefined {
  return (e as { corpo?: T } | null)?.corpo;
}

function parametros(f: FiltrosPessoas): string {
  const p = new URLSearchParams({ visao: f.visao });
  if (f.em) p.set("em", f.em);
  if (f.busca) p.set("busca", f.busca);
  for (const v of f.vinculo ?? []) p.append("vinculo", v);
  for (const v of f.equipe ?? []) p.append("equipe", v);
  for (const v of f.situacao ?? []) p.append("situacao", v);
  return p.toString();
}

export const chavesPessoas = {
  todas: ["pessoas"] as const,
  lista: (f: FiltrosPessoas) => ["pessoas", "lista", f] as const,
  perfil: (id: string) => ["pessoas", "perfil", id] as const,
  cargos: ["cargos"] as const,
  equipes: ["equipes"] as const,
};

export function consultaPessoas(f: FiltrosPessoas) {
  return queryOptions({
    queryKey: chavesPessoas.lista(f),
    queryFn: () => requisitar<PessoaLinha[]>("GET", `/api/v1/pessoas?${parametros(f)}`),
    placeholderData: (anterior) => anterior,
  });
}

export function consultaPessoa(id: string) {
  return queryOptions({
    queryKey: chavesPessoas.perfil(id),
    queryFn: () => requisitar<PessoaPerfil>("GET", `/api/v1/pessoas/${encodeURIComponent(id)}`),
  });
}

export const consultaCargos = queryOptions({
  queryKey: chavesPessoas.cargos,
  queryFn: () => requisitar<Cargo[]>("GET", "/api/v1/cargos"),
  staleTime: 60_000,
});

export const consultaEquipes = queryOptions({
  queryKey: chavesPessoas.equipes,
  queryFn: () => requisitar<Equipe[]>("GET", "/api/v1/equipes"),
  staleTime: 60_000,
});

export function buscarReadmissao(termo: string) {
  return requisitar<Candidato[]>("GET", `/api/v1/pessoas/readmissao?${new URLSearchParams({ busca: termo })}`);
}

export function criarPessoa(p: NovaPessoa, chaveIdempotencia: string) {
  return requisitar<{ id: string }>("POST", "/api/v1/pessoas", p, { "Idempotency-Key": chaveIdempotencia });
}

export function readmitir(id: string, v: Readmissao, chaveIdempotencia: string) {
  return requisitar<{ id: string }>("POST", `/api/v1/pessoas/${encodeURIComponent(id)}/readmitir`, v, {
    "Idempotency-Key": chaveIdempotencia,
  });
}

/** Campo classe A: comparar e gravar com a versão lida (409 com `Conflito` se outra pessoa alterou antes). */
export function alterarCampo(id: string, campo: CampoA, valor: string | null, versao: number) {
  return requisitar<{ versao: number }>("PATCH", `/api/v1/pessoas/${encodeURIComponent(id)}`, { campo, valor, versao });
}

/** Campo classe B (cargo, escala, salário individual). */
export function mudarVigencia(vinculoId: string, campo: "cargo" | "escala" | "salario", m: MudancaVigencia) {
  return requisitar<void>("POST", `/api/v1/vinculos/${encodeURIComponent(vinculoId)}/${campo}`, m);
}

export function desligar(vinculoId: string, data: string, motivo: string) {
  return requisitar<void>("POST", `/api/v1/vinculos/${encodeURIComponent(vinculoId)}/desligar`, { data, motivo });
}

/** Revela o CPF completo; o servidor registra o acesso em `acesso_sensivel`. */
export function revelarCpf(id: string) {
  return requisitar<{ cpf: string }>("POST", `/api/v1/pessoas/${encodeURIComponent(id)}/revelar`, { campo: "cpf" });
}

export const ROTULO_VINCULO: Record<TipoVinculo, string> = {
  clt: "CLT",
  informal: "Informal",
  contrato: "Contrato",
  externo_extra: "Externo",
};

export const ROTULO_SITUACAO: Record<Situacao, string> = {
  ativo: "Ativo",
  desligado: "Desligado",
  desconhecida: "Desconhecida",
};

export const ROTULO_VISAO: Record<Visao, string> = {
  equipe_atual: "Equipe atual",
  externos: "Externos",
  desligados: "Desligados",
  todos: "Todos",
};

export const ROTULO_ESCALA: Record<TipoEscala, string> = {
  plantao_12x36: "Plantão 12x36",
  expediente_5x2: "Expediente 5x2",
  jornada_programada: "Jornada programada",
};
