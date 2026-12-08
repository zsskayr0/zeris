//! Papéis e classes de sensibilidade (ADR 0013).

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum Papel {
    /// Todos os dados + administração da plataforma (usuários, parâmetros, backup).
    Direcao,
    /// Todos os dados; não administra a plataforma.
    Administrativo,
    /// Leitura restrita (`geral` + telefone) e envio de documentos.
    Consulta,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum ClasseSensibilidade {
    Geral,
    Pessoal,
    Saude,
    Beneficios,
    Remuneracao,
    Bancario,
    Disciplinar,
    /// Dado pessoal sensível (LGPD art. 5º, II): cor/raça e deficiência. Mesmo tratamento de
    /// `saude`: Consulta não vê; Direção e Administrativo só por "revelar".
    Sensivel,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("valor desconhecido: {0:?}")]
pub struct ValorDesconhecido(pub String);

impl Papel {
    pub const TODOS: [Papel; 3] = [Papel::Direcao, Papel::Administrativo, Papel::Consulta];

    pub fn como_str(self) -> &'static str {
        match self {
            Papel::Direcao => "direcao",
            Papel::Administrativo => "administrativo",
            Papel::Consulta => "consulta",
        }
    }

    pub fn administra_plataforma(self) -> bool {
        matches!(self, Papel::Direcao)
    }

    pub fn ve_classe(self, classe: ClasseSensibilidade) -> bool {
        match self {
            Papel::Direcao | Papel::Administrativo => true,
            Papel::Consulta => classe == ClasseSensibilidade::Geral,
        }
    }

    pub fn edita_dados(self) -> bool {
        matches!(self, Papel::Direcao | Papel::Administrativo)
    }
}

impl ClasseSensibilidade {
    pub const TODAS: [ClasseSensibilidade; 8] = [
        ClasseSensibilidade::Geral,
        ClasseSensibilidade::Pessoal,
        ClasseSensibilidade::Saude,
        ClasseSensibilidade::Beneficios,
        ClasseSensibilidade::Remuneracao,
        ClasseSensibilidade::Bancario,
        ClasseSensibilidade::Disciplinar,
        ClasseSensibilidade::Sensivel,
    ];

    pub fn como_str(self) -> &'static str {
        match self {
            ClasseSensibilidade::Geral => "geral",
            ClasseSensibilidade::Pessoal => "pessoal",
            ClasseSensibilidade::Saude => "saude",
            ClasseSensibilidade::Beneficios => "beneficios",
            ClasseSensibilidade::Remuneracao => "remuneracao",
            ClasseSensibilidade::Bancario => "bancario",
            ClasseSensibilidade::Disciplinar => "disciplinar",
            ClasseSensibilidade::Sensivel => "sensivel",
        }
    }

    /// Acessar dado desta classe gera registro em `acesso_sensivel`.
    pub fn registra_acesso(self) -> bool {
        self != ClasseSensibilidade::Geral
    }
}

impl fmt::Display for Papel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.como_str())
    }
}

impl fmt::Display for ClasseSensibilidade {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.como_str())
    }
}

impl FromStr for Papel {
    type Err = ValorDesconhecido;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Papel::TODOS.into_iter().find(|p| p.como_str() == s).ok_or_else(|| ValorDesconhecido(s.to_string()))
    }
}

impl FromStr for ClasseSensibilidade {
    type Err = ValorDesconhecido;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        ClasseSensibilidade::TODAS
            .into_iter()
            .find(|c| c.como_str() == s)
            .ok_or_else(|| ValorDesconhecido(s.to_string()))
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn matriz_papel_por_classe() {
        for classe in ClasseSensibilidade::TODAS {
            assert!(Papel::Direcao.ve_classe(classe));
            assert!(Papel::Administrativo.ve_classe(classe));
            assert_eq!(Papel::Consulta.ve_classe(classe), classe == ClasseSensibilidade::Geral);
        }
    }

    #[test]
    fn so_direcao_administra_plataforma() {
        assert!(Papel::Direcao.administra_plataforma());
        assert!(!Papel::Administrativo.administra_plataforma());
        assert!(!Papel::Consulta.administra_plataforma());
        assert!(!Papel::Consulta.edita_dados());
    }

    #[test]
    fn texto_ida_e_volta() {
        for p in Papel::TODOS {
            assert_eq!(p.como_str().parse::<Papel>(), Ok(p));
        }
        for c in ClasseSensibilidade::TODAS {
            assert_eq!(c.como_str().parse::<ClasseSensibilidade>(), Ok(c));
        }
        assert!("admin".parse::<Papel>().is_err());
    }
}
