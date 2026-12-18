//! D53: edição livre de vínculos (tipo, admissão, encerramento, exclusão) e das linhas das
//! séries (editar no lugar, excluir com escolha de lacuna, lista final), pela API.
//! Só dados sintéticos.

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
    outros: Vec<String>,
}

struct Resposta {
    status: StatusCode,
    json: Value,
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
    let outros = ["Cargo Dois", "Cargo Três", "Cargo Quatro"]
        .iter()
        .map(|nome| {
            banco
                .escrever_sync(|tx| {
                    let d = contas::usuario_por_login(tx, "direcao")?;
                    cadastros::criar_cargo(tx, &d, &serde_json::from_value(json!({ "nome": nome })).unwrap())
                })
                .unwrap()
        })
        .collect();
    let blobs =
        ArmazemBlobs::abrir(&config.dir_blobs(), &config.dir_tmp(), config.limite_upload_bytes).unwrap();
    Ambiente { _dir: dir, estado: Estado::novo(banco, blobs, config), cargo, outros }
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
    ) -> Resposta {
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
        let status = resp.status();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes().to_vec();
        Resposta { status, json: serde_json::from_slice(&bytes).unwrap_or(Value::Null) }
    }

    async fn pedir(
        &self,
        login: &str,
        metodo: &str,
        caminho: &str,
        corpo: Option<Value>,
    ) -> (StatusCode, Value) {
        let json = corpo.is_some();
        let r = self.bruto(login, metodo, caminho, corpo.map(|v| Body::from(v.to_string())), json).await;
        (r.status, r.json)
    }

    async fn ok(&self, login: &str, metodo: &str, caminho: &str, corpo: Option<Value>) -> Value {
        let (s, v) = self.pedir(login, metodo, caminho, corpo).await;
        assert!(s.is_success(), "{metodo} {caminho}: {s} {v}");
        v
    }

    /// Pessoa com vínculo informal desde 2026-01-05: `(pessoa, vínculo)`.
    async fn pessoa(&self, nome: &str) -> (String, String) {
        let c = self
            .ok("administrativo", "POST", "/api/v1/pessoas", Some(json!({ "nome": nome, "tipo": "informal", "inicio": "2026-01-05", "cargo_id": self.cargo })))
            .await;
        (c["id"].as_str().unwrap().into(), c["vinculo_id"].as_str().unwrap().into())
    }

    async fn perfil(&self, login: &str, pessoa: &str) -> Value {
        self.ok(login, "GET", &format!("/api/v1/pessoas/{pessoa}"), None).await
    }

    fn contar(&self, sql: &'static str) -> i64 {
        self.estado.banco.ler_sync(move |c| Ok(c.query_row(sql, [], |r| r.get(0))?)).unwrap()
    }
}

impl Ambiente {
    fn linhas(&self, tabela: &str, vinculo: &str) -> Vec<(String, Option<String>)> {
        let sql = format!("SELECT inicio, fim FROM {tabela} WHERE vinculo_id = ?1 ORDER BY inicio");
        let v = vinculo.to_string();
        self.estado
            .banco
            .ler_sync(move |c| {
                let mut st = c.prepare(&sql)?;
                let l = st.query_map([&v], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
                Ok(l)
            })
            .unwrap()
    }

    fn ids(&self, tabela: &str, vinculo: &str) -> Vec<String> {
        let sql = format!("SELECT id FROM {tabela} WHERE vinculo_id = ?1 ORDER BY inicio");
        let v = vinculo.to_string();
        self.estado
            .banco
            .ler_sync(move |c| {
                let mut st = c.prepare(&sql)?;
                let l = st.query_map([&v], |r| r.get(0))?.collect::<Result<_, _>>()?;
                Ok(l)
            })
            .unwrap()
    }

    fn cargos(&self, vinculo: &str) -> Vec<String> {
        let v = vinculo.to_string();
        self.estado
            .banco
            .ler_sync(move |c| {
                let mut st =
                    c.prepare("SELECT cargo_id FROM vinculo_cargo WHERE vinculo_id = ?1 ORDER BY inicio")?;
                let l = st.query_map([&v], |r| r.get(0))?.collect::<Result<_, _>>()?;
                Ok(l)
            })
            .unwrap()
    }

    async fn versao(&self, pessoa: &str, vinculo: &str) -> i64 {
        self.perfil("direcao", pessoa).await["vinculos"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["id"] == vinculo)
            .unwrap()["versao"]
            .as_i64()
            .unwrap()
    }
}

/// O caso real da auditoria, com dados fictícios: as duas admissões trocadas de lugar. O
/// vínculo CLT devia ser o de 2019 (de março a agosto) e o informal o de 2024 em diante.
#[tokio::test]
async fn admissoes_trocadas_se_corrigem_com_patch_e_put_sem_sobras() {
    let a = ambiente();
    let (c1, c2, c3, c4) = (a.cargo.clone(), a.outros[0].clone(), a.outros[1].clone(), a.outros[2].clone());
    // Vínculo CLT com a admissão errada (2024) e desligado sem data.
    let r = a
        .ok(
            "administrativo",
            "POST",
            "/api/v1/pessoas",
            Some(json!({ "nome": "Pessoa Trocada", "tipo": "clt", "inicio": "2024-01-15", "cargo_id": c1, "tipo_escala": "expediente_5x2" })),
        )
        .await;
    let (p, vclt) = (r["id"].as_str().unwrap().to_string(), r["vinculo_id"].as_str().unwrap().to_string());
    a.ok(
        "administrativo",
        "POST",
        &format!("/api/v1/vinculos/{vclt}/desligar"),
        Some(json!({ "desconhecida": true })),
    )
    .await;
    // Sem última informação informada, nada é deduzido das datas de início.
    assert_eq!(
        a.contar("SELECT count(*) FROM vinculo WHERE ultima_informacao IS NOT NULL"),
        0,
        "a última informação só vale se for informada"
    );
    // Vínculo informal com a admissão errada (2019) e três linhas de cargo, uma delas errada.
    let r = a
        .ok(
            "administrativo",
            "POST",
            &format!("/api/v1/pessoas/{p}/readmitir"),
            Some(json!({ "tipo": "informal", "inicio": "2019-03-07", "cargo_id": c2 })),
        )
        .await;
    let vinf = r["vinculo_id"].as_str().unwrap().to_string();
    for (cargo, data) in [(&c3, "2021-06-01"), (&c4, "2022-09-01")] {
        a.ok(
            "administrativo",
            "POST",
            &format!("/api/v1/vinculos/{vinf}/cargo"),
            Some(json!({ "valor": cargo, "a_partir_de": data, "tipo": "mudanca" })),
        )
        .await;
    }
    assert_eq!(a.linhas("vinculo_cargo", &vinf).len(), 3);

    // Na ordem errada, a regra de não coincidir avisa e oferece o ajuste.
    let versao = a.versao(&p, &vclt).await;
    let (s, e) = a
        .pedir(
            "direcao",
            "PATCH",
            &format!("/api/v1/vinculos/{vclt}"),
            Some(json!({ "versao": versao, "datas": { "inicio": "2019-03-07", "encerramento": "2019-08-17" } })),
        )
        .await;
    assert_eq!((s, e["erro"].as_str()), (StatusCode::CONFLICT, Some("vinculos_sobrepostos")), "{e}");
    assert_eq!(e["dados"]["vinculo"]["id"], vinf.as_str(), "{e}");
    assert_eq!(a.linhas("vinculo_cargo", &vclt).len(), 1, "nada foi gravado");

    // 1. O informal passa a "desligado sem data": não cobre dia algum, e o CLT cabe.
    let versao_inf = a.versao(&p, &vinf).await;
    a.ok(
        "direcao",
        "PATCH",
        &format!("/api/v1/vinculos/{vinf}"),
        Some(json!({ "versao": versao_inf, "datas": { "inicio": "2019-03-07", "encerramento_desconhecido": true } })),
    )
    .await;
    // 2. O CLT vai para 2019, de março a agosto; as linhas acompanham a admissão e o fim.
    let versao = a.versao(&p, &vclt).await;
    a.ok(
        "direcao",
        "PATCH",
        &format!("/api/v1/vinculos/{vclt}"),
        Some(json!({ "versao": versao, "datas": { "inicio": "2019-03-07", "encerramento": "2019-08-17" } })),
    )
    .await;
    assert_eq!(
        a.linhas("vinculo_cargo", &vclt),
        [("2019-03-07".to_string(), Some("2019-08-18".to_string()))]
    );
    assert_eq!(
        a.linhas("vinculo_escala", &vclt),
        [("2019-03-07".to_string(), Some("2019-08-18".to_string()))]
    );
    // O cargo certo do CLT, pela lista final.
    let id_cargo = a.ids("vinculo_cargo", &vclt)[0].clone();
    a.ok(
        "direcao",
        "PUT",
        &format!("/api/v1/vinculos/{vclt}/cargo"),
        Some(json!({ "linhas": [{ "id": id_cargo, "inicio": "2019-03-07", "fim": "2019-08-18", "valor": { "cargo_id": c3 } }] })),
    )
    .await;
    assert_eq!(a.cargos(&vclt), std::slice::from_ref(&c3));

    // 3. O informal volta a ser aberto, de 2024: o que ficaria antes da admissão é listado antes.
    let versao_inf = a.versao(&p, &vinf).await;
    let corpo = json!({ "versao": versao_inf, "datas": { "inicio": "2024-01-14" } });
    let (s, e) = a.pedir("direcao", "PATCH", &format!("/api/v1/vinculos/{vinf}"), Some(corpo.clone())).await;
    assert_eq!((s, e["erro"].as_str()), (StatusCode::CONFLICT, Some("confirmar_apagar")), "{e}");
    assert_eq!(e["dados"]["apagar"].as_array().unwrap().len(), 2, "{e}");
    assert_eq!(a.linhas("vinculo_cargo", &vinf).len(), 3, "sem confirmar, nada se apaga");
    let mut confirmado = corpo;
    confirmado["confirmar"] = json!(true);
    a.ok("direcao", "PATCH", &format!("/api/v1/vinculos/{vinf}"), Some(confirmado)).await;
    assert_eq!(a.linhas("vinculo_cargo", &vinf), [("2024-01-14".to_string(), None)]);
    // 4. O cargo certo do informal, pela lista final.
    let id_inf = a.ids("vinculo_cargo", &vinf)[0].clone();
    a.ok(
        "direcao",
        "PUT",
        &format!("/api/v1/vinculos/{vinf}/cargo"),
        Some(json!({ "linhas": [{ "id": id_inf, "inicio": "2024-01-14", "valor": { "cargo_id": c1 } }] })),
    )
    .await;
    assert_eq!(a.cargos(&vinf), [c1]);

    // Sem sobras: nada coincide, nada ficou por apagar, e o histórico diz o que saiu.
    let n = a.estado.banco.ler_sync(zeris_servidor::pessoas::vinculos_sobrepostos).unwrap();
    assert!(n.is_empty(), "{n:?}");
    let perfil = a.perfil("direcao", &p).await;
    let historico = perfil["historico"].to_string();
    assert!(historico.contains("excluída"), "{historico}");
    assert!(historico.contains("linha de cargo"), "{historico}");
    // A matrícula de cada um não mudou.
    assert_eq!(perfil["vinculos"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn desligar_sem_motivo_e_reabrir_pelo_patch() {
    let a = ambiente();
    let (p, v) = a.pessoa("Pessoa Reaberta").await;
    // O motivo é opcional.
    a.ok(
        "administrativo",
        "POST",
        &format!("/api/v1/vinculos/{v}/desligar"),
        Some(json!({ "data": "2026-03-31" })),
    )
    .await;
    assert_eq!(a.linhas("vinculo_cargo", &v), [("2026-01-05".to_string(), Some("2026-04-01".to_string()))]);
    // Reabrir: o fim das linhas que terminavam no desligamento some junto.
    let versao = a.versao(&p, &v).await;
    a.ok(
        "direcao",
        "PATCH",
        &format!("/api/v1/vinculos/{v}"),
        Some(json!({ "versao": versao, "datas": { "inicio": "2026-01-05" } })),
    )
    .await;
    assert_eq!(a.linhas("vinculo_cargo", &v), [("2026-01-05".to_string(), None)]);
    assert_eq!(a.contar("SELECT count(*) FROM vinculo WHERE encerramento IS NOT NULL"), 0);
    // Mudar a data do encerramento leva as linhas junto.
    let versao = a.versao(&p, &v).await;
    a.ok(
        "direcao",
        "PATCH",
        &format!("/api/v1/vinculos/{v}"),
        Some(json!({ "versao": versao, "datas": { "inicio": "2026-01-05", "encerramento": "2026-06-30" } })),
    )
    .await;
    assert_eq!(a.linhas("vinculo_cargo", &v), [("2026-01-05".to_string(), Some("2026-07-01".to_string()))]);
    // Quem não é da Direção não mexe nas datas; a versão velha dá 409 só se alguém mexeu no campo.
    let versao = a.versao(&p, &v).await;
    let (s, _) = a
        .pedir(
            "administrativo",
            "PATCH",
            &format!("/api/v1/vinculos/{v}"),
            Some(json!({ "versao": versao, "datas": { "inicio": "2026-01-05" } })),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn mudar_para_externo_lista_o_que_apaga_e_voltar_pede_matricula() {
    let a = ambiente();
    let (p, v) = a.pessoa("Pessoa Externa").await;
    let versao = a.versao(&p, &v).await;
    let corpo = json!({ "versao": versao, "tipo": "externo_extra" });
    let (s, e) = a.pedir("direcao", "PATCH", &format!("/api/v1/vinculos/{v}"), Some(corpo.clone())).await;
    assert_eq!((s, e["erro"].as_str()), (StatusCode::CONFLICT, Some("confirmar_apagar")), "{e}");
    assert!(e["mensagem"].as_str().unwrap().contains("linha de cargo"), "{e}");
    let mut c = corpo;
    c["confirmar"] = json!(true);
    a.ok("direcao", "PATCH", &format!("/api/v1/vinculos/{v}"), Some(c)).await;
    assert_eq!(a.linhas("vinculo_cargo", &v).len(), 0);
    assert_eq!(a.contar("SELECT count(*) FROM vinculo WHERE tipo = 'externo_extra' AND matricula IS NULL AND inicio IS NULL"), 1);
    // De volta a informal, com a matrícula escolhida.
    let versao = a.versao(&p, &v).await;
    a.ok(
        "direcao",
        "PATCH",
        &format!("/api/v1/vinculos/{v}"),
        Some(json!({ "versao": versao, "tipo": "informal", "matricula": 7, "datas": { "inicio": "2026-02-02" } })),
    )
    .await;
    assert_eq!(a.perfil("direcao", &p).await["matricula"], 7);
}

#[tokio::test]
async fn excluir_vinculo_so_sem_uso_e_libera_a_matricula() {
    let a = ambiente();
    let (p, v1) = a.pessoa("Pessoa Dois Vínculos").await;
    // Único vínculo: recusa.
    let (s, e) = a.pedir("direcao", "DELETE", &format!("/api/v1/vinculos/{v1}"), None).await;
    assert_eq!((s, e["erro"].as_str()), (StatusCode::CONFLICT, Some("ultimo_vinculo")), "{e}");
    a.ok(
        "administrativo",
        "POST",
        &format!("/api/v1/vinculos/{v1}/desligar"),
        Some(json!({ "data": "2026-01-31" })),
    )
    .await;
    let r = a
        .ok(
            "administrativo",
            "POST",
            &format!("/api/v1/pessoas/{p}/readmitir"),
            Some(json!({ "tipo": "informal", "inicio": "2026-03-02", "cargo_id": a.cargo })),
        )
        .await;
    let v2 = r["vinculo_id"].as_str().unwrap().to_string();
    assert_eq!(a.ok("consulta", "GET", "/api/v1/matriculas/sugestao", None).await["matricula"], 3);
    // Com uso: recusa e lista.
    a.estado
        .banco
        .escrever_sync({
            let v2 = v2.clone();
            move |tx| {
                tx.execute(
                    "INSERT INTO ocorrencia (id, vinculo_id, tipo_id, inicio, registrado_em, dias_derivados_em)
                     VALUES ('o1', ?1, '01a25104-d180-7000-8000-000000000000', '2026-03-10', 't', 't')",
                    [&v2],
                )?;
                Ok(())
            }
        })
        .unwrap();
    let (s, e) = a.pedir("direcao", "DELETE", &format!("/api/v1/vinculos/{v2}"), None).await;
    assert_eq!((s, e["erro"].as_str()), (StatusCode::CONFLICT, Some("vinculo_em_uso")), "{e}");
    assert!(e["dados"]["usos"][0]["nome"].as_str().unwrap().contains("ocorrências"), "{e}");
    a.estado
        .banco
        .escrever_sync(|tx| {
            tx.execute("DELETE FROM ocorrencia", [])?;
            Ok(())
        })
        .unwrap();
    // Sem uso: exclui, leva as linhas e devolve a matrícula.
    a.ok("direcao", "DELETE", &format!("/api/v1/vinculos/{v2}"), None).await;
    assert_eq!(a.contar("SELECT count(*) FROM vinculo"), 1);
    assert_eq!(a.contar("SELECT count(*) FROM vinculo_cargo WHERE vinculo_id <> 'x'"), 1);
    assert_eq!(a.ok("consulta", "GET", "/api/v1/matriculas/sugestao", None).await["matricula"], 2);
    let (s, _) = a.pedir("administrativo", "DELETE", &format!("/api/v1/vinculos/{v1}"), None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn linhas_se_editam_no_lugar_e_se_excluem_escolhendo_a_lacuna() {
    let a = ambiente();
    let (p, v) = a.pessoa("Pessoa Linhas").await;
    a.ok(
        "administrativo",
        "POST",
        &format!("/api/v1/vinculos/{v}/cargo"),
        Some(json!({ "valor": a.outros[0], "a_partir_de": "2026-03-02", "tipo": "mudanca" })),
    )
    .await;
    let ids = a.ids("vinculo_cargo", &v);
    // Encolher a primeira linha deixaria um buraco: recusa com a oferta.
    let (s, e) = a
        .pedir(
            "direcao",
            "PATCH",
            &format!("/api/v1/vigencias/vinculo_cargo/{}", ids[0]),
            Some(json!({ "fim": "2026-02-01" })),
        )
        .await;
    assert_eq!((s, e["erro"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("serie_com_buraco")), "{e}");
    assert!(e["dados"]["ajuste"].is_object(), "{e}");
    // Trocar o valor no lugar.
    a.ok(
        "direcao",
        "PATCH",
        &format!("/api/v1/vigencias/vinculo_cargo/{}", ids[1]),
        Some(json!({ "valor": { "cargo_id": a.outros[1] } })),
    )
    .await;
    assert_eq!(a.cargos(&v), [a.cargo.clone(), a.outros[1].clone()]);
    // Excluir a segunda estendendo a anterior: volta a uma linha só, e o histórico diz qual saiu.
    a.ok("direcao", "DELETE", &format!("/api/v1/vigencias/vinculo_cargo/{}?lacuna=anterior", ids[1]), None)
        .await;
    assert_eq!(a.linhas("vinculo_cargo", &v), [("2026-01-05".to_string(), None)]);
    let historico = a.perfil("direcao", &p).await["historico"].to_string();
    assert!(historico.contains("excluída"), "{historico}");

    // Benefícios aceitam buraco; a lacuna é escolha de quem exclui.
    let ele = |va: bool, vt: bool| json!({ "elegibilidade": { "va": va, "vt": vt, "adiantamento": false } });
    a.ok(
        "direcao",
        "PUT",
        &format!("/api/v1/vinculos/{v}/elegibilidade"),
        Some(json!({ "linhas": [
            { "inicio": "2026-01-05", "fim": "2026-02-01", "valor": ele(true, false) },
            { "inicio": "2026-02-01", "fim": "2026-03-01", "valor": ele(false, true) },
            { "inicio": "2026-03-01", "valor": ele(true, true) },
        ] })),
    )
    .await;
    let ids = a.ids("vinculo_elegibilidade", &v);
    a.ok(
        "direcao",
        "DELETE",
        &format!("/api/v1/vigencias/vinculo_elegibilidade/{}?lacuna=seguinte", ids[1]),
        None,
    )
    .await;
    assert_eq!(
        a.linhas("vinculo_elegibilidade", &v),
        [("2026-01-05".to_string(), Some("2026-02-01".to_string())), ("2026-02-01".to_string(), None)]
    );
    let ids = a.ids("vinculo_elegibilidade", &v);
    a.ok(
        "direcao",
        "DELETE",
        &format!("/api/v1/vigencias/vinculo_elegibilidade/{}?lacuna=buraco", ids[0]),
        None,
    )
    .await;
    assert_eq!(a.linhas("vinculo_elegibilidade", &v), [("2026-02-01".to_string(), None)]);
    // A lista final com sobreposição: só o resultado é recusado, com a oferta.
    let (s, e) = a
        .pedir(
            "direcao",
            "PUT",
            &format!("/api/v1/vinculos/{v}/elegibilidade"),
            Some(json!({ "linhas": [
                { "inicio": "2026-01-05", "fim": "2026-03-01", "valor": ele(true, false) },
                { "inicio": "2026-02-01", "valor": ele(true, true) },
            ] })),
        )
        .await;
    assert_eq!(
        (s, e["erro"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("vigencias_sobrepostas")),
        "{e}"
    );
    assert!(e["dados"]["ajuste"]["ultimo_dia"].is_string(), "{e}");
}

/// Dois vínculos de tipos diferentes não coincidem, nem na criação nem na edição; o externo
/// de extra convive com qualquer um.
#[tokio::test]
async fn clt_informal_e_contrato_nunca_coincidem() {
    let a = ambiente();
    let (p, v) = a.pessoa("Pessoa Sobreposta").await;
    let (s, e) = a
        .pedir(
            "administrativo",
            "POST",
            &format!("/api/v1/pessoas/{p}/readmitir"),
            Some(json!({ "tipo": "clt", "inicio": "2026-06-01", "cargo_id": a.cargo, "tipo_escala": "expediente_5x2" })),
        )
        .await;
    assert_eq!((s, e["erro"].as_str()), (StatusCode::CONFLICT, Some("vinculos_sobrepostos")), "{e}");
    assert_eq!(e["dados"]["ajuste"]["encurtar_vinculo_ate"], "2026-05-31", "{e}");
    let _ = v;
}
