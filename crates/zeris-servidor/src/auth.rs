//! Senhas (Argon2id), usuários e sessões por dispositivo (ADR 0013).

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use argon2::Argon2;
use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::{PasswordHasher, PasswordVerifier};
use base64::Engine;
use rusqlite::{Connection, OptionalExtension, Transaction};
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use zeris_dominio::Papel;

use crate::auditoria::{self, Registro};
use crate::erro::Erro;
use crate::foto;
use crate::preferencias::{self, Preferencias};
use crate::relogio;

/// [HIPÓTESE] política mínima; revisar com o usuário.
pub const SENHA_MIN_CARACTERES: usize = 10;

pub fn hash_senha(senha: &str) -> Result<String, Erro> {
    Argon2::default()
        .hash_password(senha.as_bytes())
        .map(|h| h.to_string())
        .map_err(|e| Erro::interno(format!("falha ao gerar hash de senha: {e}")))
}

pub fn verificar_senha(hash: &str, senha: &str) -> bool {
    PasswordHash::new(hash).is_ok_and(|h| Argon2::default().verify_password(senha.as_bytes(), &h).is_ok())
}

pub fn validar_nova_senha(senha: &str) -> Result<(), Erro> {
    if senha.chars().count() < SENHA_MIN_CARACTERES {
        return Err(Erro::Invalido(format!(
            "a senha precisa ter pelo menos {SENHA_MIN_CARACTERES} caracteres"
        )));
    }
    Ok(())
}

/// `trim` + minúsculas: a forma gravada e comparada (a coluna também é `COLLATE NOCASE`).
pub fn normalizar_login(login: &str) -> String {
    login.trim().to_lowercase()
}

/// 3 a 32 caracteres `[a-z0-9._-]`, começando por letra. Recebe o login já normalizado.
pub fn validar_login(login: &str) -> Result<(), Erro> {
    let tamanho_ok = (3..=32).contains(&login.chars().count());
    let comeca_com_letra = login.chars().next().is_some_and(|c| c.is_ascii_lowercase());
    let caracteres_ok =
        login.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-'));
    if tamanho_ok && comeca_com_letra && caracteres_ok {
        Ok(())
    } else {
        Err(Erro::Invalido(
            "o usuário precisa ter de 3 a 32 caracteres, começar com letra e usar só letras minúsculas, \
             números, ponto, hífen ou sublinhado"
                .into(),
        ))
    }
}

/// Nome de pessoa: obrigatório, até 120 caracteres. Devolve o nome sem espaços nas pontas.
pub fn validar_nome(nome: &str) -> Result<String, Erro> {
    let nome = nome.trim();
    if nome.is_empty() {
        return Err(Erro::Invalido("o nome é obrigatório".into()));
    }
    if nome.chars().count() > 120 {
        return Err(Erro::Invalido("o nome pode ter no máximo 120 caracteres".into()));
    }
    Ok(nome.to_string())
}

pub fn hash_token(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

pub fn novo_token() -> String {
    let bytes: [u8; 32] = rand::random();
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// O que o usuário pode fazer na interface. A interface decide o que mostrar por aqui, sem
/// olhar o papel; o servidor continua conferindo cada rota.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
pub struct Capacidades {
    /// Usuários, convites, parâmetros e estado do sistema (Direção).
    pub administrar_plataforma: bool,
    /// Criar e alterar dados de funcionários (Direção e Administrativo).
    pub editar_dados: bool,
    /// Dar, mudar e revogar concessões e ajustes (D46). A Direção sempre; o Administrativo, se
    /// a Direção der.
    pub conceder_ajuste: bool,
}

impl Capacidades {
    pub fn do_papel(papel: Papel) -> Self {
        Self {
            administrar_plataforma: papel.administra_plataforma(),
            editar_dados: papel.edita_dados(),
            conceder_ajuste: papel.administra_plataforma(),
        }
    }

    /// A do papel, mais o que foi dado ao usuário.
    pub fn do_usuario(papel: Papel, concede_ajuste: bool) -> Self {
        let mut c = Self::do_papel(papel);
        c.conceder_ajuste |= concede_ajuste && papel.edita_dados();
        c
    }
}

/// Usuário dono da sessão atual.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct UsuarioSessao {
    pub id: String,
    pub login: String,
    pub nome: String,
    pub papel: Papel,
    /// Enquanto for `true`, a API só aceita trocar a senha e sair.
    pub trocar_senha: bool,
    pub capacidades: Capacidades,
    /// Preferências de interface do perfil, para a primeira pintura não precisar de outra chamada.
    pub preferencias: Preferencias,
    /// SHA-256 da foto de perfil (em `/api/v1/usuarios/{id}/foto`); `null` = mostrar as iniciais.
    pub foto: Option<String>,
    /// Pessoa (cadastro de RH) vinculada a este usuário pela Direção, se houver.
    pub pessoa: Option<crate::contas::PessoaDoUsuario>,
    #[serde(skip)]
    #[schema(ignore)]
    pub sessao_id: String,
    #[serde(skip)]
    #[schema(ignore)]
    pub ultimo_uso_em: String,
}

impl UsuarioSessao {
    #[allow(clippy::too_many_arguments)]
    fn montar(
        conn: &Connection,
        id: String,
        login: String,
        nome: String,
        papel: &str,
        trocar_senha: bool,
        sessao_id: String,
        ultimo_uso_em: String,
    ) -> Result<Self, Erro> {
        let papel: Papel = papel.parse().map_err(|_| Erro::interno("papel inválido no banco"))?;
        let preferencias = preferencias::ler(conn, &id)?;
        let foto = foto::hash_atual(conn, &id)?;
        let concede: bool =
            conn.query_row("SELECT concede_ajuste FROM usuario WHERE id = ?1", [&id], |r| r.get(0))?;
        let pessoa = crate::contas::pessoa_do_usuario(conn, &id)?;
        Ok(Self {
            id,
            login,
            nome,
            papel,
            trocar_senha,
            capacidades: Capacidades::do_usuario(papel, concede),
            preferencias,
            foto,
            pessoa,
            sessao_id,
            ultimo_uso_em,
        })
    }
}

pub struct SessaoNova {
    pub token: String,
    pub sessao_id: String,
    pub usuario: UsuarioSessao,
}

// ---------- usuários ----------

/// Quem aparece como autor na auditoria de uma criação de usuário.
#[derive(Debug, Clone, Copy)]
pub enum Autor<'a> {
    /// Terminal ou sistema, sem usuário.
    Nenhum,
    Usuario(&'a str),
    /// O próprio usuário criado (configuração inicial, registro por convite).
    OProprio,
}

/// Dados de um usuário novo. O login é normalizado e validado aqui.
pub struct NovoUsuario<'a> {
    pub login: &'a str,
    pub nome: &'a str,
    pub papel: Papel,
    pub senha: &'a str,
    /// `true` exige a troca no primeiro acesso (contas criadas pelo terminal).
    pub trocar_senha: bool,
}

pub fn criar_usuario(
    tx: &Transaction<'_>,
    novo: NovoUsuario<'_>,
    autor: Autor<'_>,
    origem: &str,
    contexto: Option<serde_json::Value>,
) -> Result<String, Erro> {
    let login = normalizar_login(novo.login);
    validar_login(&login)?;
    let nome = validar_nome(novo.nome)?;
    validar_nova_senha(novo.senha)?;
    let existe: Option<String> =
        tx.query_row("SELECT id FROM usuario WHERE login = ?1", [&login], |r| r.get(0)).optional()?;
    if existe.is_some() {
        return Err(Erro::ConflitoCodigo {
            codigo: "login_em_uso",
            mensagem: format!("o usuário {login:?} já está em uso; escolha outro"),
        });
    }
    let id = relogio::novo_id();
    let agora = relogio::agora();
    tx.execute(
        "INSERT INTO usuario (id, login, nome, senha_hash, papel, ativo, trocar_senha, criado_em, atualizado_em)
         VALUES (?1, ?2, ?3, ?4, ?5, 1, ?6, ?7, ?7)",
        rusqlite::params![
            id,
            login,
            nome,
            hash_senha(novo.senha)?,
            novo.papel.como_str(),
            novo.trocar_senha,
            agora
        ],
    )?;
    let autor_id = match autor {
        Autor::Nenhum => None,
        Autor::Usuario(a) => Some(a),
        Autor::OProprio => Some(id.as_str()),
    };
    let mut depois =
        json!({ "login": login, "nome": nome, "papel": novo.papel, "trocar_senha": novo.trocar_senha });
    if let (Some(serde_json::Value::Object(extra)), Some(d)) = (contexto, depois.as_object_mut()) {
        d.extend(extra);
    }
    auditoria::registrar(
        tx,
        Registro {
            acao: "criacao",
            entidade: "usuario",
            entidade_id: &id,
            usuario_id: autor_id,
            depois: Some(depois),
            origem,
            ..Default::default()
        },
    )?;
    Ok(id)
}

/// Define senha nova, exige troca no próximo acesso e revoga todas as sessões do usuário.
pub fn redefinir_senha(
    tx: &Transaction<'_>,
    login: &str,
    senha: &str,
    autor_id: Option<&str>,
    origem: &str,
) -> Result<(), Erro> {
    validar_nova_senha(senha)?;
    let id: String = tx
        .query_row("SELECT id FROM usuario WHERE login = ?1", [normalizar_login(login)], |r| r.get(0))
        .optional()?
        .ok_or(Erro::NaoEncontrado)?;
    let agora = relogio::agora();
    tx.execute(
        "UPDATE usuario SET senha_hash = ?1, trocar_senha = 1, atualizado_em = ?2 WHERE id = ?3",
        rusqlite::params![hash_senha(senha)?, agora, id],
    )?;
    tx.execute(
        "UPDATE sessao SET revogada_em = ?1 WHERE usuario_id = ?2 AND revogada_em IS NULL",
        rusqlite::params![agora, id],
    )?;
    auditoria::registrar(
        tx,
        Registro {
            acao: "senha_redefinida",
            entidade: "usuario",
            entidade_id: &id,
            usuario_id: autor_id,
            origem,
            ..Default::default()
        },
    )?;
    Ok(())
}

/// Resultado de [`trocar_senha`].
#[derive(Debug, PartialEq, Eq)]
pub enum TrocaSenha {
    Feita,
    /// A senha atual não confere; nada foi alterado.
    SenhaAtualErrada,
}

/// Troca a senha pelo próprio usuário: confere a atual, grava a nova, encerra a exigência de
/// troca e revoga as **outras** sessões (a atual continua valendo).
pub fn trocar_senha(
    tx: &Transaction<'_>,
    sessao: &UsuarioSessao,
    atual: &str,
    nova: &str,
) -> Result<TrocaSenha, Erro> {
    let hash: String = tx
        .query_row("SELECT senha_hash FROM usuario WHERE id = ?1", [&sessao.id], |r| r.get(0))
        .optional()?
        .ok_or(Erro::NaoAutenticado)?;
    if !verificar_senha(&hash, atual) {
        return Ok(TrocaSenha::SenhaAtualErrada);
    }
    validar_nova_senha(nova)?;
    if nova == atual {
        return Err(Erro::Invalido("a senha nova precisa ser diferente da atual".into()));
    }
    let agora = relogio::agora();
    tx.execute(
        "UPDATE usuario SET senha_hash = ?1, trocar_senha = 0, atualizado_em = ?2 WHERE id = ?3",
        rusqlite::params![hash_senha(nova)?, agora, sessao.id],
    )?;
    tx.execute(
        "UPDATE sessao SET revogada_em = ?1 WHERE usuario_id = ?2 AND id <> ?3 AND revogada_em IS NULL",
        rusqlite::params![agora, sessao.id, sessao.sessao_id],
    )?;
    auditoria::registrar(
        tx,
        Registro {
            acao: "mudanca",
            entidade: "usuario",
            entidade_id: &sessao.id,
            usuario_id: Some(&sessao.id),
            depois: Some(json!({ "senha": "trocada pelo próprio usuário", "trocar_senha": false })),
            origem: "ui",
            ..Default::default()
        },
    )?;
    Ok(TrocaSenha::Feita)
}

// ---------- sessões ----------

/// Confere login e senha e abre uma sessão. `Ok(None)` = recusado, com a mesma resposta para
/// login inexistente, senha errada e usuário inativo. A recusa fica na auditoria (por isso não é
/// `Err`: um erro desfaria a transação e apagaria o registro).
pub fn entrar(
    tx: &Transaction<'_>,
    login: &str,
    senha: &str,
    dispositivo: &str,
    duracao: Duration,
) -> Result<Option<SessaoNova>, Erro> {
    let linha: Option<(String, String, bool)> = tx
        .query_row(
            "SELECT id, senha_hash, ativo FROM usuario WHERE login = ?1",
            [normalizar_login(login)],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;

    let Some((id, senha_hash, ativo)) = linha else {
        // Gasta o mesmo tempo de uma verificação real para não revelar quais logins existem.
        let _ = verificar_senha(&HASH_FICTICIO, senha);
        return Ok(None);
    };
    if !verificar_senha(&senha_hash, senha) || !ativo {
        auditoria::registrar(
            tx,
            Registro {
                acao: "login_recusado",
                entidade: "usuario",
                entidade_id: &id,
                origem: "ui",
                ..Default::default()
            },
        )?;
        return Ok(None);
    }

    abrir_sessao(tx, &id, dispositivo, duracao).map(Some)
}

/// Abre uma sessão para o usuário (já autenticado por senha ou por link) e audita o `login`.
pub fn abrir_sessao(
    tx: &Transaction<'_>,
    usuario_id: &str,
    dispositivo: &str,
    duracao: Duration,
) -> Result<SessaoNova, Erro> {
    let (login, nome, papel, trocar_senha): (String, String, String, bool) = tx.query_row(
        "SELECT login, nome, papel, trocar_senha FROM usuario WHERE id = ?1",
        [usuario_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    let token = novo_token();
    let sessao_id = relogio::novo_id();
    let agora_t = OffsetDateTime::now_utc();
    let agora = relogio::formatar(agora_t);
    let expira = relogio::formatar(agora_t + duracao);
    let dispositivo = dispositivo.trim();
    let dispositivo = if dispositivo.is_empty() { "sem nome" } else { dispositivo };
    tx.execute(
        "INSERT INTO sessao (id, token_hash, usuario_id, dispositivo, criada_em, ultimo_uso_em, expira_em)
         VALUES (?1, ?2, ?3, ?4, ?5, ?5, ?6)",
        rusqlite::params![sessao_id, hash_token(&token), usuario_id, dispositivo, agora, expira],
    )?;
    auditoria::registrar(
        tx,
        Registro {
            acao: "login",
            entidade: "sessao",
            entidade_id: &sessao_id,
            usuario_id: Some(usuario_id),
            depois: Some(json!({ "dispositivo": dispositivo })),
            origem: "ui",
            ..Default::default()
        },
    )?;
    Ok(SessaoNova {
        token,
        sessao_id: sessao_id.clone(),
        usuario: UsuarioSessao::montar(
            tx,
            usuario_id.to_string(),
            login,
            nome,
            &papel,
            trocar_senha,
            sessao_id,
            agora,
        )?,
    })
}

/// Hash Argon2id de uma senha aleatória descartada; usado só para igualar o tempo de resposta.
static HASH_FICTICIO: LazyLock<String> = LazyLock::new(|| {
    let aleatoria = hex::encode(rand::random::<[u8; 16]>());
    hash_senha(&aleatoria).expect("hash da senha fictícia")
});

pub fn buscar_sessao(conn: &Connection, token: &str) -> Result<Option<UsuarioSessao>, Erro> {
    let agora = relogio::agora();
    let linha = conn
        .query_row(
            "SELECT u.id, u.login, u.nome, u.papel, u.trocar_senha, s.id, s.ultimo_uso_em
               FROM sessao s JOIN usuario u ON u.id = s.usuario_id
              WHERE s.token_hash = ?1 AND s.revogada_em IS NULL AND s.expira_em > ?2 AND u.ativo = 1",
            rusqlite::params![hash_token(token), agora],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, bool>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                ))
            },
        )
        .optional()?;
    let Some((id, login, nome, papel, trocar_senha, sessao_id, ultimo_uso_em)) = linha else {
        return Ok(None);
    };
    UsuarioSessao::montar(conn, id, login, nome, &papel, trocar_senha, sessao_id, ultimo_uso_em).map(Some)
}

/// Sessão deslizante: renova a expiração no uso, no máximo uma vez por hora.
pub fn precisa_renovar(sessao: &UsuarioSessao) -> bool {
    relogio::ler(&sessao.ultimo_uso_em)
        .is_none_or(|t| OffsetDateTime::now_utc() - t > time::Duration::hours(1))
}

pub fn renovar_sessao(tx: &Transaction<'_>, sessao_id: &str, duracao: Duration) -> Result<(), Erro> {
    let agora_t = OffsetDateTime::now_utc();
    tx.execute(
        "UPDATE sessao SET ultimo_uso_em = ?1, expira_em = ?2 WHERE id = ?3 AND revogada_em IS NULL",
        rusqlite::params![relogio::formatar(agora_t), relogio::formatar(agora_t + duracao), sessao_id],
    )?;
    Ok(())
}

pub fn sair(tx: &Transaction<'_>, sessao: &UsuarioSessao) -> Result<(), Erro> {
    tx.execute(
        "UPDATE sessao SET revogada_em = ?1 WHERE id = ?2 AND revogada_em IS NULL",
        rusqlite::params![relogio::agora(), sessao.sessao_id],
    )?;
    auditoria::registrar(
        tx,
        Registro {
            acao: "logout",
            entidade: "sessao",
            entidade_id: &sessao.sessao_id,
            usuario_id: Some(&sessao.id),
            origem: "ui",
            ..Default::default()
        },
    )?;
    Ok(())
}

// ---------- limitador de tentativas ----------

/// Bloqueia um login depois de `max_falhas` erros dentro da `janela`. Em memória:
/// reiniciar o processo zera a contagem (aceitável com acesso só pelo tailnet).
pub struct Limitador {
    max_falhas: u32,
    janela: Duration,
    falhas: Mutex<HashMap<String, (u32, Instant)>>,
}

impl Limitador {
    pub fn novo(max_falhas: u32, janela: Duration) -> Self {
        Self { max_falhas, janela, falhas: Mutex::new(HashMap::new()) }
    }

    fn chave(login: &str) -> String {
        login.trim().to_lowercase()
    }

    pub fn bloqueado(&self, login: &str) -> bool {
        let mut mapa = self.falhas.lock().expect("limitador");
        match mapa.get(&Self::chave(login)) {
            Some((n, desde)) if desde.elapsed() < self.janela => *n >= self.max_falhas,
            Some(_) => {
                mapa.remove(&Self::chave(login));
                false
            }
            None => false,
        }
    }

    pub fn registrar_falha(&self, login: &str) {
        let mut mapa = self.falhas.lock().expect("limitador");
        let entrada = mapa.entry(Self::chave(login)).or_insert((0, Instant::now()));
        if entrada.1.elapsed() >= self.janela {
            *entrada = (0, Instant::now());
        }
        entrada.0 += 1;
    }

    pub fn limpar(&self, login: &str) {
        self.falhas.lock().expect("limitador").remove(&Self::chave(login));
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn senha_confere_e_hash_e_argon2id() {
        let h = hash_senha("uma senha longa o bastante").unwrap();
        assert!(h.starts_with("$argon2id$"));
        assert!(verificar_senha(&h, "uma senha longa o bastante"));
        assert!(!verificar_senha(&h, "outra senha qualquer"));
        assert!(!verificar_senha("lixo", "x"));
    }

    #[test]
    fn hash_ficticio_e_valido() {
        assert!(PasswordHash::new(&HASH_FICTICIO).is_ok());
    }

    #[test]
    fn senha_curta_recusada() {
        assert!(validar_nova_senha("curta").is_err());
        assert!(validar_nova_senha("0123456789").is_ok());
    }

    #[test]
    fn limitador_bloqueia_depois_do_limite() {
        let l = Limitador::novo(3, Duration::from_secs(60));
        for _ in 0..3 {
            assert!(!l.bloqueado("Direcao"));
            l.registrar_falha("direcao ");
        }
        assert!(l.bloqueado("DIRECAO"));
        l.limpar("direcao");
        assert!(!l.bloqueado("direcao"));
    }

    #[test]
    fn tokens_sao_unicos_e_longos() {
        let a = novo_token();
        let b = novo_token();
        assert_ne!(a, b);
        assert_eq!(a.len(), 43);
    }
}
