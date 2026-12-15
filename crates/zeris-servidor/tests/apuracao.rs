//! Apuração de VA, VT e adiantamento (F3, fatia 2), pela API: cálculo do rascunho, "Como
//! chegou", ajuste com motivo, recálculo que preserva o ajuste, pendências, exportação e
//! previsto × creditado. Só dados sintéticos.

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

#[tokio::test]
async fn competencia_5x2_com_como_chegou_ajuste_e_recalculo() {
    let a = ambiente();
    a.parametro("va_dia", 2000, "2026-11-01").await;
    a.parametro("vt_dia", 1020, "2026-11-01").await;
    a.parametro("adiantamento_percentual", 4000, "2026-11-01").await;
    let cargo = a.cargo.clone();
    a.ok(
        "direcao",
        "POST",
        &format!("/api/v1/cargos/{cargo}/salario"),
        Some(json!({ "valor": 151800, "a_partir_de": "2026-01-01", "tipo": "mudanca" })),
    )
    .await;
    a.ok(
        "direcao",
        "POST",
        "/api/v1/feriados",
        Some(json!({ "data": "2026-12-25", "nome": "Natal", "abrangencia": "nacional" })),
    )
    .await;

    // Ana, 5x2, recebe VA, VT e adiantamento.
    let (ana, v_ana) = a.pessoa("Ana Apuração Exemplo").await;
    a.beneficios(&ana, &v_ana, true, true, true, "2026-11-01").await;
    // Novembro (M−1): falta na terça 3; atestado segunda 9 e terça 10 (2 dias); atestado no
    // sábado 7 (fora da base: não desconta); um extra no dia 14.
    a.ocorrencia(json!({ "pessoa_id": ana, "tipo_id": FALTA, "inicio": "2026-11-03" })).await;
    a.ocorrencia(
        json!({ "pessoa_id": ana, "tipo_id": ATESTADO, "inicio": "2026-11-09", "fim": "2026-11-10" }),
    )
    .await;
    a.ocorrencia(json!({ "pessoa_id": ana, "tipo_id": ATESTADO, "inicio": "2026-11-07" })).await;
    a.ocorrencia(
        json!({ "pessoa_id": ana, "tipo_id": EXTRA, "inicio": "2026-11-14", "extra": { "modalidade": "interno_por_fora", "valor_centavos": 15000, "motivo": "valor de exemplo" } }),
    )
    .await;
    // Dezembro (M): uma marmita, R$ 100,00 já depositados no Flash e R$ 20,40 no GVBus.
    a.lancar(&v_ana, "desconto_marmita", "holerite", 2000).await;
    a.lancar(&v_ana, "valor_depositado", "flash", 10000).await;
    a.lancar(&v_ana, "valor_depositado", "gvbus", 2040).await;

    // Bruno é admitido no meio do mês: pendência, sem cálculo.
    let c = a
        .ok(
            "administrativo",
            "POST",
            "/api/v1/pessoas",
            Some(json!({ "nome": "Bruno Apuração Exemplo", "tipo": "informal", "inicio": "2026-12-10",
                         "cargo_id": a.cargo, "tipo_escala": "expediente_5x2" })),
        )
        .await;
    let (bruno, v_bruno) =
        (c["id"].as_str().unwrap().to_string(), c["vinculo_id"].as_str().unwrap().to_string());
    a.beneficios(&bruno, &v_bruno, true, false, false, "2026-12-10").await;

    // Papéis.
    let (s, _) = a.pedir("administrativo", "POST", "/api/v1/apuracoes/2026-12/calcular", None).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "calcular: só a Direção");
    let (s, _) = a.pedir("consulta", "GET", "/api/v1/apuracoes/2026-12", None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = a.pedir("direcao", "POST", "/api/v1/apuracoes/2026-13/calcular", None).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    let r = a.calcular("2026-12").await;
    assert_eq!((r["novos"].clone(), r["atualizados"].clone()), (json!(4), json!(0)), "{r}");
    let ap = &r["apuracao"];
    let l = linha(ap, "Ana Apuração Exemplo");
    // VA = 20 × 22 + 20 × (1 − 1 − 2) − 20 − 100 = R$ 280,00 (caso de ouro do domínio).
    let va = &l["va"];
    assert_eq!(
        (va["valor_calculado"].clone(), va["valor_final"].clone()),
        (json!(28000), json!(28000)),
        "{va}"
    );
    let m = &va["memoria"];
    assert_eq!(m["regra"], "va_v2");
    assert_eq!(m["referencia"], "2026-12-01");
    assert_eq!((m["base"]["regra"].clone(), m["base"]["dias"].clone()), (json!("dias_uteis_5x2"), json!(22)));
    assert_eq!(m["base"]["feriados"][0]["nome"], "Natal");
    assert_eq!(m["base_anterior"]["competencia"], "2026-11");
    let efeitos: Vec<(String, String, i64)> = m["ocorrencias"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| {
            (
                o["efeito_tipo"].as_str().unwrap().into(),
                o["efeito"].as_str().unwrap().into(),
                o["dias"].as_i64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        efeitos,
        [
            ("falta".into(), "desconta".into(), 1),
            ("atestado".into(), "ignorada".into(), 0),
            ("atestado".into(), "desconta".into(), 2),
            ("extra".into(), "soma".into(), 1)
        ]
    );
    assert!(m["ocorrencias"].as_array().unwrap().iter().all(|o| o["mes"] == "2026-11"));
    let chaves: Vec<&str> =
        m["parametros"].as_array().unwrap().iter().map(|p| p["chave"].as_str().unwrap()).collect();
    assert_eq!(chaves, ["va_dia", "marmita_valor"]);
    assert!(m["parametros"][0]["parametro_id"].is_string());
    assert_eq!(m["parametros"][0]["desde"], "2026-11-01");
    let papeis: Vec<&str> =
        m["lancamentos"].as_array().unwrap().iter().map(|x| x["papel"].as_str().unwrap()).collect();
    assert_eq!(papeis, ["marmita", "creditado"], "o depósito do GVBus fica no VT");
    assert_eq!(m["linhas"].as_array().unwrap().len(), 4);
    // VT = 10,20 × 22 + 10,20 × (−2) − 20,40 = R$ 183,60, 18 dias.
    let vt = &l["vt"];
    assert_eq!(vt["valor_final"], 18360);
    assert_eq!(vt["memoria"]["resultado"]["dias"], 18);
    // Adiantamento = 40% de R$ 1.518,00.
    assert_eq!(l["adiantamento"]["valor_final"], 60720);
    assert_eq!(l["adiantamento"]["memoria"]["salario"]["origem"], "cargo");
    // Bruno: pendência, sem valor.
    let b = &linha(ap, "Bruno Apuração Exemplo")["va"];
    assert_eq!(b["valor_calculado"], Value::Null);
    assert!(b["pendencias"][0].as_str().unwrap().starts_with("admissão no mês"), "{b}");
    assert_eq!(ap["totais"]["pendentes"], 1);
    assert_eq!(ap["totais"]["va_centavos"], 28000);

    // Ajuste: motivo obrigatório, versão conferida.
    let id = va["id"].as_str().unwrap().to_string();
    let versao = va["versao"].as_i64().unwrap();
    let caminho = format!("/api/v1/apuracoes/itens/{id}/ajuste");
    let (s, v) =
        a.pedir("direcao", "POST", &caminho, Some(json!({ "valor_centavos": 500, "versao": versao }))).await;
    assert_eq!((s, v["erro"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("motivo_obrigatorio")));
    let (s, v) = a
        .pedir(
            "direcao",
            "POST",
            &caminho,
            Some(json!({ "valor_centavos": 500, "motivo": "x", "versao": versao + 9 })),
        )
        .await;
    assert_eq!((s, v["erro"].as_str()), (StatusCode::CONFLICT, Some("item_alterado")));
    let (s, _) = a
        .pedir(
            "administrativo",
            "POST",
            &caminho,
            Some(json!({ "valor_centavos": 500, "motivo": "x", "versao": versao })),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let i = a
        .ok(
            "direcao",
            "POST",
            &caminho,
            Some(json!({ "valor_centavos": 500, "motivo": "Combinado com a pessoa", "versao": versao })),
        )
        .await;
    assert_eq!(
        (i["valor_final"].clone(), i["ajuste"]["motivo"].clone()),
        (json!(28500), json!("Combinado com a pessoa"))
    );
    // Valor manual no item pendente.
    let bid = b["id"].as_str().unwrap();
    let i = a
        .ok(
            "direcao",
            "POST",
            &format!("/api/v1/apuracoes/itens/{bid}/ajuste"),
            Some(json!({ "valor_centavos": 30000, "motivo": "Admissão: valor revisado", "versao": b["versao"] })),
        )
        .await;
    assert_eq!(i["valor_final"], 30000);

    // Recalcular sem mudança: o ajuste fica e a base não mudou.
    let r = a.calcular("2026-12").await;
    assert_eq!(
        (r["novos"].clone(), r["atualizados"].clone(), r["base_mudou"].clone()),
        (json!(0), json!(4), json!([]))
    );
    // Novo depósito: o calculado muda, o ajuste fica e o item avisa.
    a.lancar(&v_ana, "vale_antecipado", "pix", 3000).await;
    let r = a.calcular("2026-12").await;
    assert_eq!(r["base_mudou"], json!([id]));
    let va = &linha(&r["apuracao"], "Ana Apuração Exemplo")["va"];
    assert_eq!(
        (
            va["valor_calculado"].clone(),
            va["ajuste"]["valor_centavos"].clone(),
            va["valor_final"].clone(),
            va["base_mudou"].clone()
        ),
        (json!(25000), json!(500), json!(25500), json!(true))
    );
    assert_eq!(
        linha(&r["apuracao"], "Bruno Apuração Exemplo")["va"]["valor_final"],
        30000,
        "valor manual preservado"
    );

    // Leitura pelo Administrativo, com registro de acesso.
    let ap = a.ok("administrativo", "GET", "/api/v1/apuracoes/2026-12", None).await;
    assert_eq!(ap["linhas"].as_array().unwrap().len(), 2);
    assert!(a.contar("SELECT count(*) FROM acesso_sensivel WHERE alvo LIKE '%apuracao%'") >= 1);

    // Exportação.
    let (s, b) = a.bruto("administrativo", "GET", "/api/v1/apuracoes/2026-12/exportar", None, None).await;
    assert_eq!(s, StatusCode::OK);
    assert!(b.starts_with(b"PK"));
    let (s, b) =
        a.bruto("direcao", "GET", "/api/v1/apuracoes/2026-12/exportar?formato=csv", None, None).await;
    assert_eq!(s, StatusCode::OK);
    let csv = String::from_utf8(b).unwrap();
    assert!(
        csv.contains("Ana Apuração Exemplo") && csv.contains("255,00") && csv.contains("admissão no mês"),
        "{csv}"
    );

    // Previsto × creditado na ficha.
    a.lancar(&v_ana, "credito_va", "flash", 25000).await;
    let p =
        a.ok("direcao", "GET", &format!("/api/v1/pessoas/{ana}/previsto?de=2026-12&ate=2026-12"), None).await;
    let itens = p["competencias"][0]["itens"].as_array().unwrap();
    let va = itens.iter().find(|i| i["rubrica"] == "va").unwrap();
    assert_eq!(
        (va["previsto_centavos"].clone(), va["creditado_centavos"].clone(), va["diferenca_centavos"].clone()),
        (json!(25500), json!(25000), json!(-500))
    );
    let (s, _) = a.pedir("consulta", "GET", &format!("/api/v1/pessoas/{ana}/previsto"), None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // Deixou de receber VT: o item sai do rascunho.
    a.beneficios(&ana, &v_ana, true, false, true, "2026-12-01").await;
    let r = a.calcular("2026-12").await;
    assert_eq!(r["removidos"], json!([{ "vinculo_id": v_ana, "rubrica": "vt", "tinha_ajuste": false }]));
}

/// D37: a base do 12x36 são os dias programados da escala (âncora, paridade contínua).
#[tokio::test]
async fn base_12x36_pelos_dias_da_escala() {
    let a = ambiente();
    a.parametro("va_dia", 2000, "2026-11-01").await;
    let e = a
        .ok(
            "direcao",
            "POST",
            "/api/v1/equipes",
            Some(json!({ "codigo": "PLX", "turno": "D", "hora_inicio": "07:00", "hora_fim": "19:00",
                         "ancora": "2026-11-30" })),
        )
        .await;
    let equipe = e["id"].as_str().unwrap().to_string();
    let c = a
        .ok(
            "administrativo",
            "POST",
            "/api/v1/pessoas",
            Some(json!({ "nome": "Caio Plantão Exemplo", "tipo": "informal", "inicio": "2026-01-05",
                         "cargo_id": a.cargo, "tipo_escala": "plantao_12x36", "equipe_id": equipe })),
        )
        .await;
    let (caio, v) = (c["id"].as_str().unwrap().to_string(), c["vinculo_id"].as_str().unwrap().to_string());
    a.beneficios(&caio, &v, true, false, false, "2026-11-01").await;

    // Janeiro de 2027, depois de dezembro (31 dias): a paridade contínua dá os dias ímpares,
    // 16 plantões (a planilha, com o rótulo "Par" fixo, contaria 15).
    let r = a.calcular("2027-01").await;
    let va = &linha(&r["apuracao"], "Caio Plantão Exemplo")["va"];
    assert_eq!(va["pendencias"], json!([]), "{va}");
    let b = &va["memoria"]["base"];
    assert_eq!(
        (b["regra"].clone(), b["dias"].clone(), b["datas"][0].clone(), va["valor_calculado"].clone()),
        (json!("base_12x36_escala"), json!(16), json!("2027-01-01"), json!(32000))
    );
    assert_eq!((b["equipe"].clone(), b["ancora"].clone()), (json!("PLX"), json!("2026-11-30")));
    // Dezembro: 15 plantões (2, 4, ..., 30).
    let r = a.calcular("2026-12").await;
    assert_eq!(linha(&r["apuracao"], "Caio Plantão Exemplo")["va"]["memoria"]["base"]["dias"], 15);
}

#[tokio::test]
async fn parametro_aposentado_nao_aceita_valor() {
    let a = ambiente();
    let ps = a.ok("direcao", "GET", "/api/v1/parametros", None).await;
    let p =
        ps.as_array().unwrap().iter().find(|p| p["chave"] == "extra_interno_holerite_percentual").unwrap();
    assert_eq!(p["aposentado"], true);
    let (s, v) = a
        .pedir(
            "direcao",
            "PUT",
            "/api/v1/parametros/extra_interno_holerite_percentual",
            Some(json!({ "valor": 5000, "a_partir_de": "2027-01-01" })),
        )
        .await;
    assert_eq!((s, v["erro"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("parametro_aposentado")));
    assert!(
        !ps.as_array().unwrap().iter().find(|p| p["chave"] == "va_dia").unwrap()["aposentado"]
            .as_bool()
            .unwrap()
    );
}

#[tokio::test]
async fn troca_sem_retorno_ajusta_os_dois_e_com_retorno_nao_muda_nada() {
    let a = ambiente();
    a.parametro("va_dia", 2000, "2026-11-01").await;
    a.parametro("vt_dia", 1020, "2026-11-01").await;
    let mut ids = Vec::new();
    for nome in ["Ana Troca Exemplo", "Beto Troca Exemplo", "Cida Troca Exemplo"] {
        let (pessoa, vinculo) = a.pessoa(nome).await;
        a.beneficios(&pessoa, &vinculo, true, true, false, "2026-11-01").await;
        ids.push(pessoa);
    }
    let [ana, beto, cida] = [ids[0].clone(), ids[1].clone(), ids[2].clone()];
    let troca = async |de: &str, dia_x: &str, para: &str, dia_y: Option<&str>| {
        let corpo = json!({ "pessoa_a": de, "dia_x": dia_x, "pessoa_b": para, "dia_y": dia_y });
        a.ok("administrativo", "POST", "/api/v1/escala/trocas", Some(corpo)).await
    };
    // Sem retorno: Beto cobre Ana; depois Cida cobre Beto (a mesma pessoa cobre e é coberta).
    troca(&ana, "2026-11-04", &beto, None).await;
    troca(&beto, "2026-11-05", &cida, None).await;
    // Com retorno, no mesmo mês e em mês diferente: nada muda.
    let com_retorno = troca(&ana, "2026-11-10", &cida, Some("2026-11-11")).await;
    troca(&ana, "2026-11-20", &cida, Some("2026-12-03")).await;
    // Dia cedido e com falta: desconta uma vez só.
    troca(&ana, "2026-11-16", &beto, None).await;
    a.ocorrencia(json!({ "pessoa_id": ana, "tipo_id": FALTA, "inicio": "2026-11-16" })).await;

    let conferir = |r: &Value, saldos: [i64; 3]| {
        for (nome, saldo) in
            ["Ana Troca Exemplo", "Beto Troca Exemplo", "Cida Troca Exemplo"].iter().zip(saldos)
        {
            let l = linha(&r["apuracao"], nome);
            // Dezembro de 2026 tem 23 dias úteis sem feriado cadastrado: a base não vê as trocas.
            assert_eq!(l["va"]["memoria"]["base"]["dias"], 23, "{l}");
            assert_eq!(l["va"]["valor_calculado"], 2000 * (23 + saldo), "{nome}: {l}");
            assert_eq!(l["vt"]["valor_calculado"], 1020 * (23 + saldo), "{nome}: {l}");
        }
    };
    let r = a.calcular("2026-12").await;
    conferir(&r, [-2, 1, 1]);

    let va = &linha(&r["apuracao"], "Beto Troca Exemplo")["va"]["memoria"];
    let como: Vec<(&str, &str, &str)> = va["ocorrencias"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| (o["inicio"].as_str().unwrap(), o["tipo"].as_str().unwrap(), o["efeito"].as_str().unwrap()))
        .collect();
    assert_eq!(
        como,
        [
            ("2026-11-04", "Troca: cobriu Ana Troca Exemplo", "soma"),
            ("2026-11-05", "Troca: Cida Troca Exemplo cobriu", "desconta"),
            ("2026-11-16", "Troca: cobriu Ana Troca Exemplo", "soma"),
        ]
    );

    // Apagada a volta, a ida fica sem retorno.
    let volta = com_retorno["ids"][1].as_str().unwrap();
    a.ok("administrativo", "DELETE", &format!("/api/v1/ocorrencias/{volta}"), None).await;
    conferir(&a.calcular("2026-12").await, [-3, 1, 2]);
}

#[tokio::test]
async fn afastado_fica_fora_da_base_e_o_mes_inteiro_fora_da_apuracao() {
    const DOENCA: &str = "01a25104-d181-7001-8001-000000000001";
    let a = ambiente();
    a.parametro("va_dia", 2000, "2026-11-01").await;
    a.parametro("vt_dia", 1020, "2026-11-01").await;
    a.parametro("adiantamento_percentual", 4000, "2026-11-01").await;
    let (ana, v_ana) = a.pessoa("Ana Presente Exemplo").await;
    let (bia, v_bia) = a.pessoa("Bia Parcial Exemplo").await;
    let (cris, v_cris) = a.pessoa("Cris Afastada Exemplo").await;
    for (p, v) in [(&ana, &v_ana), (&bia, &v_bia), (&cris, &v_cris)] {
        a.beneficios(p, v, true, true, false, "2026-11-01").await;
    }
    // Bia se afasta a partir de 16/12 (sem volta): só os dias úteis de 1 a 15 entram na base.
    a.ocorrencia(json!({ "pessoa_id": bia, "tipo_id": DOENCA, "inicio": "2026-12-16" })).await;
    // Cris está afastada desde novembro, sem volta: fora do mês inteiro, como desligada.
    a.ocorrencia(json!({ "pessoa_id": cris, "tipo_id": DOENCA, "inicio": "2026-11-20" })).await;

    let r = a.calcular("2026-12").await;
    let ap = &r["apuracao"];
    let nomes: Vec<&str> =
        ap["linhas"].as_array().unwrap().iter().map(|l| l["nome"].as_str().unwrap()).collect();
    assert!(!nomes.contains(&"Cris Afastada Exemplo"), "{nomes:?}");
    assert_eq!(linha(ap, "Ana Presente Exemplo")["va"]["memoria"]["base"]["dias"], 23);
    let bia_va = &linha(ap, "Bia Parcial Exemplo")["va"];
    assert_eq!(bia_va["memoria"]["base"]["dias"], 11, "{bia_va}");
    assert_eq!(bia_va["valor_calculado"], 22000);
}
