//! Motor de VA, VT e adiantamento (F3, fatia 2). Puro: escala, feriados, ocorrências e
//! lançamentos chegam de fora, já lidos.
//!
//! FATO, da planilha "Cálculo de Benefícios" (só fórmulas):
//! - VA: base = VA/dia × dias de M; diferença = VA/dia × (extras − faltas − atestados), com os
//!   eventos de M−1; resultado = base + diferença − depositado.
//! - VT: igual, sem marmita; "RD-N" = resultado ÷ VT/dia, arredondado (dias).
//!
//! O que muda no ZERIS (regras nomeadas, D7, D15, D16):
//! - `va_v2` / `vt_v2`: **todo atestado desconta** (D7), inclusive o de horas;
//! - a marmita desconta o valor dos lançamentos "desconto de marmita", não VA/dia por marmita;
//! - "depositado" é a soma dos lançamentos que já creditaram (em centavos, também no VT).

use serde::{Deserialize, Serialize};
use time::Date;

use crate::calendario::Competencia;
use crate::escala::{dia_util, trabalha_no_dia};
use crate::vigencia::Vigencia;

pub const REGRA_VA: &str = "va_v2";
pub const REGRA_VT: &str = "vt_v2";
pub const REGRA_ADIANTAMENTO: &str = "adiantamento_v1";

/// Como contar os dias da base.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub enum RegraBase {
    /// Expediente 5x2: segunda a sexta, menos os feriados (NETWORKDAYS da planilha).
    #[serde(rename = "dias_uteis_5x2")]
    DiasUteis5x2,
    /// 12x36 pelos dias **programados** da escala: a âncora vigente em cada dia, com paridade
    /// contínua (D37). Sem as ocorrências de M (elas entram pelo ajuste de M−1, D15) e sem
    /// trocas (o saldo de cada pessoa se ajusta pelos extras e faltas).
    #[serde(rename = "base_12x36_escala")]
    Base12x36Escala,
}

impl RegraBase {
    pub fn codigo(self) -> &'static str {
        match self {
            RegraBase::DiasUteis5x2 => "dias_uteis_5x2",
            RegraBase::Base12x36Escala => "base_12x36_escala",
        }
    }

    /// Rótulo legível, para o "Como chegou".
    pub fn rotulo(self) -> &'static str {
        match self {
            RegraBase::DiasUteis5x2 => "dias úteis (segunda a sexta, menos feriados)",
            RegraBase::Base12x36Escala => "plantões da escala 12x36 (pela âncora)",
        }
    }
}

/// Âncora de uma equipe 12x36 com a sua vigência.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ancora {
    pub vigencia: Vigencia,
    /// Um dia de plantão da equipe.
    pub data_ancora: Date,
}

fn vigente(ancoras: &[Ancora], d: Date) -> Option<&Ancora> {
    ancoras.iter().find(|a| a.vigencia.inicio <= d && a.vigencia.fim.is_none_or(|f| d < f))
}

/// Escala usada na base.
#[derive(Debug, Clone, Copy)]
pub enum Escala<'a> {
    Expediente { feriados: &'a [Date] },
    Plantao { ancoras: &'a [Ancora] },
}

/// Por que não há base.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SemBase {
    /// 12x36 sem âncora vigente no dia de referência.
    SemAncora,
}

/// Dias da base de `c`, com a referência no dia 1º (D30).
pub fn dias_base(escala: Escala<'_>, c: Competencia) -> Result<(RegraBase, Vec<Date>), SemBase> {
    let dias = c.dias();
    match escala {
        Escala::Expediente { feriados } => {
            Ok((RegraBase::DiasUteis5x2, dias.filter(|d| dia_util(*d, feriados)).collect()))
        }
        Escala::Plantao { ancoras } => {
            vigente(ancoras, c.primeiro_dia()).ok_or(SemBase::SemAncora)?;
            Ok((
                RegraBase::Base12x36Escala,
                dias.filter(|d| vigente(ancoras, *d).is_some_and(|a| trabalha_no_dia(*d, a.data_ancora)))
                    .collect(),
            ))
        }
    }
}

/// Dias de uma ocorrência `[inicio, fim]` que caem na base (só esses descontam).
pub fn dias_na_base(inicio: Date, fim: Date, base: &[Date]) -> Vec<Date> {
    base.iter().copied().filter(|d| inicio <= *d && *d <= fim).collect()
}

/// Entradas do VA (`va_v2`), em centavos e quantidades.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntradaVa {
    pub va_dia: i64,
    pub dias_base: i64,
    /// Extras de M−1.
    pub extras: i64,
    /// Dias de falta de M−1 na base.
    pub faltas: i64,
    /// Dias de atestado de M−1 na base (todo atestado, D7).
    pub atestados: i64,
    /// Soma dos descontos de marmita (positivo).
    pub marmitas_centavos: i64,
    /// Soma do que já foi creditado (depositado, vale antecipado, diferença de depósito).
    pub creditado_centavos: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Resultado {
    pub base_centavos: i64,
    pub diferenca_centavos: i64,
    pub creditado_centavos: i64,
    pub resultado_centavos: i64,
    /// Só no VT: resultado em dias (arredondado, metade para longe do zero, como ARRED).
    pub dias: Option<i64>,
}

pub fn va_v2(e: EntradaVa) -> Resultado {
    let base = e.va_dia * e.dias_base;
    let diferenca = e.va_dia * (e.extras - e.faltas - e.atestados) - e.marmitas_centavos;
    Resultado {
        base_centavos: base,
        diferenca_centavos: diferenca,
        creditado_centavos: e.creditado_centavos,
        resultado_centavos: base + diferenca - e.creditado_centavos,
        dias: None,
    }
}

/// Entradas do VT (`vt_v2`): sem marmita.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntradaVt {
    pub vt_dia: i64,
    pub dias_base: i64,
    pub extras: i64,
    pub faltas: i64,
    pub atestados: i64,
    pub creditado_centavos: i64,
}

/// Divisão arredondada com a metade para longe do zero (ARRED da planilha).
fn dividir_arredondando(a: i64, b: i64) -> i64 {
    let (q, r) = (a / b, a % b);
    if 2 * r.abs() >= b.abs() { q + a.signum() * b.signum() } else { q }
}

pub fn vt_v2(e: EntradaVt) -> Option<Resultado> {
    if e.vt_dia <= 0 {
        return None;
    }
    let base = e.vt_dia * e.dias_base;
    let diferenca = e.vt_dia * (e.extras - e.faltas - e.atestados);
    let resultado = base + diferenca - e.creditado_centavos;
    Some(Resultado {
        base_centavos: base,
        diferenca_centavos: diferenca,
        creditado_centavos: e.creditado_centavos,
        resultado_centavos: resultado,
        dias: Some(dividir_arredondando(resultado, e.vt_dia)),
    })
}

/// `adiantamento_v1`: salário do vínculo × percentual (base 1/10000), arredondado ao centavo
/// com a metade para cima. `None` com entradas negativas.
pub fn adiantamento_v1(salario_centavos: i64, percentual: i64) -> Option<i64> {
    if salario_centavos < 0 || percentual < 0 {
        return None;
    }
    let n = i128::from(salario_centavos) * i128::from(percentual);
    i64::try_from((n + 5_000) / 10_000).ok()
}

#[cfg(test)]
mod testes {
    //! Testes de ouro: casos fictícios que reproduzem a conta da planilha (VA/dia R$ 20,00 e
    //! VT/dia R$ 10,20, os valores fixos nas fórmulas dela).
    use time::macros::date;

    use super::*;
    use crate::escala::ParidadeDia;

    fn comp(a: i32, m: u8) -> Competencia {
        Competencia::nova(a, m).unwrap()
    }

    #[test]
    fn mes_5x2_com_feriado() {
        // Dezembro de 2026: 23 dias de segunda a sexta; o Natal (sexta, 25) é feriado → 22.
        let feriados = [date!(2026 - 12 - 25)];
        let (regra, dias) = dias_base(Escala::Expediente { feriados: &feriados }, comp(2026, 12)).unwrap();
        assert_eq!((regra, dias.len()), (RegraBase::DiasUteis5x2, 22));
        let r = va_v2(EntradaVa {
            va_dia: 2000,
            dias_base: 22,
            extras: 0,
            faltas: 0,
            atestados: 0,
            marmitas_centavos: 0,
            creditado_centavos: 0,
        });
        assert_eq!((r.base_centavos, r.resultado_centavos), (44_000, 44_000));
    }

    /// Só para o teste de ouro: a contagem da planilha, pela paridade do calendário com um
    /// rótulo fixo ("Par"/"Ímpar"), que o ZERIS não usa (D37).
    fn dias_paridade_calendario(c: Competencia, rotulo: ParidadeDia) -> usize {
        c.dias().filter(|d| ParidadeDia::do_dia(*d) == rotulo).count()
    }

    #[test]
    fn mes_12x36_de_31_dias_pela_escala_e_a_diferenca_da_planilha() {
        // Equipe com plantão em 30/11/2026, rotulada "Par" na planilha.
        let ancoras = [Ancora {
            vigencia: Vigencia::aberta(date!(2026 - 11 - 30)),
            data_ancora: date!(2026 - 11 - 30),
        }];
        let plantao = Escala::Plantao { ancoras: &ancoras };
        // Dezembro (31 dias): a escala trabalha 2, 4, ..., 30 → 15 dias; a planilha ("Par"), 15.
        let dez = comp(2026, 12);
        let esc = dias_base(plantao, dez).unwrap();
        assert_eq!(
            (esc.0, esc.1.len(), dias_paridade_calendario(dez, ParidadeDia::Par)),
            (RegraBase::Base12x36Escala, 15, 15)
        );
        // Janeiro (31 dias), depois da virada de 31 dias: a paridade contínua leva a equipe aos
        // dias ímpares (1, 3, ..., 31 → 16 dias); a planilha continua "Par" (15 dias).
        let jan = comp(2027, 1);
        let esc = dias_base(plantao, jan).unwrap();
        assert_eq!((esc.1.len(), dias_paridade_calendario(jan, ParidadeDia::Par)), (16, 15));
        assert_eq!(esc.1[0], date!(2027 - 01 - 01));
        // VT: 10,20 × 16 = 163,20 → 16 dias (a planilha daria 153,00).
        let r = vt_v2(EntradaVt {
            vt_dia: 1020,
            dias_base: 16,
            extras: 0,
            faltas: 0,
            atestados: 0,
            creditado_centavos: 0,
        })
        .unwrap();
        assert_eq!((r.resultado_centavos, r.dias), (16_320, Some(16)));
        // Âncora nova no meio do mês: cada dia usa a âncora vigente nele.
        let troca = [
            Ancora {
                vigencia: Vigencia { inicio: date!(2026 - 11 - 30), fim: Some(date!(2027 - 01 - 16)) },
                data_ancora: date!(2026 - 11 - 30),
            },
            Ancora { vigencia: Vigencia::aberta(date!(2027 - 01 - 16)), data_ancora: date!(2027 - 01 - 16) },
        ];
        // 1, 3, ..., 15 (8 dias) e depois 16, 18, ..., 30 (8 dias).
        assert_eq!(dias_base(Escala::Plantao { ancoras: &troca }, jan).unwrap().1.len(), 16);
        // Sem âncora no dia 1º: sem base.
        let futura = [Ancora {
            vigencia: Vigencia::aberta(date!(2027 - 02 - 10)),
            data_ancora: date!(2027 - 02 - 10),
        }];
        assert_eq!(dias_base(Escala::Plantao { ancoras: &futura }, jan), Err(SemBase::SemAncora));
    }

    #[test]
    fn falta_atestado_extra_marmita_e_depositado() {
        // 22 dias; em M−1: 1 extra, 1 falta, 2 dias de atestado; 1 marmita (R$ 20,00);
        // já depositado R$ 100,00.
        // VA = 20 × 22 + 20 × (1 − 1 − 2) − 20 − 100 = 440 − 40 − 20 − 100 = R$ 280,00.
        let r = va_v2(EntradaVa {
            va_dia: 2000,
            dias_base: 22,
            extras: 1,
            faltas: 1,
            atestados: 2,
            marmitas_centavos: 2000,
            creditado_centavos: 10_000,
        });
        assert_eq!(
            (r.base_centavos, r.diferenca_centavos, r.creditado_centavos, r.resultado_centavos),
            (44_000, -6_000, 10_000, 28_000)
        );
        // VT = 10,20 × 22 + 10,20 × (−2) − 20,40 = 224,40 − 20,40 − 20,40 = 183,60 → 18 dias.
        let r = vt_v2(EntradaVt {
            vt_dia: 1020,
            dias_base: 22,
            extras: 1,
            faltas: 1,
            atestados: 2,
            creditado_centavos: 2040,
        })
        .unwrap();
        assert_eq!((r.resultado_centavos, r.dias), (18_360, Some(18)));
    }

    #[test]
    fn atestado_de_horas_desconta_no_v2() {
        // Diferença D7 em relação à planilha: lá só "Atestado Diária" e "Atestado Plantão"
        // descontam; no `va_v2`, o atestado de horas também (1 dia).
        let sem = EntradaVa {
            va_dia: 2000,
            dias_base: 22,
            extras: 0,
            faltas: 0,
            atestados: 0,
            marmitas_centavos: 0,
            creditado_centavos: 0,
        };
        let planilha = va_v2(sem).resultado_centavos;
        let zeris = va_v2(EntradaVa { atestados: 1, ..sem }).resultado_centavos;
        assert_eq!(planilha - zeris, 2000);
    }

    #[test]
    fn so_os_dias_da_base_descontam_e_a_diferenca_da_planilha() {
        // Diferença aceita (hipótese 1 do relatório): a planilha conta **eventos** de M−1; o
        // ZERIS conta os **dias de trabalho** de M−1 dentro de cada falta ou atestado.
        // Plantonista 12x36 de novembro de 2026, nos dias pares.
        let ancoras = [Ancora {
            vigencia: Vigencia::aberta(date!(2026 - 11 - 01)),
            data_ancora: date!(2026 - 11 - 02),
        }];
        let (_, base) = dias_base(Escala::Plantao { ancoras: &ancoras }, comp(2026, 11)).unwrap();
        assert_eq!(base.len(), 15);
        // Atestado de 3 a 6 (um evento): a planilha desconta 1; o ZERIS, 2 (os plantões 4 e 6).
        let atestado = dias_na_base(date!(2026 - 11 - 03), date!(2026 - 11 - 06), &base);
        assert_eq!(atestado, [date!(2026 - 11 - 04), date!(2026 - 11 - 06)]);
        // Falta no dia 7, dia de folga (um evento): a planilha desconta 1; o ZERIS, 0.
        assert!(dias_na_base(date!(2026 - 11 - 07), date!(2026 - 11 - 07), &base).is_empty());
        // No VA de dezembro (15 dias, R$ 20,00), com esses dois eventos: a planilha desconta 2
        // (o atestado e a falta); o ZERIS também desconta 2 (os dois plantões do atestado), por
        // outro caminho. Com um atestado de 5 dias (3 plantões), a planilha desconta 1 e o
        // ZERIS, 3.
        let va = |atestados| {
            va_v2(EntradaVa {
                va_dia: 2000,
                dias_base: 15,
                extras: 0,
                faltas: 0,
                atestados,
                marmitas_centavos: 0,
                creditado_centavos: 0,
            })
            .resultado_centavos
        };
        assert_eq!(va(2), 26_000);
        let cinco = dias_na_base(date!(2026 - 11 - 10), date!(2026 - 11 - 14), &base).len() as i64;
        assert_eq!(cinco, 3);
        assert_eq!((va(1), va(cinco)), (28_000, 24_000), "planilha × ZERIS");
    }

    #[test]
    fn adiantamento_e_arredondamento() {
        // 40% de R$ 1.518,00 = R$ 607,20.
        assert_eq!(adiantamento_v1(151_800, 4_000), Some(60_720));
        // 33,33% de R$ 0,05 = 0,0166 → 0,02.
        assert_eq!(adiantamento_v1(5, 3_333), Some(2));
        assert_eq!(adiantamento_v1(-1, 4_000), None);
        assert_eq!(dividir_arredondando(-15, 10), -2);
        assert_eq!(dividir_arredondando(14, 10), 1);
        assert_eq!(
            vt_v2(EntradaVt {
                vt_dia: 0,
                dias_base: 1,
                extras: 0,
                faltas: 0,
                atestados: 0,
                creditado_centavos: 0
            }),
            None
        );
    }
}
