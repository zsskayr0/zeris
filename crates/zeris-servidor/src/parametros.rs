//! Parâmetros com vigência `[inicio, fim)` (ADR 0007): valores de extra (D31), VA, VT,
//! adiantamento e marmita (F3). A Direção edita com histórico; nenhum valor anterior é apagado (D18): uma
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
    /// VA por dia, em centavos.
    VaDia,
    /// VT por dia, em centavos.
    VtDia,
    /// Percentual do adiantamento (base 1/10000).
    AdiantamentoPercentual,
    /// Valor da marmita (D30).
    MarmitaValor,
    /// Extra no holerite (D36): adicional sobre a hora, base 1/10000.
    ExtraHoleriteAdicional,
    /// Extra no holerite (D36): divisor de horas do mês.
    ExtraHoleriteDivisor,
    /// Extra no holerite (D36): horas de um extra.
    ExtraHoleriteHoras,
    /// Base do 12x36 no VA/VT (F3, fatia 2): 1 = calendário, 2 = escala. Sem valor inicial.
    #[serde(rename = "base_12x36_estrategia")]
    Base12x36Estrategia,
}

/// Unidade do valor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Unidade {
    /// Centavos.
    Centavos,
    /// Base 1/10000 (6067 = 60,67%).
    Percentual,
    /// Número inteiro (divisor, horas).
    Numero,
    /// Uma das `opcoes` do parâmetro.
    Opcao,
}

/// Valor possível de um parâmetro de unidade `opcao`.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct OpcaoParametro {
    pub valor: i64,
    pub rotulo: String,
}

impl Chave {
    pub const TODAS: [Chave; 13] = [
        Chave::VaDia,
        Chave::VtDia,
        Chave::AdiantamentoPercentual,
        Chave::MarmitaValor,
        Chave::ExtraInternoPorFora,
        Chave::ExtraExternoConhecido,
        Chave::ExtraExternoEmergencia,
        Chave::ExtraTerceirizado,
        Chave::ExtraInternoHoleritePercentual,
        Chave::ExtraHoleriteAdicional,
        Chave::ExtraHoleriteDivisor,
        Chave::ExtraHoleriteHoras,
        Chave::Base12x36Estrategia,
    ];

    pub fn codigo(self) -> &'static str {
        match self {
            Chave::ExtraInternoPorFora => "extra_interno_por_fora",
            Chave::ExtraExternoConhecido => "extra_externo_conhecido",
            Chave::ExtraExternoEmergencia => "extra_externo_emergencia",
            Chave::ExtraTerceirizado => "extra_terceirizado",
            Chave::ExtraInternoHoleritePercentual => "extra_interno_holerite_percentual",
            Chave::VaDia => "va_dia",
            Chave::VtDia => "vt_dia",
            Chave::AdiantamentoPercentual => "adiantamento_percentual",
            Chave::MarmitaValor => "marmita_valor",
            Chave::ExtraHoleriteAdicional => "extra_holerite_adicional",
            Chave::ExtraHoleriteDivisor => "extra_holerite_divisor",
            Chave::ExtraHoleriteHoras => "extra_holerite_horas",
            Chave::Base12x36Estrategia => "base_12x36_estrategia",
        }
    }

    pub fn rotulo(self) -> &'static str {
        match self {
            Chave::ExtraInternoPorFora => "valor do extra interno por fora",
            Chave::ExtraExternoConhecido => "valor do extra externo conhecido",
            Chave::ExtraExternoEmergencia => "valor do extra externo na emergência",
            Chave::ExtraTerceirizado => "valor do extra terceirizado",
            Chave::ExtraInternoHoleritePercentual => "percentual do extra no contracheque",
            Chave::VaDia => "VA por dia",
            Chave::VtDia => "VT por dia",
            Chave::AdiantamentoPercentual => "percentual do adiantamento",
            Chave::MarmitaValor => "valor da marmita",
            Chave::ExtraHoleriteAdicional => "adicional do extra no holerite",
            Chave::ExtraHoleriteDivisor => "divisor de horas do extra no holerite",
            Chave::ExtraHoleriteHoras => "horas do extra no holerite",
            Chave::Base12x36Estrategia => "base do 12x36 no VA/VT",
        }
    }

    pub fn unidade(self) -> Unidade {
        match self {
            Chave::ExtraInternoHoleritePercentual
            | Chave::AdiantamentoPercentual
            | Chave::ExtraHoleriteAdicional => Unidade::Percentual,
            Chave::ExtraHoleriteDivisor | Chave::ExtraHoleriteHoras => Unidade::Numero,
            Chave::Base12x36Estrategia => Unidade::Opcao,
            _ => Unidade::Centavos,
        }
    }

    /// Valores possíveis (unidade `opcao`).
    pub fn opcoes(self) -> Vec<OpcaoParametro> {
        match self {
            Chave::Base12x36Estrategia => vec![
                OpcaoParametro { valor: 1, rotulo: "paridade do calendário (como a planilha)".into() },
                OpcaoParametro { valor: 2, rotulo: "dias reais da escala (pela âncora)".into() },
            ],
            _ => Vec::new(),
        }
    }

    /// Fora de uso: continua no banco e no histórico, mas não aceita valor novo. O extra
    /// interno no holerite passou à regra `extra_holerite_v1` (D36).
    pub fn aposentado(self) -> bool {
        self == Chave::ExtraInternoHoleritePercentual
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
    /// Só na unidade `opcao`.
    pub opcoes: Vec<OpcaoParametro>,
    /// Fora de uso: não aceita valor novo (a tela pode escondê-lo).
    pub aposentado: bool,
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
        opcoes: chave.opcoes(),
        aposentado: chave.aposentado(),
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
    if chave.aposentado() {
        return Err(Erro::InvalidoCodigo {
            codigo: "parametro_aposentado",
            mensagem: format!("o {} não está mais em uso", chave.rotulo()),
        });
    }
    if n.valor < 0 {
        return Err(Erro::Invalido("o valor não pode ser negativo".into()));
    }
    if chave.unidade() == Unidade::Opcao && !chave.opcoes().iter().any(|o| o.valor == n.valor) {
        return Err(Erro::Invalido("escolha uma das opções".into()));
    }
    if chave.unidade() == Unidade::Percentual && n.valor > 100_000 {
        return Err(Erro::Invalido("percentual acima de 1000%".into()));
    }
    if chave.unidade() == Unidade::Numero && !(1..=1_000).contains(&n.valor) {
        return Err(Erro::Invalido("informe um número de 1 a 1000".into()));
    }
    if chave == Chave::AdiantamentoPercentual && n.valor > 10_000 {
        return Err(Erro::Invalido("o adiantamento não passa de 100%".into()));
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

/// Prévia de impacto de um novo valor (F3, fatia 1: só a contagem).
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ImpactoParametro {
    pub chave: Chave,
    pub a_partir_de: String,
    /// Vínculos afetados a partir da data.
    pub vinculos: i64,
    /// Como a contagem foi feita, em uma frase.
    pub criterio: String,
}

/// Quantos vínculos o novo valor alcança a partir de `dia`.
/// - VA, VT, adiantamento: vínculos ativos em `dia` ou depois que recebem o benefício.
/// - Marmita: vínculos não externos ativos em `dia` ou depois. [HIPÓTESE: quem desconta
///   marmita ainda não está registrado; conta quem poderia descontar.]
/// - Extras: vínculos com extra daquela modalidade a partir de `dia`. O valor de um extra já
///   registrado não muda (fica copiado nele).
pub fn impacto(conn: &Connection, chave: Chave, dia: Date) -> Result<ImpactoParametro, Erro> {
    let d = formatar_data(dia);
    let ativo = "v.tipo <> 'externo_extra' AND (v.encerramento IS NULL OR v.encerramento >= ?1)
                 AND (v.encerramento_desconhecido = 0 OR v.ultima_informacao >= ?1)
                 AND NOT EXISTS (SELECT 1 FROM pessoa p WHERE p.id = v.pessoa_id AND p.mesclada_em IS NOT NULL)";
    let elegivel = |coluna: &str| {
        format!(
            "SELECT count(*) FROM vinculo v WHERE {ativo} AND EXISTS (
                SELECT 1 FROM vinculo_elegibilidade e WHERE e.vinculo_id = v.id AND e.{coluna} = 1
                  AND (e.fim IS NULL OR e.fim > ?1))"
        )
    };
    let (sql, criterio) = match chave {
        Chave::VaDia => (elegivel("va"), "vínculos ativos que recebem VA"),
        Chave::Base12x36Estrategia => (
            format!(
                "SELECT count(DISTINCT v.id) FROM vinculo v
                 JOIN vinculo_elegibilidade e ON e.vinculo_id = v.id AND (e.va = 1 OR e.vt = 1)
                  AND e.inicio <= ?1 AND (e.fim IS NULL OR e.fim > ?1)
                 JOIN vinculo_escala s ON s.vinculo_id = v.id AND s.tipo_escala = 'plantao_12x36'
                  AND s.inicio <= ?1 AND (s.fim IS NULL OR s.fim > ?1)
                 WHERE {ativo}"
            ),
            "vínculos 12x36 ativos que recebem VA ou VT",
        ),
        Chave::VtDia => (elegivel("vt"), "vínculos ativos que recebem VT"),
        Chave::AdiantamentoPercentual => {
            (elegivel("adiantamento"), "vínculos ativos que recebem adiantamento")
        }
        Chave::MarmitaValor => {
            (format!("SELECT count(*) FROM vinculo v WHERE {ativo}"), "vínculos ativos (exceto externos)")
        }
        Chave::ExtraHoleriteAdicional | Chave::ExtraHoleriteDivisor | Chave::ExtraHoleriteHoras => (
            "SELECT count(DISTINCT o.vinculo_id) FROM ocorrencia o
             JOIN ocorrencia_extra x ON x.ocorrencia_id = o.id
             WHERE o.excluida_em IS NULL AND o.inicio >= ?1 AND x.modalidade = 'interno_holerite'
               AND NOT EXISTS (SELECT 1 FROM lancamento_ocorrencia lo WHERE lo.ocorrencia_id = o.id AND lo.ativo = 1)"
                .to_string(),
            "vínculos com extra no holerite a pagar a partir da data",
        ),
        c => (
            format!(
                "SELECT count(DISTINCT coalesce(o.vinculo_id, o.fornecedor_id)) FROM ocorrencia o
                 JOIN ocorrencia_extra x ON x.ocorrencia_id = o.id
                 WHERE o.excluida_em IS NULL AND o.inicio >= ?1 AND x.modalidade = '{}'",
                match c {
                    Chave::ExtraInternoPorFora => "interno_por_fora",
                    Chave::ExtraExternoConhecido => "externo_conhecido",
                    Chave::ExtraExternoEmergencia => "externo_emergencia",
                    Chave::ExtraTerceirizado => "terceirizado",
                    _ => "interno_holerite",
                }
            ),
            "beneficiários com extra desta modalidade a partir da data",
        ),
    };
    let vinculos: i64 = conn.query_row(&sql, [&d], |r| r.get(0))?;
    Ok(ImpactoParametro { chave, a_partir_de: d, vinculos, criterio: criterio.to_string() })
}
