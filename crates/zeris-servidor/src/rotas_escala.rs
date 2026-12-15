//! Rotas da escala-base, do "Agora" e dos feriados (F1, fatia 2).

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use zeris_dominio::escala::ler_instante;
use zeris_dominio::ler_data;

use crate::erro::{CorpoErro, Erro};
use crate::escala::{self, Agora, AlteracaoFeriado, EscalaDia, FeriadoVista, NovoFeriado, SugestaoFeriado};
use crate::http::{Autenticado, Estado};
use crate::instituicao::{self, AlteracaoLocal, LocalInstituicao};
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

// ---------- quadro de equipes (F1, fatia 4a) ----------

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct PedidoQuadro {
    /// `YYYY-MM-DD`; padrão hoje.
    pub em: Option<String>,
    /// `departamento` ou `plantao` (padrão, como antes da D35).
    #[serde(default)]
    pub agrupar: crate::quadro::Agrupamento,
}

#[utoipa::path(get, path = "/api/v1/quadro", tag = "escala",
    security(("sessao" = [])),
    params(PedidoQuadro),
    responses(
        (status = 200, description = "Vínculos ativos na data por plantão (com \"sem equipe\") ou por departamento (com \"sem departamento\")", body = crate::quadro::Quadro),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 422, description = "Data inválida", body = CorpoErro),
    ))]
pub async fn quadro(
    State(estado): State<Estado>,
    _: Autenticado,
    Query(p): Query<PedidoQuadro>,
) -> Result<Json<crate::quadro::Quadro>, Erro> {
    let dia = crate::pessoas::data_opcional(p.em.as_deref(), "data")?.unwrap_or_else(relogio::hoje);
    Ok(Json(estado.banco.ler(move |c| crate::quadro::quadro(c, dia, p.agrupar)).await?))
}

/// Arrastar no quadro: mudar a escala (e a equipe) de um vínculo, ou a líder de uma equipe,
/// sempre com "a partir de" e mudança × correção.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(tag = "acao", rename_all = "snake_case")]
pub enum MovimentoQuadro {
    /// Edição. `valor` como em `POST /vinculos/{id}/escala`; `versao` = `versao_escala` lida.
    Escala {
        vinculo_id: String,
        valor: crate::rotas_pessoas::ValorEscala,
        a_partir_de: String,
        tipo: crate::pessoas::TipoAlteracao,
        #[serde(default)]
        motivo: Option<String>,
        #[serde(default)]
        versao: Option<String>,
    },
    /// Edição (D35). Troca o departamento do vínculo; `departamento_id` nulo = sem departamento.
    /// `versao` = `versao_departamento` lida. Devolve o quadro por departamento.
    Departamento {
        vinculo_id: String,
        #[serde(default)]
        departamento_id: Option<String>,
        a_partir_de: String,
        tipo: crate::pessoas::TipoAlteracao,
        #[serde(default)]
        motivo: Option<String>,
        #[serde(default)]
        versao: Option<String>,
    },
    /// Só Direção. `pessoa_id` nulo = sem líder; `versao` = `versao_lideres` lida.
    Lider {
        equipe_id: String,
        #[serde(default)]
        pessoa_id: Option<String>,
        a_partir_de: String,
        tipo: crate::pessoas::TipoAlteracao,
        #[serde(default)]
        motivo: Option<String>,
        #[serde(default)]
        versao: Option<String>,
    },
}

#[utoipa::path(post, path = "/api/v1/quadro/movimentos", tag = "escala",
    security(("sessao" = [])),
    params(("Idempotency-Key" = String, Header, description = "Chave única por tentativa")),
    request_body = MovimentoQuadro,
    responses(
        (status = 201, description = "Aplicado; devolve o quadro na data \"a partir de\" (por departamento no movimento de departamento; senão por plantão)", body = crate::quadro::Quadro),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Escala: Direção e Administrativo; líder: só Direção", body = CorpoErro),
        (status = 404, description = "Vínculo, plantão ou departamento inexistente", body = CorpoErro),
        (status = 409, description = "`vigencia_alterada` ou `chave_reutilizada`", body = CorpoErro),
        (status = 422, description = "Plantão ou departamento desativado, fora do vínculo ou regra de vigência", body = CorpoErro),
    ))]
pub async fn mover(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    cabecalhos: axum::http::HeaderMap,
    Json(m): Json<MovimentoQuadro>,
) -> Result<(axum::http::StatusCode, Json<crate::quadro::Quadro>), Erro> {
    use crate::rotas_pessoas::{chave_idempotencia, corpo_json, de_json, exigir_direcao, exigir_edicao};
    match &m {
        MovimentoQuadro::Escala { .. } | MovimentoQuadro::Departamento { .. } => exigir_edicao(&usuario)?,
        MovimentoQuadro::Lider { .. } => exigir_direcao(&usuario)?,
    }
    let chave = chave_idempotencia(&cabecalhos)?;
    let corpo = corpo_json(&m)?;
    let v = estado
        .banco
        .escrever(move |tx| {
            crate::idempotencia::uma_vez(
                tx,
                &usuario.id,
                &chave,
                "POST /api/v1/quadro/movimentos",
                &corpo,
                |tx| {
                    let data = match &m {
                        MovimentoQuadro::Escala { vinculo_id, valor, a_partir_de, tipo, motivo, versao } => {
                            let como = crate::pessoas::ComoAlterar {
                                a_partir_de,
                                tipo: *tipo,
                                motivo: motivo.as_deref(),
                                versao_vista: versao.as_deref(),
                            };
                            let v = crate::pessoas::ValorVinculo::Escala(Some((
                                valor.tipo,
                                valor.equipe_id.clone(),
                                valor.turno,
                            )));
                            crate::pessoas::alterar_serie_vinculo(tx, &usuario.id, vinculo_id, v, como)?;
                            a_partir_de
                        }
                        MovimentoQuadro::Departamento {
                            vinculo_id,
                            departamento_id,
                            a_partir_de,
                            tipo,
                            motivo,
                            versao,
                        } => {
                            let como = crate::pessoas::ComoAlterar {
                                a_partir_de,
                                tipo: *tipo,
                                motivo: motivo.as_deref(),
                                versao_vista: versao.as_deref(),
                            };
                            let v = crate::pessoas::ValorVinculo::Departamento(departamento_id.clone());
                            crate::pessoas::alterar_serie_vinculo(tx, &usuario.id, vinculo_id, v, como)?;
                            a_partir_de
                        }
                        MovimentoQuadro::Lider {
                            equipe_id,
                            pessoa_id,
                            a_partir_de,
                            tipo,
                            motivo,
                            versao,
                        } => {
                            let como = crate::pessoas::ComoAlterar {
                                a_partir_de,
                                tipo: *tipo,
                                motivo: motivo.as_deref(),
                                versao_vista: versao.as_deref(),
                            };
                            crate::cadastros::alterar_lider(
                                tx,
                                &usuario.id,
                                equipe_id,
                                pessoa_id.as_deref(),
                                como,
                            )?;
                            a_partir_de
                        }
                    };
                    let dia = crate::pessoas::data_opcional(Some(data), "a partir de")?
                        .unwrap_or_else(relogio::hoje);
                    let agrupar = match &m {
                        MovimentoQuadro::Departamento { .. } => crate::quadro::Agrupamento::Departamento,
                        _ => crate::quadro::Agrupamento::Plantao,
                    };
                    corpo_json(&crate::quadro::quadro(tx, dia, agrupar)?)
                },
            )
        })
        .await?;
    Ok((axum::http::StatusCode::CREATED, Json(de_json(v)?)))
}

// ---------- F2, fatia 2: calendário e troca ----------

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ConsultaCalendario {
    /// Mês `AAAA-MM`.
    pub competencia: String,
    /// Só os plantões desta equipe.
    #[serde(default)]
    pub equipe_id: Option<String>,
    /// Só os dias desta pessoa (mini-calendário do perfil), com `pessoa` em cada dia.
    #[serde(default)]
    pub pessoa_id: Option<String>,
}

#[utoipa::path(get, path = "/api/v1/escala/calendario", tag = "escala",
    security(("sessao" = [])),
    params(ConsultaCalendario),
    responses(
        (status = 200, description = "Mês dia a dia: plantões com escalados, quem saiu e por quê, quem entrou, feriados", body = escala::CalendarioMes),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 422, description = "Competência inválida", body = CorpoErro),
    ))]
pub async fn calendario(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Query(q): Query<ConsultaCalendario>,
) -> Result<Json<escala::CalendarioMes>, Erro> {
    let vis = Visibilidade::de(usuario.papel);
    Ok(Json(
        estado
            .banco
            .ler(move |c| {
                escala::calendario(c, vis, &q.competencia, q.equipe_id.as_deref(), q.pessoa_id.as_deref())
            })
            .await?,
    ))
}

#[utoipa::path(post, path = "/api/v1/escala/trocas/previa", tag = "escala",
    security(("sessao" = [])),
    request_body = crate::trocas::PedidoTroca,
    responses(
        (status = 200, description = "As pernas e os avisos (nada é gravado; aviso nunca bloqueia)", body = crate::trocas::PreviaTroca),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Papel sem edição", body = CorpoErro),
        (status = 409, description = "`troca_existente`: o dia já foi cedido", body = CorpoErro),
        (status = 422, description = "`fora_da_escala` (quem cede não está escalado no dia), `sem_vinculo` (quem assume não é funcionário no dia), data ou pessoa inválida", body = CorpoErro),
    ))]
pub async fn previa_troca(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Json(p): Json<crate::trocas::PedidoTroca>,
) -> Result<Json<crate::trocas::PreviaTroca>, Erro> {
    crate::rotas_pessoas::exigir_edicao(&usuario)?;
    let vis = Visibilidade::de(usuario.papel);
    Ok(Json(estado.banco.ler(move |c| crate::trocas::previa(c, vis, &p)).await?))
}

#[utoipa::path(post, path = "/api/v1/escala/trocas", tag = "escala",
    security(("sessao" = [])),
    params(("Idempotency-Key" = String, Header, description = "Chave única por tentativa")),
    request_body = crate::trocas::PedidoTroca,
    responses(
        (status = 201, description = "As duas pernas gravadas num lote (desfazer por `POST /lotes/{lote_id}/desfazer`)", body = crate::trocas::TrocaGravada),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Papel sem edição", body = CorpoErro),
        (status = 409, description = "`troca_existente`", body = CorpoErro),
        (status = 422, description = "`fora_da_escala`, `sem_vinculo`, data ou pessoa inválida", body = CorpoErro),
    ))]
pub async fn registrar_troca(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    cabecalhos: axum::http::HeaderMap,
    Json(p): Json<crate::trocas::PedidoTroca>,
) -> Result<(StatusCode, Json<crate::trocas::TrocaGravada>), Erro> {
    use crate::rotas_pessoas::{chave_idempotencia, corpo_json, de_json, exigir_edicao};
    exigir_edicao(&usuario)?;
    let chave = chave_idempotencia(&cabecalhos)?;
    let corpo = corpo_json(&p)?;
    let vis = Visibilidade::de(usuario.papel);
    let v = estado
        .banco
        .escrever(move |tx| {
            crate::idempotencia::uma_vez(
                tx,
                &usuario.id,
                &chave,
                "POST /api/v1/escala/trocas",
                &corpo,
                |tx| corpo_json(&crate::trocas::gravar(tx, &usuario.id, vis, &p)?),
            )
        })
        .await?;
    Ok((StatusCode::CREATED, Json(de_json(v)?)))
}

#[utoipa::path(get, path = "/api/v1/instituicao/local", tag = "escala",
    security(("sessao" = [])),
    responses(
        (status = 200, description = "UF e município da casa (escolhem os feriados estaduais e municipais)", body = LocalInstituicao),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
    ))]
pub async fn ver_local_instituicao(
    State(estado): State<Estado>,
    _: Autenticado,
) -> Result<Json<LocalInstituicao>, Erro> {
    Ok(Json(estado.banco.ler(instituicao::ler).await?))
}

#[utoipa::path(patch, path = "/api/v1/instituicao/local", tag = "escala",
    security(("sessao" = [])),
    request_body = AlteracaoLocal,
    responses(
        (status = 200, description = "Local alterado", body = LocalInstituicao),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção", body = CorpoErro),
        (status = 422, description = "UF ou município desconhecido, ou município de outra UF", body = CorpoErro),
    ))]
pub async fn alterar_local_instituicao(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Json(a): Json<AlteracaoLocal>,
) -> Result<Json<LocalInstituicao>, Erro> {
    exigir_direcao(&usuario)?;
    Ok(Json(estado.banco.escrever(move |tx| instituicao::alterar(tx, &usuario.id, &a)).await?))
}
