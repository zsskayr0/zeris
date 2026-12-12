//! Endereço pelo CEP (ViaCEP), consultado pelo servidor.
//!
//! Só o número do CEP sai do servidor, com um User-Agent genérico. A resposta fica num cache em
//! memória por CEP; o preenchimento manual do endereço continua funcionando sempre.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::erro::Erro;

/// Tempo máximo da consulta ao ViaCEP.
pub const TEMPO_LIMITE: Duration = Duration::from_secs(3);
/// CEP encontrado fica em cache por 30 dias; CEP inexistente, por 1 dia.
const VALIDADE_ACHADO: Duration = Duration::from_secs(30 * 24 * 3600);
const VALIDADE_NAO_ACHADO: Duration = Duration::from_secs(24 * 3600);
const MAX_CACHE: usize = 20_000;
/// Consultas por usuário por minuto (as respondidas pelo cache também contam).
const MAX_POR_MINUTO: u32 = 30;

/// O que o ViaCEP devolve (só os campos usados).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct RespostaViaCep {
    #[serde(default)]
    pub logradouro: String,
    #[serde(default)]
    pub complemento: String,
    #[serde(default)]
    pub bairro: String,
    #[serde(default)]
    pub localidade: String,
    #[serde(default)]
    pub uf: String,
    #[serde(default)]
    pub ibge: String,
}

/// Falha de rede, tempo esgotado ou resposta estranha: o serviço está indisponível.
#[derive(Debug)]
pub struct Indisponivel(pub String);

/// Quem consulta o CEP. Nos testes, um falso; em produção, [`ViaCep`].
pub trait ClienteCep: Send + Sync {
    /// `Ok(None)` = CEP inexistente.
    fn consultar(&self, cep: &str) -> Result<Option<RespostaViaCep>, Indisponivel>;
}

/// Cliente real: `https://viacep.com.br/ws/{cep}/json/`.
pub struct ViaCep {
    agente: ureq::Agent,
}

impl Default for ViaCep {
    fn default() -> Self {
        let agente = ureq::Agent::config_builder()
            .timeout_global(Some(TEMPO_LIMITE))
            .http_status_as_error(false)
            // Genérico: nada da instalação nem de quem consulta.
            .user_agent("Mozilla/5.0 (compatible; consulta-cep)")
            .build()
            .into();
        Self { agente }
    }
}

impl ClienteCep for ViaCep {
    fn consultar(&self, cep: &str) -> Result<Option<RespostaViaCep>, Indisponivel> {
        let url = format!("https://viacep.com.br/ws/{cep}/json/");
        let mut resp = self.agente.get(&url).call().map_err(|e| Indisponivel(e.to_string()))?;
        let status = resp.status().as_u16();
        if status == 400 || status == 404 {
            return Ok(None);
        }
        if status != 200 {
            return Err(Indisponivel(format!("status {status}")));
        }
        let corpo = resp.body_mut().read_to_string().map_err(|e| Indisponivel(e.to_string()))?;
        interpretar(&corpo)
    }
}

/// `{"erro": true}` (ou `"true"`) = CEP inexistente.
pub fn interpretar(corpo: &str) -> Result<Option<RespostaViaCep>, Indisponivel> {
    let v: serde_json::Value = serde_json::from_str(corpo).map_err(|e| Indisponivel(e.to_string()))?;
    if v.get("erro").is_some_and(|e| e == true || e == "true") {
        return Ok(None);
    }
    serde_json::from_value(v).map(Some).map_err(|e| Indisponivel(e.to_string()))
}

/// Endereço devolvido à interface.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct EnderecoCep {
    /// 8 dígitos.
    pub cep: String,
    pub logradouro: Option<String>,
    pub complemento: Option<String>,
    pub bairro: Option<String>,
    /// Nome da cidade como o ViaCEP devolve.
    pub cidade: Option<String>,
    pub uf: Option<String>,
    /// Código IBGE do município, só quando existe na tabela de municípios.
    pub codigo_ibge: Option<String>,
}

/// Só dígitos; aceita `29000-000`, `29.000-000` e espaços.
pub fn normalizar(cep: &str) -> Option<String> {
    let d: String = cep.chars().filter(|c| !matches!(c, '-' | '.' | ' ')).collect();
    (d.len() == 8 && d.bytes().all(|b| b.is_ascii_digit())).then_some(d)
}

type Entrada = (Instant, Option<RespostaViaCep>);

/// Cliente, cache e limite por usuário.
pub struct ServicoCep {
    cliente: Arc<dyn ClienteCep>,
    cache: Mutex<HashMap<String, Entrada>>,
    uso: Mutex<HashMap<String, (u32, Instant)>>,
}

impl ServicoCep {
    pub fn novo(cliente: Arc<dyn ClienteCep>) -> Self {
        Self { cliente, cache: Mutex::new(HashMap::new()), uso: Mutex::new(HashMap::new()) }
    }

    fn contar_uso(&self, usuario_id: &str) -> Result<(), Erro> {
        let mut uso = self.uso.lock().expect("uso do cep");
        let e = uso.entry(usuario_id.to_string()).or_insert((0, Instant::now()));
        if e.1.elapsed() >= Duration::from_secs(60) {
            *e = (0, Instant::now());
        }
        if e.0 >= MAX_POR_MINUTO {
            return Err(Erro::MuitasTentativas);
        }
        e.0 += 1;
        Ok(())
    }

    fn do_cache(&self, cep: &str) -> Option<Option<RespostaViaCep>> {
        let cache = self.cache.lock().expect("cache do cep");
        let (quando, r) = cache.get(cep)?;
        let validade = if r.is_some() { VALIDADE_ACHADO } else { VALIDADE_NAO_ACHADO };
        (quando.elapsed() < validade).then(|| r.clone())
    }

    fn guardar(&self, cep: &str, r: Option<RespostaViaCep>) {
        let mut cache = self.cache.lock().expect("cache do cep");
        if cache.len() >= MAX_CACHE {
            cache.retain(|_, (q, r)| {
                q.elapsed() < if r.is_some() { VALIDADE_ACHADO } else { VALIDADE_NAO_ACHADO }
            });
            if cache.len() >= MAX_CACHE {
                cache.clear();
            }
        }
        cache.insert(cep.to_string(), (Instant::now(), r));
    }

    /// Consulta (cache primeiro). Bloqueia: chame fora do executor assíncrono.
    pub fn consultar(&self, usuario_id: &str, cep: &str) -> Result<RespostaViaCep, Erro> {
        let Some(cep) = normalizar(cep) else {
            return Err(Erro::InvalidoCodigo {
                codigo: "cep_invalido",
                mensagem: "o CEP tem 8 dígitos".into(),
            });
        };
        self.contar_uso(usuario_id)?;
        let r = match self.do_cache(&cep) {
            Some(r) => r,
            None => {
                let r = self.cliente.consultar(&cep).map_err(|Indisponivel(motivo)| {
                    tracing::warn!(%motivo, "consulta de CEP indisponível");
                    Erro::Indisponivel {
                        codigo: "cep_indisponivel",
                        mensagem: "a busca de CEP não respondeu agora; preencha o endereço à mão".into(),
                    }
                })?;
                self.guardar(&cep, r.clone());
                r
            }
        };
        r.ok_or(Erro::NaoEncontradoCodigo {
            codigo: "cep_nao_encontrado",
            mensagem: "CEP não encontrado; confira o número ou preencha o endereço à mão".into(),
        })
    }
}

impl Default for ServicoCep {
    fn default() -> Self {
        Self::novo(Arc::new(ViaCep::default()))
    }
}

fn texto(s: &str) -> Option<String> {
    let s = s.trim();
    (!s.is_empty()).then(|| s.to_string())
}

/// Monta o endereço; o código IBGE só vale se o município estiver na tabela.
pub fn endereco(conn: &rusqlite::Connection, cep: &str, r: &RespostaViaCep) -> Result<EnderecoCep, Erro> {
    let codigo_ibge = match texto(&r.ibge) {
        Some(c) => crate::municipios::vista(conn, &c)?.map(|m| m.codigo_ibge),
        None => None,
    };
    Ok(EnderecoCep {
        cep: normalizar(cep).unwrap_or_default(),
        logradouro: texto(&r.logradouro),
        complemento: texto(&r.complemento),
        bairro: texto(&r.bairro),
        cidade: texto(&r.localidade),
        uf: texto(&r.uf).map(|u| u.to_uppercase()),
        codigo_ibge,
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn normaliza_e_interpreta() {
        assert_eq!(normalizar("29.000-000").as_deref(), Some("29000000"));
        assert_eq!(normalizar("2900000"), None);
        assert_eq!(normalizar("2900000a"), None);
        assert!(interpretar(r#"{"erro": true}"#).unwrap().is_none());
        assert!(interpretar(r#"{"erro": "true"}"#).unwrap().is_none());
        assert!(interpretar("<html>").is_err());
        let r = interpretar(r#"{"cep":"00000-000","logradouro":"Rua Exemplo","uf":"ES","ibge":"3205309"}"#)
            .unwrap()
            .unwrap();
        assert_eq!((r.logradouro.as_str(), r.ibge.as_str()), ("Rua Exemplo", "3205309"));
    }
}
