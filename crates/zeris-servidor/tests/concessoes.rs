//! Concessões da administração (F3, fatia 5, D46), pela API. Só dados sintéticos.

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

    fn contar(&self, sql: &'static str) -> i64 {
        self.estado.banco.ler_sync(move |c| Ok(c.query_row(sql, [], |r| r.get(0))?)).unwrap()
    }
}

impl Ambiente {
    async fn parametro(&self, chave: &str, valor: i64, desde: &str) {
        self.ok(
            "direcao",
            "PUT",
            &format!("/api/v1/parametros/{chave}"),
            Some(json!({ "valor": valor, "a_partir_de": desde })),
        )
        .await;
    }

    async fn beneficios(
        &self,
        pessoa: &str,
        vinculo: &str,
        va: bool,
        vt: bool,
        adiantamento: bool,
        desde: &str,
    ) {
        let perfil = self.ok("direcao", "GET", &format!("/api/v1/pessoas/{pessoa}"), None).await;
        let versao = perfil["vinculos"][0]["versoes"]["elegibilidade"].clone();
        self.ok(
            "direcao",
            "POST",
            &format!("/api/v1/vinculos/{vinculo}/elegibilidade"),
            Some(
                json!({ "valor": { "va": va, "vt": vt, "adiantamento": adiantamento }, "a_partir_de": desde,
                         "tipo": "mudanca", "versao": versao }),
            ),
        )
        .await;
    }

    async fn calcular(&self, competencia: &str) -> Value {
        self.ok("direcao", "POST", &format!("/api/v1/apuracoes/{competencia}/calcular"), None).await
    }
}

fn linha<'a>(a: &'a Value, nome: &str) -> &'a Value {
    a["linhas"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["nome"] == nome)
        .unwrap_or_else(|| panic!("{nome}: {a}"))
}

impl Ambiente {
    /// CLT 5x2 com VA e VT desde novembro: `(pessoa, vínculo)`.
    async fn clt(&self, nome: &str) -> (String, String) {
        let c = self
            .ok(
                "administrativo",
                "POST",
                "/api/v1/pessoas",
                Some(json!({ "nome": nome, "tipo": "clt", "inicio": "2026-01-05", "cargo_id": self.cargo,
                             "tipo_escala": "expediente_5x2" })),
            )
            .await;
        let (p, v): (String, String) =
            (c["id"].as_str().unwrap().into(), c["vinculo_id"].as_str().unwrap().into());
        self.beneficios(&p, &v, true, true, false, "2026-11-01").await;
        (p, v)
    }

    async fn falta(&self, pessoa: &str, data: &str) -> String {
        let o = self
            .ok(
                "administrativo",
                "POST",
                "/api/v1/ocorrencias",
                Some(json!({ "pessoa_id": pessoa, "tipo_id": FALTA, "inicio": data })),
            )
            .await;
        o["id"].as_str().unwrap().into()
    }

    async fn conceder(&self, corpo: Value) -> Value {
        self.ok("direcao", "POST", "/api/v1/concessoes", Some(corpo)).await
    }

    async fn revogar(&self, concessao: &Value) -> Value {
        let id = concessao["id"].as_str().unwrap();
        self.ok(
            "direcao",
            "POST",
            &format!("/api/v1/concessoes/{id}/revogar"),
            Some(json!({ "motivo": "Engano (exemplo)" })),
        )
        .await
    }

    async fn item(&self, competencia: &str, nome: &str, rubrica: &str) -> Value {
        let ap = self.ok("direcao", "GET", &format!("/api/v1/apuracoes/{competencia}"), None).await;
        linha(&ap, nome)[rubrica].clone()
    }

    async fn folha(&self, competencia: &str, nome: &str) -> Value {
        let f = self.ok("direcao", "GET", &format!("/api/v1/folha/{competencia}"), None).await;
        linha(&f, &nome.to_uppercase()).clone()
    }

    async fn fechamento(&self, competencia: &str) -> Value {
        self.ok("direcao", "GET", &format!("/api/v1/fechamentos/{competencia}"), None).await
    }
}

fn centavos(v: &Value) -> i64 {
    v.as_i64().unwrap_or_else(|| panic!("sem número: {v}"))
}

async fn preparar() -> Ambiente {
    let a = ambiente();
    a.parametro("va_dia", 2000, "2026-11-01").await;
    a.parametro("vt_dia", 1000, "2026-11-01").await;
    a
}

#[tokio::test]
async fn perdoar_dia_em_cada_alcance_e_revogar() {
    let a = preparar().await;
    let nome = "Ana Perdão Exemplo";
    let (ana, _) = a.clt(nome).await;
    let falta = a.falta(&ana, "2026-11-03").await;
    a.calcular("2026-12").await;
    let original = centavos(&a.item("2026-12", nome, "va").await["valor_final"]);
    assert_eq!(a.folha("2026-11", nome).await["celulas"]["dias_faltas"]["dias"], 1);

    // Sem alcance: Benefícios. O rascunho recalcula na hora.
    let c =
        a.conceder(json!({ "tipo": "abono", "ocorrencia_id": falta, "motivo": "Combinado (exemplo)" })).await;
    assert_eq!((c["alcance"].clone(), c["por"].clone()), (json!("beneficios"), json!("Pessoa Sintética")));
    let va = a.item("2026-12", nome, "va").await;
    assert_eq!(centavos(&va["valor_final"]), original + 2000);
    assert_eq!(
        (va["ajustado"].clone(), va["memoria"]["sem_concessoes"].clone()),
        (json!(true), json!(original))
    );
    assert!(va["memoria"]["concessoes"][0]["texto"].as_str().unwrap().starts_with("Perdoado"), "{va}");
    let f = a.folha("2026-11", nome).await;
    assert_eq!((f["celulas"]["dias_faltas"]["dias"].clone(), f["ajustes"].clone()), (json!(1), json!([])));

    // Folha: o novo perdão substitui o anterior.
    a.conceder(json!({ "tipo": "abono", "ocorrencia_id": falta, "alcance": "folha", "motivo": "x" })).await;
    let va = a.item("2026-12", nome, "va").await;
    assert_eq!((centavos(&va["valor_final"]), va["ajustado"].clone()), (original, json!(false)));
    let f = a.folha("2026-11", nome).await;
    assert_eq!(f["celulas"]["dias_faltas"]["dias"], 0);
    let x = &f["ajustes"][0];
    assert_eq!(
        (x["medida"].clone(), x["calculado"].clone(), x["valor"].clone()),
        (json!("dias_faltas"), json!(1), json!(0))
    );

    // Ambos; a ocorrência mostra o perdão.
    let c = a
        .conceder(json!({ "tipo": "abono", "ocorrencia_id": falta, "alcance": "ambos", "motivo": "x" }))
        .await;
    assert_eq!(centavos(&a.item("2026-12", nome, "va").await["valor_final"]), original + 2000);
    assert_eq!(a.folha("2026-11", nome).await["celulas"]["dias_faltas"]["dias"], 0);
    let perfil = a.ok("direcao", "GET", &format!("/api/v1/pessoas/{ana}"), None).await;
    assert!(perfil.to_string().contains("\"alcance\":\"ambos\""), "{perfil}");

    // Revogar: tudo volta; nada se apaga.
    let id = c["id"].as_str().unwrap();
    let (s, v) = a
        .pedir("direcao", "POST", &format!("/api/v1/concessoes/{id}/revogar"), Some(json!({ "motivo": " " })))
        .await;
    assert_eq!((s, v["erro"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("motivo_obrigatorio")));
    let r = a.revogar(&c).await;
    assert_eq!(r["revogada_motivo"], "Engano (exemplo)");
    let (s, v) = a
        .pedir("direcao", "POST", &format!("/api/v1/concessoes/{id}/revogar"), Some(json!({ "motivo": "x" })))
        .await;
    assert_eq!((s, v["erro"].as_str()), (StatusCode::CONFLICT, Some("ja_revogada")));
    assert_eq!(centavos(&a.item("2026-12", nome, "va").await["valor_final"]), original);
    assert_eq!(a.folha("2026-11", nome).await["celulas"]["dias_faltas"]["dias"], 1);
    let lista = a.ok("administrativo", "GET", "/api/v1/concessoes", None).await;
    assert_eq!(lista.as_array().unwrap().len(), 3);
    assert!(lista.as_array().unwrap().iter().all(|x| !x["revogada_em"].is_null()));
    assert_eq!(a.contar("SELECT count(*) FROM auditoria WHERE entidade = 'concessao'"), 6);
}

#[tokio::test]
async fn sem_a_permissao_recusa_e_a_direcao_pode_dar() {
    let a = preparar().await;
    let (_, v) = a.clt("Bia Permissão Exemplo").await;
    a.calcular("2026-12").await;
    let pedido =
        json!({ "tipo": "dias", "vinculo_id": v, "competencia": "2026-12", "dias_va": 1, "motivo": "x" });
    for login in ["administrativo", "consulta"] {
        let (s, _) = a.pedir(login, "POST", "/api/v1/concessoes", Some(pedido.clone())).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{login}");
    }
    let usuarios = a.ok("direcao", "GET", "/api/v1/usuarios", None).await;
    let id = |login: &str| {
        let u = usuarios.as_array().unwrap().iter().find(|u| u["login"] == login).unwrap();
        u["id"].as_str().unwrap().to_string()
    };
    let (s, v) = a
        .pedir(
            "direcao",
            "PATCH",
            &format!("/api/v1/usuarios/{}", id("consulta")),
            Some(json!({ "conceder_ajuste": true })),
        )
        .await;
    assert_eq!((s, v["erro"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("permissao_sem_papel")));
    let u = a
        .ok(
            "direcao",
            "PATCH",
            &format!("/api/v1/usuarios/{}", id("administrativo")),
            Some(json!({ "conceder_ajuste": true })),
        )
        .await;
    assert_eq!(u["conceder_ajuste"], true);
    let eu = a.ok("administrativo", "GET", "/api/v1/eu", None).await;
    assert_eq!(eu["capacidades"]["conceder_ajuste"], true);
    a.ok("administrativo", "POST", "/api/v1/concessoes", Some(pedido)).await;
}

#[tokio::test]
async fn dias_e_valor_final_que_fica_no_recalculo_e_pede_revisao() {
    let a = preparar().await;
    let nome = "Caio Valor Exemplo";
    let (caio, v) = a.clt(nome).await;
    a.calcular("2026-12").await;
    let va0 = centavos(&a.item("2026-12", nome, "va").await["valor_final"]);
    let vt0 = centavos(&a.item("2026-12", nome, "vt").await["valor_final"]);

    let (s, e) = a
        .pedir(
            "direcao",
            "POST",
            "/api/v1/concessoes",
            Some(json!({ "tipo": "dias", "vinculo_id": v, "competencia": "2026-12", "motivo": "x" })),
        )
        .await;
    assert_eq!((s, e["erro"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("dias_invalidos")));
    let dias = a
        .conceder(json!({ "tipo": "dias", "vinculo_id": v, "competencia": "2026-12", "dias_va": 2,
                          "dias_vt": -1, "motivo": "Plantão extra (exemplo)" }))
        .await;
    assert_eq!(centavos(&a.item("2026-12", nome, "va").await["valor_final"]), va0 + 4000);
    assert_eq!(centavos(&a.item("2026-12", nome, "vt").await["valor_final"]), vt0 - 1000);
    a.revogar(&dias).await;
    assert_eq!(centavos(&a.item("2026-12", nome, "va").await["valor_final"]), va0);

    // Valor final: fica no recálculo.
    let valor = a
        .conceder(json!({ "tipo": "valor", "vinculo_id": v, "competencia": "2026-12", "rubrica": "va",
                          "valor": 30000, "motivo": "Valor combinado (exemplo)" }))
        .await;
    assert_eq!(valor["calculado"], va0);
    let va = a.item("2026-12", nome, "va").await;
    assert_eq!(
        (va["valor_final"].clone(), va["ajuste"]["valor_concedido"].clone(), va["base_mudou"].clone()),
        (json!(30000), json!(30000), json!(false)),
        "{va}"
    );
    let (s, e) = a
        .pedir(
            "direcao",
            "POST",
            &format!("/api/v1/apuracoes/itens/{}/ajuste", va["id"].as_str().unwrap()),
            Some(json!({ "valor_centavos": 1, "motivo": "x", "versao": va["versao"] })),
        )
        .await;
    assert_eq!((s, e["erro"].as_str()), (StatusCode::CONFLICT, Some("valor_concedido")));

    a.falta(&caio, "2026-11-04").await;
    a.calcular("2026-12").await;
    let va = a.item("2026-12", nome, "va").await;
    assert_eq!(
        (va["valor_calculado"].clone(), va["valor_final"].clone(), va["base_mudou"].clone()),
        (json!(va0 - 2000), json!(30000), json!(true))
    );
    let f = a.fechamento("2026-12").await;
    assert_eq!(f["ajustados"], 1, "{f}");
    assert!(
        f["pendencias"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["tipo"] == "revisar_ajuste"
                && p["texto"].as_str().unwrap().contains("depois da concessão")),
        "{f}"
    );

    // Célula da folha.
    let cel = a
        .conceder(json!({ "tipo": "valor", "vinculo_id": v, "competencia": "2026-12", "medida": "he_comum",
                          "valor": 240, "motivo": "Horas combinadas (exemplo)" }))
        .await;
    let f = a.folha("2026-12", nome).await;
    assert_eq!(
        (f["celulas"]["he_comum"]["minutos"].clone(), f["celulas"]["he_comum"]["texto"].clone()),
        (json!(240), json!("004:00"))
    );
    assert_eq!(
        (f["ajustes"][0]["calculado"].clone(), f["ajustes"][0]["valor"].clone()),
        (json!(0), json!(240))
    );
    assert_eq!(a.fechamento("2026-12").await["ajustados"], 2);

    let (s, b) =
        a.bruto("direcao", "GET", "/api/v1/apuracoes/2026-12/exportar?formato=csv", None, None).await;
    assert_eq!(s, StatusCode::OK);
    let csv = String::from_utf8(b).unwrap();
    assert!(csv.contains("VA ajustado") && csv.contains("sim") && csv.contains("300,00"), "{csv}");

    a.revogar(&valor).await;
    a.revogar(&cel).await;
    let va = a.item("2026-12", nome, "va").await;
    assert_eq!((va["valor_final"].clone(), va["ajuste"].clone()), (json!(va0 - 2000), Value::Null));
    assert_eq!(a.folha("2026-12", nome).await["ajustes"], json!([]));
}

#[tokio::test]
async fn concessao_depois_de_aprovado_vira_deriva_e_nao_mexe_na_versao() {
    let a = preparar().await;
    let nome = "Duda Aprovada Exemplo";
    let (duda, v) = a.clt(nome).await;
    a.calcular("2026-12").await;
    let va0 = centavos(&a.item("2026-12", nome, "va").await["valor_final"]);
    a.ok("direcao", "POST", "/api/v1/fechamentos/2026-12/aprovar", None).await;

    let c = a
        .conceder(json!({ "tipo": "valor", "vinculo_id": v, "competencia": "2026-12", "rubrica": "va",
                          "valor": va0 + 5000, "motivo": "Depois da aprovação (exemplo)" }))
        .await;
    assert_eq!(centavos(&a.item("2026-12", nome, "va").await["valor_final"]), va0, "aprovado não muda");
    let d = a.ok("direcao", "GET", "/api/v1/fechamentos/2026-12/deriva", None).await;
    assert_eq!(d["itens"].as_array().unwrap().len(), 1, "{d}");
    assert_eq!(d["itens"][0]["diferenca_centavos"], 5000);
    assert!(d["itens"][0]["mudancas"].to_string().contains("concessão: "), "{d}");
    a.ok(
        "direcao",
        "POST",
        "/api/v1/fechamentos/2026-12/retificar",
        Some(json!({ "motivo": "Concessão (exemplo)", "assinatura": d["assinatura"] })),
    )
    .await;
    let va = a.item("2026-12", nome, "va").await;
    assert_eq!((va["valor_final"].clone(), va["ajustado"].clone()), (json!(va0 + 5000), json!(true)));
    let v1 = a.ok("direcao", "GET", "/api/v1/fechamentos/2026-12/versoes/1", None).await;
    let antes = &linha(&v1["apuracao"], nome)["va"];
    assert_eq!((antes["valor_final"].clone(), antes["ajustado"].clone()), (json!(va0), json!(false)));
    let extrato = a.ok("direcao", "GET", &format!("/api/v1/pessoas/{duda}/extrato"), None).await;
    assert!(extrato.to_string().contains("Depois da aprovação (exemplo)"), "{extrato}");

    // Revogada depois: a deriva volta ao calculado.
    a.revogar(&c).await;
    let d = a.ok("direcao", "GET", "/api/v1/fechamentos/2026-12/deriva", None).await;
    assert_eq!(d["itens"][0]["diferenca_centavos"], -5000, "{d}");
    a.ok(
        "direcao",
        "POST",
        "/api/v1/fechamentos/2026-12/retificar",
        Some(json!({ "motivo": "Revogada (exemplo)", "assinatura": d["assinatura"] })),
    )
    .await;
    let va = a.item("2026-12", nome, "va").await;
    assert_eq!((va["valor_final"].clone(), va["ajuste"].clone()), (json!(va0), Value::Null));
}
