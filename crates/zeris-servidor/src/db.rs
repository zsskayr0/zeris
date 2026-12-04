//! Acesso ao SQLite (ADR 0002): uma conexão de escrita serializada com
//! `BEGIN IMMEDIATE` e um pool de conexões de leitura `query_only`.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rusqlite::{Connection, Transaction, TransactionBehavior};

use crate::erro::Erro;

/// Conexões de leitura mantidas abertas para reúso.
const MAX_LEITURAS_OCIOSAS: usize = 4;

#[derive(Clone)]
pub struct Banco {
    caminho: Arc<PathBuf>,
    escrita: Arc<Mutex<Connection>>,
    leituras: Arc<Mutex<Vec<Connection>>>,
}

pub fn abrir_conexao(caminho: &Path, leitura: bool) -> rusqlite::Result<Connection> {
    let conn = Connection::open(caminho)?;
    configurar(&conn, leitura)?;
    Ok(conn)
}

fn configurar(conn: &Connection, leitura: bool) -> rusqlite::Result<()> {
    conn.busy_timeout(Duration::from_secs(5))?;
    let modo: String = conn.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))?;
    debug_assert_eq!(modo.to_ascii_lowercase(), "wal");
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.pragma_update(None, "synchronous", "FULL")?;
    if leitura {
        conn.pragma_update(None, "query_only", "ON")?;
    }
    Ok(())
}

impl Banco {
    /// Abre (ou cria) o arquivo do banco. Não aplica migrações.
    pub fn abrir(caminho: &Path) -> Result<Self, Erro> {
        if let Some(dir) = caminho.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let escrita = abrir_conexao(caminho, false)?;
        Ok(Self {
            caminho: Arc::new(caminho.to_path_buf()),
            escrita: Arc::new(Mutex::new(escrita)),
            leituras: Arc::new(Mutex::new(Vec::new())),
        })
    }

    pub fn caminho(&self) -> &Path {
        &self.caminho
    }

    /// Executa `f` numa transação `BEGIN IMMEDIATE`. Commit se `f` retornar Ok.
    pub fn escrever_sync<T>(
        &self,
        f: impl FnOnce(&Transaction<'_>) -> Result<T, Erro>,
    ) -> Result<T, Erro> {
        let mut conn = self.escrita.lock().map_err(|_| Erro::interno("trava de escrita envenenada"))?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let valor = f(&tx)?;
        tx.commit()?;
        Ok(valor)
    }

    /// Acesso direto à conexão de escrita, fora de transação (migrações, VACUUM INTO).
    pub fn com_conexao_escrita<T>(
        &self,
        f: impl FnOnce(&mut Connection) -> Result<T, Erro>,
    ) -> Result<T, Erro> {
        let mut conn = self.escrita.lock().map_err(|_| Erro::interno("trava de escrita envenenada"))?;
        f(&mut conn)
    }

    pub fn ler_sync<T>(&self, f: impl FnOnce(&Connection) -> Result<T, Erro>) -> Result<T, Erro> {
        let conn = {
            let mut pool = self.leituras.lock().map_err(|_| Erro::interno("pool de leitura envenenado"))?;
            pool.pop()
        };
        let conn = match conn {
            Some(c) => c,
            None => abrir_conexao(&self.caminho, true)?,
        };
        let resultado = f(&conn);
        if let Ok(mut pool) = self.leituras.lock()
            && pool.len() < MAX_LEITURAS_OCIOSAS
        {
            pool.push(conn);
        }
        resultado
    }

    pub async fn escrever<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Transaction<'_>) -> Result<T, Erro> + Send + 'static,
    ) -> Result<T, Erro> {
        let banco = self.clone();
        tokio::task::spawn_blocking(move || banco.escrever_sync(f))
            .await
            .map_err(|e| Erro::interno(format!("tarefa de escrita falhou: {e}")))?
    }

    pub async fn ler<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Connection) -> Result<T, Erro> + Send + 'static,
    ) -> Result<T, Erro> {
        let banco = self.clone();
        tokio::task::spawn_blocking(move || banco.ler_sync(f))
            .await
            .map_err(|e| Erro::interno(format!("tarefa de leitura falhou: {e}")))?
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn pragmas_aplicados() {
        let dir = tempfile::tempdir().unwrap();
        let banco = Banco::abrir(&dir.path().join("t.db")).unwrap();
        banco
            .com_conexao_escrita(|c| {
                let modo: String = c.query_row("PRAGMA journal_mode", [], |r| r.get(0))?;
                let fk: i64 = c.query_row("PRAGMA foreign_keys", [], |r| r.get(0))?;
                let sync: i64 = c.query_row("PRAGMA synchronous", [], |r| r.get(0))?;
                assert_eq!(modo, "wal");
                assert_eq!(fk, 1);
                assert_eq!(sync, 2, "FULL = 2");
                Ok(())
            })
            .unwrap();
    }

    #[test]
    fn leitura_nao_escreve_e_escrita_faz_rollback_no_erro() {
        let dir = tempfile::tempdir().unwrap();
        let banco = Banco::abrir(&dir.path().join("t.db")).unwrap();
        banco
            .escrever_sync(|tx| {
                tx.execute_batch("CREATE TABLE t (v INTEGER) STRICT")?;
                Ok(())
            })
            .unwrap();

        let erro = banco.ler_sync(|c| {
            c.execute("INSERT INTO t VALUES (1)", [])?;
            Ok(())
        });
        assert!(erro.is_err(), "conexão de leitura deve ser query_only");

        let erro = banco.escrever_sync(|tx| {
            tx.execute("INSERT INTO t VALUES (1)", [])?;
            Err::<(), _>(Erro::Invalido("forçado".into()))
        });
        assert!(erro.is_err());
        let n: i64 = banco.ler_sync(|c| Ok(c.query_row("SELECT count(*) FROM t", [], |r| r.get(0))?)).unwrap();
        assert_eq!(n, 0, "a transação com erro não pode ter gravado");
    }
}
