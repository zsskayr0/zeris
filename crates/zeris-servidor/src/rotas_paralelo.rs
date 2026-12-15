//! F4, fatia 2: rotas da competência em paralelo (D43). Só a Direção; toda leitura com valores
//! fica registrada como acesso à classe `remuneracao`.

use axum::Json;
use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::json;

use crate::blobs::ErroBlob;
use crate::erro::{CorpoErro, Erro};
use crate::http::{Autenticado, Estado};
use crate::paralelo::{self, CasarNome, Classificar, MapearColuna, ParaleloVista};
use crate::rotas_pessoas::exigir_direcao;
use crate::{apuracao, exportacao, livro};

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct NomeDoArquivo {
    pub nome: Option<String>,
}

#[utoipa::path(get, path = "/api/v1/paralelo/{competencia}", tag = "paralelo",
    security(("sessao" = [])),
    params(("competencia" = String, Path, description = "`YYYY-MM`")),
    responses(
        (status = 200, description = "Planilha × ZERIS (vazio se nada foi enviado)", body = ParaleloVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só a Direção", body = CorpoErro),
        (status = 422, description = "Competência inválida", body = CorpoErro),
    ))]
pub async fn paralelo_da_competencia(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(competencia): Path<String>,
) -> Result<Json<ParaleloVista>, Erro> {
    exigir_direcao(&usuario)?;
    let c = apuracao::competencia(&competencia)?;
    let v = estado
        .banco
        .escrever(move |tx| {
            let v = paralelo::vista(tx, c)?;
            if v.arquivo.is_some() {
                livro::registrar_acesso(tx, &usuario.id, "campo", json!({ "paralelo": c.to_string() }))?;
            }
            Ok(v)
        })
        .await?;
    Ok(Json(v))
}

#[utoipa::path(post, path = "/api/v1/paralelo/{competencia}/arquivo", tag = "paralelo",
    security(("sessao" = [])),
    params(("competencia" = String, Path, description = "`YYYY-MM`"), NomeDoArquivo),
    request_body(content = Vec<u8>, content_type = "application/octet-stream",
        description = "O XLSX da planilha \"Cálculo de Benefícios\""),
    responses(
        (status = 201, description = "Planilha guardada e comparada", body = ParaleloVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só a Direção", body = CorpoErro),
        (status = 413, description = "Arquivo grande demais", body = CorpoErro),
        (status = 422, description = "`planilha_invalida` ou competência inválida", body = CorpoErro),
    ))]
pub async fn enviar_paralelo(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(competencia): Path<String>,
    Query(q): Query<NomeDoArquivo>,
    corpo: Result<Bytes, BytesRejection>,
) -> Result<(StatusCode, Json<ParaleloVista>), Erro> {
    exigir_direcao(&usuario)?;
    let c = apuracao::competencia(&competencia)?;
    let limite = estado.config.limite_upload_bytes;
    let grande =
        move || Erro::GrandeDemais(format!("o arquivo pode ter no máximo {} MB", limite / (1024 * 1024)));
    let corpo = corpo.map_err(|e| {
        if e.status() == StatusCode::PAYLOAD_TOO_LARGE {
            grande()
        } else {
            Erro::Invalido("o envio do arquivo foi interrompido".into())
        }
    })?;
    // Lê antes de guardar: o que não é a planilha não entra no armazém.
    let bytes = corpo.clone();
    let lida = tokio::task::spawn_blocking(move || paralelo::ler_planilha(&bytes))
        .await
        .map_err(|e| Erro::interno(format!("leitura da planilha falhou: {e}")))??;
    let armazem = estado.blobs.clone();
    let blob = tokio::task::spawn_blocking(move || armazem.gravar(corpo.as_ref()))
        .await
        .map_err(|e| Erro::interno(format!("tarefa de arquivo falhou: {e}")))?
        .map_err(|e| match e {
            ErroBlob::GrandeDemais { .. } => grande(),
            ErroBlob::TipoNaoPermitido | ErroBlob::Vazio => Erro::InvalidoCodigo {
                codigo: "planilha_invalida",
                mensagem: "o arquivo não é um XLSX".into(),
            },
            e => Erro::interno(format!("falha ao guardar o arquivo: {e}")),
        })?;
    let tamanho = i64::try_from(blob.tamanho).map_err(|_| Erro::interno("tamanho"))?;
    let v = estado
        .banco
        .escrever(move |tx| {
            paralelo::enviar(tx, &usuario.id, c, &blob.sha256, tamanho, q.nome.as_deref(), &lida)
        })
        .await?;
    Ok((StatusCode::CREATED, Json(v)))
}

#[utoipa::path(put, path = "/api/v1/paralelo/{competencia}/colunas", tag = "paralelo",
    security(("sessao" = [])),
    params(("competencia" = String, Path, description = "`YYYY-MM`")),
    request_body = MapearColuna,
    responses(
        (status = 200, description = "Coluna lembrada; comparação refeita", body = ParaleloVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só a Direção", body = CorpoErro),
        (status = 404, description = "Sem planilha ou sem a aba", body = CorpoErro),
        (status = 422, description = "Coluna sem cabeçalho ou campo da outra aba", body = CorpoErro),
    ))]
pub async fn mapear_coluna_paralelo(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(competencia): Path<String>,
    Json(p): Json<MapearColuna>,
) -> Result<Json<ParaleloVista>, Erro> {
    exigir_direcao(&usuario)?;
    let c = apuracao::competencia(&competencia)?;
    Ok(Json(estado.banco.escrever(move |tx| paralelo::mapear(tx, &usuario.id, c, &p)).await?))
}

#[utoipa::path(put, path = "/api/v1/paralelo/{competencia}/casamentos", tag = "paralelo",
    security(("sessao" = [])),
    params(("competencia" = String, Path, description = "`YYYY-MM`")),
    request_body = CasarNome,
    responses(
        (status = 200, description = "Nome casado, ignorado ou solto", body = ParaleloVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só a Direção", body = CorpoErro),
        (status = 422, description = "Pessoa inexistente ou nome vazio", body = CorpoErro),
    ))]
pub async fn casar_nome_paralelo(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(competencia): Path<String>,
    Json(p): Json<CasarNome>,
) -> Result<Json<ParaleloVista>, Erro> {
    exigir_direcao(&usuario)?;
    let c = apuracao::competencia(&competencia)?;
    Ok(Json(estado.banco.escrever(move |tx| paralelo::casar(tx, &usuario.id, c, &p)).await?))
}

#[utoipa::path(put, path = "/api/v1/paralelo/{competencia}/classificacoes", tag = "paralelo",
    security(("sessao" = [])),
    params(("competencia" = String, Path, description = "`YYYY-MM`")),
    request_body = Classificar,
    responses(
        (status = 200, description = "Classificações gravadas (várias de uma vez)", body = ParaleloVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só a Direção", body = CorpoErro),
        (status = 409, description = "`sem_diferenca`: a diferença não existe mais", body = CorpoErro),
        (status = 422, description = "`texto_obrigatorio`", body = CorpoErro),
    ))]
pub async fn classificar_paralelo(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(competencia): Path<String>,
    Json(p): Json<Classificar>,
) -> Result<Json<ParaleloVista>, Erro> {
    exigir_direcao(&usuario)?;
    let c = apuracao::competencia(&competencia)?;
    Ok(Json(estado.banco.escrever(move |tx| paralelo::classificar(tx, &usuario.id, c, &p)).await?))
}

#[utoipa::path(get, path = "/api/v1/paralelo/{competencia}/diferencas.csv", tag = "paralelo",
    security(("sessao" = [])),
    params(("competencia" = String, Path, description = "`YYYY-MM`")),
    responses(
        (status = 200, description = "Diferenças e nomes sem correspondência", body = String, content_type = "text/csv"),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só a Direção", body = CorpoErro),
        (status = 422, description = "Competência inválida", body = CorpoErro),
    ))]
pub async fn csv_paralelo(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(competencia): Path<String>,
) -> Result<Response, Erro> {
    exigir_direcao(&usuario)?;
    let c = apuracao::competencia(&competencia)?;
    let tabela = estado
        .banco
        .escrever(move |tx| {
            let v = paralelo::vista(tx, c)?;
            livro::registrar_acesso(tx, &usuario.id, "exportacao", json!({ "paralelo": c.to_string() }))?;
            Ok(paralelo::tabela(&v))
        })
        .await?;
    let disposicao = HeaderValue::from_str(&format!("attachment; filename=\"paralelo-{c}.csv\""))
        .map_err(|e| Erro::interno(e.to_string()))?;
    Ok((
        [
            (header::CONTENT_TYPE, HeaderValue::from_static("text/csv; charset=utf-8")),
            (header::CONTENT_DISPOSITION, disposicao),
            (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
        ],
        exportacao::csv(&tabela),
    )
        .into_response())
}
