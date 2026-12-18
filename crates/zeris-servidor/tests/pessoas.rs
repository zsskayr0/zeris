//! API de pessoas e vínculos (F1, fatia 1): sensibilidade por papel, conflito por campo,
//! idempotência, readmissão, situação em data passada, CPF, salário efetivo e histórico.
//! Só dados sintéticos; CPFs montados em tempo de execução.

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
use zeris_servidor::{auth, contas, migracoes};

const ORIGEM: &str = "http://127.0.0.1:8480";

struct Ambiente {
    _dir: tempfile::TempDir,
    estado: Estado,
}

fn ambiente() -> Ambiente {
    let dir = tempfile::tempdir().unwrap();
    let mut config = Config::para_dir(dir.path());
    config.cookie_seguro = false;
    let banco = Banco::abrir(&config.caminho_banco()).unwrap();
    banco.com_conexao_escrita(|c| migracoes::migrar(c, &config.dir_snapshots())).unwrap();
    banco
        .escrever_sync(|tx| {
            for (login, nome, papel) in [
                ("direcao", "Diretora Exemplo", Papel::Direcao),
                ("administrativo", "Assistente Exemplo", Papel::Administrativo),
                ("consulta", "Consulta Exemplo", Papel::Consulta),
            ] {
                auth::criar_usuario(
                    tx,
                    auth::NovoUsuario {
                        login,
                        nome,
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
    let blobs =
        ArmazemBlobs::abrir(&config.dir_blobs(), &config.dir_tmp(), config.limite_upload_bytes).unwrap();
    Ambiente { _dir: dir, estado: Estado::novo(banco, blobs, config) }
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

    async fn pedir(
        &self,
        login: &str,
        metodo: &str,
        caminho: &str,
        corpo: Option<Value>,
    ) -> (StatusCode, Value) {
        self.pedir_com(login, metodo, caminho, corpo, None).await
    }

    async fn pedir_com(
        &self,
        login: &str,
        metodo: &str,
        caminho: &str,
        corpo: Option<Value>,
        chave: Option<&str>,
    ) -> (StatusCode, Value) {
        let mut req = Request::builder()
            .method(metodo)
            .uri(caminho)
            .header(header::ORIGIN, ORIGEM)
            .header(header::COOKIE, self.cookie(login));
        if let Some(k) = chave {
            req = req.header("idempotency-key", k);
        }
        let req = match corpo {
            Some(v) => req.header(header::CONTENT_TYPE, "application/json").body(Body::from(v.to_string())),
            None => req.body(Body::empty()),
        }
        .unwrap();
        let resp = rotas(self.estado.clone()).oneshot(req).await.unwrap();
        let status = resp.status();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    async fn criar_cargo(&self, nome: &str, salario: Option<i64>) -> String {
        let mut corpo = json!({ "nome": nome });
        if let Some(s) = salario {
            corpo["salario_centavos"] = json!(s);
            corpo["a_partir_de"] = json!("2020-01-01");
        }
        let (s, c) = self.pedir("direcao", "POST", "/api/v1/cargos", Some(corpo)).await;
        assert_eq!(s, StatusCode::CREATED, "{c}");
        c["id"].as_str().unwrap().to_string()
    }

    async fn criar_pessoa(&self, corpo: Value, chave: &str) -> (StatusCode, Value) {
        self.pedir_com("administrativo", "POST", "/api/v1/pessoas", Some(corpo), Some(chave)).await
    }

    fn contar(&self, sql: &'static str) -> i64 {
        self.estado.banco.ler_sync(move |c| Ok(c.query_row(sql, [], |r| r.get(0))?)).unwrap()
    }
}

fn cpf(base: [u8; 9]) -> Cpf {
    Cpf::de_base(base).unwrap()
}

#[tokio::test]
async fn criar_mudar_cargo_e_ver_a_situacao_em_data_passada() {
    let a = ambiente();
    let cuidador = a.criar_cargo("Cuidador de Exemplo", Some(200_000)).await;
    let tecnico = a.criar_cargo("Técnico de Exemplo", Some(260_000)).await;
    let (s, criado) = a
        .criar_pessoa(
            json!({ "nome": "Ana Exemplo", "tipo": "informal", "inicio": "2025-03-10", "cargo_id": cuidador }),
            "chave-criacao-0001",
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{criado}");
    let (pessoa, vinculo) = (criado["id"].as_str().unwrap(), criado["vinculo_id"].as_str().unwrap());

    // Mudança de cargo a partir de 01/02/2026.
    let (s, perfil) = a
        .pedir(
            "administrativo",
            "POST",
            &format!("/api/v1/vinculos/{vinculo}/cargo"),
            Some(json!({ "valor": tecnico, "a_partir_de": "2026-02-01", "tipo": "mudanca" })),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{perfil}");
    let cargos = perfil["vinculos"][0]["cargo"].as_array().unwrap();
    assert_eq!(cargos.len(), 2);
    assert_eq!(cargos[0]["fim"], "2026-02-01");
    assert_eq!(cargos[1]["valor"]["nome"], "Técnico de Exemplo");

    // Lista "situação em" uma data antes da mudança: cargo antigo; depois: o novo.
    let (_, antes) = a.pedir("consulta", "GET", "/api/v1/pessoas?visao=todos&em=2026-01-15", None).await;
    assert_eq!(antes[0]["cargo"]["nome"], "Cuidador de Exemplo");
    assert_eq!(antes[0]["situacao"], "ativo");
    let (_, depois) = a.pedir("consulta", "GET", "/api/v1/pessoas?visao=todos&em=2026-02-01", None).await;
    assert_eq!(depois[0]["cargo"]["nome"], "Técnico de Exemplo");
    // Antes da admissão, a pessoa ainda não tinha vínculo.
    let (_, cedo) = a.pedir("consulta", "GET", "/api/v1/pessoas?visao=todos&em=2025-01-01", None).await;
    assert_eq!(cedo[0]["situacao"], Value::Null);
    let (_, equipe_atual) = a.pedir("consulta", "GET", "/api/v1/pessoas?em=2025-01-01", None).await;
    assert_eq!(equipe_atual, json!([]), "fora da equipe atual antes da admissão");

    // Desligamento: hoje desligada, mas ativa numa data passada.
    let (s, perfil) = a
        .pedir(
            "administrativo",
            "POST",
            &format!("/api/v1/vinculos/{vinculo}/desligar"),
            Some(json!({ "data": "2026-03-31", "motivo": "pedido de demissão" })),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{perfil}");
    let (_, desligados) =
        a.pedir("consulta", "GET", "/api/v1/pessoas?visao=desligados&em=2026-04-01", None).await;
    assert_eq!(desligados[0]["id"], pessoa);
    assert_eq!(desligados[0]["cargo"]["nome"], "Técnico de Exemplo", "último cargo do vínculo");
    let (_, passado) = a.pedir("consulta", "GET", "/api/v1/pessoas?em=2026-03-31", None).await;
    assert_eq!(passado[0]["situacao"], "ativo", "o último dia ainda é ativo");

    // Histórico: criação, mudança de cargo e desligamento, com o motivo.
    let (_, perfil) = a.pedir("administrativo", "GET", &format!("/api/v1/pessoas/{pessoa}"), None).await;
    let acoes: Vec<&str> =
        perfil["historico"].as_array().unwrap().iter().map(|e| e["acao"].as_str().unwrap()).collect();
    assert!(
        acoes.contains(&"desligamento") && acoes.contains(&"mudanca") && acoes.contains(&"criacao"),
        "{acoes:?}"
    );
    let mudanca = perfil["historico"].as_array().unwrap().iter().find(|e| e["acao"] == "mudanca").unwrap();
    assert_eq!(mudanca["antes"], "Cuidador de Exemplo");
    assert_eq!(mudanca["depois"], "Técnico de Exemplo");
    assert_eq!(mudanca["data"], "2026-02-01");
    assert_eq!(mudanca["usuario"], "Assistente Exemplo");
}

#[tokio::test]
async fn sensibilidade_por_papel_e_revelar_registra_acesso() {
    let a = ambiente();
    let cargo = a.criar_cargo("Cuidador de Exemplo", Some(200_000)).await;
    let c = cpf([2, 7, 1, 8, 2, 8, 1, 8, 2]);
    let (_, criado) = a
        .criar_pessoa(
            json!({ "nome": "Bruno Amostra", "cpf": c.to_string(), "nascimento": "1990-05-04", "tipo": "clt",
                    "inicio": "2025-01-02", "cargo_id": cargo, "tipo_escala": "expediente_5x2",
                    "telefone": "ramal de teste 12", "salario_individual_centavos": 230_000 }),
            "chave-criacao-0002",
        )
        .await;
    let pessoa = criado["id"].as_str().unwrap();
    let caminho = format!("/api/v1/pessoas/{pessoa}");

    // Direção: CPF mascarado (nunca o valor), salário efetivo e visibilidade completa.
    let (_, d) = a.pedir("direcao", "GET", &caminho, None).await;
    let mascara = d["cpf_mascarado"].as_str().unwrap();
    assert!(mascara.starts_with("•••.•••.•••-") && !mascara.contains(&c.digitos()[..9]));
    assert_eq!(d["nascimento"], "1990-05-04");
    let efetivo = &d["vinculos"][0]["salario_efetivo"];
    assert_eq!(efetivo["valor_centavos"], 230_000);
    assert_eq!(efetivo["origem"], "individual");
    assert!(d.to_string().find(c.digitos()).is_none(), "o CPF não aparece em lugar nenhum do perfil");

    // Consulta: geral + telefone; nada pessoal, nada de remuneração.
    let (_, k) = a.pedir("consulta", "GET", &caminho, None).await;
    assert_eq!(k["telefone"], "ramal de teste 12");
    for campo in ["cpf_mascarado", "nascimento", "bancario"] {
        assert_eq!(k[campo], Value::Null, "{campo}");
    }
    assert_eq!(k["vinculos"][0]["salario_efetivo"], Value::Null);
    assert_eq!(k["vinculos"][0]["salario_excecao"], json!([]));
    assert_eq!(
        k["visivel"],
        json!({ "pessoal": false, "remuneracao": false, "bancario": false, "beneficios": false, "saude": false, "sensivel": false, "documentos": false })
    );
    let (_, lista) = a.pedir("consulta", "GET", "/api/v1/pessoas", None).await;
    assert_eq!(lista[0]["cpf_mascarado"], Value::Null);
    assert_eq!(lista[0]["telefone"], "ramal de teste 12");
    let (_, cargos) = a.pedir("consulta", "GET", "/api/v1/cargos", None).await;
    assert_eq!(cargos[0]["salario_centavos"], Value::Null);

    // Revelar: Consulta não pode; Direção vê e o acesso fica registrado.
    let revelar = format!("{caminho}/revelar");
    let (s, _) = a.pedir("consulta", "POST", &revelar, Some(json!({ "campo": "cpf" }))).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(a.contar("SELECT count(*) FROM acesso_sensivel"), 0);
    let (s, r) = a.pedir("direcao", "POST", &revelar, Some(json!({ "campo": "cpf" }))).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(r["cpf"], c.digitos());
    let (_, r) = a.pedir("administrativo", "POST", &revelar, Some(json!({ "campo": "bancario" }))).await;
    assert_eq!(r["bancario"]["conta"], Value::Null);
    assert_eq!(
        a.contar("SELECT count(*) FROM acesso_sensivel WHERE tipo = 'campo' AND json_extract(alvo, '$.pessoa_id') IS NOT NULL"),
        2
    );
    assert_eq!(a.contar("SELECT count(*) FROM acesso_sensivel WHERE classe = 'bancario'"), 1);
}

#[tokio::test]
async fn conflito_por_campo_responde_409_com_o_valor_atual() {
    let a = ambiente();
    let cargo = a.criar_cargo("Cuidador de Exemplo", None).await;
    let (_, criado) = a
        .criar_pessoa(
            json!({ "nome": "Carla Ensaio", "tipo": "informal", "inicio": "2025-01-02", "cargo_id": cargo }),
            "chave-criacao-0003",
        )
        .await;
    let caminho = format!("/api/v1/pessoas/{}", criado["id"].as_str().unwrap());

    // Duas pessoas leram a versão 1. A Direção grava o apelido primeiro.
    let (s, v) = a
        .pedir(
            "direcao",
            "PATCH",
            &caminho,
            Some(json!({ "campo": "apelido", "valor": "Carlinha", "versao": 1 })),
        )
        .await;
    assert_eq!((s, v["versao"].as_i64()), (StatusCode::OK, Some(2)));

    // O Administrativo, ainda na versão 1, tenta o mesmo campo: conflito com o valor atual.
    let (s, c) = a
        .pedir(
            "administrativo",
            "PATCH",
            &caminho,
            Some(json!({ "campo": "apelido", "valor": "Cacá", "versao": 1 })),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "{c}");
    assert_eq!(c["erro"], "conflito_campo");
    assert_eq!(c["campo"], "apelido");
    assert_eq!(c["valor_atual"], "Carlinha");
    assert_eq!(c["alterado_por"], "Diretora Exemplo");
    assert_eq!(c["versao"], 2);

    // Outro campo na versão antiga não conflita.
    let (s, v) = a
        .pedir(
            "administrativo",
            "PATCH",
            &caminho,
            Some(json!({ "campo": "endereco", "valor": "Rua Fictícia, 1", "versao": 1 })),
        )
        .await;
    assert_eq!((s, v["versao"].as_i64()), (StatusCode::OK, Some(3)));

    // "Gravar o meu": reenviar com a versão atual grava por cima.
    let (s, _) = a
        .pedir(
            "administrativo",
            "PATCH",
            &caminho,
            Some(json!({ "campo": "apelido", "valor": "Cacá", "versao": 3 })),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    let (_, p) = a.pedir("consulta", "GET", &caminho, None).await;
    assert_eq!(p["apelido"], "Cacá");
    // A busca acha pelo apelido novo.
    let (_, l) = a.pedir("consulta", "GET", "/api/v1/pessoas?busca=caca", None).await;
    assert_eq!(l.as_array().unwrap().len(), 1);

    // Consulta não edita.
    let (s, _) = a
        .pedir("consulta", "PATCH", &caminho, Some(json!({ "campo": "apelido", "valor": "x", "versao": 4 })))
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn idempotencia_na_criacao() {
    let a = ambiente();
    let cargo = a.criar_cargo("Cuidador de Exemplo", None).await;
    let corpo =
        json!({ "nome": "Davi Protótipo", "tipo": "informal", "inicio": "2025-01-02", "cargo_id": cargo });
    let (s1, r1) = a.criar_pessoa(corpo.clone(), "chave-repetida-0001").await;
    let (s2, r2) = a.criar_pessoa(corpo.clone(), "chave-repetida-0001").await;
    assert_eq!((s1, s2), (StatusCode::CREATED, StatusCode::CREATED));
    assert_eq!(r1, r2, "a repetição devolve a mesma resposta");
    assert_eq!(a.contar("SELECT count(*) FROM pessoa"), 1);

    // Mesma chave, outro corpo: recusa.
    let mut outro = corpo.clone();
    outro["nome"] = json!("Outra Pessoa Exemplo");
    let (s, e) = a.criar_pessoa(outro, "chave-repetida-0001").await;
    assert_eq!((s, e["erro"].as_str()), (StatusCode::CONFLICT, Some("chave_reutilizada")));
    // Sem a chave: 422.
    let (s, _) = a.pedir("administrativo", "POST", "/api/v1/pessoas", Some(corpo)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(a.contar("SELECT count(*) FROM pessoa"), 1);
}

#[tokio::test]
async fn cpf_validado_e_unico_e_obrigatorios_por_tipo() {
    let a = ambiente();
    let cargo = a.criar_cargo("Cuidador de Exemplo", None).await;
    let c = cpf([1, 4, 1, 4, 2, 1, 3, 5, 6]);
    let mut digitos: Vec<u8> = c.digitos().bytes().collect();
    digitos[10] = if digitos[10] == b'9' { b'0' } else { digitos[10] + 1 };
    let errado = String::from_utf8(digitos).unwrap();

    let base = |cpf: &str| json!({ "nome": "Elisa Demonstração", "cpf": cpf, "tipo": "informal", "inicio": "2025-01-02", "cargo_id": cargo });
    let (s, e) = a.criar_pessoa(base(&errado), "chave-cpf-errado-1").await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{e}");
    assert!(e["mensagem"].as_str().unwrap().contains("dígito verificador"));
    let (s, _) = a.criar_pessoa(base(c.digitos()), "chave-cpf-certo-01").await;
    assert_eq!(s, StatusCode::CREATED);
    let (s, e) = a.criar_pessoa(base(&c.to_string()), "chave-cpf-repetido").await;
    assert_eq!((s, e["erro"].as_str()), (StatusCode::CONFLICT, Some("cpf_em_uso")));

    // CLT sem escala entra, com pendência (D48); contrato exige especialidade; externo sem telefone e PIX entra, com pendência (D52).
    let (s, e) = a
        .criar_pessoa(
            json!({ "nome": "Felipe Exemplo", "tipo": "clt", "inicio": "2025-01-02", "cargo_id": cargo }),
            "chave-clt-sem-escala",
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{e}");
    let (s, _) = a
        .criar_pessoa(
            json!({ "nome": "Gabriela Exemplo", "tipo": "contrato", "inicio": "2025-01-02" }),
            "chave-contrato-sem-esp",
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, e) = a
        .criar_pessoa(json!({ "nome": "Heitor Exemplo", "tipo": "externo_extra" }), "chave-externo-sem-pix")
        .await;
    assert_eq!(s, StatusCode::CREATED, "{e}");
    let id = e["id"].as_str().unwrap().to_string();
    let (_, perfil) = a.pedir("consulta", "GET", &format!("/api/v1/pessoas/{id}"), None).await;
    assert!(perfil["pendencias"].to_string().contains("contato_a_completar"), "{perfil}");
    let (_, externos) = a.pedir("consulta", "GET", "/api/v1/pessoas?visao=externos", None).await;
    assert_eq!(externos[0]["nome"], "Heitor Exemplo");
    assert_eq!(externos[0]["vinculo"]["tipo"], "externo_extra");
    assert_eq!(externos[0]["a_confirmar"], json!(["contato"]));
    // Plantão sem equipe é recusado.
    let (s, _) = a
        .criar_pessoa(
            json!({ "nome": "Iara Exemplo", "tipo": "clt", "inicio": "2025-01-02", "cargo_id": cargo, "tipo_escala": "plantao_12x36" }),
            "chave-plantao-sem-eq",
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn readmissao_com_vinculo_legado_sem_data() {
    let a = ambiente();
    let cargo = a.criar_cargo("Cuidador de Exemplo", None).await;
    let c = cpf([6, 0, 2, 2, 1, 4, 0, 7, 6]);
    let (_, criado) = a
        .criar_pessoa(
            json!({ "nome": "João Amostra", "cpf": c.digitos(), "tipo": "clt", "inicio": "2019-05-01", "cargo_id": cargo,
                    "tipo_escala": "expediente_5x2" }),
            "chave-criacao-0010",
        )
        .await;
    let (pessoa, antigo) =
        (criado["id"].as_str().unwrap().to_string(), criado["vinculo_id"].as_str().unwrap().to_string());

    // A busca enquanto se digita acha pelo nome (sem acento) e pelo CPF formatado.
    let (_, por_nome) = a
        .pedir(
            "administrativo",
            "POST",
            "/api/v1/pessoas/readmissao/busca",
            Some(json!({ "busca": "joao am" })),
        )
        .await;
    assert_eq!(por_nome[0]["id"], pessoa.as_str());
    assert_eq!(por_nome[0]["coincidencia"], "nome");
    let (_, por_cpf) = a
        .pedir(
            "administrativo",
            "POST",
            "/api/v1/pessoas/readmissao/busca",
            Some(json!({ "busca": c.to_string() })),
        )
        .await;
    assert_eq!(por_cpf[0]["coincidencia"], "cpf");
    assert_eq!(por_cpf[0]["ultimo_vinculo"]["aberto"], true, "legado sem data: o fluxo precisa pedir a data");
    assert_eq!(por_cpf[0]["sugestao"]["cargo_id"], cargo.as_str());
    assert_eq!(por_cpf[0]["sugestao"]["tipo_escala"], "expediente_5x2");

    let readmitir = format!("/api/v1/pessoas/{pessoa}/readmitir");
    let novo =
        json!({ "tipo": "clt", "inicio": "2026-03-02", "cargo_id": cargo, "tipo_escala": "expediente_5x2" });
    // Sem encerrar o anterior: 409.
    let (s, e) = a
        .pedir_com("administrativo", "POST", &readmitir, Some(novo.clone()), Some("chave-readmissao-01"))
        .await;
    assert_eq!((s, e["erro"].as_str()), (StatusCode::CONFLICT, Some("vinculo_aberto")));
    let mut com_encerramento = novo.clone();
    com_encerramento["encerrar_anterior"] =
        json!({ "vinculo_id": antigo, "desconhecida": true, "ultima_informacao": "2019-05-01" });
    // Começar antes do fim conhecido do anterior (a última informação) é recusado, e nada muda.
    let mut cedo = com_encerramento.clone();
    cedo["inicio"] = json!("2019-03-01");
    let (s, e) =
        a.pedir_com("administrativo", "POST", &readmitir, Some(cedo), Some("chave-readmissao-00")).await;
    assert_eq!(s, StatusCode::CONFLICT, "{e}");
    assert_eq!(e["erro"], "vinculos_sobrepostos");
    let (_, busca) = a
        .pedir("administrativo", "POST", "/api/v1/pessoas/readmissao/busca", Some(json!({ "busca": "joao" })))
        .await;
    assert_eq!(busca[0]["ultimo_vinculo"]["aberto"], true, "a transação recusada não encerrou o anterior");
    // Encerrando o anterior com data desconhecida.
    let (s, r) = a
        .pedir_com("administrativo", "POST", &readmitir, Some(com_encerramento), Some("chave-readmissao-02"))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{r}");

    let (_, p) = a.pedir("administrativo", "GET", &format!("/api/v1/pessoas/{pessoa}"), None).await;
    assert_eq!(p["situacao"], "ativo");
    let vinculos = p["vinculos"].as_array().unwrap();
    assert_eq!(vinculos.len(), 2);
    assert_eq!(vinculos[0]["numero"], 2);
    assert_eq!(vinculos[1]["encerramento_desconhecido"], true);
    assert_eq!(vinculos[1]["ultima_informacao"], "2019-05-01");
    assert!(p["historico"].as_array().unwrap().iter().any(|e| e["acao"] == "readmissao"));

    // Entre a última informação e a readmissão, a situação é desconhecida.
    let (_, l) = a.pedir("consulta", "GET", "/api/v1/pessoas?visao=todos&em=2023-06-01", None).await;
    assert_eq!(l[0]["situacao"], "desconhecida");
    let (_, l) = a.pedir("consulta", "GET", "/api/v1/pessoas?visao=desligados&em=2023-06-01", None).await;
    assert_eq!(l.as_array().unwrap().len(), 1);
    let (_, l) = a.pedir("consulta", "GET", "/api/v1/pessoas?em=2026-03-02", None).await;
    assert_eq!(l[0]["vinculo"]["numero"], 2);
}

#[tokio::test]
async fn agendada_correcao_salario_efetivo_e_cadastros() {
    let a = ambiente();
    let cuidador = a.criar_cargo("Cuidador de Exemplo", Some(200_000)).await;
    // Reajuste do cargo em 2026 e equipe de plantão.
    let (s, c) = a
        .pedir(
            "direcao",
            "POST",
            &format!("/api/v1/cargos/{cuidador}/salario"),
            Some(json!({ "valor": 215_000, "a_partir_de": "2026-01-01", "tipo": "mudanca" })),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{c}");
    assert_eq!(c["salarios"].as_array().unwrap().len(), 2);
    let (s, e) = a
        .pedir(
            "direcao",
            "POST",
            "/api/v1/equipes",
            Some(json!({ "codigo": "pl1d", "turno": "D", "hora_inicio": "07:00", "hora_fim": "19:00", "ancora": "2026-01-01" })),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{e}");
    assert_eq!(e["codigo"], "PL1D");
    assert_eq!(e["ancora"], "2026-01-01");
    let equipe = e["id"].as_str().unwrap().to_string();
    let (s, _) = a
        .pedir(
            "administrativo",
            "POST",
            "/api/v1/equipes",
            Some(json!({ "codigo": "pl2d", "turno": "D", "hora_inicio": "07:00", "hora_fim": "19:00", "ancora": "2026-01-02" })),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN, "cadastros: só a Direção escreve");

    let (_, criado) = a
        .criar_pessoa(
            json!({ "nome": "Lívia Exemplo", "tipo": "clt", "inicio": "2025-06-01", "cargo_id": cuidador,
                    "tipo_escala": "plantao_12x36", "equipe_id": equipe }),
            "chave-criacao-0020",
        )
        .await;
    let (pessoa, vinculo) =
        (criado["id"].as_str().unwrap().to_string(), criado["vinculo_id"].as_str().unwrap().to_string());
    let perfil_url = format!("/api/v1/pessoas/{pessoa}");
    let (_, p) = a.pedir("direcao", "GET", &perfil_url, None).await;
    assert_eq!(p["vinculos"][0]["escala"][0]["valor"]["turno"], "D", "turno vem da equipe");
    assert_eq!(p["vinculos"][0]["salario_efetivo"]["origem"], "cargo");

    // Mudança de escala agendada para uma data bem no futuro: chip na lista e "agendada" no histórico.
    let (s, p) = a
        .pedir(
            "administrativo",
            "POST",
            &format!("/api/v1/vinculos/{vinculo}/escala"),
            Some(json!({ "valor": { "tipo": "expediente_5x2", "turno": "D" }, "a_partir_de": "2099-01-01", "tipo": "mudanca" })),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{p}");
    let (_, l) = a.pedir("consulta", "GET", "/api/v1/pessoas", None).await;
    assert_eq!(l[0]["agendadas"][0]["campo"], "escala");
    assert_eq!(l[0]["agendadas"][0]["a_partir_de"], "2099-01-01");
    assert_eq!(l[0]["equipe"]["codigo"], "PL1D");
    assert!(p["historico"].as_array().unwrap().iter().any(|e| e["acao"] == "agendada"));

    // Salário individual: correção sem motivo é recusada; com motivo, grava.
    let salario = format!("/api/v1/vinculos/{vinculo}/salario");
    let (s, _) = a
        .pedir(
            "administrativo",
            "POST",
            &salario,
            Some(json!({ "valor": 240_000, "a_partir_de": "2026-02-01", "tipo": "mudanca" })),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    let (s, e) = a
        .pedir(
            "administrativo",
            "POST",
            &salario,
            Some(json!({ "valor": 245_000, "a_partir_de": "2026-02-01", "tipo": "correcao" })),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{e}");
    let (s, p) = a
        .pedir(
            "administrativo",
            "POST",
            &salario,
            Some(json!({ "valor": 245_000, "a_partir_de": "2026-02-01", "tipo": "correcao", "motivo": "valor digitado errado" })),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(p["vinculos"][0]["salario_efetivo"]["valor_centavos"], 245_000);
    assert_eq!(p["vinculos"][0]["salario_efetivo"]["origem"], "individual");
    let correcao =
        p["historico"].as_array().unwrap().iter().find(|e| e["acao"] == "correcao").unwrap().clone();
    assert_eq!(correcao["motivo"], "valor digitado errado");
    assert_eq!(correcao["antes"], "R$ 2.400,00");
    assert_eq!(correcao["depois"], "R$ 2.450,00");
    // A Consulta não vê o evento de salário no histórico.
    let (_, k) = a.pedir("consulta", "GET", &perfil_url, None).await;
    assert!(k["historico"].as_array().unwrap().iter().all(|e| e["campo"] != "salario_individual"));

    // Conflito por linhas: versão da série desatualizada.
    let versao_velha = p["vinculos"][0]["versoes"]["escala"].as_str().unwrap().to_string();
    let escala = format!("/api/v1/vinculos/{vinculo}/escala");
    let (s, _) = a
        .pedir(
            "administrativo",
            "POST",
            &escala,
            Some(json!({ "valor": { "tipo": "jornada_programada" }, "a_partir_de": "2098-01-01", "tipo": "mudanca", "versao": versao_velha })),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    let (s, e) = a
        .pedir(
            "administrativo",
            "POST",
            &escala,
            Some(json!({ "valor": { "tipo": "expediente_5x2" }, "a_partir_de": "2097-01-01", "tipo": "mudanca", "versao": versao_velha })),
        )
        .await;
    assert_eq!((s, e["erro"].as_str()), (StatusCode::CONFLICT, Some("vigencia_alterada")));

    // Cancelar a agendada (remover a linha) pela rota de ajuste.
    let (_, p) = a.pedir("administrativo", "GET", &perfil_url, None).await;
    let ultima =
        p["vinculos"][0]["escala"].as_array().unwrap().last().unwrap()["id"].as_str().unwrap().to_string();
    let (s, _) = a
        .pedir(
            "administrativo",
            "PATCH",
            &format!("/api/v1/vigencias/vinculo_escala/{ultima}"),
            Some(json!({ "remover": true })),
        )
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (_, p) = a.pedir("administrativo", "GET", &perfil_url, None).await;
    assert_eq!(p["vinculos"][0]["escala"].as_array().unwrap().len(), 2);
    let (s, _) = a
        .pedir("direcao", "PATCH", "/api/v1/vigencias/tabela_inexistente/x", Some(json!({ "remover": true })))
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // Desligar com mudança agendada depois da data: recusa.
    let (s, e) = a
        .pedir(
            "administrativo",
            "POST",
            &format!("/api/v1/vinculos/{vinculo}/desligar"),
            Some(json!({ "data": "2030-12-31", "motivo": "teste" })),
        )
        .await;
    assert_eq!((s, e["erro"].as_str()), (StatusCode::CONFLICT, Some("mudanca_agendada_depois")));
    // O motivo é opcional (D53): sem ele, a recusa seguinte é a da mudança agendada, não a do motivo.
    let (s, e) = a
        .pedir(
            "administrativo",
            "POST",
            &format!("/api/v1/vinculos/{vinculo}/desligar"),
            Some(json!({ "data": "2026-12-31" })),
        )
        .await;
    assert_eq!((s, e["erro"].as_str()), (StatusCode::CONFLICT, Some("mudanca_agendada_depois")));
}

#[tokio::test]
async fn corrigir_o_cpf_pelo_campo_da_pessoa() {
    let a = ambiente();
    let certo = cpf([2, 5, 2, 5, 8, 8, 1, 3, 6]).digitos().to_string();
    let alheio = cpf([7, 3, 7, 3, 1, 9, 4, 2, 5]).digitos().to_string();
    let errado = cpf([8, 1, 8, 1, 6, 2, 0, 7, 3]).digitos().to_string();
    let (_, outra) = a
        .criar_pessoa(
            json!({ "nome": "Nara Exemplo", "tipo": "clt", "inicio": "2025-01-02", "cpf": alheio }),
            "cpf-a-000000001",
        )
        .await;
    assert!(outra["id"].is_string(), "{outra}");
    let (_, c) = a
        .criar_pessoa(
            json!({ "nome": "Otto Exemplo", "tipo": "clt", "inicio": "2025-01-02", "cpf": errado }),
            "cpf-b-000000001",
        )
        .await;
    let rota = format!("/api/v1/pessoas/{}", c["id"].as_str().unwrap());
    let corpo = |valor: Value, versao: i64| Some(json!({ "campo": "cpf", "valor": valor, "versao": versao }));

    let (s, _) = a.pedir("consulta", "PATCH", &rota, corpo(json!(certo), 1)).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = a.pedir("administrativo", "PATCH", &rota, corpo(json!("123"), 1)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, e) = a.pedir("administrativo", "PATCH", &rota, corpo(json!(alheio), 1)).await;
    assert_eq!((s, e["erro"].as_str()), (StatusCode::CONFLICT, Some("cpf_em_uso")));
    assert!(!e.to_string().contains("Nara"), "não revela de quem é: {e}");

    let (s, v) = a.pedir("administrativo", "PATCH", &rota, corpo(json!(certo), 1)).await;
    assert_eq!((s, v["versao"].as_i64()), (StatusCode::OK, Some(2)), "{v}");
    let (s, e) = a.pedir("direcao", "PATCH", &rota, corpo(json!(errado), 1)).await;
    assert_eq!((s, e["erro"].as_str()), (StatusCode::CONFLICT, Some("conflito_campo")));
    assert!(!e.to_string().contains(&certo), "o valor atual vem mascarado: {e}");
    let (s, v) = a.pedir("direcao", "PATCH", &rota, corpo(Value::Null, 2)).await;
    assert_eq!((s, v["versao"].as_i64()), (StatusCode::OK, Some(3)), "{v}");
    assert_eq!(
        a.contar(
            "SELECT count(*) FROM auditoria WHERE entidade = 'pessoa' AND json_extract(depois, '$.campo') = 'cpf'
                AND json_extract(antes, '$.valor') IS NOT NULL"
        ),
        2
    );
}
