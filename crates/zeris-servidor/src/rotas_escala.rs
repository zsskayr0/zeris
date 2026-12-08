//! Rotas da escala-base, do "Agora" e dos feriados (F1, fatia 2).

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use serde::Deserialize;
use zeris_dominio::escala::ler_instante;
use zeris_dominio::ler_data;

use crate::erro::{CorpoErro, Erro};
use crate::escala::{self, Agora, AlteracaoFeriado, EscalaDia, FeriadoVista, NovoFeriado, SugestaoFeriado};
use crate::http::{Autenticado, Estado};
use crate::pessoas::Visibilidade;
use crate::relogio;
use crate::rotas_pessoas::exigir_direcao;

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ConsultaAgora {
    /// Hora local `YYYY-MM-DDTHH:MM` (fuso America/Sao_Paulo). Sem ela, agora.
    #[serde(default)]
    pub em: Option<String>,
}

#[utoipa::path(get, path = "/api/v1/agora", tag = "escala",
    security(("sessao" = [])),
    params(ConsultaAgora),
    responses(
        (status = 200, description = "Plantão em curso, a seguir e expediente do dia", body = Agora),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 422, description = "`em` inválido", body = CorpoErro),
    ))]
pub async fn agora(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Query(q): Query<ConsultaAgora>,
) -> Result<Json<Agora>, Erro> {
    let em = match q.em.as_deref() {
        Some(t) => {
            ler_instante(t).ok_or_else(|| Erro::Invalido("`em` inválido (use AAAA-MM-DDTHH:MM)".into()))?
        }
        None => relogio::agora_local(),
    };
    let vis = Visibilidade::de(usuario.papel);
    Ok(Json(estado.banco.ler(move |c| escala::agora(c, vis, em)).await?))
}

#[utoipa::path(get, path = "/api/v1/escala/{dia}", tag = "escala",
    security(("sessao" = [])),
    params(("dia" = String, Path, description = "Data `YYYY-MM-DD`")),
    responses(
        (status = 200, description = "Plantões que começam no dia e expediente", body = EscalaDia),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 422, description = "Data inválida", body = CorpoErro),
    ))]
pub async fn escala_do_dia(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(dia): Path<String>,
) -> Result<Json<EscalaDia>, Erro> {
    let dia = ler_data(&dia).map_err(|_| Erro::Invalido("data inválida (use AAAA-MM-DD)".into()))?;
    let vis = Visibilidade::de(usuario.papel);
    Ok(Json(estado.banco.ler(move |c| escala::escala_do_dia(c, vis, dia)).await?))
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ConsultaFeriados {
    /// Só os feriados deste ano.
    #[serde(default)]
    pub ano: Option<i32>,
}

#[utoipa::path(get, path = "/api/v1/feriados", tag = "escala",
    security(("sessao" = [])),
    params(ConsultaFeriados),
    responses(
        (status = 200, description = "Feriados em ordem de data", body = [FeriadoVista]),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
    ))]
pub async fn listar_feriados(
    State(estado): State<Estado>,
    _: Autenticado,
    Query(q): Query<ConsultaFeriados>,
) -> Result<Json<Vec<FeriadoVista>>, Erro> {
    Ok(Json(estado.banco.ler(move |c| escala::listar_feriados(c, q.ano)).await?))
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ConsultaSugestoes {
    pub ano: i32,
}

#[utoipa::path(get, path = "/api/v1/feriados/sugestoes", tag = "escala",
    security(("sessao" = [])),
    params(ConsultaSugestoes),
    responses(
        (status = 200, description = "Feriados nacionais de data fixa, com a lei; a Direção confirma um a um", body = [SugestaoFeriado]),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 422, description = "Ano fora da faixa", body = CorpoErro),
    ))]
pub async fn sugestoes_feriados(
    State(estado): State<Estado>,
    _: Autenticado,
    Query(q): Query<ConsultaSugestoes>,
) -> Result<Json<Vec<SugestaoFeriado>>, Erro> {
    Ok(Json(estado.banco.ler(move |c| escala::sugestoes(c, q.ano)).await?))
}

#[utoipa::path(post, path = "/api/v1/feriados", tag = "escala",
    security(("sessao" = [])),
    request_body = NovoFeriado,
    responses(
        (status = 201, description = "Feriado cadastrado", body = FeriadoVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção", body = CorpoErro),
        (status = 409, description = "`feriado_existente`", body = CorpoErro),
        (status = 422, description = "Data ou nome inválidos", body = CorpoErro),
    ))]
pub async fn criar_feriado(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Json(n): Json<NovoFeriado>,
) -> Result<(StatusCode, Json<FeriadoVista>), Erro> {
    exigir_direcao(&usuario)?;
    let f = estado
        .banco
        .escrever(move |tx| {
            let id = escala::criar_feriado(tx, &usuario.id, &n)?;
            escala::feriado(tx, &id)
        })
        .await?;
    Ok((StatusCode::CREATED, Json(f)))
}

#[utoipa::path(patch, path = "/api/v1/feriados/{id}", tag = "escala",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do feriado")),
    request_body = AlteracaoFeriado,
    responses(
        (status = 200, description = "Feriado corrigido", body = FeriadoVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção", body = CorpoErro),
        (status = 404, description = "Feriado inexistente", body = CorpoErro),
        (status = 409, description = "`registro_alterado` ou `feriado_existente`", body = CorpoErro),
        (status = 422, description = "Data ou nome inválidos", body = CorpoErro),
    ))]
pub async fn alterar_feriado(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(a): Json<AlteracaoFeriado>,
) -> Result<Json<FeriadoVista>, Erro> {
    exigir_direcao(&usuario)?;
    Ok(Json(
        estado
            .banco
            .escrever(move |tx| {
                escala::alterar_feriado(tx, &usuario.id, &id, &a)?;
                escala::feriado(tx, &id)
            })
            .await?,
    ))
}

#[utoipa::path(delete, path = "/api/v1/feriados/{id}", tag = "escala",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do feriado")),
    responses(
        (status = 204, description = "Excluído (a auditoria guarda o que era)"),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção", body = CorpoErro),
        (status = 404, description = "Feriado inexistente", body = CorpoErro),
    ))]
pub async fn excluir_feriado(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
) -> Result<StatusCode, Erro> {
    exigir_direcao(&usuario)?;
    estado.banco.escrever(move |tx| escala::excluir_feriado(tx, &usuario.id, &id)).await?;
    Ok(StatusCode::NO_CONTENT)
}
