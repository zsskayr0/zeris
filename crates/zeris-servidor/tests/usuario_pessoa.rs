//! Usuário vinculado a uma pessoa (F2), pela API. Só dados sintéticos.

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
use zeris_servidor::{auth, cadastros, contas, migracoes, relogio};

const ORIGEM: &str = "http://127.0.0.1:8480";

struct Ambiente {
    _dir: tempfile::TempDir,
    estado: Estado,
    cargo: String,
}

fn ambiente() -> Ambiente {
    let dir = tempfile::tempdir().unwrap();
    let mut config = Config::para_dir(dir.path());
    config.cookie_seguro = false;
    let banco = Banco::abrir(&config.caminho_banco()).unwrap();
    banco.com_conexao_escrita(|c| migracoes::migrar(c, &config.dir_snapshots())).unwrap();
    banco
        .escrever_sync(|tx| {
            for (login, papel) in [
                ("direcao", Papel::Direcao),
                ("administrativo", Papel::Administrativo),
                ("consulta", Papel::Consulta),
            ] {
                auth::criar_usuario(
                    tx,
                    auth::NovoUsuario {
                        login,
                        nome: "Pessoa Sintética",
                        papel,
                        senha: "senha-sintetica-123",
                        trocar_senha: false,
                    },
                    auth::Autor::Nenhum,
                    "teste",
                    None,
                )?;
            }
            Ok(())
        })
        .unwrap();
    let cargo = banco
        .escrever_sync(|tx| {
            let d = contas::usuario_por_login(tx, "direcao")?;
            cadastros::criar_cargo(
                tx,
                &d,
                &serde_json::from_value(json!({ "nome": "Cargo Exemplo" })).unwrap(),
            )
        })
        .unwrap();
    let blobs =
        ArmazemBlobs::abrir(&config.dir_blobs(), &config.dir_tmp(), config.limite_upload_bytes).unwrap();
    Ambiente { _dir: dir, estado: Estado::novo(banco, blobs, config), cargo }
}

impl Ambiente {
    fn cookie(&self, login: &str) -> String {
        let login = login.to_string();
        let s = self
            .estado
            .banco
            .escrever_sync(move |tx| {
                let id = contas::usuario_por_login(tx, &login)?;
                auth::abrir_sessao(tx, &id, "teste", Duration::from_secs(3600))
            })
            .unwrap();
        format!("zeris_sessao={}", s.token)
    }

    async fn bruto(
        &self,
        login: &str,
        metodo: &str,
        caminho: &str,
        corpo: Option<Body>,
        json: bool,
    ) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
        let mut req = Request::builder()
            .method(metodo)
            .uri(caminho)
            .header(header::ORIGIN, ORIGEM)
            .header(header::COOKIE, self.cookie(login))
            .header("idempotency-key", format!("chave-{}", relogio::novo_id()));
        if json {
            req = req.header(header::CONTENT_TYPE, "application/json");
        }
        let req = req.body(corpo.unwrap_or_else(Body::empty)).unwrap();
        let resp = rotas(self.estado.clone()).oneshot(req).await.unwrap();
        let (status, cab) = (resp.status(), resp.headers().clone());
        (status, cab, resp.into_body().collect().await.unwrap().to_bytes().to_vec())
    }

    async fn pedir(
        &self,
        login: &str,
        metodo: &str,
        caminho: &str,
        corpo: Option<Value>,
    ) -> (StatusCode, Value) {
        let json = corpo.is_some();
        let (s, _, b) =
            self.bruto(login, metodo, caminho, corpo.map(|v| Body::from(v.to_string())), json).await;
        (s, serde_json::from_slice(&b).unwrap_or(Value::Null))
    }

    async fn ok(&self, login: &str, metodo: &str, caminho: &str, corpo: Option<Value>) -> Value {
        let (s, v) = self.pedir(login, metodo, caminho, corpo).await;
        assert!(s.is_success(), "{metodo} {caminho}: {s} {v}");
        v
    }

    /// Pessoa informal desde 2026-01-05: `(pessoa, vínculo)`.
    async fn pessoa(&self, nome: &str, inicio: &str) -> (String, String) {
        let c = self
            .ok(
                "administrativo",
                "POST",
                "/api/v1/pessoas",
                Some(json!({ "nome": nome, "tipo": "informal", "inicio": inicio, "cargo_id": self.cargo })),
            )
            .await;
        (c["id"].as_str().unwrap().into(), c["vinculo_id"].as_str().unwrap().into())
    }

    async fn usuario(&self, login: &str) -> Value {
        let us = self.ok("direcao", "GET", "/api/v1/usuarios", None).await;
        us.as_array().unwrap().iter().find(|u| u["login"] == login).cloned().unwrap()
    }

    fn contar(&self, sql: &'static str) -> i64 {
        self.estado.banco.ler_sync(move |c| Ok(c.query_row(sql, [], |r| r.get(0))?)).unwrap()
    }
}

#[tokio::test]
async fn usuario_vinculado_a_pessoa() {
    let a = ambiente();
    let (p, vinculo) = a.pessoa("Diretora Pessoa Exemplo", "2026-01-05").await;
    let adm = a.usuario("administrativo").await["id"].as_str().unwrap().to_string();
    let caminho = format!("/api/v1/usuarios/{adm}/pessoa");

    // Só a Direção vincula.
    let (s, _) = a.pedir("administrativo", "PUT", &caminho, Some(json!({ "pessoa_id": p }))).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let u = a.ok("direcao", "PUT", &caminho, Some(json!({ "pessoa_id": p }))).await;
    assert_eq!(u["pessoa"]["nome"], "Diretora Pessoa Exemplo");
    assert_eq!(u["pessoa_desligada"], false);

    // /eu traz a pessoa; o perfil da pessoa traz o usuário.
    let eu = a.ok("administrativo", "GET", "/api/v1/eu", None).await;
    assert_eq!(eu["pessoa"]["id"], p.as_str());
    let perfil = a.ok("consulta", "GET", &format!("/api/v1/pessoas/{p}"), None).await;
    assert_eq!(perfil["usuario"]["login"], "administrativo");
    assert_eq!(perfil["usuario"]["ativo"], true);

    // Uma pessoa, no máximo um usuário.
    let cons = a.usuario("consulta").await["id"].as_str().unwrap().to_string();
    let (s, v) = a
        .pedir("direcao", "PUT", &format!("/api/v1/usuarios/{cons}/pessoa"), Some(json!({ "pessoa_id": p })))
        .await;
    assert_eq!((s, v["erro"].as_str()), (StatusCode::CONFLICT, Some("pessoa_com_usuario")), "{v}");

    // Desligar a pessoa não desativa o usuário: só avisa a Direção.
    a.ok(
        "administrativo",
        "POST",
        &format!("/api/v1/vinculos/{vinculo}/desligar"),
        Some(json!({ "data": "2026-02-27", "motivo": "fim do contrato (fictício)" })),
    )
    .await;
    let u = a.usuario("administrativo").await;
    assert_eq!((u["ativo"].as_bool(), u["pessoa_desligada"].as_bool()), (Some(true), Some(true)), "{u}");

    // Reversível e auditado.
    let u = a.ok("direcao", "PUT", &caminho, Some(json!({ "pessoa_id": null }))).await;
    assert!(u["pessoa"].is_null());
    assert_eq!(
        a.contar("SELECT count(*) FROM auditoria WHERE entidade = 'usuario' AND json_extract(depois, '$.pessoa_id') IS NOT NULL"),
        1
    );
    assert!(a.ok("consulta", "GET", &format!("/api/v1/pessoas/{p}"), None).await["usuario"].is_null());
    let (s, _) = a.pedir("direcao", "PUT", &caminho, Some(json!({ "pessoa_id": "inexistente" }))).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn mesclar_duas_pessoas_com_usuario_e_recusado() {
    let a = ambiente();
    let (p1, v1) = a.pessoa("Usuario Duplicado Exemplo", "2025-01-06").await;
    a.ok(
        "administrativo",
        "POST",
        &format!("/api/v1/vinculos/{v1}/desligar"),
        Some(json!({ "data": "2025-06-30", "motivo": "fim (fictício)" })),
    )
    .await;
    let (p2, _) = a.pessoa("Usuario Duplicado Exemplo Silva", "2026-01-05").await;
    for (login, p) in [("administrativo", &p1), ("consulta", &p2)] {
        let id = a.usuario(login).await["id"].as_str().unwrap().to_string();
        a.ok("direcao", "PUT", &format!("/api/v1/usuarios/{id}/pessoa"), Some(json!({ "pessoa_id": p })))
            .await;
    }
    let previa = a
        .ok(
            "direcao",
            "POST",
            "/api/v1/pessoas/mesclar/previa",
            Some(json!({ "sobrevivente_id": p2, "duplicada_id": p1 })),
        )
        .await;
    assert!(previa["bloqueio"].as_str().unwrap().contains("têm usuário"), "{previa}");
}
