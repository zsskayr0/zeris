//! Gerador de dados sintéticos: popula um banco vazio com dados claramente fictícios que o
//! servidor aceita de ponta a ponta, e nunca toca um banco com usuários.

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use zeris_dominio::Cpf;
use zeris_servidor::blobs::ArmazemBlobs;
use zeris_servidor::config::Config;
use zeris_servidor::db::Banco;
use zeris_servidor::http::{Estado, rotas};
use zeris_servidor::{auth, contas, migracoes, relogio, sintetico};

const ORIGEM: &str = "http://127.0.0.1:8480";

fn estado() -> (tempfile::TempDir, Estado) {
    let dir = tempfile::tempdir().unwrap();
    let mut config = Config::para_dir(dir.path());
    config.cookie_seguro = false;
    let banco = Banco::abrir(&config.caminho_banco()).unwrap();
    banco.com_conexao_escrita(|c| migracoes::migrar(c, &config.dir_snapshots())).unwrap();
    let blobs =
        ArmazemBlobs::abrir(&config.dir_blobs(), &config.dir_tmp(), config.limite_upload_bytes).unwrap();
    (dir, Estado::novo(banco, blobs, config))
}

async fn post(estado: &Estado, caminho: &str, corpo: Value) -> (StatusCode, Value) {
    let req = Request::post(caminho)
        .header(header::ORIGIN, ORIGEM)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(corpo.to_string()))
        .unwrap();
    let resp = rotas(estado.clone()).oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

#[tokio::test]
async fn popula_banco_vazio_com_dados_que_o_servidor_aceita() {
    let (_dir, estado) = estado();
    let r = estado.banco.escrever_sync(|tx| sintetico::popular(tx, &sintetico::Opcoes::default())).unwrap();
    assert_eq!(r.usuarios.len(), 9);
    assert_eq!(r.usuarios.iter().filter(|u| !u.ativo).count(), 1);

    for login in ["direcao", "administrativo", "consulta"] {
        let (s, corpo) =
            post(&estado, "/api/v1/sessao", json!({ "login": login, "senha": sintetico::SENHA_PADRAO }))
                .await;
        assert_eq!(s, StatusCode::OK, "{login}: {corpo}");
        assert_eq!(corpo["trocar_senha"], false);
    }
    let inativo = r.usuarios.iter().find(|u| !u.ativo).unwrap();
    let (s, _) =
        post(&estado, "/api/v1/sessao", json!({ "login": inativo.login, "senha": sintetico::SENHA_PADRAO }))
            .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);

    let (_, link) = &r.convites_pendentes[0];
    let (s, corpo) = post(&estado, "/api/v1/convites/consultar", json!({ "token": link.token })).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(corpo["tipo"], "cadastro");
    let (s, corpo) =
        post(&estado, "/api/v1/convites/consultar", json!({ "token": r.redefinicao.1.token })).await;
    assert_eq!((s, corpo["tipo"].as_str()), (StatusCode::OK, Some("redefinicao")));

    let contar = |sql: &'static str| -> i64 {
        estado.banco.ler_sync(move |c| Ok(c.query_row(sql, [], |r| r.get(0))?)).unwrap()
    };
    assert_eq!(contar("SELECT count(*) FROM convite WHERE revogado_em IS NOT NULL"), 1);
    assert_eq!(contar("SELECT count(*) FROM convite WHERE expira_em < '2026-12-01'"), 1);
    assert!(contar("SELECT count(*) FROM sessao") > 0, "há aparelhos para a tela");
    assert!(contar("SELECT count(*) FROM preferencia_usuario") > 0);
    assert_eq!(
        contar("SELECT count(*) FROM configuracao WHERE valor = 'Instituição Fictícia de Exemplo'"),
        1
    );

    // Nada parecido com dado real: nenhum dígito em nomes (sem CPF, telefone ou documento).
    let nomes: Vec<String> = estado
        .banco
        .ler_sync(|c| {
            let mut st = c.prepare(
                "SELECT nome FROM usuario UNION ALL SELECT nome FROM convite WHERE nome IS NOT NULL",
            )?;
            Ok(st.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?)
        })
        .unwrap();
    assert!(nomes.iter().all(|n| !n.chars().any(|c| c.is_ascii_digit())), "{nomes:?}");

    let de_novo = estado.banco.escrever_sync(|tx| sintetico::popular(tx, &sintetico::Opcoes::default()));
    assert!(de_novo.is_err(), "nunca roda num banco com usuários");
}

async fn get(estado: &Estado, login: &str, caminho: &str) -> (StatusCode, Value) {
    let login = login.to_string();
    let sessao = estado
        .banco
        .escrever_sync(move |tx| {
            let id = contas::usuario_por_login(tx, &login)?;
            auth::abrir_sessao(tx, &id, "teste", std::time::Duration::from_secs(3600))
        })
        .unwrap();
    let req = Request::get(caminho)
        .header(header::ORIGIN, ORIGEM)
        .header(header::COOKIE, format!("zeris_sessao={}", sessao.token))
        .body(Body::empty())
        .unwrap();
    let resp = rotas(estado.clone()).oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

#[tokio::test]
async fn gera_pessoas_com_historico_variado() {
    let (_dir, estado) = estado();
    let r = estado.banco.escrever_sync(|tx| sintetico::popular(tx, &sintetico::Opcoes::default())).unwrap();
    // 30 do roteiro + 2 cadastros duplicados de propósito (mescla, fatia 4b).
    assert_eq!((r.pessoas, r.cargos, r.equipes), (32, 5, 4));

    let contar = |sql: &'static str| -> i64 {
        estado.banco.ler_sync(move |c| Ok(c.query_row(sql, [], |r| r.get(0))?)).unwrap()
    };
    assert_eq!(contar("SELECT count(*) FROM pessoa"), 32);
    assert!(contar("SELECT count(*) FROM pessoa WHERE cpf IS NULL") > 0, "há quem ainda não tenha CPF");
    assert_eq!(contar("SELECT count(*) FROM vinculo WHERE tipo = 'externo_extra'"), 3);
    assert_eq!(
        contar("SELECT count(*) FROM vinculo WHERE tipo = 'contrato' AND especialidade IS NOT NULL"),
        2
    );
    // 3 do roteiro + o vínculo antigo da pessoa duplicada de propósito.
    assert_eq!(contar("SELECT count(*) FROM vinculo WHERE tipo = 'informal'"), 4);
    assert_eq!(contar("SELECT count(*) FROM vinculo WHERE encerramento_desconhecido = 1"), 1);
    assert!(
        contar(
            "SELECT count(*) FROM vinculo WHERE encerramento IS NOT NULL AND motivo_encerramento IS NOT NULL"
        ) >= 4
    );
    assert_eq!(
        contar("SELECT count(*) FROM (SELECT pessoa_id FROM vinculo GROUP BY pessoa_id HAVING count(*) > 1)"),
        1,
        "uma pessoa readmitida"
    );
    assert!(contar("SELECT count(*) FROM vinculo_salario_excecao") > 0);
    assert!(contar("SELECT count(*) FROM cargo_salario WHERE fim IS NOT NULL") > 0, "reajuste de cargo");
    assert!(contar("SELECT count(*) FROM auditoria WHERE acao = 'correcao'") > 0);
    assert!(contar("SELECT count(*) FROM vinculo_cargo WHERE fim IS NOT NULL") > 0, "mudança de cargo");

    // CPFs válidos, únicos e sorteados agora.
    let cpfs: Vec<String> = estado
        .banco
        .ler_sync(|c| {
            let mut st = c.prepare("SELECT cpf FROM pessoa WHERE cpf IS NOT NULL")?;
            Ok(st.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?)
        })
        .unwrap();
    assert!(cpfs.len() >= 20);
    assert!(cpfs.iter().all(|c| Cpf::ler(c).is_ok()), "dígito verificador válido");
    let unicos: std::collections::HashSet<_> = cpfs.iter().collect();
    assert_eq!(unicos.len(), cpfs.len());

    // Telefones com o DDD inexistente 00.
    let fora_do_padrao =
        contar("SELECT count(*) FROM pessoa WHERE telefone IS NOT NULL AND telefone NOT LIKE '(00) %'");
    assert_eq!(fora_do_padrao, 0);

    // A API lê tudo: lista, mudanças agendadas para o mês que vem e desligados.
    let (s, lista) = get(&estado, "consulta", "/api/v1/pessoas?visao=todos").await;
    assert_eq!(s, StatusCode::OK, "{lista}");
    let lista = lista.as_array().unwrap();
    assert_eq!(lista.len(), 32);
    let duplicadas = lista
        .iter()
        .filter(|p| p["nome"].as_str().is_some_and(|n| n.starts_with("Duplicada Exemplo")))
        .count();
    assert_eq!(duplicadas, 2, "par duplicado de propósito para a mescla");

    // F2, fatia 1: um mês de ocorrências com os 5 tipos de extra e um fornecedor.
    let (modalidades, fornecedores, cruzando): (i64, i64, i64) = estado
        .banco
        .ler_sync(|c| {
            Ok(c.query_row(
                "SELECT (SELECT count(DISTINCT modalidade) FROM ocorrencia_extra),
                        (SELECT count(*) FROM fornecedor),
                        (SELECT count(*) FROM ocorrencia o JOIN ocorrencia_tipo t ON t.id = o.tipo_id
                         WHERE t.efeito = 'atestado' AND substr(o.inicio, 1, 7) <> substr(o.fim, 1, 7))",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?)
        })
        .unwrap();
    assert_eq!((modalidades, fornecedores), (5, 1));
    assert!(cruzando >= 1, "atestado cruzando a virada do mês");
    // F2, fatia 2: trocas fictícias (uma de mão dupla, com as duas pernas ligadas).
    let (pernas, pares): (i64, i64) = estado
        .banco
        .ler_sync(|c| {
            Ok(c.query_row("SELECT count(*), count(par_ocorrencia_id) FROM ocorrencia_troca", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?)
        })
        .unwrap();
    assert!(pernas >= 2 && pares >= 2, "trocas fictícias: {pernas} pernas, {pares} ligadas");
    let hoje = relogio::hoje();
    assert!(
        lista.iter().any(|p| p["agendadas"].as_array().is_some_and(|a| !a.is_empty())),
        "há mudança agendada depois de {hoje}"
    );
    let (s, desligados) = get(&estado, "consulta", "/api/v1/pessoas?visao=desligados").await;
    assert_eq!(s, StatusCode::OK);
    assert!(desligados.as_array().unwrap().len() >= 4, "{desligados}");
    for p in lista {
        let (s, perfil) =
            get(&estado, "direcao", &format!("/api/v1/pessoas/{}", p["id"].as_str().unwrap())).await;
        assert_eq!(s, StatusCode::OK, "{perfil}");
    }
}

#[tokio::test]
async fn gera_a_ficha_completa_com_documentos() {
    let (_dir, estado) = estado();
    let o = sintetico::Opcoes { blobs: Some(estado.blobs.clone()), ..Default::default() };
    let r = estado.banco.escrever_sync(move |tx| sintetico::popular(tx, &o)).unwrap();
    assert!(r.documentos >= 30, "{}", r.documentos);
    let contar = |sql: &'static str| -> i64 {
        estado.banco.ler_sync(move |c| Ok(c.query_row(sql, [], |r| r.get(0))?)).unwrap()
    };

    // Fila "a classificar" (fatia 3): sem pessoa, com duas páginas e PDF derivado, e uma duplicata.
    assert_eq!(r.a_classificar, 5);
    assert_eq!(
        contar("SELECT count(*) FROM documento WHERE estado = 'a_classificar' AND pessoa_id IS NULL"),
        5
    );
    assert_eq!(contar("SELECT count(*) FROM documento_versao WHERE derivado = 1"), 1);
    assert_eq!(contar("SELECT count(*) FROM documento_pagina"), 2);
    assert_eq!(
        contar(
            "SELECT count(*) FROM (SELECT blob_sha256 FROM documento_versao v JOIN documento d ON d.id = v.documento_id
             WHERE d.estado = 'a_classificar' GROUP BY blob_sha256 HAVING count(*) > 1)"
        ),
        1
    );

    // Matrículas: uma por vínculo não externo, únicas; a readmitida tem duas.
    assert_eq!(contar("SELECT count(*) FROM vinculo WHERE matricula IS NULL AND tipo <> 'externo_extra'"), 0);
    assert_eq!(contar("SELECT count(*) FROM vinculo WHERE matricula IS NOT NULL"), 30);
    assert_eq!(
        contar(
            "SELECT count(*) FROM (SELECT pessoa_id FROM vinculo WHERE matricula IS NOT NULL
             GROUP BY pessoa_id HAVING count(*) = 2)"
        ),
        1
    );
    assert_eq!(contar("SELECT count(*) FROM matricula_em_uso"), 30);

    // Campos novos e tabelas filhas.
    assert!(contar("SELECT count(*) FROM pessoa WHERE pis IS NOT NULL") >= 15);
    assert!(contar("SELECT count(*) FROM pessoa WHERE cnh_numero IS NOT NULL") > 0);
    assert!(contar("SELECT count(*) FROM pessoa WHERE cor_raca IS NOT NULL") > 0);
    assert_eq!(contar("SELECT count(*) FROM pessoa WHERE pcd = 1"), 1);
    assert_eq!(contar("SELECT count(*) FROM pessoa WHERE cep IS NOT NULL AND cep NOT LIKE '00000%'"), 0);
    assert!(contar("SELECT count(*) FROM pessoa_contato_emergencia") >= 27);
    assert!(contar("SELECT count(*) FROM pessoa_dependente WHERE cpf IS NOT NULL") > 0);
    assert_eq!(contar("SELECT count(*) FROM departamento"), 5);
    assert_eq!(contar("SELECT count(*) FROM sindicato"), 1);
    assert!(contar("SELECT count(*) FROM vinculo_departamento") >= 20);
    assert!(contar("SELECT count(*) FROM vinculo_experiencia_prorrogacao") >= 2);
    assert!(contar("SELECT count(*) FROM vinculo_beneficio") > 0);

    // Fatia 2: líderes (uma equipe sem), adicionais só como registro e feriados de exemplo.
    assert_eq!(contar("SELECT count(DISTINCT equipe_id) FROM equipe_lider"), 3);
    assert_eq!(contar("SELECT count(*) FROM equipe_lider WHERE fim IS NOT NULL"), 1, "uma mudança de líder");
    assert!(
        contar("SELECT count(*) FROM vinculo_adicional WHERE tipo = 'insalubridade' AND fim IS NOT NULL") > 0
    );
    assert!(contar("SELECT count(*) FROM vinculo_adicional WHERE tipo = 'salario_familia'") > 0);
    assert!(contar("SELECT count(*) FROM vinculo_adicional WHERE tipo = 'adiantamento'") > 0);
    assert_eq!(contar("SELECT count(*) FROM feriado WHERE nome LIKE '%(exemplo)'"), 3);
    assert_eq!(contar("SELECT count(*) FROM feriado"), 3, "nada pré-carregado além dos exemplos");
    assert!(
        contar(
            "SELECT count(*) FROM ocorrencia o JOIN ocorrencia_tipo t ON t.id = o.tipo_id WHERE t.efeito = 'ferias'"
        ) > 0
    );
    assert_eq!(
        contar(
            "SELECT count(*) FROM ocorrencia o JOIN ocorrencia_tipo t ON t.id = o.tipo_id WHERE t.efeito = 'afastamento' AND o.fim IS NULL"
        ),
        1,
        "um afastamento em curso"
    );
    assert_eq!(contar("SELECT count(*) FROM documento WHERE estado = 'lixeira'"), 1);
    assert!(contar("SELECT count(*) FROM documento_ligacao") >= 20);

    // PIS e CPF de dependente válidos; os arquivos existem e passaram pelos bytes mágicos.
    let pis: Vec<String> = estado
        .banco
        .ler_sync(|c| {
            let mut st = c.prepare("SELECT pis FROM pessoa WHERE pis IS NOT NULL")?;
            Ok(st.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?)
        })
        .unwrap();
    assert!(pis.iter().all(|p| zeris_dominio::Pis::ler(p).is_ok()));
    let mimes: Vec<(String, String)> = estado
        .banco
        .ler_sync(|c| {
            let mut st = c.prepare(
                "SELECT DISTINCT b.sha256, b.mime FROM documento_versao v JOIN blob b ON b.sha256 = v.blob_sha256",
            )?;
            Ok(st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?)
        })
        .unwrap();
    assert!(mimes.iter().any(|(_, m)| m == "application/pdf") && mimes.iter().any(|(_, m)| m == "image/png"));
    assert!(mimes.iter().all(|(sha, _)| estado.blobs.verificar(sha).unwrap()));

    // Pendências que as telas precisam mostrar e o perfil de quem tem tudo.
    let (_, lista) = get(&estado, "direcao", "/api/v1/pessoas?visao=todos").await;
    let mut tipos = std::collections::HashSet::new();
    for p in lista.as_array().unwrap() {
        let (s, perfil) =
            get(&estado, "direcao", &format!("/api/v1/pessoas/{}", p["id"].as_str().unwrap())).await;
        assert_eq!(s, StatusCode::OK, "{perfil}");
        for pend in perfil["pendencias"].as_array().unwrap() {
            tipos.insert(pend["tipo"].as_str().unwrap().to_string());
        }
        if perfil["vinculos"].as_array().unwrap().len() == 2 {
            assert_eq!(perfil["matriculas"].as_array().unwrap().len(), 2, "readmitida com duas matrículas");
        }
    }
    for t in ["experiencia_vencendo", "documento_vencido"] {
        assert!(tipos.contains(t), "{t}: {tipos:?}");
    }
    let (_, afastados) = get(&estado, "consulta", "/api/v1/pessoas?visao=todos&situacao=afastado").await;
    assert_eq!(afastados.as_array().unwrap().len(), 1, "{afastados}");
}

#[test]
fn mesma_semente_gera_os_mesmos_usuarios() {
    let logins = |semente| {
        let (_dir, estado) = estado();
        let o = sintetico::Opcoes { semente, ..Default::default() };
        let r = estado.banco.escrever_sync(move |tx| sintetico::popular(tx, &o)).unwrap();
        r.usuarios.into_iter().map(|u| (u.login, u.nome)).collect::<Vec<_>>()
    };
    assert_eq!(logins(7), logins(7));
    assert_ne!(logins(7), logins(8));
}
