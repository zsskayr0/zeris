//! Folha do mês (F3, fatia 4; D40): noturno das 22h às 5h, extras 100% e 60%, faltas com datas,
//! falta parcial, feriado trabalhado, congelamento na aprovação e marca de "lançado".
//! Só pessoas fictícias.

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
        corpo: Option<Value>,
        chave: Option<&str>,
    ) -> (StatusCode, Vec<u8>) {
        let chave = chave.map(str::to_string).unwrap_or_else(|| format!("chave-{}", relogio::novo_id()));
        let mut req = Request::builder()
            .method(metodo)
            .uri(caminho)
            .header(header::ORIGIN, ORIGEM)
            .header(header::COOKIE, self.cookie(login))
            .header("idempotency-key", chave);
        if corpo.is_some() {
            req = req.header(header::CONTENT_TYPE, "application/json");
        }
        let req = req.body(corpo.map(|v| Body::from(v.to_string())).unwrap_or_else(Body::empty)).unwrap();
        let resp = rotas(self.estado.clone()).oneshot(req).await.unwrap();
        let status = resp.status();
        (status, resp.into_body().collect().await.unwrap().to_bytes().to_vec())
    }

    async fn pedir(
        &self,
        login: &str,
        metodo: &str,
        caminho: &str,
        corpo: Option<Value>,
    ) -> (StatusCode, Value) {
        let (s, b) = self.bruto(login, metodo, caminho, corpo, None).await;
        (s, serde_json::from_slice(&b).unwrap_or(Value::Null))
    }

    async fn ok(&self, login: &str, metodo: &str, caminho: &str, corpo: Option<Value>) -> Value {
        let (s, v) = self.pedir(login, metodo, caminho, corpo).await;
        assert!(s.is_success(), "{metodo} {caminho}: {s} {v}");
        v
    }

    fn texto(&self, sql: &'static str) -> String {
        self.estado.banco.ler_sync(move |c| Ok(c.query_row(sql, [], |r| r.get(0))?)).unwrap()
    }

    async fn equipe(&self, codigo: &str, turno: &str, ancora: &str) -> String {
        let (inicio, fim) = if turno == "D" { ("07:00", "19:00") } else { ("19:00", "07:00") };
        let corpo = json!({ "codigo": codigo, "turno": turno, "hora_inicio": inicio, "hora_fim": fim, "ancora": ancora });
        self.ok("direcao", "POST", "/api/v1/equipes", Some(corpo)).await["id"].as_str().unwrap().into()
    }

    async fn pessoa(&self, nome: &str, tipo: &str, equipe: &str) -> String {
        let corpo = json!({ "nome": nome, "tipo": tipo, "inicio": "2026-01-05", "cargo_id": self.cargo,
                            "tipo_escala": "plantao_12x36", "equipe_id": equipe });
        self.ok("administrativo", "POST", "/api/v1/pessoas", Some(corpo)).await["id"].as_str().unwrap().into()
    }

    async fn ocorrencia(&self, corpo: Value) {
        self.ok("administrativo", "POST", "/api/v1/ocorrencias", Some(corpo)).await;
    }

    async fn folha(&self, competencia: &str) -> Value {
        self.ok("administrativo", "GET", &format!("/api/v1/folha/{competencia}"), None).await
    }
}

fn linha<'a>(p: &'a Value, nome: &str) -> &'a Value {
    p["linhas"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["nome"] == nome)
        .unwrap_or_else(|| panic!("{nome}: {p}"))
}

fn celula(l: &Value, nome: &str) -> String {
    l["celulas"][nome]["texto"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn feriado_facultativo_nao_conta_como_feriado_trabalhado_e_voltar_a_feriado_conta() {
    let a = ambiente();
    let f = a
        .ok(
            "direcao",
            "POST",
            "/api/v1/feriados",
            Some(json!({ "data": "2026-12-25", "nome": "Natal", "abrangencia": "nacional" })),
        )
        .await;
    let dia = a.equipe("PLD", "D", "2026-01-07").await;
    a.pessoa("Diana Diurno Exemplo", "clt", &dia).await;
    let horas = |p: &Value| celula(linha(p, "DIANA DIURNO EXEMPLO"), "feriado_trabalhado");
    assert_eq!(horas(&a.folha("2026-12").await), "012:00");

    let id = f["id"].as_str().unwrap();
    let g = a
        .ok(
            "direcao",
            "PATCH",
            &format!("/api/v1/feriados/{id}"),
            Some(json!({ "tipo": "facultativo", "versao": f["versao"] })),
        )
        .await;
    assert_eq!(horas(&a.folha("2026-12").await), "", "facultativo é só registro");
    a.ok(
        "direcao",
        "PATCH",
        &format!("/api/v1/feriados/{id}"),
        Some(json!({ "tipo": "feriado", "versao": g["versao"] })),
    )
    .await;
    assert_eq!(horas(&a.folha("2026-12").await), "012:00");
}

#[tokio::test]
async fn folha_do_mes_do_rascunho_a_retificacao() {
    let a = ambiente();
    a.ok(
        "direcao",
        "POST",
        "/api/v1/feriados",
        Some(json!({ "data": "2026-12-25", "nome": "Natal", "abrangencia": "nacional" })),
    )
    .await;
    // Noturno nos dias pares (inclui a véspera do Natal); diurno nos ímpares (inclui o Natal).
    let noite = a.equipe("PLN", "N", "2026-01-06").await;
    let dia = a.equipe("PLD", "D", "2026-01-07").await;
    let noel = a.pessoa("Noel Noturno Exemplo", "clt", &noite).await;
    let diana = a.pessoa("Diana Diurno Exemplo", "clt", &dia).await;
    a.pessoa("Ivo Informal Exemplo", "informal", &dia).await;

    let p = a.folha("2026-12").await;
    assert_eq!(p["situacao"], "rascunho");
    assert_eq!(p["linhas"].as_array().unwrap().len(), 2, "só CLT: {p}");
    assert_eq!(p["linhas"][0]["nome"], "DIANA DIURNO EXEMPLO");
    let n = linha(&p, "NOEL NOTURNO EXEMPLO");
    // 15 plantões das 19h às 07h: 7 horas de relógio cada; no Natal, 00h às 07h.
    assert_eq!(
        (celula(n, "adicional_noturno"), celula(n, "feriado_trabalhado")),
        ("105:00".into(), "007:00".into())
    );
    let d = linha(&p, "DIANA DIURNO EXEMPLO");
    assert_eq!(
        (celula(d, "adicional_noturno"), celula(d, "feriado_trabalhado")),
        (String::new(), "012:00".into())
    );

    let extra = a.texto("SELECT id FROM ocorrencia_tipo WHERE efeito = 'extra' AND ativo = 1 LIMIT 1");
    let falta_parcial = "01a25104-d199-7019-8019-000000000019";
    a.ocorrencia(json!({ "pessoa_id": noel, "tipo_id": FALTA, "inicio": "2026-12-10" })).await;
    for (d, minutos) in [("2026-12-12", 90), ("2026-12-14", 30)] {
        a.ocorrencia(json!({ "pessoa_id": noel, "tipo_id": falta_parcial, "inicio": d, "minutos": minutos }))
            .await;
    }
    let holerite = json!({ "modalidade": "interno_holerite", "percentual": 6067 });
    let noite_extra = json!({ "modalidade": "interno_holerite", "percentual": 6067, "turno": "N" });
    a.ocorrencia(
        json!({ "pessoa_id": noel, "tipo_id": extra, "inicio": "2026-12-25", "extra": noite_extra }),
    )
    .await;
    a.ocorrencia(json!({ "pessoa_id": diana, "tipo_id": extra, "inicio": "2026-12-28", "extra": holerite }))
        .await;

    let p = a.folha("2026-12").await;
    let n = linha(&p, "NOEL NOTURNO EXEMPLO");
    // 105h da escala, menos a falta, mais o extra de Noite.
    assert_eq!(celula(n, "adicional_noturno"), "105:00", "{n}");
    assert_eq!(n["celulas"]["dias_faltas"], json!({ "dias": 1, "datas": ["10/12/2026"] }));
    assert_eq!(celula(n, "horas_falta_parcial"), "002:00");
    // Extra no feriado: conta como HE em feriado, sem contar também como feriado trabalhado.
    assert_eq!(
        (celula(n, "he_feriado"), celula(n, "he_comum"), celula(n, "feriado_trabalhado")),
        ("012:00".into(), String::new(), "007:00".into())
    );
    let d = linha(&p, "DIANA DIURNO EXEMPLO");
    assert_eq!((celula(d, "he_feriado"), celula(d, "he_comum")), (String::new(), "012:00".into()));
    assert_eq!(celula(d, "adicional_noturno"), "", "extra sem turno é Dia: {d}");

    // Aprovar congela a folha.
    // O fechamento precisa de ao menos um item apurado: VA para uma das duas.
    a.ok(
        "direcao",
        "PUT",
        "/api/v1/parametros/va_dia",
        Some(json!({ "valor": 2000, "a_partir_de": "2026-11-01" })),
    )
    .await;
    let perfil = a.ok("direcao", "GET", &format!("/api/v1/pessoas/{noel}"), None).await;
    let v = &perfil["vinculos"][0];
    let corpo = json!({ "valor": { "va": true, "vt": false, "adiantamento": false }, "a_partir_de": "2026-02-01",
                        "tipo": "mudanca", "versao": v["versoes"]["elegibilidade"] });
    let url = format!("/api/v1/vinculos/{}/elegibilidade", v["id"].as_str().unwrap());
    a.ok("direcao", "POST", &url, Some(corpo)).await;
    a.ok("direcao", "POST", "/api/v1/apuracoes/2026-12/calcular", None).await;
    a.ok("direcao", "POST", "/api/v1/fechamentos/2026-12/aprovar", None).await;
    let p = a.folha("2026-12").await;
    assert_eq!((p["situacao"].clone(), p["versao"].clone()), (json!("aprovado"), json!(1)), "{p}");
    let vinculo = linha(&p, "NOEL NOTURNO EXEMPLO")["vinculo_id"].as_str().unwrap().to_string();
    let complemento = "/api/v1/folha/2026-12/complemento";
    let k = a.ok("direcao", "GET", complemento, None).await;
    assert_eq!((k["versao_enviada"].clone(), k["linhas"].clone()), (Value::Null, json!([])), "{k}");
    let f = a
        .ok("direcao", "POST", "/api/v1/fechamentos/2026-12/enviado", Some(json!({ "data": "2026-12-01" })))
        .await;
    assert_eq!(f["enviado_versao"], 1);
    let marca = format!("/api/v1/folha/2026-12/linhas/{vinculo}");
    let p = a.ok("administrativo", "PUT", &marca, Some(json!({ "lancado": true }))).await;
    assert_eq!(linha(&p, "NOEL NOTURNO EXEMPLO")["lancado"]["mudou"], false, "{p}");
    assert_eq!(a.ok("direcao", "GET", "/api/v1/fechamentos/2026-12", None).await["versao"], 1);

    a.ocorrencia(json!({ "pessoa_id": noel, "tipo_id": FALTA, "inicio": "2026-12-16" })).await;
    let p = a.folha("2026-12").await;
    let n = linha(&p, "NOEL NOTURNO EXEMPLO");
    assert_eq!(celula(n, "adicional_noturno"), "105:00", "continua o da versão aprovada");
    let f = a.ok("direcao", "GET", "/api/v1/fechamentos/2026-12", None).await;
    assert_eq!(
        (f["deriva"].clone(), f["folha_mudou"].clone()),
        (Value::Null, json!(["NOEL NOTURNO EXEMPLO"]))
    );
    assert_eq!(n["mudou_depois_da_aprovacao"], true);
    // Mudar as rubricas não mexe na folha aprovada: ela guarda as da época.
    let rubricas = a.ok("direcao", "GET", "/api/v1/folha-rubricas", None).await;
    let mut colunas = rubricas["colunas"].clone();
    colunas[0]["codigo"] = json!("999");
    let nova = json!({ "versao": rubricas["versao"], "colunas": colunas });
    a.ok("direcao", "PUT", "/api/v1/folha-rubricas", Some(nova)).await;
    assert_eq!(a.folha("2026-12").await["colunas"][0]["codigo"], "25");
    let deriva = a.ok("direcao", "GET", "/api/v1/fechamentos/2026-12/deriva", None).await;
    // Sem diferença de VA: só a folha mudou, e a retificação é permitida.
    assert_eq!(
        (deriva["itens"].clone(), deriva["folha_mudou"].clone()),
        (json!([]), json!(["NOEL NOTURNO EXEMPLO"]))
    );
    a.ok(
        "direcao",
        "POST",
        "/api/v1/fechamentos/2026-12/retificar",
        Some(json!({ "motivo": "falta lançada depois", "assinatura": deriva["assinatura"] })),
    )
    .await;
    let p = a.folha("2026-12").await;
    let n = linha(&p, "NOEL NOTURNO EXEMPLO");
    assert_eq!((p["versao"].clone(), celula(n, "adicional_noturno")), (json!(2), "098:00".into()));
    assert_eq!(
        (n["lancado"]["mudou"].clone(), n["mudou_depois_da_aprovacao"].clone()),
        (json!(true), json!(false))
    );
    let p = a.ok("direcao", "PUT", &marca, Some(json!({ "lancado": false }))).await;
    assert_eq!(linha(&p, "NOEL NOTURNO EXEMPLO")["lancado"], Value::Null);

    // Complemento: só quem mudou desde a v1 enviada, com antes, agora e a diferença.
    let k = a.ok("administrativo", "GET", complemento, None).await;
    assert_eq!((k["versao_enviada"].clone(), k["versao"].clone()), (json!(1), json!(2)));
    assert_eq!(k["linhas"].as_array().unwrap().len(), 1, "{k}");
    assert_eq!(k["colunas"][0]["codigo"], "999", "a retificação congelou as novas");
    let l = linha(&k, "NOEL NOTURNO EXEMPLO");
    let n = &l["celulas"]["adicional_noturno"];
    assert_eq!(
        (n["antes"].clone(), n["agora"].clone(), n["diferenca"].clone()),
        (json!("105:00"), json!("098:00"), json!("-007:00"))
    );
    assert_eq!(l["celulas"]["dias_faltas"]["datas_novas"], json!(["16/12/2026"]));
    assert_eq!(l["celulas"]["he_feriado"], Value::Null, "célula igual fica de fora");

    let marca_k = format!("{complemento}/{vinculo}");
    let (s, _) = a.pedir("direcao", "PUT", &marca_k, Some(json!({ "lancado": true, "versao": 1 }))).await;
    assert_eq!(s, StatusCode::CONFLICT);
    let k = a.ok("direcao", "PUT", &marca_k, Some(json!({ "lancado": true, "versao": 2 }))).await;
    assert!(linha(&k, "NOEL NOTURNO EXEMPLO")["lancado"]["em"].is_string(), "{k}");

    // Outra retificação: a base passa a ser a v2, já digitada.
    a.ocorrencia(json!({ "pessoa_id": noel, "tipo_id": FALTA, "inicio": "2026-12-18" })).await;
    let deriva = a.ok("direcao", "GET", "/api/v1/fechamentos/2026-12/deriva", None).await;
    a.ok(
        "direcao",
        "POST",
        "/api/v1/fechamentos/2026-12/retificar",
        Some(json!({ "motivo": "mais uma falta", "assinatura": deriva["assinatura"] })),
    )
    .await;
    let k = a.ok("direcao", "GET", complemento, None).await;
    let l = linha(&k, "NOEL NOTURNO EXEMPLO");
    assert_eq!((l["versao_base"].clone(), l["lancado"].clone()), (json!(2), Value::Null));
    assert_eq!(l["celulas"]["adicional_noturno"]["diferenca"], "-007:00");
    assert_eq!(l["celulas"]["dias_faltas"]["datas_novas"], json!(["18/12/2026"]));

    // Hora noturna reduzida (52min30s): 16 plantões de 7:00 em janeiro viram 128:00.
    assert_eq!(
        celula(linha(&a.folha("2027-01").await, "NOEL NOTURNO EXEMPLO"), "adicional_noturno"),
        "112:00"
    );
    a.ok(
        "direcao",
        "PUT",
        "/api/v1/parametros/noturno_hora_reduzida",
        Some(json!({ "valor": 1, "a_partir_de": "2027-01-01" })),
    )
    .await;
    assert_eq!(
        celula(linha(&a.folha("2027-01").await, "NOEL NOTURNO EXEMPLO"), "adicional_noturno"),
        "128:00"
    );

    let (s, _) = a.pedir("consulta", "GET", "/api/v1/folha/2026-12", None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn rubricas_sao_configuraveis_e_a_folha_aprovada_guarda_as_da_epoca() {
    let a = ambiente();
    let url = "/api/v1/folha-rubricas";
    let r = a.ok("administrativo", "GET", url, None).await;
    assert_eq!(r["versao"], 1);
    let codigos: Vec<&str> =
        r["colunas"].as_array().unwrap().iter().map(|c| c["codigo"].as_str().unwrap()).collect();
    assert_eq!(codigos, ["25", "200", "8792", "8069", "160", "326"]);
    assert_eq!(a.folha("2026-12").await["colunas"], r["colunas"]);

    let mut colunas = r["colunas"].clone();
    colunas.as_array_mut().unwrap().reverse();
    colunas[0] = json!({ "medida": "feriado_trabalhado", "rotulo": " Feriado ", "codigo": "" });
    let corpo = json!({ "versao": 1, "colunas": colunas });
    let (s, _) = a.pedir("administrativo", "PUT", url, Some(corpo.clone())).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let r = a.ok("direcao", "PUT", url, Some(corpo.clone())).await;
    assert_eq!(r["versao"], 2);
    assert_eq!(
        r["colunas"][0],
        json!({ "medida": "feriado_trabalhado", "rotulo": "Feriado", "codigo": null })
    );
    let (s, v) = a.pedir("direcao", "PUT", url, Some(corpo)).await;
    assert_eq!((s, v["erro"].clone()), (StatusCode::CONFLICT, json!("versao_mudou")));

    let mut repetida = r["colunas"].clone();
    repetida[1] = repetida[0].clone();
    for colunas in [repetida, json!([])] {
        let (s, v) = a.pedir("direcao", "PUT", url, Some(json!({ "versao": 2, "colunas": colunas }))).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    }

    assert_eq!(a.folha("2026-12").await["colunas"], r["colunas"], "o rascunho usa as vigentes");
}
