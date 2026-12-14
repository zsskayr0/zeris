//! F4, fatia 1: rotas da classificação em massa, das importações de pasta e do cruzamento.

use crate::cruzamento::{self, Cruzamento, LadoCruzamento};
use crate::erro::{CorpoErro, Erro};
use crate::http::{Autenticado, Estado};
use crate::importacao_documentos::{self, ImportacaoDocumentos};
use crate::pessoas::Visibilidade;
use crate::rotas_pessoas::exigir_edicao;
use crate::triagem::{self, AceitarSugestoes, LoteDesfeito, PreviaSugestoes, ResultadoItem};
use axum::Json;
use axum::extract::{Path, Query, State};
use serde::Deserialize;

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct PedidoPasta {
    /// O `grupo` da fila "A classificar".
    pub grupo: String,
}

#[utoipa::path(get, path = "/api/v1/documentos/a-classificar/sugestoes-da-pasta", tag = "documentos",
    security(("sessao" = [])),
    params(PedidoPasta),
    responses(
        (status = 200, description = "Prévia do que \"aceitar sugestões\" faria; não grava nada", body = PreviaSugestoes),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
    ))]
pub async fn sugestoes_da_pasta(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Query(p): Query<PedidoPasta>,
) -> Result<Json<PreviaSugestoes>, Erro> {
    exigir_edicao(&usuario)?;
    let vis = Visibilidade::de(usuario.papel);
    Ok(Json(estado.banco.ler(move |c| triagem::previa_sugestoes(c, vis, &p.grupo)).await?))
}

#[utoipa::path(post, path = "/api/v1/documentos/a-classificar/aceitar-sugestoes", tag = "documentos",
    security(("sessao" = [])),
    request_body = AceitarSugestoes,
    responses(
        (status = 200, description = "Resultado por documento, com o lote para desfazer", body = [ResultadoItem]),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 422, description = "Seleção vazia ou grande demais", body = CorpoErro),
    ))]
pub async fn aceitar_sugestoes(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Json(a): Json<AceitarSugestoes>,
) -> Result<Json<Vec<ResultadoItem>>, Erro> {
    exigir_edicao(&usuario)?;
    let vis = Visibilidade::de(usuario.papel);
    Ok(Json(estado.banco.escrever(move |tx| triagem::aceitar_sugestoes(tx, &usuario.id, vis, &a)).await?))
}

#[utoipa::path(post, path = "/api/v1/documentos/lotes/{id}/desfazer", tag = "documentos",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "`lote_id` da classificação em massa")),
    responses(
        (status = 200, description = "Os documentos voltaram a como estavam", body = LoteDesfeito),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Lote inexistente", body = CorpoErro),
        (status = 409, description = "Já desfeito, ou um documento mudou depois do lote", body = CorpoErro),
    ))]
pub async fn desfazer_lote_documentos(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
) -> Result<Json<LoteDesfeito>, Erro> {
    exigir_edicao(&usuario)?;
    let vis = Visibilidade::de(usuario.papel);
    Ok(Json(estado.banco.escrever(move |tx| triagem::desfazer_lote(tx, &usuario.id, vis, &id)).await?))
}

#[utoipa::path(get, path = "/api/v1/documentos/importacoes", tag = "documentos",
    security(("sessao" = [])),
    responses(
        (status = 200, description = "Importações de pasta, da mais nova para a mais antiga", body = [ImportacaoDocumentos]),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
    ))]
pub async fn listar_importacoes_documentos(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
) -> Result<Json<Vec<ImportacaoDocumentos>>, Erro> {
    exigir_edicao(&usuario)?;
    Ok(Json(estado.banco.ler(importacao_documentos::listar).await?))
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct PedidoCruzamento {
    /// Ausente = `documentos`.
    #[serde(default)]
    #[param(inline)]
    pub lado: LadoCruzamento,
    pub cursor: Option<String>,
    pub limite: Option<u32>,
}

#[utoipa::path(get, path = "/api/v1/documentos/cruzamento", tag = "documentos",
    security(("sessao" = [])),
    params(PedidoCruzamento),
    responses(
        (status = 200, description = "Atestados sem ocorrência ou ocorrências sem atestado", body = Cruzamento),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só quem vê documentos de saúde", body = CorpoErro),
    ))]
pub async fn cruzamento_de_atestados(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Query(p): Query<PedidoCruzamento>,
) -> Result<Json<Cruzamento>, Erro> {
    exigir_edicao(&usuario)?;
    let vis = Visibilidade::de(usuario.papel);
    let dados =
        estado.banco.ler(move |c| cruzamento::cruzar(c, vis, p.lado, p.cursor.as_deref(), p.limite)).await?;
    Ok(Json(dados))
}
