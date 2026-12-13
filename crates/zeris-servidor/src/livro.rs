//! Livro de pagamentos (F3, fatia 1; ADR 0006): lançamentos só por acréscimo, estorno como
//! lançamento novo que aponta para o original, quitação de extras em lote por PIX (D31) e o
//! extrato por pessoa.
//!
//! O banco garante: nada é alterado nem apagado; um original tem no máximo um estorno; estorno
//! de estorno não existe; um extra só fica ligado a um lançamento ativo (índice parcial).
//!
//! Nada aqui calcula VA, VT, adiantamento nem o extra interno no holerite: o motor é da fatia 2
//! e a base do "dia comum" está pendente (D31).

use std::collections::BTreeMap;

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::Date;
use zeris_dominio::ficha::ModalidadeExtra;
use zeris_dominio::{formatar_data, ler_data};

use crate::erro::Erro;
use crate::exportacao::{Tabela, neutralizar};
use crate::ficha::auditar;
use crate::pessoas::{data_obrigatoria, opcional};
use crate::relogio;

/// Natureza do lançamento.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Natureza {
    CreditoVa,
    CreditoVt,
    Adiantamento,
    ValorDepositado,
    ValeAntecipado,
    /// Pode ser positiva ou negativa.
    DiferencaDeposito,
    /// Sempre negativo no livro.
    DescontoMarmita,
    ExtraHolerite,
    ExtraPorFora,
    PagamentoContratado,
}

impl Natureza {
    const TODAS: [Natureza; 10] = [
        Natureza::CreditoVa,
        Natureza::CreditoVt,
        Natureza::Adiantamento,
        Natureza::ValorDepositado,
        Natureza::ValeAntecipado,
        Natureza::DiferencaDeposito,
        Natureza::DescontoMarmita,
        Natureza::ExtraHolerite,
        Natureza::ExtraPorFora,
        Natureza::PagamentoContratado,
    ];

    pub fn codigo(self) -> &'static str {
        match self {
            Natureza::CreditoVa => "credito_va",
            Natureza::CreditoVt => "credito_vt",
            Natureza::Adiantamento => "adiantamento",
            Natureza::ValorDepositado => "valor_depositado",
            Natureza::ValeAntecipado => "vale_antecipado",
            Natureza::DiferencaDeposito => "diferenca_deposito",
            Natureza::DescontoMarmita => "desconto_marmita",
            Natureza::ExtraHolerite => "extra_holerite",
            Natureza::ExtraPorFora => "extra_por_fora",
            Natureza::PagamentoContratado => "pagamento_contratado",
        }
    }

    pub fn rotulo(self) -> &'static str {
        match self {
            Natureza::CreditoVa => "Crédito de VA",
            Natureza::CreditoVt => "Crédito de VT",
            Natureza::Adiantamento => "Adiantamento",
            Natureza::ValorDepositado => "Valor já depositado",
            Natureza::ValeAntecipado => "Vale antecipado",
            Natureza::DiferencaDeposito => "Diferença de depósito",
            Natureza::DescontoMarmita => "Desconto de marmita",
            Natureza::ExtraHolerite => "Extra em holerite",
            Natureza::ExtraPorFora => "Extra por fora",
            Natureza::PagamentoContratado => "Pagamento a contratado",
        }
    }

    fn de_codigo(s: &str) -> Option<Natureza> {
        Self::TODAS.into_iter().find(|n| n.codigo() == s)
    }
}

/// Meio do lançamento.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Meio {
    Flash,
    Gvbus,
    Holerite,
    Pix,
    Dinheiro,
}

impl Meio {
    const TODOS: [Meio; 5] = [Meio::Flash, Meio::Gvbus, Meio::Holerite, Meio::Pix, Meio::Dinheiro];

    pub fn codigo(self) -> &'static str {
        match self {
            Meio::Flash => "flash",
            Meio::Gvbus => "gvbus",
            Meio::Holerite => "holerite",
            Meio::Pix => "pix",
            Meio::Dinheiro => "dinheiro",
        }
    }

    pub fn rotulo(self) -> &'static str {
        match self {
            Meio::Flash => "Flash",
            Meio::Gvbus => "GVBus",
            Meio::Holerite => "Holerite",
            Meio::Pix => "PIX",
            Meio::Dinheiro => "Dinheiro",
        }
    }

    fn de_codigo(s: &str) -> Option<Meio> {
        Self::TODOS.into_iter().find(|m| m.codigo() == s)
    }
}

// =============================================================================================
// Lançamentos
// =============================================================================================

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct NovoLancamento {
    /// Um dos dois: o vínculo da pessoa ou o fornecedor.
    #[serde(default)]
    pub vinculo_id: Option<String>,
    #[serde(default)]
    pub fornecedor_id: Option<String>,
    pub natureza: Natureza,
    pub meio: Meio,
    /// `YYYY-MM`.
    pub competencia: String,
    /// `YYYY-MM-DD`.
    pub data: String,
    /// Centavos, positivo. O sinal vem da natureza (o desconto de marmita fica negativo). Só a
    /// diferença de depósito aceita valor negativo.
    pub valor_centavos: i64,
    /// Comprovante: documento já enviado (F1, fatia 3).
    #[serde(default)]
    pub documento_id: Option<String>,
    #[serde(default)]
    pub observacao: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct PedidoEstorno {
    /// Motivo (obrigatório); vira a observação do estorno.
    pub motivo: String,
    /// `YYYY-MM-DD`; padrão hoje. A competência é a do original.
    #[serde(default)]
    pub data: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct LancamentoVista {
    pub id: String,
    pub vinculo_id: Option<String>,
    pub fornecedor_id: Option<String>,
    pub natureza: Natureza,
    pub meio: Meio,
    pub competencia: String,
    pub data: String,
    /// Com sinal: crédito positivo, desconto e estorno de crédito negativos.
    pub valor_centavos: i64,
    pub documento_id: Option<String>,
    pub observacao: Option<String>,
    /// Este lançamento é o estorno de outro.
    pub estorno_de: Option<String>,
    /// Este lançamento foi estornado por outro.
    pub estornado_por: Option<String>,
    /// Extras quitados por este lançamento (mesmo depois de estornado).
    pub ocorrencias: Vec<String>,
    pub criado_em: String,
    pub criado_por: Option<String>,
}

fn competencia_valida(c: &str) -> Result<String, Erro> {
    let c = c.trim();
    let ok = c.len() == 7
        && c.as_bytes()[4] == b'-'
        && c[..4].bytes().all(|b| b.is_ascii_digit())
        && c[5..].parse::<u8>().is_ok_and(|m| (1..=12).contains(&m));
    if ok { Ok(c.to_string()) } else { Err(Erro::Invalido("competência inválida (AAAA-MM)".into())) }
}

fn competencia_da_data(d: Date) -> String {
    formatar_data(d)[..7].to_string()
}

fn conferir_documento(conn: &Connection, id: Option<&str>) -> Result<Option<String>, Erro> {
    let Some(id) = id.map(str::trim).filter(|d| !d.is_empty()) else { return Ok(None) };
    conn.query_row(
        "SELECT 1 FROM documento WHERE id = ?1 AND estado IN ('ativo', 'a_classificar')",
        [id],
        |_| Ok(()),
    )
    .optional()?
    .ok_or_else(|| Erro::InvalidoCodigo {
        codigo: "comprovante_inexistente",
        mensagem: "comprovante inexistente ou na lixeira".into(),
    })?;
    Ok(Some(id.to_string()))
}

const SELECT_LANCAMENTO: &str =
    "SELECT l.id, l.vinculo_id, l.fornecedor_id, l.natureza, l.meio, l.competencia, l.data,
        l.valor_centavos, l.documento_id, l.observacao, l.estorno_de,
        (SELECT e.id FROM lancamento e WHERE e.estorno_de = l.id),
        (SELECT group_concat(lo.ocorrencia_id) FROM lancamento_ocorrencia lo WHERE lo.lancamento_id = l.id),
        l.criado_em, u.nome
     FROM lancamento l LEFT JOIN usuario u ON u.id = l.criado_por";

fn de_linha(r: &rusqlite::Row<'_>) -> rusqlite::Result<LancamentoVista> {
    let natureza: String = r.get(3)?;
    let meio: String = r.get(4)?;
    let ocorrencias: Option<String> = r.get(12)?;
    Ok(LancamentoVista {
        id: r.get(0)?,
        vinculo_id: r.get(1)?,
        fornecedor_id: r.get(2)?,
        natureza: Natureza::de_codigo(&natureza).unwrap_or(Natureza::ValorDepositado),
        meio: Meio::de_codigo(&meio).unwrap_or(Meio::Pix),
        competencia: r.get(5)?,
        data: r.get(6)?,
        valor_centavos: r.get(7)?,
        documento_id: r.get(8)?,
        observacao: r.get(9)?,
        estorno_de: r.get(10)?,
        estornado_por: r.get(11)?,
        ocorrencias: ocorrencias
            .map(|s| {
                let mut v: Vec<String> = s.split(',').map(str::to_string).collect();
                v.sort();
                v
            })
            .unwrap_or_default(),
        criado_em: r.get(13)?,
        criado_por: r.get(14)?,
    })
}

pub fn lancamento(conn: &Connection, id: &str) -> Result<LancamentoVista, Erro> {
    conn.query_row(&format!("{SELECT_LANCAMENTO} WHERE l.id = ?1"), [id], de_linha)
        .optional()?
        .ok_or(Erro::NaoEncontrado)
}

struct Gravar<'a> {
    vinculo_id: Option<&'a str>,
    fornecedor_id: Option<&'a str>,
    natureza: Natureza,
    meio: Meio,
    competencia: &'a str,
    data: &'a str,
    valor_centavos: i64,
    documento_id: Option<&'a str>,
    observacao: Option<&'a str>,
    estorno_de: Option<&'a str>,
}

fn gravar(tx: &Transaction<'_>, usuario_id: &str, g: &Gravar<'_>) -> Result<String, Erro> {
    let id = relogio::novo_id();
    tx.execute(
        "INSERT INTO lancamento (id, vinculo_id, fornecedor_id, natureza, meio, competencia, data, valor_centavos,
                                 documento_id, observacao, estorno_de, criado_em, criado_por)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        params![
            id,
            g.vinculo_id,
            g.fornecedor_id,
            g.natureza.codigo(),
            g.meio.codigo(),
            g.competencia,
            g.data,
            g.valor_centavos,
            g.documento_id,
            g.observacao,
            g.estorno_de,
            relogio::agora(),
            usuario_id
        ],
    )?;
    auditar(
        tx,
        "criacao",
        "lancamento",
        &id,
        usuario_id,
        None,
        Some(json!({
            "vinculo_id": g.vinculo_id, "fornecedor_id": g.fornecedor_id, "natureza": g.natureza.codigo(),
            "meio": g.meio.codigo(), "competencia": g.competencia, "data": g.data,
            "valor_centavos": g.valor_centavos, "documento_id": g.documento_id, "observacao": g.observacao,
            "estorno_de": g.estorno_de, "classe": "remuneracao",
        })),
    )?;
    Ok(id)
}

fn conferir_dono(
    conn: &Connection,
    vinculo_id: Option<&str>,
    fornecedor_id: Option<&str>,
) -> Result<(), Erro> {
    match (vinculo_id, fornecedor_id) {
        (Some(v), None) => conn
            .query_row("SELECT 1 FROM vinculo WHERE id = ?1", [v], |_| Ok(()))
            .optional()?
            .ok_or_else(|| Erro::Invalido("vínculo inexistente".into())),
        (None, Some(f)) => conn
            .query_row("SELECT 1 FROM fornecedor WHERE id = ?1", [f], |_| Ok(()))
            .optional()?
            .ok_or_else(|| Erro::Invalido("fornecedor inexistente".into())),
        _ => Err(Erro::Invalido("informe o vínculo ou o fornecedor (um dos dois)".into())),
    }
}

/// Lançamento avulso (só a Direção).
pub fn lancar(tx: &Transaction<'_>, usuario_id: &str, n: &NovoLancamento) -> Result<String, Erro> {
    let vinculo_id = n.vinculo_id.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let fornecedor_id = n.fornecedor_id.as_deref().map(str::trim).filter(|s| !s.is_empty());
    conferir_dono(tx, vinculo_id, fornecedor_id)?;
    let competencia = competencia_valida(&n.competencia)?;
    let data = formatar_data(data_obrigatoria(&n.data, "data")?);
    let valor = match (n.natureza, n.valor_centavos) {
        (_, 0) => return Err(Erro::Invalido("o valor não pode ser zero".into())),
        (Natureza::DiferencaDeposito, v) => v,
        (_, v) if v < 0 => {
            return Err(Erro::Invalido("informe o valor positivo; o sinal vem da natureza".into()));
        }
        (Natureza::DescontoMarmita, v) => -v,
        (_, v) => v,
    };
    let documento_id = conferir_documento(tx, n.documento_id.as_deref())?;
    let observacao = opcional(n.observacao.as_deref(), 500, "observação")?;
    gravar(
        tx,
        usuario_id,
        &Gravar {
            vinculo_id,
            fornecedor_id,
            natureza: n.natureza,
            meio: n.meio,
            competencia: &competencia,
            data: &data,
            valor_centavos: valor,
            documento_id: documento_id.as_deref(),
            observacao: observacao.as_deref(),
            estorno_de: None,
        },
    )
}

/// Estorno: lançamento novo com o valor oposto, na competência do original. Os extras que o
/// original quitava voltam a "a pagar" (trigger da mesma transação).
pub fn estornar(tx: &Transaction<'_>, usuario_id: &str, id: &str, p: &PedidoEstorno) -> Result<String, Erro> {
    let o = lancamento(tx, id)?;
    if o.estorno_de.is_some() {
        return Err(Erro::InvalidoCodigo {
            codigo: "estorno_de_estorno",
            mensagem: "este lançamento já é um estorno e não pode ser estornado".into(),
        });
    }
    if o.estornado_por.is_some() {
        return Err(Erro::ConflitoCodigo {
            codigo: "ja_estornado",
            mensagem: "este lançamento já foi estornado".into(),
        });
    }
    let motivo = opcional(Some(&p.motivo), 500, "motivo")?
        .ok_or_else(|| Erro::Invalido("o estorno exige motivo".into()))?;
    let data = match p.data.as_deref() {
        Some(d) => formatar_data(data_obrigatoria(d, "data")?),
        None => formatar_data(relogio::hoje()),
    };
    gravar(
        tx,
        usuario_id,
        &Gravar {
            vinculo_id: o.vinculo_id.as_deref(),
            fornecedor_id: o.fornecedor_id.as_deref(),
            natureza: o.natureza,
            meio: o.meio,
            competencia: &o.competencia,
            data: &data,
            valor_centavos: -o.valor_centavos,
            documento_id: None,
            observacao: Some(&motivo),
            estorno_de: Some(id),
        },
    )
}

// =============================================================================================
// Extras e avulsos
// =============================================================================================

/// Situação do extra no livro.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SituacaoExtra {
    /// Sem lançamento.
    APagar,
    /// Interno no contracheque: pago no holerite; sem valor nesta fatia (base do "dia comum"
    /// pendente, D31).
    APagarHolerite,
    /// Com lançamento ativo.
    Pago,
    /// Pago fora do livro: importado do Sentinela com "Pago" = 1, ou marcado como pago na
    /// ocorrência antes do livro existir.
    PagoLegado,
}

/// Aba da lista.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AbaExtras {
    /// `a_pagar` e `a_pagar_holerite`.
    #[default]
    APagar,
    /// `pago` e `pago_legado`.
    Pagos,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum TipoBeneficiario {
    Pessoa,
    Fornecedor,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Beneficiario {
    pub tipo: TipoBeneficiario,
    /// Id da pessoa ou do fornecedor.
    pub id: String,
    pub nome: String,
    /// Chave PIX da pessoa (o fornecedor não tem).
    pub pix_chave: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct PagamentoExtra {
    pub lancamento_id: String,
    pub data: String,
    /// Valor deste extra dentro do lançamento.
    pub valor_centavos: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ExtraLinha {
    pub ocorrencia_id: String,
    pub data: String,
    pub vinculo_id: Option<String>,
    pub fornecedor_id: Option<String>,
    /// Nulo no extra importado sem modalidade.
    pub modalidade: Option<ModalidadeExtra>,
    pub situacao: SituacaoExtra,
    /// Valor gravado no extra (o padrão do parâmetro vigente na data, ou o informado com
    /// motivo). Nulo no interno no contracheque e no importado sem valor.
    pub valor_sugerido_centavos: Option<i64>,
    /// Só no interno no contracheque (base 1/10000).
    pub percentual: Option<i64>,
    /// Com lançamento ativo.
    pub pagamento: Option<PagamentoExtra>,
    /// Pago fora do livro: o dia, se conhecido.
    pub pago_em: Option<String>,
    pub observacao: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct GrupoExtras {
    pub beneficiario: Beneficiario,
    /// Soma dos valores conhecidos (sugeridos em "A pagar"; pagos em "Pagos").
    pub total_centavos: i64,
    /// Da data mais antiga para a mais nova.
    pub extras: Vec<ExtraLinha>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ListaExtras {
    pub aba: AbaExtras,
    /// Próximo dia 5 ou 20 a partir de hoje (D31); sempre editável.
    pub data_sugerida: String,
    /// Por nome do beneficiário.
    pub grupos: Vec<GrupoExtras>,
}

/// Próximo dia 5 ou 20, a partir de `hoje` (inclusive).
pub fn proximo_dia_de_pagamento(hoje: Date) -> Date {
    use time::Month;
    let (a, m, d) = (hoje.year(), hoje.month(), hoje.day());
    let dia = |a: i32, m: Month, d: u8| Date::from_calendar_date(a, m, d).unwrap_or(hoje);
    if d <= 5 {
        dia(a, m, 5)
    } else if d <= 20 {
        dia(a, m, 20)
    } else if m == Month::December {
        dia(a + 1, Month::January, 5)
    } else {
        dia(a, m.next(), 5)
    }
}

struct ExtraBd {
    linha: ExtraLinha,
    beneficiario: Beneficiario,
}

fn extras(
    conn: &Connection,
    filtro_ids: Option<&[String]>,
    de: Option<&str>,
    ate: Option<&str>,
) -> Result<Vec<ExtraBd>, Erro> {
    let mut stmt = conn.prepare_cached(
        "SELECT o.id, o.inicio, o.vinculo_id, o.fornecedor_id, x.modalidade, x.valor_centavos, x.percentual,
                x.pagamento, x.pago_em, lg.pago,
                lo.lancamento_id, l.data, lo.valor_centavos,
                p.id, p.nome, p.apelido, p.pix_chave, f.nome, o.observacao
         FROM ocorrencia o
         JOIN ocorrencia_tipo t ON t.id = o.tipo_id AND t.efeito = 'extra'
         LEFT JOIN ocorrencia_extra x ON x.ocorrencia_id = o.id
         LEFT JOIN ocorrencia_legado lg ON lg.ocorrencia_id = o.id
         LEFT JOIN lancamento_ocorrencia lo ON lo.ocorrencia_id = o.id AND lo.ativo = 1
         LEFT JOIN lancamento l ON l.id = lo.lancamento_id
         LEFT JOIN vinculo v ON v.id = o.vinculo_id
         LEFT JOIN pessoa p ON p.id = v.pessoa_id
         LEFT JOIN fornecedor f ON f.id = o.fornecedor_id
         WHERE o.excluida_em IS NULL AND (?1 IS NULL OR o.inicio >= ?1) AND (?2 IS NULL OR o.inicio <= ?2)
         ORDER BY o.inicio, o.id",
    )?;
    type Bruto = (
        (String, String, Option<String>, Option<String>, Option<String>, Option<i64>, Option<i64>),
        (Option<String>, Option<String>, Option<i64>),
        (Option<String>, Option<String>, Option<i64>),
        (Option<String>, Option<String>, Option<String>, Option<String>, Option<String>, Option<String>),
    );
    let brutos: Vec<Bruto> = stmt
        .query_map(params![de, ate], |r| {
            Ok((
                (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?),
                (r.get(7)?, r.get(8)?, r.get(9)?),
                (r.get(10)?, r.get(11)?, r.get(12)?),
                (r.get(13)?, r.get(14)?, r.get(15)?, r.get(16)?, r.get(17)?, r.get(18)?),
            ))
        })?
        .collect::<Result<_, _>>()?;
    let mut saida = Vec::new();
    for (
        (id, data, vinculo_id, fornecedor_id, modalidade, valor, percentual),
        (pagamento, pago_em, legado_pago),
        (lanc_id, lanc_data, lanc_valor),
        (pessoa_id, nome, apelido, pix, fornecedor_nome, observacao),
    ) in brutos
    {
        if let Some(ids) = filtro_ids
            && !ids.contains(&id)
        {
            continue;
        }
        let modalidade = modalidade.as_deref().and_then(ModalidadeExtra::de_codigo);
        let pagamento_livro = match (lanc_id, lanc_data, lanc_valor) {
            (Some(lancamento_id), Some(data), Some(valor_centavos)) => {
                Some(PagamentoExtra { lancamento_id, data, valor_centavos })
            }
            _ => None,
        };
        let situacao = if pagamento_livro.is_some() {
            SituacaoExtra::Pago
        } else if modalidade == Some(ModalidadeExtra::InternoHolerite) {
            SituacaoExtra::APagarHolerite
        } else if legado_pago == Some(1) || pagamento.as_deref() == Some("pago") {
            SituacaoExtra::PagoLegado
        } else {
            SituacaoExtra::APagar
        };
        // O terceirizado é pago à empresa; os demais, à pessoa.
        let beneficiario = match (&fornecedor_id, &pessoa_id) {
            (Some(f), _) if modalidade == Some(ModalidadeExtra::Terceirizado) || pessoa_id.is_none() => {
                Beneficiario {
                    tipo: TipoBeneficiario::Fornecedor,
                    id: f.clone(),
                    nome: fornecedor_nome.clone().unwrap_or_default(),
                    pix_chave: None,
                }
            }
            (_, Some(p)) => Beneficiario {
                tipo: TipoBeneficiario::Pessoa,
                id: p.clone(),
                nome: apelido.clone().filter(|a| !a.trim().is_empty()).or(nome.clone()).unwrap_or_default(),
                pix_chave: pix.clone(),
            },
            _ => continue,
        };
        saida.push(ExtraBd {
            linha: ExtraLinha {
                ocorrencia_id: id,
                data,
                vinculo_id,
                fornecedor_id,
                modalidade,
                situacao,
                valor_sugerido_centavos: valor
                    .filter(|_| modalidade != Some(ModalidadeExtra::InternoHolerite)),
                percentual,
                pagamento: pagamento_livro,
                pago_em: pago_em.filter(|_| situacao == SituacaoExtra::PagoLegado),
                observacao,
            },
            beneficiario,
        });
    }
    Ok(saida)
}

/// Lista de extras de uma aba, por beneficiário. `ver_pix`: só quem vê a classe bancária.
pub fn listar_extras(
    conn: &Connection,
    aba: AbaExtras,
    de: Option<Date>,
    ate: Option<Date>,
    ver_pix: bool,
    hoje: Date,
) -> Result<ListaExtras, Erro> {
    let de = de.map(formatar_data);
    let ate = ate.map(formatar_data);
    let mut grupos: BTreeMap<(String, Beneficiario), Vec<ExtraLinha>> = BTreeMap::new();
    for e in extras(conn, None, de.as_deref(), ate.as_deref())? {
        let entra = match aba {
            AbaExtras::APagar => {
                matches!(e.linha.situacao, SituacaoExtra::APagar | SituacaoExtra::APagarHolerite)
            }
            AbaExtras::Pagos => matches!(e.linha.situacao, SituacaoExtra::Pago | SituacaoExtra::PagoLegado),
        };
        if !entra {
            continue;
        }
        let mut b = e.beneficiario;
        if !ver_pix {
            b.pix_chave = None;
        }
        grupos.entry((crate::pessoas::normalizar_busca(&b.nome), b)).or_default().push(e.linha);
    }
    let grupos = grupos
        .into_iter()
        .map(|((_, beneficiario), extras)| GrupoExtras {
            total_centavos: extras
                .iter()
                .map(|x| {
                    x.pagamento.as_ref().map(|p| p.valor_centavos).or(x.valor_sugerido_centavos).unwrap_or(0)
                })
                .sum(),
            beneficiario,
            extras,
        })
        .collect();
    Ok(ListaExtras { aba, data_sugerida: formatar_data(proximo_dia_de_pagamento(hoje)), grupos })
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct ItemQuitacao {
    pub ocorrencia_id: String,
    /// Centavos. Ausente = o valor gravado no extra. Diferente dele exige `motivo`.
    #[serde(default)]
    pub valor_centavos: Option<i64>,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct PedidoQuitacao {
    /// Extras do mesmo beneficiário.
    pub itens: Vec<ItemQuitacao>,
    /// Dia do PIX (`YYYY-MM-DD`).
    pub data: String,
    /// `YYYY-MM`; padrão a competência da data do PIX.
    #[serde(default)]
    pub competencia: Option<String>,
    #[serde(default)]
    pub documento_id: Option<String>,
    #[serde(default)]
    pub observacao: Option<String>,
    /// Obrigatório quando algum valor difere do gravado no extra.
    #[serde(default)]
    pub motivo: Option<String>,
}

/// Quita vários extras do mesmo beneficiário com um lançamento PIX (natureza `extra_por_fora`).
pub fn quitar(tx: &Transaction<'_>, usuario_id: &str, p: &PedidoQuitacao) -> Result<String, Erro> {
    if p.itens.is_empty() {
        return Err(Erro::Invalido("escolha ao menos um extra".into()));
    }
    let mut ids: Vec<String> = p.itens.iter().map(|i| i.ocorrencia_id.trim().to_string()).collect();
    ids.sort();
    ids.dedup();
    if ids.len() != p.itens.len() {
        return Err(Erro::Invalido("o mesmo extra apareceu duas vezes".into()));
    }
    let achados = extras(tx, Some(&ids), None, None)?;
    if achados.len() != ids.len() {
        return Err(Erro::InvalidoCodigo {
            codigo: "extra_inexistente",
            mensagem: "extra inexistente ou excluído".into(),
        });
    }
    let primeiro = &achados[0];
    if achados.iter().any(|e| {
        e.beneficiario.tipo != primeiro.beneficiario.tipo || e.beneficiario.id != primeiro.beneficiario.id
    }) {
        return Err(Erro::InvalidoCodigo {
            codigo: "beneficiarios_diferentes",
            mensagem: "um PIX quita extras de um só beneficiário".into(),
        });
    }
    let (vinculo_id, fornecedor_id) = match primeiro.beneficiario.tipo {
        TipoBeneficiario::Fornecedor => (None, Some(primeiro.beneficiario.id.clone())),
        TipoBeneficiario::Pessoa => {
            let v = primeiro.linha.vinculo_id.clone();
            if achados.iter().any(|e| e.linha.vinculo_id != v) {
                return Err(Erro::InvalidoCodigo {
                    codigo: "beneficiarios_diferentes",
                    mensagem: "os extras são de vínculos diferentes da pessoa; pague cada vínculo à parte"
                        .into(),
                });
            }
            (v, None)
        }
    };
    let motivo = opcional(p.motivo.as_deref(), 300, "motivo")?;
    let mut valores = Vec::with_capacity(achados.len());
    for e in &achados {
        let l = &e.linha;
        match l.situacao {
            SituacaoExtra::APagar => {}
            SituacaoExtra::APagarHolerite => {
                return Err(Erro::InvalidoCodigo {
                    codigo: "extra_no_holerite",
                    mensagem: format!("o extra de {} é pago no holerite", data_br(&l.data)),
                });
            }
            SituacaoExtra::Pago | SituacaoExtra::PagoLegado => {
                return Err(Erro::ConflitoCodigo {
                    codigo: "extra_ja_pago",
                    mensagem: format!("o extra de {} já está pago", data_br(&l.data)),
                });
            }
        }
        let informado =
            p.itens.iter().find(|i| i.ocorrencia_id.trim() == l.ocorrencia_id).and_then(|i| i.valor_centavos);
        let valor = match (informado, l.valor_sugerido_centavos) {
            (Some(v), _) if v <= 0 => {
                return Err(Erro::Invalido("o valor do extra precisa ser positivo".into()));
            }
            (Some(v), sugerido) => {
                if sugerido != Some(v) && motivo.is_none() {
                    return Err(Erro::InvalidoCodigo {
                        codigo: "motivo_obrigatorio",
                        mensagem: "o valor difere do registrado no extra: informe o motivo".into(),
                    });
                }
                v
            }
            (None, Some(v)) if v > 0 => v,
            (None, _) => {
                return Err(Erro::InvalidoCodigo {
                    codigo: "valor_obrigatorio",
                    mensagem: format!(
                        "o extra de {} não tem valor registrado: informe o valor",
                        data_br(&l.data)
                    ),
                });
            }
        };
        valores.push((l.ocorrencia_id.clone(), valor));
    }
    let dia = data_obrigatoria(&p.data, "data do PIX")?;
    let competencia = match p.competencia.as_deref() {
        Some(c) => competencia_valida(c)?,
        None => competencia_da_data(dia),
    };
    let documento_id = conferir_documento(tx, p.documento_id.as_deref())?;
    let observacao = match (opcional(p.observacao.as_deref(), 500, "observação")?, &motivo) {
        (Some(o), Some(m)) => Some(format!("{o} — {m}")),
        (o, m) => o.or(m.clone()),
    };
    let total: i64 = valores.iter().map(|(_, v)| v).sum();
    let data = formatar_data(dia);
    let id = gravar(
        tx,
        usuario_id,
        &Gravar {
            vinculo_id: vinculo_id.as_deref(),
            fornecedor_id: fornecedor_id.as_deref(),
            natureza: Natureza::ExtraPorFora,
            meio: Meio::Pix,
            competencia: &competencia,
            data: &data,
            valor_centavos: total,
            documento_id: documento_id.as_deref(),
            observacao: observacao.as_deref(),
            estorno_de: None,
        },
    )?;
    for (ocorrencia_id, valor) in &valores {
        let r = tx.execute(
            "INSERT INTO lancamento_ocorrencia (lancamento_id, ocorrencia_id, valor_centavos) VALUES (?1, ?2, ?3)",
            params![id, ocorrencia_id, valor],
        );
        if let Err(rusqlite::Error::SqliteFailure(e, _)) = &r
            && e.code == rusqlite::ErrorCode::ConstraintViolation
        {
            return Err(Erro::ConflitoCodigo {
                codigo: "extra_ja_pago",
                mensagem: "um dos extras já está pago".into(),
            });
        }
        r?;
    }
    Ok(id)
}

fn data_br(d: &str) -> String {
    ler_data(d).map(zeris_dominio::vigencia::br).unwrap_or_else(|_| d.to_string())
}

// =============================================================================================
// Extrato
// =============================================================================================

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CompetenciaExtrato {
    pub competencia: String,
    /// Soma da competência (estornos anulam os originais).
    pub total_centavos: i64,
    /// Por data e criação.
    pub lancamentos: Vec<LancamentoVista>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Extrato {
    pub pessoa_id: String,
    pub nome: String,
    /// Da competência mais nova para a mais antiga.
    pub competencias: Vec<CompetenciaExtrato>,
}

pub fn extrato(
    conn: &Connection,
    pessoa_id: &str,
    de: Option<&str>,
    ate: Option<&str>,
) -> Result<Extrato, Erro> {
    let nome: String = conn
        .query_row("SELECT nome FROM pessoa WHERE id = ?1", [pessoa_id], |r| r.get(0))
        .optional()?
        .ok_or(Erro::NaoEncontrado)?;
    let de = de.map(competencia_valida).transpose()?;
    let ate = ate.map(competencia_valida).transpose()?;
    let mut stmt = conn.prepare_cached(&format!(
        "{SELECT_LANCAMENTO} JOIN vinculo v ON v.id = l.vinculo_id
         WHERE v.pessoa_id = ?1 AND (?2 IS NULL OR l.competencia >= ?2) AND (?3 IS NULL OR l.competencia <= ?3)
         ORDER BY l.competencia DESC, l.data, l.criado_em, l.id"
    ))?;
    let linhas: Vec<LancamentoVista> =
        stmt.query_map(params![pessoa_id, de, ate], de_linha)?.collect::<Result<_, _>>()?;
    let mut competencias: Vec<CompetenciaExtrato> = Vec::new();
    for l in linhas {
        match competencias.last_mut() {
            Some(c) if c.competencia == l.competencia => {
                c.total_centavos += l.valor_centavos;
                c.lancamentos.push(l);
            }
            _ => competencias.push(CompetenciaExtrato {
                competencia: l.competencia.clone(),
                total_centavos: l.valor_centavos,
                lancamentos: vec![l],
            }),
        }
    }
    Ok(Extrato { pessoa_id: pessoa_id.to_string(), nome, competencias })
}

fn reais(centavos: i64) -> String {
    let sinal = if centavos < 0 { "-" } else { "" };
    let c = centavos.unsigned_abs();
    format!("{sinal}{},{:02}", c / 100, c % 100)
}

/// Tabela do extrato para CSV/XLSX, com fórmulas neutralizadas.
pub fn tabela_extrato(e: &Extrato) -> Tabela {
    let titulos = ["Competência", "Data", "Natureza", "Meio", "Valor (R$)", "Situação", "Observação"]
        .map(String::from)
        .to_vec();
    let mut linhas = Vec::new();
    for c in &e.competencias {
        for l in &c.lancamentos {
            let situacao = match (&l.estorno_de, &l.estornado_por) {
                (Some(_), _) => "Estorno",
                (None, Some(_)) => "Estornado",
                _ => "",
            };
            linhas.push(
                [
                    l.competencia.clone(),
                    data_br(&l.data),
                    l.natureza.rotulo().to_string(),
                    l.meio.rotulo().to_string(),
                    String::new(),
                    situacao.to_string(),
                    l.observacao.clone().unwrap_or_default(),
                ]
                .iter()
                .map(|s| neutralizar(s))
                .enumerate()
                // O valor é gerado aqui (só dígitos, vírgula e sinal): sai como número, sem aspas.
                .map(|(i, s)| if i == 4 { reais(l.valor_centavos) } else { s })
                .collect(),
            );
        }
    }
    Tabela { titulos, linhas }
}

/// Registro de acesso à classe `remuneracao` (ADR 0013): leitura do livro ou exportação.
pub fn registrar_acesso(
    tx: &Transaction<'_>,
    usuario_id: &str,
    tipo: &str,
    alvo: serde_json::Value,
) -> Result<(), Erro> {
    tx.execute(
        "INSERT INTO acesso_sensivel (ocorrido_em, usuario_id, classe, tipo, alvo) VALUES (?1, ?2, 'remuneracao', ?3, ?4)",
        params![relogio::agora(), usuario_id, tipo, alvo.to_string()],
    )?;
    Ok(())
}

#[cfg(test)]
mod testes {
    use time::macros::date;

    use super::*;

    #[test]
    fn dia_de_pagamento_e_5_ou_20() {
        assert_eq!(proximo_dia_de_pagamento(date!(2026 - 12 - 03)), date!(2026 - 12 - 05));
        assert_eq!(proximo_dia_de_pagamento(date!(2026 - 12 - 05)), date!(2026 - 12 - 05));
        assert_eq!(proximo_dia_de_pagamento(date!(2026 - 12 - 12)), date!(2026 - 12 - 20));
        assert_eq!(proximo_dia_de_pagamento(date!(2026 - 12 - 21)), date!(2027 - 01 - 05));
    }

    #[test]
    fn valor_em_reais_e_neutralizacao_do_negativo() {
        assert_eq!(reais(-15000), "-150,00");
        assert_eq!(reais(5), "0,05");
        assert!(competencia_valida("2026-13").is_err());
        assert_eq!(competencia_valida("2026-12").unwrap(), "2026-12");
    }
}
