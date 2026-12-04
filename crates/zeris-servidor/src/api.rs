//! Contrato OpenAPI gerado do código. A interface gera os tipos TypeScript a partir dele
//! (`web/src/api/openapi.json` → `schema.d.ts`); nada é digitado à mão dos dois lados.

use utoipa::openapi::security::{ApiKey, ApiKeyValue, SecurityScheme};
use utoipa::{Modify, OpenApi};

use crate::http::{self, COOKIE_SESSAO};

#[derive(OpenApi)]
#[openapi(
    info(title = "ZERIS", description = "API do ZERIS. Mesma origem da interface; autenticação por cookie de sessão."),
    paths(
        http::pronto,
        http::entrar,
        http::sair,
        http::eu,
        http::trocar_senha,
        http::protecao,
        http::estado_sistema,
    ),
    modifiers(&CookieDeSessao),
)]
pub struct Api;

struct CookieDeSessao;

impl Modify for CookieDeSessao {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        let componentes = openapi.components.get_or_insert_with(Default::default);
        componentes.add_security_scheme(
            "sessao",
            SecurityScheme::ApiKey(ApiKey::Cookie(ApiKeyValue::new(COOKIE_SESSAO))),
        );
    }
}

/// JSON do contrato, com fim de linha `\n`, no formato versionado em `web/src/api/openapi.json`.
pub fn json() -> String {
    let mut s = Api::openapi().to_pretty_json().expect("contrato serializável");
    s.push('\n');
    s
}

#[cfg(test)]
mod testes {
    use std::path::PathBuf;

    #[test]
    fn contrato_versionado_esta_atualizado() {
        let caminho = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web/src/api/openapi.json");
        let versionado = std::fs::read_to_string(&caminho).unwrap_or_default().replace("\r\n", "\n");
        assert!(
            versionado == super::json(),
            "o contrato em web/src/api/openapi.json está desatualizado; rode `npm run gerar:api` em web/"
        );
    }
}
