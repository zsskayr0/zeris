//! `zeris vinculos tornar-externo` (D52). Só dados sintéticos.

use zeris_dominio::Papel;
use zeris_servidor::config::Config;
use zeris_servidor::db::Banco;
use zeris_servidor::vinculos_lote::tornar_externo;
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
            tx.execute_batch(
                "INSERT INTO pessoa (id, nome, nome_busca, criado_em, atualizado_em) VALUES
                    ('p1', 'Ana Exemplo', 'ana exemplo', 't', 't'), ('p2', 'Bia Exemplo', 'bia exemplo', 't', 't');
                 INSERT INTO vinculo (id, pessoa_id, tipo, inicio, encerramento_desconhecido, matricula,
                                      criado_em, atualizado_em) VALUES
                    ('v1', 'p1', 'informal', '2026-01-05', 1, 152, 't', 't'),
                    ('v2', 'p2', 'clt', '2026-01-05', 0, 154, 't', 't');
                 INSERT INTO vinculo_escala (id, vinculo_id, inicio, tipo_escala)
                    VALUES ('e1', 'v1', '2026-01-05', 'expediente_5x2');
                 INSERT INTO ocorrencia (id, vinculo_id, tipo_id, inicio, registrado_em, dias_derivados_em)
                    VALUES ('o1', 'v2', '01a25104-d198-7018-8018-000000000018', '2026-02-02', 't', 't');",
            )?;
            Ok(())
        })
        .unwrap();
    Ambiente { _dir: dir, banco }
}

impl Ambiente {
    fn contar(&self, sql: &'static str) -> i64 {
        self.banco.ler_sync(move |c| Ok(c.query_row(sql, [], |r| r.get(0))?)).unwrap()
    }

    fn rodar(&self, matricula: i64, simular: bool) -> Result<bool, String> {
        self.banco
            .com_conexao_escrita(|c| tornar_externo(c, matricula, "direcao", simular))
            .map(|r| r.aplicado)
            .map_err(|e| e.to_string())
    }
}

#[test]
fn troca_o_vinculo_sem_uso_e_recusa_o_usado() {
    let a = ambiente();
    assert_eq!(a.rodar(152, true), Ok(false));
    assert_eq!(a.contar("SELECT count(*) FROM vinculo WHERE matricula = 152"), 1, "a simulação não grava");

    let e = a.rodar(154, false).unwrap_err();
    assert!(e.contains("ocorrências") && !e.contains("Bia"), "{e}");
    assert!(a.rodar(999, false).is_err());

    assert_eq!(a.rodar(152, false), Ok(true));
    assert_eq!(
        a.contar(
            "SELECT count(*) FROM vinculo WHERE id = 'v1' AND tipo = 'externo_extra' AND matricula IS NULL
             AND encerramento_desconhecido = 0"
        ),
        1
    );
    assert_eq!(a.contar("SELECT count(*) FROM vinculo_escala"), 0);
    assert_eq!(
        a.contar(
            "SELECT count(*) FROM auditoria WHERE entidade = 'vinculo' AND origem = 'cli' AND lote_id IS NOT NULL"
        ),
        1
    );
}
