//! Servidor do ZERIS: banco, blobs, HTTP e operação.

pub mod api;
pub mod auditoria;
pub mod auth;
pub mod backup;
pub mod blobs;
pub mod config;
pub mod contas;
pub mod db;
pub mod erro;
pub mod foto;
pub mod http;
pub mod migracoes;
pub mod preferencias;
pub mod relogio;
pub mod rotas_contas;
pub mod sintetico;
pub mod sistema;
pub mod snapshot;
pub mod verificacao;
pub mod vigencias;
