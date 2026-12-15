//! Contas e acesso (especificação F0, D22–D24): configuração inicial, convites de cadastro,
//! links de redefinição, administração de usuários e aparelhos.
//!
//! Regras que valem para todo link de uso único:
//! - o token nunca é guardado, só o SHA-256 dele;
//! - o link vale uma vez, até `expira_em`, e pode ser revogado;
//! - toda escrita é auditada na mesma transação.
//!
//! Os eventos sem ação própria na auditoria (`convite_criado`, `convite_revogado`,
//! `convite_usado`, `instalacao`) usam `criacao`/`mudanca` com o nome do evento em `depois.evento`.

use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, Transaction};
use serde::Serialize;
use serde_json::json;
use time::OffsetDateTime;
use zeris_dominio::Papel;

use crate::auditoria::{self, Registro};
use crate::auth::{self, Autor, NovoUsuario, SessaoNova};
use crate::erro::{Erro, MotivoLink};
use crate::relogio;

/// [HIPÓTESE] validade do convite de cadastro; revisar com o usuário.
pub const VALIDADE_CONVITE_CADASTRO: Duration = Duration::from_secs(7 * 24 * 3600);
/// [HIPÓTESE] validade do link de redefinição de senha; revisar com o usuário.
pub const VALIDADE_REDEFINICAO: Duration = Duration::from_secs(24 * 3600);

pub const CHAVE_NOME_INSTITUICAO: &str = "nome_instituicao";
const NOME_INSTITUICAO_MAX: usize = 120;

/// `<origem pública>/convite/<token>`: o caminho da tela de registro na interface.
pub fn montar_link(origem_publica: &str, token: &str) -> String {
    format!("{}/convite/{token}", origem_publica.trim_end_matches('/'))
}

fn papel_do_banco(papel: &str) -> Result<Papel, Erro> {
    papel.parse().map_err(|_| Erro::interno("papel inválido no banco"))
}

// ---------- instalação ----------

/// Estado da instalação: a interface decide entre configuração inicial e login.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct Instalacao {
    /// `true` quando já existe pelo menos um usuário.
    pub configurada: bool,
    pub nome_instituicao: Option<String>,
}

pub fn instalacao(conn: &Connection) -> Result<Instalacao, Erro> {
    let usuarios: i64 = conn.query_row("SELECT count(*) FROM usuario", [], |r| r.get(0))?;
    Ok(Instalacao { configurada: usuarios > 0, nome_instituicao: nome_instituicao(conn)? })
}

fn nome_instituicao(conn: &Connection) -> Result<Option<String>, Erro> {
    Ok(conn
        .query_row("SELECT valor FROM configuracao WHERE chave = ?1", [CHAVE_NOME_INSTITUICAO], |r| r.get(0))
        .optional()?)
}

fn validar_nome_instituicao(nome: &str) -> Result<String, Erro> {
    let nome = nome.trim();
    if nome.is_empty() {
        return Err(Erro::Invalido("o nome da instituição é obrigatório".into()));
    }
    if nome.chars().count() > NOME_INSTITUICAO_MAX {
        return Err(Erro::Invalido(format!(
            "o nome da instituição pode ter no máximo {NOME_INSTITUICAO_MAX} caracteres"
        )));
    }
    Ok(nome.to_string())
}

fn gravar_nome_instituicao(tx: &Transaction<'_>, nome: &str) -> Result<(), Erro> {
    tx.execute(
        "INSERT INTO configuracao (chave, valor, atualizado_em) VALUES (?1, ?2, ?3)
         ON CONFLICT (chave) DO UPDATE SET valor = excluded.valor, atualizado_em = excluded.atualizado_em",
        rusqlite::params![CHAVE_NOME_INSTITUICAO, nome, relogio::agora()],
    )?;
    Ok(())
}

pub struct PrimeiraConta<'a> {
    pub nome_instituicao: &'a str,
    pub nome: &'a str,
    pub login: &'a str,
    pub senha: &'a str,
}

/// Configuração inicial: só com **nenhum** usuário, conferido dentro desta transação
/// (`BEGIN IMMEDIATE`), então duas abas ao mesmo tempo não criam duas contas.
pub fn instalar(
    tx: &Transaction<'_>,
    p: PrimeiraConta<'_>,
    dispositivo: &str,
    duracao: Duration,
) -> Result<SessaoNova, Erro> {
    let usuarios: i64 = tx.query_row("SELECT count(*) FROM usuario", [], |r| r.get(0))?;
    if usuarios > 0 {
        return Err(Erro::ConflitoCodigo {
            codigo: "instalacao_concluida",
            mensagem: "o ZERIS já foi configurado; entre com seu usuário e senha".into(),
        });
    }
    let nome_instituicao = validar_nome_instituicao(p.nome_instituicao)?;
    let id = auth::criar_usuario(
        tx,
        NovoUsuario {
            login: p.login,
            nome: p.nome,
            papel: Papel::Direcao,
            senha: p.senha,
            trocar_senha: false,
        },
        Autor::OProprio,
        "ui",
        Some(json!({ "evento": "instalacao" })),
    )?;
    gravar_nome_instituicao(tx, &nome_instituicao)?;
    auditoria::registrar(
        tx,
        Registro {
            acao: "criacao",
            entidade: "configuracao",
            entidade_id: CHAVE_NOME_INSTITUICAO,
            usuario_id: Some(&id),
            depois: Some(json!({ "evento": "instalacao", "nome_instituicao": nome_instituicao })),
            origem: "ui",
            ..Default::default()
        },
    )?;
    auth::abrir_sessao(tx, &id, dispositivo, duracao)
}

pub fn renomear_instituicao(tx: &Transaction<'_>, autor_id: &str, nome: &str) -> Result<Instalacao, Erro> {
    let nome = validar_nome_instituicao(nome)?;
    let antes = nome_instituicao(tx)?;
    if antes.as_deref() != Some(nome.as_str()) {
        gravar_nome_instituicao(tx, &nome)?;
        auditoria::registrar(
            tx,
            Registro {
                acao: "mudanca",
                entidade: "configuracao",
                entidade_id: CHAVE_NOME_INSTITUICAO,
                usuario_id: Some(autor_id),
                antes: Some(json!({ "nome_instituicao": antes })),
                depois: Some(json!({ "nome_instituicao": nome })),
                origem: "ui",
                ..Default::default()
            },
        )?;
    }
    instalacao(tx)
}

// ---------- links (convite e redefinição) ----------

/// Link recém-criado. O token só existe aqui: no banco fica o hash.
#[derive(Debug)]
pub struct LinkGerado {
    pub id: String,
    pub token: String,
    pub expira_em: String,
}

struct LinhaLink {
    id: String,
    tipo: String,
    usuario_id: Option<String>,
    nome: Option<String>,
    papel: Option<String>,
    criado_por: Option<String>,
    expira_em: String,
    usado_em: Option<String>,
    revogado_em: Option<String>,
}

fn buscar_link(conn: &Connection, token: &str) -> Result<LinhaLink, Erro> {
    conn.query_row(
        "SELECT id, tipo, usuario_id, nome, papel, criado_por, expira_em, usado_em, revogado_em
           FROM convite WHERE token_hash = ?1",
        [auth::hash_token(token.trim())],
        |r| {
            Ok(LinhaLink {
                id: r.get(0)?,
                tipo: r.get(1)?,
                usuario_id: r.get(2)?,
                nome: r.get(3)?,
                papel: r.get(4)?,
                criado_por: r.get(5)?,
                expira_em: r.get(6)?,
                usado_em: r.get(7)?,
                revogado_em: r.get(8)?,
            })
        },
    )
    .optional()?
    .ok_or(Erro::NaoEncontrado)
}

/// Confere se o link ainda vale. Ordem: usado, revogado, expirado.
fn conferir_validade(conn: &Connection, l: &LinhaLink) -> Result<(), Erro> {
    if l.usado_em.is_some() {
        return Err(Erro::LinkIndisponivel(MotivoLink::Usado));
    }
    if l.revogado_em.is_some() {
        return Err(Erro::LinkIndisponivel(MotivoLink::Revogado));
    }
    if l.expira_em <= relogio::agora() {
        return Err(Erro::LinkIndisponivel(MotivoLink::Expirado));
    }
    // Defesa extra: desativar revoga os links, mas um usuário inativo nunca redefine a senha.
    if let Some(uid) = &l.usuario_id {
        let ativo: bool = conn.query_row("SELECT ativo FROM usuario WHERE id = ?1", [uid], |r| r.get(0))?;
        if !ativo {
            return Err(Erro::LinkIndisponivel(MotivoLink::Revogado));
        }
    }
    Ok(())
}

/// Para que serve o link; define o `tipo`, a validade e as colunas preenchidas.
enum AlvoLink<'a> {
    Cadastro { nome: &'a str, papel: Papel },
    Redefinicao { usuario_id: &'a str },
}

fn inserir_link(
    tx: &Transaction<'_>,
    alvo: AlvoLink<'_>,
    criado_por: Option<&str>,
    origem: &str,
) -> Result<LinkGerado, Erro> {
    let (tipo, usuario_id, nome, papel, validade) = match alvo {
        AlvoLink::Cadastro { nome, papel } => {
            ("cadastro", None, Some(nome), Some(papel), VALIDADE_CONVITE_CADASTRO)
        }
        AlvoLink::Redefinicao { usuario_id } => {
            ("redefinicao", Some(usuario_id), None, None, VALIDADE_REDEFINICAO)
        }
    };
    let token = auth::novo_token();
    let id = relogio::novo_id();
    let agora_t = OffsetDateTime::now_utc();
    let expira_em = relogio::formatar(agora_t + validade);
    tx.execute(
        "INSERT INTO convite (id, token_hash, tipo, usuario_id, nome, papel, criado_por, criado_em, expira_em)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        rusqlite::params![
            id,
            auth::hash_token(&token),
            tipo,
            usuario_id,
            nome,
            papel.map(Papel::como_str),
            criado_por,
            relogio::formatar(agora_t),
            expira_em
        ],
    )?;
    auditoria::registrar(
        tx,
        Registro {
            acao: "criacao",
            entidade: "convite",
            entidade_id: &id,
            usuario_id: criado_por,
            depois: Some(json!({
                "evento": "convite_criado",
                "tipo": tipo,
                "usuario_id": usuario_id,
                "nome": nome,
                "papel": papel,
                "expira_em": expira_em,
            })),
            origem,
            ..Default::default()
        },
    )?;
    Ok(LinkGerado { id, token, expira_em })
}

/// Revoga os links em aberto que casam com `filtro` (trecho SQL com `?1`) e audita cada um.
/// Devolve quantos foram revogados.
fn revogar_links(
    tx: &Transaction<'_>,
    filtro: &str,
    parametro: &str,
    autor_id: Option<&str>,
    motivo: &str,
    origem: &str,
) -> Result<usize, Erro> {
    let ids: Vec<String> = {
        let sql = format!(
            "SELECT id FROM convite WHERE usado_em IS NULL AND revogado_em IS NULL AND ({filtro}) ORDER BY id"
        );
        let mut stmt = tx.prepare(&sql)?;
        stmt.query_map([parametro], |r| r.get(0))?.collect::<Result<_, _>>()?
    };
    let agora = relogio::agora();
    for id in &ids {
        tx.execute("UPDATE convite SET revogado_em = ?1 WHERE id = ?2", [&agora, id])?;
        auditoria::registrar(
            tx,
            Registro {
                acao: "mudanca",
                entidade: "convite",
                entidade_id: id,
                usuario_id: autor_id,
                depois: Some(json!({ "evento": "convite_revogado", "revogado_em": agora })),
                motivo: Some(motivo),
                origem,
                ..Default::default()
            },
        )?;
    }
    Ok(ids.len())
}

/// Convite de cadastro: a pessoa escolhe o próprio usuário e a senha ao abrir o link.
pub fn criar_convite(
    tx: &Transaction<'_>,
    autor_id: &str,
    nome: &str,
    papel: Papel,
) -> Result<LinkGerado, Erro> {
    let nome = auth::validar_nome(nome)?;
    inserir_link(tx, AlvoLink::Cadastro { nome: &nome, papel }, Some(autor_id), "ui")
}

/// Link de redefinição de senha. Revoga os links de redefinição anteriores desse usuário.
/// `autor_id` nulo = terminal de emergência.
pub fn gerar_redefinicao(
    tx: &Transaction<'_>,
    autor_id: Option<&str>,
    usuario_id: &str,
    origem: &str,
) -> Result<LinkGerado, Erro> {
    let ativo: bool = tx
        .query_row("SELECT ativo FROM usuario WHERE id = ?1", [usuario_id], |r| r.get(0))
        .optional()?
        .ok_or(Erro::NaoEncontrado)?;
    if !ativo {
        return Err(Erro::ConflitoCodigo {
            codigo: "usuario_inativo",
            mensagem: "o usuário está desativado; reative-o antes de gerar o link".into(),
        });
    }
    revogar_links(
        tx,
        "tipo = 'redefinicao' AND usuario_id = ?1",
        usuario_id,
        autor_id,
        "substituído por um link de redefinição novo",
        origem,
    )?;
    inserir_link(tx, AlvoLink::Redefinicao { usuario_id }, autor_id, origem)
}

/// Convite de cadastro ainda pendente (sem token: o link só aparece na criação).
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct ConvitePendente {
    pub id: String,
    pub nome: String,
    pub papel: Papel,
    /// Nome de quem convidou.
    pub criado_por: Option<String>,
    pub criado_em: String,
    pub expira_em: String,
}

pub fn listar_convites(conn: &Connection) -> Result<Vec<ConvitePendente>, Erro> {
    let mut stmt = conn.prepare(
        "SELECT c.id, c.nome, c.papel, u.nome, c.criado_em, c.expira_em
           FROM convite c LEFT JOIN usuario u ON u.id = c.criado_por
          WHERE c.tipo = 'cadastro' AND c.usado_em IS NULL AND c.revogado_em IS NULL AND c.expira_em > ?1
          ORDER BY c.criado_em DESC",
    )?;
    let linhas = stmt.query_map([relogio::agora()], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, Option<String>>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, String>(5)?,
        ))
    })?;
    linhas
        .map(|l| {
            let (id, nome, papel, criado_por, criado_em, expira_em) = l?;
            Ok(ConvitePendente { id, nome, papel: papel_do_banco(&papel)?, criado_por, criado_em, expira_em })
        })
        .collect()
}

/// Revoga um convite. Revogar de novo não muda nada; um convite já usado não pode ser revogado.
pub fn revogar_convite(tx: &Transaction<'_>, autor_id: &str, id: &str) -> Result<(), Erro> {
    let usado: Option<String> = tx
        .query_row("SELECT usado_em FROM convite WHERE id = ?1", [id], |r| r.get(0))
        .optional()?
        .ok_or(Erro::NaoEncontrado)?;
    if usado.is_some() {
        return Err(Erro::ConflitoCodigo {
            codigo: "link_usado",
            mensagem: "este link já foi usado e não pode mais ser revogado".into(),
        });
    }
    revogar_links(tx, "id = ?1", id, Some(autor_id), "revogado pela Direção", "ui")?;
    Ok(())
}

/// O que a tela de registro mostra antes de a pessoa preencher o formulário.
#[derive(Debug, Serialize, utoipa::ToSchema)]
#[serde(tag = "tipo", rename_all = "snake_case")]
pub enum InfoLink {
    /// Convite de cadastro.
    Cadastro {
        nome: String,
        papel: Papel,
        /// Nome de quem convidou.
        convidado_por: Option<String>,
        expira_em: String,
    },
    /// Redefinição de senha de um usuário existente.
    Redefinicao { login: String, nome: String, expira_em: String },
}

pub fn consultar_link(conn: &Connection, token: &str) -> Result<InfoLink, Erro> {
    let l = buscar_link(conn, token)?;
    conferir_validade(conn, &l)?;
    match l.tipo.as_str() {
        "cadastro" => {
            let convidado_por = match &l.criado_por {
                Some(uid) => conn
                    .query_row("SELECT nome FROM usuario WHERE id = ?1", [uid], |r| r.get(0))
                    .optional()?,
                None => None,
            };
            Ok(InfoLink::Cadastro {
                nome: l.nome.unwrap_or_default(),
                papel: papel_do_banco(l.papel.as_deref().unwrap_or_default())?,
                convidado_por,
                expira_em: l.expira_em,
            })
        }
        _ => {
            let uid = l.usuario_id.ok_or_else(|| Erro::interno("redefinição sem usuário"))?;
            let (login, nome) =
                conn.query_row("SELECT login, nome FROM usuario WHERE id = ?1", [&uid], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })?;
            Ok(InfoLink::Redefinicao { login, nome, expira_em: l.expira_em })
        }
    }
}

fn marcar_usado(tx: &Transaction<'_>, l: &LinhaLink, usado_por: &str) -> Result<(), Erro> {
    let agora = relogio::agora();
    let n = tx.execute(
        "UPDATE convite SET usado_em = ?1, usado_por = ?2
          WHERE id = ?3 AND usado_em IS NULL AND revogado_em IS NULL",
        rusqlite::params![agora, usado_por, l.id],
    )?;
    if n != 1 {
        return Err(Erro::LinkIndisponivel(MotivoLink::Usado));
    }
    auditoria::registrar(
        tx,
        Registro {
            acao: "mudanca",
            entidade: "convite",
            entidade_id: &l.id,
            usuario_id: Some(usado_por),
            depois: Some(
                json!({ "evento": "convite_usado", "tipo": l.tipo, "usado_por": usado_por, "usado_em": agora }),
            ),
            origem: "ui",
            ..Default::default()
        },
    )?;
    Ok(())
}

/// Aceita um link, tudo nesta transação: valida, marca como usado, cria o usuário (cadastro) ou
/// troca a senha e revoga todas as sessões (redefinição), abre a sessão nova e audita.
pub fn aceitar_link(
    tx: &Transaction<'_>,
    token: &str,
    login: Option<&str>,
    senha: &str,
    dispositivo: &str,
    duracao: Duration,
) -> Result<SessaoNova, Erro> {
    let l = buscar_link(tx, token)?;
    conferir_validade(tx, &l)?;
    let usuario_id = match l.tipo.as_str() {
        "cadastro" => {
            let login = login
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| Erro::Invalido("escolha um nome de usuário".into()))?;
            auth::criar_usuario(
                tx,
                NovoUsuario {
                    login,
                    nome: l.nome.as_deref().unwrap_or_default(),
                    papel: papel_do_banco(l.papel.as_deref().unwrap_or_default())?,
                    senha,
                    trocar_senha: false,
                },
                Autor::OProprio,
                "ui",
                Some(json!({ "convite_id": l.id })),
            )?
        }
        _ => {
            let uid = l.usuario_id.clone().ok_or_else(|| Erro::interno("redefinição sem usuário"))?;
            auth::validar_nova_senha(senha)?;
            let agora = relogio::agora();
            tx.execute(
                "UPDATE usuario SET senha_hash = ?1, trocar_senha = 0, atualizado_em = ?2 WHERE id = ?3",
                rusqlite::params![auth::hash_senha(senha)?, agora, uid],
            )?;
            let revogadas = tx.execute(
                "UPDATE sessao SET revogada_em = ?1 WHERE usuario_id = ?2 AND revogada_em IS NULL",
                rusqlite::params![agora, uid],
            )?;
            auditoria::registrar(
                tx,
                Registro {
                    acao: "senha_redefinida",
                    entidade: "usuario",
                    entidade_id: &uid,
                    usuario_id: Some(&uid),
                    depois: Some(
                        json!({ "via": "link", "convite_id": l.id, "sessoes_revogadas": revogadas }),
                    ),
                    origem: "ui",
                    ..Default::default()
                },
            )?;
            uid
        }
    };
    marcar_usado(tx, &l, &usuario_id)?;
    auth::abrir_sessao(tx, &usuario_id, dispositivo, duracao)
}

// ---------- usuários ----------

/// Linha da tela Ajustes › Usuários.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct UsuarioResumo {
    pub id: String,
    pub login: String,
    pub nome: String,
    pub papel: Papel,
    pub ativo: bool,
    /// Tem a permissão "Conceder ajuste" (D46). A Direção sempre tem.
    pub conceder_ajuste: bool,
    pub criado_em: String,
    /// Último uso registrado de qualquer sessão (atualizado no máximo uma vez por hora).
    pub ultimo_acesso_em: Option<String>,
    /// Sessões não revogadas e não expiradas.
    pub sessoes_ativas: i64,
    /// SHA-256 da foto de perfil (em `/api/v1/usuarios/{id}/foto`); `null` = mostrar as iniciais.
    pub foto: Option<String>,
    /// Pessoa (cadastro de RH) vinculada a este usuário, se houver.
    pub pessoa: Option<PessoaDoUsuario>,
    /// Aviso para a Direção: a pessoa vinculada não tem vínculo ativo hoje (desligada), mas o
    /// usuário segue ativo. Desligar a pessoa não desativa o usuário sozinho.
    pub pessoa_desligada: bool,
}

/// Pessoa vinculada a um usuário.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct PessoaDoUsuario {
    pub id: String,
    pub nome: String,
}

/// Usuário vinculado a uma pessoa (no perfil da pessoa).
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct UsuarioDaPessoa {
    pub id: String,
    pub login: String,
    pub nome: String,
    pub ativo: bool,
    /// SHA-256 da foto do usuário (em `/api/v1/usuarios/{id}/foto`). A pessoa ainda não tem
    /// foto própria: a do usuário pode ser mostrada como a dela.
    pub foto: Option<String>,
}

/// Vínculo ativo hoje (`?1` é o instante atual): sem encerramento, ou encerramento a partir de hoje.
const SQL_PESSOA_DESLIGADA: &str = "u.pessoa_id IS NOT NULL AND NOT EXISTS (
            SELECT 1 FROM vinculo v WHERE v.pessoa_id = u.pessoa_id AND v.encerramento_desconhecido = 0
               AND (v.encerramento IS NULL OR v.encerramento >= substr(?1, 1, 10)))";

static SQL_USUARIO_RESUMO: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    format!(
        "SELECT u.id, u.login, u.nome, u.papel, u.ativo, u.criado_em,
        (SELECT max(s.ultimo_uso_em) FROM sessao s WHERE s.usuario_id = u.id),
        (SELECT count(*) FROM sessao s
          WHERE s.usuario_id = u.id AND s.revogada_em IS NULL AND s.expira_em > ?1),
        u.foto_sha256, u.pessoa_id, (SELECT p.nome FROM pessoa p WHERE p.id = u.pessoa_id),
        {SQL_PESSOA_DESLIGADA},
        u.concede_ajuste
   FROM usuario u"
    )
});

fn ler_resumo(r: &rusqlite::Row<'_>) -> rusqlite::Result<UsuarioResumo> {
    let papel: String = r.get(3)?;
    let papel = papel.parse::<Papel>().map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(e))
    })?;
    Ok(UsuarioResumo {
        id: r.get(0)?,
        login: r.get(1)?,
        nome: r.get(2)?,
        papel,
        ativo: r.get(4)?,
        conceder_ajuste: papel == Papel::Direcao || (papel.edita_dados() && r.get(12)?),
        criado_em: r.get(5)?,
        ultimo_acesso_em: r.get(6)?,
        sessoes_ativas: r.get(7)?,
        foto: r.get(8)?,
        pessoa: match (r.get::<_, Option<String>>(9)?, r.get::<_, Option<String>>(10)?) {
            (Some(id), Some(nome)) => Some(PessoaDoUsuario { id, nome }),
            _ => None,
        },
        pessoa_desligada: r.get(11)?,
    })
}

/// Pessoa vinculada ao usuário.
pub fn pessoa_do_usuario(conn: &Connection, usuario_id: &str) -> Result<Option<PessoaDoUsuario>, Erro> {
    Ok(conn
        .query_row(
            "SELECT p.id, p.nome FROM usuario u JOIN pessoa p ON p.id = u.pessoa_id WHERE u.id = ?1",
            [usuario_id],
            |r| Ok(PessoaDoUsuario { id: r.get(0)?, nome: r.get(1)? }),
        )
        .optional()?)
}

/// Usuário vinculado à pessoa.
pub fn usuario_da_pessoa(conn: &Connection, pessoa_id: &str) -> Result<Option<UsuarioDaPessoa>, Erro> {
    Ok(conn
        .query_row(
            "SELECT id, login, nome, ativo, foto_sha256 FROM usuario WHERE pessoa_id = ?1",
            [pessoa_id],
            |r| {
                Ok(UsuarioDaPessoa {
                    id: r.get(0)?,
                    login: r.get(1)?,
                    nome: r.get(2)?,
                    ativo: r.get(3)?,
                    foto: r.get(4)?,
                })
            },
        )
        .optional()?)
}

/// Vincula (ou desvincula, com `None`) a pessoa ao usuário. Só a Direção; auditado; reversível.
/// Uma pessoa tem no máximo um usuário (409 `pessoa_com_usuario`).
pub fn vincular_pessoa(
    tx: &Transaction<'_>,
    autor_id: &str,
    usuario_id: &str,
    pessoa_id: Option<&str>,
) -> Result<UsuarioResumo, Erro> {
    let atual = usuario_resumo(tx, usuario_id)?;
    let antes = atual.pessoa.as_ref().map(|p| p.id.clone());
    if antes.as_deref() == pessoa_id {
        return Ok(atual);
    }
    if let Some(p) = pessoa_id {
        let existe: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM pessoa WHERE id = ?1 AND mesclada_em IS NULL)",
            [p],
            |r| r.get(0),
        )?;
        if !existe {
            return Err(Erro::Invalido("pessoa inexistente".into()));
        }
        let outro: Option<String> = tx
            .query_row("SELECT login FROM usuario WHERE pessoa_id = ?1 AND id <> ?2", [p, usuario_id], |r| {
                r.get(0)
            })
            .optional()?;
        if let Some(login) = outro {
            return Err(Erro::ConflitoCodigo {
                codigo: "pessoa_com_usuario",
                mensagem: format!("esta pessoa já está vinculada ao usuário {login}; desvincule-o antes"),
            });
        }
    }
    tx.execute(
        "UPDATE usuario SET pessoa_id = ?1, atualizado_em = ?2 WHERE id = ?3",
        rusqlite::params![pessoa_id, relogio::agora(), usuario_id],
    )?;
    auditoria::registrar(
        tx,
        Registro {
            acao: "mudanca",
            entidade: "usuario",
            entidade_id: usuario_id,
            usuario_id: Some(autor_id),
            antes: Some(json!({ "pessoa_id": antes })),
            depois: Some(json!({ "pessoa_id": pessoa_id })),
            origem: "ui",
            ..Default::default()
        },
    )?;
    usuario_resumo(tx, usuario_id)
}

pub fn listar_usuarios(conn: &Connection) -> Result<Vec<UsuarioResumo>, Erro> {
    let sql = format!("{} ORDER BY u.ativo DESC, u.nome COLLATE NOCASE, u.login", *SQL_USUARIO_RESUMO);
    let mut stmt = conn.prepare(&sql)?;
    let linhas = stmt.query_map([relogio::agora()], ler_resumo)?;
    Ok(linhas.collect::<Result<_, _>>()?)
}

fn usuario_resumo(conn: &Connection, id: &str) -> Result<UsuarioResumo, Erro> {
    let sql = format!("{} WHERE u.id = ?2", *SQL_USUARIO_RESUMO);
    conn.query_row(&sql, [relogio::agora(), id.to_string()], ler_resumo)
        .optional()?
        .ok_or(Erro::NaoEncontrado)
}

/// Mudança pedida pela Direção; campo ausente = sem mudança.
#[derive(Debug, Default)]
pub struct AlteracaoUsuario {
    pub nome: Option<String>,
    pub papel: Option<Papel>,
    pub ativo: Option<bool>,
    pub conceder_ajuste: Option<bool>,
}

/// Altera nome, papel ou situação. A última Direção ativa não pode ser rebaixada nem desativada.
/// Desativar revoga as sessões do usuário e os links pendentes dele (redefinições para ele e
/// convites que ele criou).
pub fn alterar_usuario(
    tx: &Transaction<'_>,
    autor_id: &str,
    id: &str,
    alt: AlteracaoUsuario,
) -> Result<UsuarioResumo, Erro> {
    let atual = usuario_resumo(tx, id)?;
    let nome = match &alt.nome {
        Some(n) => auth::validar_nome(n)?,
        None => atual.nome.clone(),
    };
    let papel = alt.papel.unwrap_or(atual.papel);
    let ativo = alt.ativo.unwrap_or(atual.ativo);
    if alt.conceder_ajuste == Some(true) && !papel.edita_dados() {
        return Err(Erro::InvalidoCodigo {
            codigo: "permissao_sem_papel",
            mensagem: "a Consulta não pode receber \"Conceder ajuste\"".into(),
        });
    }
    // A Direção sempre tem; quem vira Consulta perde.
    let concede = papel == Papel::Direcao
        || (papel.edita_dados()
            && alt.conceder_ajuste.unwrap_or(atual.papel != Papel::Direcao && atual.conceder_ajuste));

    let mut antes = serde_json::Map::new();
    let mut depois = serde_json::Map::new();
    if nome != atual.nome {
        antes.insert("nome".into(), json!(atual.nome));
        depois.insert("nome".into(), json!(nome));
    }
    if papel != atual.papel {
        antes.insert("papel".into(), json!(atual.papel));
        depois.insert("papel".into(), json!(papel));
    }
    if ativo != atual.ativo {
        antes.insert("ativo".into(), json!(atual.ativo));
        depois.insert("ativo".into(), json!(ativo));
    }
    if concede != atual.conceder_ajuste {
        antes.insert("conceder_ajuste".into(), json!(atual.conceder_ajuste));
        depois.insert("conceder_ajuste".into(), json!(concede));
    }
    if depois.is_empty() {
        return Ok(atual);
    }

    let era_direcao_ativa = atual.papel == Papel::Direcao && atual.ativo;
    let segue_direcao_ativa = papel == Papel::Direcao && ativo;
    if era_direcao_ativa && !segue_direcao_ativa {
        let outras: i64 = tx.query_row(
            "SELECT count(*) FROM usuario WHERE papel = 'direcao' AND ativo = 1 AND id <> ?1",
            [id],
            |r| r.get(0),
        )?;
        if outras == 0 {
            return Err(Erro::ConflitoCodigo {
                codigo: "ultima_direcao",
                mensagem: "esta é a última pessoa com papel Direção ativa; dê o papel Direção a outra \
                           pessoa antes de rebaixar ou desativar esta"
                    .into(),
            });
        }
    }

    let agora = relogio::agora();
    tx.execute(
        "UPDATE usuario SET nome = ?1, papel = ?2, ativo = ?3, atualizado_em = ?4, concede_ajuste = ?6
          WHERE id = ?5",
        rusqlite::params![nome, papel.como_str(), ativo, agora, id, concede && papel != Papel::Direcao],
    )?;
    if atual.ativo && !ativo {
        let sessoes = tx.execute(
            "UPDATE sessao SET revogada_em = ?1 WHERE usuario_id = ?2 AND revogada_em IS NULL",
            rusqlite::params![agora, id],
        )?;
        let links = revogar_links(
            tx,
            "usuario_id = ?1 OR criado_por = ?1",
            id,
            Some(autor_id),
            "usuário desativado",
            "ui",
        )?;
        depois.insert("sessoes_revogadas".into(), json!(sessoes));
        depois.insert("links_revogados".into(), json!(links));
    }
    auditoria::registrar(
        tx,
        Registro {
            acao: "mudanca",
            entidade: "usuario",
            entidade_id: id,
            usuario_id: Some(autor_id),
            antes: Some(antes.into()),
            depois: Some(depois.into()),
            origem: "ui",
            ..Default::default()
        },
    )?;
    usuario_resumo(tx, id)
}

pub fn usuario_por_login(conn: &Connection, login: &str) -> Result<String, Erro> {
    conn.query_row("SELECT id FROM usuario WHERE login = ?1", [auth::normalizar_login(login)], |r| r.get(0))
        .optional()?
        .ok_or(Erro::NaoEncontrado)
}

// ---------- aparelhos (sessões) ----------

/// Um aparelho com sessão aberta.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct Aparelho {
    pub id: String,
    pub dispositivo: String,
    pub criada_em: String,
    pub ultimo_uso_em: String,
    /// `true` para a sessão desta própria requisição.
    pub atual: bool,
}

/// Sessões não revogadas e não expiradas do usuário, da mais recente para a mais antiga.
pub fn listar_aparelhos(
    conn: &Connection,
    usuario_id: &str,
    sessao_atual: &str,
) -> Result<Vec<Aparelho>, Erro> {
    let existe: Option<i64> =
        conn.query_row("SELECT 1 FROM usuario WHERE id = ?1", [usuario_id], |r| r.get(0)).optional()?;
    if existe.is_none() {
        return Err(Erro::NaoEncontrado);
    }
    let mut stmt = conn.prepare(
        "SELECT id, dispositivo, criada_em, ultimo_uso_em FROM sessao
          WHERE usuario_id = ?1 AND revogada_em IS NULL AND expira_em > ?2
          ORDER BY ultimo_uso_em DESC, id DESC",
    )?;
    let linhas = stmt.query_map([usuario_id, relogio::agora().as_str()], |r| {
        let id: String = r.get(0)?;
        Ok(Aparelho {
            atual: id == sessao_atual,
            id,
            dispositivo: r.get(1)?,
            criada_em: r.get(2)?,
            ultimo_uso_em: r.get(3)?,
        })
    })?;
    Ok(linhas.collect::<Result<_, _>>()?)
}

/// Encerra uma sessão do usuário. 404 se a sessão não for dele; encerrar de novo não muda nada.
pub fn encerrar_aparelho(
    tx: &Transaction<'_>,
    autor_id: &str,
    usuario_id: &str,
    sessao_id: &str,
) -> Result<(), Erro> {
    let existe: Option<i64> = tx
        .query_row("SELECT 1 FROM sessao WHERE id = ?1 AND usuario_id = ?2", [sessao_id, usuario_id], |r| {
            r.get(0)
        })
        .optional()?;
    if existe.is_none() {
        return Err(Erro::NaoEncontrado);
    }
    let n = tx.execute(
        "UPDATE sessao SET revogada_em = ?1 WHERE id = ?2 AND revogada_em IS NULL",
        [relogio::agora().as_str(), sessao_id],
    )?;
    if n > 0 {
        auditoria::registrar(
            tx,
            Registro {
                acao: "sessao_revogada",
                entidade: "sessao",
                entidade_id: sessao_id,
                usuario_id: Some(autor_id),
                depois: Some(json!({ "usuario_id": usuario_id })),
                origem: "ui",
                ..Default::default()
            },
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn link_usa_a_origem_sem_barra_final() {
        assert_eq!(montar_link("https://exemplo.test/", "abc"), "https://exemplo.test/convite/abc");
        assert_eq!(montar_link("http://127.0.0.1:8480", "abc"), "http://127.0.0.1:8480/convite/abc");
    }

    #[test]
    fn validades_sao_as_da_especificacao() {
        assert_eq!(VALIDADE_CONVITE_CADASTRO.as_secs(), 7 * 24 * 3600);
        assert_eq!(VALIDADE_REDEFINICAO.as_secs(), 24 * 3600);
    }
}
