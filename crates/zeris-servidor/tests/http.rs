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
            criar(tx, "direcao", "Usuária Sintética", Papel::Direcao)?;
            criar(tx, "consulta", "Consulta Sintética", Papel::Consulta)?;
            Ok(())
        })
        .unwrap();
    let blobs =
        ArmazemBlobs::abrir(&config.dir_blobs(), &config.dir_tmp(), config.limite_upload_bytes).unwrap();
    Ambiente { _dir: dir, estado: Estado::novo(banco, blobs, config) }
}

/// Usuário sintético com troca de senha pendente (como o `criar-admin`).
fn criar(
    tx: &rusqlite::Transaction<'_>,
    login: &str,
    nome: &str,
    papel: Papel,
) -> Result<String, zeris_servidor::erro::Erro> {
    auth::criar_usuario(
        tx,
        auth::NovoUsuario { login, nome, papel, senha: SENHA, trocar_senha: true },
        auth::Autor::Nenhum,
        "teste",
        None,
    )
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
    // Versão, instalação e publicação.
    assert_eq!(
        corpo["versao_completa"],
        format!("{} · {}", corpo["versao_app"].as_str().unwrap(), corpo["commit"].as_str().unwrap())
    );
    assert!(corpo["instalado_em"].is_string(), "{corpo}");
    assert!(corpo["iniciado_em"].is_string());
    assert!(["build", "primeiro_arranque"].contains(&corpo["publicado_em_fonte"].as_str().unwrap()));
}

#[tokio::test]
async fn registrar_arranque_guarda_o_commit_e_nunca_sobrescreve_instalado_em() {
    let a = ambiente();
    let instalado = |a: &Ambiente| -> Option<String> {
        a.estado
            .banco
            .ler_sync(|c| {
                Ok(c.query_row("SELECT valor FROM configuracao WHERE chave = 'instalado_em'", [], |r| {
                    r.get(0)
                })?)
            })
            .ok()
    };
    a.estado
        .banco
        .escrever_sync(|tx| {
            tx.execute(
                "UPDATE configuracao SET valor = '2026-01-01T00:00:00.000Z' WHERE chave = 'instalado_em'",
                [],
            )?;
            zeris_servidor::sistema::registrar_arranque(tx)
        })
        .unwrap();
    a.estado.banco.escrever_sync(zeris_servidor::sistema::registrar_arranque).unwrap();
    assert_eq!(instalado(&a).as_deref(), Some("2026-01-01T00:00:00.000Z"));
    let (commit, desde): (String, String) = a
        .estado
        .banco
        .ler_sync(|c| {
            Ok(c.query_row(
                "SELECT (SELECT valor FROM configuracao WHERE chave = 'versao_commit'),
                        (SELECT valor FROM configuracao WHERE chave = 'versao_primeiro_arranque')",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?)
        })
        .unwrap();
    assert_eq!(commit, zeris_servidor::sistema::commit());
    assert!(!desde.is_empty());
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
    // A prévia (iframe sandbox, origem opaca) busca os assets com `Origin: null`.
    assert_eq!(resp.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN], "*");
    assert_eq!(resp.headers()["x-frame-options"], "DENY");

    // Prévia de documentos: só ela pode ir num quadro da própria origem, isolada pela CSP.
    let resp = rotas(estado.clone()).oneshot(pedir("/previa.html")).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(resp.headers()["x-frame-options"], "SAMEORIGIN");
    let csp = resp.headers()["content-security-policy"].to_str().unwrap();
    for parte in
        ["frame-ancestors 'self'", "sandbox allow-scripts", "connect-src 'none'", "default-src 'none'"]
    {
        assert!(csp.contains(parte), "{csp}");
    }
    let resp = rotas(estado.clone()).oneshot(pedir("/ajustes/sistema")).await.unwrap();
    assert_eq!(resp.headers()["x-frame-options"], "DENY");
    assert!(resp.headers()["content-security-policy"].to_str().unwrap().contains("frame-ancestors 'none'"));
    assert!(resp.headers().get(header::ACCESS_CONTROL_ALLOW_ORIGIN).is_none());

    // Share Target sem service worker: volta para a captura, mesmo sem `Origin`.
    let resp = rotas(estado.clone())
        .oneshot(Request::post("/compartilhar").body(Body::from("qualquer coisa")).unwrap())
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);
    assert_eq!(resp.headers()[header::LOCATION], "/capturar?compartilhado=falhou");

    let resp = rotas(estado).oneshot(pedir("/api/v1/eu")).await.unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED, "a API não cai no fallback da interface");
}

// ---------- contas e acesso (F0) ----------

fn ambiente_vazio() -> Ambiente {
    let dir = tempfile::tempdir().unwrap();
    let mut config = Config::para_dir(dir.path());
    config.cookie_seguro = false;
    let banco = Banco::abrir(&config.caminho_banco()).unwrap();
    banco.com_conexao_escrita(|c| migracoes::migrar(c, &config.dir_snapshots())).unwrap();
    let blobs =
        ArmazemBlobs::abrir(&config.dir_blobs(), &config.dir_tmp(), config.limite_upload_bytes).unwrap();
    Ambiente { _dir: dir, estado: Estado::novo(banco, blobs, config) }
}

/// Requisição com `Origin` aceito, cookie e corpo JSON opcionais.
fn pedir(metodo: &str, caminho: &str, cookie: Option<&str>, corpo: Option<Value>) -> Request<Body> {
    let mut req = Request::builder().method(metodo).uri(caminho).header(header::ORIGIN, ORIGEM);
    if let Some(c) = cookie {
        req = req.header(header::COOKIE, c);
    }
    match corpo {
        Some(v) => {
            req.header(header::CONTENT_TYPE, "application/json").body(Body::from(v.to_string())).unwrap()
        }
        None => req.body(Body::empty()).unwrap(),
    }
}

fn contar(a: &Ambiente, sql: &'static str) -> i64 {
    a.estado.banco.ler_sync(move |c| Ok(c.query_row(sql, [], |r| r.get(0))?)).unwrap()
}

fn id_do_login(a: &Ambiente, login: &str) -> String {
    let login = login.to_string();
    a.estado
        .banco
        .ler_sync(move |c| Ok(c.query_row("SELECT id FROM usuario WHERE login = ?1", [login], |r| r.get(0))?))
        .unwrap()
}

/// Direção já com a troca de senha feita, logada.
async fn direcao_logada(a: &Ambiente) -> String {
    liberar_troca(a, "direcao");
    entrar_e_cookie(a, "direcao", SENHA).await
}

fn token_do_link(link: &str) -> String {
    let prefixo = format!("{ORIGEM}/convite/");
    assert!(link.starts_with(&prefixo), "link fora do formato: {link}");
    link[prefixo.len()..].to_string()
}

async fn convidar(a: &Ambiente, cookie: &str, nome: &str, papel: &str) -> (String, String) {
    let (s, _, corpo) = chamar(
        &a.estado,
        pedir("POST", "/api/v1/convites", Some(cookie), Some(json!({ "nome": nome, "papel": papel }))),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{corpo}");
    (corpo["id"].as_str().unwrap().to_string(), token_do_link(corpo["link"].as_str().unwrap()))
}

async fn consultar(a: &Ambiente, token: &str) -> (StatusCode, Value) {
    let (s, _, corpo) =
        chamar(&a.estado, pedir("POST", "/api/v1/convites/consultar", None, Some(json!({ "token": token }))))
            .await;
    (s, corpo)
}

async fn aceitar(a: &Ambiente, corpo: Value) -> (StatusCode, axum::http::HeaderMap, Value) {
    chamar(&a.estado, pedir("POST", "/api/v1/convites/aceitar", None, Some(corpo))).await
}

fn pedido_instalacao(login: &str) -> Request<Body> {
    pedir(
        "POST",
        "/api/v1/instalacao",
        None,
        Some(json!({
            "nome_instituicao": "Instituição Sintética",
            "nome": "Pessoa Sintética",
            "login": login,
            "senha": SENHA,
        })),
    )
}

#[tokio::test]
async fn instalacao_cria_a_primeira_direcao_uma_vez_so() {
    let a = ambiente_vazio();
    let (s, _, corpo) =
        chamar(&a.estado, Request::get("/api/v1/instalacao").body(Body::empty()).unwrap()).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(corpo, json!({ "configurada": false, "nome_instituicao": null }));

    let (s, h, corpo) = chamar(&a.estado, pedido_instalacao("  Dir.Sintetica ")).await;
    assert_eq!(s, StatusCode::OK, "{corpo}");
    assert_eq!(corpo["login"], "dir.sintetica", "login normalizado");
    assert_eq!(corpo["papel"], "direcao");
    assert_eq!(corpo["trocar_senha"], false);
    assert_eq!(
        corpo["capacidades"],
        json!({ "administrar_plataforma": true, "editar_dados": true, "conceder_ajuste": true })
    );
    let cookie = cookie_de(&h);
    let (s, _, _) = chamar(&a.estado, get("/api/v1/sistema/protecao", &cookie)).await;
    assert_eq!(s, StatusCode::OK, "entra direto, sem troca de senha");

    let (_, _, corpo) =
        chamar(&a.estado, Request::get("/api/v1/instalacao").body(Body::empty()).unwrap()).await;
    assert_eq!(corpo, json!({ "configurada": true, "nome_instituicao": "Instituição Sintética" }));

    let (s, _, corpo) = chamar(&a.estado, pedido_instalacao("outra.pessoa")).await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(corpo["erro"], "instalacao_concluida");
    assert_eq!(contar(&a, "SELECT count(*) FROM usuario"), 1);
    assert_eq!(
        contar(&a, "SELECT count(*) FROM auditoria WHERE json_extract(depois, '$.evento') = 'instalacao'"),
        2,
        "criação do usuário e da configuração, na mesma transação"
    );

    let (s, _, corpo) = chamar(
        &a.estado,
        pedir(
            "PATCH",
            "/api/v1/instalacao",
            Some(&cookie),
            Some(json!({ "nome_instituicao": "Outro Nome Sintético" })),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(corpo["nome_instituicao"], "Outro Nome Sintético");
}

#[tokio::test]
async fn instalacao_recusa_dados_fora_das_regras_e_banco_com_usuario() {
    let a = ambiente_vazio();
    for login in ["ab", "1abc", "com espaço", "acentuação"] {
        let (s, _, corpo) = chamar(&a.estado, pedido_instalacao(login)).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{login}: {corpo}");
    }
    assert_eq!(contar(&a, "SELECT count(*) FROM usuario"), 0);

    let a = ambiente();
    let (s, _, corpo) = chamar(&a.estado, pedido_instalacao("nova.direcao")).await;
    assert_eq!(s, StatusCode::CONFLICT, "usuário criado pelo terminal também conta");
    assert_eq!(corpo["erro"], "instalacao_concluida");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn instalacao_em_duas_abas_ao_mesmo_tempo_so_uma_vence() {
    let a = ambiente_vazio();
    let tarefas: Vec<_> = (0..4)
        .map(|i| {
            let estado = a.estado.clone();
            tokio::spawn(async move { chamar(&estado, pedido_instalacao(&format!("pessoa{i}"))).await.0 })
        })
        .collect();
    let mut status = Vec::new();
    for t in tarefas {
        status.push(t.await.unwrap());
    }
    assert_eq!(status.iter().filter(|s| **s == StatusCode::OK).count(), 1, "{status:?}");
    assert_eq!(status.iter().filter(|s| **s == StatusCode::CONFLICT).count(), 3, "{status:?}");
    assert_eq!(contar(&a, "SELECT count(*) FROM usuario"), 1);
    assert_eq!(contar(&a, "SELECT count(*) FROM configuracao WHERE chave <> 'instalado_em'"), 1);
}

#[tokio::test]
async fn ciclo_do_convite_criar_consultar_aceitar_e_reusar() {
    let a = ambiente();
    let direcao = direcao_logada(&a).await;
    let (id, token) = convidar(&a, &direcao, "Pessoa Convidada", "administrativo").await;

    // O token nunca é guardado: só o hash, e nada dele na auditoria.
    let tok = token.clone();
    let (guardado, vazou): (i64, i64) = a
        .estado
        .banco
        .ler_sync(move |c| {
            let g = c.query_row("SELECT count(*) FROM convite WHERE token_hash = ?1", [auth::hash_token(&tok)], |r| {
                r.get(0)
            })?;
            let v = c.query_row(
                "SELECT count(*) FROM auditoria WHERE instr(coalesce(depois, '') || coalesce(antes, ''), ?1) > 0",
                [&tok],
                |r| r.get(0),
            )?;
            Ok((g, v))
        })
        .unwrap();
    assert_eq!((guardado, vazou), (1, 0));

    let (s, corpo) = consultar(&a, &token).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(corpo["tipo"], "cadastro");
    assert_eq!(corpo["nome"], "Pessoa Convidada");
    assert_eq!(corpo["papel"], "administrativo");
    assert_eq!(corpo["convidado_por"], "Usuária Sintética");

    // O link nunca reaparece nas listagens.
    let (s, _, lista) = chamar(&a.estado, get("/api/v1/convites", &direcao)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(lista.as_array().unwrap().len(), 1);
    assert_eq!(lista[0]["id"], id.as_str());
    assert_eq!(lista[0]["criado_por"], "Usuária Sintética");
    assert!(lista[0].get("link").is_none());
    assert!(!lista.to_string().contains(&token));
    let (_, _, usuarios) = chamar(&a.estado, get("/api/v1/usuarios", &direcao)).await;
    assert!(!usuarios.to_string().contains(&token));

    let (s, h, corpo) =
        aceitar(&a, json!({ "token": token, "login": " Pessoa.Convidada", "senha": "senha-da-convidada" }))
            .await;
    assert_eq!(s, StatusCode::OK, "{corpo}");
    assert_eq!(corpo["login"], "pessoa.convidada");
    assert_eq!(corpo["nome"], "Pessoa Convidada");
    assert_eq!(corpo["papel"], "administrativo");
    assert_eq!(corpo["trocar_senha"], false);
    assert_eq!(
        corpo["capacidades"],
        json!({ "administrar_plataforma": false, "editar_dados": true, "conceder_ajuste": false })
    );
    let convidada = cookie_de(&h);
    let (s, _, _) = chamar(&a.estado, get("/api/v1/sistema/protecao", &convidada)).await;
    assert_eq!(s, StatusCode::OK, "entra direto no Início");

    let (s, _, corpo) =
        aceitar(&a, json!({ "token": token, "login": "outra.pessoa", "senha": "senha-da-convidada" })).await;
    assert_eq!(s, StatusCode::GONE);
    assert_eq!(corpo["erro"], "link_usado");
    let (s, corpo) = consultar(&a, &token).await;
    assert_eq!((s, corpo["erro"].as_str()), (StatusCode::GONE, Some("link_usado")));

    let (_, _, lista) = chamar(&a.estado, get("/api/v1/convites", &direcao)).await;
    assert_eq!(lista, json!([]), "convite usado sai da lista de pendentes");
    let (s, _, corpo) =
        chamar(&a.estado, pedir("DELETE", &format!("/api/v1/convites/{id}"), Some(&direcao), None)).await;
    assert_eq!((s, corpo["erro"].as_str()), (StatusCode::CONFLICT, Some("link_usado")));

    let (s, _, _) = chamar(&a.estado, pedido_login("PESSOA.CONVIDADA", "senha-da-convidada")).await;
    assert_eq!(s, StatusCode::OK, "login sem diferenciar maiúsculas");
    assert_eq!(
        contar(
            &a,
            "SELECT count(*) FROM auditoria WHERE entidade = 'convite' AND json_extract(depois, '$.evento') IN ('convite_criado', 'convite_usado')"
        ),
        2
    );
}

#[tokio::test]
async fn convite_expirado_revogado_e_inexistente() {
    let a = ambiente();
    let direcao = direcao_logada(&a).await;

    let (id, token) = convidar(&a, &direcao, "Pessoa Atrasada", "consulta").await;
    a.estado
        .banco
        .escrever_sync(move |tx| {
            tx.execute("UPDATE convite SET expira_em = '2000-01-01T00:00:00.000Z' WHERE id = ?1", [id])?;
            Ok(())
        })
        .unwrap();
    let (s, corpo) = consultar(&a, &token).await;
    assert_eq!((s, corpo["erro"].as_str()), (StatusCode::GONE, Some("link_expirado")));
    let (s, _, corpo) = aceitar(&a, json!({ "token": token, "login": "atrasada", "senha": SENHA })).await;
    assert_eq!((s, corpo["erro"].as_str()), (StatusCode::GONE, Some("link_expirado")));
    let (_, _, lista) = chamar(&a.estado, get("/api/v1/convites", &direcao)).await;
    assert_eq!(lista, json!([]), "expirado não é pendente");

    let (id, token) = convidar(&a, &direcao, "Pessoa Desconvidada", "consulta").await;
    let revogar = || pedir("DELETE", &format!("/api/v1/convites/{id}"), Some(&direcao), None);
    let (s, _, _) = chamar(&a.estado, revogar()).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _, _) = chamar(&a.estado, revogar()).await;
    assert_eq!(s, StatusCode::NO_CONTENT, "revogar de novo não muda nada");
    let (s, corpo) = consultar(&a, &token).await;
    assert_eq!((s, corpo["erro"].as_str()), (StatusCode::GONE, Some("link_revogado")));
    let (s, _, corpo) = aceitar(&a, json!({ "token": token, "login": "desconvidada", "senha": SENHA })).await;
    assert_eq!((s, corpo["erro"].as_str()), (StatusCode::GONE, Some("link_revogado")));
    assert_eq!(
        contar(
            &a,
            "SELECT count(*) FROM auditoria WHERE json_extract(depois, '$.evento') = 'convite_revogado'"
        ),
        1
    );

    let (s, _) = consultar(&a, "token-que-nao-existe").await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _, _) =
        chamar(&a.estado, pedir("DELETE", "/api/v1/convites/nao-existe", Some(&direcao), None)).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(contar(&a, "SELECT count(*) FROM usuario"), 2, "nenhuma conta criada");
}

#[tokio::test]
async fn login_em_uso_e_fora_das_regras_nao_gastam_o_convite() {
    let a = ambiente();
    let direcao = direcao_logada(&a).await;
    let (_, token) = convidar(&a, &direcao, "Pessoa Nova", "consulta").await;

    let (s, _, corpo) = aceitar(&a, json!({ "token": token, "login": "DIRECAO", "senha": SENHA })).await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(corpo["erro"], "login_em_uso");
    let (s, _, _) = aceitar(&a, json!({ "token": token, "login": "9pessoa", "senha": SENHA })).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, _, _) = aceitar(&a, json!({ "token": token, "senha": SENHA })).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "cadastro exige login");
    let (s, _, _) = aceitar(&a, json!({ "token": token, "login": "pessoa.nova", "senha": "curta" })).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    let (s, _, corpo) = aceitar(&a, json!({ "token": token, "login": "pessoa.nova", "senha": SENHA })).await;
    assert_eq!(s, StatusCode::OK, "o link continua valendo: {corpo}");
}

#[tokio::test]
async fn muitas_tentativas_com_o_mesmo_link_bloqueiam() {
    let a = ambiente();
    for _ in 0..5 {
        let (s, _) = consultar(&a, "token-inventado").await;
        assert_eq!(s, StatusCode::NOT_FOUND);
    }
    let (s, corpo) = consultar(&a, "token-inventado").await;
    assert_eq!((s, corpo["erro"].as_str()), (StatusCode::TOO_MANY_REQUESTS, Some("muitas_tentativas")));
    let (s, _, _) =
        aceitar(&a, json!({ "token": "token-inventado", "login": "x.y.z", "senha": SENHA })).await;
    assert_eq!(s, StatusCode::TOO_MANY_REQUESTS);
    let (s, _) = consultar(&a, "outro-token").await;
    assert_eq!(s, StatusCode::NOT_FOUND, "o limite é por token");
}

#[tokio::test]
async fn redefinicao_por_link_revoga_sessoes_e_abre_uma_nova() {
    let a = ambiente();
    let direcao = direcao_logada(&a).await;
    let consulta_id = id_do_login(&a, "consulta");
    let antiga1 = entrar_e_cookie(&a, "consulta", SENHA).await;
    let antiga2 = entrar_e_cookie(&a, "consulta", SENHA).await;

    let gerar =
        || pedir("POST", &format!("/api/v1/usuarios/{consulta_id}/redefinicao"), Some(&direcao), None);
    let (s, _, primeiro) = chamar(&a.estado, gerar()).await;
    assert_eq!(s, StatusCode::OK);
    let token_velho = token_do_link(primeiro["link"].as_str().unwrap());
    let (_, _, segundo) = chamar(&a.estado, gerar()).await;
    let token = token_do_link(segundo["link"].as_str().unwrap());
    let (s, corpo) = consultar(&a, &token_velho).await;
    assert_eq!(
        (s, corpo["erro"].as_str()),
        (StatusCode::GONE, Some("link_revogado")),
        "o link novo revoga o anterior"
    );

    let (s, corpo) = consultar(&a, &token).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(corpo["tipo"], "redefinicao");
    assert_eq!(corpo["login"], "consulta");
    assert_eq!(corpo["nome"], "Consulta Sintética");

    let (s, h, corpo) =
        aceitar(&a, json!({ "token": token, "senha": "senha-redefinida-1", "dispositivo": "celular" })).await;
    assert_eq!(s, StatusCode::OK, "{corpo}");
    assert_eq!(corpo["login"], "consulta");
    assert_eq!(corpo["trocar_senha"], false, "quem redefiniu pelo link já escolheu a senha");
    let nova = cookie_de(&h);
    for velha in [&antiga1, &antiga2] {
        let (s, _, _) = chamar(&a.estado, get("/api/v1/eu", velha)).await;
        assert_eq!(s, StatusCode::UNAUTHORIZED, "sessões antigas revogadas");
    }
    let (s, _, _) = chamar(&a.estado, get("/api/v1/sistema/protecao", &nova)).await;
    assert_eq!(s, StatusCode::OK, "a sessão do aparelho que usou o link vale");
    let (_, _, aparelhos) = chamar(&a.estado, get("/api/v1/eu/sessoes", &nova)).await;
    assert_eq!(aparelhos.as_array().unwrap().len(), 1);
    assert_eq!(aparelhos[0]["dispositivo"], "celular");

    let (s, _, _) = chamar(&a.estado, pedido_login("consulta", "senha-redefinida-1")).await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, _) = aceitar(&a, json!({ "token": token, "senha": "outra-senha-qualquer" })).await;
    assert_eq!(s, StatusCode::GONE, "o link de redefinição também é de uso único");
}

#[tokio::test]
async fn ultima_direcao_nao_e_rebaixada_nem_desativada() {
    let a = ambiente();
    let direcao = direcao_logada(&a).await;
    let direcao_id = id_do_login(&a, "direcao");
    let consulta_id = id_do_login(&a, "consulta");
    let alterar = |id: &str, corpo: Value| {
        pedir("PATCH", &format!("/api/v1/usuarios/{id}"), Some(&direcao), Some(corpo))
    };

    for corpo in [json!({ "papel": "administrativo" }), json!({ "ativo": false })] {
        let (s, _, r) = chamar(&a.estado, alterar(&direcao_id, corpo.clone())).await;
        assert_eq!(s, StatusCode::CONFLICT, "{corpo}");
        assert_eq!(r["erro"], "ultima_direcao");
        assert!(r["mensagem"].as_str().unwrap().contains("última"));
    }

    let (s, _, r) = chamar(
        &a.estado,
        alterar(&consulta_id, json!({ "papel": "direcao", "nome": " Nome Sintético Novo " })),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(r["papel"], "direcao");
    assert_eq!(r["nome"], "Nome Sintético Novo");
    let (s, _, r) = chamar(&a.estado, alterar(&direcao_id, json!({ "papel": "administrativo" }))).await;
    assert_eq!(s, StatusCode::OK, "com outra Direção ativa, pode rebaixar");
    assert_eq!(r["papel"], "administrativo");

    let (s, _, _) = chamar(&a.estado, alterar("nao-existe", json!({ "nome": "Alguém" }))).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "quem acabou de deixar a Direção perde o acesso na hora");
}

#[tokio::test]
async fn desativar_revoga_sessoes_e_links_pendentes() {
    let a = ambiente();
    let direcao = direcao_logada(&a).await;
    liberar_troca(&a, "consulta");
    let consulta_id = id_do_login(&a, "consulta");
    let sessao_consulta = entrar_e_cookie(&a, "consulta", SENHA).await;
    let (_, _, link) = chamar(
        &a.estado,
        pedir("POST", &format!("/api/v1/usuarios/{consulta_id}/redefinicao"), Some(&direcao), None),
    )
    .await;
    let token = token_do_link(link["link"].as_str().unwrap());

    let (s, _, r) = chamar(
        &a.estado,
        pedir(
            "PATCH",
            &format!("/api/v1/usuarios/{consulta_id}"),
            Some(&direcao),
            Some(json!({ "ativo": false })),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(r["ativo"], false);
    assert_eq!(r["sessoes_ativas"], 0);
    let (s, _, _) = chamar(&a.estado, get("/api/v1/eu", &sessao_consulta)).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, corpo) = consultar(&a, &token).await;
    assert_eq!((s, corpo["erro"].as_str()), (StatusCode::GONE, Some("link_revogado")));
    let (s, _, _) = chamar(&a.estado, pedido_login("consulta", SENHA)).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, _, corpo) = chamar(
        &a.estado,
        pedir("POST", &format!("/api/v1/usuarios/{consulta_id}/redefinicao"), Some(&direcao), None),
    )
    .await;
    assert_eq!((s, corpo["erro"].as_str()), (StatusCode::CONFLICT, Some("usuario_inativo")));

    // Uma Direção desativada leva junto os convites que criou.
    let (_, token_convite) = convidar(&a, &direcao, "Pessoa Sintética", "consulta").await;
    let (_, _, r) = chamar(
        &a.estado,
        pedir(
            "PATCH",
            &format!("/api/v1/usuarios/{consulta_id}"),
            Some(&direcao),
            Some(json!({ "ativo": true, "papel": "direcao" })),
        ),
    )
    .await;
    assert_eq!(r["ativo"], true);
    let direcao_id = id_do_login(&a, "direcao");
    let outra = entrar_e_cookie(&a, "consulta", SENHA).await;
    let (s, _, _) = chamar(
        &a.estado,
        pedir(
            "PATCH",
            &format!("/api/v1/usuarios/{direcao_id}"),
            Some(&outra),
            Some(json!({ "ativo": false })),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, corpo) = consultar(&a, &token_convite).await;
    assert_eq!((s, corpo["erro"].as_str()), (StatusCode::GONE, Some("link_revogado")));
}

#[tokio::test]
async fn quem_nao_e_direcao_recebe_403() {
    let a = ambiente();
    liberar_troca(&a, "consulta");
    let consulta = entrar_e_cookie(&a, "consulta", SENHA).await;
    let alvo = id_do_login(&a, "direcao");
    let pedidos = [
        pedir("GET", "/api/v1/usuarios", Some(&consulta), None),
        pedir("PATCH", &format!("/api/v1/usuarios/{alvo}"), Some(&consulta), Some(json!({ "ativo": false }))),
        pedir("POST", &format!("/api/v1/usuarios/{alvo}/redefinicao"), Some(&consulta), None),
        pedir("GET", &format!("/api/v1/usuarios/{alvo}/sessoes"), Some(&consulta), None),
        pedir("DELETE", &format!("/api/v1/usuarios/{alvo}/sessoes/x"), Some(&consulta), None),
        pedir("GET", "/api/v1/convites", Some(&consulta), None),
        pedir(
            "POST",
            "/api/v1/convites",
            Some(&consulta),
            Some(json!({ "nome": "Alguém", "papel": "direcao" })),
        ),
        pedir("DELETE", "/api/v1/convites/x", Some(&consulta), None),
        pedir("PATCH", "/api/v1/instalacao", Some(&consulta), Some(json!({ "nome_instituicao": "Outra" }))),
    ];
    for req in pedidos {
        let rota = format!("{} {}", req.method(), req.uri());
        let (s, _, corpo) = chamar(&a.estado, req).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{rota}");
        assert_eq!(corpo["erro"], "proibido", "{rota}");
        assert_eq!(corpo["mensagem"], "Você não tem permissão para isso.");
    }
    assert_eq!(contar(&a, "SELECT count(*) FROM convite"), 0);

    // Com troca de senha pendente, nem a Direção administra.
    let direcao = entrar_e_cookie(&a, "direcao", SENHA).await;
    let (s, _, corpo) = chamar(&a.estado, get("/api/v1/usuarios", &direcao)).await;
    assert_eq!((s, corpo["erro"].as_str()), (StatusCode::FORBIDDEN, Some("troca_de_senha_pendente")));
}

#[tokio::test]
async fn capacidades_e_meus_aparelhos() {
    let a = ambiente();
    liberar_troca(&a, "consulta");
    let celular = entrar_e_cookie(&a, "consulta", SENHA).await;
    let notebook = entrar_e_cookie(&a, "consulta", SENHA).await;

    let (_, _, eu) = chamar(&a.estado, get("/api/v1/eu", &notebook)).await;
    assert_eq!(
        eu["capacidades"],
        json!({ "administrar_plataforma": false, "editar_dados": false, "conceder_ajuste": false })
    );

    let (s, _, lista) = chamar(&a.estado, get("/api/v1/eu/sessoes", &notebook)).await;
    assert_eq!(s, StatusCode::OK);
    let lista = lista.as_array().unwrap().clone();
    assert_eq!(lista.len(), 2);
    assert_eq!(lista.iter().filter(|s| s["atual"] == true).count(), 1);
    let outra = lista.iter().find(|s| s["atual"] == false).unwrap()["id"].as_str().unwrap().to_string();
    let atual = lista.iter().find(|s| s["atual"] == true).unwrap()["id"].as_str().unwrap().to_string();

    // Sessão de outra pessoa não é "minha".
    let direcao = direcao_logada(&a).await;
    let (_, _, da_direcao) = chamar(&a.estado, get("/api/v1/eu/sessoes", &direcao)).await;
    let sid_direcao = da_direcao[0]["id"].as_str().unwrap().to_string();
    let (s, _, _) = chamar(
        &a.estado,
        pedir("DELETE", &format!("/api/v1/eu/sessoes/{sid_direcao}"), Some(&notebook), None),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    let (s, _, _) =
        chamar(&a.estado, pedir("DELETE", &format!("/api/v1/eu/sessoes/{outra}"), Some(&notebook), None))
            .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _, _) = chamar(&a.estado, get("/api/v1/eu", &celular)).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);

    let (s, h, _) =
        chamar(&a.estado, pedir("DELETE", &format!("/api/v1/eu/sessoes/{atual}"), Some(&notebook), None))
            .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert!(
        h.get(header::SET_COOKIE).unwrap().to_str().unwrap().contains("Max-Age=0"),
        "encerrar o atual = sair"
    );
    let (s, _, _) = chamar(&a.estado, get("/api/v1/eu", &notebook)).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn direcao_ve_e_encerra_aparelhos_de_outra_pessoa() {
    let a = ambiente();
    let direcao = direcao_logada(&a).await;
    liberar_troca(&a, "consulta");
    let consulta = entrar_e_cookie(&a, "consulta", SENHA).await;
    let consulta_id = id_do_login(&a, "consulta");

    let (_, _, usuarios) = chamar(&a.estado, get("/api/v1/usuarios", &direcao)).await;
    let linha = usuarios.as_array().unwrap().iter().find(|u| u["login"] == "consulta").unwrap().clone();
    assert_eq!(linha["sessoes_ativas"], 1);
    assert_eq!(linha["ativo"], true);
    assert!(linha["ultimo_acesso_em"].is_string());
    assert!(linha.get("senha_hash").is_none());

    let (s, _, aparelhos) =
        chamar(&a.estado, get(&format!("/api/v1/usuarios/{consulta_id}/sessoes"), &direcao)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(aparelhos.as_array().unwrap().len(), 1);
    assert_eq!(aparelhos[0]["atual"], false);
    let sid = aparelhos[0]["id"].as_str().unwrap();
    let (s, _, _) = chamar(
        &a.estado,
        pedir("DELETE", &format!("/api/v1/usuarios/{consulta_id}/sessoes/{sid}"), Some(&direcao), None),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _, _) = chamar(&a.estado, get("/api/v1/eu", &consulta)).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    assert_eq!(contar(&a, "SELECT count(*) FROM auditoria WHERE acao = 'sessao_revogada'"), 1);

    let (s, _, _) = chamar(&a.estado, get("/api/v1/usuarios/nao-existe/sessoes", &direcao)).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

// ---------- preferências por perfil (D26) ----------

fn padroes() -> Value {
    json!({
        "tema": "escuro", "destaque_matiz": 184, "fonte": "padrao", "tamanho_texto": "normal",
        "densidade": "confortavel", "menu_recolhido": false, "transparencia": "completa",
        "movimento": "sistema", "avatar_matiz": null, "avatar_simbolo": null, "documentos_painel": true
    })
}

fn patch_preferencias(cookie: &str, corpo: Value) -> Request<Body> {
    pedir("PATCH", "/api/v1/eu/preferencias", Some(cookie), Some(corpo))
}

#[tokio::test]
async fn preferencias_tem_padroes_e_patch_parcial() {
    let a = ambiente();
    let direcao = direcao_logada(&a).await;
    let (s, _, corpo) = chamar(&a.estado, get("/api/v1/eu/preferencias", &direcao)).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(corpo, padroes());

    let (s, _, corpo) = chamar(
        &a.estado,
        patch_preferencias(
            &direcao,
            json!({ "tema": "claro", "menu_recolhido": true, "avatar_simbolo": "folha", "documentos_painel": false }),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{corpo}");
    let mut esperado = padroes();
    esperado["tema"] = json!("claro");
    esperado["menu_recolhido"] = json!(true);
    esperado["documentos_painel"] = json!(false);
    esperado["avatar_simbolo"] = json!("folha");
    assert_eq!(corpo, esperado, "devolve o objeto completo");

    let (_, _, corpo) = chamar(&a.estado, patch_preferencias(&direcao, json!({ "destaque_matiz": 0 }))).await;
    assert_eq!(corpo["destaque_matiz"], 0);
    assert_eq!(corpo["tema"], "claro", "campo ausente não muda");
    let (_, _, corpo) =
        chamar(&a.estado, patch_preferencias(&direcao, json!({ "avatar_simbolo": null }))).await;
    assert!(corpo["avatar_simbolo"].is_null(), "null limpa o símbolo");

    let (_, _, corpo) = chamar(&a.estado, get("/api/v1/eu/preferencias", &direcao)).await;
    assert_eq!(corpo["destaque_matiz"], 0);
    assert_eq!(contar(&a, "SELECT versao FROM preferencia_usuario"), 3, "cada gravação sobe a versão");
    assert_eq!(
        contar(&a, "SELECT count(*) FROM auditoria WHERE entidade LIKE 'prefer%'"),
        0,
        "preferência visual não é auditada"
    );
}

#[tokio::test]
async fn preferencia_fora_do_dominio_da_422_e_nao_grava() {
    let a = ambiente();
    let direcao = direcao_logada(&a).await;
    let ruins = [
        json!({ "tema": "rosa" }),
        json!({ "destaque_matiz": 360 }),
        json!({ "destaque_matiz": "184" }),
        json!({ "fonte": "Fonte Com Espaço" }),
        json!({ "tamanho_texto": "gigante" }),
        json!({ "densidade": "apertada" }),
        json!({ "menu_recolhido": 1 }),
        json!({ "transparencia": "nenhuma" }),
        json!({ "movimento": "rapido" }),
        json!({ "avatar_matiz": 400 }),
        json!({ "avatar_simbolo": "" }),
        json!({ "campo_que_nao_existe": true }),
        json!({ "tema": "claro", "destaque_matiz": -5 }),
    ];
    for corpo in ruins {
        let (s, _, r) = chamar(&a.estado, patch_preferencias(&direcao, corpo.clone())).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{corpo}");
        assert_eq!(r["erro"], "invalido", "{corpo}");
        assert!(r["mensagem"].as_str().unwrap().starts_with("Preferência"), "{r}");
    }
    let (_, _, corpo) = chamar(&a.estado, get("/api/v1/eu/preferencias", &direcao)).await;
    assert_eq!(corpo, padroes(), "nenhuma das tentativas gravou nada, nem em parte");
}

#[tokio::test]
async fn preferencias_sao_por_usuario_e_vem_no_eu_e_no_login() {
    let a = ambiente();
    let direcao = direcao_logada(&a).await;
    liberar_troca(&a, "consulta");
    let consulta = entrar_e_cookie(&a, "consulta", SENHA).await;

    let (s, _, _) =
        chamar(&a.estado, patch_preferencias(&direcao, json!({ "tema": "claro", "fonte": "serifada" })))
            .await;
    assert_eq!(s, StatusCode::OK);
    let (_, _, da_consulta) = chamar(&a.estado, get("/api/v1/eu/preferencias", &consulta)).await;
    assert_eq!(da_consulta, padroes(), "a mudança de um perfil não vaza para outro");

    let (_, _, eu) = chamar(&a.estado, get("/api/v1/eu", &direcao)).await;
    assert_eq!(eu["preferencias"]["tema"], "claro");
    assert_eq!(eu["preferencias"]["fonte"], "serifada");
    let (_, _, eu) = chamar(&a.estado, get("/api/v1/eu", &consulta)).await;
    assert_eq!(eu["preferencias"], padroes());

    // Outro aparelho: o login já traz as preferências salvas.
    let (_, _, login) = chamar(&a.estado, pedido_login("direcao", SENHA)).await;
    assert_eq!(login["preferencias"]["tema"], "claro");

    // Troca de senha pendente: /eu mostra as preferências, mas mudar exige a troca feita.
    let pendente = entrar_e_cookie(&a, "direcao", SENHA).await;
    a.estado
        .banco
        .escrever_sync(|tx| {
            tx.execute("UPDATE usuario SET trocar_senha = 1 WHERE login = 'direcao'", [])?;
            Ok(())
        })
        .unwrap();
    let (s, _, _) = chamar(&a.estado, patch_preferencias(&pendente, json!({ "tema": "sistema" }))).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _, _) =
        chamar(&a.estado, Request::get("/api/v1/eu/preferencias").body(Body::empty()).unwrap()).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn texto_sai_comprimido_para_quem_aceita_gzip() {
    use std::io::Read as _;
    let a = ambiente();
    a.estado
        .banco
        .escrever_sync(|tx| {
            let u = auth::NovoUsuario {
                login: "direcao.gzip",
                nome: "Pessoa Sintética",
                papel: Papel::Direcao,
                senha: SENHA,
                trocar_senha: false,
            };
            auth::criar_usuario(tx, u, auth::Autor::Nenhum, "teste", None)
        })
        .unwrap();
    let (s, h, _) = chamar(&a.estado, pedido_login("direcao.gzip", SENHA)).await;
    assert_eq!(s, StatusCode::OK);
    let cookie = cookie_de(&h);
    let pedir = |aceita: Option<&'static str>| {
        let mut req = Request::builder().uri("/api/v1/parametros").header(header::COOKIE, cookie.clone());
        if let Some(v) = aceita {
            req = req.header(header::ACCEPT_ENCODING, v);
        }
        rotas(a.estado.clone()).oneshot(req.body(Body::empty()).unwrap())
    };
    let puro = pedir(None).await.unwrap();
    assert!(puro.headers().get(header::CONTENT_ENCODING).is_none());
    let puro = puro.into_body().collect().await.unwrap().to_bytes();

    let gz = pedir(Some("gzip, deflate, br")).await.unwrap();
    assert_eq!(gz.headers().get(header::CONTENT_ENCODING).unwrap(), "gzip");
    let gz = gz.into_body().collect().await.unwrap().to_bytes();
    assert!(gz.len() < puro.len() / 2, "{} de {}", gz.len(), puro.len());
    let mut aberto = Vec::new();
    flate2::read::GzDecoder::new(&gz[..]).read_to_end(&mut aberto).unwrap();
    assert_eq!(aberto, puro.to_vec());
}
