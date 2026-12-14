//! Documentos, F1 fatia 3, pela API: "a classificar" (Consulta só envia), sugestões sem IA,
//! classificação um a um e em lote, atestado em uma requisição (idempotente, "afeta N
//! plantões"), páginas com PDF derivado, duplicatas, fora de escopo e descarte sem apagar blob,
//! falha no meio sem metadado órfão e filtros do acervo.
//! Só dados sintéticos; as imagens são geradas na hora.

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
const CATEGORIA_ASO: &str = "01a25104-d189-7009-8009-000000000009";
const CATEGORIA_CERTIFICADO: &str = "01a25104-d18d-700d-800d-00000000000d";
const TIPO_ATESTADO: &str = "01a25104-d192-7012-8012-000000000012";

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
        chave: Option<&str>,
    ) -> Resposta {
        let chave = chave.map_or_else(|| format!("chave-{}", relogio::novo_id()), str::to_string);
        let mut req = Request::builder()
            .method(metodo)
            .uri(caminho)
            .header(header::ORIGIN, ORIGEM)
            .header(header::COOKIE, self.cookie(login))
            .header("idempotency-key", chave);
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
        let r =
            self.bruto(login, metodo, caminho, corpo.map(|v| Body::from(v.to_string())), json, None).await;
        (r.status, r.json)
    }

    async fn com_chave(&self, login: &str, caminho: &str, corpo: Value, chave: &str) -> (StatusCode, Value) {
        let r =
            self.bruto(login, "POST", caminho, Some(Body::from(corpo.to_string())), true, Some(chave)).await;
        (r.status, r.json)
    }

    async fn ok(&self, login: &str, metodo: &str, caminho: &str, corpo: Option<Value>) -> Value {
        let (s, v) = self.pedir(login, metodo, caminho, corpo).await;
        assert!(s.is_success(), "{metodo} {caminho}: {s} {v}");
        v
    }

    /// Pessoa com vínculo informal desde 2026-11-02, na equipe dada (plantão 12x36) ou sem escala.
    async fn pessoa(&self, nome: &str, equipe: Option<&str>) -> (String, String) {
        let mut corpo =
            json!({ "nome": nome, "tipo": "informal", "inicio": "2026-11-02", "cargo_id": self.cargo });
        if let Some(e) = equipe {
            corpo["tipo_escala"] = json!("plantao_12x36");
            corpo["equipe_id"] = json!(e);
        }
        let c = self.ok("administrativo", "POST", "/api/v1/pessoas", Some(corpo)).await;
        (c["id"].as_str().unwrap().into(), c["vinculo_id"].as_str().unwrap().into())
    }

    /// Equipe diurna com âncora em 2026-11-02 (trabalha nos dias pares de novembro).
    async fn equipe(&self, codigo: &str) -> String {
        let e = self
            .ok(
                "direcao",
                "POST",
                "/api/v1/equipes",
                Some(json!({ "codigo": codigo, "turno": "D", "hora_inicio": "07:00", "hora_fim": "19:00", "ancora": "2026-11-02" })),
            )
            .await;
        e["id"].as_str().unwrap().into()
    }

    /// Envia os bytes por `POST /arquivos` e devolve a resposta.
    async fn enviar(&self, login: &str, bytes: Vec<u8>) -> Resposta {
        self.bruto(login, "POST", "/api/v1/arquivos", Some(Body::from(bytes)), false, None).await
    }

    async fn sha(&self, login: &str, bytes: Vec<u8>) -> String {
        let r = self.enviar(login, bytes).await;
        assert_eq!(r.status, StatusCode::CREATED, "{}", r.json);
        r.json["sha256"].as_str().unwrap().to_string()
    }

    /// Documento "a classificar" enviado por `login`: `id`.
    async fn a_classificar(&self, login: &str, corpo: Value) -> String {
        let (s, v) = self.pedir(login, "POST", "/api/v1/documentos/a-classificar", Some(corpo)).await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        v["id"].as_str().unwrap().to_string()
    }

    fn contar(&self, sql: &'static str) -> i64 {
        self.estado.banco.ler_sync(move |c| Ok(c.query_row(sql, [], |r| r.get(0))?)).unwrap()
    }
}

fn pdf(n: u32) -> Vec<u8> {
    format!("%PDF-1.4\n% arquivo sintetico {n}\n%%EOF\n").into_bytes()
}

/// PNG de uma cor só (a cor muda com `n`).
fn png(n: u8) -> Vec<u8> {
    let mut saida = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(6, 9, image::Rgb([n, 255 - n, 90]))
        .write_to(&mut saida, image::ImageFormat::Png)
        .unwrap();
    saida.into_inner()
}

fn heic() -> Vec<u8> {
    let mut b = vec![0, 0, 0, 24];
    b.extend_from_slice(b"ftypheic");
    b.extend_from_slice(&[0; 16]);
    b
}

#[tokio::test]
async fn consulta_envia_e_a_direcao_classifica_com_sugestoes() {
    let a = ambiente();
    let equipe = a.equipe("PLX").await;
    // Mesmo nome no arquivo: a que está na escala (hoje ou ontem, sempre, num 12x36) vem antes.
    let (prado, prado_vinculo) = a.pessoa("Joana Exemplo Prado", Some(&equipe)).await;
    let (lima, _) = a.pessoa("Joana Exemplo Lima", None).await;

    // A Consulta envia; não lista nem abre.
    let sha = a.sha("consulta", png(10)).await;
    let id = a
        .a_classificar(
            "consulta",
            json!({ "arquivo_sha256": sha, "nome_original": "ATESTADO_joana_exemplo.jpg", "origem": "compartilhamento",
                    "caminho_origem": "Atestados 2026", "data_sugerida": "2026-11-20", "data_sugerida_origem": "exif" }),
        )
        .await;
    for caminho in [
        "/api/v1/documentos/a-classificar".to_string(),
        "/api/v1/documentos".to_string(),
        format!("/api/v1/documentos/{id}"),
        format!("/api/v1/documentos/{id}/arquivo"),
        format!("/api/v1/documentos/{id}/sugestoes"),
    ] {
        let (s, _) = a.pedir("consulta", "GET", &caminho, None).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{caminho}");
    }

    // Fila, agrupada pela pasta; selo de backup honesto (não há backup externo).
    let fila = a.ok("direcao", "GET", "/api/v1/documentos/a-classificar", None).await;
    assert_eq!(fila["total"], 1);
    assert_eq!(fila["grupos"], json!([{ "grupo": "Atestados 2026", "total": 1 }]));
    let item = &fila["itens"][0];
    assert_eq!((item["estado"].as_str(), item["pessoa_id"].as_str()), (Some("a_classificar"), None));
    assert_eq!(item["titulo"], "ATESTADO_joana_exemplo");
    assert_eq!(item["selo_backup"]["texto"], "Salvo, ainda não protegido");
    assert_eq!(item["selo_backup"]["protegido"], false);

    // Sugestões sem IA.
    let s = a.ok("direcao", "GET", &format!("/api/v1/documentos/{id}/sugestoes"), None).await;
    let pessoas: Vec<&str> =
        s["pessoas"].as_array().unwrap().iter().map(|p| p["pessoa_id"].as_str().unwrap()).collect();
    assert_eq!(pessoas, [prado.as_str(), lima.as_str()], "{s}");
    assert_eq!(s["pessoas"][0]["escalada_recente"], true);
    assert_eq!(s["pessoas"][0]["motivo"], "nome_do_arquivo");
    assert_eq!(s["categoria"]["nome"], "Atestado");
    assert_eq!(s["data"], json!({ "data": "2026-11-20", "origem": "exif" }));
    assert_eq!(s["ocorrencias"], json!([]));

    // Atestado já lançado, sem documento, perto da data: sugerido.
    let o = a
        .ok(
            "administrativo",
            "POST",
            &format!("/api/v1/vinculos/{prado_vinculo}/ocorrencias"),
            Some(json!({ "tipo_id": TIPO_ATESTADO, "inicio": "2026-11-18", "fim": "2026-11-19" })),
        )
        .await;
    let ocorrencia = o["id"].as_str().unwrap();
    let s =
        a.ok("direcao", "GET", &format!("/api/v1/documentos/{id}/sugestoes?pessoa_id={prado}"), None).await;
    assert_eq!(s["ocorrencias"][0]["ocorrencia_id"], ocorrencia);

    // Palavra-chave editável muda a sugestão de categoria.
    let k = a
        .ok(
            "direcao",
            "POST",
            "/api/v1/documento-palavras",
            Some(json!({ "palavra": "Cardápio", "categoria_id": CATEGORIA_CERTIFICADO })),
        )
        .await;
    let (s, _) = a
        .pedir(
            "administrativo",
            "POST",
            "/api/v1/documento-palavras",
            Some(json!({ "palavra": "outra", "categoria_id": CATEGORIA_CERTIFICADO })),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, v) = a
        .pedir(
            "direcao",
            "POST",
            "/api/v1/documento-palavras",
            Some(json!({ "palavra": "cardapio", "categoria_id": CATEGORIA_CERTIFICADO })),
        )
        .await;
    assert_eq!((s, v["erro"].as_str()), (StatusCode::CONFLICT, Some("palavra_existente")));
    let sha2 = a.sha("consulta", png(11)).await;
    let outro = a
        .a_classificar("consulta", json!({ "arquivo_sha256": sha2, "nome_original": "cardapio_semana.png" }))
        .await;
    let s = a.ok("direcao", "GET", &format!("/api/v1/documentos/{outro}/sugestoes"), None).await;
    assert_eq!(s["categoria"]["palavra"], "cardapio");
    assert_eq!(s["pessoas"], json!([]));
    assert_eq!(s["data"]["origem"], "envio");
    a.ok("direcao", "DELETE", &format!("/api/v1/documento-palavras/{}", k["id"].as_str().unwrap()), None)
        .await;

    // Classificar, ligando ao atestado: vira ativo, sai da fila.
    let c = a
        .ok(
            "administrativo",
            "POST",
            &format!("/api/v1/documentos/{id}/classificar"),
            Some(json!({ "pessoa_id": prado, "categoria_id": "01a25104-d190-7010-8010-000000000010", "data_referencia": "2026-11-18",
                         "ligacao": { "tipo": "ocorrencia", "ocorrencia_id": ocorrencia }, "versao": 1 })),
        )
        .await;
    let d = &c["documento"];
    assert_eq!((d["estado"].as_str(), d["pessoa_id"].as_str()), (Some("ativo"), Some(prado.as_str())));
    assert_eq!(d["classe_sensibilidade"], "saude");
    assert_eq!(d["ligacoes"][0]["alvo_id"], ocorrencia);
    let (s, v) = a
        .pedir(
            "administrativo",
            "POST",
            &format!("/api/v1/documentos/{id}/classificar"),
            Some(json!({ "pessoa_id": prado, "categoria_id": CATEGORIA_CERTIFICADO, "versao": 2 })),
        )
        .await;
    assert_eq!((s, v["erro"].as_str()), (StatusCode::CONFLICT, Some("nao_esta_a_classificar")));
    let s = a
        .ok("direcao", "GET", &format!("/api/v1/documentos/{outro}/sugestoes?pessoa_id={prado}"), None)
        .await;
    assert_eq!(s["ocorrencias"], json!([]), "o atestado já tem documento");
    let fila = a.ok("direcao", "GET", "/api/v1/documentos/a-classificar", None).await;
    assert_eq!(fila["total"], 1);
    assert_eq!(
        a.contar(
            "SELECT count(*) FROM auditoria WHERE entidade = 'documento' AND depois LIKE '%classificacao%'"
        ),
        1
    );

    // Classificar criando a ocorrência fora do vínculo: recusado com mensagem clara, sem mudar nada.
    let (s, v) = a
        .pedir(
            "administrativo",
            "POST",
            &format!("/api/v1/documentos/{outro}/classificar"),
            Some(json!({ "pessoa_id": lima, "categoria_id": CATEGORIA_CERTIFICADO, "versao": 1,
                         "ligacao": { "tipo": "nova_ocorrencia", "tipo_id": TIPO_ATESTADO, "inicio": "2026-10-01" } })),
        )
        .await;
    assert_eq!((s, v["erro"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("sem_vinculo_ativo")));
    assert!(v["mensagem"].as_str().unwrap().contains("01/10/2026"), "{v}");
    let d = a.ok("direcao", "GET", &format!("/api/v1/documentos/{outro}"), None).await;
    assert_eq!(d["estado"], "a_classificar");
}

#[tokio::test]
async fn atestado_em_uma_requisicao_idempotente_com_paginas_e_plantoes() {
    let a = ambiente();
    let equipe = a.equipe("PLY").await;
    let (p, _) = a.pessoa("Rita Exemplo", Some(&equipe)).await;
    let (p1, p2) = (a.sha("administrativo", png(20)).await, a.sha("administrativo", png(21)).await);
    let corpo = json!({ "pessoa_id": p, "inicio": "2026-11-10", "fim": "2026-11-13",
                        "arquivos": [{ "sha256": p1, "nome_original": "frente.png" }, { "sha256": p2, "nome_original": "verso.png" }] });

    let (s, r) = a.com_chave("administrativo", "/api/v1/atestados", corpo.clone(), "atestado-rita-1").await;
    assert_eq!(s, StatusCode::CREATED, "{r}");
    // Equipe com âncora em 02/11: dias 10 e 12 são plantão; nada de VA/VT/folha.
    assert_eq!(r["afeta"]["n"], 2);
    let datas: Vec<&str> =
        r["afeta"]["dias"].as_array().unwrap().iter().map(|d| d["data"].as_str().unwrap()).collect();
    assert_eq!(datas, ["2026-11-10", "2026-11-12"]);
    assert_eq!(r["afeta"]["dias"][0]["tipo"], "plantao");
    assert_eq!(r["afeta"]["dias"][0]["equipe_codigo"], "PLY");

    // Mesma chave: mesma resposta, nada duplicado.
    let (s, r2) = a.com_chave("administrativo", "/api/v1/atestados", corpo.clone(), "atestado-rita-1").await;
    assert_eq!((s, &r2), (StatusCode::CREATED, &r));
    assert_eq!(a.contar("SELECT count(*) FROM documento"), 1);
    assert_eq!(a.contar("SELECT count(*) FROM ocorrencia"), 1);
    let mut outro = corpo.clone();
    outro["fim"] = json!("2026-11-14");
    let (s, v) = a.com_chave("administrativo", "/api/v1/atestados", outro, "atestado-rita-1").await;
    assert_eq!((s, v["erro"].as_str()), (StatusCode::CONFLICT, Some("chave_reutilizada")));

    // Documento: duas páginas originais, PDF derivado como arquivo da versão.
    let doc = r["documento_id"].as_str().unwrap();
    let d = a.ok("direcao", "GET", &format!("/api/v1/documentos/{doc}"), None).await;
    assert_eq!(d["titulo"], "Atestado de 10/11/2026 a 13/11/2026");
    assert_eq!(d["categoria_nome"], "Atestado");
    assert_eq!(d["pdf_derivado"], "gerado");
    assert_eq!(d["paginas"].as_array().unwrap().len(), 2);
    assert_eq!(d["versoes"][0]["derivado"], true);
    assert_eq!(d["versoes"][0]["mime"], "application/pdf");
    assert_eq!(d["ligacoes"][0]["alvo_id"], r["ocorrencia_id"]);
    let arq =
        a.bruto("direcao", "GET", &format!("/api/v1/documentos/{doc}/arquivo"), None, false, None).await;
    assert!(arq.bytes.starts_with(b"%PDF-"));
    let pag = a
        .bruto("direcao", "GET", &format!("/api/v1/documentos/{doc}/paginas/2/arquivo"), None, false, None)
        .await;
    assert_eq!((pag.status, pag.tipo.as_deref()), (StatusCode::OK, Some("image/png")));
    assert_eq!(pag.bytes, png(21), "a foto original fica intacta");
    let (s, _) =
        a.pedir("direcao", "GET", &format!("/api/v1/documentos/{doc}/paginas/3/arquivo"), None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(
        a.contar(
            "SELECT count(*) FROM acesso_sensivel WHERE tipo = 'documento' AND alvo LIKE '%\"pagina\":2%'"
        ),
        1
    );

    // Pessoa sem vínculo ativo na data: mensagem clara e nada gravado (a reserva continua).
    let p3 = a.sha("administrativo", png(22)).await;
    let (s, v) = a
        .pedir(
            "administrativo",
            "POST",
            "/api/v1/atestados",
            Some(json!({ "pessoa_id": p, "inicio": "2026-10-01", "arquivos": [{ "sha256": p3 }] })),
        )
        .await;
    assert_eq!((s, v["erro"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("sem_vinculo_ativo")));
    assert!(
        v["mensagem"].as_str().unwrap().contains("Rita Exemplo não tem vínculo ativo em 01/10/2026"),
        "{v}"
    );
    assert_eq!(a.contar("SELECT count(*) FROM documento"), 1);
    assert_eq!(a.contar("SELECT count(*) FROM ocorrencia"), 1);
    let (s, v) = a
        .pedir(
            "administrativo",
            "POST",
            "/api/v1/atestados",
            Some(json!({ "pessoa_id": p, "inicio": "2026-11-20", "arquivos": [{ "sha256": p3 }] })),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["afeta"]["n"], 1, "um dia só, que é de plantão");

    // Foto HEIC: o documento existe, sem PDF derivado.
    let h = a.sha("administrativo", heic()).await;
    let p4 = a.sha("administrativo", png(23)).await;
    let v = a
        .ok("administrativo", "POST", "/api/v1/atestados", Some(json!({ "pessoa_id": p, "inicio": "2026-11-24", "arquivos": [{ "sha256": p4 }, { "sha256": h }] })))
        .await;
    let d = a
        .ok("direcao", "GET", &format!("/api/v1/documentos/{}", v["documento_id"].as_str().unwrap()), None)
        .await;
    assert_eq!(d["pdf_derivado"], "indisponivel");
    assert_eq!(
        (d["versoes"][0]["derivado"].as_bool(), d["versoes"][0]["mime"].as_str()),
        (Some(false), Some("image/png"))
    );
    assert_eq!(d["paginas"][1]["mime"], "image/heic");

    // O mesmo arquivo de novo: a resposta aponta o atestado que já o tem.
    let r = a.enviar("administrativo", png(20)).await;
    assert_eq!(r.json["duplicata_de"][0]["documento_id"], doc);
}

#[tokio::test]
async fn duplicata_fora_de_escopo_e_descarte_nunca_apagam_o_blob() {
    let a = ambiente();
    let (p, _) = a.pessoa("Tais Exemplo", None).await;
    let sha = a.sha("administrativo", pdf(1)).await;
    let original = a
        .ok("administrativo", "POST", &format!("/api/v1/pessoas/{p}/documentos"), Some(json!({ "categoria_id": CATEGORIA_CERTIFICADO, "titulo": "Certificado", "arquivo_sha256": sha })))
        .await["id"]
        .as_str()
        .unwrap()
        .to_string();

    // Mesmo arquivo: o envio aponta o original (só para quem vê documentos).
    let r = a.enviar("administrativo", pdf(1)).await;
    assert_eq!(r.json["duplicata_de"][0]["documento_id"], original);
    assert_eq!(r.json["duplicata_de"][0]["pessoa_id"], p.as_str());
    let (s, v) = a
        .pedir(
            "administrativo",
            "POST",
            "/api/v1/documentos/a-classificar",
            Some(json!({ "arquivo_sha256": sha })),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED);
    assert_eq!(v["duplicata_de"][0]["documento_id"], original);
    let dup = v["id"].as_str().unwrap().to_string();

    // "Manter mesmo assim".
    let d = a
        .ok(
            "administrativo",
            "POST",
            &format!("/api/v1/documentos/{dup}/manter-duplicata"),
            Some(json!({ "versao": 1 })),
        )
        .await;
    assert_eq!((d["duplicata_mantida"].as_bool(), &d["duplicata_de"]), (Some(true), &json!([])));

    // "Descartar este".
    a.enviar("administrativo", pdf(1)).await;
    let dup2 = a.a_classificar("administrativo", json!({ "arquivo_sha256": sha })).await;
    let d = a
        .ok(
            "administrativo",
            "POST",
            &format!("/api/v1/documentos/{dup2}/descartar-duplicata"),
            Some(json!({ "versao": 1 })),
        )
        .await;
    assert_eq!(
        (d["estado"].as_str(), d["descarte"]["tipo"].as_str()),
        (Some("descartado"), Some("duplicata"))
    );
    assert!(a.estado.blobs.existe(&sha), "o arquivo continua no armazém");
    let unico = a
        .a_classificar("administrativo", json!({ "arquivo_sha256": a.sha("administrativo", pdf(2)).await }))
        .await;
    let (s, v) = a
        .pedir(
            "administrativo",
            "POST",
            &format!("/api/v1/documentos/{unico}/descartar-duplicata"),
            Some(json!({ "versao": 1 })),
        )
        .await;
    assert_eq!((s, v["erro"].as_str()), (StatusCode::CONFLICT, Some("nao_e_duplicata")));

    // Fora de escopo: sai da fila, fica no acervo com o estado próprio.
    let d = a
        .ok(
            "administrativo",
            "POST",
            &format!("/api/v1/documentos/{unico}/fora-de-escopo"),
            Some(json!({ "versao": 1 })),
        )
        .await;
    assert_eq!(d["estado"], "fora_de_escopo");
    let fila = a.ok("direcao", "GET", "/api/v1/documentos/a-classificar", None).await;
    let na_fila: Vec<&str> =
        fila["itens"].as_array().unwrap().iter().map(|d| d["id"].as_str().unwrap()).collect();
    assert_eq!(na_fila, [dup.as_str()]);
    let ac = a.ok("direcao", "GET", "/api/v1/documentos?estado=fora_de_escopo", None).await;
    assert_eq!((ac["total"].as_i64(), ac["itens"][0]["id"].as_str()), (Some(1), Some(unico.as_str())));
    let ac = a.ok("direcao", "GET", "/api/v1/documentos?estado=descartado", None).await;
    assert_eq!(ac["itens"][0]["id"], dup2.as_str());

    // Descarte: só a Direção, com motivo; nada sai do armazém.
    let blobs_antes = a.contar("SELECT count(*) FROM blob");
    let (s, _) = a
        .pedir(
            "administrativo",
            "POST",
            &format!("/api/v1/documentos/{original}/descartar"),
            Some(json!({ "motivo": "enviado por engano", "versao": 1 })),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = a
        .pedir(
            "direcao",
            "POST",
            &format!("/api/v1/documentos/{original}/descartar"),
            Some(json!({ "motivo": " ", "versao": 1 })),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let d = a
        .ok(
            "direcao",
            "POST",
            &format!("/api/v1/documentos/{original}/descartar"),
            Some(json!({ "motivo": "enviado por engano", "versao": 1 })),
        )
        .await;
    assert_eq!(
        (d["estado"].as_str(), d["descarte"]["motivo"].as_str()),
        (Some("descartado"), Some("enviado por engano"))
    );
    assert_eq!(a.contar("SELECT count(*) FROM blob"), blobs_antes);
    assert!(a.estado.blobs.existe(&sha));
    let (s, v) = a
        .pedir(
            "direcao",
            "PATCH",
            &format!("/api/v1/documentos/{original}"),
            Some(json!({ "titulo": "Outro", "versao": 2 })),
        )
        .await;
    assert_eq!((s, v["erro"].as_str()), (StatusCode::CONFLICT, Some("documento_descartado")));
}

#[tokio::test]
async fn falha_no_meio_nao_deixa_metadado_apontando_para_blob_ausente() {
    let a = ambiente();
    let (p1, p2) = (a.sha("administrativo", png(30)).await, a.sha("administrativo", png(31)).await);
    std::fs::remove_file(a.estado.blobs.caminho(&p2).unwrap()).unwrap();
    let (s, v) = a
        .pedir(
            "administrativo",
            "POST",
            "/api/v1/documentos/a-classificar",
            Some(json!({ "arquivo_sha256": p1, "mais_paginas": [{ "sha256": p2 }] })),
        )
        .await;
    assert_eq!((s, v["erro"].as_str()), (StatusCode::CONFLICT, Some("arquivo_nao_enviado")));
    for tabela in [
        "SELECT count(*) FROM documento",
        "SELECT count(*) FROM documento_versao",
        "SELECT count(*) FROM documento_pagina",
    ] {
        assert_eq!(a.contar(tabela), 0, "{tabela}");
    }

    // PDF não é página de outro documento.
    let doc = a.sha("administrativo", pdf(3)).await;
    let (s, v) = a
        .pedir(
            "administrativo",
            "POST",
            "/api/v1/documentos/a-classificar",
            Some(json!({ "arquivo_sha256": p1, "mais_paginas": [{ "sha256": doc }] })),
        )
        .await;
    assert_eq!((s, v["erro"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("pagina_nao_imagem")));
    assert_eq!(a.contar("SELECT count(*) FROM documento"), 0);
}

#[tokio::test]
async fn aplicar_a_selecionados_com_item_invalido_e_filtros_do_acervo() {
    let a = ambiente();
    let (p, _) = a.pessoa("Vera Exemplo", None).await;
    let mut ids = Vec::new();
    for n in 0..4 {
        let sha = a.sha("consulta", pdf(10 + n)).await;
        ids.push(
            a.a_classificar(
                "consulta",
                json!({ "arquivo_sha256": sha, "nome_original": format!("enviado_{n}.pdf") }),
            )
            .await,
        );
    }
    a.ok(
        "administrativo",
        "POST",
        &format!("/api/v1/documentos/{}/fora-de-escopo", ids[2]),
        Some(json!({ "versao": 1 })),
    )
    .await;

    // Só a pessoa: continuam "a classificar" (sem categoria).
    let r = a
        .ok(
            "administrativo",
            "POST",
            "/api/v1/documentos/a-classificar/aplicar",
            Some(json!({ "ids": [ids[3]], "pessoa_id": p })),
        )
        .await;
    let lote = r[0]["lote_id"].clone();
    assert!(lote.is_string(), "{r}");
    assert_eq!(
        r,
        json!([{ "id": ids[3], "ok": true, "estado": "a_classificar", "erro": null, "lote_id": lote }])
    );

    // Pessoa e categoria: um item fora da fila e um inexistente não desfazem os outros.
    let r = a
        .ok(
            "administrativo",
            "POST",
            "/api/v1/documentos/a-classificar/aplicar",
            Some(json!({ "ids": [ids[0], ids[1], ids[2], "inexistente"], "pessoa_id": p, "categoria_id": CATEGORIA_CERTIFICADO })),
        )
        .await;
    let ok: Vec<(bool, Option<&str>)> =
        r.as_array().unwrap().iter().map(|i| (i["ok"].as_bool().unwrap(), i["estado"].as_str())).collect();
    assert_eq!(ok, [(true, Some("ativo")), (true, Some("ativo")), (false, None), (false, None)], "{r}");
    assert!(r[2]["erro"].as_str().unwrap().contains("já foi classificado ou descartado"), "{r}");
    assert_eq!(r[3]["erro"], "documento inexistente");

    // Categoria que exige validade não entra em lote.
    let r = a
        .ok(
            "administrativo",
            "POST",
            "/api/v1/documentos/a-classificar/aplicar",
            Some(json!({ "ids": [ids[3]], "categoria_id": CATEGORIA_ASO })),
        )
        .await;
    assert_eq!(r[0]["ok"], false);
    assert!(r[0]["erro"].as_str().unwrap().contains("exige a data de validade"), "{r}");
    let (s, _) = a
        .pedir(
            "administrativo",
            "POST",
            "/api/v1/documentos/a-classificar/aplicar",
            Some(json!({ "ids": [ids[3]] })),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    // Acervo: filtros e busca pelo nome original (sem acento nem caixa).
    let ac = a
        .ok("direcao", "GET", &format!("/api/v1/documentos?categoria_id={CATEGORIA_CERTIFICADO}"), None)
        .await;
    assert_eq!(ac["total"], 2);
    assert_eq!(ac["itens"][0]["pessoa_nome"], "Vera Exemplo");
    let ac = a.ok("direcao", "GET", "/api/v1/documentos?busca=ENVIADO_1", None).await;
    assert_eq!((ac["total"].as_i64(), ac["itens"][0]["id"].as_str()), (Some(1), Some(ids[1].as_str())));
    let ac = a.ok("direcao", "GET", "/api/v1/documentos?situacao=desligado", None).await;
    assert_eq!(ac["total"], 0);
    let ac = a
        .ok(
            "direcao",
            "GET",
            &format!("/api/v1/documentos?situacao=ativo&validade=sem_validade&origem=upload&pessoa_id={p}"),
            None,
        )
        .await;
    assert_eq!(ac["total"], 2);
    let ac = a.ok("direcao", "GET", "/api/v1/documentos?validade=vencido", None).await;
    assert_eq!(ac["total"], 0);
    let ac = a.ok("direcao", "GET", "/api/v1/documentos?limite=1", None).await;
    assert_eq!((ac["itens"].as_array().unwrap().len(), ac["proximo_cursor"].as_u64()), (1, Some(1)));
    let ac = a.ok("direcao", "GET", "/api/v1/documentos?limite=1&cursor=1", None).await;
    assert_eq!(ac["proximo_cursor"], Value::Null);
    let (s, _) = a.pedir("direcao", "GET", "/api/v1/documentos?de=31-12-2026", None).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}
