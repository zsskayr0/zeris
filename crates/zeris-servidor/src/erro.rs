//! Erro único do servidor, com mapeamento para HTTP.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;

/// Corpo de toda resposta de erro da API.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct CorpoErro {
    /// Código estável para a interface decidir o que fazer (ex.: `nao_autenticado`).
    pub erro: String,
    /// Texto para mostrar ao usuário.
    pub mensagem: String,
    /// Dados para a interface oferecer o ajuste (ex.: a linha a encurtar e a nova data).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<Object>)]
    pub dados: Option<serde_json::Value>,
}

/// Conflito por campo (409 `conflito_campo`): outra pessoa alterou o campo depois da versão
/// que o cliente leu. A interface oferece "Usar o valor atual" ou "Gravar o meu" (reenviando
/// com `versao`).
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct ConflitoCampo {
    /// Sempre `conflito_campo`.
    pub erro: String,
    pub mensagem: String,
    pub campo: String,
    /// Valor atual. CPF e dados bancários vêm mascarados (o valor só por "revelar").
    pub valor_atual: Option<String>,
    pub alterado_por: Option<String>,
    /// Momento da alteração (UTC RFC 3339).
    pub alterado_em: Option<String>,
    /// Versão atual da pessoa; reenviar com ela grava por cima.
    pub versao: i64,
}

#[derive(Debug, thiserror::Error)]
pub enum Erro {
    #[error("não autenticado")]
    NaoAutenticado,
    #[error("sem permissão")]
    Proibido,
    #[error("troque a senha antes de continuar")]
    TrocaDeSenhaPendente,
    #[error("não encontrado")]
    NaoEncontrado,
    #[error("conflito: {0}")]
    Conflito(String),
    /// Conflito com código próprio, para a interface reagir (ex.: `login_em_uso`, `ultima_direcao`).
    #[error("conflito ({codigo}): {mensagem}")]
    ConflitoCodigo { codigo: &'static str, mensagem: String },
    /// Link de convite ou de redefinição que já não vale (410).
    #[error("link indisponível: {0:?}")]
    LinkIndisponivel(MotivoLink),
    #[error("dados inválidos: {0}")]
    Invalido(String),
    /// Envio acima do limite de tamanho da rota (413).
    #[error("envio grande demais: {0}")]
    GrandeDemais(String),
    /// Imagem enviada que o servidor não aceita (422), com código próprio.
    #[error("imagem recusada ({codigo}): {mensagem}")]
    ImagemRecusada { codigo: &'static str, mensagem: String },
    /// Pedido recusado (422) com código próprio, para a interface reagir.
    #[error("inválido ({codigo}): {mensagem}")]
    InvalidoCodigo { codigo: &'static str, mensagem: String },
    /// Recusa que traz dados para a interface oferecer um ajuste (`dados` no corpo). `conflito`:
    /// 409 se `true`, senão 422.
    #[error("recusado ({codigo}): {mensagem}")]
    ComOferta { codigo: &'static str, mensagem: String, dados: serde_json::Value, conflito: bool },
    /// Conflito por campo, com o valor atual (409 `conflito_campo`).
    #[error("conflito no campo {}", .0.campo)]
    ConflitoCampo(Box<ConflitoCampo>),
    #[error("muitas tentativas; tente de novo mais tarde")]
    MuitasTentativas,
    /// Não encontrado (404) com código próprio (ex.: `cep_nao_encontrado`).
    #[error("não encontrado ({codigo}): {mensagem}")]
    NaoEncontradoCodigo { codigo: &'static str, mensagem: String },
    /// Serviço externo fora do ar (503), com código próprio; a mensagem vai para o usuário.
    #[error("indisponível ({codigo}): {mensagem}")]
    Indisponivel { codigo: &'static str, mensagem: String },
    #[error("banco de dados: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("arquivo: {0}")]
    Io(#[from] std::io::Error),
    #[error("erro interno: {0}")]
    Interno(String),
}

/// Por que um link de uso único deixou de valer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotivoLink {
    Expirado,
    Usado,
    Revogado,
}

impl MotivoLink {
    pub fn codigo(self) -> &'static str {
        match self {
            MotivoLink::Expirado => "link_expirado",
            MotivoLink::Usado => "link_usado",
            MotivoLink::Revogado => "link_revogado",
        }
    }
}

impl Erro {
    pub fn interno(msg: impl Into<String>) -> Self {
        Erro::Interno(msg.into())
    }

    pub(crate) fn status_e_codigo(&self) -> (StatusCode, &'static str) {
        match self {
            Erro::NaoAutenticado => (StatusCode::UNAUTHORIZED, "nao_autenticado"),
            Erro::Proibido => (StatusCode::FORBIDDEN, "proibido"),
            Erro::TrocaDeSenhaPendente => (StatusCode::FORBIDDEN, "troca_de_senha_pendente"),
            Erro::NaoEncontrado => (StatusCode::NOT_FOUND, "nao_encontrado"),
            Erro::Conflito(_) => (StatusCode::CONFLICT, "conflito"),
            Erro::ConflitoCodigo { codigo, .. } => (StatusCode::CONFLICT, codigo),
            Erro::ConflitoCampo(_) => (StatusCode::CONFLICT, "conflito_campo"),
            Erro::ComOferta { codigo, conflito, .. } => {
                (if *conflito { StatusCode::CONFLICT } else { StatusCode::UNPROCESSABLE_ENTITY }, codigo)
            }
            Erro::LinkIndisponivel(m) => (StatusCode::GONE, m.codigo()),
            Erro::Invalido(_) => (StatusCode::UNPROCESSABLE_ENTITY, "invalido"),
            Erro::GrandeDemais(_) => (StatusCode::PAYLOAD_TOO_LARGE, "arquivo_grande_demais"),
            Erro::ImagemRecusada { codigo, .. } | Erro::InvalidoCodigo { codigo, .. } => {
                (StatusCode::UNPROCESSABLE_ENTITY, codigo)
            }
            Erro::MuitasTentativas => (StatusCode::TOO_MANY_REQUESTS, "muitas_tentativas"),
            Erro::NaoEncontradoCodigo { codigo, .. } => (StatusCode::NOT_FOUND, codigo),
            Erro::Indisponivel { codigo, .. } => (StatusCode::SERVICE_UNAVAILABLE, codigo),
            Erro::Sqlite(_) | Erro::Io(_) | Erro::Interno(_) => {
                (StatusCode::INTERNAL_SERVER_ERROR, "interno")
            }
        }
    }
}

/// Primeira letra maiúscula e ponto final: "a senha atual não confere" → "A senha atual não confere.".
fn frase(texto: &str) -> String {
    let texto = texto.trim();
    let mut letras = texto.chars();
    let mut s = match letras.next() {
        Some(p) => p.to_uppercase().chain(letras).collect::<String>(),
        None => return String::new(),
    };
    if !s.ends_with(['.', '!', '?']) {
        s.push('.');
    }
    s
}

impl Erro {
    /// Texto mostrado na interface. O `Display` continua sendo o texto técnico, para o log.
    pub fn mensagem_usuario(&self) -> String {
        match self {
            Erro::NaoAutenticado => "Entre com seu login e senha.".into(),
            Erro::Proibido => "Você não tem permissão para isso.".into(),
            Erro::TrocaDeSenhaPendente => "Troque a senha antes de continuar.".into(),
            Erro::NaoEncontrado => "Não encontrado.".into(),
            Erro::Conflito(m)
            | Erro::Invalido(m)
            | Erro::GrandeDemais(m)
            | Erro::ConflitoCodigo { mensagem: m, .. }
            | Erro::ImagemRecusada { mensagem: m, .. }
            | Erro::InvalidoCodigo { mensagem: m, .. }
            | Erro::ComOferta { mensagem: m, .. }
            | Erro::NaoEncontradoCodigo { mensagem: m, .. }
            | Erro::Indisponivel { mensagem: m, .. } => frase(m),
            Erro::ConflitoCampo(c) => frase(&c.mensagem),
            Erro::LinkIndisponivel(MotivoLink::Expirado) => {
                "Este link expirou. Peça um novo link à Direção.".into()
            }
            Erro::LinkIndisponivel(MotivoLink::Usado) => {
                "Este link já foi usado. Peça um novo link à Direção.".into()
            }
            Erro::LinkIndisponivel(MotivoLink::Revogado) => {
                "Este link foi cancelado. Peça um novo link à Direção.".into()
            }
            Erro::MuitasTentativas => {
                "Muitas tentativas seguidas. Espere alguns minutos e tente de novo.".into()
            }
            Erro::Sqlite(_) | Erro::Io(_) | Erro::Interno(_) => {
                "Erro interno. O incidente foi registrado.".into()
            }
        }
    }
}

impl IntoResponse for Erro {
    fn into_response(self) -> Response {
        if let Erro::ConflitoCampo(c) = self {
            return (StatusCode::CONFLICT, Json(*c)).into_response();
        }
        let (status, codigo) = self.status_e_codigo();
        // Erros internos não expõem detalhes (podem conter caminhos ou dados); vão só para o log.
        let mensagem = if status.is_server_error() && !matches!(self, Erro::Indisponivel { .. }) {
            tracing::error!(erro = %self, "erro interno");
            "Erro interno. O incidente foi registrado.".to_string()
        } else {
            self.mensagem_usuario()
        };
        let dados = match &self {
            Erro::ComOferta { dados, .. } => Some(dados.clone()),
            _ => None,
        };
        (status, Json(CorpoErro { erro: codigo.to_string(), mensagem, dados })).into_response()
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn mensagens_para_o_usuario() {
        assert_eq!(frase("a senha atual não confere"), "A senha atual não confere.");
        assert_eq!(frase("já terminada."), "Já terminada.");
        assert_eq!(frase(""), "");
        assert_eq!(Erro::Invalido("ética".into()).mensagem_usuario(), "Ética.");
        assert_eq!(
            Erro::interno("caminho /segredo").mensagem_usuario(),
            "Erro interno. O incidente foi registrado."
        );
    }
}
