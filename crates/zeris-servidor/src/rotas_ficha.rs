//! Rotas da ficha completa (F1, fatia 1b, D29): listas de domínio, matrícula, campos do vínculo,
//! departamentos, sindicatos, contatos de emergência, dependentes, experiência, benefícios,
//! ocorrências (férias e afastamentos) e documentos. As regras ficam em [`crate::ficha`],
//! [`crate::ocorrencias`], [`crate::documentos`], [`crate::cadastros`] e [`crate::pessoas`].
//!
//! Permissão: leitura por qualquer papel (a sensibilidade corta). Escrita da ficha: Direção e
//! Administrativo. Cadastros (departamentos, sindicatos, tipos de ocorrência, categorias de
//! documento) e correção de matrícula: só Direção. Criações aceitam `Idempotency-Key`.

use axum::Json;
use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use rusqlite::Transaction;
use serde::{Deserialize, Serialize};
use zeris_dominio::ficha::{
    AbrangenciaFeriado, CategoriaCnh, CorRaca, Escolaridade, EstadoCivil, Genero, ItemLista,
    RelacaoDependente, SituacaoContribuicao, TipoAdicional, TipoBeneficio, TipoChavePix, TipoConta, Uf,
};

use crate::auth::UsuarioSessao;
use crate::blobs::{self, ErroBlob};
use crate::cadastros::{
    self, AlteracaoDepartamento, AlteracaoSindicato, DepartamentoVista, NovoDepartamento, NovoSindicato,
    SindicatoVista,
};
use crate::cep::EnderecoCep;
use crate::documentos::{
    self, AlteracaoCategoria, AlteracaoDocumento, ArquivoEnviado, CategoriaVista, DocumentoVista,
    NovaCategoria, NovaLigacao, NovaVersaoArquivo, NovoDocumento, VersaoLida,
};
use crate::erro::{ConflitoCampo, CorpoErro, Erro};
use crate::ficha::{
    self, DadosAdicional, DadosBeneficio, DadosContato, DadosDependente, DadosExperiencia, IdCriado,
    NovaProrrogacao,
};
use crate::http::{Autenticado, Estado};
use crate::idempotencia;
use crate::municipios::{self, MunicipioVista};
use crate::ocorrencias::{
    self, AlteracaoOcorrenciaTipo, DadosOcorrencia, NovoOcorrenciaTipo, OcorrenciaTipoVista,
};
use crate::pessoas::{self, AlteracaoCampoVinculo, CorrecaoMatricula, PessoaPerfil, Visibilidade};
use crate::relogio;
use crate::rotas_pessoas::{chave_idempotencia, corpo_json, de_json, exigir_direcao, exigir_edicao};

// ---------- apoio ----------

/// Escreve algo da ficha e devolve o perfil atualizado da pessoa.
async fn escrever_ficha(
    estado: Estado,
    usuario: UsuarioSessao,
    f: impl FnOnce(&Transaction<'_>, &UsuarioSessao) -> Result<String, Erro> + Send + 'static,
) -> Result<Json<PessoaPerfil>, Erro> {
    exigir_edicao(&usuario)?;
    let papel = usuario.papel;
    Ok(Json(
        estado
            .banco
            .escrever(move |tx| {
                let pessoa = f(tx, &usuario)?;
                pessoas::perfil(tx, papel, &pessoa)
            })
            .await?,
    ))
}

/// Cria algo da ficha uma vez por `Idempotency-Key` (repetir devolve o mesmo id).
async fn criar_uma_vez(
    estado: Estado,
    usuario: UsuarioSessao,
    cabecalhos: HeaderMap,
    rota: &'static str,
    corpo: serde_json::Value,
    f: impl FnOnce(&Transaction<'_>, &UsuarioSessao) -> Result<IdCriado, Erro> + Send + 'static,
) -> Result<(StatusCode, Json<IdCriado>), Erro> {
    exigir_edicao(&usuario)?;
    let chave = chave_idempotencia(&cabecalhos)?;
    let v = estado
        .banco
        .escrever(move |tx| {
            idempotencia::uma_vez(tx, &usuario.id, &chave, rota, &corpo, |tx| corpo_json(&f(tx, &usuario)?))
        })
        .await?;
    Ok((StatusCode::CREATED, Json(de_json(v)?)))
}

// ---------- listas e matrícula ----------

/// Listas de domínio da ficha (código estável + rótulo).
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct Listas {
    /// eSocial `grauInstr` (01 a 12).
    pub escolaridade: Vec<ItemLista>,
    /// IBGE (classe `sensivel`).
    pub cor_raca: Vec<ItemLista>,
    pub categoria_cnh: Vec<ItemLista>,
    pub genero: Vec<ItemLista>,
    pub estado_civil: Vec<ItemLista>,
    pub uf: Vec<ItemLista>,
    pub tipo_conta: Vec<ItemLista>,
    pub tipo_chave_pix: Vec<ItemLista>,
    pub relacao_dependente: Vec<ItemLista>,
    pub situacao_contribuicao: Vec<ItemLista>,
    pub tipo_beneficio: Vec<ItemLista>,
    pub tipo_adicional: Vec<ItemLista>,
    pub abrangencia_feriado: Vec<ItemLista>,
    /// Efeitos aceitos nos tipos de ocorrência nesta fatia.
    pub efeito_ocorrencia: Vec<ItemLista>,
}

#[utoipa::path(get, path = "/api/v1/listas", tag = "ficha",
    security(("sessao" = [])),
    responses(
        (status = 200, description = "Listas de domínio da ficha", body = Listas),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
    ))]
pub async fn listas(_: Autenticado) -> Json<Listas> {
    Json(Listas {
        escolaridade: Escolaridade::itens(),
        cor_raca: CorRaca::itens(),
        categoria_cnh: CategoriaCnh::itens(),
        genero: Genero::itens(),
        estado_civil: EstadoCivil::itens(),
        uf: Uf::itens(),
        tipo_conta: TipoConta::itens(),
        tipo_chave_pix: TipoChavePix::itens(),
        relacao_dependente: RelacaoDependente::itens(),
        situacao_contribuicao: SituacaoContribuicao::itens(),
        tipo_beneficio: TipoBeneficio::itens(),
        tipo_adicional: TipoAdicional::itens(),
        abrangencia_feriado: AbrangenciaFeriado::itens(),
        efeito_ocorrencia: crate::ocorrencias::EFEITOS_ACEITOS
            .iter()
            .map(|e| ItemLista { codigo: e.codigo(), rotulo: e.rotulo() })
            .collect(),
    })
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct SugestaoMatricula {
    /// Próximo número livre (um depois do maior já usado; nunca reaproveita).
    pub matricula: i64,
}

#[utoipa::path(get, path = "/api/v1/matriculas/sugestao", tag = "ficha",
    security(("sessao" = [])),
    responses(
        (status = 200, description = "Matrícula sugerida para o vínculo novo (cadastro ou readmissão)", body = SugestaoMatricula),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
    ))]
pub async fn sugerir_matricula(
    State(estado): State<Estado>,
    _: Autenticado,
) -> Result<Json<SugestaoMatricula>, Erro> {
    let matricula = estado.banco.ler(pessoas::matricula_sugerida).await?;
    Ok(Json(SugestaoMatricula { matricula }))
}

#[utoipa::path(patch, path = "/api/v1/vinculos/{id}/matricula", tag = "vínculos",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do vínculo")),
    request_body = CorrecaoMatricula,
    responses(
        (status = 200, description = "Corrigida; devolve o perfil atualizado", body = PessoaPerfil),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção", body = CorpoErro),
        (status = 404, description = "Vínculo inexistente", body = CorpoErro),
        (status = 409, description = "`conflito_campo` ou `matricula_em_uso` (o número anterior fica livre: a correção diz que ele nunca valeu)", body = ConflitoCampo),
        (status = 422, description = "Sem motivo ou número fora da faixa", body = CorpoErro),
    ))]
pub async fn corrigir_matricula(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(c): Json<CorrecaoMatricula>,
) -> Result<Json<PessoaPerfil>, Erro> {
    exigir_direcao(&usuario)?;
    escrever_ficha(estado, usuario, move |tx, u| pessoas::corrigir_matricula(tx, &u.id, &id, &c)).await
}

#[utoipa::path(patch, path = "/api/v1/vinculos/{id}", tag = "vínculos",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do vínculo")),
    request_body = AlteracaoCampoVinculo,
    responses(
        (status = 200, description = "Gravado; devolve o perfil atualizado", body = PessoaPerfil),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Vínculo inexistente", body = CorpoErro),
        (status = 409, description = "`conflito_campo`; com tipo/datas também `vinculos_sobrepostos` e `vinculo_aberto` (dados: o outro vínculo e `ajuste.encurtar_vinculo_ate`), `confirmar_apagar` (dados.apagar: as linhas que seriam apagadas; repita com `confirmar: true`) e `vinculo_em_uso`", body = CorpoErro),
        (status = 422, description = "Valor inválido, ou datas incoerentes", body = CorpoErro),
    ))]
pub async fn alterar_campo_vinculo(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(a): Json<AlteracaoCampoVinculo>,
) -> Result<Json<PessoaPerfil>, Erro> {
    // Tipo e datas do vínculo são da Direção, como corrigir a admissão.
    if a.campo.is_none() {
        exigir_direcao(&usuario)?;
    }
    escrever_ficha(estado, usuario, move |tx, u| pessoas::alterar_campo_vinculo(tx, &u.id, &id, &a)).await
}

// ---------- departamentos e sindicatos (cadastros da Direção) ----------

#[utoipa::path(get, path = "/api/v1/departamentos", tag = "cadastros",
    security(("sessao" = [])),
    responses(
        (status = 200, description = "Departamentos em ordem de nome", body = [DepartamentoVista]),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
    ))]
pub async fn listar_departamentos(
    State(estado): State<Estado>,
    _: Autenticado,
) -> Result<Json<Vec<DepartamentoVista>>, Erro> {
    Ok(Json(estado.banco.ler(cadastros::listar_departamentos).await?))
}

#[utoipa::path(post, path = "/api/v1/departamentos", tag = "cadastros",
    security(("sessao" = [])),
    request_body = NovoDepartamento,
    responses(
        (status = 201, description = "Departamento criado", body = DepartamentoVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção", body = CorpoErro),
        (status = 409, description = "`departamento_existente`", body = CorpoErro),
        (status = 422, description = "Nome inválido", body = CorpoErro),
    ))]
pub async fn criar_departamento(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Json(n): Json<NovoDepartamento>,
) -> Result<(StatusCode, Json<DepartamentoVista>), Erro> {
    exigir_direcao(&usuario)?;
    let d = estado
        .banco
        .escrever(move |tx| {
            let id = cadastros::criar_departamento(tx, &usuario.id, &n)?;
            cadastros::departamento(tx, &id)
        })
        .await?;
    Ok((StatusCode::CREATED, Json(d)))
}

#[utoipa::path(patch, path = "/api/v1/departamentos/{id}", tag = "cadastros",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do departamento")),
    request_body = AlteracaoDepartamento,
    responses(
        (status = 200, description = "Alterado", body = DepartamentoVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção", body = CorpoErro),
        (status = 404, description = "Departamento inexistente", body = CorpoErro),
        (status = 409, description = "`departamento_existente`", body = CorpoErro),
        (status = 422, description = "Nome inválido", body = CorpoErro),
    ))]
pub async fn alterar_departamento(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(a): Json<AlteracaoDepartamento>,
) -> Result<Json<DepartamentoVista>, Erro> {
    exigir_direcao(&usuario)?;
    Ok(Json(
        estado
            .banco
            .escrever(move |tx| {
                cadastros::alterar_departamento(tx, &usuario.id, &id, &a)?;
                cadastros::departamento(tx, &id)
            })
            .await?,
    ))
}

#[utoipa::path(get, path = "/api/v1/sindicatos", tag = "cadastros",
    security(("sessao" = [])),
    responses(
        (status = 200, description = "Sindicatos em ordem de nome", body = [SindicatoVista]),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
    ))]
pub async fn listar_sindicatos(
    State(estado): State<Estado>,
    _: Autenticado,
) -> Result<Json<Vec<SindicatoVista>>, Erro> {
    Ok(Json(estado.banco.ler(cadastros::listar_sindicatos).await?))
}

#[utoipa::path(post, path = "/api/v1/sindicatos", tag = "cadastros",
    security(("sessao" = [])),
    request_body = NovoSindicato,
    responses(
        (status = 201, description = "Sindicato criado", body = SindicatoVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção", body = CorpoErro),
        (status = 409, description = "`sindicato_existente`", body = CorpoErro),
        (status = 422, description = "Nome ou CNPJ inválido", body = CorpoErro),
    ))]
pub async fn criar_sindicato(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Json(n): Json<NovoSindicato>,
) -> Result<(StatusCode, Json<SindicatoVista>), Erro> {
    exigir_direcao(&usuario)?;
    let s = estado
        .banco
        .escrever(move |tx| {
            let id = cadastros::criar_sindicato(tx, &usuario.id, &n)?;
            cadastros::sindicato(tx, &id)
        })
        .await?;
    Ok((StatusCode::CREATED, Json(s)))
}

#[utoipa::path(patch, path = "/api/v1/sindicatos/{id}", tag = "cadastros",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do sindicato")),
    request_body = AlteracaoSindicato,
    responses(
        (status = 200, description = "Alterado", body = SindicatoVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção", body = CorpoErro),
        (status = 404, description = "Sindicato inexistente", body = CorpoErro),
        (status = 409, description = "`sindicato_existente`", body = CorpoErro),
        (status = 422, description = "Nome ou CNPJ inválido", body = CorpoErro),
    ))]
pub async fn alterar_sindicato(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(a): Json<AlteracaoSindicato>,
) -> Result<Json<SindicatoVista>, Erro> {
    exigir_direcao(&usuario)?;
    Ok(Json(
        estado
            .banco
            .escrever(move |tx| {
                cadastros::alterar_sindicato(tx, &usuario.id, &id, &a)?;
                cadastros::sindicato(tx, &id)
            })
            .await?,
    ))
}

// ---------- contatos de emergência ----------

#[utoipa::path(post, path = "/api/v1/pessoas/{id}/contatos-emergencia", tag = "ficha",
    security(("sessao" = [])),
    params(
        ("id" = String, Path, description = "Id da pessoa"),
        ("Idempotency-Key" = String, Header, description = "Chave única por tentativa"),
    ),
    request_body = DadosContato,
    responses(
        (status = 201, description = "Contato criado", body = IdCriado),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Pessoa inexistente", body = CorpoErro),
        (status = 422, description = "Nome ou celular faltando", body = CorpoErro),
    ))]
pub async fn criar_contato(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    cabecalhos: HeaderMap,
    Json(d): Json<DadosContato>,
) -> Result<(StatusCode, Json<IdCriado>), Erro> {
    let corpo = serde_json::json!({ "pessoa": id, "pedido": corpo_json(&d)? });
    criar_uma_vez(
        estado,
        usuario,
        cabecalhos,
        "POST /api/v1/pessoas/{id}/contatos-emergencia",
        corpo,
        move |tx, u| ficha::criar_contato(tx, &u.id, &id, &d),
    )
    .await
}

#[utoipa::path(patch, path = "/api/v1/contatos-emergencia/{id}", tag = "ficha",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do contato")),
    request_body = DadosContato,
    responses(
        (status = 200, description = "Alterado; devolve o perfil", body = PessoaPerfil),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Contato inexistente", body = CorpoErro),
        (status = 422, description = "Dados inválidos", body = CorpoErro),
    ))]
pub async fn alterar_contato(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(d): Json<DadosContato>,
) -> Result<Json<PessoaPerfil>, Erro> {
    escrever_ficha(estado, usuario, move |tx, u| ficha::alterar_contato(tx, &u.id, &id, &d)).await
}

#[utoipa::path(delete, path = "/api/v1/contatos-emergencia/{id}", tag = "ficha",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do contato")),
    responses(
        (status = 200, description = "Excluído; devolve o perfil", body = PessoaPerfil),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Contato inexistente", body = CorpoErro),
    ))]
pub async fn excluir_contato(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
) -> Result<Json<PessoaPerfil>, Erro> {
    escrever_ficha(estado, usuario, move |tx, u| ficha::excluir_contato(tx, &u.id, &id)).await
}

// ---------- dependentes ----------

#[utoipa::path(post, path = "/api/v1/pessoas/{id}/dependentes", tag = "ficha",
    security(("sessao" = [])),
    params(
        ("id" = String, Path, description = "Id da pessoa"),
        ("Idempotency-Key" = String, Header, description = "Chave única por tentativa"),
    ),
    request_body = DadosDependente,
    responses(
        (status = 201, description = "Dependente criado", body = IdCriado),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Pessoa inexistente", body = CorpoErro),
        (status = 422, description = "Nome faltando, CPF ou data inválidos", body = CorpoErro),
    ))]
pub async fn criar_dependente(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    cabecalhos: HeaderMap,
    Json(d): Json<DadosDependente>,
) -> Result<(StatusCode, Json<IdCriado>), Erro> {
    let corpo = serde_json::json!({ "pessoa": id, "pedido": corpo_json(&d)? });
    criar_uma_vez(
        estado,
        usuario,
        cabecalhos,
        "POST /api/v1/pessoas/{id}/dependentes",
        corpo,
        move |tx, u| ficha::criar_dependente(tx, &u.id, &id, &d),
    )
    .await
}

#[utoipa::path(patch, path = "/api/v1/dependentes/{id}", tag = "ficha",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do dependente")),
    request_body = DadosDependente,
    responses(
        (status = 200, description = "Alterado; devolve o perfil", body = PessoaPerfil),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Dependente inexistente", body = CorpoErro),
        (status = 422, description = "Dados inválidos", body = CorpoErro),
    ))]
pub async fn alterar_dependente(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(d): Json<DadosDependente>,
) -> Result<Json<PessoaPerfil>, Erro> {
    escrever_ficha(estado, usuario, move |tx, u| ficha::alterar_dependente(tx, &u.id, &id, &d)).await
}

#[utoipa::path(delete, path = "/api/v1/dependentes/{id}", tag = "ficha",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do dependente")),
    responses(
        (status = 200, description = "Excluído; devolve o perfil", body = PessoaPerfil),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Dependente inexistente", body = CorpoErro),
    ))]
pub async fn excluir_dependente(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
) -> Result<Json<PessoaPerfil>, Erro> {
    escrever_ficha(estado, usuario, move |tx, u| ficha::excluir_dependente(tx, &u.id, &id)).await
}

// ---------- experiência ----------

#[utoipa::path(put, path = "/api/v1/vinculos/{id}/experiencia", tag = "ficha",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do vínculo")),
    request_body = DadosExperiencia,
    responses(
        (status = 200, description = "Registrada ou corrigida; devolve o perfil", body = PessoaPerfil),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Vínculo inexistente", body = CorpoErro),
        (status = 409, description = "`registro_alterado`", body = CorpoErro),
        (status = 422, description = "Data ou duração inválida; prorrogação antes do novo término", body = CorpoErro),
    ))]
pub async fn definir_experiencia(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(d): Json<DadosExperiencia>,
) -> Result<Json<PessoaPerfil>, Erro> {
    escrever_ficha(estado, usuario, move |tx, u| ficha::definir_experiencia(tx, &u.id, &id, &d)).await
}

#[utoipa::path(delete, path = "/api/v1/vinculos/{id}/experiencia", tag = "ficha",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do vínculo")),
    responses(
        (status = 200, description = "Excluída (com prorrogações); devolve o perfil", body = PessoaPerfil),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Vínculo sem experiência", body = CorpoErro),
    ))]
pub async fn excluir_experiencia(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
) -> Result<Json<PessoaPerfil>, Erro> {
    escrever_ficha(estado, usuario, move |tx, u| ficha::excluir_experiencia(tx, &u.id, &id)).await
}

#[utoipa::path(post, path = "/api/v1/vinculos/{id}/experiencia/prorrogacoes", tag = "ficha",
    security(("sessao" = [])),
    params(
        ("id" = String, Path, description = "Id do vínculo"),
        ("Idempotency-Key" = String, Header, description = "Chave única por tentativa"),
    ),
    request_body = NovaProrrogacao,
    responses(
        (status = 201, description = "Prorrogação registrada", body = IdCriado),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Vínculo inexistente", body = CorpoErro),
        (status = 409, description = "`sem_experiencia`", body = CorpoErro),
        (status = 422, description = "Novo término não passa do término atual", body = CorpoErro),
    ))]
pub async fn prorrogar(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    cabecalhos: HeaderMap,
    Json(p): Json<NovaProrrogacao>,
) -> Result<(StatusCode, Json<IdCriado>), Erro> {
    let corpo = serde_json::json!({ "vinculo": id, "pedido": corpo_json(&p)? });
    criar_uma_vez(
        estado,
        usuario,
        cabecalhos,
        "POST /api/v1/vinculos/{id}/experiencia/prorrogacoes",
        corpo,
        move |tx, u| ficha::prorrogar(tx, &u.id, &id, &p),
    )
    .await
}

#[utoipa::path(delete, path = "/api/v1/prorrogacoes/{id}", tag = "ficha",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id da prorrogação")),
    responses(
        (status = 200, description = "Excluída; devolve o perfil", body = PessoaPerfil),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Prorrogação inexistente", body = CorpoErro),
    ))]
pub async fn excluir_prorrogacao(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
) -> Result<Json<PessoaPerfil>, Erro> {
    escrever_ficha(estado, usuario, move |tx, u| ficha::excluir_prorrogacao(tx, &u.id, &id)).await
}

// ---------- benefícios ----------

#[utoipa::path(post, path = "/api/v1/vinculos/{id}/beneficios", tag = "ficha",
    security(("sessao" = [])),
    params(
        ("id" = String, Path, description = "Id do vínculo"),
        ("Idempotency-Key" = String, Header, description = "Chave única por tentativa"),
    ),
    request_body = DadosBeneficio,
    responses(
        (status = 201, description = "Benefício registrado", body = IdCriado),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Vínculo inexistente", body = CorpoErro),
        (status = 422, description = "Datas ou quantidade inválidas", body = CorpoErro),
    ))]
pub async fn criar_beneficio(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    cabecalhos: HeaderMap,
    Json(d): Json<DadosBeneficio>,
) -> Result<(StatusCode, Json<IdCriado>), Erro> {
    let corpo = serde_json::json!({ "vinculo": id, "pedido": corpo_json(&d)? });
    criar_uma_vez(
        estado,
        usuario,
        cabecalhos,
        "POST /api/v1/vinculos/{id}/beneficios",
        corpo,
        move |tx, u| ficha::criar_beneficio(tx, &u.id, &id, &d),
    )
    .await
}

#[utoipa::path(patch, path = "/api/v1/beneficios/{id}", tag = "ficha",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do benefício")),
    request_body = DadosBeneficio,
    responses(
        (status = 200, description = "Alterado; devolve o perfil", body = PessoaPerfil),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Benefício inexistente", body = CorpoErro),
        (status = 409, description = "`registro_alterado`", body = CorpoErro),
        (status = 422, description = "Dados inválidos", body = CorpoErro),
    ))]
pub async fn alterar_beneficio(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(d): Json<DadosBeneficio>,
) -> Result<Json<PessoaPerfil>, Erro> {
    escrever_ficha(estado, usuario, move |tx, u| ficha::alterar_beneficio(tx, &u.id, &id, &d)).await
}

#[utoipa::path(delete, path = "/api/v1/beneficios/{id}", tag = "ficha",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do benefício")),
    responses(
        (status = 200, description = "Excluído; devolve o perfil", body = PessoaPerfil),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Benefício inexistente", body = CorpoErro),
    ))]
pub async fn excluir_beneficio(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
) -> Result<Json<PessoaPerfil>, Erro> {
    escrever_ficha(estado, usuario, move |tx, u| ficha::excluir_beneficio(tx, &u.id, &id)).await
}

// ---------- adicionais (fatia 2) ----------

#[utoipa::path(post, path = "/api/v1/vinculos/{id}/adicionais", tag = "ficha",
    security(("sessao" = [])),
    params(
        ("id" = String, Path, description = "Id do vínculo"),
        ("Idempotency-Key" = String, Header, description = "Chave única por tentativa"),
    ),
    request_body = DadosAdicional,
    responses(
        (status = 201, description = "Adicional registrado (fecha a linha aberta anterior do mesmo tipo)", body = IdCriado),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Vínculo inexistente", body = CorpoErro),
        (status = 409, description = "`adicional_sobreposto`", body = CorpoErro),
        (status = 422, description = "Datas inválidas ou fora do vínculo", body = CorpoErro),
    ))]
pub async fn criar_adicional(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    cabecalhos: HeaderMap,
    Json(d): Json<DadosAdicional>,
) -> Result<(StatusCode, Json<IdCriado>), Erro> {
    let corpo = serde_json::json!({ "vinculo": id, "pedido": corpo_json(&d)? });
    criar_uma_vez(
        estado,
        usuario,
        cabecalhos,
        "POST /api/v1/vinculos/{id}/adicionais",
        corpo,
        move |tx, u| ficha::criar_adicional(tx, &u.id, &id, &d),
    )
    .await
}

#[utoipa::path(patch, path = "/api/v1/adicionais/{id}", tag = "ficha",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do adicional")),
    request_body = DadosAdicional,
    responses(
        (status = 200, description = "Alterado; devolve o perfil", body = PessoaPerfil),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Adicional inexistente", body = CorpoErro),
        (status = 409, description = "`registro_alterado` ou `adicional_sobreposto`", body = CorpoErro),
        (status = 422, description = "Dados inválidos", body = CorpoErro),
    ))]
pub async fn alterar_adicional(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(d): Json<DadosAdicional>,
) -> Result<Json<PessoaPerfil>, Erro> {
    escrever_ficha(estado, usuario, move |tx, u| ficha::alterar_adicional(tx, &u.id, &id, &d)).await
}

#[utoipa::path(delete, path = "/api/v1/adicionais/{id}", tag = "ficha",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do adicional")),
    responses(
        (status = 200, description = "Excluído; devolve o perfil", body = PessoaPerfil),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Adicional inexistente", body = CorpoErro),
    ))]
pub async fn excluir_adicional(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
) -> Result<Json<PessoaPerfil>, Erro> {
    escrever_ficha(estado, usuario, move |tx, u| ficha::excluir_adicional(tx, &u.id, &id)).await
}

// ---------- tipos de ocorrência e ocorrências ----------

#[utoipa::path(get, path = "/api/v1/ocorrencia-tipos", tag = "cadastros",
    security(("sessao" = [])),
    responses(
        (status = 200, description = "Tipos de ocorrência", body = [OcorrenciaTipoVista]),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
    ))]
pub async fn listar_tipos_ocorrencia(
    State(estado): State<Estado>,
    _: Autenticado,
) -> Result<Json<Vec<OcorrenciaTipoVista>>, Erro> {
    Ok(Json(estado.banco.ler(ocorrencias::listar_tipos).await?))
}

#[utoipa::path(post, path = "/api/v1/ocorrencia-tipos", tag = "cadastros",
    security(("sessao" = [])),
    request_body = NovoOcorrenciaTipo,
    responses(
        (status = 201, description = "Tipo criado", body = OcorrenciaTipoVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção", body = CorpoErro),
        (status = 409, description = "`tipo_existente`", body = CorpoErro),
        (status = 422, description = "Nome inválido ou efeito ainda não aceito", body = CorpoErro),
    ))]
pub async fn criar_tipo_ocorrencia(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Json(n): Json<NovoOcorrenciaTipo>,
) -> Result<(StatusCode, Json<OcorrenciaTipoVista>), Erro> {
    exigir_direcao(&usuario)?;
    let t = estado
        .banco
        .escrever(move |tx| {
            let id = ocorrencias::criar_tipo(tx, &usuario.id, &n)?;
            ocorrencias::tipo(tx, &id)
        })
        .await?;
    Ok((StatusCode::CREATED, Json(t)))
}

#[utoipa::path(patch, path = "/api/v1/ocorrencia-tipos/{id}", tag = "cadastros",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do tipo")),
    request_body = AlteracaoOcorrenciaTipo,
    responses(
        (status = 200, description = "Alterado", body = OcorrenciaTipoVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção", body = CorpoErro),
        (status = 404, description = "Tipo inexistente", body = CorpoErro),
        (status = 409, description = "`tipo_existente` ou `efeito_em_uso`", body = CorpoErro),
        (status = 422, description = "Dados inválidos", body = CorpoErro),
    ))]
pub async fn alterar_tipo_ocorrencia(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(a): Json<AlteracaoOcorrenciaTipo>,
) -> Result<Json<OcorrenciaTipoVista>, Erro> {
    exigir_direcao(&usuario)?;
    Ok(Json(
        estado
            .banco
            .escrever(move |tx| {
                ocorrencias::alterar_tipo(tx, &usuario.id, &id, &a)?;
                ocorrencias::tipo(tx, &id)
            })
            .await?,
    ))
}

#[utoipa::path(post, path = "/api/v1/vinculos/{id}/ocorrencias", tag = "ficha",
    security(("sessao" = [])),
    params(
        ("id" = String, Path, description = "Id do vínculo"),
        ("Idempotency-Key" = String, Header, description = "Chave única por tentativa"),
    ),
    request_body = DadosOcorrencia,
    responses(
        (status = 201, description = "Férias ou afastamento registrado", body = IdCriado),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo (que vejam a classe do tipo)", body = CorpoErro),
        (status = 404, description = "Vínculo inexistente", body = CorpoErro),
        (status = 422, description = "Datas fora do vínculo, férias sem fim, tipo inexistente…", body = CorpoErro),
    ))]
pub async fn criar_ocorrencia(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    cabecalhos: HeaderMap,
    Json(d): Json<DadosOcorrencia>,
) -> Result<(StatusCode, Json<IdCriado>), Erro> {
    let corpo = serde_json::json!({ "vinculo": id, "pedido": corpo_json(&d)? });
    criar_uma_vez(
        estado,
        usuario,
        cabecalhos,
        "POST /api/v1/vinculos/{id}/ocorrencias",
        corpo,
        move |tx, u| ocorrencias::criar(tx, &u.id, Visibilidade::de(u.papel), &id, &d),
    )
    .await
}

#[utoipa::path(patch, path = "/api/v1/ocorrencias/{id}", tag = "ficha",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id da ocorrência")),
    request_body = DadosOcorrencia,
    responses(
        (status = 200, description = "Corrigida; devolve o perfil", body = PessoaPerfil),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo (que vejam a classe do tipo)", body = CorpoErro),
        (status = 404, description = "Ocorrência inexistente", body = CorpoErro),
        (status = 409, description = "`registro_alterado`", body = CorpoErro),
        (status = 422, description = "Dados inválidos", body = CorpoErro),
    ))]
pub async fn alterar_ocorrencia(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(d): Json<DadosOcorrencia>,
) -> Result<Json<PessoaPerfil>, Erro> {
    escrever_ficha(estado, usuario, move |tx, u| {
        ocorrencias::alterar(tx, &u.id, Visibilidade::de(u.papel), &id, &d)
    })
    .await
}

#[utoipa::path(delete, path = "/api/v1/ocorrencias/{id}", tag = "ficha",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id da ocorrência")),
    responses(
        (status = 200, description = "Excluída (a linha fica para a auditoria); devolve o perfil", body = PessoaPerfil),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo (que vejam a classe do tipo)", body = CorpoErro),
        (status = 404, description = "Ocorrência inexistente", body = CorpoErro),
    ))]
pub async fn excluir_ocorrencia(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
) -> Result<Json<PessoaPerfil>, Erro> {
    escrever_ficha(estado, usuario, move |tx, u| {
        ocorrencias::excluir(tx, &u.id, Visibilidade::de(u.papel), &id)
    })
    .await
}

// ---------- categorias de documento ----------

#[utoipa::path(get, path = "/api/v1/documento-categorias", tag = "cadastros",
    security(("sessao" = [])),
    responses(
        (status = 200, description = "Categorias em ordem", body = [CategoriaVista]),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
    ))]
pub async fn listar_categorias(
    State(estado): State<Estado>,
    _: Autenticado,
) -> Result<Json<Vec<CategoriaVista>>, Erro> {
    Ok(Json(estado.banco.ler(documentos::listar_categorias).await?))
}

#[utoipa::path(post, path = "/api/v1/documento-categorias", tag = "cadastros",
    security(("sessao" = [])),
    request_body = NovaCategoria,
    responses(
        (status = 201, description = "Categoria criada", body = CategoriaVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção", body = CorpoErro),
        (status = 409, description = "`categoria_existente`", body = CorpoErro),
        (status = 422, description = "Dados inválidos", body = CorpoErro),
    ))]
pub async fn criar_categoria(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Json(n): Json<NovaCategoria>,
) -> Result<(StatusCode, Json<CategoriaVista>), Erro> {
    exigir_direcao(&usuario)?;
    let c = estado
        .banco
        .escrever(move |tx| {
            let id = documentos::criar_categoria(tx, &usuario.id, &n)?;
            documentos::categoria(tx, &id)
        })
        .await?;
    Ok((StatusCode::CREATED, Json(c)))
}

#[utoipa::path(patch, path = "/api/v1/documento-categorias/{id}", tag = "cadastros",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id da categoria")),
    request_body = AlteracaoCategoria,
    responses(
        (status = 200, description = "Alterada", body = CategoriaVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção", body = CorpoErro),
        (status = 404, description = "Categoria inexistente", body = CorpoErro),
        (status = 409, description = "`categoria_existente`", body = CorpoErro),
        (status = 422, description = "Dados inválidos", body = CorpoErro),
    ))]
pub async fn alterar_categoria(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(a): Json<AlteracaoCategoria>,
) -> Result<Json<CategoriaVista>, Erro> {
    exigir_direcao(&usuario)?;
    Ok(Json(
        estado
            .banco
            .escrever(move |tx| {
                documentos::alterar_categoria(tx, &usuario.id, &id, &a)?;
                documentos::categoria(tx, &id)
            })
            .await?,
    ))
}

// ---------- arquivos e documentos ----------

#[utoipa::path(post, path = "/api/v1/arquivos", tag = "documentos",
    security(("sessao" = [])),
    request_body(content = Vec<u8>, content_type = "application/octet-stream",
        description = "Os bytes do arquivo: PDF, JPEG, PNG, WebP, HEIC ou DOCX (o tipo é conferido pelo conteúdo)."),
    responses(
        (status = 201, description = "Gravado e reservado por 24 h para quem enviou; use o `sha256` no documento. Todos os papéis (a Consulta só manda para \"a classificar\")", body = ArquivoEnviado),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 413, description = "`arquivo_grande_demais`", body = CorpoErro),
        (status = 422, description = "`formato_nao_aceito` ou arquivo vazio", body = CorpoErro),
    ))]
pub async fn enviar_arquivo(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    corpo: Result<Bytes, BytesRejection>,
) -> Result<(StatusCode, Json<ArquivoEnviado>), Erro> {
    // D13: a Consulta também envia (o documento entra "a classificar", sem pessoa).
    let vis = Visibilidade::de(usuario.papel);
    let limite = estado.config.limite_upload_bytes;
    let corpo = corpo.map_err(|e| {
        if e.status() == StatusCode::PAYLOAD_TOO_LARGE {
            Erro::GrandeDemais(format!("o arquivo pode ter no máximo {} MB", limite / (1024 * 1024)))
        } else {
            Erro::Invalido("o envio do arquivo foi interrompido".into())
        }
    })?;
    let recusado = || Erro::ImagemRecusada {
        codigo: "formato_nao_aceito",
        mensagem: "tipo de arquivo não aceito em documentos (use PDF, JPEG, PNG, WebP, HEIC ou DOCX)".into(),
    };
    // Confere antes de gravar: só os tipos aceitos em documentos.
    let cabeca = &corpo[..corpo.len().min(512)];
    if !blobs::detectar_mime(cabeca).is_some_and(|m| documentos::MIMES_DOCUMENTO.contains(&m)) {
        return Err(if corpo.is_empty() { Erro::Invalido("arquivo vazio".into()) } else { recusado() });
    }
    let armazem = estado.blobs.clone();
    let blob = tokio::task::spawn_blocking(move || armazem.gravar(corpo.as_ref()))
        .await
        .map_err(|e| Erro::interno(format!("tarefa de arquivo falhou: {e}")))?
        .map_err(|e| match e {
            ErroBlob::Vazio => Erro::Invalido("arquivo vazio".into()),
            ErroBlob::GrandeDemais { limite } => {
                Erro::GrandeDemais(format!("o arquivo pode ter no máximo {} MB", limite / (1024 * 1024)))
            }
            ErroBlob::TipoNaoPermitido => recusado(),
            e => Erro::interno(format!("falha ao guardar o arquivo: {e}")),
        })?;
    let enviado =
        estado.banco.escrever(move |tx| documentos::registrar_envio(tx, &usuario.id, vis, &blob)).await?;
    Ok((StatusCode::CREATED, Json(enviado)))
}

#[derive(Debug, Deserialize)]
pub struct FiltroDocumentos {
    #[serde(default)]
    pub lixeira: bool,
}

#[utoipa::path(get, path = "/api/v1/pessoas/{id}/documentos", tag = "documentos",
    security(("sessao" = [])),
    params(
        ("id" = String, Path, description = "Id da pessoa"),
        ("lixeira" = Option<bool>, Query, description = "`true` lista só a lixeira"),
    ),
    responses(
        (status = 200, description = "Documentos que o papel pode ver", body = [DocumentoVista]),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo (D13: a Consulta só envia)", body = CorpoErro),
        (status = 404, description = "Pessoa inexistente", body = CorpoErro),
    ))]
pub async fn listar_documentos(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Query(f): Query<FiltroDocumentos>,
) -> Result<Json<Vec<DocumentoVista>>, Erro> {
    exigir_edicao(&usuario)?;
    let vis = Visibilidade::de(usuario.papel);
    Ok(Json(estado.banco.ler(move |c| documentos::listar(c, vis, &id, f.lixeira, relogio::hoje())).await?))
}

#[utoipa::path(post, path = "/api/v1/pessoas/{id}/documentos", tag = "documentos",
    security(("sessao" = [])),
    params(
        ("id" = String, Path, description = "Id da pessoa"),
        ("Idempotency-Key" = String, Header, description = "Chave única por tentativa"),
    ),
    request_body = NovoDocumento,
    responses(
        (status = 201, description = "Documento criado com a versão 1", body = IdCriado),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo (que vejam a classe)", body = CorpoErro),
        (status = 404, description = "Pessoa inexistente", body = CorpoErro),
        (status = 409, description = "`arquivo_nao_enviado` (reserva vencida ou de outro usuário)", body = CorpoErro),
        (status = 422, description = "Categoria, título, validade exigida ou classe inválidos", body = CorpoErro),
    ))]
pub async fn criar_documento(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    cabecalhos: HeaderMap,
    Json(n): Json<NovoDocumento>,
) -> Result<(StatusCode, Json<IdCriado>), Erro> {
    exigir_edicao(&usuario)?;
    let derivado = crate::rotas_documentos::preparar_paginas(&estado, n.arquivos()).await?;
    let corpo = serde_json::json!({ "pessoa": id, "pedido": corpo_json(&n)? });
    criar_uma_vez(estado, usuario, cabecalhos, "POST /api/v1/pessoas/{id}/documentos", corpo, move |tx, u| {
        documentos::criar(tx, &u.id, Visibilidade::de(u.papel), &id, &n, derivado.as_ref())
    })
    .await
}

#[utoipa::path(get, path = "/api/v1/documentos/{id}", tag = "documentos",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do documento")),
    responses(
        (status = 200, description = "O documento, com versões, páginas e ligações", body = DocumentoVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Inexistente ou de classe que o papel não vê", body = CorpoErro),
    ))]
pub async fn ver_documento(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
) -> Result<Json<DocumentoVista>, Erro> {
    exigir_edicao(&usuario)?;
    let vis = Visibilidade::de(usuario.papel);
    Ok(Json(estado.banco.ler(move |c| documentos::um(c, vis, &id, relogio::hoje())).await?))
}

/// Escreve algo no documento e devolve o documento atualizado.
async fn escrever_documento(
    estado: Estado,
    usuario: UsuarioSessao,
    id: String,
    f: impl FnOnce(&Transaction<'_>, &UsuarioSessao, Visibilidade, &str) -> Result<(), Erro> + Send + 'static,
) -> Result<Json<DocumentoVista>, Erro> {
    exigir_edicao(&usuario)?;
    let vis = Visibilidade::de(usuario.papel);
    Ok(Json(
        estado
            .banco
            .escrever(move |tx| {
                f(tx, &usuario, vis, &id)?;
                documentos::um(tx, vis, &id, relogio::hoje())
            })
            .await?,
    ))
}

#[utoipa::path(patch, path = "/api/v1/documentos/{id}", tag = "documentos",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do documento")),
    request_body = AlteracaoDocumento,
    responses(
        (status = 200, description = "Alterado", body = DocumentoVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Documento inexistente", body = CorpoErro),
        (status = 409, description = "`registro_alterado` ou `documento_na_lixeira`", body = CorpoErro),
        (status = 422, description = "Dados inválidos", body = CorpoErro),
    ))]
pub async fn alterar_documento(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(a): Json<AlteracaoDocumento>,
) -> Result<Json<DocumentoVista>, Erro> {
    escrever_documento(estado, usuario, id, move |tx, u, vis, id| documentos::alterar(tx, &u.id, vis, id, &a))
        .await
}

#[utoipa::path(post, path = "/api/v1/documentos/{id}/versoes", tag = "documentos",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do documento")),
    request_body = NovaVersaoArquivo,
    responses(
        (status = 200, description = "Versão nova gravada (a anterior fica)", body = DocumentoVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Documento inexistente", body = CorpoErro),
        (status = 409, description = "`registro_alterado`, `documento_na_lixeira` ou `arquivo_nao_enviado`", body = CorpoErro),
    ))]
pub async fn nova_versao_documento(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(v): Json<NovaVersaoArquivo>,
) -> Result<Json<DocumentoVista>, Erro> {
    exigir_edicao(&usuario)?;
    let derivado = crate::rotas_documentos::preparar_paginas(&estado, v.arquivos()).await?;
    escrever_documento(estado, usuario, id, move |tx, u, vis, id| {
        documentos::nova_versao(tx, &u.id, vis, id, &v, derivado.as_ref())
    })
    .await
}

#[utoipa::path(post, path = "/api/v1/documentos/{id}/lixeira", tag = "documentos",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do documento")),
    request_body = VersaoLida,
    responses(
        (status = 200, description = "Na lixeira (nada é apagado)", body = DocumentoVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Documento inexistente", body = CorpoErro),
        (status = 409, description = "`registro_alterado` ou `documento_na_lixeira`", body = CorpoErro),
    ))]
pub async fn documento_para_lixeira(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(v): Json<VersaoLida>,
) -> Result<Json<DocumentoVista>, Erro> {
    escrever_documento(estado, usuario, id, move |tx, u, vis, id| {
        documentos::mover_lixeira(tx, &u.id, vis, id, v.versao, true)
    })
    .await
}

#[utoipa::path(post, path = "/api/v1/documentos/{id}/restaurar", tag = "documentos",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do documento")),
    request_body = VersaoLida,
    responses(
        (status = 200, description = "Restaurado", body = DocumentoVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Documento inexistente", body = CorpoErro),
        (status = 409, description = "`registro_alterado` ou `documento_fora_da_lixeira`", body = CorpoErro),
    ))]
pub async fn restaurar_documento(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(v): Json<VersaoLida>,
) -> Result<Json<DocumentoVista>, Erro> {
    escrever_documento(estado, usuario, id, move |tx, u, vis, id| {
        documentos::mover_lixeira(tx, &u.id, vis, id, v.versao, false)
    })
    .await
}

#[utoipa::path(post, path = "/api/v1/documentos/{id}/ligacoes", tag = "documentos",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do documento")),
    request_body = NovaLigacao,
    responses(
        (status = 201, description = "Ligado", body = IdCriado),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Documento inexistente", body = CorpoErro),
        (status = 409, description = "`ligacao_existente`", body = CorpoErro),
        (status = 422, description = "Alvo inexistente ou de outra pessoa", body = CorpoErro),
    ))]
pub async fn ligar_documento(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(l): Json<NovaLigacao>,
) -> Result<(StatusCode, Json<IdCriado>), Erro> {
    exigir_edicao(&usuario)?;
    let vis = Visibilidade::de(usuario.papel);
    let r = estado.banco.escrever(move |tx| documentos::ligar(tx, &usuario.id, vis, &id, &l)).await?;
    Ok((StatusCode::CREATED, Json(r)))
}

#[utoipa::path(delete, path = "/api/v1/documento-ligacoes/{id}", tag = "documentos",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id da ligação")),
    responses(
        (status = 204, description = "Desligado"),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Ligação inexistente", body = CorpoErro),
    ))]
pub async fn desligar_documento(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
) -> Result<StatusCode, Erro> {
    exigir_edicao(&usuario)?;
    let vis = Visibilidade::de(usuario.papel);
    estado.banco.escrever(move |tx| documentos::desligar(tx, &usuario.id, vis, &id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
pub struct PedidoArquivo {
    #[serde(default)]
    pub versao: Option<i64>,
    #[serde(default)]
    pub baixar: bool,
}

/// Nome de arquivo seguro para o cabeçalho: ASCII simples em `filename`, UTF-8 em `filename*`.
pub(crate) fn disposicao(baixar: bool, nome: &str) -> String {
    let simples: String = nome
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ' ') { c } else { '_' })
        .collect();
    let codificado: String = nome
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_') {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect();
    let tipo = if baixar { "attachment" } else { "inline" };
    format!("{tipo}; filename=\"{simples}\"; filename*=UTF-8''{codificado}")
}

#[utoipa::path(get, path = "/api/v1/documentos/{id}/arquivo", tag = "documentos",
    security(("sessao" = [])),
    params(
        ("id" = String, Path, description = "Id do documento"),
        ("versao" = Option<i64>, Query, description = "Número da versão (padrão: a mais nova)"),
        ("baixar" = Option<bool>, Query, description = "`true` = download; senão, abre no navegador"),
    ),
    responses(
        (status = 200, description = "O arquivo (com várias fotos, o PDF derivado). Classe diferente de `geral` grava o acesso em `acesso_sensivel`", content_type = "application/octet-stream", body = Vec<u8>),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Documento ou versão inexistente, ou classe que o papel não vê", body = CorpoErro),
    ))]
pub async fn abrir_arquivo(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Query(p): Query<PedidoArquivo>,
) -> Result<Response, Erro> {
    exigir_edicao(&usuario)?;
    let vis = Visibilidade::de(usuario.papel);
    let baixar = p.baixar;
    let a = estado
        .banco
        .escrever(move |tx| documentos::abrir_arquivo(tx, &usuario.id, vis, &id, p.versao, baixar))
        .await?;
    responder_arquivo(&estado, a, baixar).await
}

/// Os bytes do arquivo, para abrir no navegador (isolado por CSP `sandbox`) ou baixar.
pub(crate) async fn responder_arquivo(
    estado: &Estado,
    a: documentos::ArquivoDocumento,
    baixar: bool,
) -> Result<Response, Erro> {
    let caminho = estado.blobs.caminho(&a.sha256).map_err(|e| Erro::interno(e.to_string()))?;
    let bytes = tokio::fs::read(caminho).await?;
    let cabecalhos = [
        (header::CONTENT_TYPE, a.mime.clone()),
        (header::CONTENT_DISPOSITION, disposicao(baixar, &a.nome)),
        (header::CACHE_CONTROL, "private, no-store".to_string()),
        (header::CONTENT_SECURITY_POLICY, "default-src 'none'; sandbox".to_string()),
    ];
    Ok((cabecalhos, bytes).into_response())
}

#[cfg(test)]
mod testes {
    use super::disposicao;

    #[test]
    fn nome_do_arquivo_sem_aspas_nem_quebra() {
        let d = disposicao(true, "ASO \"novo\"\r\nação.pdf");
        assert!(d.starts_with("attachment; filename=\"ASO _novo___a__o.pdf\""), "{d}");
        assert!(!d.contains('\r') && !d.contains('\n'));
        assert!(d.contains("filename*=UTF-8''ASO%20%22novo%22%0D%0Aa%C3%A7%C3%A3o.pdf"), "{d}");
    }
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ConsultaMunicipios {
    /// UF (sigla), obrigatória.
    pub uf: String,
    /// Parte do nome, sem diferenciar acento nem maiúsculas.
    #[serde(default)]
    pub q: Option<String>,
}

#[utoipa::path(get, path = "/api/v1/municipios", tag = "cadastros",
    security(("sessao" = [])),
    params(ConsultaMunicipios),
    responses(
        (status = 200, description = "Até 20 municípios da UF; os que começam pelo termo vêm primeiro", body = [MunicipioVista]),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 422, description = "`uf_desconhecida`", body = CorpoErro),
    ))]
pub async fn buscar_municipios(
    State(estado): State<Estado>,
    _: Autenticado,
    Query(q): Query<ConsultaMunicipios>,
) -> Result<Json<Vec<MunicipioVista>>, Erro> {
    Ok(Json(estado.banco.ler(move |c| municipios::buscar(c, &q.uf, q.q.as_deref())).await?))
}

#[utoipa::path(get, path = "/api/v1/cep/{cep}", tag = "cadastros",
    security(("sessao" = [])),
    params(("cep" = String, Path, description = "CEP, 8 dígitos (aceita hífen e ponto)")),
    responses(
        (status = 200, description = "Endereço do CEP (ViaCEP, consultado pelo servidor; só o CEP sai)", body = EnderecoCep),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 404, description = "`cep_nao_encontrado`", body = CorpoErro),
        (status = 422, description = "`cep_invalido`", body = CorpoErro),
        (status = 429, description = "`muitas_tentativas` (30 consultas por minuto por usuário)", body = CorpoErro),
        (status = 503, description = "`cep_indisponivel`: o ViaCEP não respondeu; preencha à mão", body = CorpoErro),
    ))]
pub async fn buscar_cep(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(cep): Path<String>,
) -> Result<Json<EnderecoCep>, Erro> {
    let servico = estado.cep.clone();
    let consulta = cep.clone();
    let r = tokio::task::spawn_blocking(move || servico.consultar(&usuario.id, &consulta))
        .await
        .map_err(|e| Erro::interno(e.to_string()))??;
    Ok(Json(estado.banco.ler(move |c| crate::cep::endereco(c, &cep, &r)).await?))
}
