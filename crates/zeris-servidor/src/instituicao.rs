//! Onde fica a casa (D50): UF e município (código IBGE). Servem para escolher quais feriados
//! estaduais e municipais valem; ficam em `configuracao` (`instituicao_uf`,
//! `instituicao_municipio_ibge`), editáveis só pela Direção, com auditoria.

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::auditoria::{self, Registro};
use crate::erro::Erro;
use crate::{municipios, relogio};

pub const CHAVE_UF: &str = "instituicao_uf";
pub const CHAVE_MUNICIPIO: &str = "instituicao_municipio_ibge";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
pub struct LocalInstituicao {
    /// Sigla da UF.
    pub uf: Option<String>,
    /// Código IBGE (7 dígitos).
    pub municipio_ibge: Option<String>,
    /// Nome do município, para mostrar.
    pub municipio_nome: Option<String>,
}

#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct AlteracaoLocal {
    /// Sigla da UF. Vazio ou nulo apaga (e apaga o município).
    #[serde(default)]
    pub uf: Option<String>,
    /// Código IBGE. Vazio ou nulo apaga. Precisa ser da UF.
    #[serde(default)]
    pub municipio_ibge: Option<String>,
}

fn ler_chave(conn: &Connection, chave: &str) -> Result<Option<String>, Erro> {
    Ok(conn.query_row("SELECT valor FROM configuracao WHERE chave = ?1", [chave], |r| r.get(0)).optional()?)
}

pub fn ler(conn: &Connection) -> Result<LocalInstituicao, Erro> {
    let municipio_ibge = ler_chave(conn, CHAVE_MUNICIPIO)?;
    let municipio_nome = match &municipio_ibge {
        Some(c) => municipios::vista(conn, c)?.map(|m| m.nome),
        None => None,
    };
    Ok(LocalInstituicao { uf: ler_chave(conn, CHAVE_UF)?, municipio_ibge, municipio_nome })
}

fn gravar(tx: &Transaction<'_>, chave: &str, valor: Option<&str>) -> Result<(), Erro> {
    match valor {
        Some(v) => tx.execute(
            "INSERT INTO configuracao (chave, valor, atualizado_em) VALUES (?1, ?2, ?3)
             ON CONFLICT (chave) DO UPDATE SET valor = excluded.valor, atualizado_em = excluded.atualizado_em",
            params![chave, v, relogio::agora()],
        )?,
        None => tx.execute("DELETE FROM configuracao WHERE chave = ?1", [chave])?,
    };
    Ok(())
}

/// Troca a UF e o município da casa (o pedido substitui os dois). O município precisa existir
/// e ser da UF; sem UF, a UF vem do município.
pub fn alterar(tx: &Transaction<'_>, autor_id: &str, a: &AlteracaoLocal) -> Result<LocalInstituicao, Erro> {
    let vazio =
        |t: &Option<String>| t.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    let mut uf = match vazio(&a.uf) {
        Some(u) => Some(municipios::uf_valida(&u)?.codigo().to_string()),
        None => None,
    };
    let municipio = vazio(&a.municipio_ibge);
    if let Some(m) = &municipio {
        municipios::conferir(tx, m, uf.as_deref())?;
        if uf.is_none() {
            uf = municipios::vista(tx, m)?.map(|v| v.uf.codigo().to_string());
        }
    }
    let antes = ler(tx)?;
    gravar(tx, CHAVE_UF, uf.as_deref())?;
    gravar(tx, CHAVE_MUNICIPIO, municipio.as_deref())?;
    let depois = ler(tx)?;
    if depois != antes {
        auditoria::registrar(
            tx,
            Registro {
                acao: "mudanca",
                entidade: "configuracao",
                entidade_id: "instituicao_local",
                usuario_id: Some(autor_id),
                antes: Some(json!({ "uf": antes.uf, "municipio_ibge": antes.municipio_ibge })),
                depois: Some(json!({ "uf": depois.uf, "municipio_ibge": depois.municipio_ibge })),
                origem: "ui",
                ..Default::default()
            },
        )?;
    }
    Ok(depois)
}
