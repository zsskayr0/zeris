//! Rotas da importação de ocorrências pelo modelo do ZERIS (D51). Só a Direção: o arquivo pode
//! trazer atestados (saúde) e nomes de todo o histórico.

use axum::Json;
use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;

use crate::blobs::ErroBlob;
use crate::erro::{CorpoErro, Erro};
use crate::http::{Autenticado, Estado};
use crate::idempotencia;
use crate::importacao_ocorrencias::{
    self as importacao, ImportacaoResumida, ImportacaoVista, PedidoAplicar, PedidoDecisoes,
};
use crate::rotas_pessoas::{chave_idempotencia, corpo_json, de_json, exigir_direcao};
use crate::{exportacao, relogio, snapshot};

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ParametrosEnvio {
    /// Nome do arquivo, para a lista de importações.
    pub nome: Option<String>,
}

#[utoipa::path(post, path = "/api/v1/importacoes/ocorrencias", tag = "importacao", operation_id = "enviar_importacao_ocorrencias",
    security(("sessao" = [])),
    params(ParametrosEnvio),
    request_body(content = Vec<u8>, content_type = "application/octet-stream", description = "XLSX ou CSV (UTF-8, `;` ou `,`) no modelo do ZERIS"),
    responses(
        (status = 201, description = "Lote novo, já analisado (as linhas lidas e a prévia)", body = ImportacaoVista),
        (status = 200, description = "O mesmo arquivo já tinha lote: reaberto como está", body = ImportacaoVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só a Direção", body = CorpoErro),
        (status = 413, description = "Arquivo grande demais", body = CorpoErro),
        (status = 422, description = "`planilha_invalida`: não é XLSX nem CSV, ou sem o cabeçalho Pessoa, Tipo e Início", body = CorpoErro),
    ))]
pub async fn enviar(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Query(q): Query<ParametrosEnvio>,
    corpo: Result<Bytes, BytesRejection>,
) -> Result<(StatusCode, Json<ImportacaoVista>), Erro> {
    exigir_direcao(&usuario)?;
    let limite = estado.config.limite_upload_bytes;
    let corpo = corpo.map_err(|e| {
        if e.status() == StatusCode::PAYLOAD_TOO_LARGE {
            Erro::GrandeDemais(format!("o arquivo pode ter no máximo {} MB", limite / (1024 * 1024)))
        } else {
            Erro::Invalido("o envio do arquivo foi interrompido".into())
        }
    })?;
    // Lê antes de guardar: arquivo fora do modelo não entra no armazém.
    let bytes = corpo.clone();
    let arquivo = tokio::task::spawn_blocking(move || importacao::ler_arquivo(&bytes))
        .await
        .map_err(|e| Erro::interno(format!("leitura da planilha falhou: {e}")))??;
    let armazem = estado.blobs.clone();
    let mime = arquivo.mime;
    let blob = tokio::task::spawn_blocking(move || armazem.gravar_conferido(corpo.as_ref(), mime))
        .await
        .map_err(|e| Erro::interno(format!("tarefa de arquivo falhou: {e}")))?
        .map_err(|e| match e {
            ErroBlob::GrandeDemais { limite } => {
                Erro::GrandeDemais(format!("o arquivo pode ter no máximo {} MB", limite / (1024 * 1024)))
            }
            ErroBlob::TipoNaoPermitido | ErroBlob::Vazio => {
                Erro::InvalidoCodigo { codigo: "planilha_invalida", mensagem: "o arquivo está vazio".into() }
            }
            e => Erro::interno(format!("falha ao guardar o arquivo: {e}")),
        })?;
    let tamanho = i64::try_from(blob.tamanho).map_err(|_| Erro::interno("tamanho"))?;
    let (vista, novo) = estado
        .banco
        .escrever(move |tx| {
            let (id, novo) =
                importacao::enviar(tx, &usuario.id, &blob.sha256, tamanho, q.nome.as_deref(), &arquivo)?;
            Ok((importacao::vista(tx, &id)?, novo))
        })
        .await?;
    Ok((if novo { StatusCode::CREATED } else { StatusCode::OK }, Json(vista)))
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ParametrosLista {
    /// Só as ainda não aplicadas nem canceladas.
    #[serde(default)]
    pub abertos: bool,
}

#[utoipa::path(get, path = "/api/v1/importacoes", tag = "importacao", operation_id = "listar_importacoes",
    security(("sessao" = [])),
    params(ParametrosLista),
    responses(
        (status = 200, description = "Importações, da mais recente para a mais antiga", body = [ImportacaoResumida]),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só a Direção", body = CorpoErro),
    ))]
pub async fn listar(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Query(q): Query<ParametrosLista>,
) -> Result<Json<Vec<ImportacaoResumida>>, Erro> {
    exigir_direcao(&usuario)?;
    Ok(Json(estado.banco.ler(move |c| importacao::listar(c, q.abertos)).await?))
}

#[utoipa::path(get, path = "/api/v1/importacoes/{id}", tag = "importacao", operation_id = "obter_importacao",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id da importação")),
    responses(
        (status = 200, description = "Prévia recalculada agora: pessoas, tipos, linhas, contagens e pendências; depois de aplicada, o relatório", body = ImportacaoVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só a Direção", body = CorpoErro),
        (status = 404, description = "Importação inexistente", body = CorpoErro),
    ))]
pub async fn uma(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
) -> Result<Json<ImportacaoVista>, Erro> {
    exigir_direcao(&usuario)?;
    Ok(Json(estado.banco.ler(move |c| importacao::vista(c, &id)).await?))
}

#[utoipa::path(put, path = "/api/v1/importacoes/{id}/decisoes", tag = "importacao", operation_id = "decidir_importacao",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id da importação")),
    request_body = PedidoDecisoes,
    responses(
        (status = 200, description = "Decisões gravadas; devolve a prévia nova", body = ImportacaoVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só a Direção", body = CorpoErro),
        (status = 404, description = "Importação inexistente", body = CorpoErro),
        (status = 409, description = "`registro_alterado` (versão velha) ou `importacao_encerrada`", body = CorpoErro),
        (status = 422, description = "Pessoa, linha ou tipo inexistente", body = CorpoErro),
    ))]
pub async fn decidir(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(p): Json<PedidoDecisoes>,
) -> Result<Json<ImportacaoVista>, Erro> {
    exigir_direcao(&usuario)?;
    Ok(Json(estado.banco.escrever(move |tx| importacao::decidir(tx, &id, &p)).await?))
}

#[utoipa::path(post, path = "/api/v1/importacoes/{id}/aplicar", tag = "importacao", operation_id = "aplicar_importacao",
    security(("sessao" = [])),
    params(
        ("id" = String, Path, description = "Id da importação"),
        ("Idempotency-Key" = String, Header, description = "Chave única por tentativa"),
    ),
    request_body = PedidoAplicar,
    responses(
        (status = 200, description = "Aplicada numa transação, com snapshot do banco antes. Desfazer: `POST /lotes/{id}/desfazer` com o id da importação", body = ImportacaoVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só a Direção", body = CorpoErro),
        (status = 404, description = "Importação inexistente", body = CorpoErro),
        (status = 409, description = "`importacao_pendente`, `importacao_encerrada` ou `registro_alterado`", body = CorpoErro),
    ))]
pub async fn aplicar(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    cabecalhos: HeaderMap,
    Path(id): Path<String>,
    Json(p): Json<PedidoAplicar>,
) -> Result<Json<ImportacaoVista>, Erro> {
    exigir_direcao(&usuario)?;
    let chave = chave_idempotencia(&cabecalhos)?;
    // Snapshot verificado antes de gravar (D33: roda em produção).
    let (banco, dir) = (estado.banco.clone(), estado.config.dir_snapshots());
    let rotulo = format!(
        "pre-importacao-{}",
        id.chars().filter(char::is_ascii_alphanumeric).take(12).collect::<String>()
    );
    tokio::task::spawn_blocking(move || banco.com_conexao_escrita(|c| snapshot::criar(c, &dir, &rotulo)))
        .await
        .map_err(|e| Erro::interno(format!("snapshot falhou: {e}")))??;
    let corpo = corpo_json(&p)?;
    let v = estado
        .banco
        .escrever(move |tx| {
            idempotencia::uma_vez(
                tx,
                &usuario.id,
                &chave,
                "POST /api/v1/importacoes/{id}/aplicar",
                &corpo,
                |tx| corpo_json(&importacao::aplicar(tx, &usuario.id, &id, &p)?),
            )
        })
        .await?;
    Ok(Json(de_json(v)?))
}

#[utoipa::path(post, path = "/api/v1/importacoes/{id}/cancelar", tag = "importacao", operation_id = "cancelar_importacao",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id da importação")),
    responses(
        (status = 200, description = "Cancelada; o mesmo arquivo pode ser enviado de novo", body = ImportacaoVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só a Direção", body = CorpoErro),
        (status = 404, description = "Importação inexistente", body = CorpoErro),
        (status = 409, description = "`importacao_encerrada`", body = CorpoErro),
    ))]
pub async fn cancelar(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
) -> Result<Json<ImportacaoVista>, Erro> {
    exigir_direcao(&usuario)?;
    Ok(Json(estado.banco.escrever(move |tx| importacao::cancelar(tx, &usuario.id, &id)).await?))
}

#[utoipa::path(get, path = "/api/v1/importacoes/{id}/relatorio.csv", tag = "importacao", operation_id = "relatorio_importacao",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id da importação")),
    responses(
        (status = 200, description = "CSV (`;`, UTF-8) com o resultado de cada linha do arquivo, fórmulas neutralizadas", content_type = "text/csv", body = Vec<u8>),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só a Direção", body = CorpoErro),
        (status = 404, description = "Importação inexistente", body = CorpoErro),
    ))]
pub async fn relatorio(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
) -> Result<Response, Erro> {
    exigir_direcao(&usuario)?;
    let tabela = estado.banco.ler(move |c| importacao::relatorio(c, &id)).await?;
    let hoje = zeris_dominio::formatar_data(relogio::hoje());
    let disposicao =
        HeaderValue::from_str(&format!("attachment; filename=\"importacao-ocorrencias-{hoje}.csv\""))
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

fn anexo(tipo: &'static str, nome: &'static str, corpo: Vec<u8>) -> Result<Response, Erro> {
    let disposicao = HeaderValue::from_str(&format!("attachment; filename=\"{nome}\""))
        .map_err(|e| Erro::interno(e.to_string()))?;
    Ok((
        [
            (header::CONTENT_TYPE, HeaderValue::from_static(tipo)),
            (header::CONTENT_DISPOSITION, disposicao),
            (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
        ],
        corpo,
    )
        .into_response())
}

#[utoipa::path(get, path = "/api/v1/importacoes/ocorrencias/modelo.xlsx", tag = "importacao",
    operation_id = "modelo_importacao_ocorrencias_xlsx",
    security(("sessao" = [])),
    responses(
        (status = 200, description = "Modelo: cabeçalho e aba Tipos, sem dados de pessoas", content_type = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", body = Vec<u8>),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só a Direção", body = CorpoErro),
    ))]
pub async fn modelo_xlsx(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
) -> Result<Response, Erro> {
    exigir_direcao(&usuario)?;
    let bytes = estado.banco.ler(importacao::modelo_xlsx).await?;
    anexo(importacao::MIME_XLSX, "modelo-ocorrencias.xlsx", bytes)
}

#[utoipa::path(get, path = "/api/v1/importacoes/ocorrencias/modelo.csv", tag = "importacao",
    operation_id = "modelo_importacao_ocorrencias_csv",
    security(("sessao" = [])),
    responses(
        (status = 200, description = "Modelo: só o cabeçalho (`;`, UTF-8 com BOM)", content_type = "text/csv", body = Vec<u8>),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só a Direção", body = CorpoErro),
    ))]
pub async fn modelo_csv(Autenticado(usuario): Autenticado) -> Result<Response, Erro> {
    exigir_direcao(&usuario)?;
    anexo("text/csv; charset=utf-8", "modelo-ocorrencias.csv", importacao::modelo_csv().into_bytes())
}
