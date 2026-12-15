//! F3, fatia 4: rotas do pacote Onvio.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;

use crate::apuracao;
use crate::erro::{CorpoErro, Erro};
use crate::http::{Autenticado, Estado};
use crate::onvio::{self, MarcarLancado, PacoteOnvio};
use crate::onvio_atestados::{self, AtestadosDoPacote};
use crate::onvio_complemento::{self, ComplementoOnvio, MarcarComplemento};
use crate::pessoas::Visibilidade;
use crate::rotas_pessoas::exigir_edicao;

#[utoipa::path(get, path = "/api/v1/onvio/{competencia}", tag = "fechamento",
    security(("sessao" = [])),
    params(("competencia" = String, Path, description = "`YYYY-MM`")),
    responses(
        (status = 200, description = "Pacote do \"Lançamento de Rubricas\": da versão aprovada, ou rascunho", body = PacoteOnvio),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 422, description = "Competência inválida", body = CorpoErro),
    ))]
pub async fn pacote_onvio(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(competencia): Path<String>,
) -> Result<Json<PacoteOnvio>, Erro> {
    exigir_edicao(&usuario)?;
    let c = apuracao::competencia(&competencia)?;
    Ok(Json(estado.banco.ler(move |conn| onvio::pacote(conn, c)).await?))
}

#[utoipa::path(put, path = "/api/v1/onvio/{competencia}/linhas/{vinculo_id}", tag = "fechamento",
    security(("sessao" = [])),
    params(
        ("competencia" = String, Path, description = "`YYYY-MM`"),
        ("vinculo_id" = String, Path, description = "Vínculo da linha"),
    ),
    request_body = MarcarLancado,
    responses(
        (status = 200, description = "Pacote com a marca atualizada; o fechamento não muda", body = PacoteOnvio),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Vínculo fora do pacote", body = CorpoErro),
    ))]
pub async fn marcar_lancado_onvio(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path((competencia, vinculo_id)): Path<(String, String)>,
    Json(m): Json<MarcarLancado>,
) -> Result<Json<PacoteOnvio>, Erro> {
    exigir_edicao(&usuario)?;
    let c = apuracao::competencia(&competencia)?;
    let dados =
        estado.banco.escrever(move |tx| onvio::marcar_lancado(tx, &usuario.id, c, &vinculo_id, &m)).await?;
    Ok(Json(dados))
}

#[utoipa::path(get, path = "/api/v1/onvio/{competencia}/complemento", tag = "fechamento",
    security(("sessao" = [])),
    params(("competencia" = String, Path, description = "`YYYY-MM`")),
    responses(
        (status = 200, description = "O que mudou desde a versão enviada (vazio se nada)", body = ComplementoOnvio),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 422, description = "Competência inválida", body = CorpoErro),
    ))]
pub async fn complemento_onvio(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(competencia): Path<String>,
) -> Result<Json<ComplementoOnvio>, Erro> {
    exigir_edicao(&usuario)?;
    let c = apuracao::competencia(&competencia)?;
    Ok(Json(estado.banco.ler(move |conn| onvio_complemento::complemento(conn, c)).await?))
}

#[utoipa::path(put, path = "/api/v1/onvio/{competencia}/complemento/{vinculo_id}", tag = "fechamento",
    security(("sessao" = [])),
    params(
        ("competencia" = String, Path, description = "`YYYY-MM`"),
        ("vinculo_id" = String, Path, description = "Vínculo da linha"),
    ),
    request_body = MarcarComplemento,
    responses(
        (status = 200, description = "Complemento com a marca atualizada", body = ComplementoOnvio),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Vínculo fora do complemento", body = CorpoErro),
        (status = 409, description = "Há versão mais nova (`versao_mudou`)", body = CorpoErro),
    ))]
pub async fn marcar_complemento_onvio(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path((competencia, vinculo_id)): Path<(String, String)>,
    Json(m): Json<MarcarComplemento>,
) -> Result<Json<ComplementoOnvio>, Erro> {
    exigir_edicao(&usuario)?;
    let c = apuracao::competencia(&competencia)?;
    let dados = estado
        .banco
        .escrever(move |tx| onvio_complemento::marcar(tx, &usuario.id, c, &vinculo_id, &m))
        .await?;
    Ok(Json(dados))
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct VersaoDoPacote {
    /// Versão do pacote; sem ela, a última (ou o rascunho).
    pub versao: Option<i64>,
}

#[utoipa::path(get, path = "/api/v1/onvio/{competencia}/atestados", tag = "fechamento",
    security(("sessao" = [])),
    params(("competencia" = String, Path, description = "`YYYY-MM`"), VersaoDoPacote),
    responses(
        (status = 200, description = "O que o ZIP terá e os atestados sem documento", body = AtestadosDoPacote),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Versão inexistente", body = CorpoErro),
        (status = 422, description = "Competência inválida", body = CorpoErro),
    ))]
pub async fn atestados_onvio(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(competencia): Path<String>,
    Query(q): Query<VersaoDoPacote>,
) -> Result<Json<AtestadosDoPacote>, Erro> {
    exigir_edicao(&usuario)?;
    let vis = Visibilidade::de(usuario.papel);
    let c = apuracao::competencia(&competencia)?;
    let vista =
        estado.banco.ler(move |conn| Ok(onvio_atestados::selecionar(conn, vis, c, q.versao)?.vista)).await?;
    Ok(Json(vista))
}

#[utoipa::path(get, path = "/api/v1/onvio/{competencia}/atestados.zip", tag = "fechamento",
    security(("sessao" = [])),
    params(("competencia" = String, Path, description = "`YYYY-MM`"), VersaoDoPacote),
    responses(
        (status = 200, description = "ZIP dos atestados (com `faltando.txt` se houver pendência)",
         body = Vec<u8>, content_type = "application/zip"),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Versão inexistente", body = CorpoErro),
        (status = 422, description = "`sem_atestados` ou competência inválida", body = CorpoErro),
    ))]
pub async fn atestados_onvio_zip(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(competencia): Path<String>,
    Query(q): Query<VersaoDoPacote>,
) -> Result<Response, Erro> {
    exigir_edicao(&usuario)?;
    let vis = Visibilidade::de(usuario.papel);
    let c = apuracao::competencia(&competencia)?;
    let selecao =
        estado.banco.escrever(move |tx| onvio_atestados::preparar(tx, &usuario.id, vis, c, q.versao)).await?;
    let armazem = estado.blobs.clone();
    let bytes = tokio::task::spawn_blocking(move || onvio_atestados::montar(&armazem, &selecao))
        .await
        .map_err(|e| Erro::interno(e.to_string()))??;
    let disposicao = HeaderValue::from_str(&format!("attachment; filename=\"atestados-{c}.zip\""))
        .map_err(|e| Erro::interno(e.to_string()))?;
    Ok((
        [
            (header::CONTENT_TYPE, HeaderValue::from_static("application/zip")),
            (header::CONTENT_DISPOSITION, disposicao),
            (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
        ],
        bytes,
    )
        .into_response())
}
