//! Rotas de pessoas, vínculos e cadastros (F1, fatia 1). As regras ficam em
//! [`crate::pessoas`] e [`crate::cadastros`]; aqui só HTTP e permissão.
//!
//! Leitura: qualquer papel (a sensibilidade corta os campos). Escrita de pessoas e vínculos:
//! Direção e Administrativo. Escrita de cargos e equipes: só Direção.

use axum::Json;
use axum::extract::{Path, Query, RawQuery, State};
use axum::http::{HeaderMap, StatusCode};
use serde::{Deserialize, Serialize};

use crate::auth::UsuarioSessao;
use crate::cadastros::{
    self, AlteracaoCargo, AlteracaoEquipe, CargoVista, EquipeVista, NovaEquipe, NovoCargo,
};
use crate::erro::{ConflitoCampo, CorpoErro, Erro};
use crate::http::{Autenticado, Estado};
use crate::idempotencia;
use crate::pessoas::{
    self, AlteracaoCampo, BuscaReadmissao, Candidato, Criado, Desligamento, FiltroLista, NovaPessoa,
    NovaVersao, PedidoRevelar, PessoaLinha, PessoaPerfil, Readmissao, Revelado, TipoAlteracao, TipoEscala,
    Turno, ValorVinculo,
};
use crate::pessoas::{Ajuste, ComoAlterar, CorrecaoAdmissao, Lacuna, SubstituicaoSerie, ValorLinha};
use crate::vigencias::Serie;

pub(crate) fn exigir_edicao(u: &UsuarioSessao) -> Result<(), Erro> {
    if u.papel.edita_dados() { Ok(()) } else { Err(Erro::Proibido) }
}

pub(crate) fn exigir_direcao(u: &UsuarioSessao) -> Result<(), Erro> {
    if u.papel.administra_plataforma() { Ok(()) } else { Err(Erro::Proibido) }
}

pub(crate) fn exigir_concessao(u: &UsuarioSessao) -> Result<(), Erro> {
    if u.capacidades.conceder_ajuste { Ok(()) } else { Err(Erro::Proibido) }
}

pub(crate) fn chave_idempotencia(h: &HeaderMap) -> Result<String, Erro> {
    h.get(idempotencia::CABECALHO)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
        .ok_or_else(|| Erro::Invalido("envie o cabeçalho Idempotency-Key".into()))
}

pub(crate) fn corpo_json<T: Serialize>(t: &T) -> Result<serde_json::Value, Erro> {
    serde_json::to_value(t).map_err(|e| Erro::interno(format!("serializar pedido: {e}")))
}

pub(crate) fn de_json<T: for<'de> Deserialize<'de>>(v: serde_json::Value) -> Result<T, Erro> {
    serde_json::from_value(v).map_err(|e| Erro::interno(format!("resposta guardada ilegível: {e}")))
}

// ---------- pessoas ----------

#[utoipa::path(get, path = "/api/v1/pessoas", tag = "pessoas",
    security(("sessao" = [])),
    params(
        ("visao" = Option<pessoas::Visao>, Query, description = "Visão de fábrica (padrão `equipe_atual`)"),
        ("em" = Option<String>, Query, description = "Situação em (AAAA-MM-DD; padrão hoje)"),
        ("busca" = Option<String>, Query, description = "Parte do nome, nome social ou apelido"),
        ("vinculo" = Option<Vec<zeris_dominio::TipoVinculo>>, Query, explode = true, description = "Tipo do vínculo principal (repita a chave)"),
        ("equipe" = Option<Vec<String>>, Query, explode = true, description = "Id da equipe na data (repita a chave)"),
        ("situacao" = Option<Vec<zeris_dominio::Situacao>>, Query, explode = true, description = "Situação na data (repita a chave)"),
    ),
    responses(
        (status = 200, description = "Uma linha por pessoa, em ordem de nome", body = [PessoaLinha]),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Troca de senha pendente", body = CorpoErro),
        (status = 422, description = "Filtro inválido", body = CorpoErro),
    ))]
pub async fn listar(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    RawQuery(query): RawQuery,
) -> Result<Json<Vec<PessoaLinha>>, Erro> {
    let filtro = FiltroLista::da_query(query.as_deref())?;
    let papel = usuario.papel;
    Ok(Json(estado.banco.ler(move |c| pessoas::listar(c, papel, &filtro)).await?))
}

#[utoipa::path(post, path = "/api/v1/pessoas", tag = "pessoas",
    security(("sessao" = [])),
    params(("Idempotency-Key" = String, Header, description = "Chave única por tentativa de criação (8 a 128 caracteres)")),
    request_body = NovaPessoa,
    responses(
        (status = 201, description = "Pessoa e vínculo criados (repetir a chave devolve o mesmo)", body = Criado),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 409, description = "`cpf_em_uso` (use a readmissão) ou `chave_reutilizada`", body = CorpoErro),
        (status = 422, description = "Campo obrigatório faltando para o tipo de vínculo, CPF inválido…", body = CorpoErro),
    ))]
pub async fn criar(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    cabecalhos: HeaderMap,
    Json(n): Json<NovaPessoa>,
) -> Result<(StatusCode, Json<Criado>), Erro> {
    exigir_edicao(&usuario)?;
    let chave = chave_idempotencia(&cabecalhos)?;
    let corpo = corpo_json(&n)?;
    let v = estado
        .banco
        .escrever(move |tx| {
            idempotencia::uma_vez(tx, &usuario.id, &chave, "POST /api/v1/pessoas", &corpo, |tx| {
                corpo_json(&pessoas::criar(tx, &usuario.id, &n, "ui")?)
            })
        })
        .await?;
    Ok((StatusCode::CREATED, Json(de_json(v)?)))
}

#[utoipa::path(post, path = "/api/v1/pessoas/readmissao/busca", tag = "pessoas",
    security(("sessao" = [])),
    request_body = BuscaReadmissao,
    responses(
        (status = 200, description = "Até 10 pessoas que batem com o nome ou o CPF (POST para o CPF não ir na URL)", body = [Candidato]),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
    ))]
pub async fn buscar_readmissao(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Json(b): Json<BuscaReadmissao>,
) -> Result<Json<Vec<Candidato>>, Erro> {
    exigir_edicao(&usuario)?;
    Ok(Json(estado.banco.ler(move |c| pessoas::buscar_readmissao(c, &b.busca)).await?))
}

#[utoipa::path(get, path = "/api/v1/pessoas/{id}", tag = "pessoas",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id da pessoa")),
    responses(
        (status = 200, description = "Dados, vínculos com vigências (inclusive agendadas) e histórico", body = PessoaPerfil),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Troca de senha pendente", body = CorpoErro),
        (status = 308, description = "Pessoa mesclada: `Location` aponta a sobrevivente (o `id` do perfil difere do pedido)"),
        (status = 404, description = "Pessoa inexistente", body = CorpoErro),
    ))]
pub async fn perfil(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
) -> Result<axum::response::Response, Erro> {
    use axum::response::IntoResponse;
    if let Some(r) = crate::rotas_lote::redirecionar_mesclada(&estado, &id).await? {
        return Ok(r);
    }
    let papel = usuario.papel;
    Ok(Json(estado.banco.ler(move |c| pessoas::perfil(c, papel, &id)).await?).into_response())
}

#[utoipa::path(patch, path = "/api/v1/pessoas/{id}", tag = "pessoas",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id da pessoa")),
    request_body = AlteracaoCampo,
    responses(
        (status = 200, description = "Gravado; devolve a versão nova", body = NovaVersao),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Pessoa inexistente", body = CorpoErro),
        (status = 409, description = "`conflito_campo`: outra pessoa alterou este campo depois da versão lida; ou `cpf_em_uso`", body = ConflitoCampo),
        (status = 422, description = "Valor inválido", body = CorpoErro),
    ))]
pub async fn alterar_campo(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(a): Json<AlteracaoCampo>,
) -> Result<Json<NovaVersao>, Erro> {
    exigir_edicao(&usuario)?;
    Ok(Json(estado.banco.escrever(move |tx| pessoas::alterar_campo(tx, &usuario.id, &id, &a)).await?))
}

#[utoipa::path(post, path = "/api/v1/pessoas/{id}/revelar", tag = "pessoas",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id da pessoa")),
    request_body = PedidoRevelar,
    responses(
        (status = 200, description = "Valor completo; o acesso fica registrado", body = Revelado),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "O papel não vê esta classe de dado", body = CorpoErro),
        (status = 404, description = "Pessoa inexistente", body = CorpoErro),
    ))]
pub async fn revelar(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(p): Json<PedidoRevelar>,
) -> Result<Json<Revelado>, Erro> {
    Ok(Json(
        estado.banco.escrever(move |tx| pessoas::revelar(tx, &usuario.id, usuario.papel, &id, &p)).await?,
    ))
}

#[utoipa::path(post, path = "/api/v1/pessoas/{id}/readmitir", tag = "pessoas",
    security(("sessao" = [])),
    params(
        ("id" = String, Path, description = "Id da pessoa"),
        ("Idempotency-Key" = String, Header, description = "Chave única por tentativa"),
    ),
    request_body = Readmissao,
    responses(
        (status = 201, description = "Vínculo novo criado", body = Criado),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Pessoa inexistente", body = CorpoErro),
        (status = 409, description = "`vinculo_aberto`: encerre o anterior (informe `encerrar_anterior`); `chave_reutilizada`", body = CorpoErro),
        (status = 422, description = "Dados do vínculo inválidos", body = CorpoErro),
    ))]
pub async fn readmitir(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    cabecalhos: HeaderMap,
    Json(r): Json<Readmissao>,
) -> Result<(StatusCode, Json<Criado>), Erro> {
    exigir_edicao(&usuario)?;
    let chave = chave_idempotencia(&cabecalhos)?;
    let corpo = serde_json::json!({ "pessoa": id, "pedido": corpo_json(&r)? });
    let v = estado
        .banco
        .escrever(move |tx| {
            idempotencia::uma_vez(
                tx,
                &usuario.id,
                &chave,
                "POST /api/v1/pessoas/{id}/readmitir",
                &corpo,
                |tx| corpo_json(&pessoas::readmitir(tx, &usuario.id, &id, &r, "ui")?),
            )
        })
        .await?;
    Ok((StatusCode::CREATED, Json(de_json(v)?)))
}

// ---------- vínculos (classe B e desligamento) ----------

#[utoipa::path(post, path = "/api/v1/vinculos/{id}/desligar", tag = "vínculos",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do vínculo")),
    request_body = Desligamento,
    responses(
        (status = 200, description = "Desligado; devolve o perfil atualizado", body = PessoaPerfil),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Vínculo inexistente", body = CorpoErro),
        (status = 409, description = "`vinculo_encerrado` ou `mudanca_agendada_depois`", body = CorpoErro),
        (status = 422, description = "Sem data, sem motivo ou antes da admissão", body = CorpoErro),
    ))]
pub async fn desligar(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(d): Json<Desligamento>,
) -> Result<Json<PessoaPerfil>, Erro> {
    exigir_edicao(&usuario)?;
    let papel = usuario.papel;
    Ok(Json(
        estado
            .banco
            .escrever(move |tx| {
                let pessoa = pessoas::desligar(tx, &usuario.id, &id, &d, "ui")?;
                pessoas::perfil(tx, papel, &pessoa)
            })
            .await?,
    ))
}

#[utoipa::path(post, path = "/api/v1/vinculos/{id}/admissao", tag = "vínculos",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do vínculo")),
    request_body = CorrecaoAdmissao,
    responses(
        (status = 200, description = "Admissão corrigida; as primeiras linhas de cargo, escala, salário e departamento acompanham; a matrícula não muda. Devolve o perfil", body = PessoaPerfil),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção", body = CorpoErro),
        (status = 404, description = "Vínculo inexistente", body = CorpoErro),
        (status = 409, description = "`conflito_campo`, `linha_engolida`, `ocorrencia_antes_da_admissao` ou `experiencia_antes_da_admissao`", body = CorpoErro),
        (status = 422, description = "Data inválida, vínculo externo, depois do encerramento ou antes do fim do vínculo anterior", body = CorpoErro),
    ))]
pub async fn corrigir_admissao(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(c): Json<CorrecaoAdmissao>,
) -> Result<Json<PessoaPerfil>, Erro> {
    exigir_direcao(&usuario)?;
    let papel = usuario.papel;
    Ok(Json(
        estado
            .banco
            .escrever(move |tx| {
                let pessoa = pessoas::corrigir_admissao(tx, &usuario.id, &id, &c)?;
                pessoas::perfil(tx, papel, &pessoa)
            })
            .await?,
    ))
}

/// Campo classe B: o motivo é obrigatório na correção de valor financeiro (salário).
#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct AlteracaoCargoVinculo {
    /// Id do cargo.
    pub valor: String,
    /// Cargo de confiança (vale para a linha nova, junto com o cargo).
    #[serde(default)]
    pub confianca: bool,
    pub a_partir_de: String,
    pub tipo: TipoAlteracao,
    #[serde(default)]
    pub motivo: Option<String>,
    /// `versoes.cargo` lida no perfil; se mudou, 409 `vigencia_alterada`.
    #[serde(default)]
    pub versao: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ValorEscala {
    pub tipo: TipoEscala,
    /// Só no plantão 12x36 (obrigatória nele).
    #[serde(default)]
    pub equipe_id: Option<String>,
    /// Fora do plantão.
    #[serde(default)]
    pub turno: Option<Turno>,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct AlteracaoEscalaVinculo {
    pub valor: ValorEscala,
    pub a_partir_de: String,
    pub tipo: TipoAlteracao,
    #[serde(default)]
    pub motivo: Option<String>,
    #[serde(default)]
    pub versao: Option<String>,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct AlteracaoElegibilidadeVinculo {
    /// `null` = nada registrado a partir da data.
    pub valor: Option<pessoas::Elegibilidade>,
    pub a_partir_de: String,
    pub tipo: TipoAlteracao,
    #[serde(default)]
    pub motivo: Option<String>,
    /// `versoes.elegibilidade` lida no perfil.
    #[serde(default)]
    pub versao: Option<String>,
}

#[utoipa::path(post, path = "/api/v1/vinculos/{id}/elegibilidade", tag = "vínculos",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do vínculo")),
    request_body = AlteracaoElegibilidadeVinculo,
    responses(
        (status = 200, description = "Gravado; devolve o perfil atualizado", body = PessoaPerfil),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Vínculo inexistente", body = CorpoErro),
        (status = 409, description = "`vigencia_alterada`", body = CorpoErro),
        (status = 422, description = "Passagens inválidas ou regra de vigência", body = CorpoErro),
    ))]
pub async fn alterar_elegibilidade_vinculo(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(a): Json<AlteracaoElegibilidadeVinculo>,
) -> Result<Json<PessoaPerfil>, Erro> {
    let comum = Comum { a_partir_de: a.a_partir_de, tipo: a.tipo, motivo: a.motivo, versao: a.versao };
    alterar_serie(estado, usuario, id, ValorVinculo::Elegibilidade(a.valor), comum).await
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct AlteracaoSalario {
    /// Centavos. `null` = sem valor a partir da data (no vínculo: volta a valer o do cargo).
    pub valor: Option<i64>,
    pub a_partir_de: String,
    pub tipo: TipoAlteracao,
    /// Obrigatório na correção.
    #[serde(default)]
    pub motivo: Option<String>,
    #[serde(default)]
    pub versao: Option<String>,
}

/// Parte comum dos corpos de alteração de série, já fora do JSON.
struct Comum {
    a_partir_de: String,
    tipo: TipoAlteracao,
    motivo: Option<String>,
    versao: Option<String>,
}

impl Comum {
    fn como(&self) -> ComoAlterar<'_> {
        ComoAlterar {
            a_partir_de: &self.a_partir_de,
            tipo: self.tipo,
            motivo: self.motivo.as_deref(),
            versao_vista: self.versao.as_deref(),
        }
    }
}

async fn alterar_serie(
    estado: Estado,
    usuario: UsuarioSessao,
    vinculo_id: String,
    valor: ValorVinculo,
    comum: Comum,
) -> Result<Json<PessoaPerfil>, Erro> {
    exigir_edicao(&usuario)?;
    let papel = usuario.papel;
    Ok(Json(
        estado
            .banco
            .escrever(move |tx| {
                let pessoa =
                    pessoas::alterar_serie_vinculo(tx, &usuario.id, &vinculo_id, valor, comum.como())?;
                pessoas::perfil(tx, papel, &pessoa)
            })
            .await?,
    ))
}

#[utoipa::path(post, path = "/api/v1/vinculos/{id}/cargo", tag = "vínculos",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do vínculo")),
    request_body = AlteracaoCargoVinculo,
    responses(
        (status = 200, description = "Gravado; devolve o perfil atualizado", body = PessoaPerfil),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Vínculo inexistente", body = CorpoErro),
        (status = 409, description = "`vigencia_alterada`: o histórico mudou desde a leitura", body = CorpoErro),
        (status = 422, description = "Mesmo valor, mudança na data de início da linha (use correção), buraco, fora do vínculo…", body = CorpoErro),
    ))]
pub async fn alterar_cargo_vinculo(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(a): Json<AlteracaoCargoVinculo>,
) -> Result<Json<PessoaPerfil>, Erro> {
    let comum = Comum { a_partir_de: a.a_partir_de, tipo: a.tipo, motivo: a.motivo, versao: a.versao };
    alterar_serie(estado, usuario, id, ValorVinculo::Cargo(Some((a.valor, a.confianca))), comum).await
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct AlteracaoDepartamentoVinculo {
    /// Id do departamento; `null` = sem departamento a partir da data.
    pub valor: Option<String>,
    pub a_partir_de: String,
    pub tipo: TipoAlteracao,
    #[serde(default)]
    pub motivo: Option<String>,
    /// `versoes.departamento` lida no perfil.
    #[serde(default)]
    pub versao: Option<String>,
}

#[utoipa::path(post, path = "/api/v1/vinculos/{id}/departamento", tag = "vínculos",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do vínculo")),
    request_body = AlteracaoDepartamentoVinculo,
    responses(
        (status = 200, description = "Gravado; devolve o perfil atualizado", body = PessoaPerfil),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Vínculo inexistente", body = CorpoErro),
        (status = 409, description = "`vigencia_alterada`", body = CorpoErro),
        (status = 422, description = "Departamento inexistente ou regra de vigência", body = CorpoErro),
    ))]
pub async fn alterar_departamento_vinculo(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(a): Json<AlteracaoDepartamentoVinculo>,
) -> Result<Json<PessoaPerfil>, Erro> {
    let comum = Comum { a_partir_de: a.a_partir_de, tipo: a.tipo, motivo: a.motivo, versao: a.versao };
    alterar_serie(estado, usuario, id, ValorVinculo::Departamento(a.valor), comum).await
}

#[utoipa::path(post, path = "/api/v1/vinculos/{id}/escala", tag = "vínculos",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do vínculo")),
    request_body = AlteracaoEscalaVinculo,
    responses(
        (status = 200, description = "Gravado; devolve o perfil atualizado", body = PessoaPerfil),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Vínculo inexistente", body = CorpoErro),
        (status = 409, description = "`vigencia_alterada`", body = CorpoErro),
        (status = 422, description = "Escala inválida ou regra de vigência", body = CorpoErro),
    ))]
pub async fn alterar_escala_vinculo(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(a): Json<AlteracaoEscalaVinculo>,
) -> Result<Json<PessoaPerfil>, Erro> {
    let valor = ValorVinculo::Escala(Some((a.valor.tipo, a.valor.equipe_id, a.valor.turno)));
    let comum = Comum { a_partir_de: a.a_partir_de, tipo: a.tipo, motivo: a.motivo, versao: a.versao };
    alterar_serie(estado, usuario, id, valor, comum).await
}

#[utoipa::path(post, path = "/api/v1/vinculos/{id}/salario", tag = "vínculos",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do vínculo")),
    request_body = AlteracaoSalario,
    responses(
        (status = 200, description = "Salário individual gravado; devolve o perfil atualizado", body = PessoaPerfil),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Vínculo inexistente", body = CorpoErro),
        (status = 409, description = "`vigencia_alterada`", body = CorpoErro),
        (status = 422, description = "Correção sem motivo, valor negativo ou regra de vigência", body = CorpoErro),
    ))]
pub async fn alterar_salario_vinculo(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(a): Json<AlteracaoSalario>,
) -> Result<Json<PessoaPerfil>, Erro> {
    let comum = Comum { a_partir_de: a.a_partir_de, tipo: a.tipo, motivo: a.motivo, versao: a.versao };
    alterar_serie(estado, usuario, id, ValorVinculo::Salario(a.valor), comum).await
}

/// Período retroativo numa série do vínculo (cargo, escala, departamento, salário individual):
/// "foi Auxiliar de 15/01/24 a 31/05/25". Grava como correção, com a mesma auditoria.
#[allow(clippy::too_many_arguments)]
async fn alterar_periodo(
    estado: Estado,
    usuario: UsuarioSessao,
    vinculo_id: String,
    valor: ValorVinculo,
    inicio: String,
    fim: Option<String>,
    motivo: Option<String>,
    versao: Option<String>,
) -> Result<Json<PessoaPerfil>, Erro> {
    exigir_edicao(&usuario)?;
    let papel = usuario.papel;
    Ok(Json(
        estado
            .banco
            .escrever(move |tx| {
                let como = pessoas::ComoPeriodo {
                    inicio: &inicio,
                    fim: fim.as_deref(),
                    motivo: motivo.as_deref(),
                    versao_vista: versao.as_deref(),
                };
                let pessoa = pessoas::alterar_periodo_vinculo(tx, &usuario.id, &vinculo_id, valor, como)?;
                pessoas::perfil(tx, papel, &pessoa)
            })
            .await?,
    ))
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct PeriodoCargoVinculo {
    /// Id do cargo.
    pub valor: String,
    /// Cargo de confiança (vale para o período, junto com o cargo).
    #[serde(default)]
    pub confianca: bool,
    /// Primeiro dia do período (`AAAA-MM-DD`).
    pub inicio: String,
    /// Último dia do período, inclusive. Ausente = até hoje (sem fim).
    #[serde(default)]
    pub fim: Option<String>,
    /// Obrigatório no salário (é uma correção de valor financeiro).
    #[serde(default)]
    pub motivo: Option<String>,
    /// Versão da série lida no perfil; se mudou, 409 `vigencia_alterada`.
    #[serde(default)]
    pub versao: Option<String>,
}

#[utoipa::path(post, path = "/api/v1/vinculos/{id}/cargo/periodo", tag = "vínculos",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do vínculo")),
    request_body = PeriodoCargoVinculo,
    responses(
        (status = 200, description = "Período gravado como correção; devolve o perfil atualizado", body = PessoaPerfil),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Vínculo inexistente", body = CorpoErro),
        (status = 409, description = "`vigencia_alterada`", body = CorpoErro),
        (status = 422, description = "Cargo inexistente ou inativo, período fora do vínculo, sem mudança, buraco…", body = CorpoErro),
    ))]
pub async fn periodo_cargo_vinculo(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(a): Json<PeriodoCargoVinculo>,
) -> Result<Json<PessoaPerfil>, Erro> {
    let valor = ValorVinculo::Cargo(Some((a.valor, a.confianca)));
    alterar_periodo(estado, usuario, id, valor, a.inicio, a.fim, a.motivo, a.versao).await
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct PeriodoEscalaVinculo {
    pub valor: ValorEscala,
    /// Primeiro dia do período (`AAAA-MM-DD`).
    pub inicio: String,
    /// Último dia do período, inclusive. Ausente = até hoje (sem fim).
    #[serde(default)]
    pub fim: Option<String>,
    /// Obrigatório no salário (é uma correção de valor financeiro).
    #[serde(default)]
    pub motivo: Option<String>,
    /// Versão da série lida no perfil; se mudou, 409 `vigencia_alterada`.
    #[serde(default)]
    pub versao: Option<String>,
}

#[utoipa::path(post, path = "/api/v1/vinculos/{id}/escala/periodo", tag = "vínculos",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do vínculo")),
    request_body = PeriodoEscalaVinculo,
    responses(
        (status = 200, description = "Período gravado como correção; devolve o perfil atualizado", body = PessoaPerfil),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Vínculo inexistente", body = CorpoErro),
        (status = 409, description = "`vigencia_alterada`", body = CorpoErro),
        (status = 422, description = "Escala inválida, período fora do vínculo, sem mudança, buraco…", body = CorpoErro),
    ))]
pub async fn periodo_escala_vinculo(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(a): Json<PeriodoEscalaVinculo>,
) -> Result<Json<PessoaPerfil>, Erro> {
    let valor = ValorVinculo::Escala(Some((a.valor.tipo, a.valor.equipe_id, a.valor.turno)));
    alterar_periodo(estado, usuario, id, valor, a.inicio, a.fim, a.motivo, a.versao).await
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct PeriodoDepartamentoVinculo {
    /// Id do departamento; `null` = sem departamento no período.
    pub valor: Option<String>,
    /// Primeiro dia do período (`AAAA-MM-DD`).
    pub inicio: String,
    /// Último dia do período, inclusive. Ausente = até hoje (sem fim).
    #[serde(default)]
    pub fim: Option<String>,
    /// Obrigatório no salário (é uma correção de valor financeiro).
    #[serde(default)]
    pub motivo: Option<String>,
    /// Versão da série lida no perfil; se mudou, 409 `vigencia_alterada`.
    #[serde(default)]
    pub versao: Option<String>,
}

#[utoipa::path(post, path = "/api/v1/vinculos/{id}/departamento/periodo", tag = "vínculos",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do vínculo")),
    request_body = PeriodoDepartamentoVinculo,
    responses(
        (status = 200, description = "Período gravado como correção; devolve o perfil atualizado", body = PessoaPerfil),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Vínculo inexistente", body = CorpoErro),
        (status = 409, description = "`vigencia_alterada`", body = CorpoErro),
        (status = 422, description = "Departamento inexistente, período fora do vínculo ou sem mudança", body = CorpoErro),
    ))]
pub async fn periodo_departamento_vinculo(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(a): Json<PeriodoDepartamentoVinculo>,
) -> Result<Json<PessoaPerfil>, Erro> {
    let valor = ValorVinculo::Departamento(a.valor);
    alterar_periodo(estado, usuario, id, valor, a.inicio, a.fim, a.motivo, a.versao).await
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct PeriodoSalario {
    /// Centavos. `null` = sem valor no período (volta a valer o do cargo).
    pub valor: Option<i64>,
    /// Primeiro dia do período (`AAAA-MM-DD`).
    pub inicio: String,
    /// Último dia do período, inclusive. Ausente = até hoje (sem fim).
    #[serde(default)]
    pub fim: Option<String>,
    /// Obrigatório no salário (é uma correção de valor financeiro).
    #[serde(default)]
    pub motivo: Option<String>,
    /// Versão da série lida no perfil; se mudou, 409 `vigencia_alterada`.
    #[serde(default)]
    pub versao: Option<String>,
}

#[utoipa::path(post, path = "/api/v1/vinculos/{id}/salario/periodo", tag = "vínculos",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do vínculo")),
    request_body = PeriodoSalario,
    responses(
        (status = 200, description = "Período gravado como correção; devolve o perfil atualizado", body = PessoaPerfil),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Vínculo inexistente", body = CorpoErro),
        (status = 409, description = "`vigencia_alterada`", body = CorpoErro),
        (status = 422, description = "Sem motivo, valor negativo, período fora do vínculo ou sem mudança", body = CorpoErro),
    ))]
pub async fn periodo_salario_vinculo(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(a): Json<PeriodoSalario>,
) -> Result<Json<PessoaPerfil>, Erro> {
    let valor = ValorVinculo::Salario(a.valor);
    alterar_periodo(estado, usuario, id, valor, a.inicio, a.fim, a.motivo, a.versao).await
}

/// Correção de uma linha de vigência: mover o início (a fronteira com a anterior) ou remover
/// (cancelar uma mudança agendada; a linha anterior se estende).
#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct AjusteLinha {
    #[serde(default)]
    pub inicio: Option<String>,
    #[serde(default)]
    pub remover: bool,
    /// Novo fim da linha (exclusivo). Com `fim`, `aberta` ou `valor`, a linha é editada no lugar.
    #[serde(default)]
    pub fim: Option<String>,
    /// Deixar a linha em aberto (sem fim).
    #[serde(default)]
    pub aberta: bool,
    /// Novo valor (séries do vínculo).
    #[serde(default)]
    pub valor: Option<ValorLinha>,
    /// Obrigatório nas tabelas de salário.
    #[serde(default)]
    pub motivo: Option<String>,
    #[serde(default)]
    pub versao: Option<String>,
}

/// O que fazer com o espaço que a linha excluída deixa.
#[derive(Debug, Clone, Copy, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum LacunaDto {
    /// A linha anterior se estende até onde a excluída terminava.
    Anterior,
    /// A linha seguinte passa a começar onde a excluída começava.
    Seguinte,
    /// Fica um buraco (só onde a série aceita).
    Buraco,
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ExclusaoLinha {
    /// Padrão: `anterior`.
    #[serde(default)]
    pub lacuna: Option<LacunaDto>,
    #[serde(default)]
    pub motivo: Option<String>,
    #[serde(default)]
    pub versao: Option<String>,
}

#[utoipa::path(delete, path = "/api/v1/vigencias/{tabela}/{id}", tag = "vínculos",
    security(("sessao" = [])),
    params(
        ("tabela" = String, Path, description = "`vinculo_cargo`, `vinculo_escala`, `vinculo_salario_excecao`, `vinculo_departamento`, `vinculo_elegibilidade`, `cargo_salario`, `equipe_ancora` ou `equipe_lider`"),
        ("id" = String, Path, description = "Id da linha"),
        ExclusaoLinha,
    ),
    responses(
        (status = 204, description = "Excluída; o histórico diz qual linha saiu"),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Vínculo: Direção e Administrativo; cargos e equipes: só Direção", body = CorpoErro),
        (status = 404, description = "Tabela ou linha inexistente", body = CorpoErro),
        (status = 409, description = "`vigencia_alterada`", body = CorpoErro),
        (status = 422, description = "O resultado deixaria a série inválida (`serie_com_buraco`, `serie_sem_valor`…, com a oferta de ajuste em `dados`)", body = CorpoErro),
    ))]
pub async fn excluir_linha(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path((tabela, id)): Path<(String, String)>,
    Query(q): Query<ExclusaoLinha>,
) -> Result<StatusCode, Erro> {
    let serie: Serie = tabela.parse()?;
    match serie {
        Serie::CargoSalario | Serie::EquipeAncora | Serie::EquipeLider => exigir_direcao(&usuario)?,
        _ => exigir_edicao(&usuario)?,
    }
    let lacuna = match q.lacuna.unwrap_or(LacunaDto::Anterior) {
        LacunaDto::Anterior => Lacuna::Anterior,
        LacunaDto::Seguinte => Lacuna::Seguinte,
        LacunaDto::Buraco => Lacuna::Buraco,
    };
    estado
        .banco
        .escrever(move |tx| {
            pessoas::excluir_linha_serie(
                tx,
                &usuario.id,
                serie,
                &id,
                lacuna,
                q.motivo.as_deref(),
                q.versao.as_deref(),
            )
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(delete, path = "/api/v1/vinculos/{id}", tag = "vínculos",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do vínculo")),
    responses(
        (status = 200, description = "Excluído (e a matrícula liberada); devolve o perfil da pessoa", body = PessoaPerfil),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção", body = CorpoErro),
        (status = 404, description = "Vínculo inexistente", body = CorpoErro),
        (status = 409, description = "`vinculo_em_uso` (dados.usos: o que usa o vínculo) ou `ultimo_vinculo`", body = CorpoErro),
    ))]
pub async fn excluir_vinculo(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
) -> Result<Json<PessoaPerfil>, Erro> {
    exigir_direcao(&usuario)?;
    let papel = usuario.papel;
    Ok(Json(
        estado
            .banco
            .escrever(move |tx| {
                let pessoa = pessoas::excluir_vinculo(tx, &usuario.id, &id)?;
                pessoas::perfil(tx, papel, &pessoa)
            })
            .await?,
    ))
}

async fn substituir(
    estado: Estado,
    usuario: UsuarioSessao,
    id: String,
    serie: Serie,
    s: SubstituicaoSerie,
) -> Result<Json<PessoaPerfil>, Erro> {
    exigir_edicao(&usuario)?;
    let papel = usuario.papel;
    Ok(Json(
        estado
            .banco
            .escrever(move |tx| {
                let pessoa = pessoas::substituir_serie_vinculo(tx, &usuario.id, &id, serie, &s)?;
                pessoas::perfil(tx, papel, &pessoa)
            })
            .await?,
    ))
}

macro_rules! put_serie {
    ($nome:ident, $caminho:literal, $serie:expr, $texto:literal) => {
        #[utoipa::path(put, path = $caminho, tag = "vínculos",
            security(("sessao" = [])),
            params(("id" = String, Path, description = "Id do vínculo")),
            request_body = SubstituicaoSerie,
            responses(
                (status = 200, description = concat!("A lista final de linhas de ", $texto, " gravada (só o resultado é validado); devolve o perfil"), body = PessoaPerfil),
                (status = 401, description = "Sem sessão válida", body = CorpoErro),
                (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
                (status = 404, description = "Vínculo ou linha inexistente", body = CorpoErro),
                (status = 409, description = "`vigencia_alterada`", body = CorpoErro),
                (status = 422, description = "Resultado inválido: `vigencias_sobrepostas`, `serie_com_buraco`, `antes_da_admissao`, `fora_do_periodo`, `serie_sem_valor` (com a oferta de ajuste em `dados`)", body = CorpoErro),
            ))]
        pub async fn $nome(
            State(estado): State<Estado>,
            Autenticado(usuario): Autenticado,
            Path(id): Path<String>,
            Json(s): Json<SubstituicaoSerie>,
        ) -> Result<Json<PessoaPerfil>, Erro> {
            substituir(estado, usuario, id, $serie, s).await
        }
    };
}

put_serie!(substituir_cargos, "/api/v1/vinculos/{id}/cargo", Serie::VinculoCargo, "cargo");
put_serie!(substituir_escalas, "/api/v1/vinculos/{id}/escala", Serie::VinculoEscala, "escala");
put_serie!(
    substituir_salarios,
    "/api/v1/vinculos/{id}/salario",
    Serie::VinculoSalarioExcecao,
    "salário individual"
);
put_serie!(
    substituir_departamentos,
    "/api/v1/vinculos/{id}/departamento",
    Serie::VinculoDepartamento,
    "departamento"
);
put_serie!(
    substituir_elegibilidades,
    "/api/v1/vinculos/{id}/elegibilidade",
    Serie::VinculoElegibilidade,
    "benefícios"
);

#[utoipa::path(patch, path = "/api/v1/vigencias/{tabela}/{id}", tag = "vínculos",
    security(("sessao" = [])),
    params(
        ("tabela" = String, Path, description = "`vinculo_cargo`, `vinculo_escala`, `vinculo_salario_excecao`, `vinculo_departamento`, `cargo_salario`, `equipe_ancora` ou `equipe_lider`"),
        ("id" = String, Path, description = "Id da linha"),
    ),
    request_body = AjusteLinha,
    responses(
        (status = 204, description = "Ajustado"),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Vínculo: Direção e Administrativo; cargos e equipes: só Direção", body = CorpoErro),
        (status = 404, description = "Tabela ou linha inexistente", body = CorpoErro),
        (status = 409, description = "`vigencia_alterada`", body = CorpoErro),
        (status = 422, description = "Fronteira inválida, buraco ou fora do vínculo", body = CorpoErro),
    ))]
pub async fn ajustar_linha(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path((tabela, id)): Path<(String, String)>,
    Json(a): Json<AjusteLinha>,
) -> Result<StatusCode, Erro> {
    let serie: Serie = tabela.parse()?;
    match serie {
        Serie::CargoSalario | Serie::EquipeAncora | Serie::EquipeLider => exigir_direcao(&usuario)?,
        _ => exigir_edicao(&usuario)?,
    }
    estado
        .banco
        .escrever(move |tx| {
            let ajuste = Ajuste {
                inicio: a.inicio.as_deref(),
                fim: a.fim.as_deref(),
                aberta: a.aberta,
                valor: a.valor.as_ref(),
                remover: a.remover,
                motivo: a.motivo.as_deref(),
                versao_vista: a.versao.as_deref(),
            };
            pessoas::ajustar_linha(tx, &usuario.id, serie, &id, ajuste)
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---------- cargos ----------

#[utoipa::path(get, path = "/api/v1/cargos", tag = "cadastros",
    security(("sessao" = [])),
    responses(
        (status = 200, description = "Cargos (salário só para quem vê remuneração)", body = [CargoVista]),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
    ))]
pub async fn listar_cargos(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
) -> Result<Json<Vec<CargoVista>>, Erro> {
    let papel = usuario.papel;
    Ok(Json(estado.banco.ler(move |c| cadastros::listar_cargos(c, papel)).await?))
}

#[utoipa::path(post, path = "/api/v1/cargos", tag = "cadastros",
    security(("sessao" = [])),
    request_body = NovoCargo,
    responses(
        (status = 201, description = "Cargo criado", body = CargoVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção", body = CorpoErro),
        (status = 409, description = "`cargo_existente`", body = CorpoErro),
        (status = 422, description = "Nome ou salário inválido", body = CorpoErro),
    ))]
pub async fn criar_cargo(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Json(n): Json<NovoCargo>,
) -> Result<(StatusCode, Json<CargoVista>), Erro> {
    exigir_direcao(&usuario)?;
    let papel = usuario.papel;
    let c = estado
        .banco
        .escrever(move |tx| {
            let id = cadastros::criar_cargo(tx, &usuario.id, &n)?;
            cadastros::cargo(tx, papel, &id)
        })
        .await?;
    Ok((StatusCode::CREATED, Json(c)))
}

#[utoipa::path(patch, path = "/api/v1/cargos/{id}", tag = "cadastros",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do cargo")),
    request_body = AlteracaoCargo,
    responses(
        (status = 200, description = "Cargo alterado", body = CargoVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção", body = CorpoErro),
        (status = 404, description = "Cargo inexistente", body = CorpoErro),
        (status = 409, description = "`cargo_existente`", body = CorpoErro),
    ))]
pub async fn alterar_cargo(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(a): Json<AlteracaoCargo>,
) -> Result<Json<CargoVista>, Erro> {
    exigir_direcao(&usuario)?;
    let papel = usuario.papel;
    Ok(Json(
        estado
            .banco
            .escrever(move |tx| {
                cadastros::alterar_cargo(tx, &usuario.id, &id, &a)?;
                cadastros::cargo(tx, papel, &id)
            })
            .await?,
    ))
}

#[utoipa::path(post, path = "/api/v1/cargos/{id}/salario", tag = "cadastros",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do cargo")),
    request_body = AlteracaoSalario,
    responses(
        (status = 200, description = "Tabela de salário alterada (reajuste = mudança)", body = CargoVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção", body = CorpoErro),
        (status = 404, description = "Cargo inexistente", body = CorpoErro),
        (status = 409, description = "`vigencia_alterada`", body = CorpoErro),
        (status = 422, description = "Correção sem motivo ou regra de vigência", body = CorpoErro),
    ))]
pub async fn alterar_salario_cargo(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(a): Json<AlteracaoSalario>,
) -> Result<Json<CargoVista>, Erro> {
    exigir_direcao(&usuario)?;
    let papel = usuario.papel;
    Ok(Json(
        estado
            .banco
            .escrever(move |tx| {
                let como = ComoAlterar {
                    a_partir_de: &a.a_partir_de,
                    tipo: a.tipo,
                    motivo: a.motivo.as_deref(),
                    versao_vista: a.versao.as_deref(),
                };
                cadastros::alterar_salario_cargo(tx, &usuario.id, &id, a.valor, como)?;
                cadastros::cargo(tx, papel, &id)
            })
            .await?,
    ))
}

// ---------- equipes ----------

#[utoipa::path(get, path = "/api/v1/equipes", tag = "cadastros",
    security(("sessao" = [])),
    responses(
        (status = 200, description = "Equipes de plantão, com âncora vigente e histórico", body = [EquipeVista]),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
    ))]
pub async fn listar_equipes(
    State(estado): State<Estado>,
    Autenticado(_usuario): Autenticado,
) -> Result<Json<Vec<EquipeVista>>, Erro> {
    Ok(Json(estado.banco.ler(cadastros::listar_equipes).await?))
}

#[utoipa::path(post, path = "/api/v1/equipes", tag = "cadastros",
    security(("sessao" = [])),
    request_body = NovaEquipe,
    responses(
        (status = 201, description = "Equipe criada", body = EquipeVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção", body = CorpoErro),
        (status = 409, description = "`equipe_existente`", body = CorpoErro),
        (status = 422, description = "Código, hora ou âncora inválidos", body = CorpoErro),
    ))]
pub async fn criar_equipe(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Json(n): Json<NovaEquipe>,
) -> Result<(StatusCode, Json<EquipeVista>), Erro> {
    exigir_direcao(&usuario)?;
    let e = estado
        .banco
        .escrever(move |tx| {
            let id = cadastros::criar_equipe(tx, &usuario.id, &n)?;
            cadastros::equipe(tx, &id)
        })
        .await?;
    Ok((StatusCode::CREATED, Json(e)))
}

#[utoipa::path(patch, path = "/api/v1/equipes/{id}", tag = "cadastros",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id da equipe")),
    request_body = AlteracaoEquipe,
    responses(
        (status = 200, description = "Equipe alterada", body = EquipeVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção", body = CorpoErro),
        (status = 404, description = "Equipe inexistente", body = CorpoErro),
        (status = 409, description = "`equipe_existente`", body = CorpoErro),
        (status = 422, description = "Código ou hora inválidos", body = CorpoErro),
    ))]
pub async fn alterar_equipe(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(a): Json<AlteracaoEquipe>,
) -> Result<Json<EquipeVista>, Erro> {
    exigir_direcao(&usuario)?;
    Ok(Json(
        estado
            .banco
            .escrever(move |tx| {
                cadastros::alterar_equipe(tx, &usuario.id, &id, &a)?;
                cadastros::equipe(tx, &id)
            })
            .await?,
    ))
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct AlteracaoAncora {
    /// Nova data-âncora (um dia de plantão da equipe).
    pub valor: String,
    pub a_partir_de: String,
    pub tipo: TipoAlteracao,
    #[serde(default)]
    pub motivo: Option<String>,
    #[serde(default)]
    pub versao: Option<String>,
}

#[utoipa::path(post, path = "/api/v1/equipes/{id}/ancora", tag = "cadastros",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id da equipe")),
    request_body = AlteracaoAncora,
    responses(
        (status = 200, description = "Âncora alterada", body = EquipeVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção", body = CorpoErro),
        (status = 404, description = "Equipe inexistente", body = CorpoErro),
        (status = 409, description = "`vigencia_alterada`", body = CorpoErro),
        (status = 422, description = "Data inválida ou regra de vigência", body = CorpoErro),
    ))]
pub async fn alterar_ancora(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(a): Json<AlteracaoAncora>,
) -> Result<Json<EquipeVista>, Erro> {
    exigir_direcao(&usuario)?;
    Ok(Json(
        estado
            .banco
            .escrever(move |tx| {
                let como = ComoAlterar {
                    a_partir_de: &a.a_partir_de,
                    tipo: a.tipo,
                    motivo: a.motivo.as_deref(),
                    versao_vista: a.versao.as_deref(),
                };
                cadastros::alterar_ancora(tx, &usuario.id, &id, &a.valor, como)?;
                cadastros::equipe(tx, &id)
            })
            .await?,
    ))
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct AlteracaoLider {
    /// Pessoa líder a partir da data. `null` deixa a equipe sem líder desde a data.
    #[serde(default)]
    pub pessoa_id: Option<String>,
    pub a_partir_de: String,
    pub tipo: TipoAlteracao,
    #[serde(default)]
    pub motivo: Option<String>,
    /// `versao_lideres` lida.
    #[serde(default)]
    pub versao: Option<String>,
}

#[utoipa::path(post, path = "/api/v1/equipes/{id}/lider", tag = "cadastros",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id da equipe")),
    request_body = AlteracaoLider,
    responses(
        (status = 200, description = "Líder alterada", body = EquipeVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção", body = CorpoErro),
        (status = 404, description = "Equipe inexistente", body = CorpoErro),
        (status = 409, description = "`vigencia_alterada`", body = CorpoErro),
        (status = 422, description = "Pessoa inexistente, data inválida ou regra de vigência", body = CorpoErro),
    ))]
pub async fn alterar_lider(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(a): Json<AlteracaoLider>,
) -> Result<Json<EquipeVista>, Erro> {
    exigir_direcao(&usuario)?;
    Ok(Json(
        estado
            .banco
            .escrever(move |tx| {
                let como = ComoAlterar {
                    a_partir_de: &a.a_partir_de,
                    tipo: a.tipo,
                    motivo: a.motivo.as_deref(),
                    versao_vista: a.versao.as_deref(),
                };
                cadastros::alterar_lider(tx, &usuario.id, &id, a.pessoa_id.as_deref(), como)?;
                cadastros::equipe(tx, &id)
            })
            .await?,
    ))
}

#[utoipa::path(get, path = "/api/v1/linha-do-tempo", tag = "pessoas", operation_id = "linha_do_tempo",
    security(("sessao" = [])),
    params(crate::linha_do_tempo::FiltroLinhaDoTempo),
    responses(
        (status = 200, description = "Trajetória de todos (vigências, admissões, desligamentos, férias e afastamentos), do mais recente para o mais antigo. Salário só para quem vê remuneração; o tipo de afastamento só para quem vê a classe dele", body = crate::linha_do_tempo::PaginaLinhaDoTempo),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 422, description = "Data ou tipo inválido", body = CorpoErro),
    ))]
pub async fn linha_do_tempo(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Query(f): Query<crate::linha_do_tempo::FiltroLinhaDoTempo>,
) -> Result<Json<crate::linha_do_tempo::PaginaLinhaDoTempo>, Erro> {
    let vis = crate::pessoas::Visibilidade::de(usuario.papel);
    Ok(Json(estado.banco.ler(move |c| crate::linha_do_tempo::listar(c, vis, &f)).await?))
}

#[utoipa::path(get, path = "/api/v1/linha-do-tempo/faixas", tag = "pessoas", operation_id = "linha_do_tempo_faixas",
    security(("sessao" = [])),
    params(crate::linha_do_tempo::FiltroFaixas),
    responses(
        (status = 200, description = "Intervalos da vida de cada pessoa na casa (vínculo, cargo, escala, departamento, salário, férias, afastamento), por nome, para o gráfico. Mesmas regras de visibilidade da lista de eventos", body = crate::linha_do_tempo::ListaFaixas),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 422, description = "Data ou tipo inválido", body = CorpoErro),
    ))]
pub async fn linha_do_tempo_faixas(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Query(f): Query<crate::linha_do_tempo::FiltroFaixas>,
) -> Result<Json<crate::linha_do_tempo::ListaFaixas>, Erro> {
    let vis = crate::pessoas::Visibilidade::de(usuario.papel);
    Ok(Json(estado.banco.ler(move |c| crate::linha_do_tempo::faixas(c, vis, &f)).await?))
}
