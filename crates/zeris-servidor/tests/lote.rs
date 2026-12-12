//! Alteração em lote, exportação e mesclar pessoas (F1, fatia 4b), pela API, com os casos de
//! borda da especificação. Só dados sintéticos.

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

    async fn pedir(
        &self,
        login: &str,
        metodo: &str,
        caminho: &str,
        corpo: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut req = Request::builder()
            .method(metodo)
            .uri(caminho)
            .header(header::ORIGIN, ORIGEM)
            .header(header::COOKIE, self.cookie(login))
            .header("idempotency-key", format!("chave-{}", relogio::novo_id()));
        if corpo.is_some() {
            req = req.header(header::CONTENT_TYPE, "application/json");
        }
        let req = req.body(corpo.map(|v| Body::from(v.to_string())).unwrap_or_else(Body::empty)).unwrap();
        let resp = rotas(self.estado.clone()).oneshot(req).await.unwrap();
        let status = resp.status();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    async fn ok(&self, login: &str, metodo: &str, caminho: &str, corpo: Option<Value>) -> Value {
        let (s, v) = self.pedir(login, metodo, caminho, corpo).await;
        assert!(s.is_success(), "{metodo} {caminho}: {s} {v}");
        v
    }

    async fn equipe(&self, codigo: &str, turno: &str, ancora: &str) -> String {
        let (inicio, fim) = if turno == "D" { ("07:00", "19:00") } else { ("19:00", "07:00") };
        let e = self
            .ok(
                "direcao",
                "POST",
                "/api/v1/equipes",
                Some(json!({ "codigo": codigo, "turno": turno, "hora_inicio": inicio, "hora_fim": fim, "ancora": ancora })),
            )
            .await;
        e["id"].as_str().unwrap().into()
    }

    /// Pessoa com vínculo informal desde `inicio`, cargo e expediente: `(pessoa, vínculo)`.
    async fn pessoa(&self, nome: &str, inicio: &str, telefone: &str) -> (String, String) {
        let c = self
            .ok(
                "administrativo",
                "POST",
                "/api/v1/pessoas",
                Some(json!({ "nome": nome, "tipo": "informal", "inicio": inicio, "cargo_id": self.cargo,
                             "tipo_escala": "expediente_5x2", "telefone": telefone })),
            )
            .await;
        (c["id"].as_str().unwrap().into(), c["vinculo_id"].as_str().unwrap().into())
    }

    async fn desligar(&self, vinculo: &str, data: &str) {
        self.ok(
            "administrativo",
            "POST",
            &format!("/api/v1/vinculos/{vinculo}/desligar"),
            Some(json!({ "data": data, "motivo": "fim do contrato (fictício)" })),
        )
        .await;
    }

    async fn bruto(&self, login: &str, caminho: &str) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
        let req = Request::builder()
            .method("GET")
            .uri(caminho)
            .header(header::ORIGIN, ORIGEM)
            .header(header::COOKIE, self.cookie(login))
            .body(Body::empty())
            .unwrap();
        let resp = rotas(self.estado.clone()).oneshot(req).await.unwrap();
        let (status, cab) = (resp.status(), resp.headers().clone());
        (status, cab, resp.into_body().collect().await.unwrap().to_bytes().to_vec())
    }

    async fn acessos_exportacao(&self) -> i64 {
        self.estado
            .banco
            .ler(|c| {
                Ok(c.query_row("SELECT count(*) FROM acesso_sensivel WHERE tipo = 'exportacao'", [], |r| {
                    r.get(0)
                })?)
            })
            .await
            .unwrap()
    }
}

fn quadro_tem(q: &Value, equipe: &str, vinculo: &str) -> bool {
    q["equipes"].as_array().unwrap().iter().any(|e| {
        e["equipe_id"] == equipe
            && e["membros"].as_array().unwrap().iter().any(|m| m["vinculo_id"] == vinculo)
    })
}

#[tokio::test]
async fn lote_com_previa_conflito_por_item_e_desfazer() {
    let a = ambiente();
    let pl1 = a.equipe("LT1", "D", "2026-11-02").await;
    let (_, v1) = a.pessoa("Lote Um", "2026-11-02", "(00) 0000-0031").await;
    let (_, v2) = a.pessoa("Lote Dois", "2026-11-02", "(00) 0000-0032").await;
    let (_, v3) = a.pessoa("Lote Tres", "2026-11-02", "(00) 0000-0033").await;
    a.desligar(&v3, "2026-11-10").await;

    let alteracao = json!({ "campo": "escala", "valor": { "tipo": "plantao_12x36", "equipe_id": pl1 },
                            "vigencia": { "a_partir_de": "2026-11-20", "tipo": "mudanca" } });
    let previa = a
        .ok(
            "administrativo",
            "POST",
            "/api/v1/lotes/previa",
            Some(json!({ "alteracao": alteracao, "alvos": [v1, v2, v3] })),
        )
        .await;
    assert_eq!(previa["mudam"], 2, "{previa}");
    let item =
        |id: &str| previa["itens"].as_array().unwrap().iter().find(|i| i["id"] == id).cloned().unwrap();
    assert_eq!(item(&v1)["muda"], true);
    assert!(item(&v1)["novo"].as_str().unwrap().contains("LT1"), "{}", item(&v1));
    assert!(item(&v3)["erro"].is_string(), "desligado antes da data: {}", item(&v3));
    assert!(item(&v3)["avisos"].as_array().unwrap().contains(&json!("desligado")));
    // Nada gravado na prévia.
    let q = a.ok("consulta", "GET", "/api/v1/quadro?em=2026-11-25", None).await;
    assert!(!quadro_tem(&q, &pl1, &v1));

    // V2 muda por outra via entre a prévia e a aplicação: só ele volta 409.
    a.ok("administrativo", "POST", &format!("/api/v1/vinculos/{v2}/escala"),
        Some(json!({ "valor": { "tipo": "jornada_programada" }, "a_partir_de": "2026-11-15", "tipo": "mudanca" }))).await;
    let itens: Vec<Value> =
        [&v1, &v2, &v3].iter().map(|v| json!({ "id": v, "versao": item(v)["versao"] })).collect();
    let r = a
        .ok(
            "administrativo",
            "POST",
            "/api/v1/lotes",
            Some(json!({ "alteracao": alteracao, "itens": itens })),
        )
        .await;
    assert_eq!(r["gravados"], 1, "{r}");
    let res = |id: &str| r["itens"].as_array().unwrap().iter().find(|i| i["id"] == id).cloned().unwrap();
    assert_eq!(res(&v1)["situacao"], "gravado");
    assert_eq!((res(&v2)["situacao"].clone(), res(&v2)["status"].clone()), (json!("conflito"), json!(409)));
    assert_eq!(res(&v3)["situacao"], "invalido");
    let q = a.ok("consulta", "GET", "/api/v1/quadro?em=2026-11-25", None).await;
    assert!(quadro_tem(&q, &pl1, &v1));

    // Desfazer sem edição posterior: volta.
    let lote = r["lote_id"].as_str().unwrap().to_string();
    a.ok("administrativo", "POST", &format!("/api/v1/lotes/{lote}/desfazer"), None).await;
    let q = a.ok("consulta", "GET", "/api/v1/quadro?em=2026-11-25", None).await;
    assert!(!quadro_tem(&q, &pl1, &v1));
    // Desfazer de novo: recusado (já desfeito).
    let (s, _) = a.pedir("administrativo", "POST", &format!("/api/v1/lotes/{lote}/desfazer"), None).await;
    assert_eq!(s, StatusCode::CONFLICT);
}

#[tokio::test]
async fn desfazer_recusa_depois_de_edicao_posterior_e_campos_fora_do_lote() {
    let a = ambiente();
    let (p1, _) = a.pessoa("Apelido Um", "2026-11-02", "(00) 0000-0041").await;
    let (p2, _) = a.pessoa("Apelido Dois", "2026-11-02", "(00) 0000-0042").await;
    let alteracao = json!({ "campo": "pessoa", "nome": "nacionalidade", "valor": "Brasileira" });
    let previa = a
        .ok(
            "administrativo",
            "POST",
            "/api/v1/lotes/previa",
            Some(json!({ "alteracao": alteracao, "alvos": [p1, p2] })),
        )
        .await;
    let itens: Vec<Value> = previa["itens"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| json!({ "id": i["id"], "versao": i["versao"] }))
        .collect();
    let r = a
        .ok(
            "administrativo",
            "POST",
            "/api/v1/lotes",
            Some(json!({ "alteracao": alteracao, "itens": itens })),
        )
        .await;
    assert_eq!(r["gravados"], 2);
    // Alguém corrige a nacionalidade de uma delas depois do lote.
    let perfil = a.ok("direcao", "GET", &format!("/api/v1/pessoas/{p2}"), None).await;
    a.ok(
        "direcao",
        "PATCH",
        &format!("/api/v1/pessoas/{p2}"),
        Some(json!({ "campo": "nacionalidade", "valor": "Portuguesa", "versao": perfil["versao"] })),
    )
    .await;
    let (s, v) = a
        .pedir(
            "administrativo",
            "POST",
            &format!("/api/v1/lotes/{}/desfazer", r["lote_id"].as_str().unwrap()),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "{v}");
    assert!(v.to_string().contains("Apelido Dois"), "{v}");

    // CPF e bancário não entram em lote; Consulta não altera.
    for campo in ["cpf", "banco", "nome"] {
        let (s, _) = a
            .pedir(
                "direcao",
                "POST",
                "/api/v1/lotes/previa",
                Some(
                    json!({ "alteracao": { "campo": "pessoa", "nome": campo, "valor": "x" }, "alvos": [p1] }),
                ),
            )
            .await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{campo}");
    }
    let (s, _) = a
        .pedir(
            "consulta",
            "POST",
            "/api/v1/lotes/previa",
            Some(json!({ "alteracao": alteracao, "alvos": [p1] })),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn exportacao_neutraliza_formulas_e_registra_colunas_sensiveis() {
    let a = ambiente();
    a.pessoa("=HIPERLINK(\"http://exemplo.invalid\")", "2026-11-02", "(00) 0000-0051").await;
    let (s, cab, corpo) = a.bruto("consulta", "/api/v1/pessoas/exportar?formato=csv").await;
    assert_eq!(s, StatusCode::OK);
    assert!(cab[header::CONTENT_DISPOSITION].to_str().unwrap().contains(".csv"));
    let texto = String::from_utf8(corpo).unwrap();
    assert!(texto.contains("'=HIPERLINK"), "{texto}");
    assert!(!texto.contains(";=HIPERLINK"), "{texto}");

    // Coluna sensível: só marcada, e o acesso fica registrado.
    let (s, _, _) = a.bruto("direcao", "/api/v1/pessoas/exportar?coluna=nome&coluna=nascimento").await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, _, _) =
        a.bruto("consulta", "/api/v1/pessoas/exportar?coluna=nome&coluna=nascimento&sensiveis=true").await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(a.acessos_exportacao().await, 0);
    let (s, _, corpo) = a
        .bruto(
            "direcao",
            "/api/v1/pessoas/exportar?formato=xlsx&coluna=nome&coluna=nascimento&sensiveis=true",
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(&corpo[..2], b"PK", "XLSX é um zip");
    assert_eq!(a.acessos_exportacao().await, 1);
}

#[tokio::test]
async fn mesclar_pessoas_com_previa_lapide_e_redirecionamento() {
    let a = ambiente();
    let (antiga, va) = a.pessoa("Mescla Exemplo da Silva", "2025-01-06", "(00) 0000-0061").await;
    a.desligar(&va, "2025-12-31").await;
    let (nova, _) = a.pessoa("Mescla Exemplo Silva", "2026-11-02", "(00) 0000-0062").await;
    let (sobreposta, _) = a.pessoa("Mescla Sobreposta", "2026-11-02", "(00) 0000-0063").await;

    let pedido = json!({ "sobrevivente_id": nova, "duplicada_id": antiga });
    let (s, _) =
        a.pedir("administrativo", "POST", "/api/v1/pessoas/mesclar/previa", Some(pedido.clone())).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "Administrativo não mescla");
    let previa = a.ok("direcao", "POST", "/api/v1/pessoas/mesclar/previa", Some(pedido)).await;
    assert_eq!(previa["bloqueio"], Value::Null, "{previa}");
    assert_eq!(previa["mover"]["vinculos"], 1);
    let nome = previa["campos"].as_array().unwrap().iter().find(|c| c["campo"] == "nome").cloned().unwrap();
    assert_eq!(nome["padrao"], "sobrevivente");

    let corpo = json!({ "sobrevivente_id": nova, "duplicada_id": antiga, "motivo": "cadastro duplicado (teste)",
        "escolhas": [{ "campo": "telefone", "lado": "duplicada" }],
        "versao_sobrevivente": previa["sobrevivente"]["versao"], "versao_duplicada": previa["duplicada"]["versao"] });
    let (s, _) = a.pedir("administrativo", "POST", "/api/v1/pessoas/mesclar", Some(corpo.clone())).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    a.ok("direcao", "POST", "/api/v1/pessoas/mesclar", Some(corpo)).await;

    // A lápide leva à sobrevivente, que ficou com os dois vínculos e o telefone escolhido.
    let (s, cab, _) = a.bruto("consulta", &format!("/api/v1/pessoas/{antiga}")).await;
    assert_eq!(s, StatusCode::PERMANENT_REDIRECT);
    assert_eq!(cab[header::LOCATION], format!("/api/v1/pessoas/{nova}").as_str());
    let p = a.ok("direcao", "GET", &format!("/api/v1/pessoas/{nova}"), None).await;
    assert_eq!(p["vinculos"].as_array().unwrap().len(), 2, "{p}");
    assert!(p.to_string().contains("(00) 0000-0061"), "telefone da duplicada");
    // O histórico da sobrevivente mostra a mescla com o nome do cadastro absorvido.
    let ev = p["historico"].as_array().unwrap().iter().find(|e| e["campo"] == "mescla").cloned().unwrap();
    assert_eq!(ev["depois"], "Mescla Exemplo da Silva");
    let lista = a.ok("consulta", "GET", "/api/v1/pessoas?visao=todos", None).await;
    assert!(!lista.as_array().unwrap().iter().any(|l| l["id"] == antiga.as_str()));

    // Vínculos sobrepostos no tempo: recusa.
    let previa = a
        .ok(
            "direcao",
            "POST",
            "/api/v1/pessoas/mesclar/previa",
            Some(json!({ "sobrevivente_id": nova, "duplicada_id": sobreposta })),
        )
        .await;
    assert!(previa["bloqueio"].is_string());
    let (s, v) = a
        .pedir(
            "direcao",
            "POST",
            "/api/v1/pessoas/mesclar",
            Some(json!({ "sobrevivente_id": nova, "duplicada_id": sobreposta,
            "motivo": "teste", "versao_sobrevivente": previa["sobrevivente"]["versao"],
            "versao_duplicada": previa["duplicada"]["versao"] })),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(v["erro"], "vinculos_sobrepostos", "{v}");
}
