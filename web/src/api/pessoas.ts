// Pessoas, vínculos, vigências e cadastros (F1, fatia 1), sobre o contrato gerado (schema.d.ts).
// Nenhum tipo de API é escrito à mão: os nomes abaixo são apelidos dos esquemas gerados; as telas só importam daqui.
import { queryOptions } from "@tanstack/react-query";
import { api, chamar, type Esquemas } from "./cliente";

export type TipoVinculo = Esquemas["TipoVinculo"];
export type Situacao = Esquemas["Situacao"];
export type Visao = Esquemas["Visao"];
export type TipoEscala = Esquemas["TipoEscala"];
export type Turno = Esquemas["Turno"];
export type TipoAlteracao = Esquemas["TipoAlteracao"];

export type Cargo = Esquemas["CargoVista"];
export type Equipe = Esquemas["EquipeVista"];
export type RefCargo = Esquemas["RefCargo"];
export type RefEquipe = Esquemas["RefEquipe"];
export type Agendada = Esquemas["Agendada"];
export type PessoaLinha = Esquemas["PessoaLinha"];
export type PessoaPerfil = Esquemas["PessoaPerfil"];
export type Vinculo = Esquemas["VinculoVista"];
export type Escala = Esquemas["Escala"];
export type ValorEscala = Esquemas["ValorEscala"];
export type LinhaCargo = Esquemas["LinhaCargo"];
export type LinhaEscala = Esquemas["LinhaEscala"];
export type LinhaSalario = Esquemas["LinhaSalario"];
export type EventoHistorico = Esquemas["EventoHistorico"];
export type CampoPessoa = Esquemas["CampoPessoa"];
export type Conflito = Esquemas["ConflitoCampo"];
export type Candidato = Esquemas["Candidato"];
export type NovaPessoa = Esquemas["NovaPessoa"];
export type Readmissao = Esquemas["Readmissao"];
export type Desligamento = Esquemas["Desligamento"];
export type Revelado = Esquemas["Revelado"];
export type NovoCargo = Esquemas["NovoCargo"];
export type AlteracaoCargo = Esquemas["AlteracaoCargo"];
export type AlteracaoSalario = Esquemas["AlteracaoSalario"];
export type NovaEquipe = Esquemas["NovaEquipe"];
export type AlteracaoEquipe = Esquemas["AlteracaoEquipe"];
export type AlteracaoAncora = Esquemas["AlteracaoAncora"];

/** Os três campos com vigência do vínculo e o corpo que cada um aceita. */
export type CampoVigencia = "cargo" | "escala" | "salario";
export type MudancaVigencia = {
  cargo: Esquemas["AlteracaoCargoVinculo"];
  escala: Esquemas["AlteracaoEscalaVinculo"];
  salario: Esquemas["AlteracaoSalario"];
};

export type FiltrosPessoas = {
  visao: Visao;
  em?: string | undefined;
  busca?: string | undefined;
  vinculo?: TipoVinculo[] | undefined;
  equipe?: string[] | undefined;
  situacao?: Situacao[] | undefined;
};

export const chavesPessoas = {
  todas: ["pessoas"] as const,
  lista: (f: FiltrosPessoas) => ["pessoas", "lista", f] as const,
  perfil: (id: string) => ["pessoas", "perfil", id] as const,
  cargos: ["cargos"] as const,
  equipes: ["equipes"] as const,
};

/** Tira as chaves vazias: a query string só leva o que foi escolhido. */
function semVazios(f: FiltrosPessoas) {
  return {
    visao: f.visao,
    ...(f.em ? { em: f.em } : {}),
    ...(f.busca ? { busca: f.busca } : {}),
    ...(f.vinculo?.length ? { vinculo: f.vinculo } : {}),
    ...(f.equipe?.length ? { equipe: f.equipe } : {}),
    ...(f.situacao?.length ? { situacao: f.situacao } : {}),
  };
}

export function consultaPessoas(f: FiltrosPessoas) {
  return queryOptions({
    queryKey: chavesPessoas.lista(f),
    queryFn: () => chamar(api.GET("/api/v1/pessoas", { params: { query: semVazios(f) } })),
    placeholderData: (anterior) => anterior,
  });
}

/**
 * A equipe de hoje para escolher alguém (documento, líder, cadastro): quem está ativo e quem está afastado.
 * "Ativos" já não traz o afastado, mas ele continua sendo gente da equipe (um atestado, uma volta).
 */
export function consultaEquipeDeHoje() {
  return queryOptions({
    queryKey: [...chavesPessoas.todas, "lista", "equipe-e-afastados"] as const,
    queryFn: async () => {
      const [ativos, afastados] = await Promise.all([
        chamar(api.GET("/api/v1/pessoas", { params: { query: { visao: "equipe_atual" } } })),
        chamar(api.GET("/api/v1/pessoas", { params: { query: { visao: "afastados" } } })),
      ]);
      const porId = new Map([...ativos, ...afastados].map((l) => [l.id, l]));
      return [...porId.values()].sort((a, b) => a.nome.localeCompare(b.nome, "pt-BR"));
    },
    staleTime: 60_000,
  });
}

export function consultaPessoa(id: string) {
  return queryOptions({
    queryKey: chavesPessoas.perfil(id),
    queryFn: () => chamar(api.GET("/api/v1/pessoas/{id}", { params: { path: { id } } })),
  });
}

export const consultaCargos = queryOptions({
  queryKey: chavesPessoas.cargos,
  queryFn: () => chamar(api.GET("/api/v1/cargos")),
  staleTime: 60_000,
});

export const consultaEquipes = queryOptions({
  queryKey: chavesPessoas.equipes,
  queryFn: () => chamar(api.GET("/api/v1/equipes")),
  staleTime: 60_000,
});

/** POST para o CPF não ir na URL. */
export function buscarReadmissao(busca: string) {
  return chamar(api.POST("/api/v1/pessoas/readmissao/busca", { body: { busca } }));
}

/** Próxima matrícula livre, sugerida no cadastro e na readmissão. Sempre fresca: outra pessoa pode ter sido cadastrada. */
export const consultaMatriculaSugerida = queryOptions({
  queryKey: ["pessoas", "matricula-sugerida"] as const,
  queryFn: () => chamar(api.GET("/api/v1/matriculas/sugestao")),
  staleTime: 0,
});

export function criarPessoa(p: NovaPessoa, chaveIdempotencia: string) {
  return chamar(
    api.POST("/api/v1/pessoas", {
      body: p,
      params: { header: { "Idempotency-Key": chaveIdempotencia } },
    }),
  );
}

export function readmitir(id: string, v: Readmissao, chaveIdempotencia: string) {
  return chamar(
    api.POST("/api/v1/pessoas/{id}/readmitir", {
      body: v,
      params: {
        path: { id },
        header: { "Idempotency-Key": chaveIdempotencia },
      },
    }),
  );
}

/** Campo classe A: comparar e gravar com a versão lida (409 `conflito_campo` se outra pessoa alterou o campo). */
export function alterarCampo(id: string, campo: CampoPessoa, valor: string | null, versao: number) {
  return chamar(
    api.PATCH("/api/v1/pessoas/{id}", {
      params: { path: { id } },
      body: { campo, valor, versao },
    }),
  );
}

/** Campo classe B (cargo, escala, salário individual). Devolve o perfil já atualizado. */
export function mudarVigencia<C extends CampoVigencia>(vinculoId: string, campo: C, corpo: MudancaVigencia[C]) {
  const params = { path: { id: vinculoId } };
  if (campo === "cargo")
    return chamar(
      api.POST("/api/v1/vinculos/{id}/cargo", {
        params,
        body: corpo as MudancaVigencia["cargo"],
      }),
    );
  if (campo === "escala")
    return chamar(
      api.POST("/api/v1/vinculos/{id}/escala", {
        params,
        body: corpo as MudancaVigencia["escala"],
      }),
    );
  return chamar(
    api.POST("/api/v1/vinculos/{id}/salario", {
      params,
      body: corpo as MudancaVigencia["salario"],
    }),
  );
}

/** Correção da matrícula de um vínculo (só Direção, com motivo; fica no histórico). Devolve o perfil. */
export function corrigirMatricula(vinculoId: string, c: Esquemas["CorrecaoMatricula"]) {
  return chamar(api.PATCH("/api/v1/vinculos/{id}/matricula", { params: { path: { id: vinculoId } }, body: c }));
}

/** Correção da data de admissão: as primeiras linhas (cargo, equipe, salário, departamento) e a experiência andam junto. */
export function corrigirAdmissao(vinculoId: string, c: Esquemas["CorrecaoAdmissao"]) {
  return chamar(api.POST("/api/v1/vinculos/{id}/admissao", { params: { path: { id: vinculoId } }, body: c }));
}

export function desligar(vinculoId: string, d: Desligamento) {
  return chamar(
    api.POST("/api/v1/vinculos/{id}/desligar", {
      params: { path: { id: vinculoId } },
      body: d,
    }),
  );
}

/** Revela o CPF (11 dígitos) ou os dados bancários; o servidor registra o acesso em `acesso_sensivel`. */
export function revelar(id: string, campo: Esquemas["CampoRevelar"]) {
  return chamar(
    api.POST("/api/v1/pessoas/{id}/revelar", {
      params: { path: { id } },
      body: { campo },
    }),
  );
}

// Cadastros (Configurações › Instituição, só Direção).
export function criarCargo(c: NovoCargo) {
  return chamar(api.POST("/api/v1/cargos", { body: c }));
}
export function alterarCargo(id: string, c: AlteracaoCargo) {
  return chamar(api.PATCH("/api/v1/cargos/{id}", { params: { path: { id } }, body: c }));
}
export function mudarSalarioCargo(id: string, s: AlteracaoSalario) {
  return chamar(
    api.POST("/api/v1/cargos/{id}/salario", {
      params: { path: { id } },
      body: s,
    }),
  );
}
export function criarEquipe(e: NovaEquipe) {
  return chamar(api.POST("/api/v1/equipes", { body: e }));
}
export function alterarEquipe(id: string, e: AlteracaoEquipe) {
  return chamar(api.PATCH("/api/v1/equipes/{id}", { params: { path: { id } }, body: e }));
}
export function mudarAncora(id: string, a: AlteracaoAncora) {
  return chamar(
    api.POST("/api/v1/equipes/{id}/ancora", {
      params: { path: { id } },
      body: a,
    }),
  );
}

export const ROTULO_VINCULO: Record<TipoVinculo, string> = {
  clt: "CLT",
  informal: "Informal",
  contrato: "Contrato",
  externo_extra: "Externo",
};

export const ROTULO_SITUACAO: Record<Situacao, string> = {
  ativo: "Ativo",
  afastado: "Afastado",
  desligado: "Desligado",
  desconhecida: "Desconhecida",
};

export const ROTULO_VISAO: Record<Visao, string> = {
  equipe_atual: "Ativos",
  afastados: "Afastados",
  externos: "Externos",
  desligados: "Desligados",
  todos: "Todos",
};

export const ROTULO_ESCALA: Record<TipoEscala, string> = {
  plantao_12x36: "Plantão 12x36",
  expediente_5x2: "Expediente 5x2",
  jornada_programada: "Jornada programada",
};

export const ROTULO_TURNO: Record<Turno, string> = {
  D: "diurno",
  N: "noturno",
};

/** Série do vínculo que aceita um período retroativo. */
export type SerieComPeriodo = "cargo" | "escala" | "departamento" | "salario";
export type CorpoPeriodo = {
  cargo: Esquemas["PeriodoCargoVinculo"];
  escala: Esquemas["PeriodoEscalaVinculo"];
  departamento: Esquemas["PeriodoDepartamentoVinculo"];
  salario: Esquemas["PeriodoSalario"];
};

/** Lança "foi X de tal dia a tal dia" numa chamada só (grava como correção). Devolve o perfil atualizado. */
export function lancarPeriodo<S extends SerieComPeriodo>(vinculoId: string, serie: S, corpo: CorpoPeriodo[S]) {
  const params = { path: { id: vinculoId } };
  if (serie === "cargo") return chamar(api.POST("/api/v1/vinculos/{id}/cargo/periodo", { params, body: corpo as CorpoPeriodo["cargo"] }));
  if (serie === "escala") return chamar(api.POST("/api/v1/vinculos/{id}/escala/periodo", { params, body: corpo as CorpoPeriodo["escala"] }));
  if (serie === "departamento") return chamar(api.POST("/api/v1/vinculos/{id}/departamento/periodo", { params, body: corpo as CorpoPeriodo["departamento"] }));
  return chamar(api.POST("/api/v1/vinculos/{id}/salario/periodo", { params, body: corpo as CorpoPeriodo["salario"] }));
}
