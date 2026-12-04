//! Auditoria append-only, gravada na mesma transação da escrita (ADR 0005).

use rusqlite::Transaction;
use serde_json::Value;

use crate::erro::Erro;
use crate::relogio;

#[derive(Debug, Default)]
pub struct Registro<'a> {
    pub acao: &'a str,
    pub entidade: &'a str,
    pub entidade_id: &'a str,
    pub usuario_id: Option<&'a str>,
    /// Nunca inclua hash de senha, token ou conteúdo de documento.
    pub antes: Option<Value>,
    pub depois: Option<Value>,
    pub motivo: Option<&'a str>,
    /// `ui`, `cli`, `sistema` ou `importacao:<lote>`.
    pub origem: &'a str,
    pub lote_id: Option<&'a str>,
    pub request_id: Option<&'a str>,
}

/// Grava o registro e devolve o `seq` (cursor de mudanças).
pub fn registrar(tx: &Transaction<'_>, r: Registro<'_>) -> Result<i64, Erro> {
    tx.execute(
        "INSERT INTO auditoria
            (ocorrido_em, usuario_id, acao, entidade, entidade_id, antes, depois, motivo, origem, lote_id, request_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        rusqlite::params![
            relogio::agora(),
            r.usuario_id,
            r.acao,
            r.entidade,
            r.entidade_id,
            r.antes.map(|v| v.to_string()),
            r.depois.map(|v| v.to_string()),
            r.motivo,
            r.origem,
            r.lote_id,
            r.request_id,
        ],
    )?;
    Ok(tx.last_insert_rowid())
}
