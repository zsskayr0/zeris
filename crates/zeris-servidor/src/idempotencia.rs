//! Chave de idempotência nas criações (`Idempotency-Key`). Repetir a mesma chave com o mesmo
//! corpo devolve a mesma resposta, sem criar de novo (ex.: o celular reenviou depois de cair a
//! rede). A mesma chave com outro corpo ou outra rota é recusada.

use std::time::Duration;

use rusqlite::{OptionalExtension, Transaction};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use time::OffsetDateTime;

use crate::erro::Erro;
use crate::relogio;

/// Por quanto tempo a resposta fica guardada.
pub const VALIDADE: Duration = Duration::from_secs(24 * 3600);
pub const CABECALHO: &str = "idempotency-key";

fn conferir_chave(chave: &str) -> Result<(), Erro> {
    let ok = (8..=128).contains(&chave.len()) && chave.bytes().all(|b| b.is_ascii_graphic());
    if ok {
        Ok(())
    } else {
        Err(Erro::Invalido("a chave de idempotência precisa ter de 8 a 128 caracteres visíveis".into()))
    }
}

/// Executa `criar` uma única vez por `(usuario, chave)`. Na repetição, devolve a resposta
/// guardada. Tudo na transação de quem chama: se `criar` falhar, nada fica guardado.
pub fn uma_vez(
    tx: &Transaction<'_>,
    usuario_id: &str,
    chave: &str,
    rota: &str,
    corpo: &Value,
    criar: impl FnOnce(&Transaction<'_>) -> Result<Value, Erro>,
) -> Result<Value, Erro> {
    conferir_chave(chave)?;
    let impressao = hex::encode(Sha256::digest(corpo.to_string().as_bytes()));
    let agora = relogio::agora();
    tx.execute(
        "DELETE FROM idempotencia WHERE usuario_id = ?1 AND chave = ?2 AND expira_em <= ?3",
        rusqlite::params![usuario_id, chave, agora],
    )?;
    let guardada: Option<(String, String)> = tx
        .query_row(
            "SELECT rota, resposta FROM idempotencia WHERE usuario_id = ?1 AND chave = ?2",
            [usuario_id, chave],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    if let Some((rota_guardada, resposta)) = guardada {
        let resposta: Value = serde_json::from_str(&resposta)
            .map_err(|e| Erro::interno(format!("idempotência ilegível: {e}")))?;
        if rota_guardada != rota || resposta["impressao"] != impressao {
            return Err(Erro::ConflitoCodigo {
                codigo: "chave_reutilizada",
                mensagem: "esta chave de idempotência já foi usada em outro pedido".into(),
            });
        }
        return Ok(resposta["corpo"].clone());
    }
    let corpo_resposta = criar(tx)?;
    let expira_em = relogio::formatar(OffsetDateTime::now_utc() + VALIDADE);
    tx.execute(
        "INSERT INTO idempotencia (usuario_id, chave, rota, status, resposta, criada_em, expira_em)
         VALUES (?1, ?2, ?3, 201, ?4, ?5, ?6)",
        rusqlite::params![
            usuario_id,
            chave,
            rota,
            json!({ "impressao": impressao, "corpo": corpo_resposta }).to_string(),
            agora,
            expira_em
        ],
    )?;
    Ok(corpo_resposta)
}
