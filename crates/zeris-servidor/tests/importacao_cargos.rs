//! `zeris cargos importar` (F2): simulação, tudo ou nada, idempotência, origem `cli` e
//! recusa de banco em outra versão. Só dados sintéticos.

use zeris_dominio::Papel;
use zeris_servidor::config::Config;
use zeris_servidor::db::Banco;
use zeris_servidor::importacao_cargos::{Acao, importar};
use zeris_servidor::{auth, migracoes};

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
            for (login, papel) in [("direcao", Papel::Direcao), ("administrativo", Papel::Administrativo)] {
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
    Ambiente { _dir: dir, banco }
}

impl Ambiente {
    fn rodar(&self, csv: &str, simular: bool) -> zeris_servidor::importacao_cargos::Relatorio {
        self.banco.com_conexao_escrita(|c| importar(c, csv, "direcao", simular)).unwrap()
    }

    fn contar(&self, sql: &'static str) -> i64 {
        self.banco.ler_sync(move |c| Ok(c.query_row(sql, [], |r| r.get(0))?)).unwrap()
    }
}

const CSV: &str = "nome;cbo;salario;a_partir_de\n\
                   Cuidador Exemplo;5162-10;2.000,00;01/01/2027\n\
                   Cozinheiro Exemplo;;;\n";

#[test]
fn simula_aplica_e_repetir_nao_muda_nada() {
    let a = ambiente();
    let r = a.rodar(CSV, true);
    assert_eq!(r.linhas.iter().map(|l| l.acao.clone()).collect::<Vec<_>>(), [Acao::Criar, Acao::Criar]);
    assert!(!r.aplicado);
    assert_eq!(a.contar("SELECT count(*) FROM cargo"), 0, "a simulação não grava");

    let r = a.rodar(CSV, false);
    assert!(r.aplicado);
    assert_eq!(a.contar("SELECT count(*) FROM cargo"), 2);
    assert_eq!(a.contar("SELECT valor_centavos FROM cargo_salario"), 200_000);
    assert_eq!(a.contar("SELECT count(*) FROM cargo WHERE cbo = '516210'"), 1);
    assert_eq!(
        a.contar("SELECT count(*) FROM auditoria WHERE entidade = 'cargo' AND origem = 'cli' AND lote_id IS NOT NULL"),
        2
    );

    // Idempotente: o mesmo arquivo de novo não grava nada.
    let auditoria = a.contar("SELECT count(*) FROM auditoria");
    let r = a.rodar(CSV, false);
    assert!(r.linhas.iter().all(|l| l.acao == Acao::SemMudanca), "{:?}", r.linhas);
    assert_eq!(a.contar("SELECT count(*) FROM auditoria"), auditoria);

    // Reajuste: salário novo a partir de uma data, o anterior fica no histórico.
    let r = a.rodar("nome,salario,a_partir_de\ncuidador exemplo,\"2.100,00\",2027-05-01\n", false);
    assert_eq!(r.linhas[0].acao, Acao::Reajustar { de: Some(200_000), para: 210_000 });
    assert_eq!(a.contar("SELECT count(*) FROM cargo_salario"), 2);
    assert_eq!(a.contar("SELECT count(*) FROM cargo"), 2, "nome sem distinção de maiúsculas");
}

#[test]
fn uma_linha_com_erro_e_nada_e_gravado() {
    let a = ambiente();
    let csv = "nome;salario;a_partir_de\n\
               Valido Exemplo;1.500,00;2027-01-01\n\
               Salario Ruim Exemplo;1,500.00;2027-01-01\n\
               Sem Data Exemplo;1.000,00;\n\
               Valido Exemplo;;\n";
    let r = a.rodar(csv, false);
    assert!(!r.aplicado);
    assert_eq!(r.erros(), 3, "{:?}", r.linhas);
    assert_eq!(r.linhas[1].numero, 3);
    assert_eq!(a.contar("SELECT count(*) FROM cargo"), 0);
    assert_eq!(a.contar("SELECT count(*) FROM auditoria WHERE entidade = 'cargo'"), 0);

    // CBO diferente do cadastrado: a importação não muda CBO.
    a.rodar("nome;cbo\nCbo Exemplo;516210\n", false);
    let r = a.rodar("nome;cbo\nCbo Exemplo;322205\n", false);
    assert!(matches!(&r.linhas[0].acao, Acao::Erro(e) if e.contains("CBO")), "{:?}", r.linhas);
}

#[test]
fn recusa_quem_nao_e_direcao_e_banco_em_outra_versao() {
    let a = ambiente();
    let r = a.banco.com_conexao_escrita(|c| importar(c, CSV, "administrativo", false));
    assert!(r.is_err());
    // Banco "à frente" do binário (outro servidor já migrou): recusa sem tocar em nada.
    a.banco
        .escrever_sync(|tx| {
            tx.execute(
                "INSERT INTO schema_migracao (versao, nome, aplicada_em) VALUES (999, 'futura', '2027-01-01T00:00:00.000Z')",
                [],
            )?;
            Ok(())
        })
        .unwrap();
    let r = a.banco.com_conexao_escrita(|c| importar(c, CSV, "direcao", true));
    assert!(r.unwrap_err().to_string().contains("versao_do_banco"));
}
