//! Migrações só para frente, embutidas no binário, com snapshot automático antes.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, TransactionBehavior};

use crate::erro::Erro;
use crate::{relogio, snapshot};

pub struct Migracao {
    pub versao: i64,
    pub nome: &'static str,
    pub sql: &'static str,
}

pub const MIGRACOES: &[Migracao] = &[
    Migracao { versao: 1, nome: "plataforma", sql: include_str!("../migracoes/0001_plataforma.sql") },
    Migracao { versao: 2, nome: "contas", sql: include_str!("../migracoes/0002_contas.sql") },
    Migracao { versao: 3, nome: "preferencias", sql: include_str!("../migracoes/0003_preferencias.sql") },
    Migracao { versao: 4, nome: "backup", sql: include_str!("../migracoes/0004_backup.sql") },
    Migracao { versao: 5, nome: "foto_perfil", sql: include_str!("../migracoes/0005_foto_perfil.sql") },
    Migracao { versao: 6, nome: "pessoas", sql: include_str!("../migracoes/0006_pessoas.sql") },
    Migracao { versao: 7, nome: "ficha_completa", sql: include_str!("../migracoes/0007_ficha_completa.sql") },
    Migracao { versao: 8, nome: "escala", sql: include_str!("../migracoes/0008_escala.sql") },
    Migracao { versao: 9, nome: "documentos", sql: include_str!("../migracoes/0009_documentos.sql") },
    Migracao { versao: 10, nome: "cargo_padroes", sql: include_str!("../migracoes/0010_cargo_padroes.sql") },
    Migracao { versao: 11, nome: "ocorrencias", sql: include_str!("../migracoes/0011_ocorrencias.sql") },
    Migracao {
        versao: 12,
        nome: "usuario_pessoa",
        sql: include_str!("../migracoes/0012_usuario_pessoa.sql"),
    },
    Migracao { versao: 13, nome: "importacao", sql: include_str!("../migracoes/0013_importacao.sql") },
    Migracao { versao: 14, nome: "troca", sql: include_str!("../migracoes/0014_troca.sql") },
    Migracao { versao: 15, nome: "municipio", sql: include_str!("../migracoes/0015_municipio.sql") },
    Migracao {
        versao: 16,
        nome: "municipios_ibge",
        sql: include_str!("../migracoes/0016_municipios_ibge.sql"),
    },
    Migracao {
        versao: 17,
        nome: "matricula_liberada",
        sql: include_str!("../migracoes/0017_matricula_liberada.sql"),
    },
    Migracao {
        versao: 18,
        nome: "matricula_zero",
        sql: include_str!("../migracoes/0018_matricula_zero.sql"),
    },
    Migracao {
        versao: 19,
        nome: "departamento_eixo",
        sql: include_str!("../migracoes/0019_departamento_eixo.sql"),
    },
    Migracao {
        versao: 20,
        nome: "livro_pagamentos",
        sql: include_str!("../migracoes/0020_livro_pagamentos.sql"),
    },
    Migracao {
        versao: 21,
        nome: "extra_holerite",
        sql: include_str!("../migracoes/0021_extra_holerite.sql"),
    },
    Migracao { versao: 22, nome: "apuracao", sql: include_str!("../migracoes/0022_apuracao.sql") },
    Migracao { versao: 23, nome: "fechamento", sql: include_str!("../migracoes/0023_fechamento.sql") },
    Migracao {
        versao: 24,
        nome: "documentos_em_massa",
        sql: include_str!("../migracoes/0024_documentos_em_massa.sql"),
    },
    Migracao { versao: 25, nome: "pacote_onvio", sql: include_str!("../migracoes/0025_pacote_onvio.sql") },
    Migracao { versao: 26, nome: "extra_turno", sql: include_str!("../migracoes/0026_extra_turno.sql") },
    Migracao {
        versao: 27,
        nome: "onvio_complemento",
        sql: include_str!("../migracoes/0027_onvio_complemento.sql"),
    },
    Migracao {
        versao: 28,
        nome: "extrato_fechamento_paralelo",
        sql: include_str!("../migracoes/0028_extrato_fechamento_paralelo.sql"),
    },
    Migracao { versao: 29, nome: "folha", sql: include_str!("../migracoes/0029_folha.sql") },
    Migracao {
        versao: 30,
        nome: "vinculo_sem_inicio",
        sql: include_str!("../migracoes/0030_vinculo_sem_inicio.sql"),
    },
    Migracao { versao: 31, nome: "concessoes", sql: include_str!("../migracoes/0031_concessoes.sql") },
    Migracao {
        versao: 32,
        nome: "afastamento_do_colar_sem_volta",
        sql: include_str!("../migracoes/0032_afastamento_do_colar_sem_volta.sql"),
    },
    Migracao {
        versao: 33,
        nome: "feriado_tipo_e_lugar",
        sql: include_str!("../migracoes/0033_feriado_tipo_e_lugar.sql"),
    },
    Migracao { versao: 34, nome: "instalado_em", sql: include_str!("../migracoes/0034_instalado_em.sql") },
    Migracao {
        versao: 35,
        nome: "importacao_de_ocorrencias",
        sql: include_str!("../migracoes/0035_importacao_de_ocorrencias.sql"),
    },
    Migracao {
        versao: 36,
        nome: "edicao_de_vinculos",
        sql: include_str!("../migracoes/0036_edicao_de_vinculos.sql"),
    },
];

/// Migrações que recriam tabela com filhas: rodam com as chaves estrangeiras desligadas
/// (procedimento do SQLite) e só gravam se `foreign_key_check` vier vazio.
const SEM_CHAVES_ESTRANGEIRAS: &[i64] = &[18, 23, 24, 30, 35, 36];

pub fn versao_suportada() -> i64 {
    MIGRACOES.last().map_or(0, |m| m.versao)
}

#[derive(Debug, Default)]
pub struct Relatorio {
    pub versao_anterior: i64,
    pub aplicadas: Vec<i64>,
    pub snapshot: Option<PathBuf>,
}

fn garantir_tabela_controle(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migracao (
            versao     INTEGER PRIMARY KEY,
            nome       TEXT NOT NULL,
            aplicada_em TEXT NOT NULL
        ) STRICT;",
    )
}

pub fn versao_atual(conn: &Connection) -> Result<i64, Erro> {
    let existe: Option<String> = conn
        .query_row(
            "SELECT name FROM sqlite_schema WHERE type = 'table' AND name = 'schema_migracao'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    if existe.is_none() {
        return Ok(0);
    }
    Ok(conn.query_row("SELECT coalesce(max(versao), 0) FROM schema_migracao", [], |r| r.get(0))?)
}

/// Recusa abrir um banco com schema mais novo do que este binário conhece.
pub fn conferir_compatibilidade(conn: &Connection) -> Result<(), Erro> {
    let atual = versao_atual(conn)?;
    if atual > versao_suportada() {
        return Err(Erro::interno(format!(
            "o banco está na versão {atual}, mas este binário só conhece até a {}; atualize o binário",
            versao_suportada()
        )));
    }
    Ok(())
}

pub fn pendentes(conn: &Connection) -> Result<Vec<i64>, Erro> {
    let atual = versao_atual(conn)?;
    Ok(MIGRACOES.iter().filter(|m| m.versao > atual).map(|m| m.versao).collect())
}

/// Aplica as migrações pendentes. Se o banco já tinha schema, faz snapshot verificado antes.
pub fn migrar(conn: &mut Connection, dir_snapshots: &Path) -> Result<Relatorio, Erro> {
    conferir_compatibilidade(conn)?;
    let atual = versao_atual(conn)?;
    let mut relatorio = Relatorio { versao_anterior: atual, ..Default::default() };
    let pendentes: Vec<&Migracao> = MIGRACOES.iter().filter(|m| m.versao > atual).collect();
    if pendentes.is_empty() {
        return Ok(relatorio);
    }
    if atual > 0 {
        relatorio.snapshot = Some(snapshot::criar(conn, dir_snapshots, "pre-migracao")?);
    }
    garantir_tabela_controle(conn)?;
    for m in pendentes {
        let sem_chaves = SEM_CHAVES_ESTRANGEIRAS.contains(&m.versao);
        if sem_chaves {
            conn.pragma_update(None, "foreign_keys", false)?;
        }
        let r = aplicar(conn, m, sem_chaves);
        if sem_chaves {
            conn.pragma_update(None, "foreign_keys", true)?;
        }
        r?;
        relatorio.aplicadas.push(m.versao);
    }
    Ok(relatorio)
}

fn aplicar(conn: &mut Connection, m: &Migracao, conferir_chaves: bool) -> Result<(), Erro> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute_batch(m.sql)
        .map_err(|e| Erro::interno(format!("migração {:04}_{} falhou: {e}", m.versao, m.nome)))?;
    if conferir_chaves {
        let violacoes: i64 =
            tx.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r.get(0))?;
        if violacoes > 0 {
            return Err(Erro::interno(format!(
                "migração {:04}_{} deixaria {violacoes} chave(s) estrangeira(s) quebrada(s)",
                m.versao, m.nome
            )));
        }
    }
    tx.execute(
        "INSERT INTO schema_migracao (versao, nome, aplicada_em) VALUES (?1, ?2, ?3)",
        (m.versao, m.nome, relogio::agora()),
    )?;
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::db::abrir_conexao;

    #[test]
    fn versoes_em_ordem_sem_buracos() {
        for (i, m) in MIGRACOES.iter().enumerate() {
            assert_eq!(m.versao, i as i64 + 1, "migração {} fora de ordem", m.nome);
        }
    }

    #[test]
    fn banco_novo_migra_sem_snapshot_e_e_idempotente() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = abrir_conexao(&dir.path().join("z.db"), false).unwrap();
        let r = migrar(&mut conn, &dir.path().join("snap")).unwrap();
        assert_eq!(r.versao_anterior, 0);
        assert_eq!(r.aplicadas.len(), MIGRACOES.len());
        assert!(r.snapshot.is_none());

        let r2 = migrar(&mut conn, &dir.path().join("snap")).unwrap();
        assert!(r2.aplicadas.is_empty());
        assert_eq!(versao_atual(&conn).unwrap(), versao_suportada());
    }

    #[test]
    fn todas_as_tabelas_sao_strict() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = abrir_conexao(&dir.path().join("z.db"), false).unwrap();
        migrar(&mut conn, &dir.path().join("snap")).unwrap();
        let mut stmt = conn
            .prepare("SELECT name FROM pragma_table_list WHERE schema = 'main' AND type = 'table' AND strict = 0 AND name NOT LIKE 'sqlite_%'")
            .unwrap();
        let nao_strict: Vec<String> = stmt.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        assert!(nao_strict.is_empty(), "tabelas sem STRICT: {nao_strict:?}");
    }

    #[test]
    fn recusa_banco_mais_novo_que_o_binario() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = abrir_conexao(&dir.path().join("z.db"), false).unwrap();
        migrar(&mut conn, &dir.path().join("snap")).unwrap();
        conn.execute(
            "INSERT INTO schema_migracao VALUES (?1, 'futura', '2099-01-01T00:00:00Z')",
            [versao_suportada() + 1],
        )
        .unwrap();
        assert!(conferir_compatibilidade(&conn).is_err());
        assert!(migrar(&mut conn, &dir.path().join("snap")).is_err());
    }

    #[test]
    fn auditoria_e_append_only() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = abrir_conexao(&dir.path().join("z.db"), false).unwrap();
        migrar(&mut conn, &dir.path().join("snap")).unwrap();
        conn.execute(
            "INSERT INTO auditoria (ocorrido_em, acao, entidade, entidade_id, origem)
             VALUES ('2026-12-04T00:00:00Z', 'criacao', 'teste', 'x', 'sistema')",
            [],
        )
        .unwrap();
        assert!(conn.execute("UPDATE auditoria SET motivo = 'x'", []).is_err());
        assert!(conn.execute("DELETE FROM auditoria", []).is_err());
    }

    /// Banco parado na 0001 com dados: a 0002 só acrescenta tabelas; nada da auditoria muda
    /// (linhas, `seq`, triggers append-only).
    #[test]
    fn migra_da_0001_com_dados_preservando_a_auditoria() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = abrir_conexao(&dir.path().join("z.db"), false).unwrap();
        garantir_tabela_controle(&conn).unwrap();
        conn.execute_batch(MIGRACOES[0].sql).unwrap();
        conn.execute("INSERT INTO schema_migracao VALUES (1, 'plataforma', '2026-12-01T00:00:00.000Z')", [])
            .unwrap();
        conn.execute_batch(
            "INSERT INTO usuario (id, login, nome, senha_hash, papel, criado_em, atualizado_em)
             VALUES ('u1', 'sintetico', 'Pessoa Sintética', 'x', 'direcao', '2026-12-01T00:00:00.000Z', '2026-12-01T00:00:00.000Z');
             INSERT INTO auditoria (ocorrido_em, usuario_id, acao, entidade, entidade_id, origem)
             VALUES ('2026-12-01T00:00:00.000Z', 'u1', 'criacao', 'usuario', 'u1', 'teste'),
                    ('2026-12-01T00:00:01.000Z', 'u1', 'login', 'sessao', 's1', 'teste');",
        )
        .unwrap();
        let antes: Vec<(i64, String)> = conn
            .prepare("SELECT seq, acao FROM auditoria ORDER BY seq")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();

        let r = migrar(&mut conn, &dir.path().join("snap")).unwrap();
        assert_eq!(r.versao_anterior, 1);
        assert_eq!(r.aplicadas, (2..=versao_suportada()).collect::<Vec<_>>());
        assert!(r.snapshot.is_some(), "banco com schema ganha snapshot antes da migração");

        let depois: Vec<(i64, String)> = conn
            .prepare("SELECT seq, acao FROM auditoria ORDER BY seq")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(antes, depois);
        assert!(conn.execute("UPDATE auditoria SET motivo = 'x'", []).is_err());
        assert!(conn.execute("DELETE FROM auditoria", []).is_err());
        conn.execute(
            "INSERT INTO auditoria (ocorrido_em, acao, entidade, entidade_id, origem)
             VALUES ('2026-12-04T00:00:00.000Z', 'criacao', 'convite', 'c1', 'teste')",
            [],
        )
        .unwrap();
        assert_eq!(conn.last_insert_rowid(), 3, "o seq continua de onde parou");
    }

    /// Banco parado na 0006 com pessoas fictícias: a 0007 renomeia a matrícula de texto do
    /// vínculo para `codigo_contabilidade`, numera os vínculos pela admissão e recria
    /// `acesso_sensivel` sem perder linhas nem os triggers.
    #[test]
    fn migra_da_0006_numerando_matriculas() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = abrir_conexao(&dir.path().join("z.db"), false).unwrap();
        garantir_tabela_controle(&conn).unwrap();
        for m in &MIGRACOES[..6] {
            conn.execute_batch(m.sql).unwrap();
            conn.execute(
                "INSERT INTO schema_migracao VALUES (?1, ?2, '2026-12-01T00:00:00.000Z')",
                (m.versao, m.nome),
            )
            .unwrap();
        }
        conn.execute_batch(
            "INSERT INTO usuario (id, login, nome, senha_hash, papel, criado_em, atualizado_em)
             VALUES ('u1', 'sintetico', 'Pessoa Sintética', 'x', 'direcao', 't', 't');
             INSERT INTO pessoa (id, nome, nome_busca, criado_em, atualizado_em) VALUES
                ('0002', 'Bruna Exemplo', 'bruna exemplo', 't', 't'),
                ('0001', 'Ana Exemplo', 'ana exemplo', 't', 't');
             INSERT INTO vinculo (id, pessoa_id, tipo, inicio, encerramento, motivo_encerramento, matricula,
                                  criado_em, atualizado_em) VALUES
                ('v2', '0001', 'informal', '2026-01-01', NULL, NULL, 'ONV-7', 't', 't'),
                ('v1', '0001', 'informal', '2025-01-01', '2025-05-31', 'fim do contrato', NULL, 't', 't'),
                ('v3', '0002', 'externo_extra', NULL, NULL, NULL, NULL, 't', 't');
             INSERT INTO acesso_sensivel (ocorrido_em, usuario_id, classe, tipo, alvo)
                VALUES ('t', 'u1', 'pessoal', 'campo', '{}');",
        )
        .unwrap();

        let r = migrar(&mut conn, &dir.path().join("snap")).unwrap();
        assert_eq!(r.aplicadas, (7..=versao_suportada()).collect::<Vec<_>>());
        let numeros: Vec<(String, i64)> = conn
            .prepare("SELECT id, matricula FROM vinculo ORDER BY matricula")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(numeros, [("v1".to_string(), 1), ("v2".to_string(), 2), ("v3".to_string(), 3)]);
        let usadas: i64 = conn.query_row("SELECT count(*) FROM matricula_usada", [], |r| r.get(0)).unwrap();
        assert_eq!(usadas, 3);
        let codigo: String = conn
            .query_row("SELECT codigo_contabilidade FROM vinculo WHERE id = 'v2'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(codigo, "ONV-7");
        let sem_matricula = |tipo: &str| {
            conn.execute(
                "INSERT INTO vinculo (id, pessoa_id, tipo, criado_em, atualizado_em) VALUES (?1, '0001', ?2, 't', 't')",
                (format!("n-{tipo}"), tipo),
            )
        };
        assert!(sem_matricula("clt").is_err(), "CLT exige matrícula");
        sem_matricula("externo_extra").expect("externo/extra não exige");
        assert!(conn.execute("UPDATE vinculo SET matricula = 1 WHERE id = 'v3'", []).is_err(), "única");
        assert!(conn.execute("UPDATE vinculo SET matricula = NULL WHERE id = 'v2'", []).is_err());
        assert!(conn.execute("DELETE FROM matricula_usada", []).is_err());
        conn.execute(
            "INSERT INTO acesso_sensivel (ocorrido_em, usuario_id, classe, tipo, alvo) VALUES ('t', 'u1', 'sensivel', 'campo', '{}')",
            [],
        )
        .unwrap();
        assert_eq!(conn.last_insert_rowid(), 2, "o id continua de onde parou");
        assert!(conn.execute("DELETE FROM acesso_sensivel", []).is_err());
        assert!(conn.execute("UPDATE acesso_sensivel SET tipo = 'zip'", []).is_err());
    }

    #[test]
    fn convite_coerente_com_o_tipo() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = abrir_conexao(&dir.path().join("z.db"), false).unwrap();
        migrar(&mut conn, &dir.path().join("snap")).unwrap();
        conn.execute(
            "INSERT INTO usuario (id, login, nome, senha_hash, papel, criado_em, atualizado_em)
             VALUES ('u1', 'sintetico', 'Pessoa Sintética', 'x', 'direcao', 't', 't')",
            [],
        )
        .unwrap();
        let inserir = |id: &str,
                       tipo: &str,
                       usuario: Option<&str>,
                       nome: Option<&str>,
                       papel: Option<&str>| {
            conn.execute(
                "INSERT INTO convite (id, token_hash, tipo, usuario_id, nome, papel, criado_por, criado_em, expira_em)
                 VALUES (?1, ?1, ?2, ?3, ?4, ?5, 'u1', 't', 't')",
                rusqlite::params![id, tipo, usuario, nome, papel],
            )
        };
        assert!(inserir("a", "cadastro", None, Some("Pessoa"), Some("consulta")).is_ok());
        assert!(inserir("b", "redefinicao", Some("u1"), None, None).is_ok());
        assert!(inserir("c", "cadastro", Some("u1"), Some("Pessoa"), Some("consulta")).is_err());
        assert!(inserir("d", "cadastro", None, None, Some("consulta")).is_err());
        assert!(inserir("e", "redefinicao", None, None, None).is_err());
        assert!(inserir("f", "redefinicao", Some("u1"), Some("Pessoa"), None).is_err());
        assert!(inserir("g", "cadastro", None, Some("Pessoa"), Some("chefe")).is_err());
        assert!(inserir("h", "outro", None, Some("Pessoa"), Some("consulta")).is_err());
        assert!(
            inserir("i", "redefinicao", Some("u1"), None, None).is_err(),
            "uma redefinição aberta por usuário"
        );
        assert!(
            conn.execute("UPDATE convite SET usado_em = 't' WHERE id = 'a'", []).is_err(),
            "usado_em e usado_por andam juntos"
        );
        assert!(
            conn.execute(
                "UPDATE convite SET usado_em = 't', usado_por = 'u1', revogado_em = 't' WHERE id = 'a'",
                []
            )
            .is_err(),
            "usado e revogado ao mesmo tempo, não"
        );
    }

    /// A 0011 reconstrói `ocorrencia` (vínculo opcional) com as chaves estrangeiras ligadas,
    /// sem perder as férias registradas.
    #[test]
    fn migra_da_0010_mantendo_ocorrencias_e_ferias() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = abrir_conexao(&dir.path().join("z.db"), false).unwrap();
        garantir_tabela_controle(&conn).unwrap();
        for m in &MIGRACOES[..10] {
            conn.execute_batch(m.sql).unwrap();
            conn.execute(
                "INSERT INTO schema_migracao VALUES (?1, ?2, '2026-12-01T00:00:00.000Z')",
                (m.versao, m.nome),
            )
            .unwrap();
        }
        conn.execute_batch(
            "INSERT INTO pessoa (id, nome, nome_busca, criado_em, atualizado_em) VALUES
                ('p1', 'Ana Exemplo', 'ana exemplo', 't', 't');
             INSERT INTO vinculo (id, pessoa_id, tipo, inicio, matricula, criado_em, atualizado_em) VALUES
                ('v1', 'p1', 'informal', '2025-01-01', '1', 't', 't');
             INSERT INTO ocorrencia (id, vinculo_id, tipo_id, inicio, fim, registrado_em) VALUES
                ('o1', 'v1', '01a25104-d180-7000-8000-000000000000', '2026-01-05', '2026-01-24', 't');
             INSERT INTO ocorrencia_ferias (ocorrencia_id, dias) VALUES ('o1', 20);",
        )
        .unwrap();

        let r = migrar(&mut conn, &dir.path().join("snap")).unwrap();
        assert_eq!(r.aplicadas.first(), Some(&11));
        let dias: i64 = conn
            .query_row("SELECT dias FROM ocorrencia_ferias WHERE ocorrencia_id = 'o1'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(dias, 20);
        let derivados: Option<String> = conn
            .query_row("SELECT dias_derivados_em FROM ocorrencia WHERE id = 'o1'", [], |r| r.get(0))
            .unwrap();
        assert!(derivados.is_none(), "a derivação dos dias antigos fica para a partida");
        let violacoes: i64 =
            conn.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r.get(0)).unwrap();
        assert_eq!(violacoes, 0);
        // A filha continua apontando para a tabela nova.
        assert!(
            conn.execute("INSERT INTO ocorrencia_ferias (ocorrencia_id) VALUES ('nao-existe')", []).is_err()
        );
        let tipos: i64 = conn.query_row("SELECT count(*) FROM ocorrencia_tipo", [], |r| r.get(0)).unwrap();
        // 15 até a 0011, mais a "Troca de plantão" da 0014.
        assert_eq!(tipos, 16);
    }

    /// Banco parado na 0016 com uma matrícula corrigida antes da regra nova (#2 → #215): a 0017
    /// libera o #2 e mantém o resto em uso.
    #[test]
    fn migra_da_0016_liberando_a_matricula_corrigida() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = abrir_conexao(&dir.path().join("z.db"), false).unwrap();
        garantir_tabela_controle(&conn).unwrap();
        for m in &MIGRACOES[..16] {
            conn.execute_batch(m.sql).unwrap();
            conn.execute(
                "INSERT INTO schema_migracao VALUES (?1, ?2, '2026-12-01T00:00:00.000Z')",
                (m.versao, m.nome),
            )
            .unwrap();
        }
        conn.execute_batch(
            "INSERT INTO pessoa (id, nome, nome_busca, criado_em, atualizado_em) VALUES
                ('p1', 'Ana Exemplo', 'ana exemplo', 't', 't'),
                ('p2', 'Bruna Exemplo', 'bruna exemplo', 't', 't');
             INSERT INTO vinculo (id, pessoa_id, tipo, inicio, matricula, criado_em, atualizado_em) VALUES
                ('v1', 'p1', 'informal', '2025-01-01', 1, 't', 't'),
                ('v2', 'p2', 'informal', '2025-01-01', 215, 't', 't');
             INSERT INTO matricula_usada (numero, vinculo_id, usada_em) VALUES
                (1, 'v1', '2026-01-01T00:00:00.000Z'),
                (2, 'v2', '2026-01-02T00:00:00.000Z'),
                (215, 'v2', '2026-01-03T00:00:00.000Z');",
        )
        .unwrap();
        migrar(&mut conn, &dir.path().join("snap")).unwrap();
        let em_uso: Vec<i64> = conn
            .prepare("SELECT numero FROM matricula_em_uso ORDER BY numero")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(em_uso, [1, 215]);
        // Append-only e sem número em uso duas vezes.
        assert!(conn.execute("DELETE FROM matricula_atribuicao", []).is_err());
        assert!(conn.execute("DELETE FROM matricula_liberacao", []).is_err());
        assert!(
            conn.execute(
                "INSERT INTO matricula_atribuicao (numero, vinculo_id, usada_em) VALUES (1, 'v2', 't')",
                []
            )
            .is_err()
        );
        conn.execute(
            "INSERT INTO matricula_atribuicao (numero, vinculo_id, usada_em) VALUES (2, 'v1', 't')",
            [],
        )
        .unwrap();
        // 0018: vínculos e atribuições copiados, chaves íntegras, #0 aceito.
        let (vinculos, seqs, violacoes): (i64, i64, i64) = conn
            .query_row(
                "SELECT (SELECT count(*) FROM vinculo), (SELECT max(seq) FROM matricula_atribuicao),
                        (SELECT count(*) FROM pragma_foreign_key_check)",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!((vinculos, seqs, violacoes), (2, 4, 0));
        let fk: bool = conn.query_row("PRAGMA foreign_keys", [], |r| r.get(0)).unwrap();
        assert!(fk, "as chaves estrangeiras voltam a valer depois da 0018");
        conn.execute_batch(
            "INSERT INTO pessoa (id, nome, nome_busca, criado_em, atualizado_em) VALUES
                ('p0', 'Fundadora Exemplo', 'fundadora exemplo', 't', 't');
             INSERT INTO vinculo (id, pessoa_id, tipo, inicio, matricula, criado_em, atualizado_em) VALUES
                ('v0', 'p0', 'informal', '2000-01-01', 0, 't', 't');
             INSERT INTO matricula_atribuicao (numero, vinculo_id, usada_em) VALUES (0, 'v0', 't');",
        )
        .unwrap();
        assert!(conn.execute("UPDATE vinculo SET matricula = -1 WHERE id = 'v0'", []).is_err());
    }

    /// A 0030 recria `vinculo`: nenhuma coluna pode se perder na cópia.
    #[test]
    fn migra_da_0029_copiando_todas_as_colunas_do_vinculo() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = abrir_conexao(&dir.path().join("z.db"), false).unwrap();
        garantir_tabela_controle(&conn).unwrap();
        // Como o `migrar`: as que recriam tabela rodam com as chaves estrangeiras desligadas.
        for m in &MIGRACOES[..29] {
            aplicar(&mut conn, m, SEM_CHAVES_ESTRANGEIRAS.contains(&m.versao)).unwrap();
        }
        conn.execute_batch(
            "INSERT INTO pessoa (id, nome, nome_busca, criado_em, atualizado_em) VALUES
                ('p1', 'Ana Exemplo', 'ana exemplo', 't', 't');
             INSERT INTO sindicato (id, nome, criado_em, atualizado_em) VALUES ('s1', 'Sindicato Exemplo', 't', 't');
             INSERT INTO vinculo (id, pessoa_id, tipo, inicio, encerramento, motivo_encerramento, codigo_contabilidade,
                especialidade, versao, criado_em, atualizado_em, matricula, inicio_atividades, primeiro_emprego,
                aso_data, sindicato_id, contribuicao_situacao, contribuicao_valor_centavos, contribuicao_percentual,
                contribuicao_observacao) VALUES
                ('v1', 'p1', 'clt', '2020-01-02', '2024-03-04', 'motivo', 'cod', 'esp', 3, 'c', 'a', 7,
                 '2020-01-03', 1, '2019-12-30', 's1', 'autorizada', 100, 200, 'obs');",
        )
        .unwrap();
        let tudo = |c: &rusqlite::Connection| -> Vec<(String, rusqlite::types::Value)> {
            let mut stmt = c.prepare("SELECT * FROM vinculo").unwrap();
            let nomes: Vec<String> = stmt.column_names().map(|n| n.to_string()).collect();
            stmt.query_row([], |r| {
                nomes.iter().enumerate().map(|(i, n)| Ok((n.clone(), r.get(i)?))).collect()
            })
            .unwrap()
        };
        let antes = tudo(&conn);
        migrar(&mut conn, &dir.path().join("snap")).unwrap();
        assert_eq!(tudo(&conn), antes);
        conn.execute(
            "INSERT INTO vinculo (id, pessoa_id, tipo, encerramento_desconhecido, matricula, criado_em, atualizado_em)
             VALUES ('v2', 'p1', 'clt', 1, 8, 't', 't')",
            [],
        )
        .unwrap();
    }
    /// A 0035 recria `ocorrencia` e o lote de importação: nada se perde, a origem antiga vira
    /// `importacao` e a procedência passa para `ocorrencia_importada`.
    #[test]
    fn migra_da_0034_trocando_a_origem_da_importacao() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = abrir_conexao(&dir.path().join("z.db"), false).unwrap();
        garantir_tabela_controle(&conn).unwrap();
        for m in &MIGRACOES[..34] {
            aplicar(&mut conn, m, SEM_CHAVES_ESTRANGEIRAS.contains(&m.versao)).unwrap();
        }
        conn.execute_batch(&format!(
            "INSERT INTO pessoa (id, nome, nome_busca, criado_em, atualizado_em) VALUES
                ('p1', 'Ana Exemplo', 'ana exemplo', 't', 't');
             INSERT INTO vinculo (id, pessoa_id, tipo, inicio, matricula, criado_em, atualizado_em) VALUES
                ('v1', 'p1', 'clt', '2020-01-02', 7, 't', 't');
             INSERT INTO ocorrencia (id, vinculo_id, tipo_id, inicio, fim, observacao, origem, ref_externa,
                                     minutos, dias_manuais, dias_derivados_em, registrado_em, versao) VALUES
                ('o1', 'v1', '{f}', '2026-10-01', '2026-10-02', 'obs', 'manual', NULL, NULL, 1, 't', 't', 3),
                ('o2', 'v1', '{f}', '2026-10-03', NULL, NULL, 'legado_planilha', 'ref', NULL, 0, 't', 't', 1);",
            f = "01a25104-d198-7018-8018-000000000018",
        ))
        .unwrap();
        let linhas = |c: &rusqlite::Connection| -> Vec<Vec<rusqlite::types::Value>> {
            let mut stmt = c.prepare("SELECT * FROM ocorrencia ORDER BY id").unwrap();
            let n = stmt.column_count();
            stmt.query_map([], |r| (0..n).map(|i| r.get(i)).collect())
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap()
        };
        let mut antes = linhas(&conn);
        migrar(&mut conn, &dir.path().join("snap")).unwrap();
        let origem = rusqlite::types::Value::Text("importacao".into());
        let i = antes[1].iter().position(|v| *v == rusqlite::types::Value::Text("legado_planilha".into()));
        antes[1][i.unwrap()] = origem;
        assert_eq!(linhas(&conn), antes);
        assert!(
            conn.execute("UPDATE ocorrencia SET origem = 'legado_planilha' WHERE id = 'o2'", []).is_err()
        );
    }

    /// A 0036 recria `vinculo`: nada se perde, o que já se sobrepõe fica como está (a regra vale só
    /// para gravações novas), o motivo do desligamento vira opcional e o vínculo sem uso pode sair.
    #[test]
    fn migra_da_0035_com_vinculos_que_ja_se_sobrepoem() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = abrir_conexao(&dir.path().join("z.db"), false).unwrap();
        garantir_tabela_controle(&conn).unwrap();
        for m in &MIGRACOES[..35] {
            aplicar(&mut conn, m, SEM_CHAVES_ESTRANGEIRAS.contains(&m.versao)).unwrap();
        }
        conn.execute_batch(
            "INSERT INTO pessoa (id, nome, nome_busca, criado_em, atualizado_em) VALUES
                ('p1', 'Ana Exemplo', 'ana exemplo', 't', 't');
             INSERT INTO vinculo (id, pessoa_id, tipo, inicio, matricula, criado_em, atualizado_em) VALUES
                ('v1', 'p1', 'clt', '2020-01-02', 7, 't', 't'),
                ('v2', 'p1', 'informal', '2020-06-01', 8, 't', 't');
             INSERT INTO matricula_atribuicao (numero, vinculo_id, usada_em) VALUES (7, 'v1', 't'), (8, 'v2', 't');",
        )
        .unwrap();
        migrar(&mut conn, &dir.path().join("snap")).unwrap();
        let n: i64 = conn.query_row("SELECT count(*) FROM vinculo", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 2, "o que já se sobrepunha continua lá");
        // Mexer em outra coisa nos dois não esbarra na regra nova.
        conn.execute("UPDATE vinculo SET codigo_contabilidade = 'X' WHERE id = 'v2'", []).unwrap();
        // Mexer nas datas para continuar sobreposto, sim.
        assert!(conn.execute("UPDATE vinculo SET inicio = '2020-02-01' WHERE id = 'v2'", []).is_err());
        // Um terceiro por cima é recusado; depois do fim, não.
        let novo = |id: &str, tipo: &str, inicio: &str, m: i64| {
            conn.execute(
                "INSERT INTO vinculo (id, pessoa_id, tipo, inicio, matricula, criado_em, atualizado_em)
                 VALUES (?1, 'p1', ?2, ?3, ?4, 't', 't')",
                rusqlite::params![id, tipo, inicio, m],
            )
        };
        assert!(novo("v3", "informal", "2021-01-01", 9).is_err());
        // Desligamento sem motivo (o CHECK antigo recusava).
        conn.execute("UPDATE vinculo SET encerramento = '2020-05-31' WHERE id = 'v1'", []).unwrap();
        conn.execute("UPDATE vinculo SET encerramento = '2020-12-31' WHERE id = 'v2'", []).unwrap();
        assert!(conn.execute("UPDATE vinculo SET motivo_encerramento = '  ' WHERE id = 'v1'", []).is_err());
        novo("v3", "informal", "2021-01-01", 9).unwrap();
        // Externo convive com qualquer um.
        conn.execute(
            "INSERT INTO vinculo (id, pessoa_id, tipo, criado_em, atualizado_em) VALUES ('v4', 'p1', 'externo_extra', 't', 't')",
            [],
        )
        .unwrap();
        // Sem data de início não há como saber; só dois em aberto se sobrepõem.
        assert!(
            conn.execute(
                "INSERT INTO vinculo (id, pessoa_id, tipo, matricula, criado_em, atualizado_em)
                 VALUES ('v5', 'p1', 'clt', 10, 't', 't')",
                [],
            )
            .is_err(),
            "o contrato v3 está em aberto"
        );
        // Excluir um vínculo sem uso, com matrícula atribuída.
        conn.execute("DELETE FROM vinculo WHERE id = 'v3'", []).unwrap();
        // A matrícula zero continua valendo na atribuição.
        conn.execute(
            "INSERT INTO matricula_atribuicao (numero, vinculo_id, usada_em) VALUES (0, 'v1', 't')",
            [],
        )
        .unwrap();
    }

    /// A 0032 reabre só o afastamento que o colar gravou como um dia (fim = início): criação com
    /// `lote_id`, sem mexida depois, a partir de 15/12/2026. O resto fica como estava.
    #[test]
    fn migra_da_0031_reabrindo_so_o_afastamento_do_colar() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = abrir_conexao(&dir.path().join("z.db"), false).unwrap();
        garantir_tabela_controle(&conn).unwrap();
        for m in &MIGRACOES[..31] {
            aplicar(&mut conn, m, SEM_CHAVES_ESTRANGEIRAS.contains(&m.versao)).unwrap();
        }
        const AFAST: &str = "01a25104-d181-7001-8001-000000000001";
        const FERIAS: &str = "01a25104-d180-7000-8000-000000000000";
        conn.execute_batch(&format!(
            "INSERT INTO pessoa (id, nome, nome_busca, criado_em, atualizado_em) VALUES
                ('p1', 'Ana Exemplo', 'ana exemplo', 't', 't');
             INSERT INTO vinculo (id, pessoa_id, tipo, inicio, matricula, criado_em, atualizado_em) VALUES
                ('v1', 'p1', 'clt', '2020-01-02', 7, 't', 't');
             INSERT INTO ocorrencia (id, vinculo_id, tipo_id, inicio, fim, registrado_em, dias_derivados_em) VALUES
                ('colado',    'v1', '{AFAST}', '2026-12-10', '2026-12-10', '2026-12-15T10:00:00.000Z', 't'),
                ('avulso',    'v1', '{AFAST}', '2026-12-11', '2026-12-11', '2026-12-15T10:00:00.000Z', 't'),
                ('mexido',    'v1', '{AFAST}', '2026-12-12', '2026-12-12', '2026-12-15T10:00:00.000Z', 't'),
                ('ferias',    'v1', '{FERIAS}', '2026-12-13', '2026-12-13', '2026-12-15T10:00:00.000Z', 't'),
                ('com_fim',   'v1', '{AFAST}', '2026-12-14', '2026-12-20', '2026-12-15T10:00:00.000Z', 't'),
                ('antigo',    'v1', '{AFAST}', '2026-12-01', '2026-12-01', '2026-12-14T10:00:00.000Z', 't');
             INSERT INTO auditoria (ocorrido_em, acao, entidade, entidade_id, origem, lote_id) VALUES
                ('t', 'criacao', 'ocorrencia', 'colado', 'ui', 'lote1'),
                ('t', 'criacao', 'ocorrencia', 'avulso', 'ui', NULL),
                ('t', 'criacao', 'ocorrencia', 'mexido', 'ui', 'lote1'),
                ('t', 'correcao', 'ocorrencia', 'mexido', 'ui', NULL),
                ('t', 'criacao', 'ocorrencia', 'ferias', 'ui', 'lote1'),
                ('t', 'criacao', 'ocorrencia', 'com_fim', 'ui', 'lote1'),
                ('t', 'criacao', 'ocorrencia', 'antigo', 'ui', 'lote0');"
        ))
        .unwrap();

        migrar(&mut conn, &dir.path().join("snap")).unwrap();

        let estado = |id: &str| -> (Option<String>, i64, Option<String>) {
            conn.query_row("SELECT fim, versao, dias_derivados_em FROM ocorrencia WHERE id = ?1", [id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .unwrap()
        };
        assert_eq!(estado("colado"), (None, 2, None), "reaberto e com os dias para refazer");
        for (id, fim) in [
            ("avulso", "2026-12-11"),
            ("mexido", "2026-12-12"),
            ("ferias", "2026-12-13"),
            ("com_fim", "2026-12-20"),
            ("antigo", "2026-12-01"),
        ] {
            assert_eq!(estado(id), (Some(fim.to_string()), 1, Some("t".to_string())), "{id} não se mexe");
        }
        let (n, motivo, origem, depois): (i64, String, String, String) = conn
            .query_row(
                "SELECT count(*), motivo, origem, depois FROM auditoria WHERE acao = 'correcao' AND entidade_id = 'colado'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(
            (n, motivo.as_str(), origem.as_str()),
            (1, "correção do colar: afastamento sem volta", "sistema")
        );
        assert!(depois.contains("\"pessoa_id\":\"p1\"") && depois.contains("\"fim\":null"), "{depois}");
        let outras: i64 = conn
            .query_row(
                "SELECT count(*) FROM auditoria WHERE origem = 'sistema' AND entidade_id <> 'colado'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(outras, 0);
        // Rodar de novo não acha mais nada (fim já é nulo).
        conn.execute_batch(MIGRACOES[31].sql).unwrap();
        let n2: i64 = conn
            .query_row("SELECT count(*) FROM auditoria WHERE origem = 'sistema'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n2, 1);
    }

    /// A 0033 mantém os feriados de antes como `feriado` (com efeito) e sem lugar nem fonte; só
    /// aceita os dois tipos.
    #[test]
    fn migra_da_0032_mantendo_os_feriados_como_feriado() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = abrir_conexao(&dir.path().join("z.db"), false).unwrap();
        garantir_tabela_controle(&conn).unwrap();
        for m in &MIGRACOES[..32] {
            aplicar(&mut conn, m, SEM_CHAVES_ESTRANGEIRAS.contains(&m.versao)).unwrap();
        }
        conn.execute(
            "INSERT INTO feriado (id, data, nome, abrangencia, criado_em, atualizado_em)
             VALUES ('f1', '2026-12-25', 'Natal', 'nacional', 't', 't')",
            [],
        )
        .unwrap();
        migrar(&mut conn, &dir.path().join("snap")).unwrap();
        let (tipo, uf, ibge, fonte): (String, Option<String>, Option<String>, Option<String>) = conn
            .query_row("SELECT tipo, uf, municipio_ibge, fonte FROM feriado", [], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })
            .unwrap();
        assert_eq!((tipo.as_str(), uf, ibge, fonte), ("feriado", None, None, None));
        conn.execute(
            "INSERT INTO feriado (id, data, nome, abrangencia, tipo, criado_em, atualizado_em)
             VALUES ('f2', '2027-02-08', 'Carnaval', 'nacional', 'facultativo', 't', 't')",
            [],
        )
        .unwrap();
        assert!(
            conn.execute(
                "INSERT INTO feriado (id, data, nome, abrangencia, tipo, criado_em, atualizado_em)
                 VALUES ('f3', '2027-02-09', 'X', 'nacional', 'outro', 't', 't')",
                [],
            )
            .is_err()
        );
    }

    /// A 0034 grava `instalado_em` com o registro mais antigo (migração, usuário ou auditoria),
    /// uma vez só; num banco novo vale o primeiro arranque.
    #[test]
    fn instalado_em_vem_do_registro_mais_antigo_e_nao_e_sobrescrito() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = abrir_conexao(&dir.path().join("z.db"), false).unwrap();
        garantir_tabela_controle(&conn).unwrap();
        for m in &MIGRACOES[..33] {
            aplicar(&mut conn, m, SEM_CHAVES_ESTRANGEIRAS.contains(&m.versao)).unwrap();
        }
        // Banco de produção já existente: migrações datadas de dezembro, usuário e auditoria
        // mais antigos que elas (o usuário é o mais velho).
        conn.execute("UPDATE schema_migracao SET aplicada_em = '2026-12-01T10:00:00.000Z'", []).unwrap();
        conn.execute(
            "INSERT INTO usuario (id, login, nome, senha_hash, papel, criado_em, atualizado_em)
             VALUES ('u1', 'dir', 'Direção', 'x', 'direcao', '2026-11-20T09:00:00.000Z', 't')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO auditoria (ocorrido_em, acao, entidade, entidade_id, origem)
             VALUES ('2026-11-25T09:00:00.000Z', 'criacao', 'usuario', 'u1', 'ui')",
            [],
        )
        .unwrap();
        migrar(&mut conn, &dir.path().join("snap")).unwrap();
        let lido = |c: &rusqlite::Connection| -> String {
            c.query_row("SELECT valor FROM configuracao WHERE chave = 'instalado_em'", [], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(lido(&conn), "2026-11-20T09:00:00.000Z");
    }

    /// Banco novo: as migrações do mesmo arranque dão o `instalado_em`.
    #[test]
    fn banco_novo_grava_instalado_em_no_primeiro_arranque() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = abrir_conexao(&dir.path().join("z.db"), false).unwrap();
        migrar(&mut conn, &dir.path().join("snap")).unwrap();
        let (v, primeira): (String, String) = conn
            .query_row(
                "SELECT (SELECT valor FROM configuracao WHERE chave = 'instalado_em'),
                        (SELECT min(aplicada_em) FROM schema_migracao)",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(v, primeira);
    }
}
