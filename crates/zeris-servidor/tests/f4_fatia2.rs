//! F4, fatia 2: o fechamento aprovado no extrato (D41), o ZIP dos atestados (D42) e a
//! competência em paralelo (D43). Só pessoas fictícias; a planilha é gerada aqui.

use std::io::{Cursor, Read};
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use rust_xlsxwriter::Workbook;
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
    async fn bruto(
        &self,
        login: &str,
        metodo: &str,
        caminho: &str,
        corpo: Vec<u8>,
        json: bool,
    ) -> (StatusCode, Vec<u8>) {
        let dono = login.to_string();
        let sessao = self
            .estado
            .banco
            .escrever_sync(move |tx| {
                let id = contas::usuario_por_login(tx, &dono)?;
                auth::abrir_sessao(tx, &id, "teste", Duration::from_secs(3600))
            })
            .unwrap();
        let mut req = Request::builder()
            .method(metodo)
            .uri(caminho)
            .header(header::ORIGIN, ORIGEM)
            .header(header::COOKIE, format!("zeris_sessao={}", sessao.token))
            .header("idempotency-key", format!("chave-{}", relogio::novo_id()));
        if !corpo.is_empty() {
            let tipo = if json { "application/json" } else { "application/octet-stream" };
            req = req.header(header::CONTENT_TYPE, tipo);
        }
        let req = req.body(Body::from(corpo)).unwrap();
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
        let corpo = corpo.map(|v| v.to_string().into_bytes()).unwrap_or_default();
        let (s, b) = self.bruto(login, metodo, caminho, corpo, true).await;
        (s, serde_json::from_slice(&b).unwrap_or(Value::Null))
    }

    async fn ok(&self, metodo: &str, caminho: &str, corpo: Option<Value>) -> Value {
        let (s, v) = self.pedir("direcao", metodo, caminho, corpo).await;
        assert!(s.is_success(), "{metodo} {caminho}: {s} {v}");
        v
    }

    async fn pessoa(&self, nome: &str, matricula: i64, equipe: &str) -> String {
        let corpo = json!({ "nome": nome, "tipo": "clt", "inicio": "2026-01-05", "cargo_id": self.cargo,
                            "matricula": matricula, "tipo_escala": "plantao_12x36", "equipe_id": equipe });
        self.ok("POST", "/api/v1/pessoas", Some(corpo)).await["id"].as_str().unwrap().into()
    }

    async fn equipe(&self) -> String {
        let corpo = json!({ "codigo": "PLD", "turno": "D", "hora_inicio": "07:00", "hora_fim": "19:00",
                            "ancora": "2026-01-06" });
        self.ok("POST", "/api/v1/equipes", Some(corpo)).await["id"].as_str().unwrap().into()
    }

    async fn recebe_va_e_vt(&self, pessoa: &str) -> String {
        let perfil = self.ok("GET", &format!("/api/v1/pessoas/{pessoa}"), None).await;
        let v = &perfil["vinculos"][0];
        let id = v["id"].as_str().unwrap().to_string();
        let corpo = json!({ "valor": { "va": true, "vt": true, "vt_passagens_dia": 2, "adiantamento": false },
                            "a_partir_de": "2026-02-01", "tipo": "mudanca",
                            "versao": v["versoes"]["elegibilidade"] });
        self.ok("POST", &format!("/api/v1/vinculos/{id}/elegibilidade"), Some(corpo)).await;
        id
    }

    async fn parametros(&self) {
        for (chave, valor) in [("va_dia", 2000), ("vt_dia", 1020)] {
            let corpo = json!({ "valor": valor, "a_partir_de": "2026-11-01" });
            self.ok("PUT", &format!("/api/v1/parametros/{chave}"), Some(corpo)).await;
        }
    }

    async fn enviar_arquivo(&self, bytes: Vec<u8>) -> String {
        let (s, b) = self.bruto("direcao", "POST", "/api/v1/arquivos", bytes, false).await;
        assert!(s.is_success(), "{s} {}", String::from_utf8_lossy(&b));
        serde_json::from_slice::<Value>(&b).unwrap()["sha256"].as_str().unwrap().into()
    }
}

fn lancamentos<'a>(extrato: &'a Value, competencia: &str) -> Vec<&'a Value> {
    extrato["competencias"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["competencia"] == competencia)
        .flat_map(|c| c["lancamentos"].as_array().unwrap())
        .collect()
}

fn soma(linhas: &[&Value], natureza: &str) -> i64 {
    linhas.iter().filter(|l| l["natureza"] == natureza).map(|l| l["valor_centavos"].as_i64().unwrap()).sum()
}

#[tokio::test]
async fn fechamento_aprovado_vai_para_o_extrato_e_nao_volta_como_depositado() {
    let a = ambiente();
    a.parametros().await;
    let equipe = a.equipe().await;
    let pessoa = a.pessoa("Ana Extrato Exemplo", 7, &equipe).await;
    a.recebe_va_e_vt(&pessoa).await;
    a.ok("POST", "/api/v1/apuracoes/2026-12/calcular", None).await;
    let antes = a.ok("GET", "/api/v1/apuracoes/2026-12", None).await;
    let va = antes["linhas"][0]["va"]["valor_final"].as_i64().unwrap();
    let vt = antes["linhas"][0]["vt"]["valor_final"].as_i64().unwrap();
    let extrato = format!("/api/v1/pessoas/{pessoa}/extrato");
    assert!(lancamentos(&a.ok("GET", &extrato, None).await, "2026-12").is_empty(), "rascunho não grava");

    a.ok("POST", "/api/v1/fechamentos/2026-12/aprovar", None).await;
    let e = a.ok("GET", &extrato, None).await;
    let linhas = lancamentos(&e, "2026-12");
    assert_eq!(linhas.len(), 2, "{e}");
    assert_eq!((soma(&linhas, "credito_va"), soma(&linhas, "credito_vt")), (va, vt));
    for l in &linhas {
        assert_eq!((l["do_fechamento"].clone(), l["fechamento_versao"].clone()), (json!(true), json!(1)));
        assert_eq!(l["item"]["valor_final"], l["valor_centavos"], "como chegou: {l}");
        assert!(!l["item"]["memoria"]["linhas"].as_array().unwrap().is_empty());
    }
    // Não se estorna à mão, e não conta como depósito na ficha.
    let id = linhas[0]["id"].as_str().unwrap();
    let (s, v) = a
        .pedir(
            "direcao",
            "POST",
            &format!("/api/v1/lancamentos/{id}/estorno"),
            Some(json!({ "motivo": "x" })),
        )
        .await;
    assert_eq!((s, v["erro"].clone()), (StatusCode::UNPROCESSABLE_ENTITY, json!("lancamento_do_fechamento")));
    let previsto = a.ok("GET", &format!("/api/v1/pessoas/{pessoa}/previsto"), None).await;
    for i in previsto["competencias"][0]["itens"].as_array().unwrap() {
        assert_eq!(i["creditado_centavos"], 0, "{previsto}");
    }

    // O mês seguinte não enxerga as linhas do fechamento como "Depositado".
    a.ok("POST", "/api/v1/apuracoes/2027-01/calcular", None).await;
    let jan = a.ok("GET", "/api/v1/apuracoes/2027-01", None).await;
    for r in ["va", "vt"] {
        let m = &jan["linhas"][0][r]["memoria"];
        assert_eq!(m["lancamentos"], json!([]), "{m}");
        assert_eq!(m["resultado"]["creditado_centavos"], 0);
    }

    // Retificação: entra só a diferença (v2 − v1).
    let falta = "2026-11-06";
    a.ok(
        "POST",
        "/api/v1/ocorrencias",
        Some(json!({ "pessoa_id": pessoa, "tipo_id": FALTA, "inicio": falta })),
    )
    .await;
    let ocorrencia_na_base = a.ok("GET", "/api/v1/fechamentos/2026-12/deriva", None).await;
    assert!(!ocorrencia_na_base["itens"].as_array().unwrap().is_empty(), "{ocorrencia_na_base}");
    a.ok(
        "POST",
        "/api/v1/fechamentos/2026-12/retificar",
        Some(json!({ "motivo": "falta lançada depois", "assinatura": ocorrencia_na_base["assinatura"] })),
    )
    .await;
    let e = a.ok("GET", &extrato, None).await;
    let linhas = lancamentos(&e, "2026-12");
    assert_eq!(linhas.len(), 4, "{e}");
    assert_eq!((soma(&linhas, "credito_va"), soma(&linhas, "credito_vt")), (va - 2000, vt - 1020));
    let v2: Vec<&&Value> = linhas.iter().filter(|l| l["fechamento_versao"] == 2).collect();
    assert_eq!(v2.len(), 2);
    for l in v2 {
        assert!(l["valor_centavos"].as_i64().unwrap() < 0, "{l}");
        assert_eq!(l["observacao"], "Retificação do fechamento (v2)");
    }
}

fn png(cor: u8) -> Vec<u8> {
    let mut saida = Cursor::new(Vec::new());
    image::RgbImage::from_pixel(4, 4, image::Rgb([cor, 90, 90]))
        .write_to(&mut saida, image::ImageFormat::Png)
        .unwrap();
    saida.into_inner()
}

#[tokio::test]
async fn zip_dos_atestados_do_pacote() {
    let a = ambiente();
    let equipe = a.equipe().await;
    let joao = a.pessoa("João Atestado Exemplo", 12, &equipe).await;
    let lia = a.pessoa("Lia Sem Papel", 13, &equipe).await;
    let zip = "/api/v1/folha/2026-12/atestados.zip";
    let (s, v) = a.pedir("direcao", "GET", zip, None).await;
    assert_eq!((s, v["erro"].clone()), (StatusCode::UNPROCESSABLE_ENTITY, json!("sem_atestados")));

    let pdf = a.enviar_arquivo(b"%PDF-1.4\n% sintetico\n%%EOF\n".to_vec()).await;
    let fotos = [a.enviar_arquivo(png(10)).await, a.enviar_arquivo(png(20)).await];
    a.ok(
        "POST",
        "/api/v1/atestados",
        Some(json!({ "pessoa_id": joao, "inicio": "2026-12-08", "arquivos": [{ "sha256": pdf }] })),
    )
    .await;
    a.ok(
        "POST",
        "/api/v1/atestados",
        Some(json!({ "pessoa_id": joao, "inicio": "2026-12-20",
                     "arquivos": [{ "sha256": fotos[0] }, { "sha256": fotos[1] }] })),
    )
    .await;
    // Atestado sem documento: pendência, sem bloquear.
    a.ok(
        "POST",
        "/api/v1/ocorrencias",
        Some(json!({ "pessoa_id": lia, "tipo_id": ATESTADO, "inicio": "2026-12-10" })),
    )
    .await;

    let lista = a.ok("GET", "/api/v1/folha/2026-12/atestados", None).await;
    assert_eq!(
        lista["arquivos"],
        json!(["12_Joao Atestado Exemplo_2026-12-08.pdf", "12_Joao Atestado Exemplo_2026-12-20.pdf"]),
        "{lista}"
    );
    assert_eq!(lista["faltando"][0]["nome"], "Lia Sem Papel");

    let (s, bytes) = a.bruto("administrativo", "GET", zip, Vec::new(), false).await;
    assert_eq!(s, StatusCode::OK);
    let mut arquivo = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    assert_eq!(arquivo.len(), 3);
    let mut faltando = String::new();
    arquivo.by_name("faltando.txt").unwrap().read_to_string(&mut faltando).unwrap();
    assert!(faltando.contains("13 - Lia Sem Papel - 10/12/2026"), "{faltando}");
    let mut fotos_em_pdf = Vec::new();
    arquivo
        .by_name("12_Joao Atestado Exemplo_2026-12-20.pdf")
        .unwrap()
        .read_to_end(&mut fotos_em_pdf)
        .unwrap();
    assert!(fotos_em_pdf.starts_with(b"%PDF"), "várias fotos viram um PDF");

    let geracoes: i64 = a
        .estado
        .banco
        .ler_sync(|c| {
            Ok(c.query_row(
                "SELECT count(*) FROM acesso_sensivel WHERE tipo = 'zip' AND classe = 'saude'",
                [],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(geracoes, 1);
    let (s, _) = a.pedir("direcao", "GET", "/api/v1/folha/2026-12/atestados?versao=3", None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = a.pedir("consulta", "GET", zip, None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

/// Planilha fictícia: título acima do cabeçalho; no VT, a base tem um rótulo desconhecido.
fn planilha(regime: &str, dias: i64) -> Vec<u8> {
    let mut wb = Workbook::new();
    let va = wb.add_worksheet();
    va.set_name("Alimentação - Flash App").unwrap();
    va.write_string(0, 0, "Planilha fictícia").unwrap();
    let cabecalho = [
        "Nome",
        "Tipo de Plantão",
        "Valor base",
        "Faltas",
        "Atestados",
        "Extras",
        "Marmitas",
        "Depositado",
        "Diferença",
        "Resultado",
    ];
    for (i, t) in cabecalho.iter().enumerate() {
        va.write_string(2, i as u16, *t).unwrap();
    }
    for (linha, nome) in [(3, "BIA  PARALELO EXEMPLO"), (4, "Apelido Desconhecido"), (5, "Total")] {
        va.write_string(linha, 0, nome).unwrap();
        va.write_string(linha, 1, regime).unwrap();
        va.write_number(linha, 2, (20 * dias) as f64).unwrap();
        for c in 3..9 {
            va.write_number(linha, c, 0.0).unwrap();
        }
        va.write_number(linha, 9, (20 * dias) as f64).unwrap();
    }
    let vt = wb.add_worksheet();
    vt.set_name("Transporte - Gvbus").unwrap();
    let cabecalho =
        ["Nome", "Escala", "Base do mês", "Faltas", "Atestados", "Extras", "Depositado", "Resultado"];
    for (i, t) in cabecalho.iter().enumerate() {
        vt.write_string(0, i as u16, *t).unwrap();
    }
    vt.write_string(1, 0, "Bia Paralelo Exemplo").unwrap();
    vt.write_string(1, 1, regime).unwrap();
    vt.write_number(1, 2, 10.2 * dias as f64).unwrap();
    vt.write_number(1, 7, 10.2 * dias as f64).unwrap();
    wb.save_to_buffer().unwrap()
}

fn componente<'a>(v: &'a Value, beneficio: &str, componente: &str) -> &'a Value {
    v["linhas"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["beneficio"] == beneficio)
        .and_then(|l| l["componentes"].as_array().unwrap().iter().find(|c| c["componente"] == componente))
        .unwrap_or_else(|| panic!("{beneficio}/{componente}: {v}"))
}

#[tokio::test]
async fn competencia_em_paralelo() {
    let a = ambiente();
    a.parametros().await;
    let equipe = a.equipe().await;
    let bia = a.pessoa("Bia Paralelo Exemplo", 21, &equipe).await;
    a.recebe_va_e_vt(&bia).await;
    a.ok("POST", "/api/v1/apuracoes/2026-12/calcular", None).await;
    let ap = a.ok("GET", "/api/v1/apuracoes/2026-12", None).await;
    let dias = ap["linhas"][0]["va"]["memoria"]["base"]["dias"].as_i64().unwrap();
    // A planilha usa a paridade do calendário: em dezembro, 15 pares e 16 ímpares.
    let (regime, da_planilha) = if dias == 16 { ("Par", 15) } else { ("Ímpar", 16) };
    let base = "/api/v1/paralelo/2026-12";
    assert_eq!(a.ok("GET", base, None).await["arquivo"], Value::Null);

    let (s, b) = a
        .bruto("administrativo", "POST", &format!("{base}/arquivo"), planilha(regime, da_planilha), false)
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{}", String::from_utf8_lossy(&b));
    let (s, b) =
        a.bruto("direcao", "POST", &format!("{base}/arquivo"), planilha(regime, da_planilha), false).await;
    assert_eq!(s, StatusCode::CREATED, "{}", String::from_utf8_lossy(&b));
    let v: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(v["abas"][0]["falta_mapear"], false, "{v}");
    assert_eq!(v["abas"][1]["falta_mapear"], true, "{v}");
    assert_eq!(v["linhas"].as_array().unwrap().len(), 1, "só o VA até mapear: {v}");
    assert_eq!(v["sem_correspondencia"][0]["nome"], "Apelido Desconhecido");
    let base_va = componente(&v, "va", "base");
    assert_eq!(base_va["diferenca"].as_i64().unwrap(), (dias - da_planilha) * 2000);
    assert_eq!(base_va["sugestao"]["classe"], "regra_nova", "{base_va}");
    assert_eq!(componente(&v, "va", "resultado")["sugestao"]["texto"], "Efeito de D37");

    let v = a
        .ok(
            "PUT",
            &format!("{base}/colunas"),
            Some(json!({ "beneficio": "vt", "campo": "base", "coluna": 2 })),
        )
        .await;
    assert_eq!(v["abas"][1]["falta_mapear"], false, "{v}");
    assert_eq!(componente(&v, "vt", "base")["diferenca"].as_i64().unwrap(), (dias - da_planilha) * 1020);
    let v = a
        .ok(
            "PUT",
            &format!("{base}/casamentos"),
            Some(json!({ "nome": "Apelido Desconhecido", "ignorar": true })),
        )
        .await;
    assert_eq!(
        (v["sem_correspondencia"].clone(), v["ignorados"].clone()),
        (json!([]), json!(["Apelido Desconhecido"]))
    );
    assert_eq!(
        (
            v["resumo"]["linhas"].clone(),
            v["resumo"]["diferencas"].clone(),
            v["resumo"]["reconciliada"].clone()
        ),
        (json!(2), json!(4), json!(false)),
        "{v}"
    );

    let itens: Vec<Value> = v["linhas"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|l| {
            l["componentes"].as_array().unwrap().iter().filter(|c| c["diferenca"] != 0).map(|c| {
                json!({ "pessoa_id": l["pessoa_id"], "beneficio": l["beneficio"], "componente": c["componente"],
                        "classe": c["sugestao"]["classe"], "texto": c["sugestao"]["texto"] })
            })
        })
        .collect();
    let v = a.ok("PUT", &format!("{base}/classificacoes"), Some(json!({ "itens": itens }))).await;
    assert_eq!(
        (v["resumo"]["classificadas"].clone(), v["resumo"]["reconciliada"].clone()),
        (json!(4), json!(true)),
        "{v}"
    );
    let (s, csv) = a.bruto("direcao", "GET", &format!("{base}/diferencas.csv"), Vec::new(), false).await;
    assert_eq!(s, StatusCode::OK);
    let csv = String::from_utf8_lossy(&csv);
    assert!(csv.contains("Bia Paralelo Exemplo") && csv.contains("regra nova"), "{csv}");

    // Um lado muda: a classificação daquele valor deixa de valer.
    let corpo = json!({ "pessoa_id": bia, "tipo_id": FALTA, "inicio": "2026-11-06" });
    a.ok("POST", "/api/v1/ocorrencias", Some(corpo)).await;
    a.ok("POST", "/api/v1/apuracoes/2026-12/calcular", None).await;
    let v = a.ok("GET", base, None).await;
    assert_eq!(v["resumo"]["reconciliada"], false, "{v}");
    assert_eq!(componente(&v, "va", "faltas")["zeris"], 100);
    assert_eq!(componente(&v, "va", "resultado")["classificacao"], Value::Null);
    assert!(componente(&v, "va", "base")["classificacao"].is_object(), "a base não mudou");
}
