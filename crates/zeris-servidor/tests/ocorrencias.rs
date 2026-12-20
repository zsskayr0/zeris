//! Grade de ocorrências e extras (F2, fatia 1), pela API, com os casos de borda da
//! especificação. Só dados sintéticos.

use std::io::Read;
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
const FALTA: &str = "01a25104-d198-7018-8018-000000000018";
const ATESTADO: &str = "01a25104-d192-7012-8012-000000000012";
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
        corpo: Option<Body>,
        json: bool,
    ) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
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
        let (status, cab) = (resp.status(), resp.headers().clone());
        (status, cab, resp.into_body().collect().await.unwrap().to_bytes().to_vec())
    }

    async fn pedir(
        &self,
        login: &str,
        metodo: &str,
        caminho: &str,
        corpo: Option<Value>,
    ) -> (StatusCode, Value) {
        let json = corpo.is_some();
        let (s, _, b) =
            self.bruto(login, metodo, caminho, corpo.map(|v| Body::from(v.to_string())), json).await;
        (s, serde_json::from_slice(&b).unwrap_or(Value::Null))
    }

    async fn ok(&self, login: &str, metodo: &str, caminho: &str, corpo: Option<Value>) -> Value {
        let (s, v) = self.pedir(login, metodo, caminho, corpo).await;
        assert!(s.is_success(), "{metodo} {caminho}: {s} {v}");
        v
    }

    /// Equipe 12x36 com âncora dada.
    async fn equipe(&self, codigo: &str, turno: &str, ancora: &str) -> String {
        let (inicio, fim) = if turno == "D" { ("07:00", "19:00") } else { ("19:00", "07:00") };
        let e = self
            .ok(
                "direcao",
                "POST",
                "/api/v1/equipes",
                Some(json!({ "codigo": codigo, "turno": turno, "hora_inicio": inicio, "hora_fim": fim, "ancora": ancora })),
            )
            .await;
        e["id"].as_str().unwrap().into()
    }

    /// Pessoa informal desde 2026-01-05, na equipe dada (12x36), em expediente ou sem escala.
    async fn pessoa(&self, nome: &str, escala: Escala<'_>) -> String {
        let mut corpo =
            json!({ "nome": nome, "tipo": "informal", "inicio": "2026-01-05", "cargo_id": self.cargo });
        match escala {
            Escala::Plantao(e) => {
                corpo["tipo_escala"] = json!("plantao_12x36");
                corpo["equipe_id"] = json!(e);
            }
            Escala::Expediente => corpo["tipo_escala"] = json!("expediente_5x2"),
            Escala::Nenhuma => {}
        }
        let c = self.ok("administrativo", "POST", "/api/v1/pessoas", Some(corpo)).await;
        c["id"].as_str().unwrap().into()
    }

    async fn lancar(&self, corpo: Value) -> Value {
        let (s, v) = self.pedir("administrativo", "POST", "/api/v1/ocorrencias", Some(corpo)).await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        v
    }

    fn contar(&self, sql: &'static str) -> i64 {
        self.estado.banco.ler_sync(move |c| Ok(c.query_row(sql, [], |r| r.get(0))?)).unwrap()
    }
}

#[derive(Clone, Copy)]
enum Escala<'a> {
    Plantao(&'a str),
    Expediente,
    Nenhuma,
}

fn pdf(n: u32) -> Vec<u8> {
    format!("%PDF-1.4\n% arquivo sintetico {n}\n%%EOF\n").into_bytes()
}

#[tokio::test]
async fn atestado_cruzando_o_mes_e_noturno_comecando_na_vespera() {
    let a = ambiente();
    // Noturno com âncora em 01/11: plantões nos dias ímpares de novembro e em 01 e 03/12.
    let n1 = a.equipe("N1", "N", "2026-11-01").await;
    let p = a.pessoa("Plantonista Noturna Exemplo", Escala::Plantao(&n1)).await;

    // Prévia: 28/11 a 03/12 = 29/11 em novembro; 01 e 03/12 em dezembro. Nada é gravado.
    let previa = a
        .ok(
            "administrativo",
            "POST",
            "/api/v1/ocorrencias/previa",
            Some(json!({ "dados": { "pessoa_id": p, "tipo_id": ATESTADO, "inicio": "2026-11-28", "fim": "2026-12-03" } })),
        )
        .await;
    let imp = &previa["impacto"];
    assert_eq!(
        imp["por_competencia"],
        json!([{ "competencia": "2026-11", "n": 1 }, { "competencia": "2026-12", "n": 2 }])
    );
    assert_eq!(imp["resumo"], "nov: 1 · dez: 2");
    let datas: Vec<&str> =
        imp["dias"].as_array().unwrap().iter().map(|d| d["data"].as_str().unwrap()).collect();
    assert_eq!(datas, ["2026-11-29", "2026-12-01", "2026-12-03"]);
    assert_eq!(a.contar("SELECT count(*) FROM ocorrencia"), 0, "a prévia não grava");

    let g = a
        .lancar(json!({ "pessoa_id": p, "tipo_id": ATESTADO, "inicio": "2026-11-28", "fim": "2026-12-03" }))
        .await;
    let id = g["id"].as_str().unwrap();
    for (comp, n) in [("2026-11", 1), ("2026-12", 2)] {
        let pag = a.ok("consulta", "GET", &format!("/api/v1/ocorrencias?competencia={comp}"), None).await;
        assert_eq!(pag["total"], 1, "{comp}: {pag}");
        let l = &pag["itens"][0];
        assert_eq!(l["id"], id);
        // A Consulta vê só "Ausência" (atestado é saúde), mas vê o impacto.
        assert_eq!(l["tipo_nome"], "Ausência");
        assert!(l["dados"].is_null());
        let na: Vec<i64> = l["impacto"]["por_competencia"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|c| c["competencia"] == comp)
            .map(|c| c["n"].as_i64().unwrap())
            .collect();
        assert_eq!(na, [n]);
    }
    assert_eq!(a.contar("SELECT count(*) FROM ocorrencia_dia WHERE competencia = '2026-12'"), 2);
    // Atestado sem documento: pendência leve na visão "Atestados do mês".
    let pend = a
        .ok(
            "administrativo",
            "GET",
            "/api/v1/ocorrencias?competencia=2026-12&efeito=atestado&sem_anexo=true",
            None,
        )
        .await;
    assert_eq!(pend["itens"][0]["sem_anexo"], true);
    let (s, _) =
        a.pedir("consulta", "GET", "/api/v1/ocorrencias?competencia=2026-12&efeito=atestado", None).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "filtrar por atestado revelaria a classe");

    // O plantão que começou às 19:00 de 29/11 é de 29/11: uma falta em 30/11 não afeta plantão.
    let v = a
        .ok(
            "administrativo",
            "POST",
            "/api/v1/ocorrencias/previa",
            Some(json!({ "dados": { "pessoa_id": p, "tipo_id": FALTA, "inicio": "2026-11-30", "fim": "2026-11-30" } })),
        )
        .await;
    assert_eq!(v["impacto"]["dias"], json!([]));
    assert_eq!(v["impacto"]["sem_escala"], false);
    let v = a
        .ok(
            "administrativo",
            "POST",
            "/api/v1/ocorrencias/previa",
            Some(json!({ "dados": { "pessoa_id": p, "tipo_id": FALTA, "inicio": "2026-11-29", "fim": "2026-11-29" } })),
        )
        .await;
    assert_eq!(v["impacto"]["resumo"], "1 plantão: 29/11");
    assert_eq!(v["impacto"]["dias"][0]["hora_inicio"], "19:00");
}

#[tokio::test]
async fn pessoa_sem_escala_marca_os_dias() {
    let a = ambiente();
    let p = a.pessoa("Sem Escala Exemplo", Escala::Nenhuma).await;
    let corpo = json!({ "pessoa_id": p, "tipo_id": FALTA, "inicio": "2026-11-10", "fim": "2026-11-12" });
    let v =
        a.ok("administrativo", "POST", "/api/v1/ocorrencias/previa", Some(json!({ "dados": corpo }))).await;
    assert_eq!(v["impacto"]["sem_escala"], true);
    assert_eq!(v["impacto"]["resumo"], "sem escala: marque os dias");
    assert!(v["avisos"].as_array().unwrap().contains(&json!("sem_escala")));

    let mut marcada = corpo.clone();
    marcada["dias"] = json!(["2026-11-12", "2026-11-10"]);
    let g = a.lancar(marcada).await;
    assert_eq!(g["impacto"]["resumo"], "2 dias: 10, 12/11");
    assert_eq!(g["impacto"]["dias"][0]["origem"], "manual");
    assert!(g["avisos"].as_array().unwrap().is_empty(), "{g}");

    let mut fora = corpo;
    fora["dias"] = json!(["2026-11-13"]);
    let (s, v) = a.pedir("administrativo", "POST", "/api/v1/ocorrencias", Some(fora)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
}

#[tokio::test]
async fn efeito_imutavel_depois_do_uso() {
    let a = ambiente();
    let p = a.pessoa("Uso de Tipo Exemplo", Escala::Expediente).await;
    // O "Atestado" da fatia 3 já nasceu com o efeito `atestado`.
    let tipos = a.ok("consulta", "GET", "/api/v1/ocorrencia-tipos", None).await;
    let atestado = tipos.as_array().unwrap().iter().find(|t| t["id"] == ATESTADO).unwrap();
    assert_eq!(atestado["efeito"], "atestado");

    let t = a
        .ok(
            "direcao",
            "POST",
            "/api/v1/ocorrencia-tipos",
            Some(json!({ "nome": "Falta Exemplo", "efeito": "falta", "classe_sensibilidade": "geral" })),
        )
        .await;
    let tid = t["id"].as_str().unwrap();
    // Sem uso, o efeito muda.
    a.ok(
        "direcao",
        "PATCH",
        &format!("/api/v1/ocorrencia-tipos/{tid}"),
        Some(json!({ "efeito": "falta_parcial" })),
    )
    .await;
    a.lancar(json!({ "pessoa_id": p, "tipo_id": tid, "inicio": "2026-11-10", "minutos": 90 })).await;
    let (s, v) = a
        .pedir(
            "direcao",
            "PATCH",
            &format!("/api/v1/ocorrencia-tipos/{tid}"),
            Some(json!({ "efeito": "falta" })),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "{v}");
    assert_eq!(v["erro"], "efeito_em_uso");
    // O nome ainda muda.
    a.ok(
        "direcao",
        "PATCH",
        &format!("/api/v1/ocorrencia-tipos/{tid}"),
        Some(json!({ "nome": "Saída Exemplo" })),
    )
    .await;
}

#[tokio::test]
async fn duplicata_provavel_conflito_por_campo_e_desfazer() {
    let a = ambiente();
    let p = a.pessoa("Duplicada Grade Exemplo", Escala::Expediente).await;
    let corpo = json!({ "pessoa_id": p, "tipo_id": FALTA, "inicio": "2026-11-10", "fim": "2026-11-10" });
    let g1 = a.lancar(corpo.clone()).await;
    let id1 = g1["id"].as_str().unwrap().to_string();
    // A mesma de novo: grava, com aviso (não bloqueia).
    let g2 = a.lancar(corpo).await;
    assert!(g2["avisos"].as_array().unwrap().contains(&json!("duplicata_provavel")), "{g2}");
    assert_eq!(g2["duplicatas"][0]["id"], id1.as_str());
    let id2 = g2["id"].as_str().unwrap().to_string();

    // Conflito por campo: duas pessoas leem a mesma linha.
    let lida = a.ok("direcao", "GET", &format!("/api/v1/ocorrencias/{id1}"), None).await;
    let (dados, versao) = (lida["dados"].clone(), lida["versao"].clone());
    let mut outra = dados.clone();
    outra["observacao"] = json!("Corrigida pelo administrativo");
    outra["versao"] = versao.clone();
    a.ok("administrativo", "PUT", &format!("/api/v1/ocorrencias/{id1}"), Some(outra)).await;
    // Campo diferente, versão velha, com `anterior`: aceita e mantém a observação da outra.
    let mut minha = dados.clone();
    minha["fim"] = json!("2026-11-11");
    minha["versao"] = versao.clone();
    minha["anterior"] = dados.clone();
    let g = a.ok("direcao", "PUT", &format!("/api/v1/ocorrencias/{id1}"), Some(minha)).await;
    assert_eq!(g["versao"], 3);
    let agora = a.ok("direcao", "GET", &format!("/api/v1/ocorrencias/{id1}"), None).await;
    assert_eq!(agora["fim"], "2026-11-11");
    assert_eq!(agora["observacao"], "Corrigida pelo administrativo");
    // Mesmo campo: conflito.
    let mut mesma = dados.clone();
    mesma["observacao"] = json!("Corrigida pela direção");
    mesma["versao"] = versao.clone();
    mesma["anterior"] = dados.clone();
    let (s, v) = a.pedir("direcao", "PUT", &format!("/api/v1/ocorrencias/{id1}"), Some(mesma)).await;
    assert_eq!(s, StatusCode::CONFLICT, "{v}");
    assert_eq!(v["erro"], "conflito_campo");
    // Sem `anterior`, versão velha é conflito do registro inteiro.
    let mut velha = dados;
    velha["versao"] = versao;
    let (s, v) = a.pedir("direcao", "PUT", &format!("/api/v1/ocorrencias/{id1}"), Some(velha)).await;
    assert_eq!((s, v["erro"].as_str()), (StatusCode::CONFLICT, Some("registro_alterado")));

    // Desfazer de um nível: a última ação foi da Direção; o Administrativo não desfaz.
    let (s, v) =
        a.pedir("administrativo", "POST", &format!("/api/v1/ocorrencias/{id1}/desfazer"), None).await;
    assert_eq!((s, v["erro"].as_str()), (StatusCode::CONFLICT, Some("nada_a_desfazer")));
    let d = a.ok("direcao", "POST", &format!("/api/v1/ocorrencias/{id1}/desfazer"), None).await;
    assert_eq!(d["desfeita"], "edicao");
    assert_eq!(d["linha"]["fim"], "2026-11-10");
    assert_eq!(d["linha"]["observacao"], "Corrigida pelo administrativo");
    let (s, _) = a.pedir("direcao", "POST", &format!("/api/v1/ocorrencias/{id1}/desfazer"), None).await;
    assert_eq!(s, StatusCode::CONFLICT, "um nível só");
    // Desfazer a criação da duplicata: a linha sai.
    let d = a.ok("administrativo", "POST", &format!("/api/v1/ocorrencias/{id2}/desfazer"), None).await;
    assert_eq!(d["desfeita"], "criacao");
    let pag = a.ok("direcao", "GET", "/api/v1/ocorrencias?competencia=2026-11", None).await;
    assert_eq!(pag["total"], 1);
}

#[tokio::test]
async fn colar_com_nome_desconhecido_e_desfazer_o_lote() {
    let a = ambiente();
    let e = a.equipe("D1", "D", "2026-11-02").await;
    let joao = a.pessoa("João Colado Exemplo", Escala::Plantao(&e)).await;
    a.pessoa("Maria Colada Exemplo", Escala::Expediente).await;
    a.pessoa("Joana Outra Exemplo", Escala::Expediente).await;

    let previa = a
        .ok(
            "administrativo",
            "POST",
            "/api/v1/ocorrencias/colar/previa",
            Some(json!({ "ano": 2026, "linhas": [
                { "pessoa": "joao colado exemplo", "tipo": "F", "inicio": "04/11" },
                { "pessoa": "Joa Desconhecido", "tipo": "Falta", "inicio": "05/11/2026" },
                { "pessoa": "Maria Colada Exemplo", "tipo": "Atestado", "inicio": "2026-11-09", "fim": "10/11" },
            ] })),
        )
        .await;
    assert_eq!(previa["validas"], 2, "{previa}");
    let l = &previa["linhas"];
    assert_eq!(l[0]["pessoa"]["pessoa_id"], joao.as_str());
    assert_eq!(l[0]["impacto"]["resumo"], "1 plantão: 04/11");
    assert!(l[1]["erro"].as_str().unwrap().contains("não encontrada"), "{}", l[1]);
    assert!(l[1]["pessoa"].is_null());
    assert!(!l[1]["sugestoes"].as_array().unwrap().is_empty(), "sugere quem tem \"joa\" no nome");
    assert_eq!(a.contar("SELECT count(*) FROM ocorrencia"), 0, "a prévia não grava");

    // Tudo ou nada: uma linha sem pessoa derruba a gravação inteira.
    let todas: Vec<Value> = l.as_array().unwrap().iter().map(|x| x["dados"].clone()).collect();
    let (s, v) = a
        .pedir("administrativo", "POST", "/api/v1/ocorrencias/colar", Some(json!({ "linhas": todas })))
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(v["erro"], "colagem_invalida");
    assert_eq!(a.contar("SELECT count(*) FROM ocorrencia"), 0);

    // Escolhendo a sugestão, grava as três num lote.
    let mut escolhidas = todas.clone();
    escolhidas[1]["pessoa_id"] = l[1]["sugestoes"][0]["pessoa_id"].clone();
    let (s, g) = a
        .pedir("administrativo", "POST", "/api/v1/ocorrencias/colar", Some(json!({ "linhas": escolhidas })))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{g}");
    assert_eq!(g["ids"].as_array().unwrap().len(), 3);
    assert_eq!(a.contar("SELECT count(DISTINCT lote_id) FROM auditoria WHERE entidade = 'ocorrencia'"), 1);
    let lote = g["lote_id"].as_str().unwrap();
    a.ok("administrativo", "POST", &format!("/api/v1/lotes/{lote}/desfazer"), None).await;
    let pag = a.ok("direcao", "GET", "/api/v1/ocorrencias?competencia=2026-11", None).await;
    assert_eq!(pag["total"], 0);

    // Sugestão de pessoa: quem estava escalado na data vem primeiro (domingo: só o plantão).
    let s =
        a.ok("administrativo", "GET", "/api/v1/ocorrencias/sugestoes?texto=jo&data=2026-11-08", None).await;
    assert_eq!(s[0]["pessoa_id"], joao.as_str());
    assert_eq!(s[0]["escalado"], true);
}

/// "Até" vazio no colar: afastamento fica aberto (sem volta); falta e atestado, um dia só.
#[tokio::test]
async fn colar_afastamento_sem_ate_fica_aberto_e_os_outros_efeitos_um_dia() {
    let a = ambiente();
    a.pessoa("Ana Aberta Exemplo", Escala::Expediente).await;
    a.pessoa("Bia Falta Exemplo", Escala::Expediente).await;
    let linhas = json!([
        { "pessoa": "Ana Aberta Exemplo", "tipo": "Outro afastamento", "inicio": "2026-12-08" },
        { "pessoa": "Ana Aberta Exemplo", "tipo": "Outro afastamento", "inicio": "2026-11-02", "fim": "2026-11-04" },
        { "pessoa": "Bia Falta Exemplo", "tipo": "Falta", "inicio": "2026-12-09" },
        { "pessoa": "Bia Falta Exemplo", "tipo": "Atestado", "inicio": "2026-12-10", "fim": "   " },
    ]);
    let previa = a
        .ok("administrativo", "POST", "/api/v1/ocorrencias/colar/previa", Some(json!({ "linhas": linhas })))
        .await;
    let l = &previa["linhas"];
    assert_eq!(previa["validas"], 4, "{previa}");
    assert_eq!(
        (l[0]["sem_volta"].clone(), l[0]["fim"].clone(), l[0]["dados"]["fim"].clone()),
        (json!(true), Value::Null, Value::Null)
    );
    assert_eq!(
        (l[1]["sem_volta"].clone(), l[1]["dados"]["fim"].clone()),
        (json!(false), json!("2026-11-04"))
    );
    for i in [2, 3] {
        assert_eq!(l[i]["sem_volta"], false, "{}", l[i]);
        assert_eq!(l[i]["dados"]["fim"], l[i]["dados"]["inicio"], "um dia só: {}", l[i]);
    }

    let dados: Vec<Value> = l.as_array().unwrap().iter().map(|x| x["dados"].clone()).collect();
    let (s, g) = a
        .pedir("administrativo", "POST", "/api/v1/ocorrencias/colar", Some(json!({ "linhas": dados })))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{g}");
    assert_eq!(
        a.contar("SELECT count(*) FROM ocorrencia WHERE fim IS NULL"),
        1,
        "só o afastamento sem \"até\""
    );
    assert_eq!(a.contar("SELECT count(*) FROM ocorrencia WHERE fim = inicio"), 2, "falta e atestado, um dia");
}

#[tokio::test]
async fn extras_valor_padrao_motivo_cobre_externo_e_terceirizado() {
    let a = ambiente();
    let interno = a.pessoa("Interno Extra Exemplo", Escala::Expediente).await;
    let faltou = a.pessoa("Faltou Exemplo", Escala::Expediente).await;
    let falta = a
        .lancar(json!({ "pessoa_id": faltou, "tipo_id": FALTA, "inicio": "2026-12-10", "fim": "2026-12-10" }))
        .await;
    let falta = falta["id"].as_str().unwrap();

    // Valor diferente do padrão (R$ 150,00 desde 07/12/2026) sem motivo: recusado.
    let base = json!({ "pessoa_id": interno, "tipo_id": EXTRA, "inicio": "2026-12-08",
                       "extra": { "modalidade": "interno_por_fora", "valor_centavos": 20000 } });
    let (s, v) = a.pedir("administrativo", "POST", "/api/v1/ocorrencias", Some(base.clone())).await;
    assert_eq!(
        (s, v["erro"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("motivo_obrigatorio")),
        "{v}"
    );
    let mut com_motivo = base.clone();
    com_motivo["extra"]["valor_motivo"] = json!("Plantão em dobro combinado (exemplo)");
    a.lancar(com_motivo).await;

    // Sem valor: o padrão do parâmetro. Cobre uma falta de outra data: grava com aviso.
    let g = a
        .lancar(json!({ "pessoa_id": interno, "tipo_id": EXTRA, "inicio": "2026-12-12", "cobre_ocorrencia_id": falta,
                        "extra": { "modalidade": "interno_por_fora" } }))
        .await;
    assert!(g["avisos"].as_array().unwrap().contains(&json!("cobre_outra_data")), "{g}");
    let id = g["id"].as_str().unwrap();
    let l = a.ok("administrativo", "GET", &format!("/api/v1/ocorrencias/{id}"), None).await;
    assert_eq!(l["extra"]["valor_centavos"], 15000);
    assert_eq!(l["extra"]["padrao"], 15000);
    assert_eq!(l["extra"]["pagamento"], "a_pagar");
    assert_eq!(l["cobre"]["id"], falta);
    let l = a.ok("consulta", "GET", &format!("/api/v1/ocorrencias/{id}"), None).await;
    assert!(l["extra"]["valor_centavos"].is_null(), "a Consulta não vê valores");
    // A ausência coberta não sai enquanto o extra apontar para ela.
    let (s, v) =
        a.pedir("administrativo", "POST", &format!("/api/v1/ocorrencias/{falta}/excluir"), None).await;
    assert_eq!((s, v["erro"].as_str()), (StatusCode::CONFLICT, Some("ocorrencia_coberta")));

    // Interno no contracheque: só o percentual (60,67%), sem valor nem PIX.
    let g = a
        .lancar(json!({ "pessoa_id": interno, "tipo_id": EXTRA, "inicio": "2026-12-14",
                        "extra": { "modalidade": "interno_holerite" } }))
        .await;
    let l = a.ok("direcao", "GET", &format!("/api/v1/ocorrencias/{}", g["id"].as_str().unwrap()), None).await;
    assert_eq!(l["extra"]["percentual"], 6067);
    assert!(l["extra"]["valor_centavos"].is_null());
    assert!(l["extra"]["pagamento"].is_null());

    // Externo na emergência com pessoa nova inline (D31: nome, telefone e PIX).
    let g = a
        .lancar(json!({ "tipo_id": EXTRA, "inicio": "2026-12-15",
                        "extra": { "modalidade": "externo_emergencia", "pagamento": "pago", "pago_em": "2026-12-20" },
                        "externo_novo": { "nome": "Externa Emergência Exemplo", "telefone": "(00) 0000-0091",
                                          "pix_chave": "externa-ficticia@exemplo.invalid" } }))
        .await;
    let externa = g["pessoa_id"].as_str().unwrap();
    let perfil = a.ok("direcao", "GET", &format!("/api/v1/pessoas/{externa}"), None).await;
    assert_eq!(perfil["vinculos"][0]["tipo"], "externo_extra", "{perfil}");
    // Extra interno para pessoa externa: recusado.
    let (s, _) = a
        .pedir(
            "administrativo",
            "POST",
            "/api/v1/ocorrencias",
            Some(json!({ "pessoa_id": externa, "tipo_id": EXTRA, "inicio": "2026-12-16",
                         "extra": { "modalidade": "interno_por_fora" } })),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    // Terceirizado: sem pessoa, com o fornecedor; padrão R$ 230,00.
    let f = a
        .ok(
            "administrativo",
            "POST",
            "/api/v1/fornecedores",
            Some(json!({ "nome": "Empresa Exemplo de Cuidados" })),
        )
        .await;
    let g = a
        .lancar(json!({ "tipo_id": EXTRA, "inicio": "2026-12-17",
                        "extra": { "modalidade": "terceirizado", "fornecedor_id": f["id"] } }))
        .await;
    assert!(g["pessoa_id"].is_null());
    let l = a.ok("direcao", "GET", &format!("/api/v1/ocorrencias/{}", g["id"].as_str().unwrap()), None).await;
    assert_eq!(l["extra"]["valor_centavos"], 23000);
    assert_eq!(l["pessoa_nome"], "Empresa Exemplo de Cuidados (terceirizado)");
    let fs = a.ok("consulta", "GET", "/api/v1/fornecedores", None).await;
    assert_eq!(fs[0]["em_uso"], 1);

    // Consulta não lança.
    let (s, _) = a
        .pedir(
            "consulta",
            "POST",
            "/api/v1/ocorrencias",
            Some(json!({ "pessoa_id": interno, "tipo_id": FALTA, "inicio": "2026-12-01" })),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // Parâmetros: só a Direção muda, a partir de uma data posterior; o histórico fica.
    let novo = json!({ "valor": 16000, "a_partir_de": "2027-01-01", "motivo": "Reajuste fictício" });
    let (s, _) = a
        .pedir("administrativo", "PUT", "/api/v1/parametros/extra_interno_por_fora", Some(novo.clone()))
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let p = a.ok("direcao", "PUT", "/api/v1/parametros/extra_interno_por_fora", Some(novo)).await;
    assert_eq!(p["historico"].as_array().unwrap().len(), 2);
    assert_eq!(p["historico"][1]["fim"], "2027-01-01");
    let (s, v) = a
        .pedir(
            "direcao",
            "PUT",
            "/api/v1/parametros/extra_interno_por_fora",
            Some(json!({ "valor": 1, "a_partir_de": "2026-12-20" })),
        )
        .await;
    assert_eq!((s, v["erro"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("vigencia_anterior")));
    // Extra de janeiro de 2027 pega o novo padrão.
    let g = a
        .lancar(json!({ "pessoa_id": interno, "tipo_id": EXTRA, "inicio": "2027-01-05",
                        "extra": { "modalidade": "interno_por_fora" } }))
        .await;
    let l = a.ok("direcao", "GET", &format!("/api/v1/ocorrencias/{}", g["id"].as_str().unwrap()), None).await;
    assert_eq!(l["extra"]["valor_centavos"], 16000);
}

#[tokio::test]
async fn anexo_na_linha_e_zip_dos_atestados_registrado() {
    let a = ambiente();
    let p = a.pessoa("Atestado Anexo Exemplo", Escala::Expediente).await;
    let q = a.pessoa("Atestado Outro Exemplo", Escala::Expediente).await;
    let g1 = a
        .lancar(json!({ "pessoa_id": p, "tipo_id": ATESTADO, "inicio": "2026-11-27", "fim": "2026-12-02" }))
        .await;
    a.lancar(json!({ "pessoa_id": q, "tipo_id": ATESTADO, "inicio": "2026-11-05", "fim": "2026-11-06" }))
        .await;

    // Sem anexo nenhum: nada a baixar.
    let (s, _, b) = a
        .bruto(
            "administrativo",
            "GET",
            "/api/v1/ocorrencias/atestados/anexos?competencia=2026-11",
            None,
            false,
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{}", String::from_utf8_lossy(&b));

    let (s, _, b) =
        a.bruto("administrativo", "POST", "/api/v1/arquivos", Some(Body::from(pdf(1))), false).await;
    assert_eq!(s, StatusCode::CREATED, "{}", String::from_utf8_lossy(&b));
    let sha = serde_json::from_slice::<Value>(&b).unwrap()["sha256"].as_str().unwrap().to_string();
    let id1 = g1["id"].as_str().unwrap();
    let (s, v) = a
        .pedir(
            "administrativo",
            "POST",
            &format!("/api/v1/ocorrencias/{id1}/anexos"),
            Some(json!({ "arquivos": [{ "sha256": sha, "nome_original": "atestado.pdf" }] })),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let l = a.ok("administrativo", "GET", &format!("/api/v1/ocorrencias/{id1}"), None).await;
    assert_eq!((l["anexos"].as_i64(), l["sem_anexo"].as_bool()), (Some(1), Some(false)));

    // Consulta não baixa; Administrativo baixa e o acesso fica registrado com os ids.
    let (s, _, _) = a
        .bruto("consulta", "GET", "/api/v1/ocorrencias/atestados/anexos?competencia=2026-12", None, false)
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, cab, bytes) = a
        .bruto(
            "administrativo",
            "GET",
            "/api/v1/ocorrencias/atestados/anexos?competencia=2026-12",
            None,
            false,
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(cab[header::CONTENT_TYPE], "application/zip");
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    assert_eq!(zip.len(), 1);
    let mut dentro = Vec::new();
    zip.by_index(0).unwrap().read_to_end(&mut dentro).unwrap();
    assert_eq!(dentro, pdf(1));
    let alvo: String = a
        .estado
        .banco
        .ler_sync(|c| {
            Ok(c.query_row("SELECT alvo FROM acesso_sensivel WHERE tipo = 'zip'", [], |r| r.get(0))?)
        })
        .unwrap();
    let alvo: Value = serde_json::from_str(&alvo).unwrap();
    assert_eq!(alvo["n"], 1);
    assert_eq!(alvo["documentos"][0], v["documento_id"]);
    assert_eq!(alvo["competencia"], "2026-12");
}

#[tokio::test]
async fn fim_vazio_e_o_proprio_dia_salvo_afastamento_sem_volta() {
    let a = ambiente();
    let p = a.pessoa("Fim Vazio Exemplo", Escala::Expediente).await;
    // Falta em 03/11 (terça) sem fim: um dia, sem aviso de período aberto.
    let g = a.lancar(json!({ "pessoa_id": p, "tipo_id": FALTA, "inicio": "2026-11-03" })).await;
    assert_eq!(g["impacto"]["resumo"], "1 dia: 03/11", "{g}");
    assert!(g["avisos"].as_array().unwrap().is_empty(), "{g}");
    // Outra falta dias depois não é duplicata, e a de 03/11 não aparece em dezembro.
    let g = a.lancar(json!({ "pessoa_id": p, "tipo_id": FALTA, "inicio": "2026-11-10" })).await;
    assert!(g["duplicatas"].as_array().unwrap().is_empty(), "{g}");
    let dez = a.ok("direcao", "GET", "/api/v1/ocorrencias?competencia=2026-12", None).await;
    assert_eq!(dez["total"], 0, "{dez}");

    // Afastamento sem volta: aberto, sem dias contados, e aparece nos meses seguintes.
    let t = a
        .ok(
            "direcao",
            "POST",
            "/api/v1/ocorrencia-tipos",
            Some(json!({ "nome": "Afastamento Exemplo", "efeito": "afastamento", "classe_sensibilidade": "geral" })),
        )
        .await;
    let g = a.lancar(json!({ "pessoa_id": p, "tipo_id": t["id"], "inicio": "2026-11-20" })).await;
    assert!(g["avisos"].as_array().unwrap().contains(&json!("periodo_aberto")), "{g}");
    assert_eq!(g["impacto"]["dias"], json!([]));
    let dez = a.ok("direcao", "GET", "/api/v1/ocorrencias?competencia=2026-12", None).await;
    assert_eq!(dez["total"], 1, "{dez}");
}

#[tokio::test]
async fn exportar_ocorrencias_do_mes_em_csv_e_xlsx() {
    let a = ambiente();
    let p = a.pessoa("Exporta Exemplo", Escala::Expediente).await;
    let q = a.pessoa("=Formula Exemplo", Escala::Expediente).await;
    a.lancar(json!({ "pessoa_id": p, "tipo_id": ATESTADO, "inicio": "2026-11-05", "fim": "2026-11-06" }))
        .await;
    a.lancar(json!({ "pessoa_id": q, "tipo_id": ATESTADO, "inicio": "2026-11-10", "observacao": "=1+1" }))
        .await;
    a.lancar(json!({ "pessoa_id": p, "tipo_id": ATESTADO, "inicio": "2026-12-10" })).await;

    let (s, cab, b) = a
        .bruto("administrativo", "GET", "/api/v1/ocorrencias/exportar?competencia=2026-11", None, false)
        .await;
    assert_eq!(s, StatusCode::OK, "{}", String::from_utf8_lossy(&b));
    assert!(cab[header::CONTENT_TYPE].to_str().unwrap().starts_with("text/csv"));
    assert!(cab[header::CONTENT_DISPOSITION].to_str().unwrap().contains("ocorrencias-2026-11.csv"));
    let texto = String::from_utf8(b).unwrap();
    let linhas: Vec<&str> = texto.trim_end().split("\r\n").collect();
    assert_eq!(linhas.len(), 3, "{texto}"); // cabeçalho + 2 de novembro; a de dezembro fica fora
    assert!(linhas[0].contains("Pessoa") && linhas[0].contains("Observação"));
    assert!(texto.contains("Exporta Exemplo") && texto.contains("05/11/2026"));
    assert!(texto.contains("'=Formula Exemplo") && texto.contains("'=1+1"), "fórmula neutralizada: {texto}");

    // Filtro por pessoa e XLSX.
    let (s, cab, b) = a
        .bruto(
            "direcao",
            "GET",
            &format!("/api/v1/ocorrencias/exportar?competencia=2026-11&pessoa={p}&formato=xlsx"),
            None,
            false,
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    assert!(cab[header::CONTENT_TYPE].to_str().unwrap().contains("spreadsheetml"));
    assert_eq!(&b[..2], b"PK");

    let (s, _, _) =
        a.bruto("consulta", "GET", "/api/v1/ocorrencias/exportar?competencia=2026-11", None, false).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _, _) = a
        .bruto("direcao", "GET", "/api/v1/ocorrencias/exportar?competencia=2026-11&formato=pdf", None, false)
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    // "Quem": Desligados não tem ninguém aqui, então só o cabeçalho; Equipe atual mantém as duas de novembro.
    let (s, _, b) = a
        .bruto(
            "direcao",
            "GET",
            "/api/v1/ocorrencias/exportar?competencia=2026-11&quem=desligados",
            None,
            false,
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(String::from_utf8(b).unwrap().trim_end().split("\r\n").count(), 1);
    let (s, _, b) = a
        .bruto(
            "direcao",
            "GET",
            "/api/v1/ocorrencias/exportar?competencia=2026-11&quem=equipe_atual",
            None,
            false,
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(String::from_utf8(b).unwrap().trim_end().split("\r\n").count(), 3);
    let (s, _, _) = a
        .bruto("direcao", "GET", "/api/v1/ocorrencias/exportar?competencia=2026-11&quem=xis", None, false)
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}
