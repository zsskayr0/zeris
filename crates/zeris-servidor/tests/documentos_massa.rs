//! Importação de pasta de documentos, classificação em massa com desfazer e cruzamento com as
//! ocorrências (F4, fatia 1). Árvore de arquivos e pessoas fictícias.

use std::path::Path;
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
use zeris_servidor::importacao_documentos::{self, Relatorio};
use zeris_servidor::{auth, cadastros, contas, migracoes, relogio};

const ORIGEM: &str = "http://127.0.0.1:8480";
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

    async fn ocorrencia(&self, corpo: Value) {
        self.ok("administrativo", "POST", "/api/v1/ocorrencias", Some(corpo)).await;
    }

    fn contar(&self, sql: &'static str) -> i64 {
        self.estado.banco.ler_sync(move |c| Ok(c.query_row(sql, [], |r| r.get(0))?)).unwrap()
    }

    fn importar(&self, pasta: &Path, simular: bool) -> Relatorio {
        let blobs = self.estado.blobs.clone();
        self.estado
            .banco
            .com_conexao_escrita(|c| importacao_documentos::importar(c, &blobs, pasta, "direcao", simular))
            .unwrap()
    }
}

fn gravar(raiz: &Path, caminho: &str, conteudo: &[u8]) {
    let destino = raiz.join(caminho);
    std::fs::create_dir_all(destino.parent().unwrap()).unwrap();
    std::fs::write(destino, conteudo).unwrap();
}

/// Árvore fictícia: uma pasta por funcionário, com um repetido e três que ficam de fora.
fn arvore() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    gravar(r, "Ana Documento Exemplo/atestado medico.pdf", b"%PDF-1.4 atestado ficticio da Ana");
    gravar(r, "Ana Documento Exemplo/copia do atestado.pdf", b"%PDF-1.4 atestado ficticio da Ana");
    gravar(r, "Ana Documento Exemplo/Pessoais/RG frente.jpg", &[0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3]);
    gravar(r, "02 - Bruno Documento/contrato assinado.pdf", b"%PDF-1.4 contrato ficticio");
    gravar(r, "Sem Dono/arquivo.pdf", b"%PDF-1.4 sem dono ficticio");
    gravar(r, "02 - Bruno Documento/anotacoes.txt", b"texto");
    gravar(r, "02 - Bruno Documento/vazio.pdf", b"");
    gravar(r, "desktop.ini", b"[x]");
    d
}

#[tokio::test]
async fn importar_sem_duplicar_simular_classificar_em_massa_e_desfazer() {
    let a = ambiente();
    let (ana, _) = a.pessoa("Ana Documento Exemplo").await;
    a.pessoa("Bruno Documento Exemplo").await;
    let pasta = arvore();

    let s = a.importar(pasta.path(), true);
    assert_eq!((s.novos, s.ja_existiam, s.ignorados.len()), (4, 1, 3), "{s:?}");
    assert_eq!(s.lote_id, None);
    assert_eq!(a.contar("SELECT count(*) FROM documento"), 0);
    assert_eq!(a.contar("SELECT count(*) FROM blob"), 0);
    assert!(a.estado.blobs.listar().unwrap().is_empty(), "a simulação não grava arquivo");

    let r = a.importar(pasta.path(), false);
    assert_eq!((r.novos, r.ja_existiam, r.ignorados.len()), (4, 1, 3), "{r:?}");
    let sugeridas: Vec<(Option<&str>, usize)> =
        r.por_pessoa.iter().map(|p| (p.pessoa.as_deref(), p.quantidade)).collect();
    assert_eq!(
        sugeridas,
        [(None, 1), (Some("Ana Documento Exemplo"), 2), (Some("Bruno Documento Exemplo"), 1)]
    );
    assert_eq!(
        a.contar("SELECT count(*) FROM documento WHERE estado = 'a_classificar' AND pessoa_id IS NULL"),
        4
    );
    assert_eq!(a.contar("SELECT count(*) FROM auditoria WHERE entidade = 'documento' AND origem = 'cli'"), 4);
    let de_novo = a.importar(pasta.path(), false);
    assert_eq!((de_novo.novos, de_novo.ja_existiam, de_novo.lote_id), (0, 5, None));
    assert!(pasta.path().join("desktop.ini").exists(), "a origem não é tocada");

    let l = a.ok("administrativo", "GET", "/api/v1/documentos/importacoes", None).await;
    assert_eq!(l.as_array().unwrap().len(), 1, "{l}");
    assert_eq!(
        (l[0]["novos"].clone(), l[0]["a_classificar"].clone(), l[0]["classificados"].clone()),
        (json!(4), json!(4), json!(0))
    );
    assert_eq!(l[0]["por_pessoa"][0], json!({ "pessoa": null, "quantidade": 1 }), "{l}");
    assert_eq!(l[0]["por_pessoa"][1], json!({ "pessoa": "Ana Documento Exemplo", "quantidade": 2 }));
    // A importação de ocorrências não enxerga o lote da pasta.
    assert_eq!(a.ok("direcao", "GET", "/api/v1/importacoes", None).await, json!([]));

    // Prévia de uma pasta: nada muda.
    let url = "/api/v1/documentos/a-classificar/sugestoes-da-pasta?grupo=Ana%20Documento%20Exemplo";
    let p = a.ok("administrativo", "GET", url, None).await;
    let itens = p["itens"].as_array().unwrap();
    assert_eq!(itens.len(), 1, "{p}");
    assert_eq!(
        (itens[0]["pessoa_nome"].clone(), itens[0]["categoria_nome"].clone(), itens[0]["fica"].clone()),
        (json!("Ana Documento Exemplo"), json!("Atestado"), json!("ativo"))
    );
    assert_eq!(a.contar("SELECT count(*) FROM documento WHERE estado = 'ativo'"), 0);

    let aceite = json!({ "itens": [{ "id": itens[0]["id"], "versao": itens[0]["versao"] }] });
    let aceitar = "/api/v1/documentos/a-classificar/aceitar-sugestoes";
    let r = a.ok("administrativo", "POST", aceitar, Some(aceite.clone())).await;
    assert_eq!((r[0]["ok"].clone(), r[0]["estado"].clone()), (json!(true), json!("ativo")), "{r}");
    let desfazer = format!("/api/v1/documentos/lotes/{}/desfazer", r[0]["lote_id"].as_str().unwrap());
    let d = a.ok("administrativo", "POST", &desfazer, None).await;
    assert_eq!(d["revertidos"], 1);
    assert_eq!(
        a.contar("SELECT count(*) FROM documento WHERE estado = 'a_classificar' AND pessoa_id IS NULL"),
        4
    );
    let (s, v) = a.pedir("administrativo", "POST", &desfazer, None).await;
    assert_eq!((s, v["erro"].clone()), (StatusCode::CONFLICT, json!("lote_ja_desfeito")));

    // Em massa: a mesma pessoa em todos; um mudado depois impede o desfazer.
    let fila = a.ok("direcao", "GET", "/api/v1/documentos/a-classificar", None).await;
    assert_eq!(fila["grupos"].as_array().unwrap().len(), 4, "{fila}");
    let ids: Vec<Value> = fila["itens"].as_array().unwrap().iter().map(|d| d["id"].clone()).collect();
    let aplicar = "/api/v1/documentos/a-classificar/aplicar";
    let r = a.ok("direcao", "POST", aplicar, Some(json!({ "ids": ids, "pessoa_id": ana }))).await;
    let lote = r[0]["lote_id"].clone();
    assert!(r.as_array().unwrap().iter().all(|i| i["ok"] == true && i["lote_id"] == lote), "{r}");
    let outra = a.ok("direcao", "POST", aplicar, Some(json!({ "ids": [ids[0]], "pessoa_id": ana }))).await;
    let desfazer = format!("/api/v1/documentos/lotes/{}/desfazer", lote.as_str().unwrap());
    let (s, v) = a.pedir("direcao", "POST", &desfazer, None).await;
    assert_eq!((s, v["erro"].clone()), (StatusCode::CONFLICT, json!("lote_editado_depois")));
    let segundo = format!("/api/v1/documentos/lotes/{}/desfazer", outra[0]["lote_id"].as_str().unwrap());
    a.ok("direcao", "POST", &segundo, None).await;

    for (metodo, caminho) in [("GET", url), ("GET", "/api/v1/documentos/importacoes")] {
        let (s, _) = a.pedir("consulta", metodo, caminho, None).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{caminho}");
    }
}

#[tokio::test]
async fn cruzamento_de_atestados() {
    let a = ambiente();
    let (ana, _) = a.pessoa("Ana Documento Exemplo").await;
    let (bruno, _) = a.pessoa("Bruno Documento Exemplo").await;
    let pasta = arvore();
    a.importar(pasta.path(), false);
    let url = "/api/v1/documentos/a-classificar/sugestoes-da-pasta?grupo=Ana%20Documento%20Exemplo";
    let p = a.ok("direcao", "GET", url, None).await;
    let doc = p["itens"][0]["id"].clone();
    a.ok(
        "direcao",
        "POST",
        "/api/v1/documentos/a-classificar/aceitar-sugestoes",
        Some(json!({ "itens": [{ "id": doc, "versao": p["itens"][0]["versao"] }] })),
    )
    .await;

    // A data do documento é a do arquivo (hoje).
    let hoje = relogio::hoje();
    let dia = |d: time::Date| zeris_dominio::formatar_data(d);
    let x = a.ok("direcao", "GET", "/api/v1/documentos/cruzamento", None).await;
    assert_eq!((x["total_documentos"].clone(), x["total_ocorrencias"].clone()), (json!(1), json!(0)), "{x}");
    assert_eq!(x["documentos"][0]["documento_id"], doc);

    // Uma ocorrência longe e de outra pessoa não cobre o documento.
    let longe = dia(hoje - time::Duration::days(60));
    a.ocorrencia(json!({ "pessoa_id": ana, "tipo_id": ATESTADO, "inicio": longe })).await;
    a.ocorrencia(json!({ "pessoa_id": bruno, "tipo_id": ATESTADO, "inicio": dia(hoje) })).await;
    let x = a.ok("direcao", "GET", "/api/v1/documentos/cruzamento", None).await;
    assert_eq!((x["total_documentos"].clone(), x["total_ocorrencias"].clone()), (json!(1), json!(2)), "{x}");

    let base = "/api/v1/documentos/cruzamento?lado=ocorrencias&limite=1";
    let x = a.ok("direcao", "GET", base, None).await;
    assert_eq!(x["ocorrencias"][0]["nome"], "Bruno Documento Exemplo", "{x}");
    let cursor = x["proximo_cursor"].as_str().unwrap();
    let y = a.ok("direcao", "GET", &format!("{base}&cursor={cursor}"), None).await;
    assert_eq!(y["ocorrencias"][0]["nome"], "Ana Documento Exemplo", "{y}");
    assert_eq!(y["proximo_cursor"], Value::Null);
    assert_eq!(y["ocorrencias"][0]["documentos_proximos"], json!([]));

    // Criada a ocorrência no período, o documento sai da lista e vira candidato a anexar.
    a.ocorrencia(json!({ "pessoa_id": ana, "tipo_id": ATESTADO, "inicio": dia(hoje) })).await;
    let x = a.ok("direcao", "GET", "/api/v1/documentos/cruzamento", None).await;
    assert_eq!(x["total_documentos"], 0, "{x}");
    let x = a.ok("direcao", "GET", "/api/v1/documentos/cruzamento?lado=ocorrencias", None).await;
    let da_ana = x["ocorrencias"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["nome"] == "Ana Documento Exemplo" && o["inicio"] == json!(dia(hoje)))
        .unwrap();
    assert_eq!(da_ana["documentos_proximos"][0]["documento_id"], doc, "{x}");

    let (s, _) = a.pedir("consulta", "GET", "/api/v1/documentos/cruzamento", None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}
