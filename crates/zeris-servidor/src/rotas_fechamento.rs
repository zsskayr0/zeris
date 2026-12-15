//! Rotas do fechamento da competência e das pendências de compensação (F3, fatia 3).
//! Ações: só a Direção, idempotentes. Leitura: Direção e Administrativo, com registro de acesso
//! à classe `remuneracao` (ADR 0013). A Consulta não vê nada.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use rusqlite::Transaction;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::apuracao;
use crate::erro::{CorpoErro, Erro};
use crate::fechamento::{
    self, Compensacao, Deriva, Fechamento, FiltroCompensacoes, PedidoCiente, PedidoDispensar, PedidoEnviado,
    PedidoLancarCompensacao, PedidoLevar, PedidoRetificar, SnapshotFechamento,
};
use crate::http::{Autenticado, Estado};
use crate::idempotencia;
use crate::livro::registrar_acesso;
use crate::rotas_pessoas::{chave_idempotencia, corpo_json, de_json, exigir_direcao, exigir_edicao};

/// Ação da Direção, idempotente.
async fn acao<T: Serialize + DeserializeOwned + Send + 'static>(
    estado: &Estado,
    usuario_id: String,
    cabecalhos: &HeaderMap,
    rota: &'static str,
    corpo: Value,
    f: impl FnOnce(&Transaction<'_>, &str) -> Result<T, Erro> + Send + 'static,
) -> Result<Json<T>, Erro> {
    let chave = chave_idempotencia(cabecalhos)?;
    let v = estado
        .banco
        .escrever(move |tx| {
            idempotencia::uma_vez(tx, &usuario_id, &chave, rota, &corpo, |tx| {
                corpo_json(&f(tx, &usuario_id)?)
            })
        })
        .await?;
    Ok(Json(de_json(v)?))
}

#[utoipa::path(get, path = "/api/v1/fechamentos/{competencia}", tag = "fechamento",
    security(("sessao" = [])),
    params(("competencia" = String, Path, description = "`YYYY-MM`")),
    responses(
        (status = 200, description = "Estado, versões, bloqueios, pendências (com ciente) e resumo da deriva", body = Fechamento),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 422, description = "Competência inválida", body = CorpoErro),
    ))]
pub async fn ver_fechamento(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(competencia): Path<String>,
) -> Result<Json<Fechamento>, Erro> {
    exigir_edicao(&usuario)?;
    let c = apuracao::competencia(&competencia)?;
    let f = estado
        .banco
        .escrever(move |tx| {
            registrar_acesso(
                tx,
                &usuario.id,
                "campo",
                json!({ "recurso": "fechamento", "competencia": c.to_string() }),
            )?;
            fechamento::fechamento(tx, c)
        })
        .await?;
    Ok(Json(f))
}

#[utoipa::path(post, path = "/api/v1/fechamentos/{competencia}/aprovar", tag = "fechamento",
    security(("sessao" = [])),
    params(("competencia" = String, Path, description = "`YYYY-MM`"),
           ("Idempotency-Key" = String, Header, description = "Chave única por tentativa")),
    responses(
        (status = 200, description = "Aprovada: v1 gravada (snapshot imutável)", body = Fechamento),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só a Direção", body = CorpoErro),
        (status = 409, description = "`competencia_fechada`, `apuracao_desatualizada` ou `chave_reutilizada`", body = CorpoErro),
        (status = 422, description = "`aprovacao_bloqueada` (veja `bloqueios`) ou `sem_apuracao`", body = CorpoErro),
    ))]
pub async fn aprovar_fechamento(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(competencia): Path<String>,
    cabecalhos: HeaderMap,
) -> Result<Json<Fechamento>, Erro> {
    exigir_direcao(&usuario)?;
    let c = apuracao::competencia(&competencia)?;
    acao(
        &estado,
        usuario.id,
        &cabecalhos,
        "POST /api/v1/fechamentos/{competencia}/aprovar",
        json!({ "competencia": c.to_string() }),
        move |tx, u| fechamento::aprovar(tx, u, c),
    )
    .await
}

#[utoipa::path(post, path = "/api/v1/fechamentos/{competencia}/ciente", tag = "fechamento",
    security(("sessao" = [])),
    params(("competencia" = String, Path, description = "`YYYY-MM`"),
           ("Idempotency-Key" = String, Header, description = "Chave única por tentativa")),
    request_body = PedidoCiente,
    responses(
        (status = 200, description = "Ciente marcado ou desfeito", body = Fechamento),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só a Direção", body = CorpoErro),
        (status = 409, description = "`chave_reutilizada`", body = CorpoErro),
        (status = 422, description = "`pendencia_inexistente`", body = CorpoErro),
    ))]
pub async fn ciente_pendencia_fechamento(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(competencia): Path<String>,
    cabecalhos: HeaderMap,
    Json(p): Json<PedidoCiente>,
) -> Result<Json<Fechamento>, Erro> {
    exigir_direcao(&usuario)?;
    let c = apuracao::competencia(&competencia)?;
    acao(
        &estado,
        usuario.id,
        &cabecalhos,
        "POST /api/v1/fechamentos/{competencia}/ciente",
        json!({ "competencia": c.to_string(), "pedido": p }),
        move |tx, u| fechamento::ciente(tx, u, c, &p),
    )
    .await
}

#[utoipa::path(post, path = "/api/v1/fechamentos/{competencia}/enviado", tag = "fechamento",
    security(("sessao" = [])),
    params(("competencia" = String, Path, description = "`YYYY-MM`"),
           ("Idempotency-Key" = String, Header, description = "Chave única por tentativa")),
    request_body = PedidoEnviado,
    responses(
        (status = 200, description = "Marcada como enviada (digitada na folha)", body = Fechamento),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só a Direção", body = CorpoErro),
        (status = 409, description = "`competencia_em_rascunho`, `competencia_fechada` ou `chave_reutilizada`", body = CorpoErro),
        (status = 422, description = "Data inválida ou futura", body = CorpoErro),
    ))]
pub async fn marcar_fechamento_enviado(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(competencia): Path<String>,
    cabecalhos: HeaderMap,
    Json(p): Json<PedidoEnviado>,
) -> Result<Json<Fechamento>, Erro> {
    exigir_direcao(&usuario)?;
    let c = apuracao::competencia(&competencia)?;
    acao(
        &estado,
        usuario.id,
        &cabecalhos,
        "POST /api/v1/fechamentos/{competencia}/enviado",
        json!({ "competencia": c.to_string(), "pedido": p }),
        move |tx, u| fechamento::marcar_enviado(tx, u, c, &p),
    )
    .await
}

#[utoipa::path(get, path = "/api/v1/fechamentos/{competencia}/deriva", tag = "fechamento",
    security(("sessao" = [])),
    params(("competencia" = String, Path, description = "`YYYY-MM`")),
    responses(
        (status = 200, description = "O que mudou desde a aprovação, por pessoa (vazio em rascunho)", body = Deriva),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 422, description = "Competência inválida", body = CorpoErro),
    ))]
pub async fn ver_deriva_fechamento(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(competencia): Path<String>,
) -> Result<Json<Deriva>, Erro> {
    exigir_edicao(&usuario)?;
    let c = apuracao::competencia(&competencia)?;
    let d = estado
        .banco
        .escrever(move |tx| {
            registrar_acesso(
                tx,
                &usuario.id,
                "campo",
                json!({ "recurso": "deriva", "competencia": c.to_string() }),
            )?;
            fechamento::deriva(tx, c)
        })
        .await?;
    Ok(Json(d))
}

#[utoipa::path(post, path = "/api/v1/fechamentos/{competencia}/retificar", tag = "fechamento",
    security(("sessao" = [])),
    params(("competencia" = String, Path, description = "`YYYY-MM`"),
           ("Idempotency-Key" = String, Header, description = "Chave única por tentativa")),
    request_body = PedidoRetificar,
    responses(
        (status = 200, description = "Versão nova gravada; se já enviada, pendências de compensação", body = Fechamento),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só a Direção", body = CorpoErro),
        (status = 409, description = "`competencia_em_rascunho`, `deriva_mudou`, `sem_deriva` ou `chave_reutilizada`", body = CorpoErro),
        (status = 422, description = "`motivo_obrigatorio`", body = CorpoErro),
    ))]
pub async fn retificar_fechamento(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(competencia): Path<String>,
    cabecalhos: HeaderMap,
    Json(p): Json<PedidoRetificar>,
) -> Result<Json<Fechamento>, Erro> {
    exigir_direcao(&usuario)?;
    let c = apuracao::competencia(&competencia)?;
    acao(
        &estado,
        usuario.id,
        &cabecalhos,
        "POST /api/v1/fechamentos/{competencia}/retificar",
        json!({ "competencia": c.to_string(), "pedido": p }),
        move |tx, u| fechamento::retificar(tx, u, c, &p),
    )
    .await
}

#[utoipa::path(post, path = "/api/v1/fechamentos/{competencia}/levar", tag = "fechamento",
    security(("sessao" = [])),
    params(("competencia" = String, Path, description = "`YYYY-MM`"),
           ("Idempotency-Key" = String, Header, description = "Chave única por tentativa")),
    request_body = PedidoLevar,
    responses(
        (status = 200, description = "Diferença levada para o mês seguinte; devolve o que ainda falta resolver", body = Deriva),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só a Direção", body = CorpoErro),
        (status = 409, description = "`competencia_em_rascunho`, `deriva_mudou`, `sem_deriva` ou `chave_reutilizada`", body = CorpoErro),
        (status = 422, description = "`item_sem_deriva` ou `deriva_sem_valor`", body = CorpoErro),
    ))]
pub async fn levar_deriva_fechamento(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(competencia): Path<String>,
    cabecalhos: HeaderMap,
    Json(p): Json<PedidoLevar>,
) -> Result<Json<Deriva>, Erro> {
    exigir_direcao(&usuario)?;
    let c = apuracao::competencia(&competencia)?;
    acao(
        &estado,
        usuario.id,
        &cabecalhos,
        "POST /api/v1/fechamentos/{competencia}/levar",
        json!({ "competencia": c.to_string(), "pedido": p }),
        move |tx, u| fechamento::levar(tx, u, c, &p),
    )
    .await
}

#[utoipa::path(get, path = "/api/v1/fechamentos/{competencia}/versoes/{versao}", tag = "fechamento",
    security(("sessao" = [])),
    params(("competencia" = String, Path, description = "`YYYY-MM`"),
           ("versao" = i64, Path, description = "Número da versão")),
    responses(
        (status = 200, description = "Snapshot imutável da versão", body = SnapshotFechamento),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Versão inexistente", body = CorpoErro),
        (status = 422, description = "Competência inválida", body = CorpoErro),
    ))]
pub async fn ver_versao_fechamento(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path((competencia, versao)): Path<(String, i64)>,
) -> Result<Json<SnapshotFechamento>, Erro> {
    exigir_edicao(&usuario)?;
    let c = apuracao::competencia(&competencia)?;
    let s = estado
        .banco
        .escrever(move |tx| {
            registrar_acesso(
                tx,
                &usuario.id,
                "campo",
                json!({ "recurso": "fechamento_versao", "competencia": c.to_string(), "versao": versao }),
            )?;
            fechamento::snapshot(tx, c, versao)
        })
        .await?;
    Ok(Json(s))
}

#[utoipa::path(get, path = "/api/v1/compensacoes", tag = "fechamento",
    security(("sessao" = [])),
    params(FiltroCompensacoes),
    responses(
        (status = 200, description = "Pendências de compensação (abertas primeiro)", body = Vec<Compensacao>),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 422, description = "Filtro inválido", body = CorpoErro),
    ))]
pub async fn listar_compensacoes(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Query(f): Query<FiltroCompensacoes>,
) -> Result<Json<Vec<Compensacao>>, Erro> {
    exigir_edicao(&usuario)?;
    let v = estado
        .banco
        .escrever(move |tx| {
            let v = fechamento::compensacoes(tx, &f)?;
            registrar_acesso(
                tx,
                &usuario.id,
                "campo",
                json!({ "recurso": "compensacoes", "pessoa_id": f.pessoa_id, "competencia": f.competencia }),
            )?;
            Ok(v)
        })
        .await?;
    Ok(Json(v))
}

#[utoipa::path(post, path = "/api/v1/compensacoes/{id}/lancar", tag = "fechamento",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id da pendência de compensação"),
           ("Idempotency-Key" = String, Header, description = "Chave única por tentativa")),
    request_body = PedidoLancarCompensacao,
    responses(
        (status = 200, description = "Lançada no livro (natureza `compensacao`) e fechada", body = Compensacao),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só a Direção", body = CorpoErro),
        (status = 404, description = "Pendência inexistente", body = CorpoErro),
        (status = 409, description = "`compensacao_resolvida` ou `chave_reutilizada`", body = CorpoErro),
        (status = 422, description = "Competência não posterior, data ou meio inválido", body = CorpoErro),
    ))]
pub async fn lancar_compensacao(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    cabecalhos: HeaderMap,
    Json(p): Json<PedidoLancarCompensacao>,
) -> Result<Json<Compensacao>, Erro> {
    exigir_direcao(&usuario)?;
    acao(
        &estado,
        usuario.id,
        &cabecalhos,
        "POST /api/v1/compensacoes/{id}/lancar",
        json!({ "id": id, "pedido": p }),
        move |tx, u| fechamento::lancar_compensacao(tx, u, &id, &p),
    )
    .await
}

#[utoipa::path(post, path = "/api/v1/compensacoes/{id}/dispensar", tag = "fechamento",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id da pendência de compensação"),
           ("Idempotency-Key" = String, Header, description = "Chave única por tentativa")),
    request_body = PedidoDispensar,
    responses(
        (status = 200, description = "Dispensada, com motivo", body = Compensacao),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só a Direção", body = CorpoErro),
        (status = 404, description = "Pendência inexistente", body = CorpoErro),
        (status = 409, description = "`compensacao_resolvida` ou `chave_reutilizada`", body = CorpoErro),
        (status = 422, description = "`motivo_obrigatorio`", body = CorpoErro),
    ))]
pub async fn dispensar_compensacao(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    cabecalhos: HeaderMap,
    Json(p): Json<PedidoDispensar>,
) -> Result<Json<Compensacao>, Erro> {
    exigir_direcao(&usuario)?;
    acao(
        &estado,
        usuario.id,
        &cabecalhos,
        "POST /api/v1/compensacoes/{id}/dispensar",
        json!({ "id": id, "pedido": p }),
        move |tx, u| fechamento::dispensar_compensacao(tx, u, &id, &p),
    )
    .await
}
