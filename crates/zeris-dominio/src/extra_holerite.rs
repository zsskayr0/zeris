//! Valor do extra interno pago no holerite (D36), regra `extra_holerite_v1`:
//!
//! `valor = salário do cargo ÷ divisor × horas × (1 + adicional)`
//!
//! Todos os números vêm de parâmetros com vigência (`extra_holerite_divisor`,
//! `extra_holerite_horas`, `extra_holerite_adicional`) e do salário do cargo na data do extra;
//! nada é fixo aqui. Uma regra nova ganha outro nome (`_v2`) e convive com esta, porque o
//! lançamento guarda a regra usada.

use serde::{Deserialize, Serialize};

/// Nome desta versão da regra, gravado na memória de cálculo.
pub const REGRA: &str = "extra_holerite_v1";

/// Entradas da regra.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct EntradaExtraHolerite {
    /// Salário do cargo na data do extra, em centavos.
    pub salario_centavos: i64,
    /// Divisor de horas do mês (D36: 220).
    pub divisor: i64,
    /// Horas do extra (D36: 12).
    pub horas: i64,
    /// Adicional sobre a hora, em 1/10000 (D36: 6067 = 60,67%).
    pub adicional: i64,
}

/// Valor em centavos. [HIPÓTESE] Arredondado ao centavo, com a metade para cima, só no fim da
/// conta (sem arredondar a hora no meio). `None` com divisor ou horas não positivos, ou com
/// salário ou adicional negativos.
pub fn valor(e: EntradaExtraHolerite) -> Option<i64> {
    if e.divisor <= 0 || e.horas <= 0 || e.salario_centavos < 0 || e.adicional < 0 {
        return None;
    }
    let numerador = i128::from(e.salario_centavos) * i128::from(e.horas) * (10_000 + i128::from(e.adicional));
    let denominador = i128::from(e.divisor) * 10_000;
    i64::try_from((2 * numerador + denominador) / (2 * denominador)).ok()
}

#[cfg(test)]
mod testes {
    use super::*;

    fn e(salario_centavos: i64) -> EntradaExtraHolerite {
        EntradaExtraHolerite { salario_centavos, divisor: 220, horas: 12, adicional: 6067 }
    }

    #[test]
    fn hora_do_cargo_vezes_horas_com_o_adicional() {
        // R$ 2.200,00 ÷ 220 = R$ 10,00/h; × 12 = R$ 120,00; × 1,6067 = R$ 192,804 → R$ 192,80.
        assert_eq!(valor(e(220_000)), Some(19_280));
        // R$ 1.518,00 ÷ 220 × 12 × 1,6067 = R$ 133,0347... → R$ 133,03.
        assert_eq!(valor(e(151_800)), Some(13_303));
    }

    #[test]
    fn arredonda_so_no_fim_com_a_metade_para_cima() {
        // 1 × 1 × 1,5 / 1 = 1,5 centavo → 2.
        let x = EntradaExtraHolerite { salario_centavos: 1, divisor: 1, horas: 1, adicional: 5_000 };
        assert_eq!(valor(x), Some(2));
        // Sem adicional: a hora pura.
        let x = EntradaExtraHolerite { salario_centavos: 220_000, divisor: 220, horas: 12, adicional: 0 };
        assert_eq!(valor(x), Some(12_000));
    }

    #[test]
    fn entradas_invalidas_nao_dao_valor() {
        assert_eq!(valor(EntradaExtraHolerite { divisor: 0, ..e(220_000) }), None);
        assert_eq!(valor(EntradaExtraHolerite { horas: 0, ..e(220_000) }), None);
        assert_eq!(valor(e(-1)), None);
    }
}
