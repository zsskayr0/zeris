//! Rotas HTTP, extrator de sessão e camadas de segurança.

use std::sync::Arc;
use std::time::Duration;

use axum::extract::{FromRequestParts, Request, State};
use axum::http::header::{self, HeaderMap, HeaderValue};
use axum::http::request::Parts;
use axum::http::{Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;

use crate::auth::{self, Limitador, UsuarioSessao};
use crate::blobs::ArmazemBlobs;
use crate::config::Config;
use crate::db::Banco;
use crate::erro::Erro;

pub const COOKIE_SESSAO: &str = "zeris_sessao";

#[derive(Clone)]
pub struct Estado {
    pub banco: Banco,
    pub blobs: ArmazemBlobs,
    pub config: Arc<Config>,
    pub limitador: Arc<Limitador>,
}

impl Estado {
    pub fn novo(banco: Banco, blobs: ArmazemBlobs, config: Config) -> Self {
        Self {
            banco,
            blobs,
            config: Arc::new(config),
            limitador: Arc::new(Limitador::novo(5, Duration::from_secs(15 * 60))),
        }
    }
}

pub fn rotas(estado: Estado) -> Router {
    Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/health/ready", get(pronto))
        .route("/api/sessao", post(entrar).delete(sair))
        .route("/api/eu", get(eu))
        .layer(middleware::from_fn_with_state(estado.clone(), conferir_origem))
        .layer(middleware::from_fn(cabecalhos_seguranca))
        .with_state(estado)
}

// ---------- camadas ----------

/// Recusa requisições que alteram dados vindas de outra origem (defesa contra CSRF,
/// em conjunto com o cookie `SameSite=Lax`).
async fn conferir_origem(State(estado): State<Estado>, req: Request, next: Next) -> Response {
    let seguro = matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS);
    if !seguro {
        let origem = req.headers().get(header::ORIGIN).and_then(|v| v.to_str().ok());
        let aceita = origem.is_some_and(|o| estado.config.origens.iter().any(|p| p == o));
        if !aceita {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "erro": "origem_recusada", "mensagem": "Origem da requisição não permitida." })),
            )
                .into_response();
        }
    }
    next.run(req).await
}

async fn cabecalhos_seguranca(req: Request, next: Next) -> Response {
    let mut resp = next.run(req).await;
    let h = resp.headers_mut();
    h.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    h.insert("x-frame-options", HeaderValue::from_static("DENY"));
    h.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    h.entry(header::CACHE_CONTROL).or_insert(HeaderValue::from_static("no-store"));
    resp
}

// ---------- sessão ----------

fn token_do_cookie(headers: &HeaderMap) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|par| par.trim().split_once('='))
        .find(|(nome, _)| *nome == COOKIE_SESSAO)
        .map(|(_, valor)| valor.to_string())
        .filter(|v| !v.is_empty())
}

fn cookie_sessao(config: &Config, token: &str, max_age: u64) -> HeaderValue {
    let seguro = if config.cookie_seguro { "; Secure" } else { "" };
    HeaderValue::from_str(&format!(
        "{COOKIE_SESSAO}={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}{seguro}"
    ))
    .expect("cookie é ASCII")
}

/// Usuário autenticado pela sessão do cookie.
pub struct Autenticado(pub UsuarioSessao);

impl FromRequestParts<Estado> for Autenticado {
    type Rejection = Erro;

    async fn from_request_parts(parts: &mut Parts, estado: &Estado) -> Result<Self, Self::Rejection> {
        let token = token_do_cookie(&parts.headers).ok_or(Erro::NaoAutenticado)?;
        let sessao = estado
            .banco
            .ler(move |c| auth::buscar_sessao(c, &token))
            .await?
            .ok_or(Erro::NaoAutenticado)?;
        if auth::precisa_renovar(&sessao) {
            let id = sessao.sessao_id.clone();
            let duracao = estado.config.duracao_sessao;
            estado.banco.escrever(move |tx| auth::renovar_sessao(tx, &id, duracao)).await?;
        }
        Ok(Autenticado(sessao))
    }
}

// ---------- handlers ----------

async fn pronto(State(estado): State<Estado>) -> Response {
    let banco = estado
        .banco
        .ler(|c| Ok(c.query_row("SELECT 1", [], |r| r.get::<_, i64>(0))?))
        .await
        .is_ok();
    let disco = estado.blobs.existe_raiz();
    let status = if banco && disco { StatusCode::OK } else { StatusCode::SERVICE_UNAVAILABLE };
    (status, Json(json!({ "banco": banco, "disco": disco }))).into_response()
}

#[derive(Deserialize)]
struct PedidoEntrar {
    login: String,
    senha: String,
    #[serde(default)]
    dispositivo: String,
}

async fn entrar(State(estado): State<Estado>, Json(p): Json<PedidoEntrar>) -> Result<Response, Erro> {
    if estado.limitador.bloqueado(&p.login) {
        return Err(Erro::MuitasTentativas);
    }
    let duracao = estado.config.duracao_sessao;
    let login = p.login.clone();
    let resultado = estado
        .banco
        .escrever(move |tx| auth::entrar(tx, &p.login, &p.senha, &p.dispositivo, duracao))
        .await?;
    let Some(sessao) = resultado else {
        estado.limitador.registrar_falha(&login);
        return Err(Erro::NaoAutenticado);
    };
    estado.limitador.limpar(&login);
    let cookie = cookie_sessao(&estado.config, &sessao.token, duracao.as_secs());
    Ok(([(header::SET_COOKIE, cookie)], Json(sessao.usuario)).into_response())
}

async fn sair(State(estado): State<Estado>, Autenticado(sessao): Autenticado) -> Result<Response, Erro> {
    estado.banco.escrever(move |tx| auth::sair(tx, &sessao)).await?;
    let cookie = cookie_sessao(&estado.config, "", 0);
    Ok(([(header::SET_COOKIE, cookie)], StatusCode::NO_CONTENT).into_response())
}

async fn eu(Autenticado(sessao): Autenticado) -> Json<UsuarioSessao> {
    Json(sessao)
}
