//! Relógio e identificadores. Único lugar do servidor que lê a hora.

use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use time::macros::format_description;

/// Agora, em UTC RFC 3339 (precisão de milissegundos).
pub fn agora() -> String {
    formatar(OffsetDateTime::now_utc())
}

pub fn formatar(t: OffsetDateTime) -> String {
    let t = t.replace_nanosecond(t.millisecond() as u32 * 1_000_000).unwrap_or(t);
    t.format(&Rfc3339).expect("RFC 3339 sempre formata")
}

pub fn ler(s: &str) -> Option<OffsetDateTime> {
    OffsetDateTime::parse(s, &Rfc3339).ok()
}

/// Carimbo para nomes de arquivo: `20261204T153012123Z`.
pub fn carimbo_arquivo() -> String {
    OffsetDateTime::now_utc()
        .format(format_description!(
            "[year][month][day]T[hour][minute][second][subsecond digits:3]Z"
        ))
        .expect("formato fixo")
}

/// Novo identificador UUIDv7 (ordenável pelo tempo).
pub fn novo_id() -> String {
    uuid::Uuid::now_v7().to_string()
}
