//! Escala completa (F2, fatia 2): "quem trabalha" com exceções, troca de plantão, calendário e
//! "Agora", pela API, com os casos de borda da especificação. Só dados sintéticos.

#![allow(dead_code)]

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
const FALTA: &str = "01a25104-d198-7018-8018-000000000018";
const FERIADO_TRABALHADO: &str = "01a25104-d19b-701b-801b-00000000001b";
const ATESTADO: &str = "01a25104-d192-7012-8012-000000000012";
const EXTRA: &str = "01a25104-d19a-701a-801a-00000000001a";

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

    /// Equipe 12x36 com âncora dada.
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

    /// Pessoa informal desde 2026-01-05, na equipe dada (12x36), em expediente ou sem escala.
    async fn pessoa(&self, nome: &str, escala: Escala<'_>) -> String {
        let mut corpo =
            json!({ "nome": nome, "tipo": "informal", "inicio": "2026-01-05", "cargo_id": self.cargo });
        match escala {
            Escala::Plantao(e) => {
                corpo["tipo_escala"] = json!("plantao_12x36");
                corpo["equipe_id"] = json!(e);
            }
            Escala::Expediente => corpo["tipo_escala"] = json!("expediente_5x2"),
            Escala::Nenhuma => {}
        }
        let c = self.ok("administrativo", "POST", "/api/v1/pessoas", Some(corpo)).await;
        c["id"].as_str().unwrap().into()
    }

    async fn lancar(&self, corpo: Value) -> Value {
        let (s, v) = self.pedir("administrativo", "POST", "/api/v1/ocorrencias", Some(corpo)).await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        v
    }

    fn contar(&self, sql: &'static str) -> i64 {
        self.estado.banco.ler_sync(move |c| Ok(c.query_row(sql, [], |r| r.get(0))?)).unwrap()
    }
}

#[derive(Clone, Copy)]
enum Escala<'a> {
    Plantao(&'a str),
    Expediente,
    Nenhuma,
}

/// D1/N1 trabalham nos dias pares desde 02/11/2026; D2/N2 nos ímpares.
async fn quatro_equipes(a: &Ambiente) -> [String; 4] {
    [
        a.equipe("D1", "D", "2026-11-02").await,
        a.equipe("N1", "N", "2026-11-02").await,
        a.equipe("D2", "D", "2026-11-03").await,
        a.equipe("N2", "N", "2026-11-03").await,
    ]
}

fn plantao<'a>(plantoes: &'a Value, codigo: &str) -> &'a Value {
    plantoes.as_array().unwrap().iter().find(|p| p["equipe"]["codigo"] == codigo).unwrap()
}

fn membro<'a>(p: &'a Value, nome: &str) -> &'a Value {
    p["membros"].as_array().unwrap().iter().find(|m| m["nome"] == nome).unwrap()
}

fn dia<'a>(cal: &'a Value, d: &str) -> &'a Value {
    cal["dias"].as_array().unwrap().iter().find(|x| x["dia"] == d).unwrap()
}

#[tokio::test]
async fn extra_cobrindo_atestado_de_tres_dias_e_atestado_na_folga() {
    let a = ambiente();
    let [d1, _, d2, _] = quatro_equipes(&a).await;
    let ana = a.pessoa("Ana Exemplo", Escala::Plantao(&d1)).await;
    let bia = a.pessoa("Bia Exemplo", Escala::Plantao(&d1)).await;
    let caio = a.pessoa("Caio Exemplo", Escala::Plantao(&d2)).await;

    // Atestado de 3 dias (04 a 06): Ana está escalada em 04 e 06.
    let at = a
        .lancar(json!({ "pessoa_id": ana, "tipo_id": ATESTADO, "inicio": "2026-11-04", "fim": "2026-11-06" }))
        .await;
    let at = at["id"].as_str().unwrap();
    // Extra do Caio de 04 a 06 cobrindo o atestado: entra no D1 em 04 e 06; em 05 fica sem plantão.
    a.lancar(json!({ "pessoa_id": caio, "tipo_id": EXTRA, "inicio": "2026-11-04", "fim": "2026-11-06",
                     "cobre_ocorrencia_id": at, "extra": { "modalidade": "interno_por_fora", "valor_centavos": 15000 } }))
        .await;

    let cal = a
        .ok("direcao", "GET", &format!("/api/v1/escala/calendario?competencia=2026-11&equipe_id={d1}"), None)
        .await;
    let p4 = plantao(&dia(&cal, "2026-11-04")["plantoes"], "D1");
    assert_eq!(membro(p4, "Ana Exemplo")["saida"]["motivo"], "atestado", "{p4}");
    assert_eq!(membro(p4, "Ana Exemplo")["saida"]["ate"], "2026-11-06");
    assert_eq!(p4["entradas"][0]["motivo"], "extra");
    assert_eq!(p4["entradas"][0]["pessoa"]["nome"], "Caio Exemplo");
    assert_eq!(p4["entradas"][0]["no_lugar_de"]["nome"], "Ana Exemplo");
    assert_eq!(p4["efetivo"], 2, "Bia e Caio");
    let p6 = plantao(&dia(&cal, "2026-11-06")["plantoes"], "D1");
    assert_eq!(p6["entradas"].as_array().unwrap().len(), 1);
    assert!(dia(&cal, "2026-11-05")["plantoes"].as_array().unwrap().is_empty(), "D1 não trabalha em 05");
    let todos = a.ok("direcao", "GET", "/api/v1/escala/calendario?competencia=2026-11", None).await;
    let sem = &dia(&todos, "2026-11-05")["extras_sem_plantao"];
    assert_eq!(sem.as_array().unwrap().len(), 1, "{sem}");
    assert_eq!(sem[0]["no_lugar_de"]["nome"], "Ana Exemplo");

    // A Consulta não vê o atestado (saúde): vê "Ausência".
    let cal = a
        .ok("consulta", "GET", &format!("/api/v1/escala/calendario?competencia=2026-11&equipe_id={d1}"), None)
        .await;
    let ana4 = membro(plantao(&dia(&cal, "2026-11-04")["plantoes"], "D1"), "Ana Exemplo");
    assert_eq!(ana4["saida"]["motivo"], "ausencia");
    assert_eq!(ana4["saida"]["rotulo"], "Ausência");
    assert!(ana4["saida"]["ocorrencia_id"].is_null());

    // "Agora" no plantão em curso: quem saiu e quem entrou.
    let ag = a.ok("consulta", "GET", "/api/v1/agora?em=2026-11-04T10:00", None).await;
    let d1_agora = plantao(&ag["em_curso"], "D1");
    assert_eq!(d1_agora["entradas"][0]["pessoa"]["nome"], "Caio Exemplo");
    assert_eq!(d1_agora["efetivo"], 2);

    // Atestado em dia de folga (Bia, 05): não tira ninguém, só aviso; aparece no dia da pessoa.
    let g = a.lancar(json!({ "pessoa_id": bia, "tipo_id": ATESTADO, "inicio": "2026-11-05" })).await;
    assert_eq!(g["avisos"], json!(["fora_da_escala"]), "{g}");
    let cal = a
        .ok("direcao", "GET", &format!("/api/v1/escala/calendario?competencia=2026-11&pessoa_id={bia}"), None)
        .await;
    let d5 = dia(&cal, "2026-11-05");
    assert_eq!(d5["pessoa"]["escalada"], false);
    assert_eq!(d5["pessoa"]["trabalha"], false);
    assert_eq!(d5["pessoa"]["saida"]["motivo"], "atestado");
    assert!(d5["plantoes"].as_array().unwrap().is_empty());
    let d4 = dia(&cal, "2026-11-04");
    assert_eq!(
        (d4["pessoa"]["escalada"].clone(), d4["pessoa"]["trabalha"].clone()),
        (json!(true), json!(true))
    );
    assert_eq!(d4["pessoa"]["equipe_codigo"], "D1");
    let (s, _) = a.pedir("consulta", "GET", "/api/v1/escala/calendario?competencia=2026-13", None).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn troca_no_noturno_avisos_dias_afetados_e_desfazer() {
    let a = ambiente();
    let [d1, n1, _, n2] = quatro_equipes(&a).await;
    let ana = a.pessoa("Ana Exemplo", Escala::Plantao(&d1)).await;
    let dora = a.pessoa("Dora Exemplo", Escala::Plantao(&n1)).await;
    let gil = a.pessoa("Gil Exemplo", Escala::Plantao(&n1)).await;
    let edu = a.pessoa("Edu Exemplo", Escala::Plantao(&n2)).await;

    // Dora cede o noturno de 04 (19:00 → 07:00 de 05) ao Edu; Edu cede o de 05 à Dora.
    let corpo = json!({ "pessoa_a": dora, "dia_x": "2026-11-04", "pessoa_b": edu, "dia_y": "2026-11-05" });
    let pv = a.ok("administrativo", "POST", "/api/v1/escala/trocas/previa", Some(corpo.clone())).await;
    assert_eq!(pv["pernas"].as_array().unwrap().len(), 2);
    assert_eq!(pv["pernas"][0]["equipe"]["codigo"], "N1");
    assert_eq!(pv["pernas"][0]["fim"], "2026-11-05T07:00");
    assert_eq!(pv["pernas"][1]["equipe"]["codigo"], "N2");
    assert!(pv["avisos"].as_array().unwrap().is_empty(), "{pv}");

    // Avisos (nunca bloqueio): Ana (D1, 07–19 de 06) assumindo o N1 de 06 fica com dois seguidos;
    // Gil já está no N1 de 06.
    let seguidos = a
        .ok(
            "administrativo",
            "POST",
            "/api/v1/escala/trocas/previa",
            Some(json!({ "pessoa_a": dora, "dia_x": "2026-11-06", "pessoa_b": ana })),
        )
        .await;
    assert_eq!(seguidos["avisos"][0]["codigo"], "plantoes_seguidos", "{seguidos}");
    let ja = a
        .ok(
            "administrativo",
            "POST",
            "/api/v1/escala/trocas/previa",
            Some(json!({ "pessoa_a": dora, "dia_x": "2026-11-06", "pessoa_b": gil })),
        )
        .await;
    assert_eq!(ja["avisos"][0]["codigo"], "ja_trabalha", "{ja}");

    // Quem cede precisa estar escalada no dia; a Consulta só vê.
    let (s, e) = a
        .pedir(
            "administrativo",
            "POST",
            "/api/v1/escala/trocas/previa",
            Some(json!({ "pessoa_a": dora, "dia_x": "2026-11-05", "pessoa_b": edu })),
        )
        .await;
    assert_eq!((s, e["erro"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("fora_da_escala")), "{e}");
    let (s, _) = a.pedir("consulta", "POST", "/api/v1/escala/trocas", Some(corpo.clone())).await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    let (s, g) = a.pedir("administrativo", "POST", "/api/v1/escala/trocas", Some(corpo.clone())).await;
    assert_eq!(s, StatusCode::CREATED, "{g}");
    assert_eq!(g["ids"].as_array().unwrap().len(), 2);
    let (s, e) = a.pedir("administrativo", "POST", "/api/v1/escala/trocas", Some(corpo)).await;
    assert_eq!((s, e["erro"].as_str()), (StatusCode::CONFLICT, Some("troca_existente")));

    // Depois da meia-noite, o noturno de 04 ainda é o de 04: Edu no lugar da Dora.
    let ag = a.ok("consulta", "GET", "/api/v1/agora?em=2026-11-05T02:00", None).await;
    let n = plantao(&ag["em_curso"], "N1");
    assert_eq!(membro(n, "Dora Exemplo")["saida"]["motivo"], "troca");
    assert_eq!(membro(n, "Dora Exemplo")["saida"]["rotulo"], "Troca com Edu Exemplo");
    assert_eq!(n["entradas"][0]["motivo"], "troca");
    assert_eq!(n["entradas"][0]["pessoa"]["nome"], "Edu Exemplo");
    assert_eq!(n["efetivo"], 2, "Gil e Edu");
    let cal = a
        .ok(
            "consulta",
            "GET",
            &format!("/api/v1/escala/calendario?competencia=2026-11&pessoa_id={edu}"),
            None,
        )
        .await;
    let d4 = dia(&cal, "2026-11-04");
    assert_eq!(d4["pessoa"]["entrada"], "troca");
    assert_eq!(d4["pessoa"]["trabalha"], true);
    assert_eq!(d4["pessoa"]["equipe_codigo"], "N1");
    let d5 = dia(&cal, "2026-11-05");
    assert_eq!(d5["pessoa"]["saida"]["motivo"], "troca");
    assert_eq!(d5["pessoa"]["trabalha"], false);

    // Os dias afetados seguem a troca: falta do Edu em 04 conta o plantão assumido; a da Dora, nenhum.
    let f = a.lancar(json!({ "pessoa_id": edu, "tipo_id": FALTA, "inicio": "2026-11-04" })).await;
    assert_eq!(f["impacto"]["resumo"], "1 plantão: 04/11", "{f}");
    let f = a.lancar(json!({ "pessoa_id": dora, "tipo_id": FALTA, "inicio": "2026-11-04" })).await;
    assert_ne!(f["impacto"]["resumo"], "1 plantão: 04/11", "{f}");

    // A grade mostra a perna com o substituto e o par.
    let l =
        a.ok("direcao", "GET", &format!("/api/v1/ocorrencias/{}", g["ids"][0].as_str().unwrap()), None).await;
    assert_eq!(l["troca"]["substituto_nome"], "Edu Exemplo");
    assert_eq!(l["troca"]["par_ocorrencia_id"], g["ids"][1]);

    // Desfazer pelo lote: as duas pernas saem.
    a.ok(
        "administrativo",
        "POST",
        &format!("/api/v1/lotes/{}/desfazer", g["lote_id"].as_str().unwrap()),
        None,
    )
    .await;
    let ag = a.ok("consulta", "GET", "/api/v1/agora?em=2026-11-05T02:00", None).await;
    let n = plantao(&ag["em_curso"], "N1");
    assert_eq!(membro(n, "Dora Exemplo")["saida"]["motivo"], "falta", "sem a troca, vale a falta lançada");
    assert!(n["entradas"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn troca_com_pessoa_desligada_no_meio_do_periodo() {
    let a = ambiente();
    let [_, n1, _, n2] = quatro_equipes(&a).await;
    let dora = a.pessoa("Dora Exemplo", Escala::Plantao(&n1)).await;
    let hugo = a.pessoa("Hugo Exemplo", Escala::Plantao(&n2)).await;
    let v: Value = a.ok("direcao", "GET", &format!("/api/v1/pessoas/{hugo}"), None).await;
    let vinculo = v["vinculos"][0]["id"].as_str().unwrap().to_string();
    a.ok(
        "administrativo",
        "POST",
        &format!("/api/v1/vinculos/{vinculo}/desligar"),
        Some(json!({ "data": "2026-11-10", "motivo": "pedido de demissão" })),
    )
    .await;

    // Antes do desligamento, vale; depois, Hugo não pode assumir nem ceder.
    let ok = a
        .ok(
            "administrativo",
            "POST",
            "/api/v1/escala/trocas/previa",
            Some(json!({ "pessoa_a": dora, "dia_x": "2026-11-08", "pessoa_b": hugo, "dia_y": "2026-11-09" })),
        )
        .await;
    assert_eq!(ok["pernas"].as_array().unwrap().len(), 2);
    let (s, e) = a
        .pedir(
            "administrativo",
            "POST",
            "/api/v1/escala/trocas/previa",
            Some(json!({ "pessoa_a": dora, "dia_x": "2026-11-12", "pessoa_b": hugo })),
        )
        .await;
    assert_eq!((s, e["erro"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("sem_vinculo")), "{e}");
    let (s, e) = a
        .pedir(
            "administrativo",
            "POST",
            "/api/v1/escala/trocas/previa",
            Some(json!({ "pessoa_a": dora, "dia_x": "2026-11-08", "pessoa_b": hugo, "dia_y": "2026-11-11" })),
        )
        .await;
    assert_eq!((s, e["erro"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("fora_da_escala")), "{e}");
}

#[tokio::test]
async fn feriado_e_feriado_trabalhado_no_calendario() {
    let a = ambiente();
    let [_, _, d2, _] = quatro_equipes(&a).await;
    let caio = a.pessoa("Caio Exemplo", Escala::Plantao(&d2)).await;
    a.ok(
        "direcao",
        "POST",
        "/api/v1/feriados",
        Some(json!({ "data": "2026-11-15", "nome": "Feriado de exemplo", "abrangencia": "nacional" })),
    )
    .await;
    a.lancar(json!({ "pessoa_id": caio, "tipo_id": FERIADO_TRABALHADO, "inicio": "2026-11-15" })).await;
    let cal = a
        .ok(
            "consulta",
            "GET",
            &format!("/api/v1/escala/calendario?competencia=2026-11&pessoa_id={caio}"),
            None,
        )
        .await;
    let d = dia(&cal, "2026-11-15");
    assert_eq!(d["feriados"][0]["nome"], "Feriado de exemplo");
    assert_eq!(d["plantoes"][0]["feriado"], "Feriado de exemplo");
    assert_eq!(d["pessoa"]["feriado_trabalhado"], true);
    assert_eq!(d["pessoa"]["trabalha"], true);
    assert_eq!(cal["dias"].as_array().unwrap().len(), 30);
}
