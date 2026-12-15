//! Fechamento da competência (F3, fatia 3), pela API: aprovar com e sem bloqueio, snapshot
//! imutável, enviado, deriva com "levar para o mês seguinte" e retificação com pendência de
//! compensação. Só dados sintéticos.

use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tower::ServiceExt;
use zeris_dominio::Papel;
use zeris_dominio::formatar_data;
use zeris_servidor::blobs::ArmazemBlobs;
use zeris_servidor::config::Config;
use zeris_servidor::db::Banco;
use zeris_servidor::http::{Estado, rotas};
use zeris_servidor::{auth, cadastros, contas, migracoes, relogio};

const ORIGEM: &str = "http://127.0.0.1:8480";
const FALTA: &str = "01a25104-d198-7018-8018-000000000018";
const ATESTADO: &str = "01a25104-d192-7012-8012-000000000012";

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

    async fn ocorrencia(&self, corpo: Value) {
        self.ok("administrativo", "POST", "/api/v1/ocorrencias", Some(corpo)).await;
    }

    async fn lancar(&self, vinculo: &str, natureza: &str, meio: &str, valor: i64) {
        self.ok(
            "direcao",
            "POST",
            "/api/v1/lancamentos",
            Some(
                json!({ "vinculo_id": vinculo, "natureza": natureza, "meio": meio, "competencia": "2026-12",
                         "data": "2026-12-05", "valor_centavos": valor }),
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
    /// Pessoa 5x2 com VA desde novembro: `(pessoa, vínculo)`.
    async fn com_va(&self, nome: &str) -> (String, String) {
        let (p, v) = self.pessoa(nome).await;
        self.beneficios(&p, &v, true, false, false, "2026-11-01").await;
        (p, v)
    }

    async fn fechamento(&self, competencia: &str) -> Value {
        self.ok("direcao", "GET", &format!("/api/v1/fechamentos/{competencia}"), None).await
    }

    async fn deriva(&self, competencia: &str) -> Value {
        self.ok("direcao", "GET", &format!("/api/v1/fechamentos/{competencia}/deriva"), None).await
    }

    async fn acao(&self, caminho: &str, corpo: Option<Value>) -> (StatusCode, Value) {
        self.pedir("direcao", "POST", caminho, corpo).await
    }

    fn sql(&self, sql: &'static str) -> Result<usize, String> {
        self.estado.banco.escrever_sync(move |tx| Ok(tx.execute(sql, [])?)).map_err(|e| e.to_string())
    }
}

fn hoje() -> String {
    formatar_data(relogio::hoje())
}

#[tokio::test]
async fn aprovar_com_e_sem_bloqueio_snapshot_imutavel_e_enviado() {
    let a = ambiente();
    a.parametro("va_dia", 2000, "2026-11-01").await;
    let (ana, _) = a.com_va("Ana Fechamento Exemplo").await;
    // Dino é informal sem escala: não dá para contar os dias (bloqueio).
    let c = a
        .ok(
            "administrativo",
            "POST",
            "/api/v1/pessoas",
            Some(json!({ "nome": "Dino Fechamento Exemplo", "tipo": "informal", "inicio": "2026-01-05",
                         "cargo_id": a.cargo })),
        )
        .await;
    let (dino, v_dino) =
        (c["id"].as_str().unwrap().to_string(), c["vinculo_id"].as_str().unwrap().to_string());
    a.beneficios(&dino, &v_dino, true, false, false, "2026-11-01").await;

    let (s, v) = a.acao("/api/v1/fechamentos/2026-12/aprovar", None).await;
    assert_eq!((s, v["erro"].clone()), (StatusCode::UNPROCESSABLE_ENTITY, json!("sem_apuracao")), "{v}");
    let r = a.calcular("2026-12").await;
    let f = a.fechamento("2026-12").await;
    assert_eq!(
        (f["estado"].clone(), f["itens"].clone(), f["versao"].clone()),
        (json!("rascunho"), json!(2), Value::Null)
    );
    assert_eq!(f["bloqueios"].as_array().unwrap().len(), 1, "{f}");
    assert_eq!(f["bloqueios"][0]["nome"], "Dino Fechamento Exemplo");
    // Rótulo legível da regra de base, junto com o código.
    let base = &linha(&r["apuracao"], "Ana Fechamento Exemplo")["va"]["memoria"]["base"];
    assert_eq!(
        (base["regra"].clone(), base["regra_rotulo"].clone()),
        (json!("dias_uteis_5x2"), json!("dias úteis (segunda a sexta, menos feriados)"))
    );

    // Papéis e bloqueio.
    let (s, _) = a.pedir("administrativo", "POST", "/api/v1/fechamentos/2026-12/aprovar", None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = a.pedir("consulta", "GET", "/api/v1/fechamentos/2026-12", None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, v) = a.acao("/api/v1/fechamentos/2026-12/aprovar", None).await;
    assert_eq!(
        (s, v["erro"].clone()),
        (StatusCode::UNPROCESSABLE_ENTITY, json!("aprovacao_bloqueada")),
        "{v}"
    );

    // O valor manual desbloqueia; a falta de escala continua como pendência, com "ciente".
    let item = linha(&r["apuracao"], "Dino Fechamento Exemplo")["va"].clone();
    a.ok(
        "direcao",
        "POST",
        &format!("/api/v1/apuracoes/itens/{}/ajuste", item["id"].as_str().unwrap()),
        Some(json!({ "valor_centavos": 30000, "motivo": "valor combinado (exemplo)", "versao": item["versao"] })),
    )
    .await;
    let f = a.fechamento("2026-12").await;
    assert_eq!(f["bloqueios"], json!([]));
    let p = f["pendencias"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["nome"] == "Dino Fechamento Exemplo" && p["tipo"] == "pendencia")
        .unwrap_or_else(|| panic!("{f}"))
        .clone();
    assert!(p["texto"].as_str().unwrap().starts_with("sem escala"), "{p}");
    assert_eq!(p["ciente"], Value::Null);
    let f = a
        .ok(
            "direcao",
            "POST",
            "/api/v1/fechamentos/2026-12/ciente",
            Some(json!({ "chave": p["chave"], "ciente": true })),
        )
        .await;
    let p2 = f["pendencias"].as_array().unwrap().iter().find(|x| x["chave"] == p["chave"]).unwrap();
    assert_eq!(p2["ciente"]["autor"], "Pessoa Sintética");
    let (s, v) = a
        .acao("/api/v1/fechamentos/2026-12/ciente", Some(json!({ "chave": "não existe", "ciente": true })))
        .await;
    assert_eq!((s, v["erro"].clone()), (StatusCode::UNPROCESSABLE_ENTITY, json!("pendencia_inexistente")));

    // O cadastro mudou depois do cálculo: aprovar pede recálculo.
    a.ocorrencia(json!({ "pessoa_id": ana, "tipo_id": ATESTADO, "inicio": "2026-11-10" })).await;
    let (s, v) = a.acao("/api/v1/fechamentos/2026-12/aprovar", None).await;
    assert_eq!((s, v["erro"].clone()), (StatusCode::CONFLICT, json!("apuracao_desatualizada")), "{v}");
    a.calcular("2026-12").await;
    let f = a.ok("direcao", "POST", "/api/v1/fechamentos/2026-12/aprovar", None).await;
    assert_eq!((f["estado"].clone(), f["versao"].clone()), (json!("aprovado"), json!(1)));
    assert_eq!(f["versoes"].as_array().unwrap().len(), 1);
    assert_eq!(f["aprovado_por"], "Pessoa Sintética");
    let (s, v) = a.acao("/api/v1/fechamentos/2026-12/aprovar", None).await;
    assert_eq!((s, v["erro"].clone()), (StatusCode::CONFLICT, json!("competencia_fechada")));

    // Depois de aprovada, M não se recalcula nem se ajusta.
    let (s, v) = a.acao("/api/v1/apuracoes/2026-12/calcular", None).await;
    assert_eq!((s, v["erro"].clone()), (StatusCode::CONFLICT, json!("competencia_fechada")));
    let atual = linha(
        &a.ok("direcao", "GET", "/api/v1/apuracoes/2026-12", None).await,
        "Dino Fechamento Exemplo",
    )["va"]
        .clone();
    let (s, v) = a
        .acao(
            &format!("/api/v1/apuracoes/itens/{}/ajuste", atual["id"].as_str().unwrap()),
            Some(json!({ "valor_centavos": 1, "motivo": "teste", "versao": atual["versao"] })),
        )
        .await;
    assert_eq!((s, v["erro"].clone()), (StatusCode::CONFLICT, json!("competencia_fechada")));

    // Snapshot: JSON canônico com hash, imutável por trigger.
    let snap = a.ok("direcao", "GET", "/api/v1/fechamentos/2026-12/versoes/1", None).await;
    assert_eq!(snap["apuracao"]["totais"]["va_centavos"], f["totais"]["va_centavos"]);
    assert_eq!(snap["versao"]["hash"], f["versoes"][0]["hash"]);
    let (conteudo, hash): (String, String) = a
        .estado
        .banco
        .ler_sync(|c| {
            Ok(c.query_row("SELECT conteudo, hash FROM fechamento_versao", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?)
        })
        .unwrap();
    assert_eq!(hash, hex::encode(Sha256::digest(conteudo.as_bytes())));
    let e = a.sql("UPDATE fechamento_versao SET conteudo = '{}'").unwrap_err();
    assert!(e.contains("imutável"), "{e}");
    let e = a.sql("DELETE FROM fechamento_versao").unwrap_err();
    assert!(e.contains("imutável"), "{e}");
    let (s, _) = a.pedir("direcao", "GET", "/api/v1/fechamentos/2026-12/versoes/9", None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // Enviado: data não futura; uma vez só.
    let (s, _) = a.acao("/api/v1/fechamentos/2026-12/enviado", Some(json!({ "data": "2999-01-01" }))).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let f =
        a.ok("direcao", "POST", "/api/v1/fechamentos/2026-12/enviado", Some(json!({ "data": hoje() }))).await;
    assert_eq!((f["estado"].clone(), f["enviado_data"].clone()), (json!("enviado"), json!(hoje())));
    let (s, v) = a.acao("/api/v1/fechamentos/2026-12/enviado", Some(json!({ "data": hoje() }))).await;
    assert_eq!((s, v["erro"].clone()), (StatusCode::CONFLICT, json!("competencia_fechada")));
    let (s, v) = a.acao("/api/v1/fechamentos/2027-01/enviado", Some(json!({ "data": hoje() }))).await;
    assert_eq!((s, v["erro"].clone()), (StatusCode::CONFLICT, json!("competencia_em_rascunho")));
}

#[tokio::test]
async fn atestado_depois_de_enviado_deriva_e_levar_para_o_mes_seguinte() {
    let a = ambiente();
    a.parametro("va_dia", 2000, "2026-11-01").await;
    let (ana, _) = a.com_va("Ana Deriva Exemplo").await;
    a.calcular("2026-12").await;
    a.ok("direcao", "POST", "/api/v1/fechamentos/2026-12/aprovar", None).await;
    a.ok("direcao", "POST", "/api/v1/fechamentos/2026-12/enviado", Some(json!({ "data": hoje() }))).await;
    let v1 = a.fechamento("2026-12").await["totais"]["va_centavos"].as_i64().unwrap();
    assert_eq!(a.deriva("2026-12").await["itens"], json!([]));

    // Atestado de novembro lançado depois do envio: a competência de dezembro mudou.
    a.ocorrencia(json!({ "pessoa_id": ana, "tipo_id": ATESTADO, "inicio": "2026-11-10" })).await;
    let d = a.deriva("2026-12").await;
    assert_eq!(
        (d["estado"].clone(), d["padrao"].clone(), d["versao"].clone()),
        (json!("enviado"), json!("levar"), json!(1))
    );
    let i = &d["itens"][0];
    assert_eq!(d["itens"].as_array().unwrap().len(), 1, "{d}");
    assert_eq!(
        (
            i["situacao"].clone(),
            i["antes_centavos"].clone(),
            i["depois_centavos"].clone(),
            i["diferenca_centavos"].clone()
        ),
        (json!("alterado"), json!(v1), json!(v1 - 2000), json!(-2000))
    );
    assert!(i["mudancas"][0].as_str().unwrap().contains("desconta 1 dia"), "{i}");
    assert_eq!(
        (i["causas"][0]["tipo"].clone(), i["causas"][0]["data"].clone()),
        (json!("ocorrencia"), json!("2026-11-10"))
    );
    let f = a.fechamento("2026-12").await;
    assert_eq!((f["deriva"]["itens"].clone(), f["deriva"]["padrao"].clone()), (json!(1), json!("levar")));
    assert_eq!(f["totais"]["va_centavos"], json!(v1), "o aprovado não muda");

    // Levar: com a assinatura do diff visto.
    let (s, v) = a.acao("/api/v1/fechamentos/2026-12/levar", Some(json!({ "assinatura": "outra" }))).await;
    assert_eq!((s, v["erro"].clone()), (StatusCode::CONFLICT, json!("deriva_mudou")));
    let (s, _) = a
        .pedir(
            "administrativo",
            "POST",
            "/api/v1/fechamentos/2026-12/levar",
            Some(json!({ "assinatura": d["assinatura"] })),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let resto = a
        .ok(
            "direcao",
            "POST",
            "/api/v1/fechamentos/2026-12/levar",
            Some(json!({ "assinatura": d["assinatura"] })),
        )
        .await;
    assert_eq!(resto["itens"], json!([]));
    let f = a.fechamento("2026-12").await;
    assert_eq!((f["deriva"].clone(), f["versao"].clone()), (Value::Null, json!(1)));

    // Janeiro: a diferença entra no cálculo, "referente a 12/2026".
    let r = a.calcular("2027-01").await;
    let va = &linha(&r["apuracao"], "Ana Deriva Exemplo")["va"];
    let m = &va["memoria"];
    assert_eq!(
        (m["levados"][0]["competencia"].clone(), m["levados"][0]["diferenca_centavos"].clone()),
        (json!("2026-12"), json!(-2000))
    );
    assert_eq!(
        va["valor_calculado"].as_i64().unwrap(),
        m["resultado"]["resultado_centavos"].as_i64().unwrap() - 2000
    );
    assert!(
        m["linhas"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["rotulo"] == "Referente a 12/2026 (mudou depois da aprovação)"),
        "{m}"
    );

    // Outra mudança tardia: só a parte nova aparece. Retificar põe o que já foi levado num ajuste,
    // para não contar duas vezes.
    a.ocorrencia(json!({ "pessoa_id": ana, "tipo_id": FALTA, "inicio": "2026-11-12" })).await;
    let d = a.deriva("2026-12").await;
    let i = &d["itens"][0];
    assert_eq!(
        (i["levado_centavos"].clone(), i["depois_centavos"].clone(), i["diferenca_centavos"].clone()),
        (json!(-2000), json!(v1 - 4000), json!(-2000)),
        "{d}"
    );
    let (s, v) = a
        .acao(
            "/api/v1/fechamentos/2026-12/retificar",
            Some(json!({ "motivo": " ", "assinatura": d["assinatura"] })),
        )
        .await;
    assert_eq!((s, v["erro"].clone()), (StatusCode::UNPROCESSABLE_ENTITY, json!("motivo_obrigatorio")));
    let f = a
        .ok(
            "direcao",
            "POST",
            "/api/v1/fechamentos/2026-12/retificar",
            Some(json!({ "motivo": "falta lançada depois do envio", "assinatura": d["assinatura"] })),
        )
        .await;
    assert_eq!((f["versao"].clone(), f["deriva"].clone()), (json!(2), Value::Null), "{f}");
    assert_eq!(f["totais"]["va_centavos"], json!(v1 - 2000));
    let ap = a.ok("direcao", "GET", "/api/v1/apuracoes/2026-12", None).await;
    let item = &linha(&ap, "Ana Deriva Exemplo")["va"];
    assert_eq!(
        (item["valor_calculado"].clone(), item["ajuste"]["valor_centavos"].clone()),
        (json!(v1 - 4000), json!(2000))
    );
    assert!(item["ajuste"]["motivo"].as_str().unwrap().contains("levado para 01/2027"), "{item}");
    // A v1 continua igual.
    let snap = a.ok("direcao", "GET", "/api/v1/fechamentos/2026-12/versoes/1", None).await;
    assert_eq!(snap["apuracao"]["totais"]["va_centavos"], json!(v1));
    assert_eq!(a.contar("SELECT count(*) FROM deriva_resolucao"), 2);
}

#[tokio::test]
async fn retificar_depois_de_enviado_gera_compensacao_e_lancar_fecha() {
    let a = ambiente();
    a.parametro("va_dia", 2000, "2026-11-01").await;
    let (ana, v_ana) = a.com_va("Ana Compensação Exemplo").await;
    a.calcular("2026-12").await;
    a.ok("direcao", "POST", "/api/v1/fechamentos/2026-12/aprovar", None).await;
    let v1 = a.fechamento("2026-12").await["totais"]["va_centavos"].as_i64().unwrap();
    // O crédito do Flash de dezembro, como aprovado.
    a.lancar(&v_ana, "credito_va", "flash", v1).await;
    a.ok("direcao", "POST", "/api/v1/fechamentos/2026-12/enviado", Some(json!({ "data": hoje() }))).await;

    a.ocorrencia(json!({ "pessoa_id": ana, "tipo_id": ATESTADO, "inicio": "2026-11-10" })).await;
    let d = a.deriva("2026-12").await;
    let f = a
        .ok(
            "direcao",
            "POST",
            "/api/v1/fechamentos/2026-12/retificar",
            Some(json!({ "motivo": "atestado lançado depois do envio", "assinatura": d["assinatura"] })),
        )
        .await;
    assert_eq!(
        (f["versao"].clone(), f["estado"].clone(), f["compensacoes_abertas"].clone()),
        (json!(2), json!("enviado"), json!(1))
    );
    assert_eq!(f["versoes"][0]["motivo"], "atestado lançado depois do envio");

    let lista = a.ok("direcao", "GET", "/api/v1/compensacoes?estado=aberta", None).await;
    assert_eq!(lista.as_array().unwrap().len(), 1, "{lista}");
    let c = &lista[0];
    assert_eq!(
        (
            c["anterior_centavos"].clone(),
            c["previsto_centavos"].clone(),
            c["valor_centavos"].clone(),
            c["versao"].clone()
        ),
        (json!(v1), json!(v1 - 2000), json!(-2000), json!(2))
    );
    let id = c["id"].as_str().unwrap().to_string();
    let (s, _) = a.pedir("consulta", "GET", "/api/v1/compensacoes", None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let por_pessoa =
        a.ok("administrativo", "GET", &format!("/api/v1/compensacoes?pessoa_id={ana}"), None).await;
    assert_eq!(por_pessoa.as_array().unwrap().len(), 1);

    // Só pela pendência, numa competência posterior.
    let (s, v) = a
        .pedir(
            "direcao",
            "POST",
            "/api/v1/lancamentos",
            Some(json!({ "vinculo_id": v_ana, "natureza": "compensacao", "meio": "flash", "competencia": "2027-01",
                         "data": "2027-01-05", "valor_centavos": 2000 })),
        )
        .await;
    assert_eq!(
        (s, v["erro"].clone()),
        (StatusCode::UNPROCESSABLE_ENTITY, json!("compensacao_pela_pendencia"))
    );
    let lancar = |comp: &str| json!({ "competencia": comp, "data": "2027-01-05", "meio": "flash" });
    let (s, _) = a.acao(&format!("/api/v1/compensacoes/{id}/lancar"), Some(lancar("2026-12"))).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let c =
        a.ok("direcao", "POST", &format!("/api/v1/compensacoes/{id}/lancar"), Some(lancar("2027-01"))).await;
    assert_eq!(
        (c["estado"].clone(), c["lancamento"]["competencia"].clone()),
        (json!("lancada"), json!("2027-01"))
    );
    let (s, v) = a.acao(&format!("/api/v1/compensacoes/{id}/lancar"), Some(lancar("2027-01"))).await;
    assert_eq!((s, v["erro"].clone()), (StatusCode::CONFLICT, json!("compensacao_resolvida")));
    assert_eq!(a.fechamento("2026-12").await["compensacoes_abertas"], 0);

    // Previsto × creditado de dezembro fecha com a compensação.
    let p =
        a.ok("direcao", "GET", &format!("/api/v1/pessoas/{ana}/previsto?de=2026-12&ate=2026-12"), None).await;
    let item = &p["competencias"][0]["itens"][0];
    assert_eq!(
        (
            item["previsto_centavos"].clone(),
            item["creditado_centavos"].clone(),
            item["diferenca_centavos"].clone()
        ),
        (json!(v1 - 2000), json!(v1 - 2000), json!(0))
    );

    // Estornar o lançamento reabre a pendência; dispensar exige motivo.
    let lancamento = c["lancamento"]["id"].as_str().unwrap().to_string();
    a.ok(
        "direcao",
        "POST",
        &format!("/api/v1/lancamentos/{lancamento}/estorno"),
        Some(json!({ "motivo": "lançado em duplicidade" })),
    )
    .await;
    let c = &a.ok("direcao", "GET", "/api/v1/compensacoes?estado=aberta", None).await[0];
    assert_eq!((c["id"].clone(), c["lancamento"].clone()), (json!(id), Value::Null));
    let (s, v) = a.acao(&format!("/api/v1/compensacoes/{id}/dispensar"), Some(json!({ "motivo": "" }))).await;
    assert_eq!((s, v["erro"].clone()), (StatusCode::UNPROCESSABLE_ENTITY, json!("motivo_obrigatorio")));
    let c = a
        .ok(
            "direcao",
            "POST",
            &format!("/api/v1/compensacoes/{id}/dispensar"),
            Some(json!({ "motivo": "acerto feito no holerite (exemplo)" })),
        )
        .await;
    assert_eq!(
        (c["estado"].clone(), c["resolvida_por"].clone()),
        (json!("dispensada"), json!("Pessoa Sintética"))
    );
}

#[tokio::test]
async fn compensacao_e_a_diferenca_entre_versoes_mesmo_sem_credito_no_livro() {
    let a = ambiente();
    a.parametro("va_dia", 2000, "2026-11-01").await;
    let (ana, _) = a.com_va("Ana Versões Exemplo").await;
    a.calcular("2026-12").await;
    a.ok("direcao", "POST", "/api/v1/fechamentos/2026-12/aprovar", None).await;
    a.ok("direcao", "POST", "/api/v1/fechamentos/2026-12/enviado", Some(json!({ "data": hoje() }))).await;
    let v1 = a.fechamento("2026-12").await["totais"]["va_centavos"].as_i64().unwrap();

    let retificar = async |dia: &str| {
        a.ocorrencia(json!({ "pessoa_id": ana, "tipo_id": ATESTADO, "inicio": dia })).await;
        let d = a.deriva("2026-12").await;
        a.ok(
            "direcao",
            "POST",
            "/api/v1/fechamentos/2026-12/retificar",
            Some(json!({ "motivo": "atestado tardio", "assinatura": d["assinatura"] })),
        )
        .await
    };
    retificar("2026-11-10").await;
    let c = a.ok("direcao", "GET", "/api/v1/compensacoes?estado=aberta", None).await[0].clone();
    assert_eq!(
        (c["anterior_centavos"].clone(), c["previsto_centavos"].clone(), c["valor_centavos"].clone()),
        (json!(v1), json!(v1 - 2000), json!(-2000)),
        "sem crédito no livro, não cobra o valor inteiro"
    );
    // Segunda retificação com a primeira ainda aberta: uma pendência só, com o total.
    retificar("2026-11-11").await;
    let abertas = a.ok("direcao", "GET", "/api/v1/compensacoes?estado=aberta", None).await;
    assert_eq!(abertas.as_array().unwrap().len(), 1, "{abertas}");
    assert_eq!(
        (abertas[0]["anterior_centavos"].clone(), abertas[0]["valor_centavos"].clone()),
        (json!(v1), json!(-4000))
    );
    assert_eq!(a.contar("SELECT count(*) FROM pendencia_compensacao WHERE estado = 'substituida'"), 1);
}

#[tokio::test]
async fn retificar_mantem_o_aprovado_no_que_nao_da_para_contar() {
    const SEM_ESCALA_ANA: &str = "UPDATE vinculo_escala SET inicio = '2027-06-01' WHERE vinculo_id IN
        (SELECT v.id FROM vinculo v JOIN pessoa p ON p.id = v.pessoa_id WHERE p.nome = 'Ana Mantida Exemplo')";
    const SEM_ESCALA_DINO: &str = "UPDATE vinculo_escala SET inicio = '2027-06-01' WHERE vinculo_id IN
        (SELECT v.id FROM vinculo v JOIN pessoa p ON p.id = v.pessoa_id WHERE p.nome = 'Dino Manual Exemplo')";
    const COM_ESCALA_DINO: &str = "UPDATE vinculo_escala SET inicio = '2026-01-05' WHERE vinculo_id IN
        (SELECT v.id FROM vinculo v JOIN pessoa p ON p.id = v.pessoa_id WHERE p.nome = 'Dino Manual Exemplo')";
    let a = ambiente();
    a.parametro("va_dia", 2000, "2026-11-01").await;
    a.com_va("Ana Mantida Exemplo").await;
    a.com_va("Dino Manual Exemplo").await;
    a.sql(SEM_ESCALA_DINO).unwrap();
    let r = a.calcular("2026-12").await;
    let dino = linha(&r["apuracao"], "Dino Manual Exemplo")["va"].clone();
    a.ok(
        "direcao",
        "POST",
        &format!("/api/v1/apuracoes/itens/{}/ajuste", dino["id"].as_str().unwrap()),
        Some(json!({ "valor_centavos": 30000, "motivo": "valor de exemplo", "versao": dino["versao"] })),
    )
    .await;
    a.ok("direcao", "POST", "/api/v1/fechamentos/2026-12/aprovar", None).await;
    a.ok("direcao", "POST", "/api/v1/fechamentos/2026-12/enviado", Some(json!({ "data": hoje() }))).await;
    let total = a.fechamento("2026-12").await["totais"]["va_centavos"].as_i64().unwrap();

    // Ana fica sem escala; Dino passa a ter (o calculado não se soma ao valor digitado).
    a.sql(SEM_ESCALA_ANA).unwrap();
    a.sql(COM_ESCALA_DINO).unwrap();
    let d = a.deriva("2026-12").await;
    assert_eq!(d["itens"].as_array().unwrap().len(), 1, "{d}");
    let i = &d["itens"][0];
    assert_eq!(
        (i["nome"].clone(), i["situacao"].clone(), i["diferenca_centavos"].clone()),
        (json!("Ana Mantida Exemplo"), json!("pendente"), json!(0))
    );
    assert_eq!(i["antes_centavos"], i["depois_centavos"]);
    let f = a
        .ok(
            "direcao",
            "POST",
            "/api/v1/fechamentos/2026-12/retificar",
            Some(json!({ "motivo": "escala removida", "assinatura": d["assinatura"] })),
        )
        .await;
    assert_eq!(
        (f["versao"].clone(), f["totais"]["va_centavos"].clone(), f["compensacoes_abertas"].clone()),
        (json!(2), json!(total), json!(0)),
        "{f}"
    );
    assert!(
        f["pendencias"].as_array().unwrap().iter().any(|p| {
            p["nome"] == "Ana Mantida Exemplo" && p["texto"].as_str().unwrap().contains("mantido o valor")
        }),
        "{f}"
    );
    assert_eq!(f["deriva"], Value::Null, "marcado: não volta a aparecer");
}

#[tokio::test]
async fn manual_que_passa_a_ser_calculado_mantem_o_valor_e_bloqueia_ate_o_ciente() {
    const SEM_ESCALA: &str = "UPDATE vinculo_escala SET inicio = '2027-06-01'";
    const COM_ESCALA: &str = "UPDATE vinculo_escala SET inicio = '2026-01-05'";
    let a = ambiente();
    a.parametro("va_dia", 2000, "2026-11-01").await;
    a.ok(
        "direcao",
        "POST",
        "/api/v1/feriados",
        Some(json!({ "data": "2026-12-25", "nome": "Natal", "abrangencia": "nacional" })),
    )
    .await;
    a.com_va("Ana Manual Exemplo").await;
    a.com_va("Bia Manual Exemplo").await;
    a.sql(SEM_ESCALA).unwrap();
    let r = a.calcular("2026-12").await;
    for nome in ["Ana Manual Exemplo", "Bia Manual Exemplo"] {
        let i = linha(&r["apuracao"], nome)["va"].clone();
        a.ok(
            "direcao",
            "POST",
            &format!("/api/v1/apuracoes/itens/{}/ajuste", i["id"].as_str().unwrap()),
            Some(json!({ "valor_centavos": 30000, "motivo": "valor de exemplo", "versao": i["versao"] })),
        )
        .await;
    }
    a.sql(COM_ESCALA).unwrap();
    let r = a.calcular("2026-12").await;
    let i = &linha(&r["apuracao"], "Ana Manual Exemplo")["va"];
    assert_eq!(
        (
            i["valor_calculado"].clone(),
            i["ajuste"]["valor_centavos"].clone(),
            i["valor_final"].clone(),
            i["manual_convertido"].clone(),
            i["base_mudou"].clone()
        ),
        (json!(44000), json!(-14000), json!(30000), json!(true), json!(true)),
        "{i}"
    );
    assert_eq!(i["ajuste"]["motivo"], "valor de exemplo; convertido de manual");
    // Recalcular de novo não soma nada.
    let r = a.calcular("2026-12").await;
    assert_eq!(linha(&r["apuracao"], "Ana Manual Exemplo")["va"]["valor_final"], 30000);
    // Perde a escala de novo: o final segue o mesmo (o ajuste não vira o valor inteiro).
    a.sql(SEM_ESCALA).unwrap();
    let r = a.calcular("2026-12").await;
    let i = &linha(&r["apuracao"], "Ana Manual Exemplo")["va"];
    assert_eq!((i["valor_calculado"].clone(), i["valor_final"].clone()), (Value::Null, json!(30000)), "{i}");
    a.sql(COM_ESCALA).unwrap();
    let r = a.calcular("2026-12").await;
    assert_eq!(linha(&r["apuracao"], "Ana Manual Exemplo")["va"]["valor_final"], 30000);

    let f = a.fechamento("2026-12").await;
    let bloqueios = f["bloqueios"].as_array().unwrap();
    assert_eq!(bloqueios.len(), 2, "{f}");
    let (s, v) = a.acao("/api/v1/fechamentos/2026-12/aprovar", None).await;
    assert_eq!((s, v["erro"].clone()), (StatusCode::UNPROCESSABLE_ENTITY, json!("aprovacao_bloqueada")));
    // Ana: "ciente". Bia: tira o ajuste e fica com o calculado.
    let chave = bloqueios.iter().find(|b| b["nome"] == "Ana Manual Exemplo").unwrap()["chave"].clone();
    let f = a
        .ok(
            "direcao",
            "POST",
            "/api/v1/fechamentos/2026-12/ciente",
            Some(json!({ "chave": chave, "ciente": true })),
        )
        .await;
    assert_eq!(f["bloqueios"].as_array().unwrap().len(), 1, "{f}");
    let ap = a.ok("direcao", "GET", "/api/v1/apuracoes/2026-12", None).await;
    let bia = &linha(&ap, "Bia Manual Exemplo")["va"];
    a.ok(
        "direcao",
        "POST",
        &format!("/api/v1/apuracoes/itens/{}/ajuste", bia["id"].as_str().unwrap()),
        Some(json!({ "valor_centavos": null, "motivo": "fica o calculado (exemplo)", "versao": bia["versao"] })),
    )
    .await;
    let f = a.fechamento("2026-12").await;
    assert_eq!(f["bloqueios"], json!([]), "{f}");
    let f = a.ok("direcao", "POST", "/api/v1/fechamentos/2026-12/aprovar", None).await;
    assert_eq!(f["totais"]["va_centavos"], json!(30000 + 44000));
    assert_eq!(f["bloqueios"], json!([]));
}
