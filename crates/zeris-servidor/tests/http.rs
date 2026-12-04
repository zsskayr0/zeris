//! Testes de ponta a ponta das rotas HTTP, com banco temporário e dados sintéticos.

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use zeris_dominio::Papel;
use zeris_servidor::auth;
use zeris_servidor::blobs::ArmazemBlobs;
use zeris_servidor::config::Config;
use zeris_servidor::db::Banco;
use zeris_servidor::http::{Estado, rotas};
use zeris_servidor::migracoes;

const ORIGEM: &str = "http://127.0.0.1:8480";
const SENHA: &str = "senha-sintetica-123";

struct Ambiente {
    _dir: tempfile::TempDir,
    estado: Estado,
}

fn ambiente() -> Ambiente {
    let dir = tempfile::tempdir().unwrap();
    let mut config = Config::para_dir(dir.path());
    config.cookie_seguro = false;
    let banco = Banco::abrir(&config.caminho_banco()).unwrap();
    banco.com_conexao_escrita(|c| migracoes::migrar(c, &config.dir_snapshots())).unwrap();
    banco
        .escrever_sync(|tx| {
            auth::criar_usuario(tx, "direcao", "Usuária Sintética", Papel::Direcao, SENHA, None, "teste")?;
            auth::criar_usuario(tx, "consulta", "Consulta Sintética", Papel::Consulta, SENHA, None, "teste")?;
            Ok(())
        })
        .unwrap();
    let blobs =
        ArmazemBlobs::abrir(&config.dir_blobs(), &config.dir_tmp(), config.limite_upload_bytes).unwrap();
    Ambiente { _dir: dir, estado: Estado::novo(banco, blobs, config) }
}

async fn chamar(estado: &Estado, req: Request<Body>) -> (StatusCode, axum::http::HeaderMap, Value) {
    let resp = rotas(estado.clone()).oneshot(req).await.unwrap();
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let corpo = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, headers, corpo)
}

fn pedido_login(login: &str, senha: &str) -> Request<Body> {
    Request::post("/api/v1/sessao")
        .header(header::ORIGIN, ORIGEM)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(json!({ "login": login, "senha": senha, "dispositivo": "teste" }).to_string()))
        .unwrap()
}

fn cookie_de(headers: &axum::http::HeaderMap) -> String {
    let set = headers.get(header::SET_COOKIE).unwrap().to_str().unwrap();
    set.split(';').next().unwrap().to_string()
}

#[tokio::test]
async fn saude_responde() {
    let a = ambiente();
    let (s, h, _) = chamar(&a.estado, Request::get("/health").body(Body::empty()).unwrap()).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(h.get("x-content-type-options").unwrap(), "nosniff");
    assert_eq!(h.get("x-frame-options").unwrap(), "DENY");
    let (s, _, corpo) = chamar(&a.estado, Request::get("/health/ready").body(Body::empty()).unwrap()).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(corpo, json!({ "banco": true, "disco": true }));
}

#[tokio::test]
async fn login_sessao_e_logout() {
    let a = ambiente();
    let (s, h, corpo) = chamar(&a.estado, pedido_login("direcao", SENHA)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(corpo["papel"], "direcao");
    assert_eq!(corpo["trocar_senha"], true);
    assert!(corpo.get("senha_hash").is_none());
    let set_cookie = h.get(header::SET_COOKIE).unwrap().to_str().unwrap();
    assert!(set_cookie.contains("HttpOnly") && set_cookie.contains("SameSite=Lax"));
    let cookie = cookie_de(&h);

    let eu = |c: &str| Request::get("/api/v1/eu").header(header::COOKIE, c).body(Body::empty()).unwrap();
    let (s, _, corpo) = chamar(&a.estado, eu(&cookie)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(corpo["login"], "direcao");

    let sair = Request::delete("/api/v1/sessao")
        .header(header::ORIGIN, ORIGEM)
        .header(header::COOKIE, &cookie)
        .body(Body::empty())
        .unwrap();
    let (s, _, _) = chamar(&a.estado, sair).await;
    assert_eq!(s, StatusCode::NO_CONTENT);

    let (s, _, _) = chamar(&a.estado, eu(&cookie)).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED, "sessão revogada não pode valer");
}

#[tokio::test]
async fn sem_cookie_ou_com_token_falso_nao_entra() {
    let a = ambiente();
    let (s, _, _) = chamar(&a.estado, Request::get("/api/v1/eu").body(Body::empty()).unwrap()).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let falso = Request::get("/api/v1/eu")
        .header(header::COOKIE, "zeris_sessao=inventado")
        .body(Body::empty())
        .unwrap();
    let (s, _, _) = chamar(&a.estado, falso).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn senha_errada_e_login_inexistente_tem_a_mesma_resposta() {
    let a = ambiente();
    let (s1, _, c1) = chamar(&a.estado, pedido_login("direcao", "senha-errada-123")).await;
    let (s2, _, c2) = chamar(&a.estado, pedido_login("ninguem", "senha-errada-123")).await;
    assert_eq!(s1, StatusCode::UNAUTHORIZED);
    assert_eq!((s1, c1), (s2, c2));

    let recusas: i64 = a
        .estado
        .banco
        .ler_sync(|c| {
            Ok(c.query_row("SELECT count(*) FROM auditoria WHERE acao = 'login_recusado'", [], |r| r.get(0))?)
        })
        .unwrap();
    assert_eq!(recusas, 1, "a recusa de usuário existente fica na auditoria");
}

#[tokio::test]
async fn bloqueia_depois_de_cinco_falhas() {
    let a = ambiente();
    for _ in 0..5 {
        let (s, _, _) = chamar(&a.estado, pedido_login("direcao", "senha-errada-123")).await;
        assert_eq!(s, StatusCode::UNAUTHORIZED);
    }
    let (s, _, _) = chamar(&a.estado, pedido_login("direcao", SENHA)).await;
    assert_eq!(s, StatusCode::TOO_MANY_REQUESTS, "nem a senha certa entra durante o bloqueio");
}

#[tokio::test]
async fn escrita_de_outra_origem_e_recusada() {
    let a = ambiente();
    for origem in [Some("https://site-malicioso.example"), None] {
        let mut req = Request::post("/api/v1/sessao").header(header::CONTENT_TYPE, "application/json");
        if let Some(o) = origem {
            req = req.header(header::ORIGIN, o);
        }
        let req = req.body(Body::from(json!({ "login": "direcao", "senha": SENHA }).to_string())).unwrap();
        let (s, _, corpo) = chamar(&a.estado, req).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{origem:?}");
        assert_eq!(corpo["erro"], "origem_recusada");
    }
}

#[tokio::test]
async fn redefinir_senha_revoga_sessoes() {
    let a = ambiente();
    let (_, h, _) = chamar(&a.estado, pedido_login("consulta", SENHA)).await;
    let cookie = cookie_de(&h);
    a.estado
        .banco
        .escrever_sync(|tx| auth::redefinir_senha(tx, "consulta", "outra-senha-sintetica", None, "teste"))
        .unwrap();
    let req = Request::get("/api/v1/eu").header(header::COOKIE, &cookie).body(Body::empty()).unwrap();
    let (s, _, _) = chamar(&a.estado, req).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

// ---------- troca de senha, papéis e estado do sistema ----------

fn liberar_troca(a: &Ambiente, login: &str) {
    let login = login.to_string();
    a.estado
        .banco
        .escrever_sync(move |tx| {
            tx.execute("UPDATE usuario SET trocar_senha = 0 WHERE login = ?1", [login])?;
            Ok(())
        })
        .unwrap();
}

async fn entrar_e_cookie(a: &Ambiente, login: &str, senha: &str) -> String {
    let (s, h, _) = chamar(&a.estado, pedido_login(login, senha)).await;
    assert_eq!(s, StatusCode::OK);
    cookie_de(&h)
}

fn get(caminho: &str, cookie: &str) -> Request<Body> {
    Request::get(caminho).header(header::COOKIE, cookie).body(Body::empty()).unwrap()
}

fn pedido_troca(cookie: &str, atual: &str, nova: &str) -> Request<Body> {
    Request::post("/api/v1/eu/senha")
        .header(header::ORIGIN, ORIGEM)
        .header(header::COOKIE, cookie)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(json!({ "senha_atual": atual, "senha_nova": nova }).to_string()))
        .unwrap()
}

#[tokio::test]
async fn troca_pendente_so_libera_eu_e_troca() {
    let a = ambiente();
    let cookie = entrar_e_cookie(&a, "direcao", SENHA).await;
    let (s, _, _) = chamar(&a.estado, get("/api/v1/eu", &cookie)).await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, corpo) = chamar(&a.estado, get("/api/v1/sistema/protecao", &cookie)).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(corpo["erro"], "troca_de_senha_pendente");
}

#[tokio::test]
async fn trocar_senha_libera_e_encerra_as_outras_sessoes() {
    let a = ambiente();
    let outra = entrar_e_cookie(&a, "direcao", SENHA).await;
    let atual = entrar_e_cookie(&a, "direcao", SENHA).await;

    let (s, _, corpo) =
        chamar(&a.estado, pedido_troca(&atual, "errada-errada", "nova-senha-sintetica")).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(corpo["mensagem"], "A senha atual não confere.");

    let (s, _, _) = chamar(&a.estado, pedido_troca(&atual, SENHA, "curta")).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    let (s, _, corpo) = chamar(&a.estado, pedido_troca(&atual, SENHA, "nova-senha-sintetica")).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(corpo["trocar_senha"], false);

    let (s, _, _) = chamar(&a.estado, get("/api/v1/sistema/protecao", &atual)).await;
    assert_eq!(s, StatusCode::OK, "a sessão de quem trocou continua valendo");
    let (s, _, _) = chamar(&a.estado, get("/api/v1/eu", &outra)).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED, "as outras sessões são encerradas");

    let (s, _, _) = chamar(&a.estado, pedido_login("direcao", "nova-senha-sintetica")).await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, _) = chamar(&a.estado, pedido_login("direcao", SENHA)).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn estado_do_sistema_so_para_direcao() {
    let a = ambiente();
    liberar_troca(&a, "direcao");
    liberar_troca(&a, "consulta");

    let consulta = entrar_e_cookie(&a, "consulta", SENHA).await;
    let (s, _, corpo) = chamar(&a.estado, get("/api/v1/sistema/estado", &consulta)).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(corpo["erro"], "proibido");
    let (s, _, corpo) = chamar(&a.estado, get("/api/v1/sistema/protecao", &consulta)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(corpo, json!({ "situacao": "sem_backup", "protegido_ate": null }));

    let direcao = entrar_e_cookie(&a, "direcao", SENHA).await;
    let (s, _, corpo) = chamar(&a.estado, get("/api/v1/sistema/estado", &direcao)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(corpo["banco_integro"], true);
    assert_eq!(corpo["versao_banco"], corpo["versao_banco_suportada"]);
    assert_eq!(corpo["usuarios_ativos"], 2);
    assert_eq!(corpo["sessoes_ativas"], 2);
    assert_eq!(corpo["protecao"]["situacao"], "sem_backup");
    assert!(corpo["ultimo_snapshot"].is_null(), "banco novo não tem snapshot");
}

#[tokio::test]
async fn rota_de_api_desconhecida_responde_json() {
    let a = ambiente();
    for caminho in ["/api/v1/nada", "/api/v2/eu", "/api"] {
        let (s, _, corpo) = chamar(&a.estado, Request::get(caminho).body(Body::empty()).unwrap()).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{caminho}");
        assert_eq!(corpo["erro"], "nao_encontrado");
    }
}

#[tokio::test]
async fn serve_a_interface_com_fallback_e_cache_certo() {
    let web = tempfile::tempdir().unwrap();
    std::fs::write(web.path().join("index.html"), "<!doctype html><title>ZERIS</title>").unwrap();
    std::fs::create_dir(web.path().join("assets")).unwrap();
    std::fs::write(web.path().join("assets/app-abc123.js"), "console.log(1)").unwrap();

    let a = ambiente();
    let mut config = (*a.estado.config).clone();
    config.dir_web = Some(web.path().to_path_buf());
    let estado = Estado { config: std::sync::Arc::new(config), ..a.estado.clone() };

    let pedir = |c: &str| Request::get(c).body(Body::empty()).unwrap();
    let resp = rotas(estado.clone()).oneshot(pedir("/ajustes/sistema")).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(resp.headers()[header::CACHE_CONTROL], "no-store");
    assert!(resp.headers()["content-security-policy"].to_str().unwrap().contains("default-src 'self'"));
    let corpo = resp.into_body().collect().await.unwrap().to_bytes();
    assert!(corpo.starts_with(b"<!doctype html>"));

    let resp = rotas(estado.clone()).oneshot(pedir("/assets/app-abc123.js")).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(resp.headers()[header::CACHE_CONTROL].to_str().unwrap().contains("immutable"));

    let resp = rotas(estado).oneshot(pedir("/api/v1/eu")).await.unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED, "a API não cai no fallback da interface");
}
