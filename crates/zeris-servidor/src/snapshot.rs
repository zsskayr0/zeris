//! Snapshot consistente do banco com `VACUUM INTO`, verificado com `integrity_check`.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};

use crate::erro::Erro;
use crate::relogio;

pub fn integridade(conn: &Connection) -> Result<(), Erro> {
    let mut stmt = conn.prepare("PRAGMA integrity_check")?;
    let linhas: Vec<String> = stmt.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
    if linhas == ["ok"] {
        Ok(())
    } else {
        Err(Erro::interno(format!("integrity_check falhou: {}", linhas.join("; "))))
    }
}

/// Grava `zeris-<rotulo>-<timestamp>.db` em `dir` e confere a integridade do arquivo gerado.
/// Se a verificação falhar, o arquivo é apagado e o erro devolvido.
pub fn criar(conn: &Connection, dir: &Path, rotulo: &str) -> Result<PathBuf, Erro> {
    std::fs::create_dir_all(dir)?;
    let destino = dir.join(format!("zeris-{rotulo}-{}.db", relogio::carimbo_arquivo()));
    let destino_txt = destino
        .to_str()
        .ok_or_else(|| Erro::interno("caminho de snapshot não é UTF-8"))?;
    conn.execute("VACUUM INTO ?1", [destino_txt])?;

    let verificacao = Connection::open_with_flags(&destino, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(Erro::from)
        .and_then(|c| integridade(&c));
    if let Err(e) = verificacao {
        let _ = std::fs::remove_file(&destino);
        return Err(e);
    }
    Ok(destino)
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::db::abrir_conexao;

    #[test]
    fn snapshot_tem_os_dados_e_passa_na_integridade() {
        let dir = tempfile::tempdir().unwrap();
        let conn = abrir_conexao(&dir.path().join("z.db"), false).unwrap();
        conn.execute_batch("CREATE TABLE t (v TEXT) STRICT; INSERT INTO t VALUES ('a'), ('b');")
            .unwrap();
        let caminho = criar(&conn, &dir.path().join("snap"), "teste").unwrap();
        let copia = Connection::open(&caminho).unwrap();
        let n: i64 = copia.query_row("SELECT count(*) FROM t", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 2);
        integridade(&copia).unwrap();
    }
}
