//! Ficha completa (F1, fatia 1b, D29), pela API: matrícula, dado sensível com "revelar",
//! campos do vínculo com conflito por campo, situação "afastado", ocorrência vista por quem não
//! vê a classe, experiência com prorrogação, dependentes e documentos (envio em dois passos,
//! tipos aceitos, validade exigida, sensibilidade e acesso registrado).
//! Só dados sintéticos; CPF e PIS montados em tempo de execução.

use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use zeris_dominio::{Cpf, Papel, Pis};
use zeris_servidor::blobs::ArmazemBlobs;
use zeris_servidor::config::Config;
use zeris_servidor::db::Banco;
use zeris_servidor::http::{Estado, rotas};
use zeris_servidor::{auth, cadastros, contas, migracoes, municipios, relogio};

const ORIGEM: &str = "http://127.0.0.1:8480";
const CATEGORIA_ASO: &str = "01a25104-d189-7009-8009-000000000009";
const CATEGORIA_CERTIFICADO: &str = "01a25104-d18d-700d-800d-00000000000d";
const TIPO_FERIAS: &str = "01a25104-d180-7000-8000-000000000000";
const TIPO_DOENCA: &str = "01a25104-d181-7001-8001-000000000001";

struct Ambiente {
    _dir: tempfile::TempDir,
    estado: Estado,
    cargo: String,
}

struct Resposta {
    status: StatusCode,
    json: Value,
    bytes: Vec<u8>,
    tipo: Option<String>,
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
        let tipo = resp.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).map(str::to_string);
        let bytes = resp.into_body().collect().await.unwrap().to_bytes().to_vec();
        Resposta { status, json: serde_json::from_slice(&bytes).unwrap_or(Value::Null), bytes, tipo }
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

    async fn enviar(&self, login: &str, bytes: Vec<u8>) -> Resposta {
        self.bruto(login, "POST", "/api/v1/arquivos", Some(Body::from(bytes)), false).await
    }

    fn contar(&self, sql: &'static str) -> i64 {
        self.estado.banco.ler_sync(move |c| Ok(c.query_row(sql, [], |r| r.get(0))?)).unwrap()
    }
}

fn pdf(n: u32) -> Vec<u8> {
    format!("%PDF-1.4\n% arquivo sintetico {n}\n%%EOF\n").into_bytes()
}

#[tokio::test]
async fn matricula_do_vinculo_sugerida_unica_e_nunca_reaproveitada() {
    let a = ambiente();
    let sugestao =
        || async { a.ok("consulta", "GET", "/api/v1/matriculas/sugestao", None).await["matricula"].clone() };
    assert_eq!(sugestao().await, 1);
    let (p1, v1) = a.pessoa("Pessoa Um").await;
    let perfil = a.perfil("direcao", &p1).await;
    assert_eq!(perfil["matricula"], 1);
    assert_eq!(perfil["vinculos"][0]["matricula"], 1);
    assert_eq!(sugestao().await, 2);

    // Número escolhido no cadastro; repetir o número dá 409.
    let corpo = json!({ "nome": "Pessoa Dez", "tipo": "informal", "inicio": "2026-01-05", "matricula": 10, "cargo_id": a.cargo });
    a.ok("administrativo", "POST", "/api/v1/pessoas", Some(corpo.clone())).await;
    let mut repetida = corpo;
    repetida["nome"] = json!("Pessoa Outra");
    let (s, v) = a.pedir("administrativo", "POST", "/api/v1/pessoas", Some(repetida)).await;
    assert_eq!((s, v["erro"].as_str()), (StatusCode::CONFLICT, Some("matricula_em_uso")), "{v}");
    assert_eq!(sugestao().await, 11);

    // Externo: a matrícula é opcional e, sem ela, nenhum número é gasto.
    let ext = a
        .ok(
            "administrativo",
            "POST",
            "/api/v1/pessoas",
            Some(json!({ "nome": "Pessoa Externa", "tipo": "externo_extra", "telefone": "(00) 0000-0000", "pix_chave": "externa@exemplo.invalid" })),
        )
        .await;
    let pe = a.perfil("direcao", ext["id"].as_str().unwrap()).await;
    assert!(pe["matricula"].is_null() && pe["matriculas"] == json!([]), "{pe}");
    assert_eq!(sugestao().await, 11);

    // Readmissão: número novo; o antigo continua associado, com o período.
    let readm = json!({
        "tipo": "informal", "inicio": "2026-04-01", "cargo_id": a.cargo,
        "encerrar_anterior": { "vinculo_id": v1, "data": "2026-03-31", "motivo": "pedido de demissão" },
    });
    let r = a.ok("administrativo", "POST", &format!("/api/v1/pessoas/{p1}/readmitir"), Some(readm)).await;
    let v2 = r["vinculo_id"].as_str().unwrap().to_string();
    let perfil = a.perfil("consulta", &p1).await;
    assert_eq!(perfil["matricula"], 11);
    let ms: Vec<(i64, bool, Value)> = perfil["matriculas"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| (m["matricula"].as_i64().unwrap(), m["atual"].as_bool().unwrap(), m["encerramento"].clone()))
        .collect();
    assert_eq!(ms, [(11, true, Value::Null), (1, false, json!("2026-03-31"))]);

    // A busca acha a pessoa por qualquer matrícula, atual ou antiga, com ou sem `#`.
    for termo in ["%231", "1", "11", "%23%2011"] {
        let l = a.ok("consulta", "GET", &format!("/api/v1/pessoas?visao=todos&busca={termo}"), None).await;
        let achadas: Vec<(&str, i64)> = l
            .as_array()
            .unwrap()
            .iter()
            .map(|p| (p["nome"].as_str().unwrap(), p["matricula"].as_i64().unwrap()))
            .collect();
        assert_eq!(achadas, [("Pessoa Um", 11)], "busca {termo}");
    }

    // Correção: só Direção, com motivo e a versão do vínculo; o número antigo não volta.
    let versao =
        perfil["vinculos"].as_array().unwrap().iter().find(|v| v["id"] == json!(v1)).unwrap()["versao"]
            .clone();
    let corr = json!({ "matricula": 20, "motivo": "digitado errado", "versao": versao });
    let rota = format!("/api/v1/vinculos/{v1}/matricula");
    let (s, _) = a.pedir("administrativo", "PATCH", &rota, Some(corr.clone())).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let perfil = a.ok("direcao", "PATCH", &rota, Some(corr)).await;
    assert_eq!(perfil["matriculas"][1]["matricula"], 20);
    assert!(
        perfil["historico"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["acao"] == "correcao" && e["depois"] == "#20"),
        "a correção aparece no histórico"
    );
    let versao =
        perfil["vinculos"].as_array().unwrap().iter().find(|v| v["id"] == json!(v1)).unwrap()["versao"]
            .clone();
    for (numero, erro) in [(1, "matricula_ja_usada"), (10, "matricula_em_uso")] {
        let corpo = json!({ "matricula": numero, "motivo": "voltar", "versao": versao });
        let (s, v) = a.pedir("direcao", "PATCH", &rota, Some(corpo)).await;
        assert_eq!((s, v["erro"].as_str()), (StatusCode::CONFLICT, Some(erro)), "{v}");
    }
    let sem_motivo = json!({ "matricula": 30, "motivo": " ", "versao": versao });
    let (s, _) =
        a.pedir("direcao", "PATCH", &format!("/api/v1/vinculos/{v2}/matricula"), Some(sem_motivo)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn dado_sensivel_so_pelo_revelar_e_fora_da_lista() {
    let a = ambiente();
    let (p, _) = a.pessoa("Pessoa Sensível").await;
    let mut versao = a.perfil("direcao", &p).await["versao"].as_i64().unwrap();
    for (campo, valor) in
        [("cor_raca", json!("parda")), ("pcd", json!(true)), ("pcd_tipo", json!("Auditiva"))]
    {
        let v = a
            .ok(
                "administrativo",
                "PATCH",
                &format!("/api/v1/pessoas/{p}"),
                Some(json!({ "campo": campo, "valor": valor, "versao": versao })),
            )
            .await;
        versao = v["versao"].as_i64().unwrap();
    }
    // PIS válido, montado na hora; vem mascarado.
    let pis = Pis::de_base([1, 7, 0, 3, 3, 2, 5, 9, 0, 4]).unwrap();
    a.ok(
        "administrativo",
        "PATCH",
        &format!("/api/v1/pessoas/{p}"),
        Some(json!({ "campo": "pis", "valor": pis.digitos(), "versao": versao })),
    )
    .await;

    let dir = a.perfil("direcao", &p).await;
    assert_eq!(dir["sensivel"], json!({ "cor_raca": true, "deficiencia": true }));
    assert!(
        !dir.to_string().contains("parda") && !dir.to_string().contains("Auditiva"),
        "valor sensível no perfil"
    );
    assert_ne!(dir["documentos_trabalho"]["pis_mascarado"].as_str(), Some(pis.digitos()));

    let cons = a.perfil("consulta", &p).await;
    assert!(cons["sensivel"].is_null());
    assert!(cons["documentos_trabalho"]["pis_mascarado"].is_null());
    // O histórico também esconde o valor.
    assert!(!cons.to_string().contains("parda"));

    let (s, _) = a
        .pedir(
            "consulta",
            "POST",
            &format!("/api/v1/pessoas/{p}/revelar"),
            Some(json!({ "campo": "sensivel" })),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let antes = a.contar("SELECT count(*) FROM acesso_sensivel WHERE classe = 'sensivel'");
    let r = a
        .ok("direcao", "POST", &format!("/api/v1/pessoas/{p}/revelar"), Some(json!({ "campo": "sensivel" })))
        .await;
    assert_eq!(r["sensivel"]["cor_raca"], "parda");
    assert_eq!(r["sensivel"]["pcd"], true);
    assert_eq!(a.contar("SELECT count(*) FROM acesso_sensivel WHERE classe = 'sensivel'"), antes + 1);
    let r = a
        .ok("direcao", "POST", &format!("/api/v1/pessoas/{p}/revelar"), Some(json!({ "campo": "pis" })))
        .await;
    assert_eq!(r["pis"], pis.digitos());

    let lista = a.ok("direcao", "GET", "/api/v1/pessoas", None).await;
    let texto = lista.to_string();
    assert!(!texto.contains("cor_raca") && !texto.contains("parda") && !texto.contains("pcd"), "{texto}");
}

#[tokio::test]
async fn campo_do_vinculo_com_conflito_e_cadastros() {
    let a = ambiente();
    let (p, v) = a.pessoa("Pessoa Vínculo").await;
    let sind = a
        .ok(
            "direcao",
            "POST",
            "/api/v1/sindicatos",
            Some(json!({ "nome": "Sindicato Exemplo", "cnpj": "00.000.000/0001-91" })),
        )
        .await;
    assert_eq!(sind["cnpj"], "00000000000191");
    let versao = a.perfil("direcao", &p).await["vinculos"][0]["versao"].clone();

    let corpo = |campo: &str, valor: Value| json!({ "campo": campo, "valor": valor, "versao": versao });
    let perfil = a
        .ok(
            "administrativo",
            "PATCH",
            &format!("/api/v1/vinculos/{v}"),
            Some(corpo("codigo_contabilidade", json!("C-77"))),
        )
        .await;
    assert_eq!(perfil["vinculos"][0]["codigo_contabilidade"], "C-77");
    // Outro campo com a versão velha: grava (o conflito é por campo).
    let perfil = a
        .ok(
            "administrativo",
            "PATCH",
            &format!("/api/v1/vinculos/{v}"),
            Some(corpo("sindicato_id", sind["id"].clone())),
        )
        .await;
    assert_eq!(perfil["vinculos"][0]["sindicato"]["nome"], "Sindicato Exemplo");
    // O mesmo campo com a versão velha: 409 com o valor atual.
    let (s, c) = a
        .pedir(
            "direcao",
            "PATCH",
            &format!("/api/v1/vinculos/{v}"),
            Some(corpo("codigo_contabilidade", json!("C-78"))),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "{c}");
    assert_eq!(c["erro"], "conflito_campo");
    assert_eq!(c["valor_atual"], "C-77");
    // Consulta não vê o sindicato (classe pessoal).
    assert!(a.perfil("consulta", &p).await["vinculos"][0]["sindicato"].is_null());

    // Departamento com vigência.
    let dep = a.ok("direcao", "POST", "/api/v1/departamentos", Some(json!({ "nome": "Enfermagem" }))).await;
    let perfil = a
        .ok(
            "administrativo",
            "POST",
            &format!("/api/v1/vinculos/{v}/departamento"),
            Some(json!({ "valor": dep["id"], "a_partir_de": "2026-01-05", "tipo": "mudanca" })),
        )
        .await;
    assert_eq!(
        perfil["vinculos"][0]["departamento"][0]["valor"]["nome"], "Enfermagem",
        "{}",
        perfil["vinculos"][0]
    );
}

#[tokio::test]
async fn afastamento_muda_a_situacao_e_consulta_ve_so_ausencia() {
    let a = ambiente();
    let (p, v) = a.pessoa("Pessoa Afastada").await;
    let hoje = relogio::hoje();
    let inicio = zeris_dominio::formatar_data(hoje - time::Duration::days(3));
    let fim = zeris_dominio::formatar_data(hoje + time::Duration::days(10));
    let corpo =
        json!({ "tipo_id": TIPO_DOENCA, "inicio": inicio, "fim": fim, "observacao": "observação sintética" });
    let (s, _) =
        a.pedir("consulta", "POST", &format!("/api/v1/vinculos/{v}/ocorrencias"), Some(corpo.clone())).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    a.ok("administrativo", "POST", &format!("/api/v1/vinculos/{v}/ocorrencias"), Some(corpo)).await;

    let dir = a.perfil("direcao", &p).await;
    assert_eq!(dir["situacao"], "afastado");
    assert_eq!(dir["vinculos"][0]["ocorrencias"][0]["tipo_nome"], "Afastamento por doença");
    let cons = a.perfil("consulta", &p).await;
    let o = &cons["vinculos"][0]["ocorrencias"][0];
    assert_eq!((o["tipo_nome"].as_str(), o["completa"].as_bool()), (Some("Ausência"), Some(false)), "{o}");
    assert!(o["observacao"].is_null() && o["tipo_id"].is_null());
    assert!(!cons.to_string().contains("doença"), "o histórico vazou o tipo");

    let lista = a.ok("consulta", "GET", "/api/v1/pessoas?situacao=afastado", None).await;
    assert_eq!(lista.as_array().unwrap().len(), 1);

    // Férias exigem o último dia.
    let (s, _) = a
        .pedir(
            "direcao",
            "POST",
            &format!("/api/v1/vinculos/{v}/ocorrencias"),
            Some(json!({ "tipo_id": TIPO_FERIAS, "inicio": "2026-06-01" })),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    // Antes da admissão: recusado.
    let (s, _) = a
        .pedir(
            "direcao",
            "POST",
            &format!("/api/v1/vinculos/{v}/ocorrencias"),
            Some(json!({ "tipo_id": TIPO_FERIAS, "inicio": "2025-12-01", "fim": "2025-12-10" })),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn experiencia_prorrogacao_pendencia_e_dependentes() {
    let a = ambiente();
    let (p, v) = a.pessoa("Pessoa Experiência").await;
    let hoje = relogio::hoje();
    let inicio = hoje - time::Duration::days(40);
    let perfil = a
        .ok(
            "administrativo",
            "PUT",
            &format!("/api/v1/vinculos/{v}/experiencia"),
            Some(json!({ "inicio": zeris_dominio::formatar_data(inicio), "duracao_dias": 45 })),
        )
        .await;
    let e = &perfil["vinculos"][0]["experiencia"];
    // 45 dias contando o primeiro: termina no 45º dia.
    assert_eq!(e["termino"], zeris_dominio::formatar_data(inicio + time::Duration::days(44)));
    assert!(perfil["pendencias"].to_string().contains("experiencia_vencendo"), "{}", perfil["pendencias"]);

    let novo = zeris_dominio::formatar_data(inicio + time::Duration::days(89));
    let (s, _) = a
        .pedir(
            "administrativo",
            "POST",
            &format!("/api/v1/vinculos/{v}/experiencia/prorrogacoes"),
            Some(json!({ "data_prorrogacao": zeris_dominio::formatar_data(hoje), "novo_termino": e["termino"] })),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "o novo término precisa passar do atual");
    a.ok(
        "administrativo",
        "POST",
        &format!("/api/v1/vinculos/{v}/experiencia/prorrogacoes"),
        Some(json!({ "data_prorrogacao": zeris_dominio::formatar_data(hoje), "novo_termino": novo })),
    )
    .await;
    let perfil = a.perfil("direcao", &p).await;
    assert_eq!(perfil["vinculos"][0]["experiencia"]["termino_atual"], novo);
    assert!(perfil["pendencias"].as_array().unwrap().is_empty(), "{}", perfil["pendencias"]);

    // Dependente: CPF mascarado; inteiro só pelo revelar.
    let cpf = Cpf::de_base([2, 7, 1, 8, 2, 8, 1, 8, 2]).unwrap();
    let d = a
        .ok(
            "administrativo",
            "POST",
            &format!("/api/v1/pessoas/{p}/dependentes"),
            Some(json!({ "nome": "Dependente Exemplo", "relacao": "filho", "data_nascimento": "2016-02-10", "cpf": cpf.digitos() })),
        )
        .await;
    let perfil = a.perfil("direcao", &p).await;
    let dep = &perfil["dependentes"][0];
    assert!(dep["idade"].as_i64().unwrap() >= 10);
    assert_ne!(dep["cpf_mascarado"].as_str(), Some(cpf.digitos()));
    assert!(!perfil.to_string().contains(cpf.digitos()));
    assert!(a.perfil("consulta", &p).await["dependentes"].as_array().unwrap().is_empty());
    let r = a
        .ok(
            "direcao",
            "POST",
            &format!("/api/v1/pessoas/{p}/revelar"),
            Some(json!({ "campo": "dependente_cpf", "dependente_id": d["id"] })),
        )
        .await;
    assert_eq!(r["cpf"], cpf.digitos());
}

#[tokio::test]
async fn documentos_envio_sensibilidade_e_acesso_registrado() {
    let a = ambiente();
    let (p, v) = a.pessoa("Pessoa Documentos").await;

    // Texto qualquer: recusado. HEIC (foto do celular) entra desde a fatia 3, sem PDF derivado.
    let r = a.enviar("administrativo", b"texto qualquer".to_vec()).await;
    assert_eq!(
        (r.status, r.json["erro"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("formato_nao_aceito"))
    );
    let mut heic = vec![0, 0, 0, 24];
    heic.extend_from_slice(b"ftypheic");
    heic.extend_from_slice(&[0; 16]);
    let r = a.enviar("administrativo", heic).await;
    assert_eq!(r.status, StatusCode::CREATED);
    // D13: a Consulta envia (para "a classificar"), mas não lista nem abre.
    let r = a.enviar("consulta", pdf(1)).await;
    assert_eq!(r.status, StatusCode::CREATED);
    assert_eq!(r.json["duplicata_de"], json!([]), "a Consulta não recebe detalhes de duplicata");

    let r = a.enviar("administrativo", pdf(1)).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.json);
    assert_eq!(r.json["mime"], "application/pdf");
    let sha = r.json["sha256"].as_str().unwrap().to_string();

    // ASO exige validade.
    let base = json!({ "categoria_id": CATEGORIA_ASO, "titulo": "ASO admissional", "arquivo_sha256": sha,
                       "ligacoes": [{ "alvo_tipo": "vinculo", "alvo_id": v }] });
    let (s, _) = a
        .pedir("administrativo", "POST", &format!("/api/v1/pessoas/{p}/documentos"), Some(base.clone()))
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    // Não rebaixa para geral.
    let mut geral = base.clone();
    geral["valido_ate"] = json!("2026-02-01");
    geral["classe_sensibilidade"] = json!("geral");
    let (s, _) =
        a.pedir("administrativo", "POST", &format!("/api/v1/pessoas/{p}/documentos"), Some(geral)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    // Arquivo enviado por outro usuário não serve.
    let mut com_validade = base.clone();
    com_validade["valido_ate"] = json!("2026-02-01");
    let (s, c) = a
        .pedir("direcao", "POST", &format!("/api/v1/pessoas/{p}/documentos"), Some(com_validade.clone()))
        .await;
    assert_eq!((s, c["erro"].as_str()), (StatusCode::CONFLICT, Some("arquivo_nao_enviado")));
    let doc = a
        .ok("administrativo", "POST", &format!("/api/v1/pessoas/{p}/documentos"), Some(com_validade.clone()))
        .await;
    let doc_id = doc["id"].as_str().unwrap().to_string();
    // A reserva foi consumida.
    let (s, _) = a
        .pedir("administrativo", "POST", &format!("/api/v1/pessoas/{p}/documentos"), Some(com_validade))
        .await;
    assert_eq!(s, StatusCode::CONFLICT);

    // Consulta não lista nem abre documentos (D13); Direção vê, com a ligação e a pendência.
    let (s, _) = a.pedir("consulta", "GET", &format!("/api/v1/pessoas/{p}/documentos"), None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = a.pedir("consulta", "GET", &format!("/api/v1/documentos/{doc_id}/arquivo"), None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let lista = a.ok("direcao", "GET", &format!("/api/v1/pessoas/{p}/documentos"), None).await;
    let d = &lista[0];
    assert_eq!((d["classe_sensibilidade"].as_str(), d["vencido"].as_bool()), (Some("saude"), Some(true)));
    assert_eq!(d["ligacoes"][0]["alvo_id"], v.as_str());
    assert_eq!(d["versoes"][0]["n"], 1);
    let perfil = a.perfil("direcao", &p).await;
    assert!(perfil["pendencias"].to_string().contains("documento_vencido"));
    assert!(a.perfil("consulta", &p).await["pendencias"].as_array().unwrap().is_empty());

    // Abrir grava acesso sensível; o conteúdo volta igual.
    let antes =
        a.contar("SELECT count(*) FROM acesso_sensivel WHERE tipo = 'documento' AND classe = 'saude'");
    let r = a
        .bruto("direcao", "GET", &format!("/api/v1/documentos/{doc_id}/arquivo?baixar=true"), None, false)
        .await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.bytes, pdf(1));
    assert_eq!(r.tipo.as_deref(), Some("application/pdf"));
    assert_eq!(
        a.contar("SELECT count(*) FROM acesso_sensivel WHERE tipo = 'documento' AND classe = 'saude'"),
        antes + 1
    );

    // Versão nova não apaga a anterior; um ASO válido resolve a pendência.
    let sha2 = a.enviar("administrativo", pdf(2)).await.json["sha256"].clone();
    let d = a
        .ok(
            "administrativo",
            "POST",
            &format!("/api/v1/documentos/{doc_id}/versoes"),
            Some(json!({ "arquivo_sha256": sha2, "versao": 1 })),
        )
        .await;
    assert_eq!(d["versoes"].as_array().unwrap().len(), 2);
    let r = a
        .bruto("direcao", "GET", &format!("/api/v1/documentos/{doc_id}/arquivo?versao=1"), None, false)
        .await;
    assert_eq!(r.bytes, pdf(1));
    let sha3 = a.enviar("administrativo", pdf(3)).await.json["sha256"].clone();
    let validade = zeris_dominio::formatar_data(relogio::hoje() + time::Duration::days(300));
    a.ok(
        "administrativo",
        "POST",
        &format!("/api/v1/pessoas/{p}/documentos"),
        Some(json!({ "categoria_id": CATEGORIA_ASO, "titulo": "ASO periódico", "arquivo_sha256": sha3, "valido_ate": validade })),
    )
    .await;
    assert!(!a.perfil("direcao", &p).await["pendencias"].to_string().contains("documento_vencido"));

    // Lixeira e restauração, com versão.
    let (s, _) = a
        .pedir(
            "administrativo",
            "POST",
            &format!("/api/v1/documentos/{doc_id}/lixeira"),
            Some(json!({ "versao": 1 })),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "versão velha");
    let d = a
        .ok(
            "administrativo",
            "POST",
            &format!("/api/v1/documentos/{doc_id}/lixeira"),
            Some(json!({ "versao": 2 })),
        )
        .await;
    assert_eq!(d["estado"], "lixeira");
    let lixeira = a.ok("direcao", "GET", &format!("/api/v1/pessoas/{p}/documentos?lixeira=true"), None).await;
    assert_eq!(lixeira.as_array().unwrap().len(), 1);
    let d = a
        .ok(
            "administrativo",
            "POST",
            &format!("/api/v1/documentos/{doc_id}/restaurar"),
            Some(json!({ "versao": 3 })),
        )
        .await;
    assert_eq!(d["estado"], "ativo");

    // Documento geral: Consulta vê e abre sem registro de acesso sensível.
    let sha4 = a.enviar("administrativo", pdf(4)).await.json["sha256"].clone();
    let g = a
        .ok(
            "administrativo",
            "POST",
            &format!("/api/v1/pessoas/{p}/documentos"),
            Some(json!({ "categoria_id": CATEGORIA_CERTIFICADO, "titulo": "Certificado de curso", "arquivo_sha256": sha4 })),
        )
        .await;
    let total = a.contar("SELECT count(*) FROM acesso_sensivel");
    let r = a
        .bruto(
            "administrativo",
            "GET",
            &format!("/api/v1/documentos/{}/arquivo", g["id"].as_str().unwrap()),
            None,
            false,
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(a.contar("SELECT count(*) FROM acesso_sensivel"), total);
    // Nada de conteúdo de documento na auditoria.
    assert_eq!(
        a.contar("SELECT count(*) FROM auditoria WHERE coalesce(depois, '') LIKE '%arquivo sintetico%'"),
        0
    );
}

/// Municípios fictícios (códigos 99xxxxx não existem no IBGE); o mesmo nome em duas UFs.
fn municipios_ficticios(a: &Ambiente) {
    a.estado
        .banco
        .escrever_sync(|tx| {
            for (codigo, nome, uf) in [
                ("9900001", "Vila Exemplo", "ES"),
                ("9900002", "Vitória do Exemplo", "ES"),
                ("9900003", "São Fictício do Sul", "ES"),
                ("9900004", "Vila Exemplo", "MG"),
            ] {
                municipios::cadastrar(tx, codigo, nome, uf)?;
            }
            Ok(())
        })
        .unwrap();
}

fn nomes(v: &Value) -> Vec<&str> {
    v.as_array().unwrap().iter().map(|m| m["nome"].as_str().unwrap()).collect()
}

#[tokio::test]
async fn cidade_de_nascimento_pela_lista_de_municipios() {
    let a = ambiente();
    municipios_ficticios(&a);

    // Busca por UF, sem acento e sem diferenciar maiúsculas; quem começa pelo termo vem primeiro.
    let r = a.ok("consulta", "GET", "/api/v1/municipios?uf=es&q=VITORIA", None).await;
    assert_eq!(nomes(&r), ["Vitória do Exemplo"]);
    assert_eq!(r[0]["codigo_ibge"], "9900002");
    assert_eq!(r[0]["uf"], "ES");
    let r = a.ok("consulta", "GET", "/api/v1/municipios?uf=ES&q=sao", None).await;
    assert_eq!(nomes(&r), ["São Fictício do Sul"]);
    let r = a.ok("consulta", "GET", "/api/v1/municipios?uf=ES&q=exemplo", None).await;
    assert_eq!(nomes(&r), ["Vila Exemplo", "Vitória do Exemplo"]);
    let r = a.ok("consulta", "GET", "/api/v1/municipios?uf=ES&q=do", None).await;
    assert_eq!(nomes(&r), ["São Fictício do Sul", "Vitória do Exemplo"]);
    let r = a.ok("consulta", "GET", "/api/v1/municipios?uf=MG", None).await;
    assert_eq!(nomes(&r), ["Vila Exemplo"]);
    let (s, v) = a.pedir("consulta", "GET", "/api/v1/municipios?uf=XX&q=vi", None).await;
    assert_eq!((s, v["erro"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("uf_desconhecida")));

    // Na ficha: o município tem de existir e ser da UF de nascimento.
    let (p, _) = a.pessoa("Pessoa Naturalidade").await;
    let caminho = format!("/api/v1/pessoas/{p}");
    let mut versao = a.perfil("direcao", &p).await["versao"].as_i64().unwrap();
    let v = a
        .ok(
            "administrativo",
            "PATCH",
            &caminho,
            Some(json!({ "campo": "nascimento_uf", "valor": "ES", "versao": versao })),
        )
        .await;
    versao = v["versao"].as_i64().unwrap();
    for (codigo, erro) in [("9900004", "municipio_fora_da_uf"), ("9900099", "municipio_desconhecido")] {
        let (s, v) = a
            .pedir(
                "administrativo",
                "PATCH",
                &caminho,
                Some(json!({ "campo": "nascimento_municipio_ibge", "valor": codigo, "versao": versao })),
            )
            .await;
        assert_eq!((s, v["erro"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some(erro)), "{v}");
    }
    let v = a
        .ok(
            "administrativo",
            "PATCH",
            &caminho,
            Some(json!({ "campo": "nascimento_municipio_ibge", "valor": "9900002", "versao": versao })),
        )
        .await;
    versao = v["versao"].as_i64().unwrap();
    let id = &a.perfil("direcao", &p).await["identificacao"];
    assert_eq!(
        id["nascimento_municipio"],
        json!({ "codigo_ibge": "9900002", "nome": "Vitória do Exemplo", "uf": "ES" })
    );
    // Quem não vê dados pessoais não vê a naturalidade.
    assert!(a.perfil("consulta", &p).await["identificacao"]["nascimento_municipio"].is_null());

    // Trocar a UF desliga o município de outra UF; o texto livre não é tocado.
    a.ok(
        "administrativo",
        "PATCH",
        &caminho,
        Some(json!({ "campo": "nascimento_uf", "valor": "MG", "versao": versao })),
    )
    .await;
    let id = &a.perfil("direcao", &p).await["identificacao"];
    assert!(id["nascimento_municipio"].is_null(), "{id}");
    assert_eq!(id["nascimento_uf"], "MG");

    // Texto livre antigo: liga só o que bate exatamente com um município da UF.
    let (q, _) = a.pessoa("Pessoa Texto Livre").await;
    let (r, _) = a.pessoa("Pessoa Texto Sem Par").await;
    for (pessoa, cidade) in [(&q, "  vitoria do EXEMPLO "), (&r, "Vitória")] {
        let versao = a.perfil("direcao", pessoa).await["versao"].as_i64().unwrap();
        let caminho = format!("/api/v1/pessoas/{pessoa}");
        let v = a
            .ok(
                "administrativo",
                "PATCH",
                &caminho,
                Some(json!({ "campo": "nascimento_uf", "valor": "ES", "versao": versao })),
            )
            .await;
        a.ok(
            "administrativo",
            "PATCH",
            &caminho,
            Some(json!({ "campo": "nascimento_cidade", "valor": cidade, "versao": v["versao"] })),
        )
        .await;
    }
    let ligadas = a.estado.banco.escrever_sync(municipios::ligar_texto_livre).unwrap();
    assert_eq!(ligadas, 1);
    let id = &a.perfil("direcao", &q).await["identificacao"];
    assert_eq!(id["nascimento_municipio"]["codigo_ibge"], "9900002");
    assert_eq!(id["nascimento_cidade"], "vitoria do EXEMPLO", "o texto livre fica");
    let id = &a.perfil("direcao", &r).await["identificacao"];
    assert!(id["nascimento_municipio"].is_null());
    assert_eq!(id["nascimento_cidade"], "Vitória");
    assert_eq!(a.estado.banco.escrever_sync(municipios::ligar_texto_livre).unwrap(), 0, "não repete");
    assert_eq!(
        a.contar("SELECT count(*) FROM auditoria WHERE origem = 'sistema' AND depois LIKE '%nascimento_municipio_ibge%'"),
        1
    );
}
