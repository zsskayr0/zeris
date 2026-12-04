//! Dinheiro em centavos inteiros. Nunca usar ponto flutuante para valores.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// Valor monetário em centavos de real.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Centavos(pub i64);

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ErroDinheiro {
    #[error("valor monetário inválido: {0:?}")]
    Invalido(String),
    #[error("estouro aritmético em valor monetário")]
    Estouro,
}

impl Centavos {
    pub const ZERO: Centavos = Centavos(0);

    pub fn somar(self, outro: Centavos) -> Result<Centavos, ErroDinheiro> {
        self.0.checked_add(outro.0).map(Centavos).ok_or(ErroDinheiro::Estouro)
    }

    pub fn subtrair(self, outro: Centavos) -> Result<Centavos, ErroDinheiro> {
        self.0.checked_sub(outro.0).map(Centavos).ok_or(ErroDinheiro::Estouro)
    }

    /// Multiplica por uma quantidade inteira (ex.: valor por dia × dias).
    pub fn vezes(self, quantidade: i64) -> Result<Centavos, ErroDinheiro> {
        self.0.checked_mul(quantidade).map(Centavos).ok_or(ErroDinheiro::Estouro)
    }
}

/// Formato brasileiro: `R$ 1.234,56`, `-R$ 0,50`.
impl fmt::Display for Centavos {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let negativo = self.0 < 0;
        let abs = self.0.unsigned_abs();
        let reais = (abs / 100).to_string();
        let mut agrupado = String::with_capacity(reais.len() + reais.len() / 3);
        for (i, c) in reais.chars().enumerate() {
            if i > 0 && (reais.len() - i).is_multiple_of(3) {
                agrupado.push('.');
            }
            agrupado.push(c);
        }
        write!(f, "{}R$ {},{:02}", if negativo { "-" } else { "" }, agrupado, abs % 100)
    }
}

/// Aceita `1234,56`, `1.234,56`, `R$ 1.234,5`, `-10`, `10.20` (ponto decimal só
/// quando não há vírgula e há no máximo 2 casas depois dele).
impl FromStr for Centavos {
    type Err = ErroDinheiro;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let invalido = || ErroDinheiro::Invalido(s.to_string());
        let mut t = s.trim();
        let negativo = t.starts_with('-');
        if negativo {
            t = t[1..].trim_start();
        }
        t = t.strip_prefix("R$").unwrap_or(t).trim();
        if t.is_empty() {
            return Err(invalido());
        }

        let (inteiro, fracao) = if let Some((i, f)) = t.split_once(',') {
            (i.replace('.', ""), f.to_string())
        } else if let Some((i, f)) = t.rsplit_once('.') {
            if f.len() <= 2 && !i.contains('.') {
                (i.to_string(), f.to_string())
            } else {
                (t.replace('.', ""), String::new())
            }
        } else {
            (t.to_string(), String::new())
        };

        if inteiro.is_empty() || !inteiro.bytes().all(|b| b.is_ascii_digit()) {
            return Err(invalido());
        }
        if fracao.len() > 2 || !fracao.bytes().all(|b| b.is_ascii_digit()) {
            return Err(invalido());
        }
        let reais: i64 = inteiro.parse().map_err(|_| invalido())?;
        let cent: i64 = match fracao.len() {
            0 => 0,
            1 => fracao.parse::<i64>().map_err(|_| invalido())? * 10,
            _ => fracao.parse().map_err(|_| invalido())?,
        };
        let total = reais
            .checked_mul(100)
            .and_then(|v| v.checked_add(cent))
            .ok_or(ErroDinheiro::Estouro)?;
        Ok(Centavos(if negativo { -total } else { total }))
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn formata_no_padrao_brasileiro() {
        assert_eq!(Centavos(0).to_string(), "R$ 0,00");
        assert_eq!(Centavos(5).to_string(), "R$ 0,05");
        assert_eq!(Centavos(980).to_string(), "R$ 9,80");
        assert_eq!(Centavos(123_456).to_string(), "R$ 1.234,56");
        assert_eq!(Centavos(100_000_000).to_string(), "R$ 1.000.000,00");
        assert_eq!(Centavos(-50).to_string(), "-R$ 0,50");
    }

    #[test]
    fn le_formatos_comuns() {
        let casos = [
            ("1234,56", 123_456),
            ("1.234,56", 123_456),
            ("R$ 1.234,5", 123_450),
            ("10.20", 1_020),
            ("10", 1_000),
            ("-R$ 3,00", -300),
            ("1.234", 123_400),
        ];
        for (texto, esperado) in casos {
            assert_eq!(texto.parse::<Centavos>(), Ok(Centavos(esperado)), "{texto}");
        }
    }

    #[test]
    fn recusa_entradas_invalidas() {
        for texto in ["", "R$", "abc", "1,234", "1,2,3", "12a,00"] {
            assert!(texto.parse::<Centavos>().is_err(), "{texto}");
        }
    }

    #[test]
    fn aritmetica_verifica_estouro() {
        assert_eq!(Centavos(980).vezes(22), Ok(Centavos(21_560)));
        assert_eq!(Centavos(i64::MAX).somar(Centavos(1)), Err(ErroDinheiro::Estouro));
    }
}
