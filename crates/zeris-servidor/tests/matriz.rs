//! Matriz papel × rota (critério de aceite da F0, ADR 0013).
//!
//! Percorre **todas** as operações do contrato OpenAPI e confere o status de cada uma para o
//! anônimo, para cada papel e para quem está com a troca de senha pendente. Falha se o contrato
//! ganhar uma rota sem entrada em [`MATRIZ`] (ou se a matriz citar uma rota que não existe).
//!
//! Cada chamada usa uma sessão nova, aberta direto no banco, e alvos criados na hora: rotas que
//! encerram a sessão ou revogam algo não atrapalham as seguintes.

use std::collections::BTreeSet;
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use zeris_dominio::Papel;
use zeris_servidor::blobs::ArmazemBlobs;
use zeris_servidor::config::Config;
use zeris_servidor::db::Banco;
use zeris_servidor::http::{Estado, rotas};
use zeris_servidor::{auth, contas, foto, migracoes};

const ORIGEM: &str = "http://127.0.0.1:8480";
const SENHA: &str = "senha-sintetica-123";

/// Quem pode chamar a rota.
#[derive(Debug, Clone, Copy)]
enum Acesso {
    /// Qualquer um, sem sessão.
    Publico,
    /// Qualquer sessão válida, mesmo com troca de senha pendente (extrator `Sessao`).
    Sessao,
    /// Sessão válida e sem troca pendente, qualquer papel (extrator `Autenticado`).
    Autenticado,
    /// Só Direção, sem troca pendente.
    Direcao,
}

/// `(método, caminho do contrato, acesso, status de quem pode)`.
const MATRIZ: &[(&str, &str, Acesso, u16)] = &[
    ("get", "/health/ready", Acesso::Publico, 200),
    ("post", "/api/v1/sessao", Acesso::Publico, 200),
    ("delete", "/api/v1/sessao", Acesso::Sessao, 204),
    ("get", "/api/v1/eu", Acesso::Sessao, 200),
    ("post", "/api/v1/eu/senha", Acesso::Sessao, 200),
    ("get", "/api/v1/eu/sessoes", Acesso::Autenticado, 200),
    ("delete", "/api/v1/eu/sessoes/{id}", Acesso::Autenticado, 204),
    ("get", "/api/v1/eu/preferencias", Acesso::Autenticado, 200),
    ("patch", "/api/v1/eu/preferencias", Acesso::Autenticado, 200),
    ("put", "/api/v1/eu/foto", Acesso::Autenticado, 200),
    ("delete", "/api/v1/eu/foto", Acesso::Autenticado, 204),
    ("get", "/api/v1/usuarios/{id}/foto", Acesso::Autenticado, 200),
    ("get", "/api/v1/sistema/protecao", Acesso::Autenticado, 200),
    ("get", "/api/v1/sistema/estado", Acesso::Direcao, 200),
    ("get", "/api/v1/instalacao", Acesso::Publico, 200),
    // Com usuários no banco, a configuração inicial responde 409 para todos (nunca 401/403).
    ("post", "/api/v1/instalacao", Acesso::Publico, 409),
    ("patch", "/api/v1/instalacao", Acesso::Direcao, 200),
    ("post", "/api/v1/convites/consultar", Acesso::Publico, 200),
    ("post", "/api/v1/convites/aceitar", Acesso::Publico, 200),
    ("get", "/api/v1/convites", Acesso::Direcao, 200),
    ("post", "/api/v1/convites", Acesso::Direcao, 200),
    ("delete", "/api/v1/convites/{id}", Acesso::Direcao, 204),
    ("get", "/api/v1/usuarios", Acesso::Direcao, 200),
    ("patch", "/api/v1/usuarios/{id}", Acesso::Direcao, 200),
    ("post", "/api/v1/usuarios/{id}/redefinicao", Acesso::Direcao, 200),
    ("get", "/api/v1/usuarios/{id}/sessoes", Acesso::Direcao, 200),
    ("delete", "/api/v1/usuarios/{id}/sessoes/{sid}", Acesso::Direcao, 204),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Persona {
    Anonimo,
    Direcao,
    Administrativo,
    Consulta,
    /// Direção com troca de senha pendente (conta criada pelo terminal).
    TrocaPendente,
}

const PERSONAS: [Persona; 5] =
    [Persona::Anonimo, Persona::Direcao, Persona::Administrativo, Persona::Consulta, Persona::TrocaPendente];

impl Persona {
    fn login(self) -> Option<&'static str> {
        match self {
            Persona::Anonimo => None,
            Persona::Direcao => Some("direcao"),
            Persona::Administrativo => Some("administrativo"),
            Persona::Consulta => Some("consulta"),
            Persona::TrocaPendente => Some("pendente"),
        }
    }
}

fn esperado(acesso: Acesso, ok: u16, p: Persona) -> u16 {
    match (acesso, p) {
        (Acesso::Publico, _) => ok,
        (_, Persona::Anonimo) => 401,
        (Acesso::Sessao, _) => ok,
        (_, Persona::TrocaPendente) => 403,
        (Acesso::Autenticado, _) => ok,
        (Acesso::Direcao, Persona::Direcao) => ok,
        (Acesso::Direcao, _) => 403,
    }
}

/// Operações do contrato versionado (gerado do código), como `(método, caminho)`.
fn operacoes_do_contrato() -> BTreeSet<(String, String)> {
    let contrato: Value = serde_json::from_str(&zeris_servidor::api::json()).unwrap();
    let mut ops = BTreeSet::new();
    for (caminho, item) in contrato["paths"].as_object().unwrap() {
        for metodo in item.as_object().unwrap().keys() {
            if ["get", "post", "put", "patch", "delete", "head", "options"].contains(&metodo.as_str()) {
                ops.insert((metodo.clone(), caminho.clone()));
            }
        }
    }
    ops
}

#[test]
fn toda_rota_do_contrato_esta_na_matriz() {
    let contrato = operacoes_do_contrato();
    let matriz: BTreeSet<(String, String)> =
        MATRIZ.iter().map(|(m, c, _, _)| (m.to_string(), c.to_string())).collect();
    let sem_entrada: Vec<_> = contrato.difference(&matriz).collect();
    let fantasmas: Vec<_> = matriz.difference(&contrato).collect();
    assert!(sem_entrada.is_empty(), "rotas do contrato sem entrada na matriz papel × rota: {sem_entrada:?}");
    assert!(fantasmas.is_empty(), "a matriz cita rotas que não existem no contrato: {fantasmas:?}");
    assert_eq!(MATRIZ.len(), matriz.len(), "entrada repetida na matriz");
}

struct Ambiente {
    _dir: tempfile::TempDir,
    estado: Estado,
    alvo_id: String,
}

fn ambiente() -> Ambiente {
    let dir = tempfile::tempdir().unwrap();
    let mut config = Config::para_dir(dir.path());
    config.cookie_seguro = false;
    let banco = Banco::abrir(&config.caminho_banco()).unwrap();
    banco.com_conexao_escrita(|c| migracoes::migrar(c, &config.dir_snapshots())).unwrap();
    let alvo_id = banco
        .escrever_sync(|tx| {
            let criar = |login: &str, papel: Papel, trocar_senha: bool| {
                auth::criar_usuario(
                    tx,
                    auth::NovoUsuario { login, nome: "Pessoa Sintética", papel, senha: SENHA, trocar_senha },
                    auth::Autor::Nenhum,
                    "teste",
                    None,
                )
            };
            criar("direcao", Papel::Direcao, false)?;
            criar("administrativo", Papel::Administrativo, false)?;
            criar("consulta", Papel::Consulta, false)?;
            criar("pendente", Papel::Direcao, true)?;
            criar("alvo", Papel::Consulta, false)
        })
        .unwrap();
    let blobs =
        ArmazemBlobs::abrir(&config.dir_blobs(), &config.dir_tmp(), config.limite_upload_bytes).unwrap();
    // O alvo já tem foto, para a leitura responder 200.
    let blob = blobs.gravar(foto::processar(&png_sintetico()).unwrap().as_slice()).unwrap();
    banco.escrever_sync(|tx| foto::definir(tx, &alvo_id, &blob)).unwrap();
    Ambiente { _dir: dir, estado: Estado::novo(banco, blobs, config), alvo_id }
}

/// PNG gerado na hora: um quadrado de uma cor só.
fn png_sintetico() -> Vec<u8> {
    let mut saida = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(8, 8, image::Rgb([30, 120, 130]))
        .write_to(&mut saida, image::ImageFormat::Png)
        .unwrap();
    saida.into_inner()
}

/// Sessão nova para o login, aberta direto no banco: `(cookie, id da sessão)`.
fn sessao_nova(a: &Ambiente, login: &str) -> (String, String) {
    let login = login.to_string();
    let s = a
        .estado
        .banco
        .escrever_sync(move |tx| {
            // A troca pendente é restaurada a cada chamada (a rota de troca de senha a desfaz).
            tx.execute("UPDATE usuario SET trocar_senha = (login = 'pendente') WHERE login = ?1", [&login])?;
            let id = contas::usuario_por_login(tx, &login)?;
            auth::abrir_sessao(tx, &id, "matriz", Duration::from_secs(3600))
        })
        .unwrap();
    (format!("zeris_sessao={}", s.token), s.sessao_id)
}

fn convite_novo(a: &Ambiente) -> contas::LinkGerado {
    a.estado
        .banco
        .escrever_sync(|tx| {
            let autor = contas::usuario_por_login(tx, "direcao")?;
            contas::criar_convite(tx, &autor, "Pessoa Convidada", Papel::Consulta)
        })
        .unwrap()
}

/// Caminho concreto e corpo válido para a operação; `sessao_id` é o da sessão da própria chamada.
fn preparar(a: &Ambiente, metodo: &str, caminho: &str, sessao_id: &str, n: usize) -> (String, Option<Value>) {
    let alvo = &a.alvo_id;
    match (metodo, caminho) {
        ("post", "/api/v1/sessao") => {
            (caminho.into(), Some(json!({ "login": "alvo", "senha": SENHA, "dispositivo": "matriz" })))
        }
        ("post", "/api/v1/eu/senha") => (
            caminho.into(),
            Some(json!({ "senha_atual": SENHA, "senha_nova": format!("senha-nova-{n}-sintetica") })),
        ),
        ("delete", "/api/v1/eu/sessoes/{id}") => (format!("/api/v1/eu/sessoes/{sessao_id}"), None),
        ("patch", "/api/v1/eu/preferencias") => (caminho.into(), Some(json!({ "tema": "claro" }))),
        ("post", "/api/v1/instalacao") => (
            caminho.into(),
            Some(
                json!({ "nome_instituicao": "Instituição Sintética", "nome": "Pessoa Sintética", "login": format!("inst{n}"), "senha": SENHA }),
            ),
        ),
        ("patch", "/api/v1/instalacao") => {
            (caminho.into(), Some(json!({ "nome_instituicao": "Instituição Sintética" })))
        }
        ("post", "/api/v1/convites/consultar") => {
            (caminho.into(), Some(json!({ "token": convite_novo(a).token })))
        }
        ("post", "/api/v1/convites/aceitar") => (
            caminho.into(),
            Some(json!({ "token": convite_novo(a).token, "login": format!("convidada{n}"), "senha": SENHA })),
        ),
        ("post", "/api/v1/convites") => {
            (caminho.into(), Some(json!({ "nome": "Pessoa Convidada", "papel": "consulta" })))
        }
        ("delete", "/api/v1/convites/{id}") => (format!("/api/v1/convites/{}", convite_novo(a).id), None),
        ("patch", "/api/v1/usuarios/{id}") => {
            (format!("/api/v1/usuarios/{alvo}"), Some(json!({ "nome": "Alvo Sintético" })))
        }
        ("post", "/api/v1/usuarios/{id}/redefinicao") => {
            (format!("/api/v1/usuarios/{alvo}/redefinicao"), None)
        }
        ("get", "/api/v1/usuarios/{id}/sessoes") => (format!("/api/v1/usuarios/{alvo}/sessoes"), None),
        ("delete", "/api/v1/usuarios/{id}/sessoes/{sid}") => {
            let (_, sid) = sessao_nova(a, "alvo");
            (format!("/api/v1/usuarios/{alvo}/sessoes/{sid}"), None)
        }
        ("get", "/api/v1/usuarios/{id}/foto") => (format!("/api/v1/usuarios/{alvo}/foto"), None),
        (_, c) if !c.contains('{') => (c.into(), None),
        _ => panic!("a matriz não sabe montar {metodo} {caminho}; acrescente em `preparar`"),
    }
}

#[tokio::test]
async fn cada_papel_recebe_o_status_esperado_em_cada_rota() {
    let a = ambiente();
    let mut divergencias = Vec::new();
    let mut n = 0;
    for &(metodo, caminho, acesso, ok) in MATRIZ {
        for p in PERSONAS {
            n += 1;
            let sessao = p.login().map(|l| sessao_nova(&a, l));
            let sid = sessao.as_ref().map_or_else(|| "sem-sessao".to_string(), |s| s.1.clone());
            let (uri, corpo) = preparar(&a, metodo, caminho, &sid, n);
            let mut req = Request::builder()
                .method(metodo.to_uppercase().as_str())
                .uri(&uri)
                .header(header::ORIGIN, ORIGEM);
            if let Some((cookie, _)) = &sessao {
                req = req.header(header::COOKIE, cookie);
            }
            // A única rota com corpo que não é JSON.
            let imagem = (metodo, caminho) == ("put", "/api/v1/eu/foto");
            let req = match corpo {
                None if imagem => req.body(Body::from(png_sintetico())),
                Some(v) => {
                    req.header(header::CONTENT_TYPE, "application/json").body(Body::from(v.to_string()))
                }
                None => req.body(Body::empty()),
            }
            .unwrap();
            let resp = rotas(a.estado.clone()).oneshot(req).await.unwrap();
            let status = resp.status();
            let esperado = esperado(acesso, ok, p);
            if status != StatusCode::from_u16(esperado).unwrap() {
                let bytes = resp.into_body().collect().await.unwrap().to_bytes();
                divergencias.push(format!(
                    "{metodo} {caminho} como {p:?}: esperado {esperado}, veio {} {}",
                    status.as_u16(),
                    String::from_utf8_lossy(&bytes)
                ));
            }
        }
    }
    assert!(divergencias.is_empty(), "matriz papel × rota divergente:\n{}", divergencias.join("\n"));
}
