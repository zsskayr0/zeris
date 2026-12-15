//! F3, fatia 4: rotas do folha do mês.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;

use crate::apuracao;
use crate::erro::{CorpoErro, Erro};
use crate::folha::{self, FolhaDoMes, MarcarLancado};
use crate::folha_atestados::{self, AtestadosDaFolha};
use crate::folha_complemento::{self, ComplementoFolha, MarcarComplemento};
use crate::folha_rubricas::{self, AlterarRubricas, RubricasFolha};
use crate::http::{Autenticado, Estado};
use crate::pessoas::Visibilidade;
use crate::rotas_pessoas::{exigir_direcao, exigir_edicao};

#[utoipa::path(get, path = "/api/v1/folha/{competencia}", tag = "fechamento",
    security(("sessao" = [])),
    params(("competencia" = String, Path, description = "`YYYY-MM`")),
    responses(
        (status = 200, description = "Folha do mês: a da versão aprovada, ou rascunho", body = FolhaDoMes),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 422, description = "Competência inválida", body = CorpoErro),
    ))]
pub async fn folha_do_mes(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(competencia): Path<String>,
) -> Result<Json<FolhaDoMes>, Erro> {
    exigir_edicao(&usuario)?;
    let c = apuracao::competencia(&competencia)?;
    Ok(Json(estado.banco.ler(move |conn| folha::do_mes(conn, c)).await?))
}

#[utoipa::path(put, path = "/api/v1/folha/{competencia}/linhas/{vinculo_id}", tag = "fechamento",
    security(("sessao" = [])),
    params(
        ("competencia" = String, Path, description = "`YYYY-MM`"),
        ("vinculo_id" = String, Path, description = "Vínculo da linha"),
    ),
    request_body = MarcarLancado,
    responses(
        (status = 200, description = "Folha com a marca atualizada; o fechamento não muda", body = FolhaDoMes),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Vínculo fora da folha", body = CorpoErro),
    ))]
pub async fn marcar_lancado_folha(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path((competencia, vinculo_id)): Path<(String, String)>,
    Json(m): Json<MarcarLancado>,
) -> Result<Json<FolhaDoMes>, Erro> {
    exigir_edicao(&usuario)?;
    let c = apuracao::competencia(&competencia)?;
    let dados =
        estado.banco.escrever(move |tx| folha::marcar_lancado(tx, &usuario.id, c, &vinculo_id, &m)).await?;
    Ok(Json(dados))
}

#[utoipa::path(get, path = "/api/v1/folha/{competencia}/complemento", tag = "fechamento",
    security(("sessao" = [])),
    params(("competencia" = String, Path, description = "`YYYY-MM`")),
    responses(
        (status = 200, description = "O que mudou desde a versão enviada (vazio se nada)", body = ComplementoFolha),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 422, description = "Competência inválida", body = CorpoErro),
    ))]
pub async fn complemento_folha(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(competencia): Path<String>,
) -> Result<Json<ComplementoFolha>, Erro> {
    exigir_edicao(&usuario)?;
    let c = apuracao::competencia(&competencia)?;
    Ok(Json(estado.banco.ler(move |conn| folha_complemento::complemento(conn, c)).await?))
}

#[utoipa::path(put, path = "/api/v1/folha/{competencia}/complemento/{vinculo_id}", tag = "fechamento",
    security(("sessao" = [])),
    params(
        ("competencia" = String, Path, description = "`YYYY-MM`"),
        ("vinculo_id" = String, Path, description = "Vínculo da linha"),
    ),
    request_body = MarcarComplemento,
    responses(
        (status = 200, description = "Complemento com a marca atualizada", body = ComplementoFolha),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Vínculo fora do complemento", body = CorpoErro),
        (status = 409, description = "Há versão mais nova (`versao_mudou`)", body = CorpoErro),
    ))]
pub async fn marcar_complemento_folha(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path((competencia, vinculo_id)): Path<(String, String)>,
    Json(m): Json<MarcarComplemento>,
) -> Result<Json<ComplementoFolha>, Erro> {
    exigir_edicao(&usuario)?;
    let c = apuracao::competencia(&competencia)?;
    let dados = estado
        .banco
        .escrever(move |tx| folha_complemento::marcar(tx, &usuario.id, c, &vinculo_id, &m))
        .await?;
    Ok(Json(dados))
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct VersaoDaFolha {
    /// Versão da folha; sem ela, a última (ou o rascunho).
    pub versao: Option<i64>,
}

#[utoipa::path(get, path = "/api/v1/folha/{competencia}/atestados", tag = "fechamento",
    security(("sessao" = [])),
    params(("competencia" = String, Path, description = "`YYYY-MM`"), VersaoDaFolha),
    responses(
        (status = 200, description = "O que o ZIP terá e os atestados sem documento", body = AtestadosDaFolha),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Versão inexistente", body = CorpoErro),
        (status = 422, description = "Competência inválida", body = CorpoErro),
    ))]
pub async fn atestados_folha(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(competencia): Path<String>,
    Query(q): Query<VersaoDaFolha>,
) -> Result<Json<AtestadosDaFolha>, Erro> {
    exigir_edicao(&usuario)?;
    let vis = Visibilidade::de(usuario.papel);
    let c = apuracao::competencia(&competencia)?;
    let vista =
        estado.banco.ler(move |conn| Ok(folha_atestados::selecionar(conn, vis, c, q.versao)?.vista)).await?;
    Ok(Json(vista))
}

#[utoipa::path(get, path = "/api/v1/folha/{competencia}/atestados.zip", tag = "fechamento",
    security(("sessao" = [])),
    params(("competencia" = String, Path, description = "`YYYY-MM`"), VersaoDaFolha),
    responses(
        (status = 200, description = "ZIP dos atestados (com `faltando.txt` se houver pendência)",
         body = Vec<u8>, content_type = "application/zip"),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Versão inexistente", body = CorpoErro),
        (status = 422, description = "`sem_atestados` ou competência inválida", body = CorpoErro),
    ))]
pub async fn atestados_folha_zip(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(competencia): Path<String>,
    Query(q): Query<VersaoDaFolha>,
) -> Result<Response, Erro> {
    exigir_edicao(&usuario)?;
    let vis = Visibilidade::de(usuario.papel);
    let c = apuracao::competencia(&competencia)?;
    let selecao =
        estado.banco.escrever(move |tx| folha_atestados::preparar(tx, &usuario.id, vis, c, q.versao)).await?;
    let armazem = estado.blobs.clone();
    let bytes = tokio::task::spawn_blocking(move || folha_atestados::montar(&armazem, &selecao))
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

#[utoipa::path(get, path = "/api/v1/folha-rubricas", tag = "fechamento",
    security(("sessao" = [])),
    responses(
        (status = 200, description = "Rubricas da folha vigentes", body = RubricasFolha),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
    ))]
pub async fn rubricas_folha(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
) -> Result<Json<RubricasFolha>, Erro> {
    exigir_edicao(&usuario)?;
    Ok(Json(estado.banco.ler(folha_rubricas::vigentes).await?))
}

#[utoipa::path(put, path = "/api/v1/folha-rubricas", tag = "fechamento",
    security(("sessao" = [])),
    request_body = AlterarRubricas,
    responses(
        (status = 200, description = "Versão nova das rubricas (ou a mesma, sem mudança)", body = RubricasFolha),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só a Direção", body = CorpoErro),
        (status = 409, description = "`versao_mudou`", body = CorpoErro),
        (status = 422, description = "Falta medida ou rótulo", body = CorpoErro),
    ))]
pub async fn alterar_rubricas_folha(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Json(p): Json<AlterarRubricas>,
) -> Result<Json<RubricasFolha>, Erro> {
    exigir_direcao(&usuario)?;
    Ok(Json(estado.banco.escrever(move |tx| folha_rubricas::alterar(tx, &usuario.id, &p)).await?))
}
