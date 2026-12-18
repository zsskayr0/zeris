//! Vínculo de trabalho: tipo, situação derivada e salário efetivo (ADR 0004, arquitetura §3–§4).

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use time::Date;

use crate::acesso::ValorDesconhecido;
use crate::dinheiro::Centavos;
use crate::vigencia::{Vigencia, vigente_em};

/// Tipo fechado de vínculo. "Funcionário" não é tabela: é uma pessoa com vínculo aberto.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum TipoVinculo {
    /// Empregado registrado.
    Clt,
    /// Sem registro (o antigo "Ilegal" da planilha).
    Informal,
    /// Fisioterapeuta, nutricionista, médico e afins.
    Contrato,
    /// Quem só cobre plantões, com cadastro mínimo.
    ExternoExtra,
}

impl TipoVinculo {
    pub const TODOS: [TipoVinculo; 4] =
        [TipoVinculo::Clt, TipoVinculo::Informal, TipoVinculo::Contrato, TipoVinculo::ExternoExtra];

    pub fn como_str(self) -> &'static str {
        match self {
            TipoVinculo::Clt => "clt",
            TipoVinculo::Informal => "informal",
            TipoVinculo::Contrato => "contrato",
            TipoVinculo::ExternoExtra => "externo_extra",
        }
    }

    /// Exige cargo vigente durante todo o vínculo.
    pub fn exige_cargo(self) -> bool {
        matches!(self, TipoVinculo::Clt | TipoVinculo::Informal)
    }

    /// Exige escala vigente durante todo o vínculo.
    pub fn exige_escala(self) -> bool {
        matches!(self, TipoVinculo::Clt)
    }

    /// Aceita cargo e escala (o externo só tem cadastro mínimo).
    pub fn aceita_cargo_e_escala(self) -> bool {
        !matches!(self, TipoVinculo::ExternoExtra)
    }

    /// Prioridade para escolher o vínculo "principal" de uma pessoa (menor = primeiro).
    pub fn prioridade(self) -> u8 {
        self as u8
    }
}

impl fmt::Display for TipoVinculo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.como_str())
    }
}

impl FromStr for TipoVinculo {
    type Err = ValorDesconhecido;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        TipoVinculo::TODOS
            .into_iter()
            .find(|t| t.como_str() == s)
            .ok_or_else(|| ValorDesconhecido(s.to_string()))
    }
}

/// Situação derivada de um vínculo numa data. `situacao_em` só conhece as datas do vínculo;
/// o servidor troca `ativo` por `afastado` quando há afastamento vigente. Aviso prévio fica
/// para a F2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum Situacao {
    Ativo,
    /// Ativo, mas com afastamento vigente na data (ocorrência de efeito `afastamento`).
    Afastado,
    Desligado,
    /// Data posterior à última informação de um vínculo legado sem data de encerramento.
    Desconhecida,
}

impl Situacao {
    pub fn como_str(self) -> &'static str {
        match self {
            Situacao::Ativo => "ativo",
            Situacao::Afastado => "afastado",
            Situacao::Desligado => "desligado",
            Situacao::Desconhecida => "desconhecida",
        }
    }
}

/// As datas de um vínculo que definem a situação.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DatasVinculo {
    /// Admissão (inclusive). `None` no externo.
    pub inicio: Option<Date>,
    /// Último dia do vínculo (inclusive). `None` se aberto ou desconhecido.
    pub encerramento: Option<Date>,
    /// Encerrado em data desconhecida (legado).
    pub encerramento_desconhecido: bool,
    /// Com encerramento desconhecido: último dia em que se sabe que estava ativo.
    pub ultima_informacao: Option<Date>,
}

impl DatasVinculo {
    /// Aberto = sem encerramento conhecido nem desconhecido.
    pub fn aberto(&self) -> bool {
        self.encerramento.is_none() && !self.encerramento_desconhecido
    }

    /// Fim exclusivo das vigências do vínculo (dia seguinte ao último), se houver.
    pub fn fim_exclusivo(&self) -> Option<Date> {
        let ultimo = if self.encerramento_desconhecido { self.ultima_informacao } else { self.encerramento };
        ultimo.and_then(|d| d.next_day())
    }

    /// Último dia coberto: `Some(None)` = sem fim (aberto), `Some(Some(d))` = até `d` (inclusive),
    /// `None` = nenhum dia (desligado sem nenhuma data).
    fn ate(&self) -> Option<Option<Date>> {
        if let Some(e) = self.encerramento {
            return Some(Some(e));
        }
        if self.encerramento_desconhecido {
            return self.ultima_informacao.map(Some);
        }
        Some(None)
    }

    /// Os dois períodos têm algum dia em comum? É a regra de CLT, informal e contrato da mesma
    /// pessoa (D53), a mesma dos gatilhos do banco. Sem data de início não há como saber: só
    /// dois vínculos ambos em aberto se sobrepõem. Fim desconhecido sem última informação não
    /// cobre dia algum.
    pub fn sobrepoe(&self, outro: &DatasVinculo) -> bool {
        let (Some(a), Some(b)) = (self.ate(), outro.ate()) else { return false };
        if a.is_none() && b.is_none() {
            return true;
        }
        let (Some(i), Some(j)) = (self.inicio, outro.inicio) else { return false };
        b.is_none_or(|fim| i <= fim) && a.is_none_or(|fim| j <= fim)
    }

    /// Situação na data `d`. `None` se o vínculo ainda não tinha começado.
    pub fn situacao_em(&self, d: Date) -> Option<Situacao> {
        if let Some(i) = self.inicio
            && d < i
        {
            return None;
        }
        if let Some(e) = self.encerramento {
            return Some(if d > e { Situacao::Desligado } else { Situacao::Ativo });
        }
        if self.encerramento_desconhecido {
            // Desligado sem data nenhuma (D47): nunca conta como ativo.
            if self.ultima_informacao.is_none() {
                return Some(Situacao::Desligado);
            }
            return Some(match self.ultima_informacao {
                Some(u) if d <= u => Situacao::Ativo,
                _ => Situacao::Desconhecida,
            });
        }
        Some(Situacao::Ativo)
    }
}

/// De onde veio o salário efetivo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum OrigemSalario {
    /// Exceção individual do vínculo (rara, D8).
    Individual,
    /// Salário do cargo vigente.
    Cargo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SalarioEfetivo {
    pub valor: Centavos,
    pub origem: OrigemSalario,
}

/// **Salário efetivo em D** = exceção individual vigente em D; senão, o salário do cargo
/// vigente em D (arquitetura §4). `salario_do_cargo(cargo, d)` busca a tabela do cargo.
pub fn salario_efetivo<C>(
    excecoes: &[(Vigencia, Centavos)],
    cargos: &[(Vigencia, C)],
    salario_do_cargo: impl Fn(&C, Date) -> Option<Centavos>,
    d: Date,
) -> Option<SalarioEfetivo> {
    if let Some(v) = vigente_em(excecoes, d) {
        return Some(SalarioEfetivo { valor: *v, origem: OrigemSalario::Individual });
    }
    let cargo = vigente_em(cargos, d)?;
    salario_do_cargo(cargo, d).map(|valor| SalarioEfetivo { valor, origem: OrigemSalario::Cargo })
}

#[cfg(test)]
mod testes {
    use super::*;
    use time::macros::date;

    #[test]
    fn tipo_ida_e_volta() {
        for t in TipoVinculo::TODOS {
            assert_eq!(t.como_str().parse::<TipoVinculo>().unwrap(), t);
        }
        assert!("ilegal".parse::<TipoVinculo>().is_err());
        assert!(TipoVinculo::Clt.exige_escala() && !TipoVinculo::Informal.exige_escala());
    }

    #[test]
    fn sobreposicao_de_periodos() {
        let ate = |i, f| DatasVinculo { inicio: Some(i), encerramento: Some(f), ..Default::default() };
        let a = ate(date!(2019 - 03 - 07), date!(2019 - 08 - 17));
        let aberto = DatasVinculo { inicio: Some(date!(2024 - 01 - 14)), ..Default::default() };
        assert!(!a.sobrepoe(&aberto) && !aberto.sobrepoe(&a));
        assert!(a.sobrepoe(&ate(date!(2019 - 08 - 17), date!(2019 - 09 - 01))), "o último dia conta");
        assert!(!a.sobrepoe(&ate(date!(2019 - 08 - 18), date!(2019 - 09 - 01))));
        let tarde = DatasVinculo { inicio: Some(date!(2019 - 01 - 01)), ..Default::default() };
        assert!(tarde.sobrepoe(&a) && tarde.sobrepoe(&aberto));
        let sem_data = DatasVinculo {
            inicio: Some(date!(2020 - 01 - 01)),
            encerramento_desconhecido: true,
            ..Default::default()
        };
        assert!(!sem_data.sobrepoe(&tarde), "desligado sem nenhuma data não cobre dia algum");
        let sem_inicio = DatasVinculo::default();
        assert!(sem_inicio.sobrepoe(&aberto), "dois em aberto");
        assert!(!sem_inicio.sobrepoe(&a), "sem início não há como saber");
    }

    #[test]
    fn situacao_em_datas_passadas_e_futuras() {
        let v = DatasVinculo {
            inicio: Some(date!(2025 - 03 - 10)),
            encerramento: Some(date!(2026 - 06 - 30)),
            ..Default::default()
        };
        assert_eq!(v.situacao_em(date!(2025 - 03 - 09)), None);
        assert_eq!(v.situacao_em(date!(2025 - 03 - 10)), Some(Situacao::Ativo));
        assert_eq!(v.situacao_em(date!(2026 - 06 - 30)), Some(Situacao::Ativo), "último dia ainda é ativo");
        assert_eq!(v.situacao_em(date!(2026 - 07 - 01)), Some(Situacao::Desligado));
        assert_eq!(v.fim_exclusivo(), Some(date!(2026 - 07 - 01)));
        assert!(!v.aberto());

        let aberto = DatasVinculo { inicio: Some(date!(2025 - 01 - 01)), ..Default::default() };
        assert!(aberto.aberto());
        assert_eq!(aberto.situacao_em(date!(2099 - 01 - 01)), Some(Situacao::Ativo));
        assert_eq!(aberto.fim_exclusivo(), None);
    }

    #[test]
    fn legado_sem_data_de_encerramento() {
        let v = DatasVinculo {
            inicio: Some(date!(2019 - 05 - 01)),
            encerramento: None,
            encerramento_desconhecido: true,
            ultima_informacao: Some(date!(2021 - 12 - 31)),
        };
        assert!(!v.aberto());
        assert_eq!(v.situacao_em(date!(2021 - 12 - 31)), Some(Situacao::Ativo));
        assert_eq!(v.situacao_em(date!(2022 - 01 - 01)), Some(Situacao::Desconhecida));
        assert_eq!(v.fim_exclusivo(), Some(date!(2022 - 01 - 01)));
    }

    #[test]
    fn externo_sem_inicio() {
        let v = DatasVinculo::default();
        assert_eq!(v.situacao_em(date!(2000 - 01 - 01)), Some(Situacao::Ativo));
    }

    #[test]
    fn salario_efetivo_prefere_a_excecao() {
        // Valores fictícios.
        let jan = date!(2026 - 01 - 01);
        let mar = date!(2026 - 03 - 01);
        let mai = date!(2026 - 05 - 01);
        let cargos =
            [(Vigencia { inicio: jan, fim: Some(mai) }, "cuidador"), (Vigencia::aberta(mai), "técnico")];
        let excecoes = [(Vigencia { inicio: mar, fim: Some(date!(2026 - 04 - 01)) }, Centavos(300_000))];
        let tabela = |c: &&str, d: Date| match *c {
            "cuidador" if d >= date!(2026 - 02 - 01) => Some(Centavos(210_000)),
            "cuidador" => Some(Centavos(200_000)),
            "técnico" => Some(Centavos(250_000)),
            _ => None,
        };
        let em = |d| salario_efetivo(&excecoes, &cargos, tabela, d);
        assert_eq!(em(jan), Some(SalarioEfetivo { valor: Centavos(200_000), origem: OrigemSalario::Cargo }));
        assert_eq!(em(date!(2026 - 02 - 15)).unwrap().valor, Centavos(210_000), "reajuste do cargo");
        assert_eq!(
            em(mar),
            Some(SalarioEfetivo { valor: Centavos(300_000), origem: OrigemSalario::Individual })
        );
        assert_eq!(em(date!(2026 - 04 - 01)).unwrap().origem, OrigemSalario::Cargo, "exceção acabou");
        assert_eq!(em(mai).unwrap().valor, Centavos(250_000), "cargo novo");
        assert_eq!(em(date!(2025 - 12 - 31)), None, "antes de qualquer cargo");
        // Cargo sem tabela de salário: sem salário efetivo.
        assert_eq!(salario_efetivo(&[], &cargos, |_, _| None, jan), None);
    }
}
