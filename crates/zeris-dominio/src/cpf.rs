//! CPF: normalizado em 11 dígitos e validado pelo dígito verificador (ADR 0004).
//!
//! O CPF **não é chave** de pessoa: é opcional e único quando presente. Nos testes e no gerador
//! sintético, CPFs são montados em tempo de execução a partir de 9 dígitos-base
//! ([`Cpf::de_base`]); nenhum CPF formatado é escrito no código (o hook de pre-commit barra).

use std::fmt;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ErroCpf {
    #[error("o CPF precisa ter 11 dígitos")]
    Tamanho,
    #[error("CPF inválido: o dígito verificador não confere")]
    DigitoVerificador,
    #[error("CPF inválido: todos os dígitos iguais")]
    Repetido,
}

/// CPF válido, guardado como 11 dígitos sem pontuação.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Cpf(String);

fn digito_verificador(digitos: &[u8]) -> u8 {
    let peso_inicial = digitos.len() as u32 + 1;
    let soma: u32 = digitos.iter().enumerate().map(|(i, d)| u32::from(*d) * (peso_inicial - i as u32)).sum();
    let resto = (soma * 10) % 11;
    if resto == 10 { 0 } else { resto as u8 }
}

impl Cpf {
    /// Aceita com ou sem pontuação (pontos, traço, espaços); recusa qualquer outro caractere.
    pub fn ler(texto: &str) -> Result<Cpf, ErroCpf> {
        let mut digitos = Vec::with_capacity(11);
        for c in texto.chars() {
            match c {
                '0'..='9' => digitos.push(c as u8 - b'0'),
                '.' | '-' | ' ' | '/' => {}
                _ => return Err(ErroCpf::Tamanho),
            }
        }
        if digitos.len() != 11 {
            return Err(ErroCpf::Tamanho);
        }
        if digitos.iter().all(|d| *d == digitos[0]) {
            return Err(ErroCpf::Repetido);
        }
        if digito_verificador(&digitos[..9]) != digitos[9]
            || digito_verificador(&digitos[..10]) != digitos[10]
        {
            return Err(ErroCpf::DigitoVerificador);
        }
        Ok(Cpf(digitos.iter().map(|d| char::from(b'0' + d)).collect()))
    }

    /// Monta um CPF válido a partir de 9 dígitos-base (cada um de 0 a 9), calculando os
    /// verificadores. `None` se a base tiver dígito fora da faixa ou todos iguais.
    pub fn de_base(base: [u8; 9]) -> Option<Cpf> {
        if base.iter().any(|d| *d > 9) || base.iter().all(|d| *d == base[0]) {
            return None;
        }
        let mut digitos = base.to_vec();
        digitos.push(digito_verificador(&digitos));
        digitos.push(digito_verificador(&digitos));
        Some(Cpf(digitos.iter().map(|d| char::from(b'0' + d)).collect()))
    }

    /// Os 11 dígitos, sem pontuação (como fica no banco).
    pub fn digitos(&self) -> &str {
        &self.0
    }

    /// Só os dois últimos dígitos à mostra: `•••.•••.•••-NN`.
    pub fn mascarado(&self) -> String {
        mascarar(&self.0)
    }
}

/// Máscara de um CPF já normalizado (11 dígitos). Para outros textos, devolve só bolinhas.
pub fn mascarar(digitos: &str) -> String {
    let fim = digitos.get(9..11).filter(|_| digitos.len() == 11).unwrap_or("••");
    format!("•••.•••.•••-{fim}")
}

impl fmt::Display for Cpf {
    /// Formato de exibição com pontuação.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let d = &self.0;
        write!(f, "{}.{}.{}-{}", &d[0..3], &d[3..6], &d[6..9], &d[9..11])
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    const BASE: [u8; 9] = [5, 2, 9, 9, 8, 2, 2, 4, 7];

    #[test]
    fn monta_e_valida_ida_e_volta() {
        let cpf = Cpf::de_base(BASE).unwrap();
        assert_eq!(cpf.digitos().len(), 11);
        assert_eq!(Cpf::ler(cpf.digitos()).unwrap(), cpf);
        // Com pontuação também.
        assert_eq!(Cpf::ler(&cpf.to_string()).unwrap(), cpf);
        assert!(cpf.mascarado().starts_with("•••.•••.•••-"));
        assert!(cpf.mascarado().ends_with(&cpf.digitos()[9..]));
    }

    #[test]
    fn recusa_digito_verificador_errado() {
        let cpf = Cpf::de_base(BASE).unwrap();
        for posicao in [9usize, 10] {
            let mut d: Vec<u8> = cpf.digitos().bytes().map(|b| b - b'0').collect();
            d[posicao] = (d[posicao] + 1) % 10;
            let texto: String = d.iter().map(|x| char::from(b'0' + x)).collect();
            assert_eq!(Cpf::ler(&texto), Err(ErroCpf::DigitoVerificador));
        }
    }

    #[test]
    fn recusa_tamanho_letras_e_repetidos() {
        assert_eq!(Cpf::ler("123"), Err(ErroCpf::Tamanho));
        assert_eq!(Cpf::ler(""), Err(ErroCpf::Tamanho));
        let cpf = Cpf::de_base(BASE).unwrap();
        assert_eq!(Cpf::ler(&format!("{}x", cpf.digitos())), Err(ErroCpf::Tamanho));
        assert_eq!(Cpf::ler(&"1".repeat(11)), Err(ErroCpf::Repetido));
        assert!(Cpf::de_base([3; 9]).is_none());
        assert!(Cpf::de_base([10, 0, 0, 0, 0, 0, 0, 0, 1]).is_none());
    }

    #[test]
    fn toda_base_gera_cpf_valido() {
        let mut base = [0u8; 9];
        for semente in 1..500u32 {
            let mut x = semente.wrapping_mul(2_654_435_761);
            for d in &mut base {
                *d = (x % 10) as u8;
                x /= 10;
                x = x.wrapping_mul(31).wrapping_add(7);
            }
            if let Some(cpf) = Cpf::de_base(base) {
                assert!(Cpf::ler(cpf.digitos()).is_ok());
            }
        }
    }

    #[test]
    fn mascara_de_texto_qualquer() {
        assert_eq!(mascarar("abc"), "•••.•••.•••-••");
    }
}
