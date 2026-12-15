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
use zeris_servidor::{auth, cadastros, contas, migracoes, municipios, pessoas, relogio};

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
async fn matricula_do_vinculo_sugerida_unica_e_liberada_so_na_correcao() {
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

    // Correção: só Direção, com motivo e a versão do vínculo; o número antigo fica livre.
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
    let corpo = json!({ "matricula": 10, "motivo": "voltar", "versao": versao });
    let (s, v) = a.pedir("direcao", "PATCH", &rota, Some(corpo)).await;
    assert_eq!((s, v["erro"].as_str()), (StatusCode::CONFLICT, Some("matricula_em_uso")), "{v}");
    // Em uso: 10, 11 e 20.
    assert_eq!(sugestao().await, 21);
    // De volta ao próprio número antigo: permitido (ele foi liberado na correção).
    let perfil = a
        .ok("direcao", "PATCH", &rota, Some(json!({ "matricula": 1, "motivo": "voltar", "versao": versao })))
        .await;
    assert_eq!(perfil["matriculas"][1]["matricula"], 1);
    let versao =
        perfil["vinculos"].as_array().unwrap().iter().find(|v| v["id"] == json!(v1)).unwrap()["versao"]
            .clone();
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

    let lista = a.ok("consulta", "GET", "/api/v1/pessoas?visao=afastados", None).await;
    assert_eq!(lista.as_array().unwrap().len(), 1);
    // O tipo do afastamento só para quem vê a classe dele (saúde).
    assert_eq!(lista[0]["afastamento"]["tipo"], "Afastamento", "{lista}");
    assert_eq!(lista[0]["afastamento"]["inicio"], inicio);
    assert_eq!(lista[0]["afastamento"]["fim"], fim);
    let dir_lista = a.ok("direcao", "GET", "/api/v1/pessoas?visao=afastados", None).await;
    assert_eq!(dir_lista[0]["afastamento"]["tipo"], "Afastamento por doença");
    let todos = a.ok("direcao", "GET", "/api/v1/pessoas?visao=todos", None).await;
    assert!(
        todos.as_array().unwrap().iter().all(|p| p["situacao"] == "afastado" || p["afastamento"].is_null())
    );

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

fn nomes(v: &Value) -> Vec<&str> {
    v.as_array().unwrap().iter().map(|m| m["nome"].as_str().unwrap()).collect()
}

/// Lista pública do IBGE (migração 0016): nada aqui é dado pessoal.
#[tokio::test]
async fn cidade_de_nascimento_pela_lista_de_municipios() {
    let a = ambiente();
    assert_eq!(a.contar("SELECT count(*) FROM municipio"), 5571);
    assert_eq!(a.contar("SELECT count(DISTINCT uf) FROM municipio"), 27);
    let fora_do_padrao = a
        .estado
        .banco
        .ler_sync(|c| {
            let mut st = c.prepare("SELECT nome, nome_busca FROM municipio")?;
            let linhas: Vec<(String, String)> =
                st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
            Ok(linhas.into_iter().filter(|(n, b)| pessoas::normalizar_busca(n) != *b).count())
        })
        .unwrap();
    assert_eq!(fora_do_padrao, 0, "nome_busca da carga difere de normalizar_busca");

    // Busca por UF, sem acento e sem diferenciar maiúsculas; quem começa pelo termo vem primeiro.
    let r = a.ok("consulta", "GET", "/api/v1/municipios?uf=es&q=VITORIA", None).await;
    assert_eq!(nomes(&r), ["Vitória"]);
    assert_eq!(r[0]["codigo_ibge"], "3205309");
    assert_eq!(r[0]["uf"], "ES");
    let r = a.ok("consulta", "GET", "/api/v1/municipios?uf=ES&q=vila", None).await;
    assert_eq!(nomes(&r), ["Vila Pavão", "Vila Valério", "Vila Velha"]);
    let r = a.ok("consulta", "GET", "/api/v1/municipios?uf=ES&q=itapemirim", None).await;
    assert_eq!(nomes(&r), ["Itapemirim", "Cachoeiro de Itapemirim"]);
    let r = a.ok("consulta", "GET", "/api/v1/municipios?uf=MG", None).await;
    assert_eq!(r.as_array().unwrap().len(), municipios::LIMITE_BUSCA);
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
    for (codigo, erro) in [("3106200", "municipio_fora_da_uf"), ("9900099", "municipio_desconhecido")] {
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
            Some(json!({ "campo": "nascimento_municipio_ibge", "valor": "3205200", "versao": versao })),
        )
        .await;
    versao = v["versao"].as_i64().unwrap();
    let id = &a.perfil("direcao", &p).await["identificacao"];
    assert_eq!(
        id["nascimento_municipio"],
        json!({ "codigo_ibge": "3205200", "nome": "Vila Velha", "uf": "ES" })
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
    for (pessoa, cidade) in [(&q, "  vitoria "), (&r, "Vitória da Serra")] {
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
    assert_eq!(id["nascimento_municipio"]["codigo_ibge"], "3205309");
    assert_eq!(id["nascimento_cidade"], "vitoria", "o texto livre fica");
    let id = &a.perfil("direcao", &r).await["identificacao"];
    assert!(id["nascimento_municipio"].is_null());
    assert_eq!(id["nascimento_cidade"], "Vitória da Serra");
    assert_eq!(a.estado.banco.escrever_sync(municipios::ligar_texto_livre).unwrap(), 0, "não repete");
    assert_eq!(
        a.contar("SELECT count(*) FROM auditoria WHERE origem = 'sistema' AND depois LIKE '%nascimento_municipio_ibge%'"),
        1
    );
}

const TIPO_FALTA: &str = "01a25104-d198-7018-8018-000000000018";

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

    async fn versao_vinculo(&self, pessoa: &str) -> i64 {
        self.perfil("direcao", pessoa).await["vinculos"][0]["versao"].as_i64().unwrap()
    }
}

/// Cadastro rápido com a data de hoje e a admissão corrigida depois (erro visto em produção).
#[tokio::test]
async fn admissao_corrigida_leva_as_primeiras_linhas_junto() {
    let a = ambiente();
    let c = a
        .ok(
            "administrativo",
            "POST",
            "/api/v1/pessoas",
            Some(json!({ "nome": "Pessoa Admissão", "tipo": "clt", "inicio": "2026-12-12", "cargo_id": a.cargo, "tipo_escala": "expediente_5x2" })),
        )
        .await;
    let (p, v) = (c["id"].as_str().unwrap().to_string(), c["vinculo_id"].as_str().unwrap().to_string());
    let adm = format!("/api/v1/vinculos/{v}/admissao");

    // (a) Antes: a mensagem dizia a data digitada; agora diz onde o vínculo começa e o que fazer.
    let (s, e) = a
        .pedir(
            "administrativo",
            "POST",
            &format!("/api/v1/vinculos/{v}/cargo"),
            Some(json!({ "valor": a.cargo, "a_partir_de": "2024-01-15", "tipo": "correcao" })),
        )
        .await;
    assert_eq!((s, e["erro"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("antes_da_admissao")), "{e}");
    let msg = e["mensagem"].as_str().unwrap();
    assert!(msg.contains("12/12/2026") && msg.contains("data de admissão"), "{msg}");

    // Experiência que começava na admissão anda junto.
    a.ok(
        "administrativo",
        "PUT",
        &format!("/api/v1/vinculos/{v}/experiencia"),
        Some(json!({ "inicio": "2026-12-12", "duracao_dias": 45 })),
    )
    .await;

    let versao = a.versao_vinculo(&p).await;
    let (s, _) = a
        .pedir("administrativo", "POST", &adm, Some(json!({ "inicio": "2024-01-15", "versao": versao })))
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // (b) Para antes: cargo e escala passam a começar na admissão nova.
    let perfil = a
        .ok(
            "direcao",
            "POST",
            &adm,
            Some(json!({ "inicio": "2024-01-15", "motivo": "cadastro rápido", "versao": versao })),
        )
        .await;
    assert_eq!(perfil["vinculos"][0]["inicio"], "2024-01-15");
    // O Registro mostra o valor (nome do cargo, escala) e o início, antes e depois; nunca "vazio".
    for campo in ["cargo", "escala"] {
        let ev = perfil["historico"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["campo"] == campo && e["acao"] == "correcao")
            .unwrap_or_else(|| panic!("sem evento de {campo}: {perfil}"));
        let (antes, depois) = (ev["antes"].as_str().unwrap(), ev["depois"].as_str().unwrap());
        assert!(antes.ends_with("início em 12/12/2026"), "{campo}: {antes}");
        assert!(depois.ends_with("início em 15/01/2024"), "{campo}: {depois}");
        assert!(antes.len() > "início em 12/12/2026".len() + 2, "{campo} sem o valor: {antes}");
        assert_eq!(ev["data"], "2024-01-15");
    }
    let cargo_ev = perfil["historico"].as_array().unwrap().iter().find(|e| e["campo"] == "cargo").unwrap();
    assert!(!cargo_ev.to_string().contains("inexistente"), "{cargo_ev}");
    // Quem leu a versão anterior e tenta de novo: conflito no campo.
    let (s, e) =
        a.pedir("direcao", "POST", &adm, Some(json!({ "inicio": "2024-01-10", "versao": versao }))).await;
    assert_eq!((s, e["erro"].as_str()), (StatusCode::CONFLICT, Some("conflito_campo")), "{e}");
    assert_eq!(a.linhas("vinculo_cargo", &v), [("2024-01-15".to_string(), None)]);
    assert_eq!(a.linhas("vinculo_escala", &v), [("2024-01-15".to_string(), None)]);
    let exp: (String, String) = {
        let v = v.clone();
        a.estado
            .banco
            .ler_sync(move |c| {
                Ok(c.query_row(
                    "SELECT inicio, termino FROM vinculo_experiencia WHERE vinculo_id = ?1",
                    [&v],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?)
            })
            .unwrap()
    };
    assert_eq!(exp, ("2024-01-15".to_string(), "2024-02-28".to_string()), "45 dias, contando o primeiro");
    // Auditoria: a admissão, o cargo e a escala, com o mesmo motivo.
    assert_eq!(
        a.contar(
            "SELECT count(*) FROM auditoria WHERE acao = 'correcao' AND motivo = 'cadastro rápido'
             AND json_extract(depois, '$.campo') IN ('inicio', 'cargo', 'escala')"
        ),
        3
    );

    // Agora a correção do cargo a partir de 15/01/2024 passa.
    let outro =
        a.ok("direcao", "POST", "/api/v1/cargos", Some(json!({ "nome": "Cargo Exemplo Dois" }))).await;
    let outro = outro["id"].as_str().unwrap().to_string();
    a.ok(
        "administrativo",
        "POST",
        &format!("/api/v1/vinculos/{v}/cargo"),
        Some(json!({ "valor": outro, "a_partir_de": "2024-01-15", "tipo": "correcao" })),
    )
    .await;

    // Para depois: a primeira linha encolhe.
    let versao = a.versao_vinculo(&p).await;
    a.ok("direcao", "POST", &adm, Some(json!({ "inicio": "2024-02-01", "versao": versao }))).await;
    assert_eq!(a.linhas("vinculo_cargo", &v), [("2024-02-01".to_string(), None)]);

    // Para depois, engolindo uma linha inteira: recusa e nada muda.
    a.ok(
        "administrativo",
        "POST",
        &format!("/api/v1/vinculos/{v}/cargo"),
        Some(json!({ "valor": a.cargo, "a_partir_de": "2024-03-01", "tipo": "mudanca" })),
    )
    .await;
    let versao = a.versao_vinculo(&p).await;
    let (s, e) =
        a.pedir("direcao", "POST", &adm, Some(json!({ "inicio": "2024-03-01", "versao": versao }))).await;
    assert_eq!((s, e["erro"].as_str()), (StatusCode::CONFLICT, Some("linha_engolida")), "{e}");
    assert_eq!(
        e["mensagem"],
        "O cargo de 01/02/2024 a 29/02/2024 ficaria inteiro antes da nova admissão (01/03/2024); corrija essa linha antes."
    );
    assert_eq!(a.linhas("vinculo_cargo", &v)[0], ("2024-02-01".to_string(), Some("2024-03-01".to_string())));
    assert_eq!(a.versao_vinculo(&p).await, versao, "a transação inteira volta");
    // Um dia antes da mudança ainda cabe.
    a.ok("direcao", "POST", &adm, Some(json!({ "inicio": "2024-02-29", "versao": versao }))).await;
    assert_eq!(a.linhas("vinculo_cargo", &v)[0], ("2024-02-29".to_string(), Some("2024-03-01".to_string())));

    // Ocorrência antes da nova admissão: recusa.
    let (s, o) = a
        .pedir(
            "administrativo",
            "POST",
            "/api/v1/ocorrencias",
            Some(json!({ "pessoa_id": p, "tipo_id": TIPO_FALTA, "inicio": "2024-03-04" })),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{o}");
    let versao = a.versao_vinculo(&p).await;
    let (s, e) =
        a.pedir("direcao", "POST", &adm, Some(json!({ "inicio": "2024-03-05", "versao": versao }))).await;
    assert_eq!((s, e["erro"].as_str()), (StatusCode::CONFLICT, Some("ocorrencia_antes_da_admissao")), "{e}");
    assert!(e["mensagem"].as_str().unwrap().contains("Falta em 04/03/2024"), "{e}");
}

/// Readmissão: a admissão corrigida não pode cair no vínculo anterior nem depois do desligamento.
#[tokio::test]
async fn admissao_corrigida_respeita_o_vinculo_anterior_e_o_desligamento() {
    let a = ambiente();
    let c = a
        .ok(
            "administrativo",
            "POST",
            "/api/v1/pessoas",
            Some(json!({ "nome": "Pessoa Readmitida", "tipo": "clt", "inicio": "2025-01-02", "cargo_id": a.cargo, "tipo_escala": "expediente_5x2" })),
        )
        .await;
    let (p, antigo) = (c["id"].as_str().unwrap().to_string(), c["vinculo_id"].as_str().unwrap().to_string());
    a.ok(
        "administrativo",
        "POST",
        &format!("/api/v1/vinculos/{antigo}/desligar"),
        Some(json!({ "data": "2025-06-30", "motivo": "pedido de demissão" })),
    )
    .await;
    // Depois do desligamento: recusa.
    let versao = a.versao_vinculo(&p).await;
    let (s, e) = a
        .pedir(
            "direcao",
            "POST",
            &format!("/api/v1/vinculos/{antigo}/admissao"),
            Some(json!({ "inicio": "2025-07-15", "versao": versao })),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{e}");
    assert!(e["mensagem"].as_str().unwrap().contains("30/06/2025"), "{e}");

    let r = a
        .ok(
            "administrativo",
            "POST",
            &format!("/api/v1/pessoas/{p}/readmitir"),
            Some(json!({ "tipo": "clt", "inicio": "2026-12-12", "cargo_id": a.cargo, "tipo_escala": "expediente_5x2" })),
        )
        .await;
    let novo = r["vinculo_id"].as_str().unwrap().to_string();
    let adm = format!("/api/v1/vinculos/{novo}/admissao");
    let versao = a.perfil("direcao", &p).await["vinculos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["id"] == novo.as_str())
        .unwrap()["versao"]
        .as_i64()
        .unwrap();
    // Sobre o vínculo anterior: recusa.
    let (s, e) =
        a.pedir("direcao", "POST", &adm, Some(json!({ "inicio": "2025-06-30", "versao": versao }))).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{e}");
    assert!(e["mensagem"].as_str().unwrap().contains("vínculo anterior"), "{e}");
    // Logo depois dele: aceita; a matrícula não muda.
    let antes = a.perfil("direcao", &p).await["matricula"].clone();
    let perfil =
        a.ok("direcao", "POST", &adm, Some(json!({ "inicio": "2025-07-01", "versao": versao }))).await;
    assert_eq!(perfil["matricula"], antes);
    assert_eq!(a.linhas("vinculo_cargo", &novo), [("2025-07-01".to_string(), None)]);
}

/// ViaCEP falso: nenhuma chamada de rede nos testes. CEPs fictícios.
struct CepFalso {
    chamadas: std::sync::atomic::AtomicUsize,
}

impl zeris_servidor::cep::ClienteCep for CepFalso {
    fn consultar(
        &self,
        cep: &str,
    ) -> Result<Option<zeris_servidor::cep::RespostaViaCep>, zeris_servidor::cep::Indisponivel> {
        self.chamadas.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        match cep {
            "00000001" => Ok(Some(zeris_servidor::cep::RespostaViaCep {
                logradouro: "Rua Exemplo".into(),
                bairro: "Bairro Fictício".into(),
                localidade: "Vitória".into(),
                uf: "es".into(),
                ibge: "3205309".into(),
                ..Default::default()
            })),
            "00000002" => Ok(Some(zeris_servidor::cep::RespostaViaCep {
                localidade: "Cidade Fictícia".into(),
                uf: "ES".into(),
                ibge: "9999999".into(),
                ..Default::default()
            })),
            "00000003" => Err(zeris_servidor::cep::Indisponivel("tempo esgotado".into())),
            _ => Ok(None),
        }
    }
}

#[tokio::test]
async fn endereco_pelo_cep_com_cache_erros_e_limite() {
    let mut a = ambiente();
    let falso = std::sync::Arc::new(CepFalso { chamadas: Default::default() });
    a.estado.cep = std::sync::Arc::new(zeris_servidor::cep::ServicoCep::novo(falso.clone()));
    let chamadas = || falso.chamadas.load(std::sync::atomic::Ordering::SeqCst);

    let r = a.ok("consulta", "GET", "/api/v1/cep/00000-001", None).await;
    assert_eq!(
        r,
        json!({ "cep": "00000001", "logradouro": "Rua Exemplo", "complemento": null, "bairro": "Bairro Fictício",
                "cidade": "Vitória", "uf": "ES", "codigo_ibge": "3205309" })
    );
    // Segunda vez: do cache, sem nova consulta.
    a.ok("administrativo", "GET", "/api/v1/cep/00000001", None).await;
    assert_eq!(chamadas(), 1);
    // Código IBGE fora da tabela de municípios: não vem.
    let r = a.ok("consulta", "GET", "/api/v1/cep/00000002", None).await;
    assert!(r["codigo_ibge"].is_null() && r["logradouro"].is_null(), "{r}");

    for (cep, status, erro) in [
        ("00000009", StatusCode::NOT_FOUND, "cep_nao_encontrado"),
        ("00000003", StatusCode::SERVICE_UNAVAILABLE, "cep_indisponivel"),
        ("123", StatusCode::UNPROCESSABLE_ENTITY, "cep_invalido"),
    ] {
        let (s, e) = a.pedir("consulta", "GET", &format!("/api/v1/cep/{cep}"), None).await;
        assert_eq!((s, e["erro"].as_str()), (status, Some(erro)), "{cep}: {e}");
        assert!(!e["mensagem"].as_str().unwrap().contains("interno"), "{e}");
    }
    // Indisponível não entra no cache: tenta de novo.
    let antes = chamadas();
    let _ = a.pedir("consulta", "GET", "/api/v1/cep/00000003", None).await;
    assert_eq!(chamadas(), antes + 1);

    // Limite por usuário: 30 por minuto (a Direção ainda não consultou).
    for _ in 0..30 {
        a.ok("direcao", "GET", "/api/v1/cep/00000001", None).await;
    }
    let (s, e) = a.pedir("direcao", "GET", "/api/v1/cep/00000001", None).await;
    assert_eq!((s, e["erro"].as_str()), (StatusCode::TOO_MANY_REQUESTS, Some("muitas_tentativas")));
    // Outro usuário segue consultando.
    a.ok("administrativo", "GET", "/api/v1/cep/00000001", None).await;
}

/// Matrícula histórica: quem foi cadastrado primeiro recebe a real depois, e o número que ele
/// tinha fica para o funcionário antigo que era de fato dono dele.
#[tokio::test]
async fn correcao_libera_a_matricula_e_desligamento_nao() {
    let a = ambiente();
    let sugestao = || async {
        a.ok("consulta", "GET", "/api/v1/matriculas/sugestao", None).await["matricula"].as_i64().unwrap()
    };
    let (_, _) = a.pessoa("Pessoa Primeira").await; // #1
    let (pedro, v_pedro) = a.pessoa("Pessoa Segunda").await; // #2
    assert_eq!(sugestao().await, 3);

    let versao = a.versao_vinculo(&pedro).await;
    a.ok(
        "direcao",
        "PATCH",
        &format!("/api/v1/vinculos/{v_pedro}/matricula"),
        Some(json!({ "matricula": 215, "motivo": "matrícula histórica", "versao": versao })),
    )
    .await;
    // A sugestão segue o maior em uso + 1.
    assert_eq!(sugestao().await, 216);
    // O #2 ficou livre: o funcionário antigo o recebe no cadastro.
    let antigo = a
        .ok(
            "administrativo",
            "POST",
            "/api/v1/pessoas",
            Some(json!({ "nome": "Pessoa Antiga", "tipo": "informal", "inicio": "2026-01-05", "matricula": 2, "cargo_id": a.cargo })),
        )
        .await;
    assert_eq!(a.perfil("direcao", antigo["id"].as_str().unwrap()).await["matricula"], 2);
    // A auditoria guarda o número antigo.
    assert_eq!(
        a.contar(
            "SELECT count(*) FROM auditoria WHERE entidade = 'vinculo' AND acao = 'correcao'
             AND json_extract(antes, '$.valor') = 2 AND json_extract(depois, '$.valor') = 215"
        ),
        1
    );

    // Desligar não libera: o #215 continua do Pedro.
    a.ok(
        "administrativo",
        "POST",
        &format!("/api/v1/vinculos/{v_pedro}/desligar"),
        Some(json!({ "data": "2026-06-30", "motivo": "pedido de demissão" })),
    )
    .await;
    let (s, e) = a
        .pedir(
            "administrativo",
            "POST",
            "/api/v1/pessoas",
            Some(json!({ "nome": "Pessoa Nova", "tipo": "informal", "inicio": "2026-07-01", "matricula": 215, "cargo_id": a.cargo })),
        )
        .await;
    assert_eq!((s, e["erro"].as_str()), (StatusCode::CONFLICT, Some("matricula_em_uso")), "{e}");
    assert_eq!(sugestao().await, 216);
    // #0 (a fundadora): só por escolha manual; a sugestão não muda e o #0 não se repete.
    let (funda, v_funda) = a.pessoa("Pessoa Fundadora").await; // recebe a sugestão, #216
    let versao = a.versao_vinculo(&funda).await;
    let perfil = a
        .ok(
            "direcao",
            "PATCH",
            &format!("/api/v1/vinculos/{v_funda}/matricula"),
            Some(json!({ "matricula": 0, "motivo": "matrícula da fundadora", "versao": versao })),
        )
        .await;
    assert_eq!(perfil["matricula"], 0);
    // O #216 foi liberado; o maior em uso volta a ser 215.
    assert_eq!(sugestao().await, 216);
    let (s, e) = a
        .pedir(
            "administrativo",
            "POST",
            "/api/v1/pessoas",
            Some(json!({ "nome": "Pessoa Zero", "tipo": "informal", "inicio": "2026-07-01", "matricula": 0, "cargo_id": a.cargo })),
        )
        .await;
    assert_eq!((s, e["erro"].as_str()), (StatusCode::CONFLICT, Some("matricula_em_uso")), "{e}");
    let (s, _) = a
        .pedir(
            "administrativo",
            "POST",
            "/api/v1/pessoas",
            Some(json!({ "nome": "Pessoa Negativa", "tipo": "informal", "inicio": "2026-07-01", "matricula": -1, "cargo_id": a.cargo })),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn periodo_retroativo_pinta_o_intervalo_corta_e_funde() {
    let a = ambiente();
    let (p, v) = a.pessoa("Pessoa Período").await;
    let outro =
        a.ok("direcao", "POST", "/api/v1/cargos", Some(json!({ "nome": "Cargo Período Dois" }))).await;
    let outro = outro["id"].as_str().unwrap().to_string();
    let url = format!("/api/v1/vinculos/{v}/cargo/periodo");
    let d = |i: &str, f: Option<&str>| (i.to_string(), f.map(str::to_string));

    // No meio: a linha aberta é partida e o que valia depois do fim continua valendo.
    let corpo = json!({ "valor": outro, "inicio": "2026-02-01", "fim": "2026-03-31" });
    let (s, _) = a.pedir("consulta", "POST", &url, Some(corpo.clone())).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    a.ok("administrativo", "POST", &url, Some(corpo.clone())).await;
    assert_eq!(
        a.linhas("vinculo_cargo", &v),
        [d("2026-01-05", Some("2026-02-01")), d("2026-02-01", Some("2026-04-01")), d("2026-04-01", None)]
    );

    // Igual ao que já está: nada muda.
    let (s, e) = a.pedir("administrativo", "POST", &url, Some(corpo)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{e}");

    // Fora do vínculo (antes da admissão) e fim antes do início: recusa e nada muda.
    for corpo in [
        json!({ "valor": outro, "inicio": "2025-12-01", "fim": "2026-01-31" }),
        json!({ "valor": outro, "inicio": "2026-05-10", "fim": "2026-05-01" }),
    ] {
        let (s, e) = a.pedir("administrativo", "POST", &url, Some(corpo)).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{e}");
    }
    assert_eq!(a.linhas("vinculo_cargo", &v).len(), 3);

    // Versão velha: conflito.
    let (s, e) = a
        .pedir(
            "administrativo",
            "POST",
            &url,
            Some(json!({ "valor": a.cargo, "inicio": "2026-03-01", "versao": "velha" })),
        )
        .await;
    assert_eq!((s, e["erro"].as_str()), (StatusCode::CONFLICT, Some("vigencia_alterada")), "{e}");

    // Sem fim: vale até hoje e apaga o que vinha depois.
    a.ok("administrativo", "POST", &url, Some(json!({ "valor": a.cargo, "inicio": "2026-03-01" }))).await;
    assert_eq!(
        a.linhas("vinculo_cargo", &v),
        [d("2026-01-05", Some("2026-02-01")), d("2026-02-01", Some("2026-03-01")), d("2026-03-01", None)]
    );

    // Salário individual: é correção de valor financeiro, então exige motivo.
    let sal = format!("/api/v1/vinculos/{v}/salario/periodo");
    let corpo = json!({ "valor": 300_000, "inicio": "2026-02-01", "fim": "2026-02-28" });
    let (s, _) = a.pedir("administrativo", "POST", &sal, Some(corpo.clone())).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let mut com_motivo = corpo;
    com_motivo["motivo"] = json!("histórico informado pela contabilidade");
    a.ok("administrativo", "POST", &sal, Some(com_motivo)).await;
    assert_eq!(a.linhas("vinculo_salario_excecao", &v), [d("2026-02-01", Some("2026-03-01"))]);

    // Auditado como correção, com o período.
    assert_eq!(
        a.contar(
            "SELECT count(*) FROM auditoria WHERE acao = 'correcao'
             AND json_extract(depois, '$.operacao.tipo') = 'periodo'"
        ),
        3
    );
    let _ = p;
}

#[tokio::test]
async fn linha_do_tempo_traz_os_fatos_com_a_data_e_respeita_o_que_cada_papel_ve() {
    let a = ambiente();
    let (ana, v) = a.pessoa("Ana Trajetória").await;
    let (_bia, _) = a.pessoa("Bia Outra").await;
    let outro = a.ok("direcao", "POST", "/api/v1/cargos", Some(json!({ "nome": "Cargo Trajetória" }))).await;
    let outro = outro["id"].as_str().unwrap().to_string();
    a.ok(
        "administrativo",
        "POST",
        &format!("/api/v1/vinculos/{v}/cargo/periodo"),
        Some(json!({ "valor": outro, "inicio": "2026-02-01", "fim": "2026-03-31" })),
    )
    .await;
    a.ok(
        "administrativo",
        "POST",
        &format!("/api/v1/vinculos/{v}/salario/periodo"),
        Some(json!({ "valor": 300_000, "inicio": "2026-02-01", "fim": "2026-02-28", "motivo": "histórico" })),
    )
    .await;
    a.ok(
        "administrativo",
        "POST",
        &format!("/api/v1/vinculos/{v}/ocorrencias"),
        Some(json!({ "tipo_id": TIPO_DOENCA, "inicio": "2026-05-04", "fim": "2026-05-10" })),
    )
    .await;

    let url = format!("/api/v1/linha-do-tempo?pessoa={ana}");
    let resumo = |p: &Value| -> Vec<(String, String)> {
        p["itens"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| (e["data"].as_str().unwrap().to_string(), e["tipo"].as_str().unwrap().to_string()))
            .collect()
    };
    let par = |d: &str, t: &str| (d.to_string(), t.to_string());

    // Direção vê tudo, do mais recente para o mais antigo. A admissão e o cargo inicial não são
    // "mudança": só a admissão aparece.
    let dir = a.ok("direcao", "GET", &url, None).await;
    assert_eq!(
        resumo(&dir),
        [
            par("2026-05-10", "afastamento_fim"),
            par("2026-05-04", "afastamento_inicio"),
            par("2026-04-01", "cargo"),
            par("2026-03-01", "salario"),
            par("2026-02-01", "cargo"),
            par("2026-02-01", "salario"),
            par("2026-01-05", "admissao"),
        ],
        "{dir}"
    );
    assert_eq!(dir["total"], 7);
    let inicio_afast = &dir["itens"][1];
    assert_eq!(inicio_afast["texto"], "Início do afastamento: Afastamento por doença");
    assert_eq!(inicio_afast["pessoa"]["nome"], "Ana Trajetória");
    assert!(inicio_afast["pessoa"]["matricula"].is_i64());
    let cargo_fev = &dir["itens"][4];
    assert_eq!(cargo_fev["depois"], "Cargo Trajetória");
    assert!(cargo_fev["antes"].is_string());
    let sal =
        dir["itens"].as_array().unwrap().iter().find(|e| e["data"] == "2026-02-01" && e["tipo"] == "salario");
    assert_eq!(sal.unwrap()["depois"], "R$ 3000,00");

    // Consulta: sem salário e sem o tipo do afastamento (classe saúde).
    let cons = a.ok("consulta", "GET", &url, None).await;
    assert!(resumo(&cons).iter().all(|(_, t)| t != "salario"), "{cons}");
    assert_eq!(cons["itens"][1]["texto"], "Início do afastamento");
    assert!(!cons.to_string().contains("doença") && !cons.to_string().contains("3000"), "{cons}");

    // Filtros: tipo, período e pessoa; a outra pessoa só tem a admissão.
    let so_cargo = a.ok("direcao", "GET", &format!("{url}&tipos=cargo"), None).await;
    assert_eq!(so_cargo["total"], 2);
    let grupo = a.ok("direcao", "GET", &format!("{url}&tipos=afastamento"), None).await;
    assert_eq!(grupo["total"], 2);
    let periodo = a.ok("direcao", "GET", &format!("{url}&de=2026-02-01&ate=2026-03-31"), None).await;
    assert_eq!(periodo["total"], 3);
    let todos = a.ok("direcao", "GET", "/api/v1/linha-do-tempo?tipos=admissao", None).await;
    assert_eq!(todos["total"], 2);

    // Página: do mais recente para o mais antigo.
    let p2 = a.ok("direcao", "GET", &format!("{url}&por_pagina=3&pagina=2"), None).await;
    assert_eq!(p2["itens"].as_array().unwrap().len(), 3);
    assert_eq!(
        (p2["total"].clone(), p2["pagina"].clone(), p2["por_pagina"].clone()),
        (json!(7), json!(2), json!(3))
    );
    assert_eq!(p2["itens"][0]["data"], "2026-03-01");

    // Tipo desconhecido: 422.
    let (s, _) = a.pedir("direcao", "GET", &format!("{url}&tipos=inventado"), None).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn faixas_trazem_os_intervalos_por_pessoa_com_o_mesmo_recorte_de_permissao() {
    let a = ambiente();
    let (ana, v) = a.pessoa("Ana Faixas").await;
    let (_bia, _) = a.pessoa("Bia Faixas").await;
    let outro = a.ok("direcao", "POST", "/api/v1/cargos", Some(json!({ "nome": "Cargo Faixas" }))).await;
    let outro = outro["id"].as_str().unwrap().to_string();
    a.ok(
        "administrativo",
        "POST",
        &format!("/api/v1/vinculos/{v}/cargo/periodo"),
        Some(json!({ "valor": outro, "inicio": "2026-02-01", "fim": "2026-03-31" })),
    )
    .await;
    a.ok(
        "administrativo",
        "POST",
        &format!("/api/v1/vinculos/{v}/salario/periodo"),
        Some(json!({ "valor": 300_000, "inicio": "2026-02-01", "fim": "2026-02-28", "motivo": "histórico" })),
    )
    .await;
    a.ok(
        "administrativo",
        "POST",
        &format!("/api/v1/vinculos/{v}/ocorrencias"),
        Some(json!({ "tipo_id": TIPO_DOENCA, "inicio": "2026-05-04" })),
    )
    .await;

    let url = format!("/api/v1/linha-do-tempo/faixas?pessoa={ana}");
    let faixas = |p: &Value, tipo: &str| -> Vec<(String, Value, Value)> {
        p["pessoas"][0]["faixas"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["tipo"] == tipo)
            .map(|f| (f["valor"].as_str().unwrap().to_string(), f["inicio"].clone(), f["fim"].clone()))
            .collect()
    };
    let dir = a.ok("direcao", "GET", &url, None).await;
    assert_eq!(dir["pessoas"].as_array().unwrap().len(), 1, "{dir}");
    assert_eq!(dir["pessoas"][0]["pessoa"]["nome"], "Ana Faixas");
    assert_eq!(dir["pessoas"][0]["admissao"], "2026-01-05");
    assert!(dir["pessoas"][0]["desligamento"].is_null());
    // Vínculo aberto; cargo em três trechos (o do meio é o período); fim = último dia, inclusive.
    assert_eq!(faixas(&dir, "vinculo").len(), 1);
    assert_eq!(faixas(&dir, "vinculo")[0].2, Value::Null);
    assert!(dir["pessoas"][0]["equipe"].is_null(), "sem plantão, sem equipe");
    assert!(dir["pessoas"][0]["faixas"].as_array().unwrap().iter().all(|f| f["equipe"].is_null()));
    let cargos = faixas(&dir, "cargo");
    assert_eq!(cargos.len(), 3, "{dir}");
    assert_eq!(
        (cargos[1].0.as_str(), &cargos[1].1, &cargos[1].2),
        ("Cargo Faixas", &json!("2026-02-01"), &json!("2026-03-31"))
    );
    assert_eq!(cargos[2].2, Value::Null, "o último segue aberto");
    assert_eq!(
        faixas(&dir, "salario"),
        [("R$ 3000,00".to_string(), json!("2026-02-01"), json!("2026-02-28"))]
    );
    assert_eq!(
        faixas(&dir, "afastamento"),
        [("Afastamento por doença".to_string(), json!("2026-05-04"), Value::Null)],
        "sem volta: fim nulo"
    );

    // Consulta: sem o salário e sem o tipo do afastamento.
    let cons = a.ok("consulta", "GET", &url, None).await;
    assert!(faixas(&cons, "salario").is_empty(), "{cons}");
    assert_eq!(faixas(&cons, "afastamento")[0].0, "Afastamento");
    assert!(!cons.to_string().contains("doença") && !cons.to_string().contains("3000"), "{cons}");

    // Filtros: tipos, janela, departamento desconhecido e tipo inválido.
    let so = a.ok("direcao", "GET", &format!("{url}&tipos=afastamento,ferias"), None).await;
    assert_eq!(so["pessoas"][0]["faixas"].as_array().unwrap().len(), 1);
    let janela =
        a.ok("direcao", "GET", &format!("{url}&tipos=cargo&de=2026-04-01&ate=2026-04-30"), None).await;
    assert_eq!(faixas(&janela, "cargo").len(), 1, "só o trecho que toca abril");
    let fora = a.ok("direcao", "GET", &format!("{url}&tipos=salario&de=2026-04-01"), None).await;
    assert!(fora["pessoas"].as_array().unwrap().is_empty());
    let dep = a.ok("direcao", "GET", "/api/v1/linha-do-tempo/faixas?departamento=inexistente", None).await;
    assert!(dep["pessoas"].as_array().unwrap().is_empty());
    let (s, _) = a.pedir("direcao", "GET", &format!("{url}&tipos=inventado"), None).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    // Todos: por nome.
    let todos = a.ok("direcao", "GET", "/api/v1/linha-do-tempo/faixas", None).await;
    let nomes: Vec<&str> =
        todos["pessoas"].as_array().unwrap().iter().map(|p| p["pessoa"]["nome"].as_str().unwrap()).collect();
    assert_eq!(nomes, ["Ana Faixas", "Bia Faixas"]);
}
