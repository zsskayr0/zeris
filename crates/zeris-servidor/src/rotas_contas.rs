//! Rotas de contas e acesso (especificação F0): instalação, convites, links de redefinição,
//! usuários e aparelhos. As regras ficam em [`crate::contas`]; aqui só HTTP e permissão.

use axum::Json;
use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use zeris_dominio::Papel;

use crate::auth::{SessaoNova, UsuarioSessao, hash_token};
use crate::contas::{
    self, AlteracaoUsuario, Aparelho, ConvitePendente, InfoLink, Instalacao, LinkGerado, PrimeiraConta,
    UsuarioResumo,
};
use crate::erro::{CorpoErro, Erro};
use crate::foto::{self, FotoPerfil};
use crate::http::{Autenticado, Estado, cookie_sessao};
use crate::preferencias::{self, Preferencias, PreferenciasParciais};

fn exigir_direcao(usuario: &UsuarioSessao) -> Result<(), Erro> {
    if usuario.papel.administra_plataforma() { Ok(()) } else { Err(Erro::Proibido) }
}

fn responder_com_sessao(estado: &Estado, sessao: SessaoNova) -> Response {
    let cookie = cookie_sessao(&estado.config, &sessao.token, estado.config.duracao_sessao.as_secs());
    ([(header::SET_COOKIE, cookie)], Json(sessao.usuario)).into_response()
}

/// Link recém-gerado. O `link` aparece só nesta resposta; depois, nunca mais.
#[derive(Serialize, utoipa::ToSchema)]
pub struct LinkCriado {
    pub id: String,
    /// `<origem pública>/convite/<token>`, para copiar ou compartilhar.
    pub link: String,
    pub expira_em: String,
}

fn link_criado(estado: &Estado, l: LinkGerado) -> Result<Json<LinkCriado>, Erro> {
    let origem = estado
        .config
        .origem_publica()
        .ok_or_else(|| Erro::interno("nenhuma origem configurada para montar o link"))?;
    Ok(Json(LinkCriado { id: l.id, link: contas::montar_link(origem, &l.token), expira_em: l.expira_em }))
}

// ---------- instalação (público) ----------

#[utoipa::path(get, path = "/api/v1/instalacao", tag = "instalação",
    responses((status = 200, description = "Estado da instalação", body = Instalacao)))]
pub async fn ver_instalacao(State(estado): State<Estado>) -> Result<Json<Instalacao>, Erro> {
    Ok(Json(estado.banco.ler(contas::instalacao).await?))
}

#[derive(Deserialize, utoipa::ToSchema)]
pub struct PedidoInstalacao {
    pub nome_instituicao: String,
    /// Nome da pessoa (primeira conta, papel Direção).
    pub nome: String,
    pub login: String,
    pub senha: String,
    /// Nome do aparelho, para o usuário reconhecer a sessão depois.
    #[serde(default)]
    pub dispositivo: String,
}

#[utoipa::path(post, path = "/api/v1/instalacao", tag = "instalação",
    request_body = PedidoInstalacao,
    responses(
        (status = 200, description = "Primeira conta (Direção) criada e sessão aberta; o cookie vem em `Set-Cookie`", body = UsuarioSessao),
        (status = 409, description = "`instalacao_concluida` (já existe usuário) ou `login_em_uso`", body = CorpoErro),
        (status = 422, description = "Dados fora das regras", body = CorpoErro),
    ))]
pub async fn instalar(
    State(estado): State<Estado>,
    Json(p): Json<PedidoInstalacao>,
) -> Result<Response, Erro> {
    let duracao = estado.config.duracao_sessao;
    let sessao = estado
        .banco
        .escrever(move |tx| {
            contas::instalar(
                tx,
                PrimeiraConta {
                    nome_instituicao: &p.nome_instituicao,
                    nome: &p.nome,
                    login: &p.login,
                    senha: &p.senha,
                },
                &p.dispositivo,
                duracao,
            )
        })
        .await?;
    Ok(responder_com_sessao(&estado, sessao))
}

#[derive(Deserialize, utoipa::ToSchema)]
pub struct PedidoRenomearInstituicao {
    pub nome_instituicao: String,
}

#[utoipa::path(patch, path = "/api/v1/instalacao", tag = "instalação",
    security(("sessao" = [])),
    request_body = PedidoRenomearInstituicao,
    responses(
        (status = 200, description = "Nome da instituição alterado", body = Instalacao),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção, ou troca de senha pendente", body = CorpoErro),
        (status = 422, description = "Nome vazio ou longo demais", body = CorpoErro),
    ))]
pub async fn renomear_instituicao(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Json(p): Json<PedidoRenomearInstituicao>,
) -> Result<Json<Instalacao>, Erro> {
    exigir_direcao(&usuario)?;
    let r = estado
        .banco
        .escrever(move |tx| contas::renomear_instituicao(tx, &usuario.id, &p.nome_instituicao))
        .await?;
    Ok(Json(r))
}

// ---------- links (público) ----------

#[derive(Deserialize, utoipa::ToSchema)]
pub struct PedidoConsultarLink {
    /// O token vai no corpo, não na URL da API, para não parar em log.
    pub token: String,
}

/// Erros que contam no limitador de um token (404, 409, 410 e 422).
fn conta_como_falha(e: &Erro) -> bool {
    matches!(
        e,
        Erro::NaoEncontrado | Erro::LinkIndisponivel(_) | Erro::Invalido(_) | Erro::ConflitoCodigo { .. }
    )
}

#[utoipa::path(post, path = "/api/v1/convites/consultar", tag = "convites",
    request_body = PedidoConsultarLink,
    responses(
        (status = 200, description = "Dados do link, conforme o `tipo`", body = InfoLink),
        (status = 404, description = "Link inexistente", body = CorpoErro),
        (status = 410, description = "`link_expirado`, `link_usado` ou `link_revogado`", body = CorpoErro),
        (status = 429, description = "Bloqueado por excesso de tentativas com este link", body = CorpoErro),
    ))]
pub async fn consultar_link(
    State(estado): State<Estado>,
    Json(p): Json<PedidoConsultarLink>,
) -> Result<Json<InfoLink>, Erro> {
    let chave = hash_token(p.token.trim());
    if estado.limitador_links.bloqueado(&chave) {
        return Err(Erro::MuitasTentativas);
    }
    let r = estado.banco.ler(move |c| contas::consultar_link(c, &p.token)).await;
    if let Err(e) = &r
        && conta_como_falha(e)
    {
        estado.limitador_links.registrar_falha(&chave);
    }
    Ok(Json(r?))
}

#[derive(Deserialize, utoipa::ToSchema)]
pub struct PedidoAceitarLink {
    pub token: String,
    /// Obrigatório no cadastro (o usuário escolhido); ignorado na redefinição.
    #[serde(default)]
    pub login: Option<String>,
    pub senha: String,
    /// Nome do aparelho, para o usuário reconhecer a sessão depois.
    #[serde(default)]
    pub dispositivo: String,
}

#[utoipa::path(post, path = "/api/v1/convites/aceitar", tag = "convites",
    request_body = PedidoAceitarLink,
    responses(
        (status = 200, description = "Conta criada ou senha redefinida; sessão aberta e cookie em `Set-Cookie`", body = UsuarioSessao),
        (status = 404, description = "Link inexistente", body = CorpoErro),
        (status = 409, description = "`login_em_uso`", body = CorpoErro),
        (status = 410, description = "`link_expirado`, `link_usado` ou `link_revogado`", body = CorpoErro),
        (status = 422, description = "Usuário ou senha fora das regras", body = CorpoErro),
        (status = 429, description = "Bloqueado por excesso de tentativas com este link", body = CorpoErro),
    ))]
pub async fn aceitar_link(
    State(estado): State<Estado>,
    Json(p): Json<PedidoAceitarLink>,
) -> Result<Response, Erro> {
    let chave = hash_token(p.token.trim());
    if estado.limitador_links.bloqueado(&chave) {
        return Err(Erro::MuitasTentativas);
    }
    let duracao = estado.config.duracao_sessao;
    let r = estado
        .banco
        .escrever(move |tx| {
            contas::aceitar_link(tx, &p.token, p.login.as_deref(), &p.senha, &p.dispositivo, duracao)
        })
        .await;
    match r {
        Ok(sessao) => {
            estado.limitador_links.limpar(&chave);
            Ok(responder_com_sessao(&estado, sessao))
        }
        Err(e) => {
            if conta_como_falha(&e) {
                estado.limitador_links.registrar_falha(&chave);
            }
            Err(e)
        }
    }
}

// ---------- convites (Direção) ----------

#[utoipa::path(get, path = "/api/v1/convites", tag = "convites",
    security(("sessao" = [])),
    responses(
        (status = 200, description = "Convites de cadastro pendentes (sem o link)", body = [ConvitePendente]),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção, ou troca de senha pendente", body = CorpoErro),
    ))]
pub async fn listar_convites(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
) -> Result<Json<Vec<ConvitePendente>>, Erro> {
    exigir_direcao(&usuario)?;
    Ok(Json(estado.banco.ler(contas::listar_convites).await?))
}

#[derive(Deserialize, utoipa::ToSchema)]
pub struct PedidoConvite {
    /// Nome da pessoa convidada.
    pub nome: String,
    pub papel: Papel,
}

#[utoipa::path(post, path = "/api/v1/convites", tag = "convites",
    security(("sessao" = [])),
    request_body = PedidoConvite,
    responses(
        (status = 200, description = "Convite criado; o link aparece só aqui", body = LinkCriado),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção, ou troca de senha pendente", body = CorpoErro),
        (status = 422, description = "Nome vazio ou longo demais", body = CorpoErro),
    ))]
pub async fn criar_convite(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Json(p): Json<PedidoConvite>,
) -> Result<Json<LinkCriado>, Erro> {
    exigir_direcao(&usuario)?;
    let l = estado.banco.escrever(move |tx| contas::criar_convite(tx, &usuario.id, &p.nome, p.papel)).await?;
    link_criado(&estado, l)
}

#[utoipa::path(delete, path = "/api/v1/convites/{id}", tag = "convites",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do convite")),
    responses(
        (status = 204, description = "Convite revogado (revogar de novo não muda nada)"),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção, ou troca de senha pendente", body = CorpoErro),
        (status = 404, description = "Convite inexistente", body = CorpoErro),
        (status = 409, description = "`link_usado`: o convite já foi usado", body = CorpoErro),
    ))]
pub async fn revogar_convite(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
) -> Result<StatusCode, Erro> {
    exigir_direcao(&usuario)?;
    estado.banco.escrever(move |tx| contas::revogar_convite(tx, &usuario.id, &id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---------- usuários (Direção) ----------

#[utoipa::path(get, path = "/api/v1/usuarios", tag = "usuários",
    security(("sessao" = [])),
    responses(
        (status = 200, description = "Todos os usuários, ativos primeiro", body = [UsuarioResumo]),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção, ou troca de senha pendente", body = CorpoErro),
    ))]
pub async fn listar_usuarios(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
) -> Result<Json<Vec<UsuarioResumo>>, Erro> {
    exigir_direcao(&usuario)?;
    Ok(Json(estado.banco.ler(contas::listar_usuarios).await?))
}

#[derive(Deserialize, utoipa::ToSchema)]
pub struct PedidoAlterarUsuario {
    #[serde(default)]
    pub nome: Option<String>,
    #[serde(default)]
    pub papel: Option<Papel>,
    /// `false` desativa: encerra as sessões e revoga os links pendentes do usuário.
    #[serde(default)]
    pub ativo: Option<bool>,
    /// Dar ou tirar "Conceder ajuste" (D46) de um Administrativo.
    #[serde(default)]
    pub conceder_ajuste: Option<bool>,
}

#[utoipa::path(patch, path = "/api/v1/usuarios/{id}", tag = "usuários",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do usuário")),
    request_body = PedidoAlterarUsuario,
    responses(
        (status = 200, description = "Usuário alterado", body = UsuarioResumo),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção, ou troca de senha pendente", body = CorpoErro),
        (status = 404, description = "Usuário inexistente", body = CorpoErro),
        (status = 409, description = "`ultima_direcao`: a última Direção ativa não pode ser rebaixada nem desativada", body = CorpoErro),
        (status = 422, description = "Nome vazio ou longo demais", body = CorpoErro),
    ))]
pub async fn alterar_usuario(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(p): Json<PedidoAlterarUsuario>,
) -> Result<Json<UsuarioResumo>, Erro> {
    exigir_direcao(&usuario)?;
    let alt =
        AlteracaoUsuario { nome: p.nome, papel: p.papel, ativo: p.ativo, conceder_ajuste: p.conceder_ajuste };
    Ok(Json(estado.banco.escrever(move |tx| contas::alterar_usuario(tx, &usuario.id, &id, alt)).await?))
}

#[derive(Deserialize, utoipa::ToSchema)]
pub struct PedidoVincularPessoa {
    /// Pessoa a vincular; `null` desvincula.
    pub pessoa_id: Option<String>,
}

#[utoipa::path(put, path = "/api/v1/usuarios/{id}/pessoa", tag = "usuários",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do usuário")),
    request_body = PedidoVincularPessoa,
    responses(
        (status = 200, description = "Vínculo definido (ou desfeito); auditado", body = UsuarioResumo),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção, ou troca de senha pendente", body = CorpoErro),
        (status = 404, description = "Usuário inexistente", body = CorpoErro),
        (status = 409, description = "`pessoa_com_usuario`: a pessoa já tem outro usuário", body = CorpoErro),
        (status = 422, description = "Pessoa inexistente", body = CorpoErro),
    ))]
pub async fn vincular_pessoa(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(p): Json<PedidoVincularPessoa>,
) -> Result<Json<UsuarioResumo>, Erro> {
    exigir_direcao(&usuario)?;
    Ok(Json(
        estado
            .banco
            .escrever(move |tx| contas::vincular_pessoa(tx, &usuario.id, &id, p.pessoa_id.as_deref()))
            .await?,
    ))
}

#[utoipa::path(post, path = "/api/v1/usuarios/{id}/redefinicao", tag = "usuários",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do usuário")),
    responses(
        (status = 200, description = "Link de redefinição criado (os anteriores desse usuário foram revogados); o link aparece só aqui", body = LinkCriado),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção, ou troca de senha pendente", body = CorpoErro),
        (status = 404, description = "Usuário inexistente", body = CorpoErro),
        (status = 409, description = "`usuario_inativo`: reative o usuário antes", body = CorpoErro),
    ))]
pub async fn gerar_redefinicao(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
) -> Result<Json<LinkCriado>, Erro> {
    exigir_direcao(&usuario)?;
    let l =
        estado.banco.escrever(move |tx| contas::gerar_redefinicao(tx, Some(&usuario.id), &id, "ui")).await?;
    link_criado(&estado, l)
}

#[utoipa::path(get, path = "/api/v1/usuarios/{id}/sessoes", tag = "usuários",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do usuário")),
    responses(
        (status = 200, description = "Aparelhos com sessão aberta", body = [Aparelho]),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção, ou troca de senha pendente", body = CorpoErro),
        (status = 404, description = "Usuário inexistente", body = CorpoErro),
    ))]
pub async fn sessoes_do_usuario(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
) -> Result<Json<Vec<Aparelho>>, Erro> {
    exigir_direcao(&usuario)?;
    Ok(Json(estado.banco.ler(move |c| contas::listar_aparelhos(c, &id, &usuario.sessao_id)).await?))
}

#[utoipa::path(delete, path = "/api/v1/usuarios/{id}/sessoes/{sid}", tag = "usuários",
    security(("sessao" = [])),
    params(
        ("id" = String, Path, description = "Id do usuário"),
        ("sid" = String, Path, description = "Id da sessão"),
    ),
    responses(
        (status = 204, description = "Sessão encerrada"),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção, ou troca de senha pendente", body = CorpoErro),
        (status = 404, description = "Sessão inexistente para esse usuário", body = CorpoErro),
    ))]
pub async fn encerrar_sessao_do_usuario(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path((id, sid)): Path<(String, String)>,
) -> Result<Response, Erro> {
    exigir_direcao(&usuario)?;
    let atual = sid == usuario.sessao_id;
    estado.banco.escrever(move |tx| contas::encerrar_aparelho(tx, &usuario.id, &id, &sid)).await?;
    Ok(sem_conteudo(&estado, atual))
}

// ---------- meus aparelhos ----------

#[utoipa::path(get, path = "/api/v1/eu/sessoes", tag = "sessão",
    security(("sessao" = [])),
    responses(
        (status = 200, description = "Aparelhos do próprio usuário; `atual` marca este", body = [Aparelho]),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Troca de senha pendente", body = CorpoErro),
    ))]
pub async fn minhas_sessoes(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
) -> Result<Json<Vec<Aparelho>>, Erro> {
    Ok(Json(estado.banco.ler(move |c| contas::listar_aparelhos(c, &usuario.id, &usuario.sessao_id)).await?))
}

#[utoipa::path(delete, path = "/api/v1/eu/sessoes/{id}", tag = "sessão",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id da sessão")),
    responses(
        (status = 204, description = "Aparelho encerrado; se for o atual, o cookie é apagado (equivale a sair)"),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Troca de senha pendente", body = CorpoErro),
        (status = 404, description = "Sessão inexistente para este usuário", body = CorpoErro),
    ))]
pub async fn encerrar_minha_sessao(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
) -> Result<Response, Erro> {
    let atual = id == usuario.sessao_id;
    estado.banco.escrever(move |tx| contas::encerrar_aparelho(tx, &usuario.id, &usuario.id, &id)).await?;
    Ok(sem_conteudo(&estado, atual))
}

/// 204; quando a sessão encerrada é a da própria requisição, apaga também o cookie.
fn sem_conteudo(estado: &Estado, apagar_cookie: bool) -> Response {
    if apagar_cookie {
        ([(header::SET_COOKIE, cookie_sessao(&estado.config, "", 0))], StatusCode::NO_CONTENT).into_response()
    } else {
        StatusCode::NO_CONTENT.into_response()
    }
}

// ---------- minhas preferências ----------

#[utoipa::path(get, path = "/api/v1/eu/preferencias", tag = "sessão",
    security(("sessao" = [])),
    responses(
        (status = 200, description = "Preferências do perfil (padrões quando nada foi salvo)", body = Preferencias),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Troca de senha pendente", body = CorpoErro),
    ))]
pub async fn minhas_preferencias(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
) -> Result<Json<Preferencias>, Erro> {
    Ok(Json(estado.banco.ler(move |c| preferencias::ler(c, &usuario.id)).await?))
}

#[utoipa::path(patch, path = "/api/v1/eu/preferencias", tag = "sessão",
    security(("sessao" = [])),
    request_body = PreferenciasParciais,
    responses(
        (status = 200, description = "Preferências completas depois da mudança (vale a última escrita)", body = Preferencias),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Troca de senha pendente", body = CorpoErro),
        (status = 422, description = "Campo desconhecido ou valor fora do domínio; nada é gravado", body = CorpoErro),
    ))]
pub async fn alterar_minhas_preferencias(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Json(parcial): Json<serde_json::Value>,
) -> Result<Json<Preferencias>, Erro> {
    Ok(Json(estado.banco.escrever(move |tx| preferencias::atualizar(tx, &usuario.id, &parcial)).await?))
}

// ---------- foto de perfil ----------

#[utoipa::path(put, path = "/api/v1/eu/foto", tag = "sessão",
    security(("sessao" = [])),
    request_body(content = Vec<u8>, content_type = "application/octet-stream",
        description = "Os bytes de uma imagem JPEG, PNG ou WebP (até 8 MB e 8000×8000 px). O tipo é conferido pelo conteúdo."),
    responses(
        (status = 200, description = "Foto recodificada (JPEG quadrado, sem metadados) e guardada", body = FotoPerfil),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Troca de senha pendente", body = CorpoErro),
        (status = 413, description = "`arquivo_grande_demais`", body = CorpoErro),
        (status = 422, description = "`formato_nao_aceito`, `imagem_dimensoes` ou `imagem_invalida`", body = CorpoErro),
    ))]
pub async fn enviar_minha_foto(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    corpo: Result<Bytes, BytesRejection>,
) -> Result<Json<FotoPerfil>, Erro> {
    let corpo = corpo.map_err(|e| {
        if e.status() == StatusCode::PAYLOAD_TOO_LARGE {
            let mb = foto::LIMITE_ENTRADA_BYTES / (1024 * 1024);
            Erro::GrandeDemais(format!("a imagem pode ter no máximo {mb} MB"))
        } else {
            Erro::Invalido("o envio da imagem foi interrompido".into())
        }
    })?;
    let vez = estado
        .vez_da_imagem
        .clone()
        .acquire_owned()
        .await
        .map_err(|e| Erro::interno(format!("fila de imagens fechada: {e}")))?;
    let blobs = estado.blobs.clone();
    // Protocolo do ADR 0003: o arquivo é gravado antes de o banco apontar para ele.
    let blob = tokio::task::spawn_blocking(move || {
        let _vez = vez;
        let jpeg = foto::processar(&corpo)?;
        blobs.gravar(jpeg.as_slice()).map_err(|e| Erro::interno(format!("falha ao guardar a foto: {e}")))
    })
    .await
    .map_err(|e| Erro::interno(format!("tarefa de imagem falhou: {e}")))??;
    let sha256 = blob.sha256.clone();
    estado.banco.escrever(move |tx| foto::definir(tx, &usuario.id, &blob)).await?;
    Ok(Json(FotoPerfil { foto: sha256 }))
}

#[utoipa::path(delete, path = "/api/v1/eu/foto", tag = "sessão",
    security(("sessao" = [])),
    responses(
        (status = 204, description = "Sem foto: voltam as iniciais (remover de novo não muda nada)"),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Troca de senha pendente", body = CorpoErro),
    ))]
pub async fn remover_minha_foto(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
) -> Result<StatusCode, Erro> {
    estado.banco.escrever(move |tx| foto::remover(tx, &usuario.id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `If-None-Match` contém o `ETag` atual (aceita lista, `W/` e `*`).
fn ja_tem(cabecalhos: &HeaderMap, etag: &str) -> bool {
    cabecalhos
        .get_all(header::IF_NONE_MATCH)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .map(|v| v.trim())
        .any(|v| v == "*" || v.strip_prefix("W/").unwrap_or(v) == etag)
}

#[utoipa::path(get, path = "/api/v1/usuarios/{id}/foto", tag = "usuários",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do usuário")),
    responses(
        (status = 200, description = "A imagem; `ETag` = SHA-256 entre aspas", content_type = "image/jpeg", body = Vec<u8>),
        (status = 304, description = "O `If-None-Match` enviado ainda vale"),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Troca de senha pendente", body = CorpoErro),
        (status = 404, description = "Usuário sem foto ou inexistente", body = CorpoErro),
    ))]
pub async fn ver_foto(
    State(estado): State<Estado>,
    _: Autenticado,
    Path(id): Path<String>,
    cabecalhos: HeaderMap,
) -> Result<Response, Erro> {
    let sha256 = estado.banco.ler(move |c| foto::hash_atual(c, &id)).await?.ok_or(Erro::NaoEncontrado)?;
    let etag = format!("\"{sha256}\"");
    // `no-cache`: o navegador pode guardar, mas pergunta antes de cada uso, e só quem está
    // logado recebe a confirmação.
    let comuns = [
        (header::ETAG, etag.clone()),
        (header::CACHE_CONTROL, "private, no-cache".to_string()),
        (header::CONTENT_SECURITY_POLICY, "default-src 'none'; sandbox".to_string()),
    ];
    if ja_tem(&cabecalhos, &etag) {
        return Ok((StatusCode::NOT_MODIFIED, comuns).into_response());
    }
    let caminho = estado.blobs.caminho(&sha256).map_err(|e| Erro::interno(e.to_string()))?;
    let bytes = tokio::fs::read(caminho).await?;
    let tipo = [
        (header::CONTENT_TYPE, foto::MIME_FOTO),
        (header::CONTENT_DISPOSITION, "inline; filename=\"foto.jpg\""),
    ];
    Ok((comuns, tipo, bytes).into_response())
}
