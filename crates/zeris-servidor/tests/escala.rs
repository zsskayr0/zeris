//! Escala-base e "Agora" (F1, fatia 2), pela API, com os casos de borda da especificação:
//! virada da meia-noite, troca de âncora, feriado, pessoa desligada no meio do período e equipe
//! sem líder. Também líder com vigência, adicionais do vínculo (só registro) e feriados.
//! Só dados sintéticos; as datas são fixas e passadas em `em`, sem depender do relógio.
//!
//! Calendário de dezembro de 2026: dia 1 é terça; dia 9 é quarta; dia 12 é sábado.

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
const TIPO_DOENCA: &str = "01a25104-d181-7001-8001-000000000001";
const TIPO_SUSPENSAO: &str = "01a25104-d19d-701d-801d-00000000001d";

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

    /// Pessoa com vínculo informal desde 2026-11-02 e a escala dada: `(pessoa, vínculo)`.
    async fn pessoa(
        &self,
        nome: &str,
        escala: &str,
        equipe: Option<&str>,
        telefone: &str,
    ) -> (String, String) {
        let c = self
            .ok(
                "administrativo",
                "POST",
                "/api/v1/pessoas",
                Some(
                    json!({ "nome": nome, "tipo": "informal", "inicio": "2026-11-02", "cargo_id": self.cargo,
                             "tipo_escala": escala, "equipe_id": equipe, "telefone": telefone }),
                ),
            )
            .await;
        (c["id"].as_str().unwrap().into(), c["vinculo_id"].as_str().unwrap().into())
    }

    async fn agora(&self, login: &str, em: &str) -> Value {
        self.ok(login, "GET", &format!("/api/v1/agora?em={em}"), None).await
    }

    async fn dia(&self, login: &str, dia: &str) -> Value {
        self.ok(login, "GET", &format!("/api/v1/escala/{dia}"), None).await
    }

    async fn lider(&self, equipe: &str, pessoa: Option<&str>, a_partir_de: &str) -> Value {
        self.ok(
            "direcao",
            "POST",
            &format!("/api/v1/equipes/{equipe}/lider"),
            Some(json!({ "pessoa_id": pessoa, "a_partir_de": a_partir_de, "tipo": "mudanca" })),
        )
        .await
    }
}

/// `"CÓDIGO dia"` de cada plantão da lista.
fn plantoes(v: &Value) -> Vec<String> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|p| format!("{} {}", p["equipe"]["codigo"].as_str().unwrap(), p["dia"].as_str().unwrap()))
        .collect()
}

fn plantao<'a>(lista: &'a Value, codigo: &str) -> &'a Value {
    lista.as_array().unwrap().iter().find(|p| p["equipe"]["codigo"] == codigo).unwrap_or(&Value::Null)
}

fn nomes(membros: &Value) -> Vec<String> {
    membros.as_array().unwrap().iter().map(|m| m["nome"].as_str().unwrap().to_string()).collect()
}

/// Quatro equipes 12x36: PL1D e PL1N trabalham nos dias 1, 3, 5… de dezembro; PL2D e PL2N
/// nos dias 2, 4, 6…
async fn quatro_equipes(a: &Ambiente) -> [String; 4] {
    [
        a.equipe("pl1d", "D", "2026-12-01").await,
        a.equipe("pl2d", "D", "2026-12-02").await,
        a.equipe("pl1n", "N", "2026-12-01").await,
        a.equipe("pl2n", "N", "2026-12-02").await,
    ]
}

#[tokio::test]
async fn virada_da_meia_noite_mostra_o_noturno_da_vespera() {
    let a = ambiente();
    let [_, _, pl1n, _] = quatro_equipes(&a).await;
    a.pessoa("Caio Exemplo", "plantao_12x36", Some(&pl1n), "(00) 0000-0003").await;

    // 02:00 do dia 8: em curso, o noturno que começou às 19:00 do dia 7 (paridade da véspera).
    let r = a.agora("consulta", "2026-12-08T02:00").await;
    assert_eq!(r["fuso"], "America/Sao_Paulo");
    assert_eq!(r["em"], "2026-12-08T02:00");
    assert_eq!(plantoes(&r["em_curso"]), ["PL1N 2026-12-07"]);
    let p = &r["em_curso"][0];
    assert_eq!(
        (p["inicio"].as_str(), p["fim"].as_str()),
        (Some("2026-12-07T19:00"), Some("2026-12-08T07:00"))
    );
    assert_eq!(p["paridade"], "impar");
    assert_eq!(nomes(&p["membros"]), ["Caio Exemplo"]);
    assert_eq!(p["membros"][0]["cargo"], "Cargo Exemplo");

    // Faixas: o código do plantão na faixa de escala e na pessoa (para agrupar).
    let f = a.ok("consulta", "GET", "/api/v1/linha-do-tempo/faixas?tipos=escala", None).await;
    assert_eq!(f["pessoas"][0]["equipe"], "PL1N", "{f}");
    assert_eq!(f["pessoas"][0]["faixas"][0]["equipe"], "PL1N", "{f}");
    assert_eq!(plantoes(&r["a_seguir"]), ["PL2D 2026-12-08"]);

    // 23:59 do dia 7 e 06:59 do dia 8: o mesmo plantão. 07:00: troca para o diurno.
    for em in ["2026-12-07T23:59", "2026-12-08T00:00", "2026-12-08T06:59"] {
        assert_eq!(plantoes(&a.agora("consulta", em).await["em_curso"]), ["PL1N 2026-12-07"], "{em}");
    }
    let r = a.agora("consulta", "2026-12-08T07:00").await;
    assert_eq!(plantoes(&r["em_curso"]), ["PL2D 2026-12-08"]);
    assert_eq!(plantoes(&r["a_seguir"]), ["PL2N 2026-12-08"]);

    // Virada do ano: 31/12 e 01/01 são ímpares no calendário, mas a âncora manda.
    let r = a.agora("consulta", "2027-01-01T03:00").await;
    assert_eq!(plantoes(&r["em_curso"]), ["PL1N 2026-12-31"]);
    assert_eq!(plantoes(&r["a_seguir"]), ["PL2D 2027-01-01"]);
    assert_eq!(r["a_seguir"][0]["paridade"], "impar");

    // `em` inválido.
    let (s, _) = a.pedir("consulta", "GET", "/api/v1/agora?em=2026-12-08%2002:00", None).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, _) = a.pedir("consulta", "GET", "/api/v1/escala/2026-13-01", None).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn troca_de_ancora_vale_a_partir_da_data_e_o_noturno_usa_a_do_dia_de_inicio() {
    let a = ambiente();
    let [pl1d, _, pl1n, _] = quatro_equipes(&a).await;
    for equipe in [&pl1d, &pl1n] {
        // A partir do dia 10, a âncora passa a ser o próprio dia 10: dias 9 e 10 seguidos.
        a.ok(
            "direcao",
            "POST",
            &format!("/api/v1/equipes/{equipe}/ancora"),
            Some(json!({ "valor": "2026-12-10", "a_partir_de": "2026-12-10", "tipo": "mudanca" })),
        )
        .await;
    }
    let d9 = a.dia("consulta", "2026-12-09").await;
    assert_eq!(plantoes(&d9["plantoes"]), ["PL1D 2026-12-09", "PL1N 2026-12-09"]);
    assert_eq!(d9["plantoes"][0]["ancora"], "2026-12-01");
    let d10 = a.dia("consulta", "2026-12-10").await;
    assert_eq!(
        plantoes(&d10["plantoes"]),
        ["PL1D 2026-12-10", "PL2D 2026-12-10", "PL1N 2026-12-10", "PL2N 2026-12-10"]
    );
    assert_eq!(plantao(&d10["plantoes"], "PL1D")["ancora"], "2026-12-10");
    let d11 = a.dia("consulta", "2026-12-11").await;
    assert!(plantoes(&d11["plantoes"]).is_empty(), "{d11}");

    // 02:00 do dia 10: o noturno em curso começou no dia 9, com a âncora antiga.
    let r = a.agora("consulta", "2026-12-10T02:00").await;
    assert_eq!(plantoes(&r["em_curso"]), ["PL1N 2026-12-09"]);
    assert_eq!(r["em_curso"][0]["ancora"], "2026-12-01");
    // A seguir, às 07:00 do dia 10, as duas equipes diurnas.
    assert_eq!(plantoes(&r["a_seguir"]), ["PL1D 2026-12-10", "PL2D 2026-12-10"]);
}

#[tokio::test]
async fn feriado_tira_o_expediente_e_marca_o_plantao() {
    let a = ambiente();
    let [pl1d, ..] = quatro_equipes(&a).await;
    a.pessoa("Eva Exemplo", "expediente_5x2", None, "(00) 0000-0005").await;
    a.pessoa("Ana Exemplo", "plantao_12x36", Some(&pl1d), "(00) 0000-0001").await;

    let corpo =
        json!({ "data": "2026-12-09", "nome": "Feriado municipal de exemplo", "abrangencia": "municipal" });
    let (s, _) = a.pedir("administrativo", "POST", "/api/v1/feriados", Some(corpo.clone())).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "feriado: só a Direção");
    let (s, f) = a.pedir("direcao", "POST", "/api/v1/feriados", Some(corpo.clone())).await;
    assert_eq!(s, StatusCode::CREATED, "{f}");
    let (s, e) = a.pedir("direcao", "POST", "/api/v1/feriados", Some(corpo)).await;
    assert_eq!((s, e["erro"].as_str()), (StatusCode::CONFLICT, Some("feriado_existente")));

    let d9 = a.dia("consulta", "2026-12-09").await;
    assert_eq!(d9["expediente"]["dia_util"], false);
    assert!(nomes(&d9["expediente"]["membros"]).is_empty());
    assert_eq!(d9["expediente"]["feriados"][0]["nome"], "Feriado municipal de exemplo");
    // O 12x36 trabalha no feriado; o plantão leva o nome. [PENDENTE F3: adicional de feriado.]
    assert_eq!(plantao(&d9["plantoes"], "PL1D")["feriado"], "Feriado municipal de exemplo");
    assert_eq!(nomes(&plantao(&d9["plantoes"], "PL1D")["membros"]), ["Ana Exemplo"]);

    let d10 = a.dia("consulta", "2026-12-10").await;
    assert_eq!(d10["expediente"]["dia_util"], true);
    assert_eq!(nomes(&d10["expediente"]["membros"]), ["Eva Exemplo"]);
    assert_eq!(plantao(&d10["plantoes"], "PL2D")["feriado"], Value::Null);
    let sabado = a.dia("consulta", "2026-12-12").await;
    assert_eq!(sabado["expediente"]["dia_util"], false);

    // Correção com versão; a versão velha é recusada. Excluir devolve o dia útil.
    let id = f["id"].as_str().unwrap();
    let caminho = format!("/api/v1/feriados/{id}");
    let f2 = a
        .ok("direcao", "PATCH", &caminho, Some(json!({ "data": "2026-12-10", "versao": f["versao"] })))
        .await;
    assert_eq!(f2["data"], "2026-12-10");
    let (s, e) =
        a.pedir("direcao", "PATCH", &caminho, Some(json!({ "nome": "Outro", "versao": f["versao"] }))).await;
    assert_eq!((s, e["erro"].as_str()), (StatusCode::CONFLICT, Some("registro_alterado")));
    assert_eq!(a.dia("consulta", "2026-12-09").await["expediente"]["dia_util"], true);
    let lista = a.ok("consulta", "GET", "/api/v1/feriados?ano=2026", None).await;
    assert_eq!(lista.as_array().unwrap().len(), 1);
    assert!(a.ok("consulta", "GET", "/api/v1/feriados?ano=2027", None).await.as_array().unwrap().is_empty());
    let (s, _) = a.pedir("administrativo", "DELETE", &caminho, None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = a.pedir("direcao", "DELETE", &caminho, None).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(a.dia("consulta", "2026-12-10").await["expediente"]["dia_util"], true);
    let auditados: i64 = a
        .estado
        .banco
        .ler_sync(|c| {
            Ok(c.query_row("SELECT count(*) FROM auditoria WHERE entidade = 'feriado'", [], |r| r.get(0))?)
        })
        .unwrap();
    assert_eq!(auditados, 3, "criação, correção e exclusão");
}

#[tokio::test]
async fn sugestoes_de_feriado_citam_a_lei_e_nada_e_pre_carregado() {
    let a = ambiente();
    assert!(a.ok("consulta", "GET", "/api/v1/feriados", None).await.as_array().unwrap().is_empty());
    let s = a.ok("consulta", "GET", "/api/v1/feriados/sugestoes?ano=2026", None).await;
    let s = s.as_array().unwrap();
    assert!(s.iter().all(|f| f["abrangencia"] == "nacional" && f["fonte"].as_str().unwrap().contains("Lei")));
    assert!(s.iter().any(|f| f["data"] == "2026-11-20"), "Lei 14.759/2023, desde 2024");
    let antes = a.ok("consulta", "GET", "/api/v1/feriados/sugestoes?ano=2023", None).await;
    assert!(antes.as_array().unwrap().iter().all(|f| f["data"] != "2023-11-20"));

    // A Direção confirma uma: a sugestão passa a constar como cadastrada.
    let natal = s.iter().find(|f| f["data"] == "2026-12-25").unwrap();
    a.ok(
        "direcao",
        "POST",
        "/api/v1/feriados",
        Some(json!({ "data": natal["data"], "nome": natal["nome"], "abrangencia": "nacional" })),
    )
    .await;
    let s = a.ok("consulta", "GET", "/api/v1/feriados/sugestoes?ano=2026", None).await;
    let cadastradas: Vec<_> =
        s.as_array().unwrap().iter().filter(|f| f["cadastrado"] == true).map(|f| f["data"].clone()).collect();
    assert_eq!(cadastradas, [json!("2026-12-25")]);
    let (st, _) = a.pedir("consulta", "GET", "/api/v1/feriados/sugestoes?ano=1999", None).await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn pessoa_desligada_no_meio_do_periodo_sai_depois_do_ultimo_dia() {
    let a = ambiente();
    let [_, _, _, pl2n] = quatro_equipes(&a).await;
    a.pessoa("Bruno Exemplo", "plantao_12x36", Some(&pl2n), "(00) 0000-0006").await;
    let (_, duda) = a.pessoa("Duda Exemplo", "plantao_12x36", Some(&pl2n), "(00) 0000-0004").await;
    a.ok(
        "administrativo",
        "POST",
        &format!("/api/v1/vinculos/{duda}/desligar"),
        Some(json!({ "data": "2026-12-04", "motivo": "pedido de demissão" })),
    )
    .await;

    // Último dia (04): o noturno que começa nele ainda é dela, inclusive depois da meia-noite.
    let d4 = a.dia("consulta", "2026-12-04").await;
    assert_eq!(nomes(&plantao(&d4["plantoes"], "PL2N")["membros"]), ["Bruno Exemplo", "Duda Exemplo"]);
    let r = a.agora("consulta", "2026-12-05T02:00").await;
    assert_eq!(nomes(&r["em_curso"][0]["membros"]), ["Bruno Exemplo", "Duda Exemplo"]);
    // Próximo plantão da equipe (06): já sem ela.
    let d6 = a.dia("consulta", "2026-12-06").await;
    assert_eq!(nomes(&plantao(&d6["plantoes"], "PL2N")["membros"]), ["Bruno Exemplo"]);
    // Antes da âncora inicial a equipe não tem plantão; antes da admissão, ninguém.
    let antes = a.dia("consulta", "2026-10-31").await;
    assert!(
        antes["plantoes"].as_array().unwrap().iter().all(|p| p["membros"].as_array().unwrap().is_empty())
    );
}

#[tokio::test]
async fn lider_com_vigencia_e_equipe_sem_lider() {
    let a = ambiente();
    let [pl1d, pl2d, pl1n, _] = quatro_equipes(&a).await;
    let (ana, _) = a.pessoa("Ana Exemplo", "plantao_12x36", Some(&pl1d), "(00) 0000-0001").await;
    let (bia, _) = a.pessoa("Bia Exemplo", "plantao_12x36", Some(&pl1d), "(00) 0000-0002").await;
    a.pessoa("Fábio Exemplo", "plantao_12x36", Some(&pl2d), "(00) 0000-0007").await;
    let (eva, _) = a.pessoa("Eva Exemplo", "expediente_5x2", None, "(00) 0000-0005").await;

    let corpo = json!({ "pessoa_id": bia, "a_partir_de": "2026-12-01", "tipo": "mudanca" });
    let (s, _) =
        a.pedir("administrativo", "POST", &format!("/api/v1/equipes/{pl1d}/lider"), Some(corpo)).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "líder: só a Direção");
    let (s, e) = a
        .pedir(
            "direcao",
            "POST",
            &format!("/api/v1/equipes/{pl1d}/lider"),
            Some(json!({ "pessoa_id": "inexistente", "a_partir_de": "2026-12-01", "tipo": "mudanca" })),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{e}");

    a.lider(&pl1d, Some(&bia), "2026-12-01").await;
    // Mudança no dia 9: passa a ser a Ana. No dia 11, a equipe fica sem líder.
    a.lider(&pl1d, Some(&ana), "2026-12-09").await;
    let e = a.lider(&pl1d, None, "2026-12-11").await;
    assert_eq!(e["lideres"].as_array().unwrap().len(), 2);
    // Líder que não é da equipe (a Eva é do expediente) também vale.
    a.lider(&pl1n, Some(&eva), "2026-12-01").await;

    let d7 = a.dia("consulta", "2026-12-07").await;
    let p = plantao(&d7["plantoes"], "PL1D");
    assert_eq!(p["lider"]["nome"], "Bia Exemplo");
    assert_eq!(nomes(&p["membros"]), ["Ana Exemplo"], "a líder sai da lista de membros");
    assert_eq!(plantao(&d7["plantoes"], "PL1N")["lider"]["nome"], "Eva Exemplo");
    assert_eq!(plantao(&d7["plantoes"], "PL1N")["lider"]["vinculo_id"], Value::Null);

    let d9 = a.dia("consulta", "2026-12-09").await;
    let p = plantao(&d9["plantoes"], "PL1D");
    assert_eq!(p["lider"]["nome"], "Ana Exemplo");
    assert_eq!(nomes(&p["membros"]), ["Bia Exemplo"]);

    let d11 = a.dia("consulta", "2026-12-11").await;
    let p = plantao(&d11["plantoes"], "PL1D");
    assert_eq!(p["lider"], Value::Null);
    assert_eq!(nomes(&p["membros"]), ["Ana Exemplo", "Bia Exemplo"]);

    // Equipe que nunca teve líder.
    let d8 = a.dia("consulta", "2026-12-08").await;
    let p = plantao(&d8["plantoes"], "PL2D");
    assert_eq!(p["lider"], Value::Null);
    assert_eq!(nomes(&p["membros"]), ["Fábio Exemplo"]);

    // A lista de equipes traz a líder vigente hoje e o histórico.
    let equipes = a.ok("consulta", "GET", "/api/v1/equipes", None).await;
    let e = equipes.as_array().unwrap().iter().find(|e| e["codigo"] == "PL1D").unwrap();
    assert!(e["versao_lideres"].is_string());
    assert_eq!(e["lideres"].as_array().unwrap().len(), 2);

    // Correção no lugar: a linha que começa no dia 9 troca de pessoa, sem abrir outra.
    let e = a
        .ok(
            "direcao",
            "POST",
            &format!("/api/v1/equipes/{pl1d}/lider"),
            Some(json!({ "pessoa_id": eva, "a_partir_de": "2026-12-09", "tipo": "correcao", "motivo": "líder trocada" })),
        )
        .await;
    assert_eq!(e["lideres"].as_array().unwrap().len(), 2);
    let d9 = a.dia("consulta", "2026-12-09").await;
    assert_eq!(plantao(&d9["plantoes"], "PL1D")["lider"]["nome"], "Eva Exemplo");
    assert_eq!(nomes(&plantao(&d9["plantoes"], "PL1D")["membros"]), ["Ana Exemplo", "Bia Exemplo"]);
}

#[tokio::test]
async fn consulta_ve_telefone_mas_nao_whatsapp_separado_nem_o_tipo_da_ausencia() {
    let a = ambiente();
    let [pl1d, ..] = quatro_equipes(&a).await;
    let (ana, ana_vinculo) = a.pessoa("Ana Exemplo", "plantao_12x36", Some(&pl1d), "(00) 0000-0001").await;
    let (bia, _) = a.pessoa("Bia Exemplo", "plantao_12x36", Some(&pl1d), "(00) 0000-0002").await;
    for (pessoa, campo, valor) in
        [(&ana, "whatsapp", json!("(00) 0000-0011")), (&bia, "whatsapp_mesmo_telefone", json!(true))]
    {
        let versao = a.ok("direcao", "GET", &format!("/api/v1/pessoas/{pessoa}"), None).await["versao"]
            .as_i64()
            .unwrap();
        a.ok(
            "administrativo",
            "PATCH",
            &format!("/api/v1/pessoas/{pessoa}"),
            Some(json!({ "campo": campo, "valor": valor, "versao": versao })),
        )
        .await;
    }
    a.ok(
        "administrativo",
        "POST",
        &format!("/api/v1/vinculos/{ana_vinculo}/ocorrencias"),
        Some(json!({ "tipo_id": TIPO_SUSPENSAO, "inicio": "2026-12-06", "fim": "2026-12-10" })),
    )
    .await;

    let membro = |v: &Value, nome: &str| -> Value {
        plantao(&v["plantoes"], "PL1D")["membros"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["nome"] == nome)
            .unwrap()
            .clone()
    };
    let c = a.dia("consulta", "2026-12-07").await;
    let ana_c = membro(&c, "Ana Exemplo");
    assert_eq!(ana_c["telefone"], "(00) 0000-0001");
    assert_eq!(ana_c["whatsapp"], Value::Null, "WhatsApp separado é da classe pessoal");
    assert_eq!(ana_c["ausencia"], "Ausência");
    assert_eq!(membro(&c, "Bia Exemplo")["whatsapp"], "(00) 0000-0002", "mesmo número do telefone");
    assert_eq!(membro(&c, "Bia Exemplo")["ausencia"], Value::Null);

    let d = a.dia("direcao", "2026-12-07").await;
    let ana_d = membro(&d, "Ana Exemplo");
    assert_eq!(ana_d["whatsapp"], "(00) 0000-0011");
    assert_eq!(ana_d["ausencia"], "Suspensão");
    // Fora do período do afastamento, nada.
    assert_eq!(membro(&a.dia("direcao", "2026-12-11").await, "Ana Exemplo")["ausencia"], Value::Null);
}

#[tokio::test]
async fn adicionais_do_vinculo_so_como_registro() {
    let a = ambiente();
    let (pessoa, vinculo) = a.pessoa("Ana Exemplo", "expediente_5x2", None, "(00) 0000-0001").await;
    let criar = format!("/api/v1/vinculos/{vinculo}/adicionais");
    let perfil = format!("/api/v1/pessoas/{pessoa}");

    let corpo = json!({ "tipo": "insalubridade", "parametros": "grau de exemplo", "inicio": "2026-11-02" });
    let (s, _) = a.pedir("consulta", "POST", &criar, Some(corpo.clone())).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, primeiro) = a.pedir("administrativo", "POST", &criar, Some(corpo)).await;
    assert_eq!(s, StatusCode::CREATED, "{primeiro}");
    // Antes do vínculo: recusa.
    let (s, _) = a
        .pedir(
            "administrativo",
            "POST",
            &criar,
            Some(json!({ "tipo": "quinquenio", "inicio": "2026-01-01" })),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    // Mudança: a linha aberta do mesmo tipo é fechada na data da nova.
    a.ok(
        "administrativo",
        "POST",
        &criar,
        Some(
            json!({ "tipo": "insalubridade", "parametros": "outro grau de exemplo", "inicio": "2026-12-01" }),
        ),
    )
    .await;
    a.ok("administrativo", "POST", &criar, Some(json!({ "tipo": "adiantamento", "inicio": "2026-11-02" })))
        .await;
    let p = a.ok("direcao", "GET", &perfil, None).await;
    let ad = p["vinculos"][0]["adicionais"].as_array().unwrap().clone();
    assert_eq!(ad.len(), 3, "{ad:?}");
    let antigo = ad.iter().find(|x| x["id"] == primeiro["id"]).unwrap();
    assert_eq!(antigo["fim"], "2026-12-01");

    // Sobreposição que não é a linha aberta mais antiga: 409.
    let (s, e) = a
        .pedir(
            "administrativo",
            "POST",
            &criar,
            Some(json!({ "tipo": "insalubridade", "inicio": "2026-11-10" })),
        )
        .await;
    assert_eq!((s, e["erro"].as_str()), (StatusCode::CONFLICT, Some("adicional_sobreposto")));

    // Correção no lugar, com versão.
    let caminho = format!("/api/v1/adicionais/{}", primeiro["id"].as_str().unwrap());
    let p = a
        .ok(
            "administrativo",
            "PATCH",
            &caminho,
            Some(json!({ "tipo": "insalubridade", "parametros": "grau corrigido", "observacao": "conferido",
                         "inicio": "2026-11-02", "fim": "2026-12-01", "versao": antigo["versao"] })),
        )
        .await;
    let corrigido = p["vinculos"][0]["adicionais"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == primeiro["id"])
        .unwrap()
        .clone();
    assert_eq!(corrigido["parametros"], "grau corrigido");
    let (s, _) = a
        .pedir(
            "administrativo",
            "PATCH",
            &caminho,
            Some(json!({ "tipo": "insalubridade", "inicio": "2026-11-02", "fim": "2026-12-01", "versao": antigo["versao"] })),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "versão velha");

    // A Consulta não vê adicionais (classe remuneração).
    let c = a.ok("consulta", "GET", &perfil, None).await;
    assert!(c["vinculos"][0]["adicionais"].as_array().unwrap().is_empty());

    // Excluir.
    a.ok("administrativo", "DELETE", &caminho, None).await;
    let p = a.ok("direcao", "GET", &perfil, None).await;
    assert_eq!(p["vinculos"][0]["adicionais"].as_array().unwrap().len(), 2);
    assert!(
        p["historico"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["campo"] == "adicional" && e["acao"] == "exclusao"),
        "o histórico mostra os adicionais"
    );
    let c = a.ok("consulta", "GET", &perfil, None).await;
    assert!(c["historico"].as_array().unwrap().iter().all(|e| e["campo"] != "adicional"));
}

#[tokio::test]
async fn quadro_por_equipe_e_movimentos_com_a_partir_de() {
    let a = ambiente();
    let pl1 = a.equipe("QA1", "D", "2026-11-02").await;
    let pl2 = a.equipe("QA2", "D", "2026-11-03").await;
    let vazia = a.equipe("QA3", "N", "2026-11-02").await;
    let (ana, ana_v) = a.pessoa("Ana Quadro", "plantao_12x36", Some(&pl1), "(00) 0000-0011").await;
    let (_, beto_v) = a.pessoa("Beto Quadro", "expediente_5x2", None, "(00) 0000-0012").await;

    // Quadro: grupos por equipe, equipe vazia e "sem equipe".
    let q = a.ok("consulta", "GET", "/api/v1/quadro?em=2026-11-20", None).await;
    let eq = |q: &Value, id: &str| {
        q["equipes"].as_array().unwrap().iter().find(|e| e["equipe_id"] == id).cloned().unwrap()
    };
    assert_eq!(eq(&q, &pl1)["membros"][0]["vinculo_id"], ana_v.as_str());
    assert_eq!(eq(&q, &pl1)["membros"][0]["iniciais"], "AQ");
    assert!(eq(&q, &pl1)["membros"][0]["matricula"].is_i64());
    assert_eq!(eq(&q, &vazia)["membros"], json!([]));
    assert_eq!(q["sem_equipe"][0]["vinculo_id"], beto_v.as_str());
    let antes = a.ok("consulta", "GET", "/api/v1/quadro?em=2026-10-01", None).await;
    assert_eq!(antes["sem_equipe"], json!([]), "antes da admissão ninguém aparece");

    // Mover Ana para QA2 a partir de 25/11 (mudança): antes fica em QA1.
    let versao = eq(&q, &pl1)["membros"][0]["versao_escala"].clone();
    let mov = json!({ "acao": "escala", "vinculo_id": ana_v, "a_partir_de": "2026-11-25", "tipo": "mudanca",
                      "valor": { "tipo": "plantao_12x36", "equipe_id": pl2 }, "versao": versao });
    let (s, q) = a.pedir("administrativo", "POST", "/api/v1/quadro/movimentos", Some(mov.clone())).await;
    assert_eq!(s, StatusCode::CREATED, "{q}");
    assert_eq!(eq(&q, &pl2)["membros"][0]["vinculo_id"], ana_v.as_str());
    let q = a.ok("consulta", "GET", "/api/v1/quadro?em=2026-11-24", None).await;
    assert_eq!(eq(&q, &pl1)["membros"][0]["vinculo_id"], ana_v.as_str());

    // Versão velha: conflito. Mudança no passado sobrepondo a nova vigência também.
    let (s, _) = a.pedir("administrativo", "POST", "/api/v1/quadro/movimentos", Some(mov)).await;
    assert_eq!(s, StatusCode::CONFLICT);

    // Equipe inativa: recusada.
    a.ok("direcao", "PATCH", &format!("/api/v1/equipes/{vazia}"), Some(json!({ "ativa": false }))).await;
    let (s, v) = a
        .pedir("administrativo", "POST", "/api/v1/quadro/movimentos", Some(json!({ "acao": "escala", "vinculo_id": beto_v,
            "a_partir_de": "2026-11-26", "tipo": "mudanca", "valor": { "tipo": "plantao_12x36", "equipe_id": vazia } })))
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");

    // Líder pela mesma via: só a Direção.
    let lider = json!({ "acao": "lider", "equipe_id": pl2, "pessoa_id": ana, "a_partir_de": "2026-11-25", "tipo": "mudanca" });
    let (s, _) = a.pedir("administrativo", "POST", "/api/v1/quadro/movimentos", Some(lider.clone())).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let q = a.ok("direcao", "POST", "/api/v1/quadro/movimentos", Some(lider)).await;
    assert_eq!(eq(&q, &pl2)["membros"][0]["lider"], true);

    // Pessoa desligada: some do quadro depois do desligamento e não pode ser movida depois dele.
    a.ok(
        "administrativo",
        "POST",
        &format!("/api/v1/vinculos/{beto_v}/desligar"),
        Some(json!({ "data": "2026-11-27", "motivo": "Pedido de demissão (fictício)" })),
    )
    .await;
    let q = a.ok("consulta", "GET", "/api/v1/quadro?em=2026-11-28", None).await;
    assert_eq!(q["sem_equipe"], json!([]));
    let (s, v) = a
        .pedir("administrativo", "POST", "/api/v1/quadro/movimentos", Some(json!({ "acao": "escala", "vinculo_id": beto_v,
            "a_partir_de": "2026-12-01", "tipo": "mudanca", "valor": { "tipo": "plantao_12x36", "equipe_id": pl1 } })))
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
}

#[tokio::test]
async fn turno_da_equipe_coerente_com_o_horario_e_corrigivel() {
    let a = ambiente();
    // Noturno que termina no mesmo dia (e diurno que atravessa a meia-noite): recusados.
    for (turno, inicio, fim) in [("N", "07:00", "19:00"), ("D", "19:00", "07:00")] {
        let (s, v) = a
            .pedir(
                "direcao",
                "POST",
                "/api/v1/equipes",
                Some(json!({ "codigo": "TX1", "turno": turno,
                "hora_inicio": inicio, "hora_fim": fim, "ancora": "2026-11-02" })),
            )
            .await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
        assert!(v.to_string().contains("meia-noite"), "{v}");
    }
    // Corrigir turno e horário juntos: aceito. Só o turno, incoerente: recusado.
    let e = a.equipe("TX2", "D", "2026-11-02").await;
    let (s, v) =
        a.pedir("direcao", "PATCH", &format!("/api/v1/equipes/{e}"), Some(json!({ "turno": "N" }))).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    let v = a
        .ok(
            "direcao",
            "PATCH",
            &format!("/api/v1/equipes/{e}"),
            Some(json!({ "turno": "N", "hora_inicio": "19:00", "hora_fim": "07:00" })),
        )
        .await;
    assert_eq!(v["turno"], "N");
}

#[tokio::test]
async fn cargo_com_padroes_e_heranca_do_regime() {
    let a = ambiente();
    let padroes = json!({ "codigo": "13", "ordem": 2, "vinculo_padrao": "clt", "regime": "jornada_programada",
        "dias_trabalho": "Primeira quinta do mês", "hora_inicio": "08:00", "hora_fim": "12:00",
        "carga_horaria": { "minutos": 240, "unidade": "mensal" }, "observacao": "Fictício",
        "departamento_padrao_id": null, "extra_em_holerite": false });
    let c = a
        .ok(
            "direcao",
            "POST",
            "/api/v1/cargos",
            Some(json!({ "nome": "Cargo Padrão", "salario_centavos": 100000,
            "a_partir_de": "2025-01-01", "padroes": padroes })),
        )
        .await;
    assert_eq!(c["padroes"], padroes);
    let cargo = c["id"].as_str().unwrap().to_string();
    // Código único.
    let (s, _) = a
        .pedir(
            "direcao",
            "POST",
            "/api/v1/cargos",
            Some(json!({ "nome": "Outro", "padroes": { "codigo": "13" } })),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT);
    // Hora inválida.
    let (s, _) = a
        .pedir(
            "direcao",
            "POST",
            "/api/v1/cargos",
            Some(json!({ "nome": "Outro", "padroes": { "hora_fim": "25:00" } })),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    // O vínculo criado sem escala herda o regime; com escala, sobrescreve.
    let p = a
        .ok(
            "administrativo",
            "POST",
            "/api/v1/pessoas",
            Some(json!({ "nome": "Herda Regime", "tipo": "informal",
            "inicio": "2026-11-02", "cargo_id": cargo, "telefone": "(00) 0000-0021" })),
        )
        .await;
    let q = a.ok("consulta", "GET", "/api/v1/quadro?em=2026-11-10", None).await;
    let m = q["sem_equipe"].as_array().unwrap().iter().find(|m| m["pessoa_id"] == p["id"]).cloned().unwrap();
    assert_eq!(m["tipo_escala"], "jornada_programada");
    // Alterar os padrões não mexe no vínculo existente.
    a.ok(
        "direcao",
        "PATCH",
        &format!("/api/v1/cargos/{cargo}"),
        Some(json!({ "padroes": { "regime": "expediente_5x2" } })),
    )
    .await;
    let q = a.ok("consulta", "GET", "/api/v1/quadro?em=2026-11-10", None).await;
    let m = q["sem_equipe"].as_array().unwrap().iter().find(|m| m["pessoa_id"] == p["id"]).cloned().unwrap();
    assert_eq!(m["tipo_escala"], "jornada_programada");
}

#[tokio::test]
async fn quadro_por_departamento_mover_desfazer_e_sugestao_do_cargo() {
    let a = ambiente();
    let depto = |nome: &str, ordem: i64| json!({ "nome": nome, "ordem": ordem });
    let cuidado = a.ok("direcao", "POST", "/api/v1/departamentos", Some(depto("Cuidado", 2))).await;
    let cozinha = a.ok("direcao", "POST", "/api/v1/departamentos", Some(depto("Cozinha", 1))).await;
    let vazio = a.ok("direcao", "POST", "/api/v1/departamentos", Some(depto("Lavanderia", 3))).await;
    let (cuidado, cozinha, vazio) =
        (cuidado["id"].as_str().unwrap(), cozinha["id"].as_str().unwrap(), vazio["id"].as_str().unwrap());
    // Só a Direção cadastra.
    let (s, _) = a.pedir("administrativo", "POST", "/api/v1/departamentos", Some(depto("Outro", 4))).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = a.pedir("direcao", "POST", "/api/v1/departamentos", Some(depto("Outro", 10_000))).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    // Cargo com departamento padrão: o vínculo sem departamento herda; com departamento, vale o informado.
    let c = a
        .ok(
            "direcao",
            "POST",
            "/api/v1/cargos",
            Some(json!({ "nome": "Cuidador Exemplo", "padroes": { "departamento_padrao_id": cuidado } })),
        )
        .await;
    assert_eq!(c["padroes"]["departamento_padrao_id"], cuidado);
    let cargo = c["id"].as_str().unwrap().to_string();
    let (s, _) = a
        .pedir(
            "direcao",
            "POST",
            "/api/v1/cargos",
            Some(json!({ "nome": "Cargo Ruim", "padroes": { "departamento_padrao_id": "nao-existe" } })),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let nova = |nome: &str, cargo: &str, departamento: Option<&str>| {
        json!({ "nome": nome, "tipo": "informal", "inicio": "2026-11-02", "cargo_id": cargo,
                "tipo_escala": "expediente_5x2", "departamento_id": departamento })
    };
    let herda =
        a.ok("administrativo", "POST", "/api/v1/pessoas", Some(nova("Ana Herda", &cargo, None))).await;
    let informa = a
        .ok("administrativo", "POST", "/api/v1/pessoas", Some(nova("Bia Informa", &cargo, Some(cozinha))))
        .await;
    let sem = a.ok("administrativo", "POST", "/api/v1/pessoas", Some(nova("Caio Sem", &a.cargo, None))).await;
    let sem_v = sem["vinculo_id"].as_str().unwrap().to_string();

    // Responsável e ordem.
    let d = a
        .ok(
            "direcao",
            "PATCH",
            &format!("/api/v1/departamentos/{cuidado}"),
            Some(json!({ "responsavel_pessoa_id": herda["id"] })),
        )
        .await;
    assert_eq!(
        (d["responsavel_pessoa_id"].clone(), d["responsavel_nome"].clone()),
        (herda["id"].clone(), json!("Ana Herda"))
    );
    let (s, _) = a
        .pedir(
            "direcao",
            "PATCH",
            &format!("/api/v1/departamentos/{cuidado}"),
            Some(json!({ "responsavel_pessoa_id": "nao-existe" })),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let d = a
        .ok("direcao", "PATCH", &format!("/api/v1/departamentos/{vazio}"), Some(json!({ "ordem": -1 })))
        .await;
    assert_eq!(d["ordem"], Value::Null);
    let lista = a.ok("consulta", "GET", "/api/v1/departamentos", None).await;
    let nomes_lista: Vec<&str> =
        lista.as_array().unwrap().iter().map(|d| d["nome"].as_str().unwrap()).collect();
    assert_eq!(nomes_lista, ["Cozinha", "Cuidado", "Lavanderia"], "pela ordem; sem ordem por último");

    // Quadro por departamento: pela ordem, com o vazio e "sem departamento"; plantões ficam de fora.
    let q = a.ok("consulta", "GET", "/api/v1/quadro?em=2026-11-20&agrupar=departamento", None).await;
    assert_eq!(q["agrupar"], "departamento");
    assert_eq!(q["equipes"], json!([]));
    let col = |q: &Value, id: &str| -> Vec<String> {
        q["departamentos"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["departamento_id"] == id)
            .map(|d| nomes(&d["membros"]))
            .unwrap_or_default()
    };
    let ordem: Vec<&str> =
        q["departamentos"].as_array().unwrap().iter().map(|d| d["nome"].as_str().unwrap()).collect();
    assert_eq!(ordem, ["Cozinha", "Cuidado", "Lavanderia"]);
    assert_eq!(col(&q, cuidado), ["Ana Herda"]);
    assert_eq!(col(&q, cozinha), ["Bia Informa"]);
    assert!(col(&q, vazio).is_empty());
    assert_eq!(nomes(&q["sem_departamento"]), ["Caio Sem"]);
    assert_eq!(q["departamentos"][1]["responsavel_nome"], "Ana Herda");
    // Por plantão (o padrão, como antes): sem departamentos.
    let q2 = a.ok("consulta", "GET", "/api/v1/quadro?em=2026-11-20", None).await;
    assert_eq!((q2["agrupar"].clone(), q2["departamentos"].clone()), (json!("plantao"), json!([])));
    assert_eq!(nomes(&q2["sem_equipe"]).len(), 3);

    // Mover Caio para a Cozinha a partir de 25/11: Consulta não pode; antes da data continua sem.
    let membro = q["sem_departamento"][0].clone();
    assert_eq!(membro["departamento_id"], Value::Null);
    let mov = json!({ "acao": "departamento", "vinculo_id": sem_v, "departamento_id": cozinha,
                      "a_partir_de": "2026-11-25", "tipo": "mudanca", "versao": membro["versao_departamento"] });
    let (s, _) = a.pedir("consulta", "POST", "/api/v1/quadro/movimentos", Some(mov.clone())).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, q) = a.pedir("administrativo", "POST", "/api/v1/quadro/movimentos", Some(mov.clone())).await;
    assert_eq!(s, StatusCode::CREATED, "{q}");
    assert_eq!(q["agrupar"], "departamento");
    assert_eq!(col(&q, cozinha), ["Bia Informa", "Caio Sem"]);
    let antes = a.ok("consulta", "GET", "/api/v1/quadro?em=2026-11-24&agrupar=departamento", None).await;
    assert_eq!(nomes(&antes["sem_departamento"]), ["Caio Sem"]);
    // Versão velha: conflito.
    let (s, _) = a.pedir("administrativo", "POST", "/api/v1/quadro/movimentos", Some(mov)).await;
    assert_eq!(s, StatusCode::CONFLICT);
    // Desativado: recusado como destino.
    a.ok("direcao", "PATCH", &format!("/api/v1/departamentos/{vazio}"), Some(json!({ "ativo": false })))
        .await;
    let caio = q["departamentos"][0]["membros"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["vinculo_id"] == sem_v.as_str())
        .cloned()
        .unwrap();
    let (s, v) = a
        .pedir(
            "administrativo",
            "POST",
            "/api/v1/quadro/movimentos",
            Some(json!({ "acao": "departamento",
            "vinculo_id": sem_v, "departamento_id": vazio, "a_partir_de": "2026-11-26", "tipo": "mudanca",
            "versao": caio["versao_departamento"] })),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");

    // Desfazer = correção na mesma data, de volta a "sem departamento".
    let q = a
        .ok(
            "administrativo",
            "POST",
            "/api/v1/quadro/movimentos",
            Some(json!({ "acao": "departamento",
            "vinculo_id": sem_v, "departamento_id": null, "a_partir_de": "2026-11-25", "tipo": "correcao",
            "versao": caio["versao_departamento"] })),
        )
        .await;
    assert_eq!(nomes(&q["sem_departamento"]), ["Caio Sem"]);
    assert_eq!(col(&q, cozinha), ["Bia Informa"]);
    // Departamento desativado e vazio some do quadro; desativado com gente continua, marcado.
    assert!(q["departamentos"].as_array().unwrap().iter().all(|d| d["departamento_id"] != vazio));
    a.ok("direcao", "PATCH", &format!("/api/v1/departamentos/{cozinha}"), Some(json!({ "ativo": false })))
        .await;
    let q = a.ok("consulta", "GET", "/api/v1/quadro?em=2026-11-20&agrupar=departamento", None).await;
    let coz = q["departamentos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["departamento_id"] == cozinha)
        .cloned()
        .unwrap();
    assert_eq!(
        (coz["ativo"].clone(), nomes(&coz["membros"])),
        (json!(false), vec!["Bia Informa".to_string()])
    );
    let _ = informa;
}

#[tokio::test]
async fn afastado_sai_da_escala_do_quadro_e_da_lista_ate_voltar() {
    let a = ambiente();
    let pl = a.equipe("QD1", "D", "2026-12-02").await;
    let (ana, ana_v) = a.pessoa("Ana Afastada", "plantao_12x36", Some(&pl), "(00) 0000-0021").await;
    let (_, bia_v) = a.pessoa("Bia Presente", "plantao_12x36", Some(&pl), "(00) 0000-0022").await;
    let nomes = |v: &Value| -> Vec<String> {
        v.as_array().unwrap().iter().map(|m| m["nome"].as_str().unwrap().to_string()).collect()
    };
    // 2026-12-02 é plantão da equipe (âncora). Antes do afastamento, as duas trabalham.
    let antes = a.dia("direcao", "2026-12-04").await;
    assert_eq!(nomes(&plantao(&antes["plantoes"], "QD1")["membros"]).len(), 2);

    // Afastamento sem volta a partir de 10/12.
    let r = a
        .ok(
            "administrativo",
            "POST",
            &format!("/api/v1/vinculos/{ana_v}/ocorrencias"),
            Some(json!({ "tipo_id": TIPO_DOENCA, "inicio": "2026-12-10" })),
        )
        .await;
    let ocorrencia = r["id"].as_str().unwrap().to_string();

    // Escala: no dia 12 só a Bia; no dia 8 as duas (o afastamento ainda não começou).
    let dia12 = a.dia("direcao", "2026-12-12").await;
    assert_eq!(nomes(&plantao(&dia12["plantoes"], "QD1")["membros"]), ["Bia Presente"]);
    let dia8 = a.dia("direcao", "2026-12-08").await;
    assert_eq!(nomes(&plantao(&dia8["plantoes"], "QD1")["membros"]).len(), 2);

    // Quadro: a Ana sai; a Bia fica.
    let q = a.ok("consulta", "GET", "/api/v1/quadro?em=2026-12-12", None).await;
    let no_quadro: Vec<&str> = q["equipes"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|e| e["membros"].as_array().unwrap())
        .map(|m| m["vinculo_id"].as_str().unwrap())
        .collect();
    assert_eq!(no_quadro, [bia_v.as_str()]);

    // Lista: "Ativos" não traz a Ana, "Afastados" traz só ela, "Todos" traz as duas.
    let ativos = a.ok("direcao", "GET", "/api/v1/pessoas?visao=equipe_atual&em=2026-12-12", None).await;
    assert_eq!(nomes(&ativos), ["Bia Presente"]);
    let afastados = a.ok("direcao", "GET", "/api/v1/pessoas?visao=afastados&em=2026-12-12", None).await;
    assert_eq!(nomes(&afastados), ["Ana Afastada"]);
    assert_eq!(afastados[0]["situacao"], "afastado");
    let todos = a.ok("direcao", "GET", "/api/v1/pessoas?visao=todos&em=2026-12-12", None).await;
    assert_eq!(nomes(&todos).len(), 2);
    // Antes do afastamento, é ativa.
    let ativos_antes = a.ok("direcao", "GET", "/api/v1/pessoas?visao=equipe_atual&em=2026-12-08", None).await;
    assert_eq!(nomes(&ativos_antes).len(), 2);
    // O vínculo segue aberto: a ficha mostra a situação, não um desligamento.
    let ficha = a.ok("direcao", "GET", &format!("/api/v1/pessoas/{ana}?em=2026-12-12"), None).await;
    assert_eq!(ficha["situacao"], "afastado");

    // Com o retorno lançado (fim 11/12), volta a ativa e à escala.
    a.ok(
        "administrativo",
        "PATCH",
        &format!("/api/v1/ocorrencias/{ocorrencia}"),
        Some(json!({ "tipo_id": TIPO_DOENCA, "inicio": "2026-12-10", "fim": "2026-12-11", "versao": 1 })),
    )
    .await;
    let dia14 = a.dia("direcao", "2026-12-14").await;
    assert_eq!(nomes(&plantao(&dia14["plantoes"], "QD1")["membros"]).len(), 2);
    let ativos_depois =
        a.ok("direcao", "GET", "/api/v1/pessoas?visao=equipe_atual&em=2026-12-14", None).await;
    assert_eq!(nomes(&ativos_depois).len(), 2);
}

/// Um município qualquer da tabela estática (código IBGE e UF).
fn um_municipio(a: &Ambiente) -> (String, String) {
    a.estado
        .banco
        .ler_sync(|c| {
            Ok(c.query_row("SELECT codigo_ibge, uf FROM municipio ORDER BY codigo_ibge LIMIT 1", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?)
        })
        .unwrap()
}

#[tokio::test]
async fn feriado_facultativo_nao_tira_o_dia_util_e_mudar_o_tipo_muda_o_5x2() {
    let a = ambiente();
    a.pessoa("Ana Expediente", "expediente_5x2", None, "(00) 0000-0041").await;
    // Quarta, 9/12/2026.
    let f = a
        .ok(
            "direcao",
            "POST",
            "/api/v1/feriados",
            Some(json!({ "data": "2026-12-09", "nome": "Dia de exemplo", "abrangencia": "municipal" })),
        )
        .await;
    assert_eq!(f["tipo"], "feriado", "sem o campo, vale como feriado");
    let id = f["id"].as_str().unwrap().to_string();
    let dia = a.dia("direcao", "2026-12-09").await;
    assert_eq!(dia["expediente"]["dia_util"], false, "{dia}");
    assert_eq!(nomes(&dia["expediente"]["membros"]), Vec::<String>::new());

    // Facultativo: o dia volta a ser útil, com o selo (tipo) na lista do dia.
    let f = a
        .ok(
            "direcao",
            "PATCH",
            &format!("/api/v1/feriados/{id}"),
            Some(json!({ "tipo": "facultativo", "versao": f["versao"] })),
        )
        .await;
    assert_eq!(f["tipo"], "facultativo");
    let dia = a.dia("consulta", "2026-12-09").await;
    assert_eq!(dia["expediente"]["dia_util"], true, "{dia}");
    assert_eq!(nomes(&dia["expediente"]["membros"]), ["Ana Expediente"]);
    assert_eq!(dia["expediente"]["feriados"][0]["tipo"], "facultativo");

    // De volta a feriado: o efeito volta e a mudança fica na auditoria.
    a.ok(
        "direcao",
        "PATCH",
        &format!("/api/v1/feriados/{id}"),
        Some(json!({ "tipo": "feriado", "versao": f["versao"] })),
    )
    .await;
    assert_eq!(a.dia("direcao", "2026-12-09").await["expediente"]["dia_util"], false);
    let n: i64 = a
        .estado
        .banco
        .ler_sync(|c| {
            Ok(c.query_row(
                "SELECT count(*) FROM auditoria WHERE entidade = 'feriado' AND acao = 'correcao'
                   AND json_extract(depois, '$.tipo') IS NOT json_extract(antes, '$.tipo')",
                [],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(n, 2);
}

#[tokio::test]
async fn feriado_com_uf_municipio_e_fonte_e_com_as_regras_de_lugar() {
    let a = ambiente();
    let (ibge, uf) = um_municipio(&a);
    let f = a
        .ok(
            "direcao",
            "POST",
            "/api/v1/feriados",
            Some(json!({ "data": "2026-12-10", "nome": "Padroeiro de exemplo", "abrangencia": "municipal",
                         "municipio_ibge": ibge, "fonte": "  Lei municipal de exemplo  " })),
        )
        .await;
    assert_eq!((f["uf"].as_str(), f["municipio_ibge"].as_str()), (Some(uf.as_str()), Some(ibge.as_str())));
    assert_eq!(f["fonte"], "Lei municipal de exemplo");
    let (s, _) = a
        .pedir(
            "direcao",
            "POST",
            "/api/v1/feriados",
            Some(json!({ "data": "2026-12-11", "nome": "Nacional com lugar", "abrangencia": "nacional", "uf": uf })),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, _) = a
        .pedir(
            "direcao",
            "POST",
            "/api/v1/feriados",
            Some(
                json!({ "data": "2026-12-11", "nome": "Município que não existe", "abrangencia": "municipal",
                         "municipio_ibge": "0000000" }),
            ),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    // Texto vazio apaga; o campo ausente mantém.
    let id = f["id"].as_str().unwrap();
    let g = a
        .ok(
            "direcao",
            "PATCH",
            &format!("/api/v1/feriados/{id}"),
            Some(json!({ "fonte": "", "versao": f["versao"] })),
        )
        .await;
    assert!(g["fonte"].is_null() && g["municipio_ibge"] == ibge.as_str(), "{g}");
}

#[tokio::test]
async fn local_da_instituicao_so_a_direcao_muda_e_o_municipio_tem_de_ser_da_uf() {
    let a = ambiente();
    let (ibge, uf) = um_municipio(&a);
    let v = a.ok("consulta", "GET", "/api/v1/instituicao/local", None).await;
    assert!(v["uf"].is_null() && v["municipio_ibge"].is_null());
    let (s, _) =
        a.pedir("administrativo", "PATCH", "/api/v1/instituicao/local", Some(json!({ "uf": uf }))).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    // Só o município: a UF vem dele.
    let v =
        a.ok("direcao", "PATCH", "/api/v1/instituicao/local", Some(json!({ "municipio_ibge": ibge }))).await;
    assert_eq!((v["uf"].as_str(), v["municipio_ibge"].as_str()), (Some(uf.as_str()), Some(ibge.as_str())));
    assert!(v["municipio_nome"].is_string());
    // UF de outro lugar com o mesmo município: recusa.
    let outra = if uf == "SP" { "RJ" } else { "SP" };
    let (s, _) = a
        .pedir(
            "direcao",
            "PATCH",
            "/api/v1/instituicao/local",
            Some(json!({ "uf": outra, "municipio_ibge": ibge })),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let v = a.ok("direcao", "PATCH", "/api/v1/instituicao/local", Some(json!({}))).await;
    assert!(v["uf"].is_null() && v["municipio_ibge"].is_null(), "pedido vazio apaga: {v}");
}

fn linhas_de_feriados(a: &Ambiente) -> Vec<(String, String, String)> {
    a.estado
        .banco
        .ler_sync(|c| {
            let mut stmt = c.prepare("SELECT data, nome, tipo FROM feriado ORDER BY data, nome")?;
            Ok(stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<Result<Vec<_>, _>>()?)
        })
        .unwrap()
}

#[test]
fn gerar_feriados_do_ano_cria_fixos_e_moveis_sem_duplicar_e_sem_sexta_santa() {
    use zeris_servidor::feriados_lote::{self, Acao};
    let a = ambiente();
    // A Direção já cadastrou o Natal com outra grafia: não se duplica.
    a.estado
        .banco
        .escrever_sync(|tx| {
            let u = contas::usuario_por_login(tx, "direcao")?;
            zeris_servidor::escala::criar_feriado(
                tx,
                &u,
                &serde_json::from_value(json!({ "data": "2026-12-25", "nome": "Natal (cadastro antigo)",
                                                "abrangencia": "nacional" }))
                .unwrap(),
            )
        })
        .unwrap();
    let antes = linhas_de_feriados(&a).len();

    let r = a.estado.banco.com_conexao_escrita(|c| feriados_lote::gerar(c, 2026, "direcao", true)).unwrap();
    assert!(!r.aplicado, "simulação não grava");
    assert_eq!(linhas_de_feriados(&a).len(), antes);

    let r = a.estado.banco.com_conexao_escrita(|c| feriados_lote::gerar(c, 2026, "direcao", false)).unwrap();
    assert!(r.aplicado);
    let criados = r.linhas.iter().filter(|l| l.acao == Acao::Criar).count();
    // Nove fixos no ano (Consciência Negra é nacional desde 2024), menos o Natal já cadastrado, mais
    // quatro móveis.
    assert_eq!(criados, 8 + 4, "{:?}", r.linhas.iter().map(|l| (&l.data, &l.acao)).collect::<Vec<_>>());
    let todos = linhas_de_feriados(&a);
    let tem = |d: &str, nome: &str, tipo: &str| {
        todos.iter().any(|(x, n, t)| x == d && n.starts_with(nome) && t == tipo)
    };
    assert!(
        tem("2026-04-21", "Tiradentes", "feriado") && tem("2026-11-20", "Dia Nacional de Zumbi", "feriado")
    );
    assert!(tem("2026-02-16", "Carnaval", "facultativo") && tem("2026-02-17", "Carnaval", "facultativo"));
    assert!(
        tem("2026-02-18", "Quarta-feira de Cinzas", "facultativo")
            && tem("2026-06-04", "Corpus Christi", "facultativo")
    );
    assert!(!todos.iter().any(|(_, n, _)| n.contains("Sexta")), "Sexta-feira Santa é do município");
    assert_eq!(todos.iter().filter(|(d, ..)| d == "2026-12-25").count(), 1, "Natal não duplica");

    // De novo: nada a criar. Auditoria com origem `cli`.
    let r = a.estado.banco.com_conexao_escrita(|c| feriados_lote::gerar(c, 2026, "direcao", false)).unwrap();
    assert!(r.linhas.iter().all(|l| l.acao == Acao::SemMudanca));
    let cli: i64 = a
        .estado
        .banco
        .ler_sync(|c| {
            Ok(c.query_row(
                "SELECT count(*) FROM auditoria WHERE entidade = 'feriado' AND origem = 'cli' AND lote_id IS NOT NULL",
                [],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(cli, 12);
    // Antes de 2024 a Consciência Negra não é nacional.
    let r = a.estado.banco.com_conexao_escrita(|c| feriados_lote::gerar(c, 2023, "direcao", true)).unwrap();
    assert!(!r.linhas.iter().any(|l| l.nome.starts_with("Dia Nacional de Zumbi")));
    // Quem não é Direção não gera.
    assert!(
        a.estado
            .banco
            .com_conexao_escrita(|c| feriados_lote::gerar(c, 2026, "administrativo", true))
            .is_err()
    );
}

#[test]
fn importar_feriados_do_csv_cria_atualiza_e_e_tudo_ou_nada() {
    use zeris_servidor::feriados_lote::{self, Acao};
    let a = ambiente();
    let (ibge, uf) = um_municipio(&a);
    let csv = format!(
        "data;nome;tipo;abrangencia;uf;municipio_ibge;fonte\n\
         03/04/2026;Sexta-feira Santa;feriado;municipal;;{ibge};Lei municipal de exemplo\n\
         2026-09-08;Data estadual de exemplo;facultativo;estadual;{uf};;Lei estadual de exemplo\n"
    );
    let r =
        a.estado.banco.com_conexao_escrita(|c| feriados_lote::importar(c, &csv, "direcao", false)).unwrap();
    assert!(r.aplicado);
    assert_eq!(r.linhas.iter().filter(|l| l.acao == Acao::Criar).count(), 2);
    assert_eq!(
        linhas_de_feriados(&a),
        [
            ("2026-04-03".into(), "Sexta-feira Santa".into(), "feriado".into()),
            ("2026-09-08".into(), "Data estadual de exemplo".into(), "facultativo".into()),
        ]
    );
    // A UF do município veio do cadastro.
    let uf_gravada: String = a
        .estado
        .banco
        .ler_sync(|c| {
            Ok(c.query_row("SELECT uf FROM feriado WHERE nome = 'Sexta-feira Santa'", [], |r| r.get(0))?)
        })
        .unwrap();
    assert_eq!(uf_gravada, uf);

    // Mesmo arquivo: sem mudança. Outro tipo na mesma data e nome: atualiza.
    let r =
        a.estado.banco.com_conexao_escrita(|c| feriados_lote::importar(c, &csv, "direcao", false)).unwrap();
    assert!(r.linhas.iter().all(|l| l.acao == Acao::SemMudanca));
    let csv2 = csv.replace("feriado;municipal", "facultativo;municipal");
    let r =
        a.estado.banco.com_conexao_escrita(|c| feriados_lote::importar(c, &csv2, "direcao", false)).unwrap();
    assert_eq!(r.linhas.iter().filter(|l| l.acao == Acao::Atualizar).count(), 1);
    assert_eq!(linhas_de_feriados(&a)[0].2, "facultativo");

    // Uma linha com erro: nada é gravado, nem as boas.
    let ruim = "data;nome;abrangencia\n2026-10-01;Boa;nacional\n2026-13-45;Ruim;nacional\n";
    let r =
        a.estado.banco.com_conexao_escrita(|c| feriados_lote::importar(c, ruim, "direcao", false)).unwrap();
    assert_eq!(r.erros(), 1);
    assert!(!r.aplicado);
    assert_eq!(linhas_de_feriados(&a).len(), 2);
}

fn inicios(a: &Ambiente, sql: &str, id: &str) -> Vec<String> {
    a.estado
        .banco
        .ler_sync(|c| {
            let mut st = c.prepare(sql)?;
            Ok(st.query_map([id], |r| r.get(0))?.collect::<Result<Vec<String>, _>>()?)
        })
        .unwrap()
}

fn valor_da_escala(a: &Ambiente, vinculo: &str) -> (String, Option<String>, Option<String>) {
    a.estado
        .banco
        .ler_sync(|c| {
            Ok(c.query_row(
                "SELECT tipo_escala, equipe_id, turno FROM vinculo_escala WHERE vinculo_id = ?1",
                [vinculo],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?)
        })
        .unwrap()
}

#[tokio::test]
async fn estender_inicio_move_ancora_e_escala_sem_mudar_a_fase_do_ciclo() {
    use zeris_servidor::escalas_lote::{self, Acao, Item, Modo};
    let a = ambiente();
    // E1: âncora 08/12 (trabalha 08, 10, ..., 20). E2: âncora 09/12 (09, 11, ..., 21).
    let e1 = a.equipe("E1", "D", "2026-12-08").await;
    let e2 = a.equipe("E2", "D", "2026-12-09").await;
    let (_, v_antiga) = a.pessoa("Ana Antiga", "plantao_12x36", Some(&e1), "(00) 0000-0041").await;
    let (_, v_nova) = a.pessoa("Bia Nova", "plantao_12x36", Some(&e1), "(00) 0000-0042").await;
    let (_, v_cedo) = a.pessoa("Caio Cedo", "plantao_12x36", Some(&e1), "(00) 0000-0043").await;
    let (_, v_sem) = a.pessoa("Dani Sem", "plantao_12x36", Some(&e1), "(00) 0000-0044").await;
    let (_, v_e2) = a.pessoa("Eva Dois", "plantao_12x36", Some(&e2), "(00) 0000-0045").await;
    let sql_e = "SELECT inicio FROM vinculo_escala WHERE vinculo_id = ?1 ORDER BY inicio";
    let sql_a = "SELECT inicio FROM equipe_ancora WHERE equipe_id = ?1 ORDER BY inicio";
    // Bia foi admitida em 10/12 (a escala nasce com a admissão); Ana e Eva passam a ter escala
    // só a partir de 15/12; Caio começa em 02/11; Dani não tem escala.
    a.estado
        .banco
        .escrever_sync(|tx| {
            tx.execute("UPDATE vinculo SET inicio = '2026-12-10' WHERE id = ?1", [&v_nova])?;
            tx.execute("UPDATE vinculo_escala SET inicio = '2026-12-10' WHERE vinculo_id = ?1", [&v_nova])?;
            tx.execute("UPDATE vinculo_escala SET inicio = '2026-12-15' WHERE vinculo_id = ?1", [&v_antiga])?;
            tx.execute("UPDATE vinculo_escala SET inicio = '2026-12-15' WHERE vinculo_id = ?1", [&v_e2])?;
            tx.execute("DELETE FROM vinculo_escala WHERE vinculo_id = ?1", [&v_sem])?;
            Ok(())
        })
        .unwrap();
    let desde = zeris_dominio::ler_data("2026-12-01").unwrap();
    let trabalha = |dia: Value, equipe: &str| -> Vec<String> {
        {
            let m = &plantao(&dia["plantoes"], equipe)["membros"];
            if m.is_array() { nomes(m) } else { vec![] }
        }
    };
    let valor_antes = valor_da_escala(&a, &v_antiga);
    assert_eq!(valor_antes.1.as_deref(), Some(e1.as_str()));
    let antes20 = trabalha(a.dia("direcao", "2026-12-20").await, "E1");
    assert_eq!(antes20, ["Ana Antiga", "Bia Nova", "Caio Cedo"]);
    // Sem estender, 12/12 não tem escala de Ana.
    assert!(trabalha(a.dia("direcao", "2026-12-12").await, "E1").iter().all(|n| n != "Ana Antiga"));

    // Simulação: lista tudo e não grava.
    let r = a
        .estado
        .banco
        .com_conexao_escrita(|c| escalas_lote::estender_inicio(c, Modo::Desde(desde), &[], "direcao", true))
        .unwrap();
    assert!(!r.aplicado && r.erros() == 0);
    assert_eq!(inicios(&a, sql_a, &e1), ["2026-12-08"]);
    assert_eq!(inicios(&a, sql_e, &v_antiga), ["2026-12-15"]);
    let atualizar = |r: &escalas_lote::Relatorio| {
        r.linhas.iter().filter(|l| matches!(l.acao, Acao::Atualizar { .. })).count()
    };
    assert_eq!(atualizar(&r), 4, "2 âncoras + Ana + Eva (Bia já começa na admissão)");
    let sem: Vec<&str> =
        r.linhas.iter().filter(|l| l.acao == Acao::SemEscala).map(|l| l.quem.as_str()).collect();
    assert_eq!(sem, ["Dani Sem"]);

    // Só a equipe E1: E2 e a Eva ficam como estão.
    let r = a
        .estado
        .banco
        .com_conexao_escrita(|c| {
            escalas_lote::estender_inicio(c, Modo::Desde(desde), &["e1".to_string()], "direcao", false)
        })
        .unwrap();
    assert!(r.aplicado);
    assert_eq!(inicios(&a, sql_a, &e1), ["2026-12-01"], "âncora estendida");
    assert_eq!(inicios(&a, sql_a, &e2), ["2026-12-09"], "E2 intacta");
    assert_eq!(inicios(&a, sql_e, &v_antiga), ["2026-12-01"], "max(desde, admissão)");
    assert_eq!(inicios(&a, sql_e, &v_nova), ["2026-12-10"], "admitida depois: começa na admissão");
    assert_eq!(inicios(&a, sql_e, &v_cedo), ["2026-11-02"], "já começava antes: não muda");
    assert_eq!(inicios(&a, sql_e, &v_e2), ["2026-12-15"], "outra equipe: intacta");
    assert!(r.linhas.iter().all(|l| l.acao != Acao::SemEscala), "com filtro, não lista quem não tem escala");

    // A fase do ciclo é a mesma: 20/12 segue sendo dia de trabalho, 19/12 não, e o 02/12 passa a ter plantão.
    assert_eq!(trabalha(a.dia("direcao", "2026-12-20").await, "E1"), antes20);
    assert!(trabalha(a.dia("direcao", "2026-12-19").await, "E1").is_empty());
    assert_eq!(trabalha(a.dia("direcao", "2026-12-02").await, "E1"), ["Ana Antiga", "Caio Cedo"]);
    // O valor da escala ficou igual (tipo, equipe e turno).
    assert_eq!(valor_da_escala(&a, &v_antiga), valor_antes);

    // Auditoria: correção, origem cli, operação "inicio"; âncora de E1 + Ana = 2.
    let (n, origem_ok): (i64, bool) = a
        .estado
        .banco
        .ler_sync(|c| {
            Ok(c.query_row(
                "SELECT count(*), coalesce(min(origem = 'cli' AND acao = 'correcao'), 0)
                   FROM auditoria WHERE depois LIKE '%\"tipo\":\"inicio\"%'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?)
        })
        .unwrap();
    assert_eq!((n, origem_ok), (2, true));

    // Sem filtro: E2 e Eva se ajustam; E1 e as demais, sem mudança; Dani é listada; idempotente.
    let r = a
        .estado
        .banco
        .com_conexao_escrita(|c| escalas_lote::estender_inicio(c, Modo::Desde(desde), &[], "direcao", false))
        .unwrap();
    assert_eq!(atualizar(&r), 2, "âncora E2 + Eva");
    assert_eq!(inicios(&a, sql_a, &e2), ["2026-12-01"]);
    assert_eq!(inicios(&a, sql_e, &v_e2), ["2026-12-01"]);
    assert!(r.linhas.iter().any(|l| l.item == Item::Escala && l.acao == Acao::SemEscala));
    let r = a
        .estado
        .banco
        .com_conexao_escrita(|c| escalas_lote::estender_inicio(c, Modo::Desde(desde), &[], "direcao", false))
        .unwrap();
    assert_eq!(atualizar(&r), 0);
    assert_eq!(trabalha(a.dia("direcao", "2026-12-21").await, "E2"), ["Eva Dois"]);

    // Equipe inexistente: erro e nada é gravado; quem não é Direção não roda.
    let r = a
        .estado
        .banco
        .com_conexao_escrita(|c| {
            escalas_lote::estender_inicio(c, Modo::Desde(desde), &["zzz".to_string()], "direcao", false)
        })
        .unwrap();
    assert!(!r.aplicado && r.erros() == 1);
    assert!(
        a.estado
            .banco
            .com_conexao_escrita(|c| escalas_lote::estender_inicio(
                c,
                Modo::Desde(desde),
                &[],
                "consulta",
                true
            ))
            .is_err()
    );
}

#[tokio::test]
async fn estender_inicio_desde_admissao_usa_a_admissao_de_cada_um_e_a_menor_na_ancora() {
    use zeris_servidor::escalas_lote::{self, Acao, Item, Modo};
    let a = ambiente();
    let eq = a.equipe("A1", "D", "2026-12-08").await;
    let (_, v1) = a.pessoa("Ana Primeira", "plantao_12x36", Some(&eq), "(00) 0000-0051").await;
    let (_, v2) = a.pessoa("Bia Segunda", "plantao_12x36", Some(&eq), "(00) 0000-0052").await;
    let (_, v3) = a.pessoa("Caio Sem Data", "plantao_12x36", Some(&eq), "(00) 0000-0053").await;
    let (_, v4) = a.pessoa("Dani Afastada", "plantao_12x36", Some(&eq), "(00) 0000-0054").await;
    let (_, v5) = a.pessoa("Eva Desligada", "plantao_12x36", Some(&eq), "(00) 0000-0055").await;
    a.ok(
        "administrativo",
        "POST",
        &format!("/api/v1/vinculos/{v4}/ocorrencias"),
        Some(json!({ "tipo_id": TIPO_DOENCA, "inicio": "2026-12-10" })),
    )
    .await;
    a.estado
        .banco
        .escrever_sync(|tx| {
            tx.execute("UPDATE vinculo SET inicio = '2026-12-10' WHERE id = ?1", [&v2])?;
            tx.execute("UPDATE vinculo_escala SET inicio = '2026-12-10' WHERE vinculo_id = ?1", [&v2])?;
            tx.execute("UPDATE vinculo SET inicio = NULL WHERE id = ?1", [&v3])?;
            tx.execute("UPDATE vinculo_escala SET inicio = '0001-01-01' WHERE vinculo_id = ?1", [&v3])?;
            tx.execute(
                "UPDATE vinculo SET encerramento = '2026-12-12', motivo_encerramento = 'teste' WHERE id = ?1",
                [&v5],
            )?;
            for v in [&v1, &v4, &v5] {
                tx.execute("UPDATE vinculo_escala SET inicio = '2026-12-14' WHERE vinculo_id = ?1", [v])?;
            }
            tx.execute("UPDATE vinculo SET inicio = '2026-12-11' WHERE id = ?1", [&v5])?;
            tx.execute("UPDATE vinculo SET inicio = '2026-12-09' WHERE id = ?1", [&v4])?;
            // Ana: admitida em 02/11 (padrão do helper), escala só a partir de 14/12.
            Ok(())
        })
        .unwrap();
    let sql_e = "SELECT inicio FROM vinculo_escala WHERE vinculo_id = ?1 ORDER BY inicio";
    let sql_a = "SELECT inicio FROM equipe_ancora WHERE equipe_id = ?1 ORDER BY inicio";
    let ancora = |a: &Ambiente| -> String {
        a.estado
            .banco
            .ler_sync(|c| {
                Ok(c.query_row("SELECT data_ancora FROM equipe_ancora WHERE equipe_id = ?1", [&eq], |r| {
                    r.get(0)
                })?)
            })
            .unwrap()
    };
    let r = a
        .estado
        .banco
        .com_conexao_escrita(|c| escalas_lote::estender_inicio(c, Modo::Admissao, &[], "direcao", false))
        .unwrap();
    assert!(r.aplicado && r.erros() == 0);
    assert_eq!(inicios(&a, sql_e, &v1), ["2026-11-02"], "começa na admissão");
    assert_eq!(inicios(&a, sql_e, &v2), ["2026-12-10"], "já na admissão: sem mudança");
    assert_eq!(inicios(&a, sql_e, &v3), ["0001-01-01"], "admissão a confirmar: não mexe");
    assert_eq!(inicios(&a, sql_e, &v4), ["2026-12-14"], "afastada: fora");
    assert_eq!(inicios(&a, sql_e, &v5), ["2026-12-14"], "desligada: fora");
    assert_eq!(inicios(&a, sql_a, &eq), ["2026-11-02"], "menor admissão entre os estendidos");
    assert_eq!(ancora(&a), "2026-12-08", "data_ancora não muda");
    let linha = |q: &str| r.linhas.iter().find(|l| l.quem == q).unwrap();
    assert_eq!(linha("Caio Sem Data").acao, Acao::AdmissaoAConfirmar);
    assert!(r.linhas.iter().all(|l| l.quem != "Dani Afastada" && l.quem != "Eva Desligada"));
    assert_eq!(linha("A1").item, Item::Ancora);
    assert!(linha("A1").aviso.is_some(), "âncora antes da criação da equipe no sistema");
    // A fase do ciclo segue a âncora de 08/12: 20/12 trabalha, 19/12 não.
    let nomes_no = |v: &Value| -> usize {
        let m = &plantao(&v["plantoes"], "A1")["membros"];
        if m.is_array() { m.as_array().unwrap().len() } else { 0 }
    };
    assert!(nomes_no(&a.dia("direcao", "2026-12-20").await) > 0);
    assert_eq!(nomes_no(&a.dia("direcao", "2026-12-19").await), 0);
    // Rodar de novo não muda nada.
    let r = a
        .estado
        .banco
        .com_conexao_escrita(|c| escalas_lote::estender_inicio(c, Modo::Admissao, &[], "direcao", false))
        .unwrap();
    assert!(r.linhas.iter().all(|l| !matches!(l.acao, Acao::Atualizar { .. })));
}
