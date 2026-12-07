//! Matriz papel × rota (critério de aceite da F0, ADR 0013).
//!
//! Percorre **todas** as operações do contrato OpenAPI e confere o status de cada uma para o
//! anônimo, para cada papel e para quem está com a troca de senha pendente. Falha se o contrato
//! ganhar uma rota sem entrada em [`MATRIZ`] (ou se a matriz citar uma rota que não existe).
//!
//! Cada chamada usa uma sessão nova, aberta direto no banco, e alvos criados na hora: rotas que
//! encerram a sessão ou revogam algo não atrapalham as seguintes.

use std::collections::BTreeSet;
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
use zeris_servidor::erro::Erro;
use zeris_servidor::http::{Estado, rotas};
use zeris_servidor::{auth, cadastros, contas, foto, migracoes, pessoas};

const ORIGEM: &str = "http://127.0.0.1:8480";
const SENHA: &str = "senha-sintetica-123";

/// Quem pode chamar a rota.
#[derive(Debug, Clone, Copy)]
enum Acesso {
    /// Qualquer um, sem sessão.
    Publico,
    /// Qualquer sessão válida, mesmo com troca de senha pendente (extrator `Sessao`).
    Sessao,
    /// Sessão válida e sem troca pendente, qualquer papel (extrator `Autenticado`).
    Autenticado,
    /// Direção e Administrativo (quem edita dados), sem troca pendente.
    Edicao,
    /// Só Direção, sem troca pendente.
    Direcao,
}

/// `(método, caminho do contrato, acesso, status de quem pode)`.
const MATRIZ: &[(&str, &str, Acesso, u16)] = &[
    ("get", "/health/ready", Acesso::Publico, 200),
    ("post", "/api/v1/sessao", Acesso::Publico, 200),
    ("delete", "/api/v1/sessao", Acesso::Sessao, 204),
    ("get", "/api/v1/eu", Acesso::Sessao, 200),
    ("post", "/api/v1/eu/senha", Acesso::Sessao, 200),
    ("get", "/api/v1/eu/sessoes", Acesso::Autenticado, 200),
    ("delete", "/api/v1/eu/sessoes/{id}", Acesso::Autenticado, 204),
    ("get", "/api/v1/eu/preferencias", Acesso::Autenticado, 200),
    ("patch", "/api/v1/eu/preferencias", Acesso::Autenticado, 200),
    ("put", "/api/v1/eu/foto", Acesso::Autenticado, 200),
    ("delete", "/api/v1/eu/foto", Acesso::Autenticado, 204),
    ("get", "/api/v1/usuarios/{id}/foto", Acesso::Autenticado, 200),
    ("get", "/api/v1/sistema/protecao", Acesso::Autenticado, 200),
    ("get", "/api/v1/sistema/estado", Acesso::Direcao, 200),
    ("get", "/api/v1/instalacao", Acesso::Publico, 200),
    // Com usuários no banco, a configuração inicial responde 409 para todos (nunca 401/403).
    ("post", "/api/v1/instalacao", Acesso::Publico, 409),
    ("patch", "/api/v1/instalacao", Acesso::Direcao, 200),
    ("post", "/api/v1/convites/consultar", Acesso::Publico, 200),
    ("post", "/api/v1/convites/aceitar", Acesso::Publico, 200),
    ("get", "/api/v1/convites", Acesso::Direcao, 200),
    ("post", "/api/v1/convites", Acesso::Direcao, 200),
    ("delete", "/api/v1/convites/{id}", Acesso::Direcao, 204),
    ("get", "/api/v1/usuarios", Acesso::Direcao, 200),
    ("patch", "/api/v1/usuarios/{id}", Acesso::Direcao, 200),
    ("post", "/api/v1/usuarios/{id}/redefinicao", Acesso::Direcao, 200),
    ("get", "/api/v1/usuarios/{id}/sessoes", Acesso::Direcao, 200),
    ("delete", "/api/v1/usuarios/{id}/sessoes/{sid}", Acesso::Direcao, 204),
    // F1, fatia 1: pessoas, vínculos e cadastros.
    ("get", "/api/v1/pessoas", Acesso::Autenticado, 200),
    ("post", "/api/v1/pessoas", Acesso::Edicao, 201),
    ("post", "/api/v1/pessoas/readmissao/busca", Acesso::Edicao, 200),
    ("get", "/api/v1/pessoas/{id}", Acesso::Autenticado, 200),
    ("patch", "/api/v1/pessoas/{id}", Acesso::Edicao, 200),
    // Consulta não vê a classe `pessoal`: não revela CPF.
    ("post", "/api/v1/pessoas/{id}/revelar", Acesso::Edicao, 200),
    ("post", "/api/v1/pessoas/{id}/readmitir", Acesso::Edicao, 201),
    ("post", "/api/v1/vinculos/{id}/desligar", Acesso::Edicao, 200),
    ("post", "/api/v1/vinculos/{id}/cargo", Acesso::Edicao, 200),
    ("post", "/api/v1/vinculos/{id}/escala", Acesso::Edicao, 200),
    ("post", "/api/v1/vinculos/{id}/salario", Acesso::Edicao, 200),
    ("patch", "/api/v1/vigencias/{tabela}/{id}", Acesso::Edicao, 204),
    ("get", "/api/v1/cargos", Acesso::Autenticado, 200),
    ("post", "/api/v1/cargos", Acesso::Direcao, 201),
    ("patch", "/api/v1/cargos/{id}", Acesso::Direcao, 200),
    ("post", "/api/v1/cargos/{id}/salario", Acesso::Direcao, 200),
    ("get", "/api/v1/equipes", Acesso::Autenticado, 200),
    ("post", "/api/v1/equipes", Acesso::Direcao, 201),
    ("patch", "/api/v1/equipes/{id}", Acesso::Direcao, 200),
    ("post", "/api/v1/equipes/{id}/ancora", Acesso::Direcao, 200),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Persona {
    Anonimo,
    Direcao,
    Administrativo,
    Consulta,
    /// Direção com troca de senha pendente (conta criada pelo terminal).
    TrocaPendente,
}

const PERSONAS: [Persona; 5] =
    [Persona::Anonimo, Persona::Direcao, Persona::Administrativo, Persona::Consulta, Persona::TrocaPendente];

impl Persona {
    fn login(self) -> Option<&'static str> {
        match self {
            Persona::Anonimo => None,
            Persona::Direcao => Some("direcao"),
            Persona::Administrativo => Some("administrativo"),
            Persona::Consulta => Some("consulta"),
            Persona::TrocaPendente => Some("pendente"),
        }
    }
}

fn esperado(acesso: Acesso, ok: u16, p: Persona) -> u16 {
    match (acesso, p) {
        (Acesso::Publico, _) => ok,
        (_, Persona::Anonimo) => 401,
        (Acesso::Sessao, _) => ok,
        (_, Persona::TrocaPendente) => 403,
        (Acesso::Autenticado, _) => ok,
        (Acesso::Edicao, Persona::Direcao | Persona::Administrativo) => ok,
        (Acesso::Edicao, _) => 403,
        (Acesso::Direcao, Persona::Direcao) => ok,
        (Acesso::Direcao, _) => 403,
    }
}

/// Operações do contrato versionado (gerado do código), como `(método, caminho)`.
fn operacoes_do_contrato() -> BTreeSet<(String, String)> {
    let contrato: Value = serde_json::from_str(&zeris_servidor::api::json()).unwrap();
    let mut ops = BTreeSet::new();
    for (caminho, item) in contrato["paths"].as_object().unwrap() {
        for metodo in item.as_object().unwrap().keys() {
            if ["get", "post", "put", "patch", "delete", "head", "options"].contains(&metodo.as_str()) {
                ops.insert((metodo.clone(), caminho.clone()));
            }
        }
    }
    ops
}

#[test]
fn toda_rota_do_contrato_esta_na_matriz() {
    let contrato = operacoes_do_contrato();
    let matriz: BTreeSet<(String, String)> =
        MATRIZ.iter().map(|(m, c, _, _)| (m.to_string(), c.to_string())).collect();
    let sem_entrada: Vec<_> = contrato.difference(&matriz).collect();
    let fantasmas: Vec<_> = matriz.difference(&contrato).collect();
    assert!(sem_entrada.is_empty(), "rotas do contrato sem entrada na matriz papel × rota: {sem_entrada:?}");
    assert!(fantasmas.is_empty(), "a matriz cita rotas que não existem no contrato: {fantasmas:?}");
    assert_eq!(MATRIZ.len(), matriz.len(), "entrada repetida na matriz");
}

struct Ambiente {
    _dir: tempfile::TempDir,
    estado: Estado,
    alvo_id: String,
    /// Pessoa e cargo sintéticos, criados uma vez.
    pessoa_id: String,
    cargo_id: String,
}

fn ambiente() -> Ambiente {
    let dir = tempfile::tempdir().unwrap();
    let mut config = Config::para_dir(dir.path());
    config.cookie_seguro = false;
    let banco = Banco::abrir(&config.caminho_banco()).unwrap();
    banco.com_conexao_escrita(|c| migracoes::migrar(c, &config.dir_snapshots())).unwrap();
    let alvo_id = banco
        .escrever_sync(|tx| {
            let criar = |login: &str, papel: Papel, trocar_senha: bool| {
                auth::criar_usuario(
                    tx,
                    auth::NovoUsuario { login, nome: "Pessoa Sintética", papel, senha: SENHA, trocar_senha },
                    auth::Autor::Nenhum,
                    "teste",
                    None,
                )
            };
            criar("direcao", Papel::Direcao, false)?;
            criar("administrativo", Papel::Administrativo, false)?;
            criar("consulta", Papel::Consulta, false)?;
            criar("pendente", Papel::Direcao, true)?;
            criar("alvo", Papel::Consulta, false)
        })
        .unwrap();
    let blobs =
        ArmazemBlobs::abrir(&config.dir_blobs(), &config.dir_tmp(), config.limite_upload_bytes).unwrap();
    // O alvo já tem foto, para a leitura responder 200.
    let blob = blobs.gravar(foto::processar(&png_sintetico()).unwrap().as_slice()).unwrap();
    banco.escrever_sync(|tx| foto::definir(tx, &alvo_id, &blob)).unwrap();
    let (pessoa_id, cargo_id) = banco
        .escrever_sync(|tx| {
            let direcao = contas::usuario_por_login(tx, "direcao")?;
            let cargo = cadastros::criar_cargo(
                tx,
                &direcao,
                &serde_json::from_value(json!({ "nome": "Cargo Sintético" })).unwrap(),
            )?;
            let p = pessoas::criar(tx, &direcao, &nova_pessoa("Pessoa Matriz", &cargo), "teste")?;
            let cpf = zeris_dominio::Cpf::de_base([3, 1, 4, 1, 5, 9, 2, 6, 5]).unwrap();
            tx.execute("UPDATE pessoa SET cpf = ?1 WHERE id = ?2", [cpf.digitos(), &p.id])?;
            Ok((p.id, cargo))
        })
        .unwrap();
    Ambiente { _dir: dir, estado: Estado::novo(banco, blobs, config), alvo_id, pessoa_id, cargo_id }
}

fn nova_pessoa(nome: &str, cargo: &str) -> pessoas::NovaPessoa {
    serde_json::from_value(
        json!({ "nome": nome, "tipo": "informal", "inicio": "2026-01-01", "cargo_id": cargo }),
    )
    .unwrap()
}

/// Executa no banco como a Direção.
fn como_direcao<T>(a: &Ambiente, f: impl FnOnce(&rusqlite::Transaction<'_>, &str) -> Result<T, Erro>) -> T {
    a.estado
        .banco
        .escrever_sync(|tx| {
            let direcao = contas::usuario_por_login(tx, "direcao")?;
            f(tx, &direcao)
        })
        .unwrap()
}

/// Pessoa nova com vínculo informal aberto desde 01/01/2026: `(pessoa, vínculo)`.
fn vinculo_novo(a: &Ambiente, n: usize) -> (String, String) {
    let cargo = a.cargo_id.clone();
    como_direcao(a, |tx, d| {
        let c = pessoas::criar(tx, d, &nova_pessoa(&format!("Pessoa Exemplo {n}"), &cargo), "teste")?;
        Ok((c.id, c.vinculo_id))
    })
}

fn cargo_novo(a: &Ambiente, n: usize) -> String {
    como_direcao(a, |tx, d| {
        cadastros::criar_cargo(
            tx,
            d,
            &serde_json::from_value(json!({ "nome": format!("Cargo Novo {n}") })).unwrap(),
        )
    })
}

fn equipe_nova(a: &Ambiente, n: usize) -> String {
    como_direcao(a, |tx, d| {
        cadastros::criar_equipe(
            tx,
            d,
            &serde_json::from_value(json!({
                "codigo": format!("EQ{n}"), "turno": "D", "hora_inicio": "07:00", "hora_fim": "19:00",
                "ancora": "2026-01-01",
            }))
            .unwrap(),
        )
    })
}

/// PNG gerado na hora: um quadrado de uma cor só.
fn png_sintetico() -> Vec<u8> {
    let mut saida = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(8, 8, image::Rgb([30, 120, 130]))
        .write_to(&mut saida, image::ImageFormat::Png)
        .unwrap();
    saida.into_inner()
}

/// Sessão nova para o login, aberta direto no banco: `(cookie, id da sessão)`.
fn sessao_nova(a: &Ambiente, login: &str) -> (String, String) {
    let login = login.to_string();
    let s = a
        .estado
        .banco
        .escrever_sync(move |tx| {
            // A troca pendente é restaurada a cada chamada (a rota de troca de senha a desfaz).
            tx.execute("UPDATE usuario SET trocar_senha = (login = 'pendente') WHERE login = ?1", [&login])?;
            let id = contas::usuario_por_login(tx, &login)?;
            auth::abrir_sessao(tx, &id, "matriz", Duration::from_secs(3600))
        })
        .unwrap();
    (format!("zeris_sessao={}", s.token), s.sessao_id)
}

fn convite_novo(a: &Ambiente) -> contas::LinkGerado {
    a.estado
        .banco
        .escrever_sync(|tx| {
            let autor = contas::usuario_por_login(tx, "direcao")?;
            contas::criar_convite(tx, &autor, "Pessoa Convidada", Papel::Consulta)
        })
        .unwrap()
}

/// Caminho concreto e corpo válido para a operação; `sessao_id` é o da sessão da própria chamada.
fn preparar(a: &Ambiente, metodo: &str, caminho: &str, sessao_id: &str, n: usize) -> (String, Option<Value>) {
    let alvo = &a.alvo_id;
    match (metodo, caminho) {
        ("post", "/api/v1/sessao") => {
            (caminho.into(), Some(json!({ "login": "alvo", "senha": SENHA, "dispositivo": "matriz" })))
        }
        ("post", "/api/v1/eu/senha") => (
            caminho.into(),
            Some(json!({ "senha_atual": SENHA, "senha_nova": format!("senha-nova-{n}-sintetica") })),
        ),
        ("delete", "/api/v1/eu/sessoes/{id}") => (format!("/api/v1/eu/sessoes/{sessao_id}"), None),
        ("patch", "/api/v1/eu/preferencias") => (caminho.into(), Some(json!({ "tema": "claro" }))),
        ("post", "/api/v1/instalacao") => (
            caminho.into(),
            Some(
                json!({ "nome_instituicao": "Instituição Sintética", "nome": "Pessoa Sintética", "login": format!("inst{n}"), "senha": SENHA }),
            ),
        ),
        ("patch", "/api/v1/instalacao") => {
            (caminho.into(), Some(json!({ "nome_instituicao": "Instituição Sintética" })))
        }
        ("post", "/api/v1/convites/consultar") => {
            (caminho.into(), Some(json!({ "token": convite_novo(a).token })))
        }
        ("post", "/api/v1/convites/aceitar") => (
            caminho.into(),
            Some(json!({ "token": convite_novo(a).token, "login": format!("convidada{n}"), "senha": SENHA })),
        ),
        ("post", "/api/v1/convites") => {
            (caminho.into(), Some(json!({ "nome": "Pessoa Convidada", "papel": "consulta" })))
        }
        ("delete", "/api/v1/convites/{id}") => (format!("/api/v1/convites/{}", convite_novo(a).id), None),
        ("patch", "/api/v1/usuarios/{id}") => {
            (format!("/api/v1/usuarios/{alvo}"), Some(json!({ "nome": "Alvo Sintético" })))
        }
        ("post", "/api/v1/usuarios/{id}/redefinicao") => {
            (format!("/api/v1/usuarios/{alvo}/redefinicao"), None)
        }
        ("get", "/api/v1/usuarios/{id}/sessoes") => (format!("/api/v1/usuarios/{alvo}/sessoes"), None),
        ("delete", "/api/v1/usuarios/{id}/sessoes/{sid}") => {
            let (_, sid) = sessao_nova(a, "alvo");
            (format!("/api/v1/usuarios/{alvo}/sessoes/{sid}"), None)
        }
        ("get", "/api/v1/usuarios/{id}/foto") => (format!("/api/v1/usuarios/{alvo}/foto"), None),
        ("post", "/api/v1/pessoas") => (
            caminho.into(),
            Some(
                json!({ "nome": format!("Pessoa Nova {n}"), "tipo": "informal", "inicio": "2026-01-01", "cargo_id": a.cargo_id }),
            ),
        ),
        ("post", "/api/v1/pessoas/readmissao/busca") => (caminho.into(), Some(json!({ "busca": "exemplo" }))),
        ("get", "/api/v1/pessoas/{id}") => (format!("/api/v1/pessoas/{}", a.pessoa_id), None),
        ("patch", "/api/v1/pessoas/{id}") => {
            let id = a.pessoa_id.clone();
            let versao: i64 = a
                .estado
                .banco
                .ler_sync(move |c| {
                    Ok(c.query_row("SELECT versao FROM pessoa WHERE id = ?1", [&id], |r| r.get(0))?)
                })
                .unwrap();
            (
                format!("/api/v1/pessoas/{}", a.pessoa_id),
                Some(json!({ "campo": "apelido", "valor": format!("Apelido {n}"), "versao": versao })),
            )
        }
        ("post", "/api/v1/pessoas/{id}/revelar") => {
            (format!("/api/v1/pessoas/{}/revelar", a.pessoa_id), Some(json!({ "campo": "cpf" })))
        }
        ("post", "/api/v1/pessoas/{id}/readmitir") => {
            let (pessoa, vinculo) = vinculo_novo(a, n);
            como_direcao(a, |tx, d| {
                let fim: pessoas::Desligamento =
                    serde_json::from_value(json!({ "data": "2026-02-28", "motivo": "fim de contrato" }))
                        .unwrap();
                pessoas::desligar(tx, d, &vinculo, &fim, "teste")
            });
            (
                format!("/api/v1/pessoas/{pessoa}/readmitir"),
                Some(json!({ "tipo": "informal", "inicio": "2026-06-01", "cargo_id": a.cargo_id })),
            )
        }
        ("post", "/api/v1/vinculos/{id}/desligar") => (
            format!("/api/v1/vinculos/{}/desligar", vinculo_novo(a, n).1),
            Some(json!({ "data": "2026-03-31", "motivo": "pedido de demissão" })),
        ),
        ("post", "/api/v1/vinculos/{id}/cargo") => (
            format!("/api/v1/vinculos/{}/cargo", vinculo_novo(a, n).1),
            Some(json!({ "valor": cargo_novo(a, n), "a_partir_de": "2026-03-01", "tipo": "mudanca" })),
        ),
        ("post", "/api/v1/vinculos/{id}/escala") => (
            format!("/api/v1/vinculos/{}/escala", vinculo_novo(a, n).1),
            Some(
                json!({ "valor": { "tipo": "jornada_programada" }, "a_partir_de": "2026-03-01", "tipo": "mudanca" }),
            ),
        ),
        ("post", "/api/v1/vinculos/{id}/salario") => (
            format!("/api/v1/vinculos/{}/salario", vinculo_novo(a, n).1),
            Some(json!({ "valor": 250_000, "a_partir_de": "2026-02-01", "tipo": "mudanca" })),
        ),
        ("patch", "/api/v1/vigencias/{tabela}/{id}") => {
            let (_, vinculo) = vinculo_novo(a, n);
            let outro = cargo_novo(a, n);
            let linha: String = como_direcao(a, |tx, d| {
                let como = pessoas::ComoAlterar {
                    a_partir_de: "2026-03-01",
                    tipo: pessoas::TipoAlteracao::Mudanca,
                    motivo: None,
                    versao_vista: None,
                };
                pessoas::alterar_serie_vinculo(
                    tx,
                    d,
                    &vinculo,
                    pessoas::ValorVinculo::Cargo(Some(outro)),
                    como,
                )?;
                Ok(tx.query_row(
                    "SELECT id FROM vinculo_cargo WHERE vinculo_id = ?1 AND inicio = '2026-03-01'",
                    [&vinculo],
                    |r| r.get(0),
                )?)
            });
            (format!("/api/v1/vigencias/vinculo_cargo/{linha}"), Some(json!({ "inicio": "2026-02-15" })))
        }
        ("post", "/api/v1/cargos") => (caminho.into(), Some(json!({ "nome": format!("Cargo Criado {n}") }))),
        ("patch", "/api/v1/cargos/{id}") => (
            format!("/api/v1/cargos/{}", cargo_novo(a, n)),
            Some(json!({ "nome": format!("Cargo Renomeado {n}") })),
        ),
        ("post", "/api/v1/cargos/{id}/salario") => (
            format!("/api/v1/cargos/{}/salario", cargo_novo(a, n)),
            Some(json!({ "valor": 180_000, "a_partir_de": "2026-01-01", "tipo": "mudanca" })),
        ),
        ("post", "/api/v1/equipes") => (
            caminho.into(),
            Some(
                json!({ "codigo": format!("NOVA{n}"), "turno": "N", "hora_inicio": "19:00", "hora_fim": "07:00", "ancora": "2026-01-02" }),
            ),
        ),
        ("patch", "/api/v1/equipes/{id}") => {
            (format!("/api/v1/equipes/{}", equipe_nova(a, n)), Some(json!({ "nome": format!("Equipe {n}") })))
        }
        ("post", "/api/v1/equipes/{id}/ancora") => (
            format!("/api/v1/equipes/{}/ancora", equipe_nova(a, n)),
            Some(json!({ "valor": "2026-01-02", "a_partir_de": "2026-03-01", "tipo": "mudanca" })),
        ),
        (_, c) if !c.contains('{') => (c.into(), None),
        _ => panic!("a matriz não sabe montar {metodo} {caminho}; acrescente em `preparar`"),
    }
}

#[tokio::test]
async fn cada_papel_recebe_o_status_esperado_em_cada_rota() {
    let a = ambiente();
    let mut divergencias = Vec::new();
    let mut n = 0;
    for &(metodo, caminho, acesso, ok) in MATRIZ {
        for p in PERSONAS {
            n += 1;
            let sessao = p.login().map(|l| sessao_nova(&a, l));
            let sid = sessao.as_ref().map_or_else(|| "sem-sessao".to_string(), |s| s.1.clone());
            let (uri, corpo) = preparar(&a, metodo, caminho, &sid, n);
            let mut req = Request::builder()
                .method(metodo.to_uppercase().as_str())
                .uri(&uri)
                .header(header::ORIGIN, ORIGEM)
                .header("idempotency-key", format!("matriz-chave-{n}"));
            if let Some((cookie, _)) = &sessao {
                req = req.header(header::COOKIE, cookie);
            }
            // A única rota com corpo que não é JSON.
            let imagem = (metodo, caminho) == ("put", "/api/v1/eu/foto");
            let req = match corpo {
                None if imagem => req.body(Body::from(png_sintetico())),
                Some(v) => {
                    req.header(header::CONTENT_TYPE, "application/json").body(Body::from(v.to_string()))
                }
                None => req.body(Body::empty()),
            }
            .unwrap();
            let resp = rotas(a.estado.clone()).oneshot(req).await.unwrap();
            let status = resp.status();
            let esperado = esperado(acesso, ok, p);
            if status != StatusCode::from_u16(esperado).unwrap() {
                let bytes = resp.into_body().collect().await.unwrap().to_bytes();
                divergencias.push(format!(
                    "{metodo} {caminho} como {p:?}: esperado {esperado}, veio {} {}",
                    status.as_u16(),
                    String::from_utf8_lossy(&bytes)
                ));
            }
        }
    }
    assert!(divergencias.is_empty(), "matriz papel × rota divergente:\n{}", divergencias.join("\n"));
}
