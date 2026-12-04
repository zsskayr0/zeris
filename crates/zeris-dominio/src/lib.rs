//! Tipos e regras puras do ZERIS.
//!
//! Este crate não faz I/O: não toca banco, disco, rede nem relógio.
//! Tudo aqui é determinístico e testável sem infraestrutura.

pub mod acesso;
pub mod calendario;
pub mod dinheiro;
pub mod vigencia;

pub use acesso::{ClasseSensibilidade, Papel};
pub use calendario::{Competencia, formatar_data, ler_data};
pub use dinheiro::Centavos;
pub use vigencia::Vigencia;
