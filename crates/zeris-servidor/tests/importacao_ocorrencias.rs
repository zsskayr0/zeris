//! Importação de ocorrências pelo modelo do ZERIS (D51) pela API, com arquivos sintéticos
//! gerados na hora (ADR 0016: dado real nunca entra em teste).

use std::io::{Cursor, Read, Write};
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use zeris_dominio::{Cpf, Papel};
use zeris_servidor::blobs::ArmazemBlobs;
use zeris_servidor::config::Config;
use zeris_servidor::db::Banco;
use zeris_servidor::http::{Estado, rotas};
use zeris_servidor::{auth, cadastros, contas, importacao_ocorrencias as importacao, migracoes, relogio};

const ORIGEM: &str = "http://127.0.0.1:8480";
const FALTA: &str = "01a25104-d198-7018-8018-000000000018";
const AFASTAMENTO: &str = "01a25104-d181-7001-8001-000000000001";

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
    let cargo = banco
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

    async fn pedir_corpo(
        &self,
        login: &str,
        metodo: &str,
        caminho: &str,
        corpo: Body,
        json: bool,
    ) -> (StatusCode, Value) {
        let mut req = Request::builder()
            .method(metodo)
            .uri(caminho)
            .header(header::ORIGIN, ORIGEM)
            .header(header::COOKIE, self.cookie(login))
            .header("idempotency-key", format!("chave-{}", relogio::novo_id()));
        if json {
            req = req.header(header::CONTENT_TYPE, "application/json");
        }
        let resp = rotas(self.estado.clone()).oneshot(req.body(corpo).unwrap()).await.unwrap();
        let status = resp.status();
        let b = resp.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&b).unwrap_or(Value::Null))
    }

    async fn pedir(
        &self,
        login: &str,
        metodo: &str,
        caminho: &str,
        corpo: Option<Value>,
    ) -> (StatusCode, Value) {
        match corpo {
            Some(v) => self.pedir_corpo(login, metodo, caminho, Body::from(v.to_string()), true).await,
            None => self.pedir_corpo(login, metodo, caminho, Body::empty(), false).await,
        }
    }

    async fn ok(&self, metodo: &str, caminho: &str, corpo: Option<Value>) -> Value {
        let (s, v) = self.pedir("direcao", metodo, caminho, corpo).await;
        assert!(s.is_success(), "{metodo} {caminho}: {s} {v}");
        v
    }

    async fn pedir_texto(&self, caminho: &str) -> (StatusCode, String) {
        let req = Request::builder()
            .uri(caminho)
            .header(header::COOKIE, self.cookie("direcao"))
            .body(Body::empty())
            .unwrap();
        let resp = rotas(self.estado.clone()).oneshot(req).await.unwrap();
        let status = resp.status();
        let b = resp.into_body().collect().await.unwrap().to_bytes();
        (status, String::from_utf8_lossy(&b).into_owned())
    }

    async fn enviar(&self, arquivo: Vec<u8>) -> (StatusCode, Value) {
        self.pedir_corpo(
            "direcao",
            "POST",
            "/api/v1/importacoes/ocorrencias?nome=ocorrencias.xlsx",
            Body::from(arquivo),
            false,
        )
        .await
    }

    /// Pessoa informal com vínculo desde `inicio`.
    async fn pessoa(&self, nome: &str, inicio: &str) -> String {
        let v = self
            .ok(
                "POST",
                "/api/v1/pessoas",
                Some(json!({ "nome": nome, "tipo": "informal", "inicio": inicio, "cargo_id": self.cargo })),
            )
            .await;
        v["id"].as_str().unwrap().into()
    }

    fn contar(&self, sql: &str) -> i64 {
        let sql = sql.to_string();
        self.estado.banco.ler_sync(move |c| Ok(c.query_row(&sql, [], |r| r.get(0))?)).unwrap()
    }
}

/// CPF fictício, montado em tempo de execução.
fn cpf() -> String {
    Cpf::de_base([1, 1, 1, 4, 4, 4, 7, 7, 7]).unwrap().digitos().to_string()
}

fn csv(sep: char, linhas: &[[&str; 6]]) -> Vec<u8> {
    let mut t = format!("\u{feff}Pessoa{sep}Tipo{sep}Inicio{sep}Fim{sep}Horas{sep}Observação\r\n");
    for l in linhas {
        t.push_str(&l.join(&sep.to_string()));
        t.push_str("\r\n");
    }
    t.into_bytes()
}

/// Ana (com CPF e matrícula 88), Bia e duas "Caio" com o mesmo nome.
async fn elenco(a: &Ambiente) -> (String, String) {
    let ana = a.pessoa("Ana Exemplo", "2025-01-01").await;
    let bia = a.pessoa("Bia Exemplo", "2025-01-01").await;
    a.pessoa("Caio Repetido", "2025-01-01").await;
    a.pessoa("Caio Repetido", "2025-01-01").await;
    let (c, ana_id) = (cpf(), ana.clone());
    a.estado
        .banco
        .escrever_sync(move |tx| {
            tx.execute("UPDATE pessoa SET cpf = ?1 WHERE id = ?2", [&c, &ana_id])?;
            tx.execute("UPDATE vinculo SET matricula = 88 WHERE pessoa_id = ?1", [&ana_id])?;
            Ok(())
        })
        .unwrap();
    (ana, bia)
}

#[tokio::test]
async fn matricula_cpf_nome_decisoes_aplicar_repetir_e_desfazer() {
    let a = ambiente();
    let (ana, bia) = elenco(&a).await;
    let c = cpf();
    let linhas: Vec<[&str; 6]> = vec![
        ["#88", "Falta", "01/10/2025", "", "", "por matrícula"],
        [&c, "F", "02/10/2025", "", "", "por CPF e atalho do tipo"],
        ["bia exemplo", "Atestado", "2025-10-03", "04/10/2025", "", ""],
        ["Ana Exemplo", "Afastamento por doença", "10/11/2025", "", "", "sem fim: sem volta"],
        ["Ana Exemplo", "Falta", "01/10/2025", "", "", "repetida"],
        ["Caio Repetido", "Falta", "05/10/2025", "", "", "ambígua"],
        ["Pessoa Desconhecida Exemplo", "Falta", "05/10/2025", "", "", ""],
        ["Bia Exemplo", "Tipo Inventado", "06/10/2025", "", "", ""],
        ["Bia Exemplo", "Troca de plantão", "07/10/2025", "", "", "troca não entra"],
        ["Bia Exemplo", "Falta", "08/10/2025", "", "90", "minutos em tipo sem horas"],
        ["Bia Exemplo", "Falta", "01/01/2024", "", "", "antes da admissão"],
    ];
    let (s, v) = a.enviar(csv(';', &linhas)).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let id = v["id"].as_str().unwrap().to_string();
    let r = &v["resumo"];
    let motivo = |n: usize| v["linhas"][n]["motivo"].as_str().unwrap_or_default().to_string();
    assert_eq!((r["total"].as_u64(), r["novas"].as_u64()), (Some(11), Some(4)), "{}", v["linhas"]);
    assert_eq!(r["ignoradas"], 2, "a repetida e a anterior à admissão");
    assert_eq!(r["erros"], 2, "troca e minutos: {}", v["linhas"]);
    assert_eq!(r["pendentes"], 3, "ambígua, desconhecida e tipo: {}", v["linhas"]);
    assert_eq!(v["pendencias"]["sem_vinculo"], 1);
    assert!(motivo(10).contains("antes da admissão"), "{}", motivo(10));
    assert!(v["avisos"][0].as_str().unwrap().contains("não entram"), "{}", v["avisos"]);
    assert_eq!(v["pendencias"]["pessoas"], 2);
    assert_eq!(v["pendencias"]["tipos"], 1);
    assert_eq!(v["pode_aplicar"], false);
    assert_eq!(a.contar("SELECT count(*) FROM ocorrencia"), 0);
    assert!(motivo(8).contains("lance pela tela"), "{}", motivo(8));
    assert!(motivo(9).contains("minutos"), "{}", motivo(9));

    // Mesmo arquivo: reabre o lote. Aplicar com pendência: 409.
    let (s, v2) = a.enviar(csv(';', &linhas)).await;
    assert_eq!((s, v2["id"].as_str()), (StatusCode::OK, Some(id.as_str())));
    let caminho = format!("/api/v1/importacoes/{id}");
    let (s, e) =
        a.pedir("direcao", "POST", &format!("{caminho}/aplicar"), Some(json!({ "versao": 1 }))).await;
    assert_eq!((s, e["erro"].as_str()), (StatusCode::CONFLICT, Some("importacao_pendente")), "{e}");

    let pessoa =
        |nome: &str| v["pessoas"].as_array().unwrap().iter().find(|p| p["texto"] == nome).unwrap().clone();
    let caio = pessoa("Caio Repetido");
    assert_eq!(caio["situacao"], "ambigua");
    assert_eq!(caio["sugestoes"].as_array().unwrap().len(), 2);
    let desconhecida = pessoa("Pessoa Desconhecida Exemplo");
    assert_eq!(desconhecida["situacao"], "sem_correspondencia");
    let inventado = v["tipos"].as_array().unwrap().iter().find(|t| t["tipo_id"].is_null()).unwrap().clone();
    let v = a
        .ok(
            "PUT",
            &format!("{caminho}/decisoes"),
            Some(json!({
                "versao": 1,
                "pessoas": [
                    { "chave": caio["chave"], "acao": "pessoa", "pessoa_id": caio["sugestoes"][0]["id"] },
                    { "chave": desconhecida["chave"], "acao": "ignorar" },
                ],
                "tipos": [{ "chave": inventado["chave"], "tipo_id": FALTA }],
            })),
        )
        .await;
    assert_eq!(v["resumo"]["pendentes"], 0, "{}", v["linhas"]);
    assert_eq!(v["resumo"]["novas"], 6);
    assert_eq!(v["pode_aplicar"], true);

    let v = a.ok("POST", &format!("{caminho}/aplicar"), Some(json!({ "versao": 2 }))).await;
    assert_eq!((v["estado"].as_str(), v["resumo"]["importadas"].as_u64()), (Some("aplicado"), Some(6)));
    assert_eq!(a.contar("SELECT count(*) FROM ocorrencia WHERE origem = 'importacao'"), 6);
    assert_eq!(a.contar("SELECT count(*) FROM ocorrencia_importada"), 6);
    assert_eq!(
        a.contar(&format!(
            "SELECT count(*) FROM auditoria WHERE entidade = 'ocorrencia' AND lote_id = '{id}' AND origem = 'importacao'"
        )),
        6
    );
    assert!(std::fs::read_dir(a.estado.config.dir_snapshots()).unwrap().count() >= 1, "snapshot antes");
    // Fim: vazio fica vazio (o afastamento sem volta); o informado é guardado.
    assert_eq!(
        a.contar(&format!("SELECT count(*) FROM ocorrencia WHERE tipo_id = '{AFASTAMENTO}' AND fim IS NULL")),
        1
    );
    assert_eq!(a.contar("SELECT count(*) FROM ocorrencia WHERE fim = '2025-10-04'"), 1);
    assert_eq!(a.contar(&format!("SELECT count(*) FROM ocorrencia o JOIN vinculo v ON v.id = o.vinculo_id WHERE v.pessoa_id = '{ana}'")), 3);
    assert_eq!(a.contar(&format!("SELECT count(*) FROM ocorrencia o JOIN vinculo v ON v.id = o.vinculo_id WHERE v.pessoa_id = '{bia}'")), 2);
    let g = a.ok("GET", "/api/v1/ocorrencias?competencia=2025-10&por_pagina=100", None).await;
    let item = g["itens"].as_array().unwrap().iter().find(|i| i["origem"] == "importacao").unwrap();
    assert_eq!(item["importacao"]["importacao_id"], id.as_str());

    let (s, e) =
        a.pedir("direcao", "PUT", &format!("{caminho}/decisoes"), Some(json!({ "versao": 3 }))).await;
    assert_eq!((s, e["erro"].as_str()), (StatusCode::CONFLICT, Some("importacao_encerrada")));

    // Outro arquivo (separador vírgula) com as mesmas ocorrências: aparecem como iguais.
    let (s, v) = a
        .enviar(csv(
            ',',
            &[["88", "Falta", "01/10/2025", "", "", ""], ["88", "Falta", "20/10/2025", "", "", ""]],
        ))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!((v["resumo"]["iguais"].as_u64(), v["resumo"]["novas"].as_u64()), (Some(1), Some(1)));
    let outro = v["id"].as_str().unwrap().to_string();
    a.ok("POST", &format!("/api/v1/importacoes/{outro}/cancelar"), None).await;

    let lista = a.ok("GET", "/api/v1/importacoes", None).await;
    assert_eq!(lista.as_array().unwrap().len(), 2);
    let (s, texto) = a.pedir_texto(&format!("{caminho}/relatorio.csv")).await;
    assert_eq!(s, StatusCode::OK);
    assert!(texto.lines().count() == 12 && texto.contains("importada"), "{texto}");

    a.ok("POST", &format!("/api/v1/lotes/{id}/desfazer"), None).await;
    assert_eq!(
        a.contar("SELECT count(*) FROM ocorrencia WHERE origem = 'importacao' AND excluida_em IS NULL"),
        0
    );
    let v = a.ok("GET", &caminho, None).await;
    assert_eq!(v["estado"], "cancelado", "desfeita, a importação volta a cancelada");
    let (s, v) = a.enviar(csv(';', &linhas)).await;
    assert_eq!(s, StatusCode::CREATED);
    assert_ne!(v["id"], id.as_str());
}

/// Reempacota o XLSX com `xl/` antes de `[Content_Types].xml`, como o Google Planilhas exporta.
fn como_o_google(xlsx: &[u8]) -> Vec<u8> {
    let mut origem = zip::ZipArchive::new(Cursor::new(xlsx)).unwrap();
    let mut nomes: Vec<String> = origem.file_names().map(|n| n.unwrap().into_owned()).collect();
    nomes.sort_by_key(|n| (!n.starts_with("xl/"), n.clone()));
    assert!(nomes[0].starts_with("xl/"));
    let mut saida = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for nome in nomes {
        let mut conteudo = Vec::new();
        origem.by_name(&nome).unwrap().read_to_end(&mut conteudo).unwrap();
        let opcoes =
            zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        saida.start_file(nome, opcoes).unwrap();
        saida.write_all(&conteudo).unwrap();
    }
    saida.finish().unwrap().into_inner()
}

#[tokio::test]
async fn xlsx_no_formato_do_google_e_com_datas_nativas() {
    let a = ambiente();
    a.pessoa("Ana Exemplo", "2025-01-01").await;
    let mut wb = rust_xlsxwriter::Workbook::new();
    let formato = rust_xlsxwriter::Format::new().set_num_format("dd/mm/yyyy");
    let ws = wb.add_worksheet();
    for (c, t) in ["PESSOA", "tipo", "Início", "Coluna Extra"].iter().enumerate() {
        ws.write_string(0, c as u16, *t).unwrap();
    }
    ws.write_string(1, 0, "Ana Exemplo").unwrap();
    ws.write_string(1, 1, "Falta").unwrap();
    let dia = rust_xlsxwriter::ExcelDateTime::from_ymd(2025, 10, 9).unwrap();
    ws.write_datetime_with_format(1, 2, &dia, &formato).unwrap();
    let (s, v) = a.enviar(como_o_google(&wb.save_to_buffer().unwrap())).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["linhas"][0]["inicio"], "2025-10-09");
    assert_eq!(v["resumo"]["novas"], 1);
    assert_eq!(v["avisos"][0], "colunas desconhecidas, ignoradas: Coluna Extra");
}

#[tokio::test]
async fn modelo_para_baixar_e_quem_pode() {
    let a = ambiente();
    a.pessoa("Ana Exemplo", "2025-01-01").await;
    let (s, texto) = a.pedir_texto("/api/v1/importacoes/ocorrencias/modelo.csv").await;
    assert_eq!(
        (s, texto.as_str()),
        (StatusCode::OK, "\u{feff}Pessoa;Tipo;Início;Fim;Horas;Observação;Modalidade;Pago;Fornecedor\r\n")
    );
    let modelo = a.estado.banco.ler_sync(importacao::modelo_xlsx).unwrap();
    let mut wb: calamine::Xlsx<_> = calamine::open_workbook_from_rs(Cursor::new(modelo)).unwrap();
    use calamine::Reader;
    assert_eq!(wb.sheet_names(), ["Ocorrências", "Tipos"]);
    assert_eq!(wb.worksheet_range("Ocorrências").unwrap().rows().count(), 1, "só o cabeçalho");
    let tipos = wb.worksheet_range("Tipos").unwrap();
    let texto: String = tipos.rows().flatten().map(|c| c.to_string()).collect::<Vec<_>>().join("|");
    assert!(texto.contains("Falta") && !texto.contains("Ana Exemplo"), "{texto}");

    for login in ["administrativo", "consulta"] {
        let (s, _) = a.pedir(login, "GET", "/api/v1/importacoes/ocorrencias/modelo.csv", None).await;
        assert_eq!(s, StatusCode::FORBIDDEN);
        let (s, _) = a.pedir(login, "GET", "/api/v1/importacoes", None).await;
        assert_eq!(s, StatusCode::FORBIDDEN);
    }
    let (s, e) = a.enviar(b"%PDF-1.4 sintetico".to_vec()).await;
    assert_eq!((s, e["erro"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("planilha_invalida")), "{e}");
    assert_eq!(a.contar("SELECT count(*) FROM importacao_lote"), 0);
}

/// O formato real que entra primeiro: 6 colunas, BOM, `;`, CRLF e `#matrícula`.
#[tokio::test]
async fn extras_modalidade_deduzida_pagos_por_competencia_e_livro() {
    let a = ambiente();
    let (ana, _) = elenco(&a).await;
    let mes_atual = a
        .estado
        .banco
        .ler_sync(|c| Ok(c.query_row("SELECT strftime('%d/%m/%Y', 'now')", [], |r| r.get::<_, String>(0))?))
        .unwrap();
    let cabecalho = "\u{feff}Pessoa;Tipo;Início;Fim;Horas;Observação;Modalidade;Pago\r\n";
    let arquivo = format!(
        "{cabecalho}#88;Extra;01/10/2025;01/10/2025;;histórico\r\n\
         #88;Extra;02/10/2025;02/10/2025;;;;não\r\n\
         #88;Extra;03/10/2025;;;;;05/11/2025\r\n\
         #88;Extra;04/10/2025;;;;No contracheque\r\n\
         #88;Extra;05/10/2025;;;;Externo conhecido\r\n\
         #88;Extra;{mes_atual}\r\n\
         #88;Extra;01/01/2024;;;antes da admissão\r\n"
    );
    let (s, v) = a.enviar(arquivo.into_bytes()).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["resumo"]["novas"], 5, "{}", v["linhas"]);
    assert_eq!(v["resumo"]["pendentes"], 1);
    assert_eq!(v["resumo"]["ignoradas"], 1);
    assert_eq!(v["pendencias"]["sem_modalidade"], 1);
    let l = |n: usize| v["linhas"][n].clone();
    assert_eq!((l(0)["modalidade"].as_str(), l(0)["pago"].as_bool()), (Some("interno_por_fora"), Some(true)));
    assert_eq!(l(1)["pago"], false, "na linha, Pago = não vale");
    assert_eq!(l(2)["pago_em"], "2025-11-05");
    assert_eq!(l(4)["pendencia"], "sem_modalidade");
    assert_eq!(l(5)["pago"], false, "competência atual: a pagar");
    assert_eq!((v["extras"]["pagos"].as_u64(), v["extras"]["a_pagar"].as_u64()), (Some(3), Some(2)));
    let id = v["id"].as_str().unwrap().to_string();
    let caminho = format!("/api/v1/importacoes/{id}");

    // Desmarcada a opção, só o que a linha diz entra como pago.
    let decisoes = format!("{caminho}/decisoes");
    let v = a.ok("PUT", &decisoes, Some(json!({ "versao": 1, "extras_pagos": { "marcado": false } }))).await;
    assert_eq!(v["extras"]["pagos"], 1);
    let v = a
        .ok(
            "PUT",
            &decisoes,
            Some(json!({
                "versao": 2,
                "extras_pagos": { "marcado": true },
                "linhas": [{ "n": 5, "modalidade": "interno_por_fora" }],
            })),
        )
        .await;
    assert_eq!(v["resumo"]["novas"], 6, "{}", v["linhas"]);
    a.ok("POST", &format!("{caminho}/aplicar"), Some(json!({ "versao": 3 }))).await;
    assert_eq!(a.contar("SELECT count(*) FROM ocorrencia_extra WHERE valor_centavos IS NULL"), 6);
    assert_eq!(
        a.contar("SELECT count(*) FROM ocorrencia_extra WHERE pagamento = 'pago' AND pago_em IS NULL"),
        3,
        "as três sem data até a competência paga"
    );

    let pagos = a.ok("GET", "/api/v1/extras?aba=pagos", None).await;
    let abertos = a.ok("GET", "/api/v1/extras?aba=a_pagar", None).await;
    let texto = format!("{pagos}{abertos}");
    assert!(texto.contains(&ana) && texto.contains("pago_legado"), "{texto}");

    // Editar a observação de um importado não inventa valor nem dia de pagamento.
    let g = a.ok("GET", "/api/v1/ocorrencias?competencia=2025-10&por_pagina=100", None).await;
    let item = g["itens"].as_array().unwrap().iter().find(|i| i["inicio"] == "2025-10-01").unwrap().clone();
    let mut dados = item["dados"].clone();
    dados["observacao"] = json!("conferido");
    dados["versao"] = item["versao"].clone();
    dados["anterior"] = item["dados"].clone();
    let oid = item["id"].as_str().unwrap();
    let (s, e) = a.pedir("direcao", "PUT", &format!("/api/v1/ocorrencias/{oid}"), Some(dados)).await;
    assert_eq!(s, StatusCode::OK, "{e}");
    assert_eq!(
        a.contar("SELECT count(*) FROM ocorrencia_extra WHERE pagamento = 'pago' AND pago_em IS NULL"),
        3
    );
    assert_eq!(a.contar("SELECT count(*) FROM ocorrencia_extra WHERE valor_centavos IS NOT NULL"), 0);
}

#[tokio::test]
async fn extra_de_fornecedor_sem_nome_de_quem_trabalhou() {
    let a = ambiente();
    a.pessoa("Ana Exemplo", "2025-01-01").await;
    let f = a.ok("POST", "/api/v1/fornecedores", Some(json!({ "nome": "Cuidadores Exemplo" }))).await;
    let fornecedor = f["id"].as_str().unwrap().to_string();
    let linhas = "Pessoa;Tipo;Início;Modalidade;Fornecedor\n\
                  ;Extra;01/10/2025;;cuidadores exemplo\n\
                  ;Extra;01/10/2025;;Cuidadores Exemplo\n\
                  ;Extra;02/10/2025;;Empresa Desconhecida\n\
                  ;Falta;03/10/2025;;Cuidadores Exemplo\n\
                  Ana Exemplo;Extra;04/10/2025;;Cuidadores Exemplo\n\
                  Ana Exemplo;Extra;05/10/2025;Interno por fora;Cuidadores Exemplo\n";
    let (s, v) = a.enviar(linhas.as_bytes().to_vec()).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    // Duas linhas iguais do fornecedor são dois extras.
    assert_eq!(v["resumo"]["novas"], 3, "{}", v["linhas"]);
    assert_eq!(v["resumo"]["pendentes"], 1);
    assert_eq!(v["pendencias"]["fornecedores"], 1);
    assert_eq!(v["linhas"][0]["modalidade"], "terceirizado");
    assert_eq!(v["linhas"][3]["situacao"], "erro", "fornecedor em falta");
    assert_eq!(v["linhas"][4]["modalidade"], "terceirizado", "pessoa e fornecedor: a tela aceita");
    assert_eq!(v["linhas"][5]["situacao"], "erro", "fornecedor só no terceirizado, como na tela");

    let caminho = format!("/api/v1/importacoes/{}", v["id"].as_str().unwrap());
    let chave = v["fornecedores"].as_array().unwrap().iter().find(|f| f["fornecedor_id"].is_null()).unwrap()
        ["chave"]
        .clone();
    let v = a
        .ok(
            "PUT",
            &format!("{caminho}/decisoes"),
            Some(json!({ "versao": 1, "fornecedores": [{ "chave": chave, "fornecedor_id": fornecedor }] })),
        )
        .await;
    assert_eq!(v["resumo"]["novas"], 4, "{}", v["linhas"]);
    a.ok("POST", &format!("{caminho}/aplicar"), Some(json!({ "versao": 2 }))).await;
    assert_eq!(
        a.contar(&format!(
            "SELECT count(*) FROM ocorrencia o JOIN ocorrencia_extra x ON x.ocorrencia_id = o.id
             WHERE o.fornecedor_id = '{fornecedor}' AND x.modalidade = 'terceirizado' AND x.valor_centavos IS NULL"
        )),
        4
    );
    assert_eq!(a.contar("SELECT count(*) FROM ocorrencia WHERE vinculo_id IS NULL"), 3);
    let livro = a.ok("GET", "/api/v1/extras?aba=pagos", None).await.to_string();
    assert!(livro.contains("Cuidadores Exemplo"), "{livro}");

    // Outro arquivo com os mesmos dois e um terceiro no mesmo dia: só o terceiro é novo.
    let linhas = "Pessoa;Tipo;Início;Fornecedor\n;Extra;01/10/2025;Cuidadores Exemplo\n\
                  ;Extra;01/10/2025;Cuidadores Exemplo\n;Extra;01/10/2025;Cuidadores Exemplo\n";
    let (_, v) = a.enviar(linhas.as_bytes().to_vec()).await;
    assert_eq!((v["resumo"]["iguais"].as_u64(), v["resumo"]["novas"].as_u64()), (Some(2), Some(1)), "{v}");
}
