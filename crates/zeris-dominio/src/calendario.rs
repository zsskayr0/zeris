//! Datas operacionais (`YYYY-MM-DD`) e competência (`YYYY-MM`).

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use time::{Date, Month, format_description::BorrowedFormatItem, macros::format_description};

const FORMATO_DATA: &[BorrowedFormatItem<'static>] = format_description!("[year]-[month]-[day]");

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ErroCalendario {
    #[error("data inválida (esperado AAAA-MM-DD): {0:?}")]
    Data(String),
    #[error("competência inválida (esperado AAAA-MM): {0:?}")]
    Competencia(String),
}

pub fn ler_data(s: &str) -> Result<Date, ErroCalendario> {
    Date::parse(s.trim(), FORMATO_DATA).map_err(|_| ErroCalendario::Data(s.to_string()))
}

pub fn formatar_data(d: Date) -> String {
    d.format(FORMATO_DATA).expect("formato de data fixo")
}

/// Mês de referência do fechamento.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Competencia {
    ano: i32,
    mes: Month,
}

impl Competencia {
    pub fn nova(ano: i32, mes: u8) -> Result<Self, ErroCalendario> {
        let mes = Month::try_from(mes)
            .map_err(|_| ErroCalendario::Competencia(format!("{ano:04}-{mes:02}")))?;
        if !(2000..=2999).contains(&ano) {
            return Err(ErroCalendario::Competencia(format!("{ano:04}-{:02}", mes as u8)));
        }
        Ok(Self { ano, mes })
    }

    pub fn da_data(d: Date) -> Self {
        Self { ano: d.year(), mes: d.month() }
    }

    pub fn ano(self) -> i32 {
        self.ano
    }

    pub fn mes(self) -> u8 {
        self.mes as u8
    }

    pub fn anterior(self) -> Self {
        match self.mes {
            Month::January => Self { ano: self.ano - 1, mes: Month::December },
            m => Self { ano: self.ano, mes: m.previous() },
        }
    }

    pub fn proxima(self) -> Self {
        match self.mes {
            Month::December => Self { ano: self.ano + 1, mes: Month::January },
            m => Self { ano: self.ano, mes: m.next() },
        }
    }

    pub fn primeiro_dia(self) -> Date {
        Date::from_calendar_date(self.ano, self.mes, 1).expect("dia 1 sempre existe")
    }

    /// Primeiro dia da competência seguinte: fim exclusivo do mês.
    pub fn fim_exclusivo(self) -> Date {
        self.proxima().primeiro_dia()
    }

    pub fn quantidade_dias(self) -> u8 {
        self.mes.length(self.ano)
    }

    /// Todos os dias do mês, em ordem.
    pub fn dias(self) -> impl Iterator<Item = Date> {
        let inicio = self.primeiro_dia();
        (0..self.quantidade_dias()).map(move |i| inicio + time::Duration::days(i64::from(i)))
    }

    pub fn contem(self, d: Date) -> bool {
        d.year() == self.ano && d.month() == self.mes
    }
}

impl fmt::Display for Competencia {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}", self.ano, self.mes as u8)
    }
}

impl FromStr for Competencia {
    type Err = ErroCalendario;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let erro = || ErroCalendario::Competencia(s.to_string());
        let t = s.trim();
        let (a, m) = t.split_once('-').ok_or_else(erro)?;
        if a.len() != 4 || m.len() != 2 {
            return Err(erro());
        }
        let ano: i32 = a.parse().map_err(|_| erro())?;
        let mes: u8 = m.parse().map_err(|_| erro())?;
        Self::nova(ano, mes).map_err(|_| erro())
    }
}

impl Serialize for Competencia {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Competencia {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use time::macros::date;

    #[test]
    fn datas_ida_e_volta() {
        let d = ler_data("2026-02-28").unwrap();
        assert_eq!(formatar_data(d), "2026-02-28");
        assert!(ler_data("2026-02-30").is_err());
        assert!(ler_data("28/02/2026").is_err());
    }

    #[test]
    fn competencia_navega_entre_anos() {
        let jan: Competencia = "2027-01".parse().unwrap();
        assert_eq!(jan.anterior().to_string(), "2026-12");
        assert_eq!(jan.anterior().proxima(), jan);
        assert_eq!(jan.fim_exclusivo(), date!(2027 - 02 - 01));
    }

    #[test]
    fn competencia_conhece_os_dias() {
        let fev24: Competencia = "2024-02".parse().unwrap();
        assert_eq!(fev24.quantidade_dias(), 29);
        assert_eq!(fev24.dias().count(), 29);
        assert_eq!(fev24.dias().last(), Some(date!(2024 - 02 - 29)));
        assert!(fev24.contem(date!(2024 - 02 - 10)));
        assert!(!fev24.contem(date!(2024 - 03 - 01)));
    }

    #[test]
    fn competencia_recusa_formatos_errados() {
        for s in ["2026-13", "2026-1", "26-01", "2026/01", "1999-12", ""] {
            assert!(s.parse::<Competencia>().is_err(), "{s}");
        }
    }
}
