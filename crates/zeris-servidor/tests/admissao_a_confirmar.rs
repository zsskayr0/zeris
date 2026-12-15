//! D47: vínculo sem admissão e desligado sem data, pela API e pelo importador. Só dados sintéticos.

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
use zeris_servidor::importacao_pessoas::{Situacao, importar};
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

    async fn calcular(&self, competencia: &str) -> Value {
        self.ok("direcao", "POST", &format!("/api/v1/apuracoes/{competencia}/calcular"), None).await
    }
}

impl Ambiente {
    /// CLT 5x2 com VA desde novembro; sem `inicio`, a admissão fica a confirmar.
    async fn clt(&self, nome: &str, inicio: Option<&str>) -> (String, String) {
        let c = self
            .ok(
                "administrativo",
                "POST",
                "/api/v1/pessoas",
                Some(json!({ "nome": nome, "tipo": "clt", "inicio": inicio, "cargo_id": self.cargo,
                             "tipo_escala": "expediente_5x2" })),
            )
            .await;
        let (p, v): (String, String) =
            (c["id"].as_str().unwrap().into(), c["vinculo_id"].as_str().unwrap().into());
        let perfil = self.perfil(&p).await;
        self.ok(
            "direcao",
            "POST",
            &format!("/api/v1/vinculos/{v}/elegibilidade"),
            Some(json!({ "valor": { "va": true, "vt": false, "adiantamento": false },
                         "a_partir_de": inicio.map_or("2026-11-01", |_| "2026-11-01"), "tipo": "mudanca",
                         "versao": perfil["vinculos"][0]["versoes"]["elegibilidade"] })),
        )
        .await;
        (p, v)
    }

    async fn perfil(&self, pessoa: &str) -> Value {
        self.ok("direcao", "GET", &format!("/api/v1/pessoas/{pessoa}"), None).await
    }

    async fn fechamento(&self) -> Value {
        self.ok("direcao", "GET", "/api/v1/fechamentos/2026-12", None).await
    }

    async fn nomes_apurados(&self) -> Vec<String> {
        let r = self.calcular("2026-12").await;
        r["apuracao"]["linhas"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l["nome"].as_str().unwrap().to_string())
            .collect()
    }

    async fn nomes_na_folha(&self) -> (Vec<String>, String) {
        let f = self.ok("direcao", "GET", "/api/v1/folha/2026-12", None).await;
        let nomes =
            f["linhas"].as_array().unwrap().iter().map(|l| l["nome"].as_str().unwrap().to_string()).collect();
        (nomes, f["avisos"].to_string())
    }
}

fn tipos_de_pendencia(perfil: &Value) -> Vec<String> {
    perfil["pendencias"].as_array().unwrap().iter().map(|p| p["tipo"].as_str().unwrap().to_string()).collect()
}

#[tokio::test]
async fn ativo_sem_admissao_fica_fora_dos_calculos_ate_a_data_ser_informada() {
    let a = ambiente();
    a.parametro("va_dia", 2000, "2026-11-01").await;
    a.clt("Ana Datada Exemplo", Some("2026-01-05")).await;
    let (bia, v) = a.clt("Bia Semdata Exemplo", None).await;

    let p = a.perfil(&bia).await;
    let vinculo = &p["vinculos"][0];
    assert_eq!(
        (vinculo["inicio"].clone(), vinculo["situacao"].clone()),
        (Value::Null, json!("ativo")),
        "{p}"
    );
    assert_eq!(vinculo["cargo"][0]["inicio"], Value::Null);
    assert_eq!(vinculo["escala"][0]["inicio"], Value::Null);
    assert!(!p.to_string().contains("0001-01-01"), "a marca interna não sai da API: {p}");
    assert_eq!(tipos_de_pendencia(&p), ["admissao_a_confirmar"]);
    let lista = a.ok("direcao", "GET", "/api/v1/pessoas", None).await;
    assert!(lista.to_string().contains("\"a_confirmar\":[\"admissao\"]"), "{lista}");

    assert_eq!(a.nomes_apurados().await, ["Ana Datada Exemplo"]);
    let f = a.fechamento().await;
    assert_eq!(f["admissao_a_confirmar"][0]["nome"], "Bia Semdata Exemplo", "{f}");
    assert_eq!(f["bloqueios"], json!([]), "não bloqueia os outros");
    let (nomes, avisos) = a.nomes_na_folha().await;
    assert_eq!(nomes, ["ANA DATADA EXEMPLO"]);
    assert!(avisos.contains("admissão a confirmar"), "{avisos}");

    // A rota de correção faz o primeiro preenchimento; as vigências acompanham.
    a.ok(
        "direcao",
        "POST",
        &format!("/api/v1/vinculos/{v}/admissao"),
        Some(json!({ "inicio": "2025-03-10", "versao": vinculo["versao"] })),
    )
    .await;
    let p = a.perfil(&bia).await;
    assert_eq!(p["vinculos"][0]["inicio"], "2025-03-10");
    assert_eq!(p["vinculos"][0]["cargo"][0]["inicio"], "2025-03-10");
    assert_eq!(tipos_de_pendencia(&p), Vec::<String>::new());
    assert_eq!(a.nomes_apurados().await, ["Ana Datada Exemplo", "Bia Semdata Exemplo"]);
    assert_eq!(a.fechamento().await["admissao_a_confirmar"], json!([]));
}

#[tokio::test]
async fn desligado_sem_data_nenhuma_e_confirmacao_depois() {
    let a = ambiente();
    a.parametro("va_dia", 2000, "2026-11-01").await;
    let (caio, v) = a.clt("Caio Desligado Exemplo", None).await;
    a.ok("direcao", "POST", &format!("/api/v1/vinculos/{v}/desligar"), Some(json!({ "desconhecida": true })))
        .await;
    let p = a.perfil(&caio).await;
    let vinculo = &p["vinculos"][0];
    assert_eq!(
        (vinculo["situacao"].clone(), vinculo["encerramento"].clone(), vinculo["ultima_informacao"].clone()),
        (json!("desligado"), Value::Null, Value::Null),
        "{p}"
    );
    assert_eq!(tipos_de_pendencia(&p), ["admissao_a_confirmar", "desligamento_a_confirmar"]);
    assert_eq!(a.nomes_apurados().await, Vec::<String>::new());
    assert_eq!(a.nomes_na_folha().await.0, Vec::<String>::new());
    assert_eq!(a.fechamento().await["admissao_a_confirmar"], json!([]), "desligado não afeta nada");

    a.ok(
        "direcao",
        "POST",
        &format!("/api/v1/vinculos/{v}/desligar"),
        Some(json!({ "data": "2026-11-30", "motivo": "Fim do contrato de exemplo" })),
    )
    .await;
    let p = a.perfil(&caio).await;
    assert_eq!(p["vinculos"][0]["encerramento"], "2026-11-30");
    assert_eq!(p["vinculos"][0]["cargo"][0]["fim"], "2026-12-01");
    assert_eq!(tipos_de_pendencia(&p), ["admissao_a_confirmar"]);
}

#[test]
fn importador_aceita_sem_admissao_e_desligado_sem_data() {
    let a = ambiente();
    let cab =
        "nome;regime;admissao;situacao;desligamento;motivo_desligamento;cargo;escala;especialidade;recebe_va";
    let csv = format!(
        "{cab}\n\
         Duda Ativa Fictícia;clt;;;;;Cargo Exemplo;5x2;;sim\n\
         Edu Antigo Fictício;informal;;desligado;;;Cargo Exemplo;;;\n\
         Fabi Antiga Fictícia;contrato;;desligado;31/12/2020;Fim de exemplo;;;Nutrição;\n\
         Gil Misto Fictício;clt;01/02/2020;desligado;;;Cargo Exemplo;5x2;;\n"
    );
    let rodar =
        |texto: &str| a.estado.banco.com_conexao_escrita(|c| importar(c, texto, "direcao", false)).unwrap();
    let r = rodar(&csv);
    assert!(r.aplicado, "{r:?}");
    let errada = rodar(&format!("{cab}\nHugo Errado Fictício;clt;;ativo;31/12/2020;x;Cargo Exemplo;5x2;;\n"));
    assert!(matches!(errada.linhas[0].situacao, Situacao::Erro(_)), "{errada:?}");
    assert_eq!(a.contar("SELECT count(*) FROM vinculo"), 4);
    assert_eq!(a.contar("SELECT count(*) FROM vinculo WHERE inicio IS NULL"), 3);
    assert_eq!(
        a.contar(
            "SELECT count(*) FROM vinculo WHERE encerramento_desconhecido = 1 AND ultima_informacao IS NULL"
        ),
        2
    );
    assert_eq!(a.contar("SELECT count(*) FROM vinculo WHERE encerramento = '2020-12-31'"), 1);

    let antes = a.contar("SELECT count(*) FROM auditoria");
    let r = rodar(&csv);
    assert_eq!(r.linhas.iter().filter(|l| l.situacao == Situacao::JaExiste).count(), 4, "{r:?}");
    assert_eq!(a.contar("SELECT count(*) FROM auditoria"), antes);

    // Depois, com as datas: completa as duas.
    let r = rodar(&format!("{cab}\nDuda Ativa Fictícia;clt;02/02/2026;;;;Cargo Exemplo;5x2;;sim\n"));
    assert_eq!(r.linhas[0].situacao, Situacao::Completada, "{r:?}");
    let r = rodar(&format!(
        "{cab}\nEdu Antigo Fictício;informal;;desligado;15/05/2019;Fim de exemplo;Cargo Exemplo;;;\n"
    ));
    assert_eq!(r.linhas[0].situacao, Situacao::Completada, "{r:?}");
    assert_eq!(a.contar("SELECT count(*) FROM vinculo WHERE inicio = '2026-02-02'"), 1);
    assert_eq!(a.contar("SELECT count(*) FROM vinculo WHERE encerramento = '2019-05-15'"), 1);
    assert_eq!(a.contar("SELECT count(*) FROM vinculo"), 4);

    // Quem saiu e voltou, sem data nenhuma: dois vínculos, e repetir não duplica.
    let volta = format!(
        "{cab}\n\
         Iara Voltou Fictícia;clt;;;;;Cargo Exemplo;5x2;;\n\
         Iara Voltou Fictícia;clt;;desligado;;;Cargo Exemplo;5x2;;\n"
    );
    let r = rodar(&volta);
    assert!(r.aplicado, "{r:?}");
    assert_eq!(a.contar("SELECT count(*) FROM vinculo"), 6);
    let r = rodar(&volta);
    assert_eq!(r.linhas.iter().filter(|l| l.situacao == Situacao::JaExiste).count(), 2, "{r:?}");
    assert_eq!(a.contar("SELECT count(*) FROM vinculo"), 6);
}

#[tokio::test]
async fn clt_sem_cargo_ou_escala_entra_com_pendencia_e_fica_fora_sem_escala() {
    let a = ambiente();
    a.parametro("va_dia", 2000, "2026-11-01").await;
    let c = a
        .ok(
            "administrativo",
            "POST",
            "/api/v1/pessoas",
            Some(json!({ "nome": "Joana Semescala Exemplo", "tipo": "clt", "inicio": "2026-01-05" })),
        )
        .await;
    let (p, v) = (c["id"].as_str().unwrap().to_string(), c["vinculo_id"].as_str().unwrap().to_string());
    let perfil = a.perfil(&p).await;
    assert_eq!(tipos_de_pendencia(&perfil), ["cargo_a_definir", "escala_a_definir"], "{perfil}");
    let lista = a.ok("direcao", "GET", "/api/v1/pessoas", None).await;
    assert!(lista.to_string().contains("\"a_confirmar\":[\"cargo\",\"escala\"]"), "{lista}");
    assert_eq!(a.nomes_apurados().await, Vec::<String>::new());
    let f = a.fechamento().await;
    assert_eq!(f["escala_a_definir"][0]["nome"], "Joana Semescala Exemplo", "{f}");
    assert_eq!(f["bloqueios"], json!([]));
    let (nomes, avisos) = a.nomes_na_folha().await;
    assert_eq!(nomes, Vec::<String>::new());
    assert!(avisos.contains("escala a definir"), "{avisos}");

    // Definida depois da admissão, sem obrigar a voltar até ela.
    let versoes = perfil["vinculos"][0]["versoes"].clone();
    a.ok(
        "direcao",
        "POST",
        &format!("/api/v1/vinculos/{v}/escala"),
        Some(json!({ "valor": { "tipo": "expediente_5x2" }, "a_partir_de": "2026-11-01",
                     "tipo": "mudanca", "versao": versoes["escala"] })),
    )
    .await;
    let perfil = a.perfil(&p).await;
    assert_eq!(tipos_de_pendencia(&perfil), ["cargo_a_definir"], "{perfil}");
    assert_eq!(a.nomes_na_folha().await.0, ["JOANA SEMESCALA EXEMPLO"]);
    assert_eq!(a.fechamento().await["escala_a_definir"], json!([]));
}

#[test]
fn importador_aceita_sem_cargo_e_escala_e_cargo_desativado_so_no_desligado() {
    let a = ambiente();
    a.estado
        .banco
        .escrever_sync(|tx| {
            let d = contas::usuario_por_login(tx, "direcao")?;
            let cargo = serde_json::from_value(json!({ "nome": "Cargo Antigo" })).unwrap();
            cadastros::criar_cargo(tx, &d, &cargo)?;
            tx.execute("UPDATE cargo SET ativo = 0 WHERE nome = 'Cargo Antigo'", [])?;
            Ok(())
        })
        .unwrap();
    let cab = "nome;regime;admissao;situacao;desligamento;motivo_desligamento;cargo;escala";
    let rodar =
        |texto: &str| a.estado.banco.com_conexao_escrita(|c| importar(c, texto, "direcao", false)).unwrap();
    let csv = format!(
        "{cab}\n\
         Kaio Semtudo Fictício;clt;05/01/2026;;;;;\n\
         Lia Plantao Fictícia;clt;05/01/2026;;;;Cargo Exemplo;12x36\n\
         Meg Antiga Fictícia;clt;;desligado;;;Cargo Antigo;\n\
         Nei Antigo Fictício;clt;02/01/2020;desligado;30/06/2020;Fim de exemplo;Cargo Antigo;12x36\n"
    );
    let r = rodar(&csv);
    assert!(r.aplicado, "{r:?}");
    assert_eq!(a.contar("SELECT count(*) FROM vinculo"), 4);
    assert_eq!(a.contar("SELECT count(*) FROM vinculo_escala"), 0);
    assert_eq!(a.contar("SELECT count(*) FROM vinculo_cargo"), 3);
    let antes = a.contar("SELECT count(*) FROM auditoria");
    let r = rodar(&csv);
    assert_eq!(r.linhas.iter().filter(|l| l.situacao == Situacao::JaExiste).count(), 4, "{r:?}");
    assert_eq!(a.contar("SELECT count(*) FROM auditoria"), antes);

    let r = rodar(&format!("{cab}\nOto Ativo Fictício;clt;05/01/2026;;;;Cargo Antigo;5x2\n"));
    let Situacao::Erro(e) = &r.linhas[0].situacao else { panic!("{r:?}") };
    assert!(e.contains("desativado"), "{e}");
}

#[tokio::test]
async fn periodo_no_vinculo_sem_admissao_preenche_o_historico_sem_vazar_a_marca() {
    let a = ambiente();
    let (bia, v) = a.clt("Bia Histórico Exemplo", None).await;
    let outro = a.ok("direcao", "POST", "/api/v1/cargos", Some(json!({ "nome": "Cargo Histórico" }))).await;
    let outro = outro["id"].as_str().unwrap().to_string();

    let perfil = a
        .ok(
            "administrativo",
            "POST",
            &format!("/api/v1/vinculos/{v}/cargo/periodo"),
            Some(json!({ "valor": outro, "inicio": "2024-01-15", "fim": "2025-05-31" })),
        )
        .await;
    let cargo = perfil["vinculos"][0]["cargo"].as_array().unwrap();
    assert_eq!(cargo.len(), 3, "{perfil}");
    // O começo "desde sempre" continua sem data; o período aparece com as datas dadas.
    assert_eq!(cargo[0]["inicio"], Value::Null);
    assert_eq!(cargo[1]["inicio"], "2024-01-15");
    assert_eq!(cargo[2]["inicio"], "2025-06-01");
    assert!(!perfil.to_string().contains("0001-01-01"), "a marca interna não sai da API: {perfil}");
    assert!(!a.perfil(&bia).await.to_string().contains("0001-01-01"));
}
