//! Rotas do livro de pagamentos (F3, fatia 1). Escrita (lançamento, estorno, quitação): só a
//! Direção. Leitura: Direção e Administrativo, com registro de acesso à classe `remuneracao`
//! (ADR 0013). A Consulta não vê valores.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::json;

use crate::erro::{CorpoErro, Erro};
use crate::http::{Autenticado, Estado};
use crate::livro::{
    self, AbaExtras, Extrato, LancamentoVista, ListaExtras, NovoLancamento, PedidoEstorno, PedidoQuitacao,
};
use crate::rotas_pessoas::{chave_idempotencia, corpo_json, de_json, exigir_direcao, exigir_edicao};
use crate::{exportacao, idempotencia, relogio};

#[utoipa::path(post, path = "/api/v1/lancamentos", tag = "livro",
    security(("sessao" = [])),
    params(("Idempotency-Key" = String, Header, description = "Chave única por tentativa")),
    request_body = NovoLancamento,
    responses(
        (status = 201, description = "Lançado", body = LancamentoVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só a Direção", body = CorpoErro),
        (status = 409, description = "`chave_reutilizada`", body = CorpoErro),
        (status = 422, description = "Vínculo/fornecedor, competência, valor ou `comprovante_inexistente`", body = CorpoErro),
    ))]
pub async fn lancar(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    cabecalhos: HeaderMap,
    Json(n): Json<NovoLancamento>,
) -> Result<(StatusCode, Json<LancamentoVista>), Erro> {
    exigir_direcao(&usuario)?;
    let chave = chave_idempotencia(&cabecalhos)?;
    let corpo = corpo_json(&n)?;
    let v = estado
        .banco
        .escrever(move |tx| {
            idempotencia::uma_vez(tx, &usuario.id, &chave, "POST /api/v1/lancamentos", &corpo, |tx| {
                let id = livro::lancar(tx, &usuario.id, &n)?;
                corpo_json(&livro::lancamento(tx, &id)?)
            })
        })
        .await?;
    Ok((StatusCode::CREATED, Json(de_json(v)?)))
}

#[utoipa::path(post, path = "/api/v1/lancamentos/{id}/estorno", tag = "livro",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do lançamento original"),
           ("Idempotency-Key" = String, Header, description = "Chave única por tentativa")),
    request_body = PedidoEstorno,
    responses(
        (status = 201, description = "Estorno lançado; os extras do original voltam a \"a pagar\"", body = LancamentoVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só a Direção", body = CorpoErro),
        (status = 404, description = "Lançamento inexistente", body = CorpoErro),
        (status = 409, description = "`ja_estornado` ou `chave_reutilizada`", body = CorpoErro),
        (status = 422, description = "`estorno_de_estorno` ou sem motivo", body = CorpoErro),
    ))]
pub async fn estornar(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    cabecalhos: HeaderMap,
    Json(p): Json<PedidoEstorno>,
) -> Result<(StatusCode, Json<LancamentoVista>), Erro> {
    exigir_direcao(&usuario)?;
    let chave = chave_idempotencia(&cabecalhos)?;
    let corpo = corpo_json(&json!({ "id": id, "pedido": p }))?;
    let v = estado
        .banco
        .escrever(move |tx| {
            idempotencia::uma_vez(
                tx,
                &usuario.id,
                &chave,
                "POST /api/v1/lancamentos/{id}/estorno",
                &corpo,
                |tx| {
                    let novo = livro::estornar(tx, &usuario.id, &id, &p)?;
                    corpo_json(&livro::lancamento(tx, &novo)?)
                },
            )
        })
        .await?;
    Ok((StatusCode::CREATED, Json(de_json(v)?)))
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct PedidoExtras {
    /// `a_pagar` (padrão) ou `pagos`.
    #[serde(default)]
    pub aba: AbaExtras,
    /// Extras a partir deste dia (`YYYY-MM-DD`).
    pub de: Option<String>,
    /// Extras até este dia, inclusive.
    pub ate: Option<String>,
}

#[utoipa::path(get, path = "/api/v1/extras", tag = "livro",
    security(("sessao" = [])),
    params(PedidoExtras),
    responses(
        (status = 200, description = "Extras da aba por beneficiário, com total e a data sugerida (5 ou 20)", body = ListaExtras),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 422, description = "Data inválida", body = CorpoErro),
    ))]
pub async fn listar_extras(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Query(p): Query<PedidoExtras>,
) -> Result<Json<ListaExtras>, Erro> {
    exigir_edicao(&usuario)?;
    let de = crate::pessoas::data_opcional(p.de.as_deref(), "de")?;
    let ate = crate::pessoas::data_opcional(p.ate.as_deref(), "até")?;
    let ver_pix = usuario.papel.ve_classe(zeris_dominio::acesso::ClasseSensibilidade::Bancario);
    let aba = p.aba;
    let lista = estado
        .banco
        .escrever(move |tx| {
            livro::registrar_acesso(tx, &usuario.id, "campo", json!({ "recurso": "extras", "aba": aba }))?;
            livro::listar_extras(tx, aba, de, ate, ver_pix, relogio::hoje())
        })
        .await?;
    Ok(Json(lista))
}

#[utoipa::path(post, path = "/api/v1/extras/quitacoes", tag = "livro",
    security(("sessao" = [])),
    params(("Idempotency-Key" = String, Header, description = "Chave única por tentativa: repetir não paga de novo")),
    request_body = PedidoQuitacao,
    responses(
        (status = 201, description = "Um lançamento PIX quitando os extras", body = LancamentoVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só a Direção", body = CorpoErro),
        (status = 409, description = "`extra_ja_pago` ou `chave_reutilizada`", body = CorpoErro),
        (status = 422, description = "`extra_inexistente`, `beneficiarios_diferentes`, `meios_diferentes`, `extra_holerite_a_definir`, `valor_obrigatorio`, `motivo_obrigatorio`", body = CorpoErro),
    ))]
pub async fn quitar_extras(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    cabecalhos: HeaderMap,
    Json(p): Json<PedidoQuitacao>,
) -> Result<(StatusCode, Json<LancamentoVista>), Erro> {
    exigir_direcao(&usuario)?;
    let chave = chave_idempotencia(&cabecalhos)?;
    let corpo = corpo_json(&p)?;
    let v = estado
        .banco
        .escrever(move |tx| {
            idempotencia::uma_vez(tx, &usuario.id, &chave, "POST /api/v1/extras/quitacoes", &corpo, |tx| {
                let id = livro::quitar(tx, &usuario.id, &p)?;
                corpo_json(&livro::lancamento(tx, &id)?)
            })
        })
        .await?;
    Ok((StatusCode::CREATED, Json(de_json(v)?)))
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct PedidoExtrato {
    /// Competência inicial (`YYYY-MM`).
    pub de: Option<String>,
    /// Competência final, inclusive.
    pub ate: Option<String>,
    /// Só na exportação: `csv` (padrão) ou `xlsx`.
    pub formato: Option<String>,
}

#[utoipa::path(get, path = "/api/v1/pessoas/{id}/extrato", tag = "livro",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id da pessoa"), PedidoExtrato),
    responses(
        (status = 200, description = "Lançamentos por competência, com os estornos", body = Extrato),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Pessoa inexistente", body = CorpoErro),
        (status = 422, description = "Competência inválida", body = CorpoErro),
    ))]
pub async fn extrato(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Query(p): Query<PedidoExtrato>,
) -> Result<Json<Extrato>, Erro> {
    exigir_edicao(&usuario)?;
    let e = estado
        .banco
        .escrever(move |tx| {
            let e = livro::extrato(tx, &id, p.de.as_deref(), p.ate.as_deref())?;
            livro::registrar_acesso(
                tx,
                &usuario.id,
                "campo",
                json!({ "recurso": "extrato", "pessoa_id": id }),
            )?;
            Ok(e)
        })
        .await?;
    Ok(Json(e))
}

#[utoipa::path(get, path = "/api/v1/pessoas/{id}/extrato/exportar", tag = "livro",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id da pessoa"), PedidoExtrato),
    responses(
        (status = 200, description = "Extrato em CSV (`;`, UTF-8) ou XLSX, com fórmulas neutralizadas", content_type = "application/octet-stream", body = Vec<u8>),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Pessoa inexistente", body = CorpoErro),
        (status = 422, description = "Competência ou formato inválido", body = CorpoErro),
    ))]
pub async fn exportar_extrato(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Query(p): Query<PedidoExtrato>,
) -> Result<Response, Erro> {
    exigir_edicao(&usuario)?;
    let xlsx = match p.formato.as_deref() {
        None | Some("csv") => false,
        Some("xlsx") => true,
        Some(_) => return Err(Erro::Invalido("formato: csv ou xlsx".into())),
    };
    let e = estado
        .banco
        .escrever(move |tx| {
            let e = livro::extrato(tx, &id, p.de.as_deref(), p.ate.as_deref())?;
            let linhas: usize = e.competencias.iter().map(|c| c.lancamentos.len()).sum();
            livro::registrar_acesso(
                tx,
                &usuario.id,
                "exportacao",
                json!({ "recurso": "extrato", "pessoa_id": id, "formato": if xlsx { "xlsx" } else { "csv" }, "linhas": linhas }),
            )?;
            Ok(e)
        })
        .await?;
    let tabela = livro::tabela_extrato(&e);
    let (bytes, tipo, ext) = if xlsx {
        (
            exportacao::xlsx_com_aba(&tabela, "Extrato")?,
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            "xlsx",
        )
    } else {
        (exportacao::csv(&tabela), "text/csv; charset=utf-8", "csv")
    };
    let hoje = zeris_dominio::formatar_data(relogio::hoje());
    let disposicao = HeaderValue::from_str(&format!("attachment; filename=\"extrato-{hoje}.{ext}\""))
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
