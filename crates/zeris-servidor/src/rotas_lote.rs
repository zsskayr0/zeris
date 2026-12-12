//! Rotas da F1, fatia 4b: alteração em lote, exportação da lista e mesclar pessoas.

use axum::Json;
use axum::extract::{Path, RawQuery, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};

use crate::erro::{CorpoErro, Erro};
use crate::exportacao::{self, Formato, PedidoExportacao};
use crate::http::{Autenticado, Estado};
use crate::lote::{self, Desfeito, PedidoLote, PedidoPrevia, Previa, ResultadoLote};
use crate::mesclagem::{self, Mesclado, PedidoMescla, PedidoPreviaMescla, PreviaMescla};
use crate::relogio;
use crate::rotas_pessoas::{chave_idempotencia, corpo_json, de_json, exigir_direcao, exigir_edicao};

// ---------- lote ----------

#[utoipa::path(post, path = "/api/v1/lotes/previa", tag = "pessoas",
    security(("sessao" = [])),
    request_body = PedidoPrevia,
    responses(
        (status = 200, description = "Item a item: atual → novo, se muda, avisos e erro. Nada é gravado", body = Previa),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo; ou campo de classe que o papel não vê", body = CorpoErro),
        (status = 422, description = "`campo_fora_do_lote` (nome, CPF, PIS, sensível, bancário), data inválida ou lista vazia", body = CorpoErro),
    ))]
pub async fn previa_lote(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Json(p): Json<PedidoPrevia>,
) -> Result<Json<Previa>, Erro> {
    exigir_edicao(&usuario)?;
    Ok(Json(estado.banco.escrever(move |tx| lote::previa(tx, &usuario.id, usuario.papel, &p)).await?))
}

#[utoipa::path(post, path = "/api/v1/lotes", tag = "pessoas",
    security(("sessao" = [])),
    params(("Idempotency-Key" = String, Header, description = "Chave única por tentativa")),
    request_body = PedidoLote,
    responses(
        (status = 200, description = "Resultado por item; item inválido ou alterado desde a prévia é pulado e listado", body = ResultadoLote),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo; ou campo de classe que o papel não vê", body = CorpoErro),
        (status = 409, description = "`chave_reutilizada`", body = CorpoErro),
        (status = 422, description = "`campo_fora_do_lote`, data inválida ou lista vazia", body = CorpoErro),
    ))]
pub async fn aplicar_lote(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    cabecalhos: HeaderMap,
    Json(p): Json<PedidoLote>,
) -> Result<Json<ResultadoLote>, Erro> {
    exigir_edicao(&usuario)?;
    let chave = chave_idempotencia(&cabecalhos)?;
    let corpo = corpo_json(&p)?;
    let v = estado
        .banco
        .escrever(move |tx| {
            crate::idempotencia::uma_vez(tx, &usuario.id, &chave, "POST /api/v1/lotes", &corpo, |tx| {
                corpo_json(&lote::aplicar(tx, &usuario.id, usuario.papel, &p)?)
            })
        })
        .await?;
    Ok(Json(de_json(v)?))
}

#[utoipa::path(post, path = "/api/v1/lotes/{id}/desfazer", tag = "pessoas",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "`lote_id` devolvido na aplicação")),
    responses(
        (status = 200, description = "Tudo revertido", body = Desfeito),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Lote inexistente", body = CorpoErro),
        (status = 409, description = "`lote_editado_depois`: algum item foi alterado depois (D17); a mensagem diz quais", body = CorpoErro),
    ))]
pub async fn desfazer_lote(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
) -> Result<Json<Desfeito>, Erro> {
    exigir_edicao(&usuario)?;
    Ok(Json(estado.banco.escrever(move |tx| lote::desfazer(tx, &usuario.id, usuario.papel, &id)).await?))
}

// ---------- exportação ----------

#[utoipa::path(get, path = "/api/v1/pessoas/exportar", tag = "pessoas",
    security(("sessao" = [])),
    params(
        ("formato" = Option<Formato>, Query, description = "`csv` (padrão; `;`, UTF-8 com BOM) ou `xlsx`"),
        ("coluna" = Option<Vec<String>>, Query, explode = true, description = "Colunas na ordem (repita a chave): matricula, nome, apelido, situacao, vinculo, inicio, cargo, departamento, equipe, ou um campo da pessoa (telefone, email, cpf…). Padrão: as da lista e telefone"),
        ("sensiveis" = Option<bool>, Query, description = "`true` para incluir colunas de classe não-geral; o acesso fica registrado"),
        ("visao" = Option<crate::pessoas::Visao>, Query, description = "Mesmos filtros da lista"),
        ("em" = Option<String>, Query, description = "Situação em (AAAA-MM-DD)"),
        ("busca" = Option<String>, Query, description = "Parte do nome"),
        ("vinculo" = Option<Vec<zeris_dominio::TipoVinculo>>, Query, explode = true, description = "Tipo do vínculo"),
        ("equipe" = Option<Vec<String>>, Query, explode = true, description = "Id da equipe"),
        ("situacao" = Option<Vec<zeris_dominio::Situacao>>, Query, explode = true, description = "Situação"),
    ),
    responses(
        (status = 200, description = "Arquivo (`text/csv` ou planilha XLSX), com fórmulas neutralizadas", content_type = "application/octet-stream", body = Vec<u8>),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Coluna de classe que o papel não vê", body = CorpoErro),
        (status = 422, description = "`coluna_sensivel_nao_marcada`, coluna ou filtro desconhecido", body = CorpoErro),
    ))]
pub async fn exportar(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    RawQuery(query): RawQuery,
) -> Result<Response, Erro> {
    let pedido = PedidoExportacao::da_query(query.as_deref())?;
    let papel = usuario.papel;
    let p = pedido.clone();
    let tabela = estado.banco.ler(move |c| exportacao::montar(c, papel, &p)).await?;
    let linhas = tabela.linhas.len();
    if pedido.sensiveis {
        let p = pedido.clone();
        estado.banco.escrever(move |tx| exportacao::registrar(tx, &usuario.id, &p, linhas)).await?;
    }
    let hoje = zeris_dominio::formatar_data(relogio::hoje());
    let (bytes, tipo, ext) = match pedido.formato {
        Formato::Csv => (exportacao::csv(&tabela), "text/csv; charset=utf-8", "csv"),
        Formato::Xlsx => (
            exportacao::xlsx(&tabela)?,
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            "xlsx",
        ),
    };
    let disposicao = HeaderValue::from_str(&format!("attachment; filename=\"pessoas-{hoje}.{ext}\""))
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

// ---------- mesclar ----------

#[utoipa::path(post, path = "/api/v1/pessoas/mesclar/previa", tag = "pessoas",
    security(("sessao" = [])),
    request_body = PedidoPreviaMescla,
    responses(
        (status = 200, description = "Campos lado a lado, padrão por campo, contagem do que será movido e bloqueio", body = PreviaMescla),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção", body = CorpoErro),
        (status = 404, description = "Pessoa inexistente ou já mesclada", body = CorpoErro),
        (status = 422, description = "A mesma pessoa dos dois lados", body = CorpoErro),
    ))]
pub async fn previa_mescla(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Json(p): Json<PedidoPreviaMescla>,
) -> Result<Json<PreviaMescla>, Erro> {
    exigir_direcao(&usuario)?;
    Ok(Json(estado.banco.ler(move |c| mesclagem::previa(c, &p)).await?))
}

#[utoipa::path(post, path = "/api/v1/pessoas/mesclar", tag = "pessoas",
    security(("sessao" = [])),
    params(("Idempotency-Key" = String, Header, description = "Chave única por tentativa")),
    request_body = PedidoMescla,
    responses(
        (status = 200, description = "Mesclado: a duplicada virou lápide e abre a sobrevivente", body = Mesclado),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção", body = CorpoErro),
        (status = 404, description = "Pessoa inexistente ou já mesclada", body = CorpoErro),
        (status = 409, description = "`pessoa_alterada` desde a prévia ou `chave_reutilizada`", body = CorpoErro),
        (status = 422, description = "`vinculos_sobrepostos`, motivo vazio ou a mesma pessoa", body = CorpoErro),
    ))]
pub async fn mesclar(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    cabecalhos: HeaderMap,
    Json(p): Json<PedidoMescla>,
) -> Result<Json<Mesclado>, Erro> {
    exigir_direcao(&usuario)?;
    let chave = chave_idempotencia(&cabecalhos)?;
    let corpo = corpo_json(&p)?;
    let v = estado
        .banco
        .escrever(move |tx| {
            crate::idempotencia::uma_vez(
                tx,
                &usuario.id,
                &chave,
                "POST /api/v1/pessoas/mesclar",
                &corpo,
                |tx| corpo_json(&mesclagem::aplicar(tx, &usuario.id, &p)?),
            )
        })
        .await?;
    Ok(Json(de_json(v)?))
}

/// Pessoa mesclada: 308 para a sobrevivente (`None` = segue normal).
pub async fn redirecionar_mesclada(estado: &Estado, id: &str) -> Result<Option<Response>, Erro> {
    let alvo = id.to_string();
    let destino = estado.banco.ler(move |c| mesclagem::destino(c, &alvo)).await?;
    Ok(destino.map(|d| {
        (StatusCode::PERMANENT_REDIRECT, [(header::LOCATION, format!("/api/v1/pessoas/{d}"))]).into_response()
    }))
}
