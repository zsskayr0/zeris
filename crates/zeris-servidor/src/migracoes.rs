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

pub const MIGRACOES: &[Migracao] = &[Migracao {
    versao: 1,
    nome: "plataforma",
    sql: include_str!("../migracoes/0001_plataforma.sql"),
}];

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
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch(m.sql)
            .map_err(|e| Erro::interno(format!("migração {:04}_{} falhou: {e}", m.versao, m.nome)))?;
        tx.execute(
            "INSERT INTO schema_migracao (versao, nome, aplicada_em) VALUES (?1, ?2, ?3)",
            (m.versao, m.nome, relogio::agora()),
        )?;
        tx.commit()?;
        relatorio.aplicadas.push(m.versao);
    }
    Ok(relatorio)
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
}
