//! Rotas da F2, fatia 1: grade de ocorrências, extras, fornecedores e parâmetros de extra.
//!
//! Acesso: ver a grade, qualquer papel (a Consulta vê a vista reduzida); lançar, editar, colar,
//! desfazer e anexar, Direção e Administrativo; parâmetros, só a Direção altera.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use rusqlite::Transaction;
use serde::Deserialize;

use crate::auth::UsuarioSessao;
use crate::erro::{CorpoErro, Erro};
use crate::exportacao;
use crate::fornecedores::{self, AlteracaoFornecedor, FornecedorVista, NovoFornecedor};
use crate::grade::{
    self, AnexoCriado, ColagemGravada, Desfeita, Excluida, FiltroGrade, LinhaGrade, NovaLinha, NovoAnexo,
    PaginaGrade, PedidoColagem, PedidoGravarColagem, PedidoPreviaOcorrencia, PedidoSugestao, PessoaSugerida,
    PreviaColagem, PreviaOcorrencia,
};
use crate::http::{Autenticado, Estado};
use crate::idempotencia;
use crate::ocorrencias::{self, DadosOcorrencia, OcorrenciaGravada};
use crate::parametros::{self, Chave, NovoValorParametro, ParametroVista};
use crate::pessoas::{self, FiltroLista, Visao, Visibilidade};
use crate::relogio;
use crate::rotas_documentos::preparar_paginas;
use crate::rotas_pessoas::{chave_idempotencia, corpo_json, de_json, exigir_direcao, exigir_edicao};

async fn uma_vez<T>(
    estado: Estado,
    usuario: UsuarioSessao,
    cabecalhos: &HeaderMap,
    rota: &'static str,
    corpo: serde_json::Value,
    f: impl FnOnce(&Transaction<'_>, &UsuarioSessao) -> Result<T, Erro> + Send + 'static,
) -> Result<Json<T>, Erro>
where
    T: serde::Serialize + for<'de> Deserialize<'de> + Send + 'static,
{
    exigir_edicao(&usuario)?;
    let chave = chave_idempotencia(cabecalhos)?;
    let v = estado
        .banco
        .escrever(move |tx| {
            idempotencia::uma_vez(tx, &usuario.id, &chave, rota, &corpo, |tx| corpo_json(&f(tx, &usuario)?))
        })
        .await?;
    Ok(Json(de_json(v)?))
}

// ---------- grade ----------

#[utoipa::path(get, path = "/api/v1/ocorrencias", tag = "ocorrencias", operation_id = "listar_ocorrencias",
    security(("sessao" = [])),
    params(FiltroGrade),
    responses(
        (status = 200, description = "Linhas da competência (período sobreposto ao mês), em ordem de data", body = PaginaGrade),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Filtro por tipo de classe que o papel não vê", body = CorpoErro),
        (status = 422, description = "Competência ou filtro inválido", body = CorpoErro),
    ))]
pub async fn listar(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Query(f): Query<FiltroGrade>,
) -> Result<Json<PaginaGrade>, Erro> {
    let vis = Visibilidade::de(usuario.papel);
    Ok(Json(estado.banco.ler(move |c| grade::listar(c, vis, &f)).await?))
}

#[utoipa::path(post, path = "/api/v1/ocorrencias", tag = "ocorrencias", operation_id = "lancar_ocorrencia",
    security(("sessao" = [])),
    params(("Idempotency-Key" = String, Header, description = "Chave única por tentativa")),
    request_body = NovaLinha,
    responses(
        (status = 201, description = "Gravada; diz o impacto (competências e dias), os avisos e as duplicatas prováveis (aviso, não bloqueio)", body = OcorrenciaGravada),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo (que vejam a classe do tipo)", body = CorpoErro),
        (status = 409, description = "`chave_reutilizada`", body = CorpoErro),
        (status = 422, description = "`sem_vinculo_ativo`, `motivo_obrigatorio` (valor do extra diferente do padrão) ou dados inválidos", body = CorpoErro),
    ))]
pub async fn criar(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    cabecalhos: HeaderMap,
    Json(n): Json<NovaLinha>,
) -> Result<(StatusCode, Json<OcorrenciaGravada>), Erro> {
    let corpo = corpo_json(&n)?;
    let r = uma_vez(estado, usuario, &cabecalhos, "POST /api/v1/ocorrencias", corpo, move |tx, u| {
        grade::criar_linha(tx, &u.id, Visibilidade::de(u.papel), &n)
    })
    .await?;
    Ok((StatusCode::CREATED, r))
}

#[utoipa::path(post, path = "/api/v1/ocorrencias/previa", tag = "ocorrencias",
    security(("sessao" = [])),
    request_body = PedidoPreviaOcorrencia,
    responses(
        (status = 200, description = "Dias ou plantões afetados e a divisão por competência, sem gravar", body = PreviaOcorrencia),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 422, description = "Os mesmos erros da gravação", body = CorpoErro),
    ))]
pub async fn previa(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Json(p): Json<PedidoPreviaOcorrencia>,
) -> Result<Json<PreviaOcorrencia>, Erro> {
    exigir_edicao(&usuario)?;
    let vis = Visibilidade::de(usuario.papel);
    Ok(Json(estado.banco.ler(move |c| grade::previa(c, vis, &p)).await?))
}

#[utoipa::path(put, path = "/api/v1/ocorrencias/{id}", tag = "ocorrencias",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id da ocorrência")),
    request_body = DadosOcorrencia,
    responses(
        (status = 200, description = "Linha editada (a grade); a ficha continua usando o PATCH", body = OcorrenciaGravada),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo (que vejam a classe do tipo)", body = CorpoErro),
        (status = 404, description = "Ocorrência inexistente", body = CorpoErro),
        (status = 409, description = "`conflito_campo` (outra pessoa mudou o mesmo campo) ou `registro_alterado` (sem `anterior`)", body = CorpoErro),
        (status = 422, description = "Dados inválidos", body = CorpoErro),
    ))]
pub async fn editar(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(d): Json<DadosOcorrencia>,
) -> Result<Json<OcorrenciaGravada>, Erro> {
    exigir_edicao(&usuario)?;
    let vis = Visibilidade::de(usuario.papel);
    Ok(Json(
        estado.banco.escrever(move |tx| ocorrencias::alterar_em(tx, &usuario.id, vis, &id, &d, None)).await?,
    ))
}

#[utoipa::path(post, path = "/api/v1/ocorrencias/{id}/excluir", tag = "ocorrencias",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id da ocorrência")),
    responses(
        (status = 200, description = "Excluída (a linha fica para a auditoria; desfazer a traz de volta)", body = Excluida),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo (que vejam a classe do tipo)", body = CorpoErro),
        (status = 404, description = "Ocorrência inexistente", body = CorpoErro),
        (status = 409, description = "`ocorrencia_coberta`: um extra cobre esta ausência", body = CorpoErro),
    ))]
pub async fn excluir(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
) -> Result<Json<Excluida>, Erro> {
    exigir_edicao(&usuario)?;
    let vis = Visibilidade::de(usuario.papel);
    Ok(Json(
        estado
            .banco
            .escrever(move |tx| {
                ocorrencias::excluir_em(tx, &usuario.id, vis, &id, None)?;
                Ok(Excluida { id })
            })
            .await?,
    ))
}

#[utoipa::path(post, path = "/api/v1/ocorrencias/{id}/desfazer", tag = "ocorrencias",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id da ocorrência")),
    responses(
        (status = 200, description = "Desfeita a última ação da linha (criação, edição ou exclusão)", body = Desfeita),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Ocorrência inexistente", body = CorpoErro),
        (status = 409, description = "`nada_a_desfazer`: já desfeita (um nível só), feita por outra pessoa, ou a linha mudou depois", body = CorpoErro),
    ))]
pub async fn desfazer(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
) -> Result<Json<Desfeita>, Erro> {
    exigir_edicao(&usuario)?;
    let vis = Visibilidade::de(usuario.papel);
    Ok(Json(estado.banco.escrever(move |tx| grade::desfazer(tx, &usuario.id, vis, &id)).await?))
}

#[utoipa::path(get, path = "/api/v1/ocorrencias/{id}", tag = "ocorrencias",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id da ocorrência")),
    responses(
        (status = 200, description = "Uma linha da grade", body = LinhaGrade),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 404, description = "Ocorrência inexistente", body = CorpoErro),
    ))]
pub async fn uma(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
) -> Result<Json<LinhaGrade>, Erro> {
    let vis = Visibilidade::de(usuario.papel);
    Ok(Json(estado.banco.ler(move |c| grade::linha(c, vis, &id)).await?))
}

#[utoipa::path(get, path = "/api/v1/ocorrencias/sugestoes", tag = "ocorrencias", operation_id = "sugerir_pessoa_ocorrencia",
    security(("sessao" = [])),
    params(PedidoSugestao),
    responses(
        (status = 200, description = "Pessoas com vínculo na data, quem estava escalado primeiro (no máximo 10)", body = [PessoaSugerida]),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 422, description = "Data inválida", body = CorpoErro),
    ))]
pub async fn sugestoes(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Query(p): Query<PedidoSugestao>,
) -> Result<Json<Vec<PessoaSugerida>>, Erro> {
    exigir_edicao(&usuario)?;
    Ok(Json(estado.banco.ler(move |c| grade::sugestoes(c, &p)).await?))
}

#[utoipa::path(post, path = "/api/v1/ocorrencias/colar/previa", tag = "ocorrencias",
    security(("sessao" = [])),
    request_body = PedidoColagem,
    responses(
        (status = 200, description = "Linha a linha: pessoa reconhecida ou sugestões, tipo, dias e erro. Nada é gravado", body = PreviaColagem),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 422, description = "Nenhuma linha ou linhas demais", body = CorpoErro),
    ))]
pub async fn previa_colagem(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Json(p): Json<PedidoColagem>,
) -> Result<Json<PreviaColagem>, Erro> {
    exigir_edicao(&usuario)?;
    let vis = Visibilidade::de(usuario.papel);
    Ok(Json(estado.banco.ler(move |c| grade::previa_colagem(c, vis, &p)).await?))
}

#[utoipa::path(post, path = "/api/v1/ocorrencias/colar", tag = "ocorrencias",
    security(("sessao" = [])),
    params(("Idempotency-Key" = String, Header, description = "Chave única por tentativa")),
    request_body = PedidoGravarColagem,
    responses(
        (status = 201, description = "Todas gravadas num lote (desfazer: `POST /lotes/{lote_id}/desfazer`)", body = ColagemGravada),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 409, description = "`chave_reutilizada`", body = CorpoErro),
        (status = 422, description = "`colagem_invalida`: nada foi gravado; a mensagem diz as linhas", body = CorpoErro),
    ))]
pub async fn gravar_colagem(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    cabecalhos: HeaderMap,
    Json(p): Json<PedidoGravarColagem>,
) -> Result<(StatusCode, Json<ColagemGravada>), Erro> {
    let corpo = corpo_json(&p)?;
    let r = uma_vez(estado, usuario, &cabecalhos, "POST /api/v1/ocorrencias/colar", corpo, move |tx, u| {
        grade::gravar_colagem(tx, &u.id, Visibilidade::de(u.papel), &p)
    })
    .await?;
    Ok((StatusCode::CREATED, r))
}

#[utoipa::path(post, path = "/api/v1/ocorrencias/{id}/anexos", tag = "ocorrencias",
    security(("sessao" = [])),
    params(
        ("id" = String, Path, description = "Id da ocorrência"),
        ("Idempotency-Key" = String, Header, description = "Chave única por tentativa"),
    ),
    request_body = NovoAnexo,
    responses(
        (status = 201, description = "Documento classificado e ligado à ocorrência", body = AnexoCriado),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo (que vejam a classe)", body = CorpoErro),
        (status = 404, description = "Ocorrência inexistente", body = CorpoErro),
        (status = 409, description = "`arquivo_nao_enviado` ou `chave_reutilizada`", body = CorpoErro),
        (status = 422, description = "Sem arquivo, categoria inativa ou ocorrência sem pessoa", body = CorpoErro),
    ))]
pub async fn anexar(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    cabecalhos: HeaderMap,
    Json(n): Json<NovoAnexo>,
) -> Result<(StatusCode, Json<AnexoCriado>), Erro> {
    exigir_edicao(&usuario)?;
    let derivado = preparar_paginas(&estado, n.arquivos.clone()).await?;
    let corpo = serde_json::json!({ "ocorrencia": id, "pedido": corpo_json(&n)? });
    let r =
        uma_vez(estado, usuario, &cabecalhos, "POST /api/v1/ocorrencias/{id}/anexos", corpo, move |tx, u| {
            grade::anexar(tx, &u.id, Visibilidade::de(u.papel), &id, &n, derivado.as_ref())
        })
        .await?;
    Ok((StatusCode::CREATED, r))
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct PedidoZip {
    /// `YYYY-MM`.
    pub competencia: String,
}

#[utoipa::path(get, path = "/api/v1/ocorrencias/atestados/anexos", tag = "ocorrencias",
    security(("sessao" = [])),
    params(PedidoZip),
    responses(
        (status = 200, description = "ZIP com os anexos dos atestados que se sobrepõem à competência; o acesso fica registrado com os ids", content_type = "application/zip", body = Vec<u8>),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só quem vê documentos de saúde (Direção e Administrativo)", body = CorpoErro),
        (status = 422, description = "`sem_anexos` ou competência inválida", body = CorpoErro),
    ))]
pub async fn zip_atestados(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Query(p): Query<PedidoZip>,
) -> Result<Response, Erro> {
    exigir_edicao(&usuario)?;
    let vis = Visibilidade::de(usuario.papel);
    let comp = p.competencia.clone();
    let itens = estado.banco.escrever(move |tx| grade::preparar_zip(tx, &usuario.id, vis, &comp)).await?;
    let armazem = estado.blobs.clone();
    let bytes = tokio::task::spawn_blocking(move || grade::montar_zip(&armazem, &itens))
        .await
        .map_err(|e| Erro::interno(e.to_string()))??;
    let nome =
        format!("attachment; filename=\"atestados-{}.zip\"", p.competencia.replace(['"', '/', '\\'], ""));
    let disposicao = HeaderValue::from_str(&nome).map_err(|e| Erro::interno(e.to_string()))?;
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

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct PedidoExportarOcorrencias {
    /// `csv` (padrão) ou `xlsx`.
    pub formato: Option<String>,
    /// Situação das pessoas, como a tela: `equipe_atual`, `afastados`, `externos`, `desligados` ou `todos` (padrão).
    pub quem: Option<String>,
}

#[utoipa::path(get, path = "/api/v1/ocorrencias/exportar", tag = "ocorrencias", operation_id = "exportar_ocorrencias",
    security(("sessao" = [])),
    params(FiltroGrade, PedidoExportarOcorrencias),
    responses(
        (status = 200, description = "Ocorrências da competência, com os filtros da grade, em CSV (`;`, UTF-8) ou XLSX; fórmulas neutralizadas e sem valores", content_type = "application/octet-stream", body = Vec<u8>),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 422, description = "Competência, filtro ou formato inválido", body = CorpoErro),
    ))]
pub async fn exportar(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Query(f): Query<FiltroGrade>,
    Query(p): Query<PedidoExportarOcorrencias>,
) -> Result<Response, Erro> {
    exigir_edicao(&usuario)?;
    let xlsx = match p.formato.as_deref() {
        None | Some("csv") => false,
        Some("xlsx") => true,
        Some(_) => return Err(Erro::Invalido("formato: csv ou xlsx".into())),
    };
    let vis = Visibilidade::de(usuario.papel);
    let comp = f.competencia.clone();
    let visao = match p.quem.as_deref() {
        None => Visao::Todos,
        Some(q) => Visao::de_str(q).ok_or_else(|| Erro::Invalido("quem: visão desconhecida".into()))?,
    };
    let papel = usuario.papel;
    let tabela = estado
        .banco
        .ler(move |c| {
            if visao == Visao::Todos {
                return grade::tabela_exportacao(c, vis, &f, None);
            }
            let ids: std::collections::HashSet<String> =
                pessoas::listar(c, papel, &FiltroLista { visao, ..Default::default() })?
                    .into_iter()
                    .map(|x| x.id)
                    .collect();
            grade::tabela_exportacao(c, vis, &f, Some((&ids, visao == Visao::Externos)))
        })
        .await?;
    let (bytes, tipo, ext) = if xlsx {
        (
            exportacao::xlsx_com_aba(&tabela, "Ocorrências")?,
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            "xlsx",
        )
    } else {
        (exportacao::csv(&tabela), "text/csv; charset=utf-8", "csv")
    };
    let nome = format!("attachment; filename=\"ocorrencias-{}.{ext}\"", comp.replace(['"', '/', '\\'], ""));
    let disposicao = HeaderValue::from_str(&nome).map_err(|e| Erro::interno(e.to_string()))?;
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

// ---------- fornecedores ----------

#[utoipa::path(get, path = "/api/v1/fornecedores", tag = "ocorrencias",
    security(("sessao" = [])),
    responses(
        (status = 200, description = "Fornecedores (ativos primeiro)", body = [FornecedorVista]),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
    ))]
pub async fn listar_fornecedores(
    State(estado): State<Estado>,
    _: Autenticado,
) -> Result<Json<Vec<FornecedorVista>>, Erro> {
    Ok(Json(estado.banco.ler(fornecedores::listar).await?))
}

#[utoipa::path(post, path = "/api/v1/fornecedores", tag = "ocorrencias",
    security(("sessao" = [])),
    request_body = NovoFornecedor,
    responses(
        (status = 201, description = "Fornecedor criado", body = FornecedorVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 409, description = "`fornecedor_existente`", body = CorpoErro),
        (status = 422, description = "Dados inválidos", body = CorpoErro),
    ))]
pub async fn criar_fornecedor(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Json(n): Json<NovoFornecedor>,
) -> Result<(StatusCode, Json<FornecedorVista>), Erro> {
    exigir_edicao(&usuario)?;
    let f = estado
        .banco
        .escrever(move |tx| {
            let id = fornecedores::criar(tx, &usuario.id, &n)?;
            fornecedores::um(tx, &id)
        })
        .await?;
    Ok((StatusCode::CREATED, Json(f)))
}

#[utoipa::path(patch, path = "/api/v1/fornecedores/{id}", tag = "ocorrencias",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do fornecedor")),
    request_body = AlteracaoFornecedor,
    responses(
        (status = 200, description = "Fornecedor alterado", body = FornecedorVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Fornecedor inexistente", body = CorpoErro),
        (status = 409, description = "`fornecedor_existente` ou `registro_alterado`", body = CorpoErro),
        (status = 422, description = "Dados inválidos", body = CorpoErro),
    ))]
pub async fn alterar_fornecedor(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(a): Json<AlteracaoFornecedor>,
) -> Result<Json<FornecedorVista>, Erro> {
    exigir_edicao(&usuario)?;
    Ok(Json(
        estado
            .banco
            .escrever(move |tx| {
                fornecedores::alterar(tx, &usuario.id, &id, &a)?;
                fornecedores::um(tx, &id)
            })
            .await?,
    ))
}

// ---------- parâmetros de extra ----------

#[utoipa::path(get, path = "/api/v1/parametros", tag = "ocorrencias",
    security(("sessao" = [])),
    responses(
        (status = 200, description = "Valores de extra com o vigente hoje e o histórico", body = [ParametroVista]),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
    ))]
pub async fn listar_parametros(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
) -> Result<Json<Vec<ParametroVista>>, Erro> {
    exigir_edicao(&usuario)?;
    Ok(Json(estado.banco.ler(|c| parametros::listar(c, relogio::hoje())).await?))
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct PedidoImpacto {
    /// `YYYY-MM-DD`.
    pub a_partir_de: String,
}

#[utoipa::path(get, path = "/api/v1/parametros/{chave}/impacto", tag = "ocorrencias",
    security(("sessao" = [])),
    params(("chave" = Chave, Path, description = "Chave do parâmetro"), PedidoImpacto),
    responses(
        (status = 200, description = "Quantos vínculos o novo valor alcança a partir da data", body = parametros::ImpactoParametro),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Chave desconhecida", body = CorpoErro),
        (status = 422, description = "Data inválida", body = CorpoErro),
    ))]
pub async fn impacto_parametro(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(chave): Path<String>,
    Query(p): Query<PedidoImpacto>,
) -> Result<Json<parametros::ImpactoParametro>, Erro> {
    exigir_edicao(&usuario)?;
    let chave: Chave = chave.parse()?;
    let dia = crate::pessoas::data_obrigatoria(&p.a_partir_de, "a partir de")?;
    Ok(Json(estado.banco.ler(move |c| parametros::impacto(c, chave, dia)).await?))
}

#[utoipa::path(put, path = "/api/v1/parametros/{chave}", tag = "ocorrencias",
    security(("sessao" = [])),
    params(("chave" = Chave, Path, description = "Chave do parâmetro")),
    request_body = NovoValorParametro,
    responses(
        (status = 200, description = "Novo valor a partir da data; o anterior fica no histórico", body = ParametroVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só a Direção", body = CorpoErro),
        (status = 404, description = "Chave desconhecida", body = CorpoErro),
        (status = 422, description = "`vigencia_anterior` (o histórico não é reescrito) ou valor inválido", body = CorpoErro),
    ))]
pub async fn alterar_parametro(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(chave): Path<String>,
    Json(n): Json<NovoValorParametro>,
) -> Result<Json<ParametroVista>, Erro> {
    exigir_direcao(&usuario)?;
    let chave: Chave = chave.parse()?;
    Ok(Json(
        estado
            .banco
            .escrever(move |tx| {
                parametros::alterar(tx, &usuario.id, chave, &n)?;
                parametros::um(tx, chave, relogio::hoje())
            })
            .await?,
    ))
}
