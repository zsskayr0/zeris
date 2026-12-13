//! Tipos e regras puras do ZERIS.
//!
//! Este crate não faz I/O: não toca banco, disco, rede nem relógio.
//! Tudo aqui é determinístico e testável sem infraestrutura.

pub mod acesso;
pub mod beneficios;
pub mod calendario;
pub mod cpf;
pub mod dinheiro;
pub mod escala;
pub mod extra_holerite;
pub mod ficha;
pub mod vigencia;
pub mod vinculo;

pub use acesso::{ClasseSensibilidade, Papel};
pub use calendario::{Competencia, formatar_data, ler_data};
pub use cpf::Cpf;
pub use dinheiro::Centavos;
pub use ficha::Pis;
pub use vigencia::Vigencia;
pub use vinculo::{Situacao, TipoVinculo};
