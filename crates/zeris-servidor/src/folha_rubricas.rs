//! "Rubricas da folha" (D44): o rótulo, o código e a ordem de cada coluna são configuração. O
//! que cada coluna **mede** é fixo no código; como o sistema de folha a chama, não.
//!
//! Cada mudança grava uma versão nova. A folha congelada guarda as colunas da época.

use std::collections::BTreeSet;

use rusqlite::{Connection, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::erro::Erro;
use crate::ficha::auditar;
use crate::pessoas::opcional;
use crate::relogio;

/// O que a coluna mede.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum MedidaFolha {
    AdicionalNoturno,
    /// Extra em feriado.
    HeFeriado,
    DiasFaltas,
    HorasFaltaParcial,
    /// Extra fora de feriado.
    HeComum,
    FeriadoTrabalhado,
}

const MEDIDAS: usize = 6;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ColunaFolha {
    /// Também é a chave da célula nas linhas.
    pub medida: MedidaFolha,
    pub rotulo: String,
    /// Código da rubrica no sistema de folha.
    #[serde(default)]
    pub codigo: Option<String>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct RubricasFolha {
    pub versao: i64,
    /// Na ordem da tela.
    pub colunas: Vec<ColunaFolha>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AlterarRubricas {
    /// A versão que estava na tela.
    pub versao: i64,
    /// As seis medidas, uma vez cada, na ordem desejada.
    pub colunas: Vec<ColunaFolha>,
}

fn ler(conn: &Connection, sql: &str) -> Result<RubricasFolha, Erro> {
    let (versao, texto): (i64, String) = conn.query_row(sql, [], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let colunas =
        serde_json::from_str(&texto).map_err(|e| Erro::interno(format!("rubricas guardadas: {e}")))?;
    Ok(RubricasFolha { versao, colunas })
}

pub fn vigentes(conn: &Connection) -> Result<RubricasFolha, Erro> {
    ler(conn, "SELECT versao, colunas FROM folha_rubricas ORDER BY versao DESC LIMIT 1")
}

/// A configuração inicial: a das folhas congeladas antes de as colunas serem guardadas.
pub(crate) fn iniciais(conn: &Connection) -> Result<Vec<ColunaFolha>, Erro> {
    Ok(ler(conn, "SELECT versao, colunas FROM folha_rubricas ORDER BY versao LIMIT 1")?.colunas)
}

pub fn alterar(tx: &Transaction<'_>, usuario_id: &str, p: &AlterarRubricas) -> Result<RubricasFolha, Erro> {
    let atual = vigentes(tx)?;
    if atual.versao != p.versao {
        return Err(Erro::ConflitoCodigo {
            codigo: "versao_mudou",
            mensagem: "as rubricas foram alteradas por outra pessoa: atualize a tela".into(),
        });
    }
    let medidas: BTreeSet<MedidaFolha> = p.colunas.iter().map(|c| c.medida).collect();
    if p.colunas.len() != MEDIDAS || medidas.len() != MEDIDAS {
        return Err(Erro::Invalido("informe as seis colunas, uma de cada".into()));
    }
    let colunas = p
        .colunas
        .iter()
        .map(|c| {
            Ok(ColunaFolha {
                medida: c.medida,
                rotulo: opcional(Some(&c.rotulo), 60, "rótulo")?
                    .ok_or_else(|| Erro::Invalido("toda coluna precisa de um rótulo".into()))?,
                codigo: opcional(c.codigo.as_deref(), 20, "código")?,
            })
        })
        .collect::<Result<Vec<_>, Erro>>()?;
    if colunas == atual.colunas {
        return Ok(atual);
    }
    let versao = atual.versao + 1;
    let texto = serde_json::to_string(&colunas).map_err(|e| Erro::interno(e.to_string()))?;
    tx.execute(
        "INSERT INTO folha_rubricas (versao, colunas, criado_em, criado_por) VALUES (?1, ?2, ?3, ?4)",
        params![versao, texto, relogio::agora(), usuario_id],
    )?;
    auditar(
        tx,
        "mudanca",
        "folha_rubricas",
        &versao.to_string(),
        usuario_id,
        Some(json!({ "versao": atual.versao, "colunas": atual.colunas })),
        Some(json!({ "versao": versao, "colunas": colunas })),
    )?;
    vigentes(tx)
}
