//! Rotas da apuração de VA, VT e adiantamento (F3, fatia 2). Calcular e ajustar: só a Direção.
//! Leitura: Direção e Administrativo, com registro de acesso à classe `remuneracao` (ADR 0013).
//! A Consulta não vê nada.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::json;

use crate::apuracao::{self, Apuracao, ItemApuracao, PedidoAjuste, PrevistoDaPessoa, ResultadoCalculo};
use crate::erro::{CorpoErro, Erro};
use crate::http::{Autenticado, Estado};
use crate::livro::registrar_acesso;
use crate::rotas_pessoas::{
    chave_idempotencia, corpo_json, de_json, exigir_concessao, exigir_direcao, exigir_edicao,
};
use crate::{exportacao, idempotencia};

#[utoipa::path(post, path = "/api/v1/apuracoes/{competencia}/calcular", tag = "apuracao",
    security(("sessao" = [])),
    params(("competencia" = String, Path, description = "`YYYY-MM`"),
           ("Idempotency-Key" = String, Header, description = "Chave única por tentativa")),
    responses(
        (status = 200, description = "Rascunho calculado ou recalculado; os ajustes ficam", body = ResultadoCalculo),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só a Direção", body = CorpoErro),
        (status = 409, description = "`chave_reutilizada`", body = CorpoErro),
        (status = 422, description = "Competência inválida", body = CorpoErro),
    ))]
pub async fn calcular_apuracao(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(competencia): Path<String>,
    cabecalhos: HeaderMap,
) -> Result<Json<ResultadoCalculo>, Erro> {
    exigir_direcao(&usuario)?;
    let c = apuracao::competencia(&competencia)?;
    let chave = chave_idempotencia(&cabecalhos)?;
    let corpo = corpo_json(&json!({ "competencia": c.to_string() }))?;
    let v = estado
        .banco
        .escrever(move |tx| {
            idempotencia::uma_vez(
                tx,
                &usuario.id,
                &chave,
                "POST /api/v1/apuracoes/{competencia}/calcular",
                &corpo,
                |tx| corpo_json(&apuracao::calcular(tx, &usuario.id, c)?),
            )
        })
        .await?;
    Ok(Json(de_json(v)?))
}

#[utoipa::path(get, path = "/api/v1/apuracoes/{competencia}", tag = "apuracao",
    security(("sessao" = [])),
    params(("competencia" = String, Path, description = "`YYYY-MM`")),
    responses(
        (status = 200, description = "Rascunho da competência (vazio se nunca calculado)", body = Apuracao),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 422, description = "Competência inválida", body = CorpoErro),
    ))]
pub async fn ver_apuracao(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(competencia): Path<String>,
) -> Result<Json<Apuracao>, Erro> {
    exigir_edicao(&usuario)?;
    let c = apuracao::competencia(&competencia)?;
    let a = estado
        .banco
        .escrever(move |tx| {
            registrar_acesso(
                tx,
                &usuario.id,
                "campo",
                json!({ "recurso": "apuracao", "competencia": c.to_string() }),
            )?;
            apuracao::apuracao(tx, c)
        })
        .await?;
    Ok(Json(a))
}

#[utoipa::path(post, path = "/api/v1/apuracoes/itens/{id}/ajuste", tag = "apuracao",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do item"),
           ("Idempotency-Key" = String, Header, description = "Chave única por tentativa")),
    request_body = PedidoAjuste,
    responses(
        (status = 200, description = "Item ajustado (ou sem ajuste)", body = ItemApuracao),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Sem a permissão \"Conceder ajuste\"", body = CorpoErro),
        (status = 404, description = "Item inexistente", body = CorpoErro),
        (status = 409, description = "`item_alterado`, `valor_concedido`, `competencia_fechada` ou `chave_reutilizada`", body = CorpoErro),
        (status = 422, description = "`motivo_obrigatorio` ou ajuste zero", body = CorpoErro),
    ))]
pub async fn ajustar_item_apuracao(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    cabecalhos: HeaderMap,
    Json(p): Json<PedidoAjuste>,
) -> Result<Json<ItemApuracao>, Erro> {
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
                "POST /api/v1/apuracoes/itens/{id}/ajuste",
                &corpo,
                |tx| {
                    apuracao::ajustar(tx, &usuario.id, &id, &p)?;
                    corpo_json(&apuracao::item(tx, &id)?)
                },
            )
        })
        .await?;
    Ok(Json(de_json(v)?))
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct PedidoExportacao {
    /// `xlsx` (padrão) ou `csv`.
    pub formato: Option<String>,
}

#[utoipa::path(get, path = "/api/v1/apuracoes/{competencia}/exportar", tag = "apuracao",
    security(("sessao" = [])),
    params(("competencia" = String, Path, description = "`YYYY-MM`"), PedidoExportacao),
    responses(
        (status = 200, description = "Competência em XLSX ou CSV (`;`, UTF-8), com fórmulas neutralizadas", content_type = "application/octet-stream", body = Vec<u8>),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 422, description = "Competência ou formato inválido", body = CorpoErro),
    ))]
pub async fn exportar_apuracao(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(competencia): Path<String>,
    Query(p): Query<PedidoExportacao>,
) -> Result<Response, Erro> {
    exigir_edicao(&usuario)?;
    let c = apuracao::competencia(&competencia)?;
    let xlsx = match p.formato.as_deref() {
        None | Some("xlsx") => true,
        Some("csv") => false,
        Some(_) => return Err(Erro::Invalido("formato: xlsx ou csv".into())),
    };
    let a = estado
        .banco
        .escrever(move |tx| {
            let a = apuracao::apuracao(tx, c)?;
            registrar_acesso(
                tx,
                &usuario.id,
                "exportacao",
                json!({ "recurso": "apuracao", "competencia": c.to_string(), "formato": if xlsx { "xlsx" } else { "csv" },
                        "linhas": a.linhas.len() }),
            )?;
            Ok(a)
        })
        .await?;
    let t = apuracao::tabela(&a);
    let (bytes, tipo, ext) = if xlsx {
        (
            exportacao::xlsx_com_aba(&t, &format!("Benefícios {}", a.competencia))?,
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            "xlsx",
        )
    } else {
        (exportacao::csv(&t), "text/csv; charset=utf-8", "csv")
    };
    let disposicao =
        HeaderValue::from_str(&format!("attachment; filename=\"beneficios-{}.{ext}\"", a.competencia))
            .map_err(|e| Erro::interno(e.to_string()))?;
    Ok((
        [
            (header::CONTENT_TYPE, HeaderValue::from_static(tipo)),
            (header::CONTENT_DISPOSITION, disposicao),
            (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
        ],
        bytes,
    )
        .into_response())
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct PedidoPrevisto {
    /// Competência inicial (`YYYY-MM`).
    pub de: Option<String>,
    /// Competência final, inclusive.
    pub ate: Option<String>,
}

#[utoipa::path(get, path = "/api/v1/pessoas/{id}/previsto", tag = "apuracao",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id da pessoa"), PedidoPrevisto),
    responses(
        (status = 200, description = "Previsto (apuração) × creditado (livro) por competência e rubrica", body = PrevistoDaPessoa),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Pessoa inexistente", body = CorpoErro),
        (status = 422, description = "Competência inválida", body = CorpoErro),
    ))]
pub async fn previsto_da_pessoa(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Query(p): Query<PedidoPrevisto>,
) -> Result<Json<PrevistoDaPessoa>, Erro> {
    exigir_edicao(&usuario)?;
    let r = estado
        .banco
        .escrever(move |tx| {
            let r = apuracao::previsto_da_pessoa(tx, &id, p.de.as_deref(), p.ate.as_deref())?;
            registrar_acesso(tx, &usuario.id, "campo", json!({ "recurso": "previsto", "pessoa_id": id }))?;
            Ok(r)
        })
        .await?;
    Ok(Json(r))
}
