//! Vigência: intervalo meio-aberto `[inicio, fim)` com `fim` nulo = vigente (ADR 0005).

use time::Date;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ErroVigencia {
    #[error("o fim da vigência ({fim}) precisa ser depois do início ({inicio})")]
    FimAntesDoInicio { inicio: Date, fim: Date },
    #[error("vigências sobrepostas: {a:?} e {b:?}")]
    Sobreposicao { a: Vigencia, b: Vigencia },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Vigencia {
    pub inicio: Date,
    /// Exclusivo. `None` = ainda vigente.
    pub fim: Option<Date>,
}

impl Vigencia {
    pub fn nova(inicio: Date, fim: Option<Date>) -> Result<Self, ErroVigencia> {
        if let Some(f) = fim
            && f <= inicio
        {
            return Err(ErroVigencia::FimAntesDoInicio { inicio, fim: f });
        }
        Ok(Self { inicio, fim })
    }

    pub fn aberta(inicio: Date) -> Self {
        Self { inicio, fim: None }
    }

    pub fn contem(&self, d: Date) -> bool {
        d >= self.inicio && self.fim.is_none_or(|f| d < f)
    }

    pub fn sobrepoe(&self, outra: &Vigencia) -> bool {
        let a_comeca_antes_do_fim_de_b = outra.fim.is_none_or(|f| self.inicio < f);
        let b_comeca_antes_do_fim_de_a = self.fim.is_none_or(|f| outra.inicio < f);
        a_comeca_antes_do_fim_de_b && b_comeca_antes_do_fim_de_a
    }

    /// "Mudança": encerra esta vigência em `data` (exclusivo) e devolve a nova, aberta a partir dela.
    pub fn mudar_em(&self, data: Date) -> Result<(Vigencia, Vigencia), ErroVigencia> {
        let encerrada = Vigencia::nova(self.inicio, Some(data))?;
        let nova = Vigencia::nova(data, self.fim)?;
        Ok((encerrada, nova))
    }
}

/// Verifica que nenhuma vigência da lista se sobrepõe a outra.
pub fn validar_sem_sobreposicao(vigencias: &[Vigencia]) -> Result<(), ErroVigencia> {
    let mut ordenadas: Vec<Vigencia> = vigencias.to_vec();
    ordenadas.sort_by_key(|v| v.inicio);
    for par in ordenadas.windows(2) {
        if par[0].sobrepoe(&par[1]) {
            return Err(ErroVigencia::Sobreposicao { a: par[0], b: par[1] });
        }
    }
    Ok(())
}

/// Devolve o item vigente em `data`, se houver.
pub fn vigente_em<T>(itens: &[(Vigencia, T)], data: Date) -> Option<&T> {
    itens.iter().find(|(v, _)| v.contem(data)).map(|(_, t)| t)
}

#[cfg(test)]
mod testes {
    use super::*;
    use time::macros::date;

    #[test]
    fn intervalo_meio_aberto() {
        let v = Vigencia::nova(date!(2026 - 01 - 01), Some(date!(2026 - 02 - 01))).unwrap();
        assert!(v.contem(date!(2026 - 01 - 01)));
        assert!(v.contem(date!(2026 - 01 - 31)));
        assert!(!v.contem(date!(2026 - 02 - 01)));
        assert!(!v.contem(date!(2025 - 12 - 31)));
        assert!(Vigencia::aberta(date!(2026 - 01 - 01)).contem(date!(2099 - 01 - 01)));
    }

    #[test]
    fn recusa_fim_antes_ou_igual_ao_inicio() {
        let d = date!(2026 - 01 - 01);
        assert!(Vigencia::nova(d, Some(d)).is_err());
        assert!(Vigencia::nova(d, Some(date!(2025 - 12 - 31))).is_err());
    }

    #[test]
    fn intervalos_encostados_nao_se_sobrepoem() {
        let a = Vigencia::nova(date!(2026 - 01 - 01), Some(date!(2026 - 02 - 01))).unwrap();
        let b = Vigencia::aberta(date!(2026 - 02 - 01));
        assert!(!a.sobrepoe(&b));
        assert!(validar_sem_sobreposicao(&[b, a]).is_ok());
    }

    #[test]
    fn detecta_sobreposicao_com_vigencia_aberta() {
        let a = Vigencia::aberta(date!(2026 - 01 - 01));
        let b = Vigencia::aberta(date!(2026 - 06 - 01));
        assert!(a.sobrepoe(&b));
        assert!(validar_sem_sobreposicao(&[a, b]).is_err());
    }

    #[test]
    fn mudanca_fecha_e_abre() {
        let atual = Vigencia::aberta(date!(2025 - 01 - 01));
        let (encerrada, nova) = atual.mudar_em(date!(2026 - 01 - 01)).unwrap();
        assert_eq!(encerrada.fim, Some(date!(2026 - 01 - 01)));
        assert_eq!(nova, Vigencia::aberta(date!(2026 - 01 - 01)));
        assert!(validar_sem_sobreposicao(&[encerrada, nova]).is_ok());
        assert!(atual.mudar_em(date!(2025 - 01 - 01)).is_err());
    }

    #[test]
    fn busca_o_valor_vigente() {
        // Valores fictícios de parâmetro, só para o teste.
        let historico = [
            (Vigencia::nova(date!(2025 - 01 - 01), Some(date!(2026 - 01 - 01))).unwrap(), 100),
            (Vigencia::aberta(date!(2026 - 01 - 01)), 200),
        ];
        assert_eq!(vigente_em(&historico, date!(2025 - 07 - 15)), Some(&100));
        assert_eq!(vigente_em(&historico, date!(2026 - 01 - 01)), Some(&200));
        assert_eq!(vigente_em(&historico, date!(2024 - 12 - 31)), None);
    }
}
