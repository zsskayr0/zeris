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

thread_local! {
    /// Lote em curso nesta thread de escrita (alteração em lote ou desfazer).
    static LOTE: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// Enquanto existir, todo registro gravado nesta thread leva o `lote_id`. As escritas rodam
/// numa thread só, dentro da transação, então o lote não vaza para outra escrita.
pub struct EmLote(());

impl EmLote {
    pub fn iniciar(lote_id: &str) -> Self {
        LOTE.with(|l| *l.borrow_mut() = Some(lote_id.to_string()));
        EmLote(())
    }
}

impl Drop for EmLote {
    fn drop(&mut self) {
        LOTE.with(|l| *l.borrow_mut() = None);
    }
}

thread_local! {
    /// Origem forçada nesta thread de escrita (ex.: `cli` nos comandos do binário).
    static ORIGEM: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
}

/// Enquanto existir, todo registro gravado nesta thread leva esta origem, mesmo quando a função
/// de domínio escreve `ui` (comandos do binário reaproveitam as mesmas regras).
pub struct ComOrigem(());

impl ComOrigem {
    pub fn iniciar(origem: &'static str) -> Self {
        ORIGEM.with(|o| o.set(Some(origem)));
        ComOrigem(())
    }
}

impl Drop for ComOrigem {
    fn drop(&mut self) {
        ORIGEM.with(|o| o.set(None));
    }
}

/// Grava o registro e devolve o `seq` (cursor de mudanças).
pub fn registrar(tx: &Transaction<'_>, r: Registro<'_>) -> Result<i64, Erro> {
    let lote = LOTE.with(|l| l.borrow().clone());
    let origem = ORIGEM.with(|o| o.get()).unwrap_or(r.origem);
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
            origem,
            r.lote_id.map(str::to_string).or(lote),
            r.request_id,
        ],
    )?;
    Ok(tx.last_insert_rowid())
}
