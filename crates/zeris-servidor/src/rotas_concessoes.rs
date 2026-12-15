//! Rotas das concessões da administração (F3, fatia 5, D46). Conceder e revogar pedem a
//! permissão "Conceder ajuste"; a leitura é de quem edita dados.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use serde_json::json;

use crate::concessoes::{self, Concessao, FiltroConcessoes, NovaConcessao, RevogarConcessao};
use crate::erro::{CorpoErro, Erro};
use crate::http::{Autenticado, Estado};
use crate::idempotencia;
use crate::livro::registrar_acesso;
use crate::rotas_pessoas::{chave_idempotencia, corpo_json, de_json, exigir_concessao, exigir_edicao};

#[utoipa::path(get, path = "/api/v1/concessoes", tag = "concessoes",
    security(("sessao" = [])),
    params(FiltroConcessoes),
    responses(
        (status = 200, description = "Concessões, inclusive as revogadas, da mais nova para a mais antiga", body = Vec<Concessao>),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Consulta", body = CorpoErro),
    ))]
pub async fn listar_concessoes(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Query(f): Query<FiltroConcessoes>,
) -> Result<Json<Vec<Concessao>>, Erro> {
    exigir_edicao(&usuario)?;
    let v = estado
        .banco
        .escrever(move |tx| {
            registrar_acesso(
                tx,
                &usuario.id,
                "campo",
                json!({ "recurso": "concessoes", "competencia": f.competencia, "vinculo_id": f.vinculo_id }),
            )?;
            concessoes::listar(tx, &f)
        })
        .await?;
    Ok(Json(v))
}

#[utoipa::path(post, path = "/api/v1/concessoes", tag = "concessoes",
    security(("sessao" = [])),
    params(("Idempotency-Key" = String, Header, description = "Chave única por tentativa")),
    request_body = NovaConcessao,
    responses(
        (status = 200, description = "Concedido; o rascunho já calculado é recalculado", body = Concessao),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Sem a permissão \"Conceder ajuste\"", body = CorpoErro),
        (status = 404, description = "Ocorrência inexistente", body = CorpoErro),
        (status = 409, description = "`chave_reutilizada`", body = CorpoErro),
        (status = 422, description = "`motivo_obrigatorio`, `concessao_incompleta`, `sem_o_que_perdoar`, `sem_item`, `dias_invalidos` ou `valor_invalido`", body = CorpoErro),
    ))]
pub async fn conceder(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    cabecalhos: HeaderMap,
    Json(p): Json<NovaConcessao>,
) -> Result<Json<Concessao>, Erro> {
    exigir_concessao(&usuario)?;
    let chave = chave_idempotencia(&cabecalhos)?;
    let corpo = corpo_json(&json!({ "pedido": p }))?;
    let v = estado
        .banco
        .escrever(move |tx| {
            idempotencia::uma_vez(tx, &usuario.id, &chave, "POST /api/v1/concessoes", &corpo, |tx| {
                corpo_json(&concessoes::conceder(tx, &usuario.id, &p)?)
            })
        })
        .await?;
    Ok(Json(de_json(v)?))
}

#[utoipa::path(post, path = "/api/v1/concessoes/{id}/revogar", tag = "concessoes",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id da concessão"),
           ("Idempotency-Key" = String, Header, description = "Chave única por tentativa")),
    request_body = RevogarConcessao,
    responses(
        (status = 200, description = "Revogada; continua no histórico", body = Concessao),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Sem a permissão \"Conceder ajuste\"", body = CorpoErro),
        (status = 404, description = "Concessão inexistente", body = CorpoErro),
        (status = 409, description = "`ja_revogada` ou `chave_reutilizada`", body = CorpoErro),
        (status = 422, description = "`motivo_obrigatorio`", body = CorpoErro),
    ))]
pub async fn revogar_concessao(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    cabecalhos: HeaderMap,
    Json(p): Json<RevogarConcessao>,
) -> Result<Json<Concessao>, Erro> {
    exigir_concessao(&usuario)?;
    let chave = chave_idempotencia(&cabecalhos)?;
    let corpo = corpo_json(&json!({ "id": id, "pedido": p }))?;
    let v = estado
        .banco
        .escrever(move |tx| {
            idempotencia::uma_vez(
                tx,
                &usuario.id,
                &chave,
                "POST /api/v1/concessoes/{id}/revogar",
                &corpo,
                |tx| corpo_json(&concessoes::revogar(tx, &usuario.id, &id, &p)?),
            )
        })
        .await?;
    Ok(Json(de_json(v)?))
}
