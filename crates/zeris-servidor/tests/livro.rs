//! Livro de pagamentos, extras e avulsos, benefícios por vínculo e parâmetros (F3, fatia 1),
//! pela API. Só dados sintéticos.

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

    /// Pessoa informal em expediente desde 2026-01-05: `(pessoa, vínculo)`.
    async fn pessoa(&self, nome: &str) -> (String, String) {
        let c = self
            .ok(
                "administrativo",
                "POST",
                "/api/v1/pessoas",
                Some(
                    json!({ "nome": nome, "tipo": "informal", "inicio": "2026-01-05", "cargo_id": self.cargo,
                             "tipo_escala": "expediente_5x2" }),
                ),
            )
            .await;
        (c["id"].as_str().unwrap().into(), c["vinculo_id"].as_str().unwrap().into())
    }

    /// Extra de uma pessoa: id da ocorrência.
    async fn extra(&self, pessoa: &str, dia: &str, extra: Value) -> String {
        let v = self
            .ok(
                "administrativo",
                "POST",
                "/api/v1/ocorrencias",
                Some(json!({ "pessoa_id": pessoa, "tipo_id": EXTRA, "inicio": dia, "extra": extra })),
            )
            .await;
        v["id"].as_str().unwrap().into()
    }

    /// Envia um PDF sintético por `POST /arquivos`: o SHA-256.
    async fn enviar_pdf(&self, login: &str, n: u32) -> String {
        let req = Request::builder()
            .method("POST")
            .uri("/api/v1/arquivos")
            .header(header::ORIGIN, ORIGEM)
            .header(header::COOKIE, self.cookie(login))
            .body(Body::from(format!("%PDF-1.4\n% comprovante sintetico {n}\n%%EOF\n").into_bytes()))
            .unwrap();
        let resp = rotas(self.estado.clone()).oneshot(req).await.unwrap();
        let status = resp.status();
        let v: Value = serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
        assert_eq!(status, StatusCode::CREATED, "{v}");
        v["sha256"].as_str().unwrap().to_string()
    }

    fn contar(&self, sql: &'static str) -> i64 {
        self.estado.banco.ler_sync(move |c| Ok(c.query_row(sql, [], |r| r.get(0))?)).unwrap()
    }

    fn sql_falha(&self, sql: &str) -> bool {
        let sql = sql.to_string();
        self.estado.banco.escrever_sync(move |tx| Ok(tx.execute_batch(&sql)?)).is_err()
    }
}

fn grupo<'a>(lista: &'a Value, nome: &str) -> &'a Value {
    lista["grupos"].as_array().unwrap().iter().find(|g| g["beneficiario"]["nome"] == nome).unwrap()
}

fn situacao(lista: &Value, ocorrencia: &str) -> Option<String> {
    lista["grupos"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|g| g["extras"].as_array().unwrap())
        .find(|x| x["ocorrencia_id"] == ocorrencia)
        .map(|x| x["situacao"].as_str().unwrap().to_string())
}

#[tokio::test]
async fn extras_quitacao_em_lote_estorno_e_extrato() {
    let a = ambiente();
    let (ana, _) = a.pessoa("Ana Livro Exemplo").await;
    let (beto, _) = a.pessoa("Beto Livro Exemplo").await;
    let por_fora = json!({ "modalidade": "interno_por_fora" });
    let e1 = a.extra(&ana, "2026-12-08", por_fora.clone()).await;
    let holerite = a.extra(&ana, "2026-12-09", json!({ "modalidade": "interno_holerite" })).await;
    let e_beto = a.extra(&beto, "2026-12-09", por_fora.clone()).await;
    // Parâmetro vigente na data do extra: R$ 150,00 até 10/12; R$ 180,00 desde 11/12.
    a.ok(
        "direcao",
        "PUT",
        "/api/v1/parametros/extra_interno_por_fora",
        Some(json!({ "valor": 18000, "a_partir_de": "2026-12-11", "motivo": "Reajuste fictício" })),
    )
    .await;
    let e2 = a.extra(&ana, "2026-12-12", por_fora.clone()).await;

    // A pagar: por beneficiário, com o holerite "a definir" (cargo não marcado, D36) e a data
    // sugerida (5 ou 20).
    let (s, _) = a.pedir("consulta", "GET", "/api/v1/extras", None).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "a Consulta não vê valores");
    let lista = a.ok("administrativo", "GET", "/api/v1/extras?aba=a_pagar", None).await;
    let g = grupo(&lista, "Ana Livro Exemplo");
    let valores: Vec<Value> =
        g["extras"].as_array().unwrap().iter().map(|x| x["valor_sugerido_centavos"].clone()).collect();
    assert_eq!(valores, [json!(15000), Value::Null, json!(18000)]);
    assert_eq!(g["total_centavos"], 33000);
    assert_eq!(situacao(&lista, &holerite).as_deref(), Some("a_pagar_holerite"));
    let linha_holerite = &g["extras"][1];
    assert!(
        linha_holerite["holerite_a_definir"].as_str().unwrap().contains("não está marcado"),
        "{linha_holerite}"
    );
    assert_eq!(linha_holerite["calculo_holerite"], Value::Null);
    let dia: String = lista["data_sugerida"].as_str().unwrap().into();
    assert!(dia.ends_with("-05") || dia.ends_with("-20"), "{dia}");

    // Quitação em lote: só a Direção; idempotente pela chave.
    let pedido = json!({ "itens": [{ "ocorrencia_id": e1 }, { "ocorrencia_id": e2 }], "data": "2026-12-20" });
    let (s, _) = a.pedir("administrativo", "POST", "/api/v1/extras/quitacoes", Some(pedido.clone())).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, b) = a
        .bruto("direcao", "POST", "/api/v1/extras/quitacoes", Some(pedido.clone()), Some("quitar-ana-1"))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{}", String::from_utf8_lossy(&b));
    let l: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(
        (l["valor_centavos"].clone(), l["natureza"].clone(), l["meio"].clone(), l["competencia"].clone()),
        (json!(33000), json!("extra_por_fora"), json!("pix"), json!("2026-12"))
    );
    assert_eq!(l["ocorrencias"].as_array().unwrap().len(), 2);
    let (s, b) =
        a.bruto("direcao", "POST", "/api/v1/extras/quitacoes", Some(pedido), Some("quitar-ana-1")).await;
    assert_eq!(s, StatusCode::CREATED);
    let repetido: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(repetido["id"], l["id"], "repetir a chave devolve o mesmo lançamento");
    assert_eq!(a.contar("SELECT count(*) FROM lancamento"), 1);
    let original = l["id"].as_str().unwrap().to_string();

    // Extra quitado duas vezes: recusado pela API e pelo banco.
    let (s, v) = a
        .pedir(
            "direcao",
            "POST",
            "/api/v1/extras/quitacoes",
            Some(json!({ "itens": [{ "ocorrencia_id": e1 }], "data": "2026-12-20" })),
        )
        .await;
    assert_eq!((s, v["erro"].as_str()), (StatusCode::CONFLICT, Some("extra_ja_pago")), "{v}");
    assert!(a.sql_falha(
        "INSERT INTO lancamento_ocorrencia (lancamento_id, ocorrencia_id, valor_centavos)
         SELECT lancamento_id, ocorrencia_id, 1 FROM lancamento_ocorrencia LIMIT 1"
    ));
    // O livro não se altera nem se apaga.
    assert!(a.sql_falha("UPDATE lancamento SET valor_centavos = 1"));
    assert!(a.sql_falha("DELETE FROM lancamento"));
    // Holerite e beneficiários diferentes.
    let (s, v) = a
        .pedir(
            "direcao",
            "POST",
            "/api/v1/extras/quitacoes",
            Some(json!({ "itens": [{ "ocorrencia_id": holerite }], "data": "2026-12-20" })),
        )
        .await;
    assert_eq!((s, v["erro"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("extra_holerite_a_definir")));
    let (s, v) = a
        .pedir(
            "direcao",
            "POST",
            "/api/v1/extras/quitacoes",
            Some(json!({ "itens": [{ "ocorrencia_id": e_beto }, { "ocorrencia_id": holerite }], "data": "2026-12-20" })),
        )
        .await;
    assert_eq!((s, v["erro"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("beneficiarios_diferentes")));
    // Valor diferente do registrado exige motivo.
    let (s, v) = a
        .pedir(
            "direcao",
            "POST",
            "/api/v1/extras/quitacoes",
            Some(json!({ "itens": [{ "ocorrencia_id": e_beto, "valor_centavos": 16000 }], "data": "2026-12-20" })),
        )
        .await;
    assert_eq!((s, v["erro"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("motivo_obrigatorio")));

    // Pagos.
    let pagos = a.ok("administrativo", "GET", "/api/v1/extras?aba=pagos", None).await;
    assert_eq!(situacao(&pagos, &e1).as_deref(), Some("pago"));
    assert_eq!(grupo(&pagos, "Ana Livro Exemplo")["total_centavos"], 33000);

    // Estorno: novo lançamento oposto; os extras voltam a "a pagar".
    let estorno = json!({ "motivo": "PIX devolvido (exemplo)", "data": "2026-12-21" });
    let (s, _) = a
        .pedir(
            "administrativo",
            "POST",
            &format!("/api/v1/lancamentos/{original}/estorno"),
            Some(estorno.clone()),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let est = a
        .ok("direcao", "POST", &format!("/api/v1/lancamentos/{original}/estorno"), Some(estorno.clone()))
        .await;
    assert_eq!((est["valor_centavos"].clone(), est["estorno_de"].clone()), (json!(-33000), json!(original)));
    let lista = a.ok("administrativo", "GET", "/api/v1/extras", None).await;
    assert_eq!(situacao(&lista, &e1).as_deref(), Some("a_pagar"));
    // Estorno de estorno e estorno repetido.
    let (s, v) = a
        .pedir(
            "direcao",
            "POST",
            &format!("/api/v1/lancamentos/{}/estorno", est["id"].as_str().unwrap()),
            Some(estorno.clone()),
        )
        .await;
    assert_eq!((s, v["erro"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("estorno_de_estorno")));
    let (s, v) =
        a.pedir("direcao", "POST", &format!("/api/v1/lancamentos/{original}/estorno"), Some(estorno)).await;
    assert_eq!((s, v["erro"].as_str()), (StatusCode::CONFLICT, Some("ja_estornado")));
    // Estorno de estorno também é barrado no banco.
    assert!(a.sql_falha(&format!(
        "INSERT INTO lancamento (id, vinculo_id, natureza, meio, competencia, data, valor_centavos, estorno_de, criado_em, criado_por)
         SELECT 'x', vinculo_id, natureza, meio, competencia, data, -valor_centavos, id, criado_em, criado_por
         FROM lancamento WHERE id = '{}'",
        est["id"].as_str().unwrap()
    )));
    // Paga de novo (o mesmo extra, outra chave).
    a.ok(
        "direcao",
        "POST",
        "/api/v1/extras/quitacoes",
        Some(json!({ "itens": [{ "ocorrencia_id": e1 }], "data": "2026-12-22" })),
    )
    .await;

    // Extrato: a competência soma zero com o estorno, mais o novo pagamento.
    let (s, _) = a.pedir("consulta", "GET", &format!("/api/v1/pessoas/{ana}/extrato"), None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let x = a.ok("administrativo", "GET", &format!("/api/v1/pessoas/{ana}/extrato"), None).await;
    let c = &x["competencias"][0];
    assert_eq!((c["competencia"].clone(), c["total_centavos"].clone()), (json!("2026-12"), json!(15000)));
    let ls = c["lancamentos"].as_array().unwrap();
    assert_eq!(ls.len(), 3);
    assert_eq!(ls.iter().find(|l| l["id"] == original.as_str()).unwrap()["estornado_por"], est["id"]);
    let (s, b) = a
        .bruto("administrativo", "GET", &format!("/api/v1/pessoas/{ana}/extrato/exportar"), None, None)
        .await;
    assert_eq!(s, StatusCode::OK);
    let csv = String::from_utf8(b).unwrap();
    assert!(csv.contains("Estornado") && csv.contains(";Estorno;") && csv.contains("-330,00"), "{csv}");
    let (s, b) = a
        .bruto(
            "administrativo",
            "GET",
            &format!("/api/v1/pessoas/{ana}/extrato/exportar?formato=xlsx"),
            None,
            None,
        )
        .await;
    assert_eq!((s, &b[..2]), (StatusCode::OK, &b"PK"[..]));
    assert!(
        a.contar("SELECT count(*) FROM acesso_sensivel WHERE classe = 'remuneracao' AND tipo = 'exportacao'")
            >= 2
    );
    assert!(
        a.contar("SELECT count(*) FROM acesso_sensivel WHERE classe = 'remuneracao' AND tipo = 'campo'") >= 3
    );
}

#[tokio::test]
async fn extra_pago_fora_do_livro_e_legado() {
    let a = ambiente();
    let (ana, _) = a.pessoa("Ana Legado Exemplo").await;
    let pago = a
        .extra(
            &ana,
            "2026-12-08",
            json!({ "modalidade": "interno_por_fora", "pagamento": "pago", "pago_em": "2026-12-10" }),
        )
        .await;
    let pagos = a.ok("direcao", "GET", "/api/v1/extras?aba=pagos", None).await;
    assert_eq!(situacao(&pagos, &pago).as_deref(), Some("pago_legado"));
    let x = &grupo(&pagos, "Ana Legado Exemplo")["extras"][0];
    assert_eq!(x["pago_em"], "2026-12-10");
    let (s, v) = a
        .pedir(
            "direcao",
            "POST",
            "/api/v1/extras/quitacoes",
            Some(json!({ "itens": [{ "ocorrencia_id": pago }], "data": "2026-12-20" })),
        )
        .await;
    assert_eq!((s, v["erro"].as_str()), (StatusCode::CONFLICT, Some("extra_ja_pago")));
}

#[tokio::test]
async fn lancamento_avulso_com_sinal_pela_natureza() {
    let a = ambiente();
    let (ana, v) = a.pessoa("Ana Avulso Exemplo").await;
    let base = json!({ "vinculo_id": v, "natureza": "desconto_marmita", "meio": "holerite",
                       "competencia": "2026-12", "data": "2026-12-15", "valor_centavos": 2000 });
    let (s, _) = a.pedir("administrativo", "POST", "/api/v1/lancamentos", Some(base.clone())).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let l = a.ok("direcao", "POST", "/api/v1/lancamentos", Some(base.clone())).await;
    assert_eq!(l["valor_centavos"], -2000, "desconto fica negativo");
    let mut dif = base.clone();
    dif["natureza"] = json!("diferenca_deposito");
    dif["valor_centavos"] = json!(-350);
    assert_eq!(a.ok("direcao", "POST", "/api/v1/lancamentos", Some(dif)).await["valor_centavos"], -350);
    for (campo, valor) in [
        ("valor_centavos", json!(-100)),
        ("valor_centavos", json!(0)),
        ("competencia", json!("2026-13")),
        ("documento_id", json!("nao-existe")),
        ("vinculo_id", Value::Null),
    ] {
        let mut ruim = base.clone();
        ruim["natureza"] = json!("credito_va");
        ruim[campo] = valor;
        let (s, v) = a.pedir("direcao", "POST", "/api/v1/lancamentos", Some(ruim)).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{campo}: {v}");
    }
    let x =
        a.ok("direcao", "GET", &format!("/api/v1/pessoas/{ana}/extrato?de=2026-12&ate=2026-12"), None).await;
    assert_eq!(x["competencias"][0]["total_centavos"], -2350);
    let x = a.ok("direcao", "GET", &format!("/api/v1/pessoas/{ana}/extrato?de=2027-01"), None).await;
    assert_eq!(x["competencias"], json!([]));
}

#[tokio::test]
async fn parametros_impacto_e_beneficios_do_vinculo_com_lote() {
    let a = ambiente();
    let (ana, v_ana) = a.pessoa("Ana Benefício Exemplo").await;
    let (_, v_beto) = a.pessoa("Beto Benefício Exemplo").await;

    // Parâmetros: chaves novas sem valor, marmita de D30 desde 01/12/2026.
    let ps = a.ok("administrativo", "GET", "/api/v1/parametros", None).await;
    let p = |c: &str| ps.as_array().unwrap().iter().find(|p| p["chave"] == c).cloned().unwrap();
    assert!(p("va_dia")["vigente"].is_null());
    assert_eq!(p("adiantamento_percentual")["unidade"], "percentual");
    assert_eq!(
        (p("marmita_valor")["vigente"]["valor"].clone(), p("marmita_valor")["vigente"]["inicio"].clone()),
        (json!(2000), json!("2026-12-01"))
    );
    let (s, _) = a
        .pedir(
            "administrativo",
            "PUT",
            "/api/v1/parametros/va_dia",
            Some(json!({ "valor": 2500, "a_partir_de": "2027-01-01" })),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    a.ok(
        "direcao",
        "PUT",
        "/api/v1/parametros/va_dia",
        Some(json!({ "valor": 2500, "a_partir_de": "2027-01-01" })),
    )
    .await;
    let (s, _) = a
        .pedir(
            "direcao",
            "PUT",
            "/api/v1/parametros/adiantamento_percentual",
            Some(json!({ "valor": 10_001, "a_partir_de": "2027-01-01" })),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    // Benefícios do vínculo com vigência; VT com 2 passagens por padrão.
    let perfil = a.ok("direcao", "GET", &format!("/api/v1/pessoas/{ana}"), None).await;
    let versao = perfil["vinculos"][0]["versoes"]["elegibilidade"].clone();
    let perfil = a
        .ok(
            "administrativo",
            "POST",
            &format!("/api/v1/vinculos/{v_ana}/elegibilidade"),
            Some(json!({ "valor": { "va": true, "vt": true, "adiantamento": false }, "a_partir_de": "2026-12-01",
                         "tipo": "mudanca", "versao": versao })),
        )
        .await;
    let e = &perfil["vinculos"][0]["elegibilidade"][0];
    assert_eq!(
        (e["inicio"].clone(), e["valor"]["vt_passagens_dia"].clone()),
        (json!("2026-12-01"), json!(2))
    );
    let (s, _) = a
        .pedir(
            "administrativo",
            "POST",
            &format!("/api/v1/vinculos/{v_beto}/elegibilidade"),
            Some(json!({ "valor": { "va": true, "vt": false, "vt_passagens_dia": 2, "adiantamento": false },
                         "a_partir_de": "2026-12-01", "tipo": "mudanca" })),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "passagens só com VT");
    let consulta = a.ok("consulta", "GET", &format!("/api/v1/pessoas/{ana}"), None).await;
    assert_eq!(consulta["vinculos"][0]["elegibilidade"], json!([]), "a Consulta não vê benefícios");

    // Lote: Beto passa a receber VA e adiantamento.
    let alteracao = json!({ "campo": "elegibilidade", "valor": { "va": true, "vt": false, "adiantamento": true },
                            "vigencia": { "a_partir_de": "2026-12-01", "tipo": "mudanca" } });
    let previa = a
        .ok(
            "administrativo",
            "POST",
            "/api/v1/lotes/previa",
            Some(json!({ "alteracao": alteracao, "alvos": [v_beto] })),
        )
        .await;
    assert_eq!(previa["mudam"], 1, "{previa}");
    let itens = vec![json!({ "id": v_beto, "versao": previa["itens"][0]["versao"] })];
    let r = a
        .ok(
            "administrativo",
            "POST",
            "/api/v1/lotes",
            Some(json!({ "alteracao": alteracao, "itens": itens })),
        )
        .await;
    assert_eq!(r["gravados"], 1, "{r}");

    // Prévia de impacto: só a contagem.
    assert_eq!(a_impacto(&a, "va_dia").await, 2);
    assert_eq!(a_impacto(&a, "vt_dia").await, 1);
    assert_eq!(a_impacto(&a, "adiantamento_percentual").await, 1);
    assert_eq!(a_impacto(&a, "marmita_valor").await, 2);
    let (s, _) =
        a.pedir("consulta", "GET", "/api/v1/parametros/va_dia/impacto?a_partir_de=2027-01-01", None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

async fn a_impacto(a: &Ambiente, chave: &str) -> i64 {
    let v = a
        .ok(
            "administrativo",
            "GET",
            &format!("/api/v1/parametros/{chave}/impacto?a_partir_de=2027-01-01"),
            None,
        )
        .await;
    v["vinculos"].as_i64().unwrap()
}

/// D36: o extra no holerite tem valor pela regra `extra_holerite_v1` quando o cargo está
/// marcado; a quitação vai para o holerite, com a memória de cálculo, e o comprovante pode ser
/// enviado na hora (inclusive para fornecedor, sem pessoa).
#[tokio::test]
async fn extra_no_holerite_com_valor_memoria_e_comprovante() {
    let a = ambiente();
    let (ana, _) = a.pessoa("Ana Holerite Exemplo").await;
    let h1 = a.extra(&ana, "2026-12-09", json!({ "modalidade": "interno_holerite" })).await;
    let h2 = a.extra(&ana, "2026-12-10", json!({ "modalidade": "interno_holerite" })).await;
    let fora = a.extra(&ana, "2026-12-11", json!({ "modalidade": "interno_por_fora" })).await;

    // Sem a marca no cargo: "a definir".
    let lista = a.ok("direcao", "GET", "/api/v1/extras", None).await;
    assert!(grupo(&lista, "Ana Holerite Exemplo")["extras"][0]["holerite_a_definir"].is_string());

    // Marca o cargo, mas sem salário: continua "a definir", com o motivo.
    let cargo = a.cargo.clone();
    a.ok(
        "direcao",
        "PATCH",
        &format!("/api/v1/cargos/{cargo}"),
        Some(json!({ "padroes": { "extra_em_holerite": true } })),
    )
    .await;
    let lista = a.ok("direcao", "GET", "/api/v1/extras", None).await;
    let x = &grupo(&lista, "Ana Holerite Exemplo")["extras"][0];
    assert!(x["holerite_a_definir"].as_str().unwrap().contains("salário"), "{x}");

    // Com salário de R$ 2.200,00: 2200 ÷ 220 × 12 × 1,60 = R$ 192,00 (parâmetros de D36, com o adicional de D40).
    a.ok(
        "direcao",
        "POST",
        &format!("/api/v1/cargos/{cargo}/salario"),
        Some(json!({ "valor": 220000, "a_partir_de": "2026-01-01", "tipo": "mudanca" })),
    )
    .await;
    let lista = a.ok("direcao", "GET", "/api/v1/extras", None).await;
    let g = grupo(&lista, "Ana Holerite Exemplo");
    let x = &g["extras"][0];
    assert_eq!(x["valor_sugerido_centavos"], 19200, "{x}");
    assert_eq!(x["holerite_a_definir"], Value::Null);
    assert_eq!(
        x["calculo_holerite"],
        json!({ "regra": "extra_holerite_v1", "cargo_id": cargo, "cargo_nome": "Cargo Exemplo",
                "salario_centavos": 220000, "divisor": 220, "horas": 12, "adicional": 6000,
                "valor_centavos": 19200 })
    );
    assert_eq!(g["beneficiario"]["externo"], false);

    // Holerite e por fora não se quitam juntos.
    let (s, v) = a
        .pedir(
            "direcao",
            "POST",
            "/api/v1/extras/quitacoes",
            Some(json!({ "itens": [{ "ocorrencia_id": h1 }, { "ocorrencia_id": fora }], "data": "2026-12-20" })),
        )
        .await;
    assert_eq!((s, v["erro"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("meios_diferentes")), "{v}");

    // Quitação no holerite, com comprovante enviado na hora.
    let sha = a.enviar_pdf("direcao", 1).await;
    let l = a
        .ok(
            "direcao",
            "POST",
            "/api/v1/extras/quitacoes",
            Some(json!({ "itens": [{ "ocorrencia_id": h1 }, { "ocorrencia_id": h2 }], "data": "2027-01-05",
                         "competencia": "2026-12",
                         "comprovante": { "sha256": sha, "nome_original": "holerite.pdf" } })),
        )
        .await;
    assert_eq!(
        (l["natureza"].clone(), l["meio"].clone(), l["valor_centavos"].clone(), l["competencia"].clone()),
        (json!("extra_holerite"), json!("holerite"), json!(38400), json!("2026-12"))
    );
    assert_eq!(l["natureza_rotulo"], "Extra em holerite");
    let doc = l["documento_id"].as_str().unwrap().to_string();
    let (pessoa_doc, classe): (Option<String>, String) = {
        let d = doc.clone();
        a.estado
            .banco
            .ler_sync(move |c| {
                Ok(c.query_row(
                    "SELECT pessoa_id, classe_sensibilidade FROM documento WHERE id = ?1",
                    [d],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?)
            })
            .unwrap()
    };
    assert_eq!((pessoa_doc.as_deref(), classe.as_str()), (Some(ana.as_str()), "remuneracao"));
    // A memória de cálculo fica na ligação, e não muda depois.
    assert_eq!(
        a.contar(
            "SELECT count(*) FROM lancamento_ocorrencia
              WHERE json_extract(memoria, '$.regra') = 'extra_holerite_v1'
                AND json_extract(memoria, '$.salario_centavos') = 220000"
        ),
        2
    );
    assert!(a.sql_falha("UPDATE lancamento_ocorrencia SET memoria = NULL"));
    let pagos = a.ok("direcao", "GET", "/api/v1/extras?aba=pagos", None).await;
    assert_eq!(situacao(&pagos, &h1).as_deref(), Some("pago"));

    // Documento existente e arquivo novo juntos: recusado.
    let sha2 = a.enviar_pdf("direcao", 2).await;
    let (s, _) = a
        .pedir(
            "direcao",
            "POST",
            "/api/v1/extras/quitacoes",
            Some(json!({ "itens": [{ "ocorrencia_id": fora }], "data": "2026-12-20", "documento_id": doc,
                         "comprovante": { "sha256": sha2 } })),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    // Comprovante de pagamento a fornecedor: documento sem pessoa.
    let fornecedor: String = a
        .estado
        .banco
        .escrever_sync(|tx| {
            let id = relogio::novo_id();
            tx.execute(
                "INSERT INTO fornecedor (id, nome, criado_em, atualizado_em) VALUES (?1, 'Empresa Exemplo', ?2, ?2)",
                rusqlite::params![id, relogio::agora()],
            )?;
            Ok(id)
        })
        .unwrap();
    let l = a
        .ok(
            "direcao",
            "POST",
            "/api/v1/lancamentos",
            Some(json!({ "fornecedor_id": fornecedor, "natureza": "pagamento_contratado", "meio": "pix",
                         "competencia": "2026-12", "data": "2026-12-20", "valor_centavos": 50000,
                         "comprovante": { "sha256": sha2, "nome_original": "pix.pdf" } })),
        )
        .await;
    let d = l["documento_id"].as_str().unwrap().to_string();
    let sem_pessoa: bool = a
        .estado
        .banco
        .ler_sync(move |c| {
            Ok(c.query_row(
                "SELECT pessoa_id IS NULL AND estado = 'ativo' FROM documento WHERE id = ?1",
                [d],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert!(sem_pessoa);
    // Fora do comprovante, documento ativo sem pessoa continua proibido.
    assert!(a.sql_falha(
        "UPDATE documento SET categoria_id = '01a25104-d18e-700e-800e-00000000000e' WHERE pessoa_id IS NULL"
    ));
}

/// D52: externo sem telefone e PIX tem o extra lançado, mas não pago.
#[tokio::test]
async fn externo_sem_contato_nao_se_paga() {
    let a = ambiente();
    let c = a
        .ok(
            "administrativo",
            "POST",
            "/api/v1/pessoas",
            Some(json!({ "nome": "Externa Sem Contato", "tipo": "externo_extra" })),
        )
        .await;
    let pessoa = c["id"].as_str().unwrap();
    let vinculo = c["vinculo_id"].as_str().unwrap();
    let extra = |pagamento: &str, pago_em: Value| json!({ "modalidade": "externo_conhecido", "valor_centavos": null, "pagamento": pagamento, "pago_em": pago_em });
    // O valor padrão precisa existir na data; com ele informado igual ao padrão não pede motivo.
    let (s, e) = a
        .pedir(
            "direcao",
            "POST",
            "/api/v1/ocorrencias",
            Some(json!({ "pessoa_id": pessoa, "tipo_id": EXTRA, "inicio": "2026-12-10",
                         "extra": extra("pago", json!("2026-12-11")) })),
        )
        .await;
    assert_eq!(
        (s, e["erro"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("contato_incompleto")),
        "{e}"
    );
    let oid = a.extra(pessoa, "2026-12-10", extra("a_pagar", Value::Null)).await;

    let l = a.ok("direcao", "GET", "/api/v1/extras?aba=a_pagar", None).await;
    let item = &l["grupos"][0]["extras"][0];
    assert!(item["impedimento"].as_str().unwrap().contains("sem telefone e chave PIX"), "{l}");
    let (s, e) = a
        .pedir(
            "direcao",
            "POST",
            "/api/v1/extras/quitacoes",
            Some(json!({ "itens": [{ "ocorrencia_id": oid }], "data": "2026-12-15" })),
        )
        .await;
    assert_eq!(
        (s, e["erro"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("contato_incompleto")),
        "{e}"
    );
    let (s, e) = a
        .pedir(
            "direcao",
            "POST",
            "/api/v1/lancamentos",
            Some(json!({ "vinculo_id": vinculo, "natureza": "extra_por_fora", "meio": "pix",
                         "competencia": "2026-12", "data": "2026-12-15", "valor_centavos": 100 })),
        )
        .await;
    assert_eq!(
        (s, e["erro"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("contato_incompleto")),
        "{e}"
    );
}
