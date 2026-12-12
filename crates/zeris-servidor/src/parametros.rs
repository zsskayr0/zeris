//! Parâmetros com vigência `[inicio, fim)` (ADR 0007), antecipados da F3 só para os valores de
//! extra (D31). A Direção edita com histórico; nenhum valor anterior é apagado (D18): uma
//! mudança fecha a linha vigente e abre outra.

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::Date;
use zeris_dominio::ficha::ModalidadeExtra;
use zeris_dominio::formatar_data;

use crate::erro::Erro;
use crate::ficha::auditar;
use crate::pessoas::{data_obrigatoria, opcional};
use crate::relogio;

/// Chave de parâmetro (enum fechado).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Chave {
    ExtraInternoPorFora,
    ExtraExternoConhecido,
    ExtraExternoEmergencia,
    ExtraTerceirizado,
    ExtraInternoHoleritePercentual,
}

/// Unidade do valor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Unidade {
    /// Centavos.
    Centavos,
    /// Base 1/10000 (6067 = 60,67%).
    Percentual,
}

impl Chave {
    pub const TODAS: [Chave; 5] = [
        Chave::ExtraInternoPorFora,
        Chave::ExtraExternoConhecido,
        Chave::ExtraExternoEmergencia,
        Chave::ExtraTerceirizado,
        Chave::ExtraInternoHoleritePercentual,
    ];

    pub fn codigo(self) -> &'static str {
        match self {
            Chave::ExtraInternoPorFora => "extra_interno_por_fora",
            Chave::ExtraExternoConhecido => "extra_externo_conhecido",
            Chave::ExtraExternoEmergencia => "extra_externo_emergencia",
            Chave::ExtraTerceirizado => "extra_terceirizado",
            Chave::ExtraInternoHoleritePercentual => "extra_interno_holerite_percentual",
        }
    }

    pub fn rotulo(self) -> &'static str {
        match self {
            Chave::ExtraInternoPorFora => "valor do extra interno por fora",
            Chave::ExtraExternoConhecido => "valor do extra externo conhecido",
            Chave::ExtraExternoEmergencia => "valor do extra externo na emergência",
            Chave::ExtraTerceirizado => "valor do extra terceirizado",
            Chave::ExtraInternoHoleritePercentual => "percentual do extra no contracheque",
        }
    }

    pub fn unidade(self) -> Unidade {
        match self {
            Chave::ExtraInternoHoleritePercentual => Unidade::Percentual,
            _ => Unidade::Centavos,
        }
    }

    pub fn da_modalidade(m: ModalidadeExtra) -> Chave {
        match m {
            ModalidadeExtra::InternoHolerite => Chave::ExtraInternoHoleritePercentual,
            ModalidadeExtra::InternoPorFora => Chave::ExtraInternoPorFora,
            ModalidadeExtra::ExternoConhecido => Chave::ExtraExternoConhecido,
            ModalidadeExtra::ExternoEmergencia => Chave::ExtraExternoEmergencia,
            ModalidadeExtra::Terceirizado => Chave::ExtraTerceirizado,
        }
    }

    pub fn de_codigo(s: &str) -> Option<Chave> {
        Self::TODAS.into_iter().find(|c| c.codigo() == s)
    }
}

impl std::str::FromStr for Chave {
    type Err = Erro;

    fn from_str(s: &str) -> Result<Self, Erro> {
        Chave::de_codigo(s).ok_or(Erro::NaoEncontrado)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct LinhaParametro {
    pub id: String,
    pub valor: i64,
    pub inicio: String,
    /// Fim exclusivo; nulo = vigente.
    pub fim: Option<String>,
    pub motivo: Option<String>,
    pub criado_em: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ParametroVista {
    pub chave: Chave,
    pub rotulo: String,
    pub unidade: Unidade,
    /// Valor vigente hoje.
    pub vigente: Option<LinhaParametro>,
    /// Todas as linhas, da mais nova para a mais antiga (inclusive futuras).
    pub historico: Vec<LinhaParametro>,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct NovoValorParametro {
    pub valor: i64,
    /// Primeiro dia do novo valor (`YYYY-MM-DD`). Precisa ser depois do início do valor atual.
    pub a_partir_de: String,
    #[serde(default)]
    pub motivo: Option<String>,
}

fn historico(conn: &Connection, chave: Chave) -> Result<Vec<LinhaParametro>, Erro> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, valor, inicio, fim, motivo, criado_em FROM parametro WHERE chave = ?1 ORDER BY inicio DESC",
    )?;
    let linhas = stmt.query_map([chave.codigo()], |r| {
        Ok(LinhaParametro {
            id: r.get(0)?,
            valor: r.get(1)?,
            inicio: r.get(2)?,
            fim: r.get(3)?,
            motivo: r.get(4)?,
            criado_em: r.get(5)?,
        })
    })?;
    Ok(linhas.collect::<Result<_, _>>()?)
}

pub fn um(conn: &Connection, chave: Chave, hoje: Date) -> Result<ParametroVista, Erro> {
    let historico = historico(conn, chave)?;
    let h = formatar_data(hoje);
    let vigente =
        historico.iter().find(|l| l.inicio <= h && l.fim.as_deref().is_none_or(|f| f > h.as_str())).cloned();
    Ok(ParametroVista {
        chave,
        rotulo: chave.rotulo().to_string(),
        unidade: chave.unidade(),
        vigente,
        historico,
    })
}

pub fn listar(conn: &Connection, hoje: Date) -> Result<Vec<ParametroVista>, Erro> {
    Chave::TODAS.into_iter().map(|c| um(conn, c, hoje)).collect()
}

/// Linha vigente na data: `(id, valor)`.
pub fn vigente(conn: &Connection, chave: Chave, dia: Date) -> Result<Option<(String, i64)>, Erro> {
    let d = formatar_data(dia);
    Ok(conn
        .query_row(
            "SELECT id, valor FROM parametro WHERE chave = ?1 AND inicio <= ?2 AND (fim IS NULL OR fim > ?2)",
            params![chave.codigo(), d],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

/// Novo valor a partir de uma data: fecha o vigente (sem apagar) e abre outro.
pub fn alterar(
    tx: &Transaction<'_>,
    usuario_id: &str,
    chave: Chave,
    n: &NovoValorParametro,
) -> Result<(), Erro> {
    if n.valor < 0 {
        return Err(Erro::Invalido("o valor não pode ser negativo".into()));
    }
    if chave.unidade() == Unidade::Percentual && n.valor > 100_000 {
        return Err(Erro::Invalido("percentual acima de 1000%".into()));
    }
    let inicio = formatar_data(data_obrigatoria(&n.a_partir_de, "a partir de")?);
    let motivo = opcional(n.motivo.as_deref(), 300, "motivo")?;
    let ultimo: Option<(String, i64, String)> = tx
        .query_row(
            "SELECT id, valor, inicio FROM parametro WHERE chave = ?1 ORDER BY inicio DESC LIMIT 1",
            [chave.codigo()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    if let Some((_, _, ultimo_inicio)) = &ultimo
        && inicio.as_str() <= ultimo_inicio.as_str()
    {
        return Err(Erro::InvalidoCodigo {
            codigo: "vigencia_anterior",
            mensagem: format!(
                "o novo valor precisa começar depois de {ultimo_inicio}: o histórico não é apagado nem reescrito"
            ),
        });
    }
    if let Some((id, _, _)) = &ultimo {
        tx.execute("UPDATE parametro SET fim = ?2 WHERE id = ?1 AND fim IS NULL", params![id, inicio])?;
    }
    let id = relogio::novo_id();
    tx.execute(
        "INSERT INTO parametro (id, chave, valor, inicio, motivo, criado_em, criado_por)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![id, chave.codigo(), n.valor, inicio, motivo, relogio::agora(), usuario_id],
    )?;
    auditar(
        tx,
        "mudanca",
        "parametro",
        chave.codigo(),
        usuario_id,
        ultimo.map(|(id, valor, inicio)| json!({ "id": id, "valor": valor, "inicio": inicio })),
        Some(json!({ "id": id, "valor": n.valor, "inicio": inicio, "motivo": motivo })),
    )?;
    Ok(())
}
