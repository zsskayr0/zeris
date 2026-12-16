//! `zeris pessoas importar` (F2): criação, dois vínculos, idempotência, divergência, erros,
//! simulação, desligamento e relatório sem nome nem CPF. Só dados fictícios.

use serde_json::json;
use zeris_dominio::Papel;
use zeris_dominio::cpf::Cpf;
use zeris_servidor::config::Config;
use zeris_servidor::db::Banco;
use zeris_servidor::importacao_pessoas::{Relatorio, Situacao, importar, modelo};
use zeris_servidor::{auth, cadastros, contas, migracoes};

struct Ambiente {
    _dir: tempfile::TempDir,
    banco: Banco,
}

fn ambiente() -> Ambiente {
    let dir = tempfile::tempdir().unwrap();
    let config = Config::para_dir(dir.path());
    let banco = Banco::abrir(&config.caminho_banco()).unwrap();
    banco.com_conexao_escrita(|c| migracoes::migrar(c, &config.dir_snapshots())).unwrap();
    banco
        .escrever_sync(|tx| {
            auth::criar_usuario(
                tx,
                auth::NovoUsuario {
                    login: "direcao",
                    nome: "Pessoa Sintética",
                    papel: Papel::Direcao,
                    senha: "senha-sintetica-123",
                    trocar_senha: false,
                },
                auth::Autor::Nenhum,
                "teste",
                None,
            )?;
            let d = contas::usuario_por_login(tx, "direcao")?;
            let cargo = serde_json::from_value(json!({ "nome": "Cuidador de Exemplo" })).unwrap();
            cadastros::criar_cargo(tx, &d, &cargo)?;
            let equipe = serde_json::from_value(json!({
                "codigo": "EX1", "nome": "Plantão Exemplo", "turno": "D",
                "hora_inicio": "07:00", "hora_fim": "19:00", "ancora": "2026-01-01"
            }))
            .unwrap();
            cadastros::criar_equipe(tx, &d, &equipe)?;
            Ok(())
        })
        .unwrap();
    Ambiente { _dir: dir, banco }
}

impl Ambiente {
    fn rodar(&self, csv: &str, simular: bool) -> Relatorio {
        self.banco.com_conexao_escrita(|c| importar(c, csv, "direcao", simular)).unwrap()
    }

    fn contar(&self, sql: &'static str) -> i64 {
        self.banco.ler_sync(move |c| Ok(c.query_row(sql, [], |r| r.get(0))?)).unwrap()
    }

    fn mudancas(&self) -> i64 {
        self.contar("SELECT count(*) FROM auditoria")
    }
}

fn situacoes(r: &Relatorio) -> Vec<Situacao> {
    r.linhas.iter().map(|l| l.situacao.clone()).collect()
}

fn erro(r: &Relatorio, linha: usize) -> String {
    match &r.linhas[linha].situacao {
        Situacao::Erro(e) => e.clone(),
        outra => panic!("esperava erro, veio {outra:?}"),
    }
}

/// CPF fictício, montado em tempo de execução.
fn cpf() -> String {
    Cpf::de_base([1, 1, 1, 4, 4, 4, 7, 7, 7]).unwrap().digitos().to_string()
}

const CABECALHO: &str = "matricula;nome;cpf;nascimento;admissao;desligamento;motivo_desligamento;cargo;\
                         escala;plantao;regime;recebe_va;recebe_vt;telefone;pix_chave;especialidade";

#[test]
fn cria_dois_vinculos_simula_e_repetir_nao_muda_nada() {
    let a = ambiente();
    let c = cpf();
    // A linha do vínculo atual vem antes da do antigo, de propósito.
    let csv = format!(
        "{CABECALHO}\n\
         12;Ana Fictícia;{c};05/03/1990;01/06/2025;;;Cuidador de Exemplo;12x36;EX1;clt;sim;não;;;\n\
         7;Ana Fictícia;{c};05/03/1990;01/02/2023;31/12/2024;Fim do contrato de exemplo;;;;contrato;;;;;Nutrição\n\
         13;Bia Fictícia;;;02/02/2026;;;Cuidador de Exemplo;5x2;;clt;;;;;\n"
    );
    let r = a.rodar(&csv, true);
    assert_eq!(situacoes(&r), [Situacao::Criada, Situacao::Criada, Situacao::Criada], "{r:?}");
    assert!(!r.aplicado);
    assert_eq!(a.contar("SELECT count(*) FROM pessoa"), 0, "a simulação não grava");

    let r = a.rodar(&csv, false);
    assert!(r.aplicado);
    assert_eq!(a.contar("SELECT count(*) FROM pessoa"), 2);
    assert_eq!(a.contar("SELECT count(*) FROM vinculo"), 3);
    assert_eq!(a.contar("SELECT count(*) FROM vinculo_elegibilidade WHERE va = 1 AND vt = 0"), 1);
    assert_eq!(a.contar("SELECT count(*) FROM vinculo WHERE encerramento = '2024-12-31'"), 1);
    assert_eq!(a.contar("SELECT count(*) FROM auditoria WHERE entidade = 'vinculo' AND origem <> 'cli'"), 0);

    let antes = a.mudancas();
    let r = a.rodar(&csv, false);
    assert_eq!(situacoes(&r), [Situacao::JaExiste, Situacao::JaExiste, Situacao::JaExiste], "{r:?}");
    assert_eq!(a.mudancas(), antes, "rodar de novo não muda nada");
}

#[test]
fn completa_o_vazio_e_nao_sobrescreve_o_que_diverge() {
    let a = ambiente();
    let base =
        format!("{CABECALHO}\n5;Caio Fictício;;10/10/1985;02/02/2026;;;Cuidador de Exemplo;5x2;;clt;;;;;\n");
    assert!(a.rodar(&base, false).aplicado);

    let c = cpf();
    let csv = format!(
        "{CABECALHO}\n5;CAIO FICTICIO;{c};10/10/1985;02/02/2026;;;Cuidador de Exemplo;5x2;;clt;sim;sim;;chave-exemplo;\n"
    );
    let r = a.rodar(&csv, false);
    assert_eq!(situacoes(&r), [Situacao::Completada], "{r:?}");
    assert_eq!(
        a.contar("SELECT count(*) FROM pessoa WHERE cpf IS NOT NULL AND pix_chave = 'chave-exemplo'"),
        1
    );
    assert_eq!(a.contar("SELECT count(*) FROM vinculo_elegibilidade WHERE va = 1 AND vt = 1"), 1);

    let csv = format!(
        "{CABECALHO}\n5;Caio Fictício;{c};11/11/1985;03/03/2026;;;Cuidador de Exemplo;12x36;EX1;clt;não;sim;;outra-chave;\n"
    );
    let r = a.rodar(&csv, false);
    let Situacao::Diverge(colunas) = &r.linhas[0].situacao else { panic!("{r:?}") };
    for c in ["nascimento", "pix_chave", "admissao", "escala", "recebe_va/recebe_vt/recebe_adiantamento"] {
        assert!(colunas.iter().any(|x| x == c), "{c}: {colunas:?}");
    }
    assert_eq!(a.contar("SELECT count(*) FROM pessoa WHERE data_nascimento = '1985-10-10'"), 1);
}

#[test]
fn um_erro_nao_grava_nada_e_o_relatorio_nao_mostra_nome_nem_cpf() {
    let a = ambiente();
    let c = cpf();
    let csv = format!(
        "{CABECALHO}\n\
         1;Duda Fictícia;{c};;02/02/2026;;;Cuidador de Exemplo;5x2;;clt;;;;;\n\
         2;Edu Fictício;;;02/02/2026;;;Cargo Que Não Existe;5x2;;clt;;;;;\n\
         1;Fábio Fictício;;;02/02/2026;;;Cuidador de Exemplo;5x2;;clt;;;;;\n\
         3;Gil Fictício;;;02/02/2026;;Motivo sem desligamento;Cuidador de Exemplo;5x2;;clt;;;;;\n\
         4;Hugo Fictício;123;;02/02/2026;;;Cuidador de Exemplo;5x2;;clt;;;;;\n\
         6;Íris Fictícia;;;31/02/2026;;;Cuidador de Exemplo;5x2;;clt;;;;;\n"
    );
    let r = a.rodar(&csv, false);
    assert!(!r.aplicado);
    assert_eq!(r.erros(), 5, "{r:?}");
    assert!(erro(&r, 1).contains("Cargo"), "{r:?}");
    assert!(erro(&r, 2).contains("#1"), "matrícula repetida: {r:?}");
    assert!(erro(&r, 3).contains("ativa"), "motivo numa pessoa ativa: {r:?}");
    assert_eq!(a.contar("SELECT count(*) FROM pessoa"), 0, "tudo ou nada");

    let saida = format!("{r:?}");
    assert!(!saida.contains("Fictíci") && !saida.contains(&c), "{saida}");

    // Cabeçalho com dado no lugar do nome da coluna: a mensagem não o repete.
    let e = a
        .banco
        .com_conexao_escrita(|c| importar(c, "nome;regime;Zeca Fictício\n", "direcao", true))
        .unwrap_err();
    assert!(!e.mensagem_usuario().contains("Zeca"), "{e:?}");
}

#[test]
fn homonimo_sem_dado_para_confirmar_nao_duplica() {
    let a = ambiente();
    let base = format!("{CABECALHO}\n8;Lia Fictícia;;;02/02/2026;;;Cuidador de Exemplo;5x2;;clt;;;;;\n");
    assert!(a.rodar(&base, false).aplicado);
    let csv =
        format!("{CABECALHO}\n8;Lia Fictícia;;01/01/1999;02/02/2026;;;Cuidador de Exemplo;5x2;;clt;;;;;\n");
    let r = a.rodar(&csv, false);
    assert!(erro(&r, 0).contains("confirmar"), "{r:?}");
    assert_eq!(a.contar("SELECT count(*) FROM pessoa"), 1);
}

#[test]
fn o_modelo_tem_o_essencial_e_o_exemplo_e_aceito_como_cabecalho() {
    let m = modelo();
    let cabecalho = m.lines().next().unwrap();
    assert!(cabecalho.starts_with("matricula;nome;cpf;nascimento;admissao;situacao;desligamento;"));
    assert_eq!(cabecalho.split(';').count(), m.lines().nth(1).unwrap().split(';').count());
    // O exemplo aponta cadastros que não existem: erro de linha, não de cabeçalho.
    let r = ambiente().rodar(&m, true);
    assert_eq!(r.erros(), 1, "{r:?}");
}

/// Desligado sem data: a última informação preenche, avança e não recua.
#[test]
fn ultima_informacao_de_desligado_sem_data() {
    let a = ambiente();
    let cab = "matricula;nome;nascimento;regime;admissao;situacao;desligamento;motivo_desligamento;ultima_informacao";
    let linha = |situacao: &str, desligamento: &str, ultima: &str| {
        let motivo = if desligamento.is_empty() { "" } else { "saiu" };
        format!(
            "{cab}\n41;Pessoa Sem Data;01/02/1990;clt;06/01/2025;{situacao};{desligamento};{motivo};{ultima}\n"
        )
    };
    let situacao = |csv: &str| a.rodar(csv, false).linhas[0].situacao.clone();
    let ultima = "SELECT count(*) FROM vinculo WHERE encerramento_desconhecido = 1 AND ultima_informacao = ";

    assert_eq!(situacao(&linha("desligado", "", "")), Situacao::Criada);
    assert_eq!(situacao(&linha("", "", "30/06/2025")), Situacao::Completada);
    assert_eq!(a.contar(format!("{ultima}'2025-06-30'").leak()), 1);
    assert_eq!(situacao(&linha("desligado", "", "30/06/2025")), Situacao::JaExiste);
    assert_eq!(situacao(&linha("", "", "31/08/2025")), Situacao::Completada);
    assert_eq!(a.contar(format!("{ultima}'2025-08-31'").leak()), 1);
    assert_eq!(situacao(&linha("", "", "31/07/2025")), Situacao::Diverge(vec!["ultima_informacao".into()]));
    assert_eq!(a.contar(format!("{ultima}'2025-08-31'").leak()), 1);

    for ruim in [
        linha("ativo", "", "31/08/2025"),
        linha("desligado", "31/08/2025", "31/08/2025"),
        linha("", "", "01/01/2025"),
    ] {
        assert!(matches!(situacao(&ruim), Situacao::Erro(_)), "{ruim}");
    }
    let ativa = format!("{cab}\n42;Pessoa Ativa;01/02/1990;clt;06/01/2025;;;;30/06/2025\n");
    assert!(matches!(situacao(&ativa), Situacao::Erro(_)));
}
