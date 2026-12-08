//! Relógio e identificadores. Único lugar do servidor que lê a hora.

use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use time::macros::format_description;

/// Agora, em UTC RFC 3339 (precisão de milissegundos).
pub fn agora() -> String {
    formatar(OffsetDateTime::now_utc())
}

/// Sempre com 3 casas de milissegundos e `Z`: o texto tem largura fixa, então a ordem
/// alfabética no SQLite é a ordem do tempo (`expira_em > ?` depende disso).
pub fn formatar(t: OffsetDateTime) -> String {
    t.to_offset(time::UtcOffset::UTC)
        .format(format_description!("[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:3]Z"))
        .expect("formato fixo")
}

pub fn ler(s: &str) -> Option<OffsetDateTime> {
    OffsetDateTime::parse(s, &Rfc3339).ok()
}

/// Fuso da instituição (America/Sao_Paulo). Fixo em UTC−3: o Brasil não tem horário de verão
/// desde 2019. Se voltar a ter, este é o único lugar a mudar.
pub const FUSO_LOCAL: time::UtcOffset = time::macros::offset!(-3);

/// Data lógica de hoje no fuso da instituição (datas operacionais não têm hora).
pub fn hoje() -> time::Date {
    OffsetDateTime::now_utc().to_offset(FUSO_LOCAL).date()
}

/// Hora local de agora no fuso da instituição, sem segundos (a escala trabalha em minutos).
pub fn agora_local() -> time::PrimitiveDateTime {
    let t = OffsetDateTime::now_utc().to_offset(FUSO_LOCAL);
    let hora = time::Time::from_hms(t.hour(), t.minute(), 0).expect("hora e minuto válidos");
    time::PrimitiveDateTime::new(t.date(), hora)
}

/// Data local (fuso da instituição) de um carimbo RFC 3339 gravado pelo servidor.
pub fn data_local(carimbo: &str) -> Option<time::Date> {
    ler(carimbo).map(|t| t.to_offset(FUSO_LOCAL).date())
}

/// `HH:MM` local de um carimbo UTC (para "protegido às HH:MM").
pub fn hora_local(carimbo: &str) -> Option<String> {
    let t = ler(carimbo)?.to_offset(FUSO_LOCAL);
    Some(format!("{:02}:{:02}", t.hour(), t.minute()))
}

/// Carimbo para nomes de arquivo: `20261204T153012123Z`.
pub fn carimbo_arquivo() -> String {
    OffsetDateTime::now_utc()
        .format(format_description!("[year][month][day]T[hour][minute][second][subsecond digits:3]Z"))
        .expect("formato fixo")
}

/// Novo identificador UUIDv7 (ordenável pelo tempo).
pub fn novo_id() -> String {
    uuid::Uuid::now_v7().to_string()
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn formato_tem_largura_fixa_e_ordena_como_o_tempo() {
        let base = ler("2026-12-04T14:50:00Z").unwrap();
        let redondo = formatar(base);
        let meio = formatar(base + time::Duration::milliseconds(500));
        assert_eq!(redondo, "2026-12-04T14:50:00.000Z");
        assert_eq!(meio, "2026-12-04T14:50:00.500Z");
        assert!(redondo < meio, "a comparação de texto precisa seguir o tempo");
        let fora_de_utc = ler("2026-12-04T11:50:00-03:00").unwrap();
        assert_eq!(formatar(fora_de_utc), "2026-12-04T14:50:00.000Z");
        assert_eq!(ler(&agora()).map(formatar).unwrap().len(), 24);
    }
}
