//! Erro único do servidor, com mapeamento para HTTP.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::json;

#[derive(Debug, thiserror::Error)]
pub enum Erro {
    #[error("não autenticado")]
    NaoAutenticado,
    #[error("sem permissão")]
    Proibido,
    #[error("não encontrado")]
    NaoEncontrado,
    #[error("conflito: {0}")]
    Conflito(String),
    #[error("dados inválidos: {0}")]
    Invalido(String),
    #[error("muitas tentativas; tente de novo mais tarde")]
    MuitasTentativas,
    #[error("banco de dados: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("arquivo: {0}")]
    Io(#[from] std::io::Error),
    #[error("erro interno: {0}")]
    Interno(String),
}

impl Erro {
    pub fn interno(msg: impl Into<String>) -> Self {
        Erro::Interno(msg.into())
    }

    fn status_e_codigo(&self) -> (StatusCode, &'static str) {
        match self {
            Erro::NaoAutenticado => (StatusCode::UNAUTHORIZED, "nao_autenticado"),
            Erro::Proibido => (StatusCode::FORBIDDEN, "proibido"),
            Erro::NaoEncontrado => (StatusCode::NOT_FOUND, "nao_encontrado"),
            Erro::Conflito(_) => (StatusCode::CONFLICT, "conflito"),
            Erro::Invalido(_) => (StatusCode::UNPROCESSABLE_ENTITY, "invalido"),
            Erro::MuitasTentativas => (StatusCode::TOO_MANY_REQUESTS, "muitas_tentativas"),
            Erro::Sqlite(_) | Erro::Io(_) | Erro::Interno(_) => {
                (StatusCode::INTERNAL_SERVER_ERROR, "interno")
            }
        }
    }
}

impl IntoResponse for Erro {
    fn into_response(self) -> Response {
        let (status, codigo) = self.status_e_codigo();
        // Erros internos não expõem detalhes (podem conter caminhos ou dados); vão só para o log.
        let mensagem = if status.is_server_error() {
            tracing::error!(erro = %self, "erro interno");
            "Erro interno. O incidente foi registrado.".to_string()
        } else {
            self.to_string()
        };
        (status, Json(json!({ "erro": codigo, "mensagem": mensagem }))).into_response()
    }
}
