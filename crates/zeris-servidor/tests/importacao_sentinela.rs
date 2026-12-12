//! Importação do Sentinela (F2, fatia 1b) pela API, com um XLSX sintético gerado na hora
//! (ADR 0016: a planilha real nunca entra em teste).

use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use time::{Date, Month};
use tower::ServiceExt;
use zeris_dominio::Papel;
use zeris_servidor::blobs::ArmazemBlobs;
use zeris_servidor::config::Config;
use zeris_servidor::db::Banco;
use zeris_servidor::http::{Estado, rotas};
use zeris_servidor::{auth, cadastros, contas, migracoes, relogio, sentinela};

const ORIGEM: &str = "http://127.0.0.1:8480";
const FALTA: &str = "01a25104-d198-7018-8018-000000000018";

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
    let cargo = banco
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

    async fn pedir_corpo(
        &self,
        login: &str,
        metodo: &str,
        caminho: &str,
        corpo: Body,
        json: bool,
    ) -> (StatusCode, Value) {
        let mut req = Request::builder()
            .method(metodo)
            .uri(caminho)
            .header(header::ORIGIN, ORIGEM)
            .header(header::COOKIE, self.cookie(login))
            .header("idempotency-key", format!("chave-{}", relogio::novo_id()));
        if json {
            req = req.header(header::CONTENT_TYPE, "application/json");
        }
        let resp = rotas(self.estado.clone()).oneshot(req.body(corpo).unwrap()).await.unwrap();
        let status = resp.status();
        let b = resp.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&b).unwrap_or(Value::Null))
    }

    async fn pedir(
        &self,
        login: &str,
        metodo: &str,
        caminho: &str,
        corpo: Option<Value>,
    ) -> (StatusCode, Value) {
        match corpo {
            Some(v) => self.pedir_corpo(login, metodo, caminho, Body::from(v.to_string()), true).await,
            None => self.pedir_corpo(login, metodo, caminho, Body::empty(), false).await,
        }
    }

    async fn ok(&self, metodo: &str, caminho: &str, corpo: Option<Value>) -> Value {
        let (s, v) = self.pedir("direcao", metodo, caminho, corpo).await;
        assert!(s.is_success(), "{metodo} {caminho}: {s} {v}");
        v
    }

    async fn pedir_texto(&self, caminho: &str) -> (StatusCode, String) {
        let req = Request::builder()
            .uri(caminho)
            .header(header::COOKIE, self.cookie("direcao"))
            .body(Body::empty())
            .unwrap();
        let resp = rotas(self.estado.clone()).oneshot(req).await.unwrap();
        let status = resp.status();
        let b = resp.into_body().collect().await.unwrap().to_bytes();
        (status, String::from_utf8_lossy(&b).into_owned())
    }

    async fn enviar(&self, xlsx: Vec<u8>) -> (StatusCode, Value) {
        self.pedir_corpo(
            "direcao",
            "POST",
            "/api/v1/importacoes/sentinela?nome=eventos.xlsx",
            Body::from(xlsx),
            false,
        )
        .await
    }

    /// Pessoa informal com vínculo desde `inicio`.
    async fn pessoa(&self, nome: &str, inicio: &str) -> String {
        let v = self
            .ok(
                "POST",
                "/api/v1/pessoas",
                Some(json!({ "nome": nome, "tipo": "informal", "inicio": inicio, "cargo_id": self.cargo })),
            )
            .await;
        v["id"].as_str().unwrap().into()
    }

    fn contar(&self, sql: &str) -> i64 {
        let sql = sql.to_string();
        self.estado.banco.ler_sync(move |c| Ok(c.query_row(&sql, [], |r| r.get(0))?)).unwrap()
    }
}

fn outubro() -> Date {
    Date::from_calendar_date(2025, Month::October, 1).unwrap()
}

/// Arquivo padrão: Ana e Bruno (5 tipos cada), uma duplicata exata, uma linha sem tipo, um nome
/// desconhecido, uma linha sem data e dois extras de uma externa (um com "Pago" = 1).
fn planilha() -> Vec<u8> {
    sentinela::planilha_sintetica(&["Ana Exemplo", "Bruno Exemplo"], &["Externa Exemplo"], outubro()).unwrap()
}

fn linhas_com<'a>(v: &'a Value, situacao: &str) -> Vec<&'a Value> {
    v["linhas"].as_array().unwrap().iter().filter(|l| l["situacao"] == situacao).collect()
}

#[tokio::test]
async fn fluxo_completo_com_decisoes_hipotese_do_pago_e_reimportacao() {
    let a = ambiente();
    a.pessoa("Ana Exemplo", "2025-01-01").await;
    a.pessoa("Bruno Exemplo", "2025-01-01").await;

    // Enviar: lote novo, analisado, nada gravado em ocorrência.
    let (s, v) = a.enviar(planilha()).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let id = v["id"].as_str().unwrap().to_string();
    let r = &v["resumo"];
    assert_eq!(r["total"], 16, "{r}");
    assert_eq!(r["erros"], 1, "linha sem data");
    assert_eq!(r["ignoradas"], 1, "duplicata exata: ignorada por padrão");
    assert_eq!(r["pendentes"], 4, "sem tipo, nome desconhecido e os dois extras da externa");
    assert_eq!(r["novas"], 10);
    assert_eq!(v["pode_aplicar"], false);
    assert_eq!(v["pendencias"]["nomes"], 2, "{}", v["pendencias"]);
    assert_eq!(v["pendencias"]["sem_tipo"], 1);
    assert_eq!(v["periodo"]["inicio"], "2025-10-01");
    assert_eq!(v["abas"].as_array().unwrap().len(), 2);
    assert_eq!(v["criado_por"], "Pessoa Sintética");
    assert_eq!(a.contar("SELECT count(*) FROM ocorrencia"), 0);
    // D7: os três "Atestado…" viram o tipo Atestado; Check é ignorado (não aparece em lugar nenhum).
    let atestados: u64 = v["por_tipo"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["tipo_nome"] == "Atestado")
        .map(|t| t["novas"].as_u64().unwrap())
        .sum();
    assert_eq!(atestados, 6);
    let nomes = v["nomes"].as_array().unwrap();
    let desconhecido = nomes.iter().find(|n| n["nome"] == "Pessoa Desconhecida Exemplo").unwrap();
    assert_eq!(desconhecido["situacao"], "sem_correspondencia");
    let externa = nomes.iter().find(|n| n["nome"] == "Externa Exemplo").unwrap();
    assert_eq!(externa["situacao"], "sem_correspondencia");
    let sem_tipo =
        linhas_com(&v, "pendente").into_iter().find(|l| l["pendencia"] == "sem_tipo").unwrap().clone();

    // Mesmo arquivo de novo: reabre o mesmo lote.
    let (s, v2) = a.enviar(planilha()).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v2["id"], id.as_str());

    // Aplicar com pendência: 409.
    let caminho = format!("/api/v1/importacoes/{id}");
    let (s, e) =
        a.pedir("direcao", "POST", &format!("{caminho}/aplicar"), Some(json!({ "versao": 1 }))).await;
    assert_eq!((s, e["erro"].as_str()), (StatusCode::CONFLICT, Some("importacao_pendente")), "{e}");

    // Externo sem PIX: recusado (D31).
    let (s, _) = a
        .pedir(
            "direcao",
            "PUT",
            &format!("{caminho}/decisoes"),
            Some(json!({ "versao": 1, "nomes": [{ "nome_busca": externa["nome_busca"], "acao": "externo", "telefone": "(00) 0000-0001" }] })),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    let v = a
        .ok(
            "PUT",
            &format!("{caminho}/decisoes"),
            Some(json!({
                "versao": 1,
                "nomes": [
                    { "nome_busca": desconhecido["nome_busca"], "acao": "ignorar" },
                    { "nome_busca": externa["nome_busca"], "acao": "externo", "telefone": "(00) 0000-0001", "pix_chave": "pix-sintetico" },
                ],
                "linhas": [{ "n": sem_tipo["n"], "tipo_id": FALTA }],
            })),
        )
        .await;
    assert_eq!(v["resumo"]["pendentes"], 0, "{}", v["resumo"]);
    assert_eq!(v["resumo"]["novas"], 13);
    assert_eq!(v["resumo"]["pago_sem_data"], 1);
    assert_eq!(v["resumo"]["externos_a_criar"], 1);
    assert_eq!(v["hipoteses"].as_array().unwrap().len(), 1);
    assert_eq!(v["pode_aplicar"], true);

    // Versão velha: 409.
    let (s, _) =
        a.pedir("direcao", "POST", &format!("{caminho}/aplicar"), Some(json!({ "versao": 1 }))).await;
    assert_eq!(s, StatusCode::CONFLICT);
    // Hipótese do "Pago" sem resposta: 422.
    let (s, e) =
        a.pedir("direcao", "POST", &format!("{caminho}/aplicar"), Some(json!({ "versao": 2 }))).await;
    assert_eq!((s, e["erro"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("confirmar_pago")), "{e}");

    let v = a
        .ok("POST", &format!("{caminho}/aplicar"), Some(json!({ "versao": 2, "pago_sem_data": true })))
        .await;
    assert_eq!(v["estado"], "aplicado");
    assert_eq!(v["resumo"]["importadas"], 13);
    assert_eq!(a.contar("SELECT count(*) FROM ocorrencia WHERE origem = 'legado_planilha'"), 13);
    assert_eq!(a.contar("SELECT count(*) FROM ocorrencia_legado WHERE pago = 1"), 1);
    assert_eq!(a.contar("SELECT count(*) FROM ocorrencia_legado WHERE pago = 0"), 1);
    assert_eq!(a.contar("SELECT count(*) FROM ocorrencia_extra"), 0, "legado não inventa valor de extra");
    assert_eq!(a.contar("SELECT count(*) FROM pessoa WHERE nome = 'Externa Exemplo'"), 1);
    assert_eq!(
        a.contar("SELECT count(*) FROM ocorrencia WHERE dias_derivados_em IS NULL"),
        0,
        "dias derivados"
    );
    assert_eq!(
        a.contar(&format!(
            "SELECT count(*) FROM auditoria WHERE entidade = 'ocorrencia' AND lote_id = '{id}' AND origem = 'importacao:{id}'"
        )),
        13
    );
    assert!(std::fs::read_dir(a.estado.config.dir_snapshots()).unwrap().count() >= 1, "snapshot antes");

    // A grade mostra a origem e o legado.
    let g = a.ok("GET", "/api/v1/ocorrencias?competencia=2025-10&por_pagina=100", None).await;
    let item = g["itens"].as_array().unwrap().iter().find(|i| i["legado"]["pago"] == true).unwrap();
    assert_eq!(item["origem"], "legado_planilha");
    assert_eq!(item["legado"]["equipe"], "PL1D");
    assert_eq!(item["extra"], Value::Null);

    // Aplicada, não aceita mais decisão nem nova aplicação.
    let (s, e) =
        a.pedir("direcao", "PUT", &format!("{caminho}/decisoes"), Some(json!({ "versao": 3 }))).await;
    assert_eq!((s, e["erro"].as_str()), (StatusCode::CONFLICT, Some("importacao_encerrada")));

    // Uma versão nova do arquivo (com uma linha a mais) mostra o que já entrou como igual.
    let maior = sentinela::planilha_sintetica(
        &["Ana Exemplo", "Bruno Exemplo", "Ana Exemplo"],
        &["Externa Exemplo"],
        outubro(),
    )
    .unwrap();
    let (s, v) = a.enviar(maior).await;
    assert_eq!(s, StatusCode::CREATED);
    assert_ne!(v["id"], id.as_str());
    assert_eq!(v["resumo"]["iguais"], 13, "as 13 aplicadas voltam como iguais: {}", v["resumo"]);
    assert_eq!(v["resumo"]["novas"], 5, "só as linhas da terceira pessoa");
    let novo = v["id"].as_str().unwrap();

    // Cancelar libera o arquivo; listar mostra as duas.
    a.ok("POST", &format!("/api/v1/importacoes/{novo}/cancelar"), None).await;
    let lista = a.ok("GET", "/api/v1/importacoes", None).await;
    assert_eq!(lista.as_array().unwrap().len(), 2);
    let abertos = a.ok("GET", "/api/v1/importacoes?abertos=true", None).await;
    assert_eq!(abertos.as_array().unwrap().len(), 0);
    let (s, csv) = a.pedir_texto(&format!("{caminho}/relatorio.csv")).await;
    assert_eq!(s, StatusCode::OK);
    assert!(csv.lines().count() > 16 && csv.contains("importada"), "{csv}");

    // Desfazer a importação pelo lote: exclui as ocorrências criadas.
    a.ok("POST", &format!("/api/v1/lotes/{id}/desfazer"), None).await;
    assert_eq!(
        a.contar("SELECT count(*) FROM ocorrencia WHERE origem = 'legado_planilha' AND excluida_em IS NULL"),
        0
    );
    let v = a.ok("GET", &caminho, None).await;
    assert_eq!(v["estado"], "cancelado", "desfeita, a importação volta a cancelada");
    // E o mesmo arquivo pode ser enviado de novo (lote novo).
    let (s, v) = a.enviar(planilha()).await;
    assert_eq!(s, StatusCode::CREATED);
    assert_ne!(v["id"], id.as_str());
}

#[tokio::test]
async fn pessoa_sem_vinculo_na_data_fica_pendente_e_tudo_ou_nada() {
    let a = ambiente();
    // Bruno só entrou em 2026: as linhas de 2025 não têm vínculo.
    a.pessoa("Ana Exemplo", "2025-01-01").await;
    a.pessoa("Bruno Exemplo", "2026-01-01").await;
    let (_, v) = a
        .enviar(sentinela::planilha_sintetica(&["Ana Exemplo", "Bruno Exemplo"], &[], outubro()).unwrap())
        .await;
    let sem_vinculo: Vec<&Value> =
        linhas_com(&v, "pendente").into_iter().filter(|l| l["pendencia"] == "sem_vinculo").collect();
    assert_eq!(sem_vinculo.len(), 5, "{}", v["linhas"]);
    assert!(sem_vinculo[0]["motivo"].as_str().unwrap().contains("Bruno Exemplo"));

    // Ignorar as linhas do Bruno, a sem tipo e o desconhecido; importar a duplicata.
    let id = v["id"].as_str().unwrap();
    let mut linhas: Vec<Value> =
        sem_vinculo.iter().map(|l| json!({ "n": l["n"], "acao": "ignorar" })).collect();
    for l in v["linhas"].as_array().unwrap() {
        if l["pendencia"] == "sem_tipo" {
            linhas.push(json!({ "n": l["n"], "acao": "ignorar" }));
        }
        if l["duplicata"] == true {
            linhas.push(json!({ "n": l["n"], "acao": "importar" }));
        }
    }
    let nb = v["nomes"].as_array().unwrap().iter().find(|n| n["situacao"] == "sem_correspondencia").unwrap()
        ["nome_busca"]
        .clone();
    let v = a
        .ok(
            "PUT",
            &format!("/api/v1/importacoes/{id}/decisoes"),
            Some(
                json!({ "versao": 1, "linhas": linhas, "nomes": [{ "nome_busca": nb, "acao": "ignorar" }] }),
            ),
        )
        .await;
    assert_eq!(v["resumo"]["pendentes"], 0, "{}", v["resumo"]);
    assert_eq!(v["resumo"]["novas"], 6, "as 5 da Ana e a duplicata escolhida");

    // Uma ocorrência viva com a mesma chave aparece como "igual" (idempotência por ref_externa).
    let chave = format!(
        "sentinela:interno:2025-10-01:ana exemplo:{}",
        zeris_servidor::pessoas::normalizar_busca("Atestado Plantão")
    );
    let ana: String = a
        .estado
        .banco
        .ler_sync(|c| Ok(c.query_row("SELECT id FROM vinculo LIMIT 1", [], |r| r.get(0))?))
        .unwrap();
    a.estado
        .banco
        .escrever_sync(move |tx| {
            tx.execute(
                "INSERT INTO ocorrencia (id, vinculo_id, tipo_id, inicio, fim, origem, ref_externa, registrado_em, registrado_por)
                 SELECT ?1, ?2, ?3, '2025-10-01', '2025-10-01', 'legado_planilha', ?4, ?5, id FROM usuario WHERE login = 'direcao'",
                rusqlite::params![relogio::novo_id(), ana, FALTA, chave, relogio::agora()],
            )?;
            Ok(())
        })
        .unwrap();
    let v = a.ok("GET", &format!("/api/v1/importacoes/{id}"), None).await;
    assert_eq!(v["resumo"]["iguais"], 1, "{}", v["resumo"]);
    assert_eq!(v["resumo"]["novas"], 5);
}

#[tokio::test]
async fn so_a_direcao_e_arquivo_que_nao_e_planilha() {
    let a = ambiente();
    for login in ["administrativo", "consulta"] {
        let (s, _) = a
            .pedir_corpo(login, "POST", "/api/v1/importacoes/sentinela", Body::from(planilha()), false)
            .await;
        assert_eq!(s, StatusCode::FORBIDDEN);
        let (s, _) = a.pedir(login, "GET", "/api/v1/importacoes", None).await;
        assert_eq!(s, StatusCode::FORBIDDEN);
    }
    let (s, e) = a.enviar(b"%PDF-1.4 sintetico".to_vec()).await;
    assert_eq!((s, e["erro"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("planilha_invalida")), "{e}");
    // XLSX sem as abas de eventos.
    let mut wb = rust_xlsxwriter::Workbook::new();
    wb.add_worksheet().set_name("Outra").unwrap().write_string(0, 0, "Data").unwrap();
    let (s, e) = a.enviar(wb.save_to_buffer().unwrap()).await;
    assert_eq!((s, e["erro"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("planilha_invalida")), "{e}");
    assert_eq!(a.contar("SELECT count(*) FROM importacao_lote"), 0);
}
