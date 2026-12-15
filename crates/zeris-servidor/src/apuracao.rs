//! Apuração de VA, VT e adiantamento (F3, fatia 2; ADR 0006): o previsto por vínculo ×
//! competência × rubrica, em rascunho, com a memória de cálculo ("Como chegou a este valor").
//!
//! - Referência das vigências: o dia 1º da competência (D30).
//! - Base de M; faltas, atestados, extras e trocas sem retorno (D45) de M−1 (D15). Só os dias de falta/atestado que caem na
//!   base de M−1 descontam [HIPÓTESE].
//! - Admissão ou desligamento no mês: nada é calculado; fica a pendência (sem proporcionalidade).
//! - Recalcular preserva os ajustes e marca `base_mudou` quando o valor calculado mudou.

use std::collections::{BTreeMap, HashSet};

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::Date;
use zeris_dominio::beneficios::{self, Ancora, Escala, RegraBase, Resultado, SemBase};
use zeris_dominio::calendario::Competencia;
use zeris_dominio::{Vigencia, formatar_data, ler_data};

use crate::concessoes::{Concessao, TipoConcessao};
use crate::erro::Erro;
use crate::exportacao::{Tabela, neutralizar};
use crate::ficha::auditar;
use crate::livro::reais;
use crate::parametros::{self, Chave};
use crate::pessoas::opcional;
use crate::relogio;

/// Rubrica apurada.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, utoipa::ToSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Rubrica {
    Va,
    Vt,
    Adiantamento,
}

impl Rubrica {
    pub const TODAS: [Rubrica; 3] = [Rubrica::Va, Rubrica::Vt, Rubrica::Adiantamento];

    pub fn codigo(self) -> &'static str {
        match self {
            Rubrica::Va => "va",
            Rubrica::Vt => "vt",
            Rubrica::Adiantamento => "adiantamento",
        }
    }

    pub(crate) fn de_codigo(s: &str) -> Option<Self> {
        Self::TODAS.into_iter().find(|r| r.codigo() == s)
    }

    fn regra(self) -> &'static str {
        match self {
            Rubrica::Va => beneficios::REGRA_VA,
            Rubrica::Vt => beneficios::REGRA_VT,
            Rubrica::Adiantamento => beneficios::REGRA_ADIANTAMENTO,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Memória de cálculo
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct FeriadoMemoria {
    pub data: String,
    pub nome: String,
}

/// Base de dias de uma competência.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct BaseMemoria {
    pub competencia: String,
    pub regra: RegraBase,
    /// Rótulo legível da regra ("dias úteis (segunda a sexta, menos feriados)").
    #[serde(default)]
    pub regra_rotulo: String,
    pub dias: i64,
    pub datas: Vec<String>,
    /// `expediente_5x2` ou `plantao_12x36`.
    pub escala: String,
    /// Código da equipe (12x36).
    pub equipe: Option<String>,
    /// Âncora usada (12x36): o dia de plantão e desde quando vale.
    pub ancora: Option<String>,
    pub ancora_desde: Option<String>,
    /// Feriados do mês (5x2).
    pub feriados: Vec<FeriadoMemoria>,
}

/// Efeito de uma ocorrência na conta.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum EfeitoNaConta {
    /// Extra de M−1: soma um dia.
    Soma,
    /// Falta ou atestado de M−1: desconta os dias que caem na base.
    Desconta,
    /// Considerada e sem efeito (fora da base, ou falta parcial, que não desconta: D39).
    Ignorada,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct OcorrenciaConsiderada {
    pub id: String,
    /// Nome do tipo ("Falta", "Atestado"...).
    pub tipo: String,
    pub efeito_tipo: String,
    pub inicio: String,
    pub fim: String,
    /// Competência da ocorrência (M−1).
    pub mes: String,
    pub efeito: EfeitoNaConta,
    pub dias: i64,
    pub datas: Vec<String>,
    pub observacao: Option<String>,
}

/// Papel do lançamento na conta.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PapelLancamento {
    /// Já creditado: abate do resultado.
    Creditado,
    /// Desconto de marmita: entra na diferença do VA.
    Marmita,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct LancamentoConsiderado {
    pub id: String,
    pub natureza: String,
    pub meio: String,
    pub data: String,
    pub competencia: String,
    /// Com o sinal do livro.
    pub valor_centavos: i64,
    pub papel: PapelLancamento,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ParametroCopiado {
    pub chave: String,
    pub rotulo: String,
    pub valor: i64,
    /// Id da linha de vigência.
    pub parametro_id: String,
    pub desde: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct SalarioMemoria {
    pub valor_centavos: i64,
    /// `individual` (exceção do vínculo) ou `cargo`.
    pub origem: String,
    pub cargo: Option<String>,
}

/// Uma linha da conta, para o "Como chegou".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct LinhaConta {
    pub rotulo: String,
    /// A conta por extenso ("R$ 20,00 × 22 dias").
    pub conta: String,
    pub valor_centavos: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default)]
pub struct MemoriaCalculo {
    pub regra: String,
    /// Data de referência das vigências (dia 1º, D30).
    pub referencia: String,
    /// Base de M (VA/VT).
    pub base: Option<BaseMemoria>,
    /// Base de M−1, onde caem as faltas e atestados.
    pub base_anterior: Option<BaseMemoria>,
    pub ocorrencias: Vec<OcorrenciaConsiderada>,
    pub lancamentos: Vec<LancamentoConsiderado>,
    pub parametros: Vec<ParametroCopiado>,
    pub salario: Option<SalarioMemoria>,
    pub linhas: Vec<LinhaConta>,
    pub resultado: Option<Resultado>,
    /// Observações que não impedem o cálculo.
    pub avisos: Vec<String>,
    /// Diferenças de competências aprovadas levadas para esta (deriva resolvida com "levar para
    /// o próximo mês"); já somadas ao valor.
    pub levados: Vec<DiferencaLevada>,
    #[serde(default)]
    pub concessoes: Vec<ConcessaoAplicada>,
    /// O que o cálculo daria sem os perdões e os dias concedidos (nulo quando não há nenhum).
    #[serde(default)]
    pub sem_concessoes: Option<i64>,
}

/// Diferença de uma competência aprovada levada para a seguinte.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DiferencaLevada {
    /// Id da resolução da deriva.
    pub id: String,
    /// Competência de origem.
    pub competencia: String,
    /// Versão aprovada de origem.
    pub versao: i64,
    pub diferenca_centavos: i64,
}

// ---------------------------------------------------------------------------------------------
// Vistas
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AjusteItem {
    /// Diferença sobre o calculado (no item com pendência, é o valor manual).
    pub valor_centavos: i64,
    pub motivo: String,
    pub autor: Option<String>,
    pub em: String,
    /// Veio de uma concessão de valor final (D46): é este valor que se mantém no recálculo.
    #[serde(default)]
    pub valor_concedido: Option<i64>,
}

/// Uma concessão que mexeu neste item (D46).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ConcessaoAplicada {
    pub id: String,
    pub tipo: TipoConcessao,
    pub texto: String,
    pub motivo: String,
    pub por: String,
    pub em: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ItemApuracao {
    pub id: String,
    pub vinculo_id: String,
    pub competencia: String,
    pub rubrica: Rubrica,
    pub regra: String,
    /// Nulo com pendência.
    pub valor_calculado: Option<i64>,
    pub ajuste: Option<AjusteItem>,
    /// Selo "Ajustado": há ajuste ou concessão. O calculado é `memoria.sem_concessoes`, ou,
    /// sem ele, `valor_calculado`.
    #[serde(default)]
    pub ajustado: bool,
    /// Calculado + ajuste; nulo sem os dois.
    pub valor_final: Option<i64>,
    /// O que impede o cálculo automático ("admissão no mês: revisar"...).
    pub pendencias: Vec<String>,
    /// Recalcular mudou o valor calculado de um item com ajuste: revisar o ajuste.
    pub base_mudou: bool,
    /// O valor digitado passou a ser calculável (ou o contrário): o valor final foi mantido, como
    /// ajuste, e precisa de revisão antes de aprovar.
    #[serde(default)]
    pub manual_convertido: bool,
    /// Para o ajuste (409 `item_alterado` se mudou).
    pub versao: i64,
    pub memoria: MemoriaCalculo,
    pub calculado_em: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct LinhaApuracao {
    pub vinculo_id: String,
    pub pessoa_id: String,
    pub nome: String,
    pub matricula: Option<i64>,
    pub va: Option<ItemApuracao>,
    pub vt: Option<ItemApuracao>,
    pub adiantamento: Option<ItemApuracao>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, utoipa::ToSchema)]
pub struct TotaisApuracao {
    pub va_centavos: i64,
    pub vt_centavos: i64,
    pub adiantamento_centavos: i64,
    /// Itens com pendência e sem valor manual.
    pub pendentes: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Apuracao {
    pub competencia: String,
    /// Último cálculo.
    pub calculado_em: Option<String>,
    /// Por nome.
    pub linhas: Vec<LinhaApuracao>,
    /// Soma dos valores finais.
    pub totais: TotaisApuracao,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ItemRemovido {
    pub vinculo_id: String,
    pub rubrica: Rubrica,
    /// Tinha ajuste manual (perdido com o item).
    pub tinha_ajuste: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ResultadoCalculo {
    pub novos: i64,
    pub atualizados: i64,
    /// Itens com ajuste cujo valor calculado mudou.
    pub base_mudou: Vec<String>,
    /// Itens que deixaram de valer (não recebe mais, vínculo fora do mês).
    pub removidos: Vec<ItemRemovido>,
    pub apuracao: Apuracao,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct PedidoAjuste {
    /// Centavos sobre o calculado (no item com pendência, o valor manual). `null` remove o
    /// ajuste.
    pub valor_centavos: Option<i64>,
    /// Obrigatório ao ajustar.
    #[serde(default)]
    pub motivo: Option<String>,
    /// `versao` do item lida na tela.
    pub versao: i64,
}

// ---------------------------------------------------------------------------------------------
// Leitura dos dados
// ---------------------------------------------------------------------------------------------

pub fn competencia(s: &str) -> Result<Competencia, Erro> {
    s.parse::<Competencia>().map_err(|_| Erro::Invalido("competência inválida (AAAA-MM)".into()))
}

fn data(s: &str) -> Result<Date, Erro> {
    ler_data(s).map_err(|e| Erro::interno(e.to_string()))
}

struct VinculoApurado {
    id: String,
    inicio: Option<String>,
    encerramento: Option<String>,
    encerramento_desconhecido: bool,
}

fn vinculos(conn: &Connection, c: Competencia) -> Result<Vec<VinculoApurado>, Erro> {
    let ini = formatar_data(c.primeiro_dia());
    let fim = formatar_data(c.fim_exclusivo());
    let nao_afastado = crate::ocorrencias::nao_afastado_o_periodo("?1", "date(?2, '-1 day')");
    let mut stmt = conn.prepare(&format!(
        "SELECT v.id, v.pessoa_id, coalesce(nullif(trim(p.apelido), ''), p.nome), v.matricula, v.inicio,
                v.encerramento, v.encerramento_desconhecido
         FROM vinculo v JOIN pessoa p ON p.id = v.pessoa_id
         WHERE v.tipo <> 'externo_extra' AND p.mesclada_em IS NULL
           AND v.inicio IS NOT NULL AND v.inicio < ?2 AND (v.encerramento IS NULL OR v.encerramento >= ?1)
           AND (v.encerramento_desconhecido = 0 OR v.ultima_informacao >= ?1)
           AND (v.tipo <> 'clt' OR EXISTS (SELECT 1 FROM vinculo_escala s
                 WHERE s.vinculo_id = v.id AND s.inicio < ?2 AND (s.fim IS NULL OR s.fim > ?1)))
           AND {nao_afastado}
         ORDER BY 3 COLLATE NOCASE, v.id"
    ))?;
    let v = stmt
        .query_map(params![ini, fim], |r| {
            Ok(VinculoApurado {
                id: r.get(0)?,
                inicio: r.get(4)?,
                encerramento: r.get(5)?,
                encerramento_desconhecido: r.get::<_, i64>(6)? == 1,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(v)
}

struct Elegivel {
    va: bool,
    vt: bool,
    adiantamento: bool,
}

fn elegibilidade(conn: &Connection, vinculo_id: &str, dia: &str) -> Result<Option<Elegivel>, Erro> {
    Ok(conn
        .query_row(
            "SELECT va, vt, adiantamento FROM vinculo_elegibilidade
              WHERE vinculo_id = ?1 AND inicio <= ?2 AND (fim IS NULL OR fim > ?2)",
            params![vinculo_id, dia],
            |r| {
                Ok(Elegivel {
                    va: r.get::<_, i64>(0)? == 1,
                    vt: r.get::<_, i64>(1)? == 1,
                    adiantamento: r.get::<_, i64>(2)? == 1,
                })
            },
        )
        .optional()?)
}

struct EscalaVinculo {
    tipo: String,
    equipe_id: Option<String>,
    equipe_codigo: Option<String>,
}

fn escala_em(conn: &Connection, vinculo_id: &str, dia: &str) -> Result<Option<EscalaVinculo>, Erro> {
    Ok(conn
        .query_row(
            "SELECT s.tipo_escala, s.equipe_id, e.codigo FROM vinculo_escala s LEFT JOIN equipe e ON e.id = s.equipe_id
              WHERE s.vinculo_id = ?1 AND s.inicio <= ?2 AND (s.fim IS NULL OR s.fim > ?2)",
            params![vinculo_id, dia],
            |r| Ok(EscalaVinculo { tipo: r.get(0)?, equipe_id: r.get(1)?, equipe_codigo: r.get(2)? }),
        )
        .optional()?)
}

fn ancoras(conn: &Connection, equipe_id: &str) -> Result<Vec<Ancora>, Erro> {
    let mut stmt = conn.prepare_cached(
        "SELECT inicio, fim, data_ancora FROM equipe_ancora WHERE equipe_id = ?1 ORDER BY inicio",
    )?;
    let brutos: Vec<(String, Option<String>, String)> =
        stmt.query_map([equipe_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?;
    brutos
        .into_iter()
        .map(|(i, f, a)| {
            Ok(Ancora {
                vigencia: Vigencia { inicio: data(&i)?, fim: f.as_deref().map(data).transpose()? },
                data_ancora: data(&a)?,
            })
        })
        .collect()
}

fn feriados(conn: &Connection, c: Competencia) -> Result<Vec<(Date, String)>, Erro> {
    let mut stmt = conn.prepare_cached(
        "SELECT data, nome FROM feriado WHERE tipo = 'feriado' AND data >= ?1 AND data < ?2 ORDER BY data",
    )?;
    let brutos: Vec<(String, String)> = stmt
        .query_map(params![formatar_data(c.primeiro_dia()), formatar_data(c.fim_exclusivo())], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?
        .collect::<Result<_, _>>()?;
    brutos.into_iter().map(|(d, n)| Ok((data(&d)?, n))).collect()
}

fn parametro(conn: &Connection, chave: Chave, dia: Date) -> Result<Option<ParametroCopiado>, Erro> {
    let Some((id, valor)) = parametros::vigente(conn, chave, dia)? else { return Ok(None) };
    let desde: String = conn.query_row("SELECT inicio FROM parametro WHERE id = ?1", [&id], |r| r.get(0))?;
    Ok(Some(ParametroCopiado {
        chave: chave.codigo().to_string(),
        rotulo: chave.rotulo().to_string(),
        valor,
        parametro_id: id,
        desde,
    }))
}

fn salario(conn: &Connection, vinculo_id: &str, dia: &str) -> Result<Option<SalarioMemoria>, Erro> {
    if let Some(v) = conn
        .query_row(
            "SELECT valor_centavos FROM vinculo_salario_excecao
              WHERE vinculo_id = ?1 AND inicio <= ?2 AND (fim IS NULL OR fim > ?2)",
            params![vinculo_id, dia],
            |r| r.get::<_, i64>(0),
        )
        .optional()?
    {
        return Ok(Some(SalarioMemoria { valor_centavos: v, origem: "individual".into(), cargo: None }));
    }
    Ok(conn
        .query_row(
            "SELECT s.valor_centavos, c.nome FROM vinculo_cargo vc
               JOIN cargo c ON c.id = vc.cargo_id
               JOIN cargo_salario s ON s.cargo_id = vc.cargo_id AND s.inicio <= ?2 AND (s.fim IS NULL OR s.fim > ?2)
              WHERE vc.vinculo_id = ?1 AND vc.inicio <= ?2 AND (vc.fim IS NULL OR vc.fim > ?2)",
            params![vinculo_id, dia],
            |r| Ok(SalarioMemoria { valor_centavos: r.get(0)?, origem: "cargo".into(), cargo: r.get(1)? }),
        )
        .optional()?)
}

struct OcorrenciaBd {
    id: String,
    tipo: String,
    efeito: String,
    inicio: String,
    fim: String,
    observacao: Option<String>,
}

fn ocorrencias(conn: &Connection, vinculo_id: &str, c: Competencia) -> Result<Vec<OcorrenciaBd>, Erro> {
    let mut stmt = conn.prepare_cached(
        "SELECT o.id, t.nome, t.efeito, o.inicio, coalesce(o.fim, o.inicio), o.observacao
         FROM ocorrencia o JOIN ocorrencia_tipo t ON t.id = o.tipo_id
         WHERE o.vinculo_id = ?1 AND o.excluida_em IS NULL
           AND t.efeito IN ('falta', 'falta_parcial', 'atestado', 'extra')
           AND o.inicio < ?3 AND coalesce(o.fim, o.inicio) >= ?2
         ORDER BY o.inicio, o.id",
    )?;
    let v = stmt
        .query_map(
            params![vinculo_id, formatar_data(c.primeiro_dia()), formatar_data(c.fim_exclusivo())],
            |r| {
                Ok(OcorrenciaBd {
                    id: r.get(0)?,
                    tipo: r.get(1)?,
                    efeito: r.get(2)?,
                    inicio: r.get(3)?,
                    fim: r.get(4)?,
                    observacao: r.get(5)?,
                })
            },
        )?
        .collect::<Result<_, _>>()?;
    Ok(v)
}

fn lancamentos(
    conn: &Connection,
    vinculo_id: &str,
    c: Competencia,
) -> Result<Vec<LancamentoConsiderado>, Erro> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, natureza, meio, data, competencia, valor_centavos FROM lancamento
         WHERE vinculo_id = ?1 AND competencia = ?2
           AND natureza IN ('valor_depositado', 'vale_antecipado', 'diferenca_deposito', 'desconto_marmita')
         ORDER BY data, criado_em",
    )?;
    let v = stmt
        .query_map(params![vinculo_id, c.to_string()], |r| {
            let natureza: String = r.get(1)?;
            Ok(LancamentoConsiderado {
                id: r.get(0)?,
                papel: if natureza == "desconto_marmita" {
                    PapelLancamento::Marmita
                } else {
                    PapelLancamento::Creditado
                },
                natureza,
                meio: r.get(2)?,
                data: r.get(3)?,
                competencia: r.get(4)?,
                valor_centavos: r.get(5)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(v)
}

// ---------------------------------------------------------------------------------------------
// Cálculo
// ---------------------------------------------------------------------------------------------

pub(crate) fn br(d: &str) -> String {
    match (d.get(8..10), d.get(5..7), d.get(0..4)) {
        (Some(dd), Some(mm), Some(aa)) => format!("{dd}/{mm}/{aa}"),
        _ => d.to_string(),
    }
}

pub(crate) fn rs(c: i64) -> String {
    let sinal = if c < 0 { "− " } else { "" };
    format!("{sinal}R$ {}", reais(c.saturating_abs()))
}

/// Base de uma competência para a escala do vínculo. `Err(pendência)`.
fn base(conn: &Connection, esc: &EscalaVinculo, c: Competencia) -> Result<Result<BaseMemoria, String>, Erro> {
    let mut memoria = BaseMemoria {
        competencia: c.to_string(),
        regra: RegraBase::DiasUteis5x2,
        regra_rotulo: String::new(),
        dias: 0,
        datas: Vec::new(),
        escala: esc.tipo.clone(),
        equipe: esc.equipe_codigo.clone(),
        ancora: None,
        ancora_desde: None,
        feriados: Vec::new(),
    };
    let (regra, dias) = match esc.tipo.as_str() {
        "expediente_5x2" => {
            let f = feriados(conn, c)?;
            let datas: Vec<Date> = f.iter().map(|(d, _)| *d).collect();
            memoria.feriados =
                f.into_iter().map(|(d, nome)| FeriadoMemoria { data: formatar_data(d), nome }).collect();
            beneficios::dias_base(Escala::Expediente { feriados: &datas }, c)
                .map_err(|_| Erro::interno("base 5x2"))?
        }
        "plantao_12x36" => {
            let Some(equipe) = &esc.equipe_id else { return Ok(Err("12x36 sem equipe".into())) };
            let a = ancoras(conn, equipe)?;
            if let Some(v) = a.iter().find(|x| {
                x.vigencia.inicio <= c.primeiro_dia() && x.vigencia.fim.is_none_or(|f| c.primeiro_dia() < f)
            }) {
                memoria.ancora = Some(formatar_data(v.data_ancora));
                memoria.ancora_desde = Some(formatar_data(v.vigencia.inicio));
            }
            match beneficios::dias_base(Escala::Plantao { ancoras: &a }, c) {
                Ok(r) => r,
                Err(SemBase::SemAncora) => {
                    return Ok(Err(format!(
                        "a equipe {} não tem âncora em {}",
                        esc.equipe_codigo.clone().unwrap_or_default(),
                        br(&formatar_data(c.primeiro_dia()))
                    )));
                }
            }
        }
        outra => return Ok(Err(format!("escala {outra}: sem regra de base"))),
    };
    memoria.regra = regra;
    memoria.regra_rotulo = regra.rotulo().to_string();
    memoria.dias = dias.len() as i64;
    memoria.datas = dias.into_iter().map(formatar_data).collect();
    Ok(Ok(memoria))
}

/// Afastado é tratado como desligado enquanto durar (D49): os dias da base em que o vínculo tem
/// afastamento aberto saem da base. Devolve quantos dias saíram.
fn tirar_afastados(conn: &Connection, vinculo_id: &str, b: &mut BaseMemoria) -> Result<i64, Erro> {
    let mut stmt = conn.prepare_cached(
        "SELECT o.inicio, o.fim FROM ocorrencia o JOIN ocorrencia_tipo t ON t.id = o.tipo_id
          WHERE o.vinculo_id = ?1 AND o.excluida_em IS NULL AND t.efeito = 'afastamento'",
    )?;
    let periodos: Vec<(String, Option<String>)> =
        stmt.query_map([vinculo_id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
    // Datas `AAAA-MM-DD` comparam como texto; sem fim, o afastamento segue aberto.
    let antes = b.datas.len();
    b.datas.retain(|d| {
        !periodos
            .iter()
            .any(|(i, f)| i.as_str() <= d.as_str() && f.as_deref().is_none_or(|f| d.as_str() <= f))
    });
    b.dias = b.datas.len() as i64;
    Ok((antes - b.datas.len()) as i64)
}

/// Tudo o que um vínculo precisa, lido uma vez.
struct Contexto {
    referencia: String,
    pendencias: Vec<String>,
    avisos: Vec<String>,
    base: Option<BaseMemoria>,
    base_anterior: Option<BaseMemoria>,
    ocorrencias: Vec<OcorrenciaConsiderada>,
    extras: i64,
    faltas: i64,
    atestados: i64,
    /// Trocas sem retorno de M−1 (D45): dias que cobriu e dias em que foi coberto.
    cobriu: i64,
    coberto: i64,
    /// Dias que o perdão tirou dos descontos.
    faltas_abonadas: i64,
    atestados_abonados: i64,
    abonos: Vec<ConcessaoAplicada>,
    lancamentos: Vec<LancamentoConsiderado>,
}

fn contexto(
    conn: &Connection,
    v: &VinculoApurado,
    c: Competencia,
    precisa_base: bool,
    concedidas: &[Concessao],
) -> Result<Contexto, Erro> {
    let ini = formatar_data(c.primeiro_dia());
    let ultimo = formatar_data(c.fim_exclusivo().previous_day().unwrap_or(c.primeiro_dia()));
    let mut cx = Contexto {
        referencia: ini.clone(),
        pendencias: Vec::new(),
        avisos: Vec::new(),
        base: None,
        base_anterior: None,
        ocorrencias: Vec::new(),
        extras: 0,
        faltas: 0,
        atestados: 0,
        cobriu: 0,
        coberto: 0,
        faltas_abonadas: 0,
        atestados_abonados: 0,
        abonos: Vec::new(),
        lancamentos: Vec::new(),
    };
    if let Some(i) = v.inicio.as_deref().filter(|i| *i > ini.as_str()) {
        cx.pendencias.push(format!("admissão no mês ({}): revisar", br(i)));
    }
    if let Some(e) = v.encerramento.as_deref().filter(|e| *e < ultimo.as_str()) {
        cx.pendencias.push(format!("desligamento no mês ({}): revisar", br(e)));
    }
    if v.encerramento_desconhecido {
        cx.pendencias.push("encerramento sem data: revisar".into());
    }
    cx.lancamentos = lancamentos(conn, &v.id, c)?;
    if !precisa_base {
        return Ok(cx);
    }
    let Some(esc) = escala_em(conn, &v.id, &ini)? else {
        cx.pendencias.push(format!("sem escala em {}", br(&ini)));
        return Ok(cx);
    };
    match base(conn, &esc, c)? {
        Ok(mut b) => {
            let tirados = tirar_afastados(conn, &v.id, &mut b)?;
            if tirados > 0 {
                cx.avisos.push(format!("afastado em {tirados} dia(s) da base: sem VA/VT nesses dias"));
            }
            cx.base = Some(b);
        }
        Err(p) => {
            cx.pendencias.push(p);
            return Ok(cx);
        }
    }
    // M−1: a escala vigente no dia 1º de M−1 (ou a de M, se o vínculo não existia).
    let ant = c.anterior();
    let ini_ant = formatar_data(ant.primeiro_dia());
    let esc_ant = escala_em(conn, &v.id, &ini_ant)?.unwrap_or(esc);
    let base_ant = match base(conn, &esc_ant, ant)? {
        Ok(b) => b,
        Err(p) => {
            cx.pendencias.push(format!("{p} (mês anterior)"));
            return Ok(cx);
        }
    };
    let dias_ant: Vec<Date> = base_ant.datas.iter().map(|d| data(d)).collect::<Result<_, _>>()?;
    let (ini_m1, fim_m1) =
        (ant.primeiro_dia(), ant.fim_exclusivo().previous_day().unwrap_or(ant.primeiro_dia()));
    for o in ocorrencias(conn, &v.id, ant)? {
        let (i, f) = (data(&o.inicio)?, data(&o.fim)?);
        let (efeito, datas): (EfeitoNaConta, Vec<Date>) = match o.efeito.as_str() {
            "extra" if ant.contem(i) => (EfeitoNaConta::Soma, vec![i]),
            "extra" => continue,
            "falta" | "atestado" => {
                let d = beneficios::dias_na_base(i.max(ini_m1), f.min(fim_m1), &dias_ant);
                (if d.is_empty() { EfeitoNaConta::Ignorada } else { EfeitoNaConta::Desconta }, d)
            }
            // Falta parcial não desconta VA/VT (D39): fica listada, sem efeito.
            _ => (EfeitoNaConta::Ignorada, Vec::new()),
        };
        let n = datas.len() as i64;
        let perdao = concedidas.iter().find(|x| {
            x.ocorrencia_id.as_deref() == Some(o.id.as_str()) && x.alcance.is_some_and(|a| a.nos_beneficios())
        });
        let (mut efeito, mut tipo) = (efeito, o.tipo);
        if let Some(p) = perdao.filter(|_| efeito == EfeitoNaConta::Desconta) {
            match o.efeito.as_str() {
                "falta" => cx.faltas_abonadas += n,
                _ => cx.atestados_abonados += n,
            }
            efeito = EfeitoNaConta::Ignorada;
            cx.abonos.push(ConcessaoAplicada::nova(p, format!("Perdoado: {tipo} de {}", br(&o.inicio))));
            tipo = format!("{tipo} (perdoado)");
        }
        match (o.efeito.as_str(), efeito) {
            ("extra", EfeitoNaConta::Soma) => cx.extras += 1,
            ("falta", EfeitoNaConta::Desconta) => cx.faltas += n,
            ("atestado", EfeitoNaConta::Desconta) => cx.atestados += n,
            _ => {}
        }
        cx.ocorrencias.push(OcorrenciaConsiderada {
            id: o.id,
            tipo,
            efeito_tipo: o.efeito,
            inicio: o.inicio,
            fim: o.fim,
            mes: ant.to_string(),
            efeito,
            dias: match efeito {
                EfeitoNaConta::Soma => 1,
                EfeitoNaConta::Ignorada => 0,
                EfeitoNaConta::Desconta => n,
            },
            datas: datas.into_iter().map(formatar_data).collect(),
            observacao: o.observacao,
        });
    }
    trocas_sem_retorno(conn, &v.id, ant, &mut cx)?;
    cx.base_anterior = Some(base_ant);
    Ok(cx)
}

/// D45: na troca sem retorno de M−1, quem cobriu ganha um dia e quem foi coberto perde um, como
/// um extra e uma falta. Com retorno (as duas pernas de pé), nada muda, em qualquer mês. A base
/// de M não considera trocas.
fn trocas_sem_retorno(
    conn: &Connection,
    vinculo_id: &str,
    mes: Competencia,
    cx: &mut Contexto,
) -> Result<(), Erro> {
    let mut stmt = conn.prepare_cached(
        "SELECT o.id, o.inicio, o.observacao, o.vinculo_id = ?1,
                coalesce(pa.nome_social, pa.nome), coalesce(pb.nome_social, pb.nome)
           FROM ocorrencia o JOIN ocorrencia_troca x ON x.ocorrencia_id = o.id
           JOIN vinculo a ON a.id = o.vinculo_id JOIN pessoa pa ON pa.id = a.pessoa_id
           JOIN vinculo b ON b.id = x.substituto_vinculo_id JOIN pessoa pb ON pb.id = b.pessoa_id
           LEFT JOIN ocorrencia par ON par.id = x.par_ocorrencia_id AND par.excluida_em IS NULL
          WHERE o.excluida_em IS NULL AND par.id IS NULL
            AND (o.vinculo_id = ?1 OR x.substituto_vinculo_id = ?1)
            AND o.inicio >= ?2 AND o.inicio < ?3
          ORDER BY o.inicio, o.id",
    )?;
    type Perna = (String, String, Option<String>, bool, String, String);
    let pernas: Vec<Perna> = stmt
        .query_map(
            params![vinculo_id, formatar_data(mes.primeiro_dia()), formatar_data(mes.fim_exclusivo())],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )?
        .collect::<Result<_, _>>()?;
    // Falta ou atestado já descontou o dia cedido: não desconta duas vezes.
    let descontados: Vec<String> = cx
        .ocorrencias
        .iter()
        .filter(|o| o.efeito == EfeitoNaConta::Desconta)
        .flat_map(|o| o.datas.iter().cloned())
        .collect();
    for (id, dia, observacao, cedeu, cedente, substituto) in pernas {
        let (efeito, rotulo) = if !cedeu {
            cx.cobriu += 1;
            (EfeitoNaConta::Soma, format!("Troca: cobriu {cedente}"))
        } else if descontados.contains(&dia) {
            (EfeitoNaConta::Ignorada, format!("Troca: {substituto} cobriu (dia já descontado)"))
        } else {
            cx.coberto += 1;
            (EfeitoNaConta::Desconta, format!("Troca: {substituto} cobriu"))
        };
        cx.ocorrencias.push(OcorrenciaConsiderada {
            id,
            tipo: rotulo,
            efeito_tipo: "troca".into(),
            inicio: dia.clone(),
            fim: dia.clone(),
            mes: mes.to_string(),
            efeito,
            dias: i64::from(efeito != EfeitoNaConta::Ignorada),
            datas: if efeito == EfeitoNaConta::Ignorada { Vec::new() } else { vec![dia] },
            observacao,
        });
    }
    cx.ocorrencias.sort_by(|a, b| a.inicio.cmp(&b.inicio));
    Ok(())
}

struct Calculado {
    valor: Option<i64>,
    memoria: MemoriaCalculo,
    pendencias: Vec<String>,
}

/// Lançamentos do VT: meio GVBus. Os demais (Flash, PIX, dinheiro, holerite) contam no VA.
/// [HIPÓTESE: o natureza não diz a rubrica; o meio diz.]
fn do_vt(l: &LancamentoConsiderado) -> bool {
    l.meio == "gvbus"
}

fn calcular_rubrica(
    conn: &Connection,
    r: Rubrica,
    v: &VinculoApurado,
    cx: &Contexto,
    d1: Date,
    concedidas: &[Concessao],
) -> Result<Calculado, Erro> {
    let mut m = MemoriaCalculo {
        regra: r.regra().to_string(),
        referencia: cx.referencia.clone(),
        avisos: cx.avisos.clone(),
        ..Default::default()
    };
    let mut pendencias = cx.pendencias.clone();
    let chave = match r {
        Rubrica::Va => Chave::VaDia,
        Rubrica::Vt => Chave::VtDia,
        Rubrica::Adiantamento => Chave::AdiantamentoPercentual,
    };
    let p = parametro(conn, chave, d1)?;
    if p.is_none() {
        pendencias.push(format!("sem {} vigente em {}", chave.rotulo(), br(&cx.referencia)));
    }
    m.parametros.extend(p.clone());

    if r == Rubrica::Adiantamento {
        let s = salario(conn, &v.id, &cx.referencia)?;
        if s.is_none() {
            pendencias.push(format!("sem salário em {}", br(&cx.referencia)));
        }
        m.salario = s.clone();
        if !pendencias.is_empty() {
            return Ok(Calculado { valor: None, memoria: m, pendencias });
        }
        let (Some(p), Some(s)) = (p, s) else { unreachable!("conferidos acima") };
        let Some(valor) = beneficios::adiantamento_v1(s.valor_centavos, p.valor) else {
            return Ok(Calculado {
                valor: None,
                memoria: m,
                pendencias: vec!["salário ou percentual inválido".into()],
            });
        };
        m.linhas.push(LinhaConta {
            rotulo: "Adiantamento".into(),
            conta: format!("{} × {},{:02}%", rs(s.valor_centavos), p.valor / 100, p.valor % 100),
            valor_centavos: valor,
        });
        return Ok(Calculado { valor: Some(valor), memoria: m, pendencias });
    }

    m.base = cx.base.clone();
    m.base_anterior = cx.base_anterior.clone();
    m.ocorrencias = cx.ocorrencias.clone();
    let vt = r == Rubrica::Vt;
    let marmita = if vt { None } else { parametro(conn, Chave::MarmitaValor, d1)? };
    m.parametros.extend(marmita);
    m.lancamentos = cx
        .lancamentos
        .iter()
        .filter(|l| if vt { do_vt(l) && l.papel == PapelLancamento::Creditado } else { !do_vt(l) })
        .cloned()
        .collect();
    let (Some(p), Some(b), true) = (p, &cx.base, pendencias.is_empty()) else {
        return Ok(Calculado { valor: None, memoria: m, pendencias });
    };
    let creditado: i64 = m
        .lancamentos
        .iter()
        .filter(|l| l.papel == PapelLancamento::Creditado)
        .map(|l| l.valor_centavos)
        .sum();
    let marmitas: i64 = -m
        .lancamentos
        .iter()
        .filter(|l| l.papel == PapelLancamento::Marmita)
        .map(|l| l.valor_centavos)
        .sum::<i64>();
    // Dias concedidos (D46): os dados entram como extra; os tirados, como falta.
    let mut concedidos = 0;
    for x in concedidas {
        if let Some(n) = if vt { x.dias_vt } else { x.dias_va } {
            concedidos += n;
            m.concessoes.push(ConcessaoAplicada::nova(
                x,
                format!("{n:+} dia(s) de {}", if vt { "VT" } else { "VA" }),
            ));
        }
    }
    m.concessoes.extend(cx.abonos.iter().cloned());
    // A troca sem retorno entra na conta como extra e como falta.
    let extras = cx.extras + cx.cobriu + concedidos.max(0);
    let faltas = cx.faltas + cx.coberto + (-concedidos).max(0);
    let calcular = |extras, faltas, atestados| {
        if vt {
            beneficios::vt_v2(beneficios::EntradaVt {
                vt_dia: p.valor,
                dias_base: b.dias,
                extras,
                faltas,
                atestados,
                creditado_centavos: creditado,
            })
        } else {
            Some(beneficios::va_v2(beneficios::EntradaVa {
                va_dia: p.valor,
                dias_base: b.dias,
                extras,
                faltas,
                atestados,
                marmitas_centavos: marmitas,
                creditado_centavos: creditado,
            }))
        }
    };
    if !m.concessoes.is_empty() {
        m.sem_concessoes = calcular(
            cx.extras + cx.cobriu,
            cx.faltas + cx.coberto + cx.faltas_abonadas,
            cx.atestados + cx.atestados_abonados,
        )
        .map(|r| r.resultado_centavos);
    }
    let res = calcular(extras, faltas, cx.atestados);
    let Some(res) = res else {
        return Ok(Calculado {
            valor: None,
            memoria: m,
            pendencias: vec![format!("{} inválido", chave.rotulo())],
        });
    };
    let dia = rs(p.valor);
    m.linhas.push(LinhaConta {
        rotulo: "Base".into(),
        conta: format!("{dia} × {} dias ({})", b.dias, b.regra.rotulo()),
        valor_centavos: res.base_centavos,
    });
    let saldo = extras - faltas - cx.atestados;
    let mut trocas = String::new();
    if cx.cobriu + cx.coberto > 0 {
        trocas =
            format!(" + {} de trocas que cobriu − {} de trocas em que foi coberto", cx.cobriu, cx.coberto);
    }
    if concedidos != 0 {
        trocas.push_str(&format!(
            " {} {} concedidos",
            if concedidos > 0 { "+" } else { "−" },
            concedidos.abs()
        ));
    }
    m.linhas.push(LinhaConta {
        rotulo: "Diferença do mês anterior".into(),
        conta: format!(
            "{dia} × ({} extras − {} faltas − {} atestados{trocas} = {saldo}){}",
            cx.extras,
            cx.faltas,
            cx.atestados,
            if marmitas != 0 { format!(" − marmitas {}", rs(marmitas)) } else { String::new() }
        ),
        valor_centavos: res.diferenca_centavos,
    });
    m.linhas.push(LinhaConta {
        rotulo: "Já creditado".into(),
        conta: format!(
            "{} lançamento(s)",
            m.lancamentos.iter().filter(|l| l.papel == PapelLancamento::Creditado).count()
        ),
        valor_centavos: -res.creditado_centavos,
    });
    m.linhas.push(LinhaConta {
        rotulo: "Resultado".into(),
        conta: match res.dias {
            Some(d) => format!("{d} dias de VT"),
            None => "base + diferença − creditado".into(),
        },
        valor_centavos: res.resultado_centavos,
    });
    m.resultado = Some(res);
    Ok(Calculado { valor: Some(res.resultado_centavos), memoria: m, pendencias })
}

fn de_json<T: serde::de::DeserializeOwned>(s: &str) -> Result<T, Erro> {
    serde_json::from_str(s).map_err(|e| Erro::interno(format!("json da apuração: {e}")))
}

fn para_json<T: Serialize>(v: &T) -> Result<String, Erro> {
    serde_json::to_string(v).map_err(|e| Erro::interno(format!("json da apuração: {e}")))
}

/// "Referente a 12/2026".
pub(crate) fn mes_br(c: &str) -> String {
    match c.split_once('-') {
        Some((a, m)) => format!("{m}/{a}"),
        None => c.to_string(),
    }
}

/// Soma as diferenças levadas para `c` (deriva de competência aprovada, D15).
fn aplicar_levados(
    conn: &Connection,
    vinculo_id: &str,
    r: Rubrica,
    c: Competencia,
    calc: &mut Calculado,
) -> Result<(), Erro> {
    let mut stmt = conn.prepare(
        "SELECT id, competencia, versao, diferenca_centavos FROM deriva_resolucao
          WHERE resolucao = 'levada' AND destino = ?1 AND vinculo_id = ?2 AND rubrica = ?3
          ORDER BY competencia, criado_em, id",
    )?;
    let levados: Vec<DiferencaLevada> = stmt
        .query_map(params![c.to_string(), vinculo_id, r.codigo()], |x| {
            Ok(DiferencaLevada {
                id: x.get(0)?,
                competencia: x.get(1)?,
                versao: x.get(2)?,
                diferenca_centavos: x.get(3)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    if levados.is_empty() {
        return Ok(());
    }
    let soma: i64 = levados.iter().map(|l| l.diferenca_centavos).sum();
    for l in &levados {
        calc.memoria.linhas.push(LinhaConta {
            rotulo: format!("Referente a {} (mudou depois da aprovação)", mes_br(&l.competencia)),
            conta: format!("diferença levada da v{}", l.versao),
            valor_centavos: l.diferenca_centavos,
        });
    }
    match calc.valor {
        Some(v) => {
            calc.valor = Some(v + soma);
            calc.memoria.linhas.push(LinhaConta {
                rotulo: "Total".into(),
                conta: "resultado + diferenças levadas".into(),
                valor_centavos: v + soma,
            });
        }
        None => calc
            .memoria
            .avisos
            .push(format!("diferença de {} levada de competência anterior: some ao valor manual", rs(soma))),
    }
    calc.memoria.levados = levados;
    Ok(())
}

/// Um item calculado, sem gravar.
pub(crate) struct Computado {
    pub vinculo_id: String,
    pub rubrica: Rubrica,
    pub valor: Option<i64>,
    pub memoria: MemoriaCalculo,
    pub pendencias: Vec<String>,
    /// Valor final concedido (D46), que prevalece sobre o calculado.
    pub concedido: Option<Concedido>,
}

#[derive(Debug, Clone)]
pub(crate) struct Concedido {
    pub id: String,
    /// Já somadas as diferenças levadas de competências anteriores.
    pub valor: i64,
    /// O calculado quando foi concedido: se mudar, revisar.
    pub calculado: Option<i64>,
    pub motivo: String,
    pub em: String,
}

impl ConcessaoAplicada {
    pub(crate) fn nova(c: &Concessao, texto: String) -> Self {
        Self {
            id: c.id.clone(),
            tipo: c.tipo,
            texto,
            motivo: c.motivo.clone(),
            por: c.por.clone(),
            em: c.em.clone(),
        }
    }
}

/// O cálculo ao vivo da competência, sem gravar (rascunho e deriva).
pub(crate) fn computar(conn: &Connection, c: Competencia) -> Result<Vec<Computado>, Erro> {
    let d1 = c.primeiro_dia();
    let ini = formatar_data(d1);
    let mut itens = Vec::new();
    let todas = crate::concessoes::ativas(conn, c)?;
    for v in vinculos(conn, c)? {
        let concedidas: Vec<Concessao> = todas.iter().filter(|x| x.vinculo_id == v.id).cloned().collect();
        let referencia = v.inicio.clone().filter(|i| *i > ini).unwrap_or_else(|| ini.clone());
        let Some(e) = elegibilidade(conn, &v.id, &referencia)? else { continue };
        let rubricas: Vec<Rubrica> =
            [(Rubrica::Va, e.va), (Rubrica::Vt, e.vt), (Rubrica::Adiantamento, e.adiantamento)]
                .into_iter()
                .filter_map(|(r, sim)| sim.then_some(r))
                .collect();
        if rubricas.is_empty() {
            continue;
        }
        let cx = contexto(conn, &v, c, e.va || e.vt, &concedidas)?;
        for r in rubricas {
            let mut calc = calcular_rubrica(conn, r, &v, &cx, d1, &concedidas)?;
            aplicar_levados(conn, &v.id, r, c, &mut calc)?;
            let levado: i64 = calc.memoria.levados.iter().map(|l| l.diferenca_centavos).sum();
            if let Some(s) = calc.memoria.sem_concessoes.as_mut() {
                *s += levado;
            }
            let concedido = concedidas
                .iter()
                .filter(|x| x.tipo == TipoConcessao::Valor && x.rubrica == Some(r))
                .find_map(|x| {
                    let valor = x.valor? + levado;
                    calc.memoria
                        .concessoes
                        .push(ConcessaoAplicada::nova(x, format!("Valor final concedido: {}", rs(valor))));
                    Some(Concedido {
                        id: x.id.clone(),
                        valor,
                        calculado: x.calculado,
                        motivo: x.motivo.clone(),
                        em: x.em.clone(),
                    })
                });
            itens.push(Computado {
                vinculo_id: v.id.clone(),
                rubrica: r,
                valor: calc.valor,
                memoria: calc.memoria,
                pendencias: calc.pendencias,
                concedido,
            });
        }
    }
    Ok(itens)
}

/// Depois de aprovada, a competência só muda por retificação (409 `competencia_fechada`).
pub(crate) fn exigir_rascunho(conn: &Connection, c: Competencia) -> Result<(), Erro> {
    let estado: Option<String> = conn
        .query_row("SELECT estado FROM fechamento WHERE competencia = ?1", [c.to_string()], |r| r.get(0))
        .optional()?;
    match estado.as_deref() {
        None | Some("rascunho") => Ok(()),
        Some(e) => Err(Erro::ConflitoCodigo {
            codigo: "competencia_fechada",
            mensagem: format!(
                "a competência {} está {e}: depois de aprovar, só muda por retificação",
                mes_br(&c.to_string())
            ),
        }),
    }
}

struct Gravado {
    id: String,
    valor: Option<i64>,
    ajuste: Option<i64>,
    motivo: Option<String>,
    base_mudou: bool,
    manual_convertido: bool,
    concessao_id: Option<String>,
}

/// O ajuste é a diferença sobre o calculado; num item sem cálculo, é o valor digitado. Quando o
/// item muda de um para o outro, somar os dois contaria errado: o **valor final fica**, e o ajuste
/// é refeito. Enquanto não houver revisão (`manual_convertido`), o final também se mantém nos
/// recálculos seguintes. Devolve `(ajuste, motivo)` quando há o que refazer.
fn converter_manual(g: &Gravado, novo: Option<i64>) -> Option<(i64, String)> {
    let ajuste = g.ajuste?;
    let virou = g.valor.is_some() != novo.is_some();
    if g.valor == novo || !(virou || g.manual_convertido) {
        return None;
    }
    let final_antes = g.valor.unwrap_or(0) + ajuste;
    let motivo = g.motivo.as_deref().unwrap_or_default();
    let marca = if novo.is_some() { "convertido de manual" } else { "virou valor manual" };
    let motivo = if motivo.ends_with(marca) {
        motivo.to_string()
    } else {
        let resto: String = motivo.chars().take(300 - marca.chars().count() - 2).collect();
        format!("{resto}; {marca}")
    };
    Some((final_antes - novo.unwrap_or(0), motivo))
}

/// Calcula ou recalcula o rascunho da competência.
pub fn calcular(tx: &Transaction<'_>, usuario_id: &str, c: Competencia) -> Result<ResultadoCalculo, Erro> {
    exigir_rascunho(tx, c)?;
    gravar_calculo(tx, usuario_id, c)
}

/// Grava o cálculo ao vivo nos itens (preservando os ajustes). Sem trava: a retificação usa.
pub(crate) fn gravar_calculo(
    tx: &Transaction<'_>,
    usuario_id: &str,
    c: Competencia,
) -> Result<ResultadoCalculo, Erro> {
    let comp = c.to_string();
    let agora = relogio::agora();
    let (mut novos, mut atualizados) = (0, 0);
    let mut base_mudou = Vec::new();
    let mut tocados: HashSet<(String, Rubrica)> = HashSet::new();
    for calc in computar(tx, c)? {
        let r = calc.rubrica;
        let memoria = para_json(&calc.memoria)?;
        let pendencias = para_json(&calc.pendencias)?;
        let antes: Option<Gravado> = tx
            .query_row(
                "SELECT id, valor_calculado, ajuste_centavos, ajuste_motivo, base_mudou, manual_convertido,
                        concessao_id
                   FROM apuracao_item WHERE vinculo_id = ?1 AND competencia = ?2 AND rubrica = ?3",
                params![calc.vinculo_id, comp, r.codigo()],
                |x| {
                    Ok(Gravado {
                        id: x.get(0)?,
                        valor: x.get(1)?,
                        ajuste: x.get(2)?,
                        motivo: x.get(3)?,
                        base_mudou: x.get::<_, i64>(4)? == 1,
                        manual_convertido: x.get::<_, i64>(5)? == 1,
                        concessao_id: x.get(6)?,
                    })
                },
            )
            .optional()?;
        let antes = match antes {
            // Concessão revogada ou substituída: o ajuste que veio dela sai.
            Some(mut g) if g.concessao_id.is_some() && calc.concedido.is_none() => {
                tx.execute(
                    "UPDATE apuracao_item SET ajuste_centavos = NULL, ajuste_motivo = NULL, ajuste_por = NULL,
                            ajuste_em = NULL, concessao_id = NULL, base_mudou = 0 WHERE id = ?1",
                    [&g.id],
                )?;
                (g.ajuste, g.motivo, g.base_mudou) = (None, None, false);
                Some(g)
            }
            outro => outro,
        };
        match antes {
            Some(g) => {
                let mudou = g.ajuste.is_some() && (g.base_mudou || g.valor != calc.valor);
                let convertido = converter_manual(&g, calc.valor);
                tx.execute(
                    "UPDATE apuracao_item SET regra = ?2, valor_calculado = ?3, memoria = ?4, pendencias = ?5,
                            base_mudou = ?6, versao = versao + 1, calculado_em = ?7, calculado_por = ?8,
                            ajuste_centavos = coalesce(?9, ajuste_centavos),
                            ajuste_motivo = coalesce(?10, ajuste_motivo),
                            manual_convertido = ?11
                      WHERE id = ?1",
                    params![
                        g.id,
                        r.regra(),
                        calc.valor,
                        memoria,
                        pendencias,
                        mudou,
                        agora,
                        usuario_id,
                        convertido.as_ref().map(|c| c.0),
                        convertido.as_ref().map(|c| c.1.as_str()),
                        g.manual_convertido || convertido.is_some(),
                    ],
                )?;
                if mudou && g.valor != calc.valor {
                    base_mudou.push(g.id);
                }
                atualizados += 1;
            }
            None => {
                tx.execute(
                    "INSERT INTO apuracao_item (id, vinculo_id, competencia, rubrica, regra, valor_calculado, memoria,
                                                pendencias, calculado_em, calculado_por)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                    params![
                        relogio::novo_id(),
                        calc.vinculo_id,
                        comp,
                        r.codigo(),
                        r.regra(),
                        calc.valor,
                        memoria,
                        pendencias,
                        agora,
                        usuario_id
                    ],
                )?;
                novos += 1;
            }
        }
        if let Some(cc) = &calc.concedido {
            tx.execute(
                "UPDATE apuracao_item SET ajuste_centavos = ?4, ajuste_motivo = ?5,
                        ajuste_por = (SELECT por FROM concessao WHERE id = ?6), ajuste_em = ?7, concessao_id = ?6,
                        base_mudou = ?8, manual_convertido = 0
                  WHERE vinculo_id = ?1 AND competencia = ?2 AND rubrica = ?3",
                params![
                    calc.vinculo_id,
                    comp,
                    r.codigo(),
                    cc.valor - calc.valor.unwrap_or(0),
                    cc.motivo,
                    cc.id,
                    cc.em,
                    cc.calculado != calc.valor,
                ],
            )?;
        }
        tocados.insert((calc.vinculo_id, r));
    }
    // O que deixou de valer sai do rascunho.
    let existentes: Vec<(String, String, String, bool)> = {
        let mut stmt = tx.prepare(
            "SELECT id, vinculo_id, rubrica, ajuste_centavos IS NOT NULL FROM apuracao_item WHERE competencia = ?1",
        )?;
        stmt.query_map([&comp], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?)))?
            .collect::<Result<_, _>>()?
    };
    let mut removidos = Vec::new();
    for (id, vinculo_id, rubrica, tinha_ajuste) in existentes {
        let Some(r) = Rubrica::de_codigo(&rubrica) else { continue };
        if !tocados.contains(&(vinculo_id.clone(), r)) {
            tx.execute("DELETE FROM apuracao_item WHERE id = ?1", [&id])?;
            removidos.push(ItemRemovido { vinculo_id, rubrica: r, tinha_ajuste });
        }
    }
    auditar(
        tx,
        "mudanca",
        "apuracao",
        &comp,
        usuario_id,
        None,
        Some(
            json!({ "operacao": "calculo", "novos": novos, "atualizados": atualizados, "base_mudou": base_mudou,
                     "removidos": removidos.len(), "classe": "remuneracao" }),
        ),
    )?;
    Ok(ResultadoCalculo { novos, atualizados, base_mudou, removidos, apuracao: apuracao(tx, c)? })
}

// ---------------------------------------------------------------------------------------------
// Leitura e ajuste
// ---------------------------------------------------------------------------------------------

const SELECT_ITEM: &str = "SELECT i.id, i.vinculo_id, i.competencia, i.rubrica, i.regra, i.valor_calculado,
        i.ajuste_centavos, i.ajuste_motivo, u.nome, i.ajuste_em, i.valor_final, i.pendencias, i.base_mudou,
        i.versao, i.memoria, i.calculado_em,
        i.manual_convertido, i.concessao_id
     FROM apuracao_item i LEFT JOIN usuario u ON u.id = i.ajuste_por";

fn de_linha(r: &rusqlite::Row<'_>) -> rusqlite::Result<(ItemApuracao, String, String)> {
    let rubrica: String = r.get(3)?;
    let ajuste: Option<i64> = r.get(6)?;
    Ok((
        ItemApuracao {
            id: r.get(0)?,
            vinculo_id: r.get(1)?,
            competencia: r.get(2)?,
            rubrica: Rubrica::de_codigo(&rubrica).unwrap_or(Rubrica::Va),
            regra: r.get(4)?,
            valor_calculado: r.get(5)?,
            ajuste: match ajuste {
                Some(valor_centavos) => Some(AjusteItem {
                    valor_centavos,
                    motivo: r.get::<_, Option<String>>(7)?.unwrap_or_default(),
                    autor: r.get(8)?,
                    em: r.get::<_, Option<String>>(9)?.unwrap_or_default(),
                    valor_concedido: match r.get::<_, Option<String>>(17)? {
                        Some(_) => r.get(10)?,
                        None => None,
                    },
                }),
                None => None,
            },
            ajustado: false,
            valor_final: r.get(10)?,
            pendencias: Vec::new(),
            base_mudou: r.get::<_, i64>(12)? == 1,
            manual_convertido: r.get::<_, i64>(16)? == 1,
            versao: r.get(13)?,
            memoria: MemoriaCalculo::default(),
            calculado_em: r.get(15)?,
        },
        r.get(11)?,
        r.get(14)?,
    ))
}

fn completar((mut i, pendencias, memoria): (ItemApuracao, String, String)) -> Result<ItemApuracao, Erro> {
    i.pendencias = de_json(&pendencias)?;
    i.memoria = de_json(&memoria)?;
    i.marcar_ajustado();
    Ok(i)
}

impl ItemApuracao {
    pub(crate) fn marcar_ajustado(&mut self) {
        self.ajustado = self.ajuste.is_some() || !self.memoria.concessoes.is_empty();
    }
}

pub fn item(conn: &Connection, id: &str) -> Result<ItemApuracao, Erro> {
    let bruto = conn
        .query_row(&format!("{SELECT_ITEM} WHERE i.id = ?1"), [id], de_linha)
        .optional()?
        .ok_or(Erro::NaoEncontrado)?;
    completar(bruto)
}

pub fn apuracao(conn: &Connection, c: Competencia) -> Result<Apuracao, Erro> {
    let comp = c.to_string();
    let mut stmt = conn.prepare(&format!("{SELECT_ITEM} WHERE i.competencia = ?1"))?;
    let brutos: Vec<_> = stmt.query_map([&comp], de_linha)?.collect::<Result<_, _>>()?;
    let mut por_vinculo: BTreeMap<String, Vec<ItemApuracao>> = BTreeMap::new();
    let mut calculado_em: Option<String> = None;
    let mut totais = TotaisApuracao::default();
    for b in brutos {
        let i = completar(b)?;
        if calculado_em.as_deref().is_none_or(|c| c < i.calculado_em.as_str()) {
            calculado_em = Some(i.calculado_em.clone());
        }
        let v = i.valor_final.unwrap_or(0);
        match i.rubrica {
            Rubrica::Va => totais.va_centavos += v,
            Rubrica::Vt => totais.vt_centavos += v,
            Rubrica::Adiantamento => totais.adiantamento_centavos += v,
        }
        if i.valor_final.is_none() {
            totais.pendentes += 1;
        }
        por_vinculo.entry(i.vinculo_id.clone()).or_default().push(i);
    }
    let mut linhas = Vec::new();
    for (vinculo_id, itens) in por_vinculo {
        let (pessoa_id, nome, matricula): (String, String, Option<i64>) = conn.query_row(
            "SELECT v.pessoa_id, coalesce(nullif(trim(p.apelido), ''), p.nome), v.matricula
               FROM vinculo v JOIN pessoa p ON p.id = v.pessoa_id WHERE v.id = ?1",
            [&vinculo_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let mut l =
            LinhaApuracao { vinculo_id, pessoa_id, nome, matricula, va: None, vt: None, adiantamento: None };
        for i in itens {
            match i.rubrica {
                Rubrica::Va => l.va = Some(i),
                Rubrica::Vt => l.vt = Some(i),
                Rubrica::Adiantamento => l.adiantamento = Some(i),
            }
        }
        linhas.push(l);
    }
    linhas.sort_by(|a, b| {
        crate::pessoas::normalizar_busca(&a.nome)
            .cmp(&crate::pessoas::normalizar_busca(&b.nome))
            .then(a.vinculo_id.cmp(&b.vinculo_id))
    });
    Ok(Apuracao { competencia: comp, calculado_em, linhas, totais })
}

/// Ajuste manual de um item (Direção), com motivo. `valor_centavos: null` remove o ajuste.
pub fn ajustar(tx: &Transaction<'_>, usuario_id: &str, id: &str, p: &PedidoAjuste) -> Result<(), Erro> {
    let antes = item(tx, id)?;
    exigir_rascunho(tx, competencia(&antes.competencia)?)?;
    if antes.versao != p.versao {
        return Err(Erro::ConflitoCodigo {
            codigo: "item_alterado",
            mensagem: "o item mudou desde que foi aberto (recalculado ou ajustado): confira e tente de novo"
                .into(),
        });
    }
    if antes.ajuste.as_ref().is_some_and(|a| a.valor_concedido.is_some()) {
        return Err(Erro::ConflitoCodigo {
            codigo: "valor_concedido",
            mensagem: "este item tem um valor final concedido: revogue a concessão antes".into(),
        });
    }
    // Pôr, mudar e tirar o ajuste pedem motivo (D46).
    let motivo = opcional(p.motivo.as_deref(), 300, "motivo")?.ok_or_else(|| Erro::InvalidoCodigo {
        codigo: "motivo_obrigatorio",
        mensagem: "informe o motivo do ajuste".into(),
    })?;
    match p.valor_centavos {
        Some(v) => {
            if v == 0 && antes.valor_calculado.is_some() {
                return Err(Erro::Invalido(
                    "um ajuste de zero não muda nada; para tirar o ajuste, mande null".into(),
                ));
            }
            tx.execute(
                "UPDATE apuracao_item SET ajuste_centavos = ?2, ajuste_motivo = ?3, ajuste_por = ?4, ajuste_em = ?5,
                        base_mudou = 0, manual_convertido = 0, versao = versao + 1 WHERE id = ?1",
                params![id, v, motivo, usuario_id, relogio::agora()],
            )?;
        }
        None => {
            tx.execute(
                "UPDATE apuracao_item SET ajuste_centavos = NULL, ajuste_motivo = NULL, ajuste_por = NULL,
                        ajuste_em = NULL, base_mudou = 0, manual_convertido = 0, versao = versao + 1 WHERE id = ?1",
                [id],
            )?;
        }
    }
    auditar(
        tx,
        "mudanca",
        "apuracao_item",
        id,
        usuario_id,
        Some(
            json!({ "ajuste": antes.ajuste.as_ref().map(|a| a.valor_centavos), "valor_final": antes.valor_final }),
        ),
        Some(
            json!({ "operacao": "ajuste", "ajuste": p.valor_centavos, "motivo": motivo, "classe": "remuneracao" }),
        ),
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Previsto × creditado (ficha › Pagamentos) e exportação
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct PrevistoCreditado {
    pub rubrica: Rubrica,
    pub vinculo_id: String,
    /// Item da apuração (nulo se só houve crédito).
    pub item_id: Option<String>,
    /// Selo "Ajustado" (D46).
    pub ajustado: bool,
    /// Valor final do rascunho; nulo se não calculado ou pendente.
    pub previsto_centavos: Option<i64>,
    /// Créditos lançados à mão na competência (crédito VA, crédito VT, adiantamento), com
    /// estornos, mais as compensações lançadas para ela. O que o fechamento aprovado grava no
    /// extrato (D41) não conta: é o previsto aprovado, não um depósito.
    pub creditado_centavos: i64,
    /// Creditado − previsto.
    pub diferenca_centavos: Option<i64>,
    pub pendente: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CompetenciaPrevista {
    pub competencia: String,
    pub itens: Vec<PrevistoCreditado>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct PrevistoDaPessoa {
    pub pessoa_id: String,
    /// Da mais nova para a mais antiga.
    pub competencias: Vec<CompetenciaPrevista>,
}

pub fn previsto_da_pessoa(
    conn: &Connection,
    pessoa_id: &str,
    de: Option<&str>,
    ate: Option<&str>,
) -> Result<PrevistoDaPessoa, Erro> {
    conn.query_row("SELECT 1 FROM pessoa WHERE id = ?1", [pessoa_id], |_| Ok(()))
        .optional()?
        .ok_or(Erro::NaoEncontrado)?;
    let de = de.map(competencia).transpose()?.map(|c| c.to_string());
    let ate = ate.map(competencia).transpose()?.map(|c| c.to_string());
    let mut mapa: BTreeMap<(String, String, Rubrica), PrevistoCreditado> = BTreeMap::new();
    {
        let mut stmt = conn.prepare(
            "SELECT i.competencia, i.vinculo_id, i.rubrica, i.id, i.valor_final,
                    i.ajuste_centavos IS NOT NULL OR coalesce(json_array_length(i.memoria, '$.concessoes'), 0) > 0
               FROM apuracao_item i
               JOIN vinculo v ON v.id = i.vinculo_id
              WHERE v.pessoa_id = ?1 AND (?2 IS NULL OR i.competencia >= ?2) AND (?3 IS NULL OR i.competencia <= ?3)",
        )?;
        let linhas: Vec<(String, String, String, String, Option<i64>, bool)> = stmt
            .query_map(params![pessoa_id, de, ate], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))
            })?
            .collect::<Result<_, _>>()?;
        for (comp, vinculo_id, rubrica, id, previsto, ajustado) in linhas {
            let Some(r) = Rubrica::de_codigo(&rubrica) else { continue };
            mapa.insert(
                (comp, vinculo_id.clone(), r),
                PrevistoCreditado {
                    rubrica: r,
                    vinculo_id,
                    item_id: Some(id),
                    ajustado,
                    previsto_centavos: previsto,
                    creditado_centavos: 0,
                    diferenca_centavos: None,
                    pendente: previsto.is_none(),
                },
            );
        }
    }
    {
        let mut stmt = conn.prepare(
            "SELECT l.competencia, l.vinculo_id, l.natureza, sum(l.valor_centavos) FROM lancamento l
               JOIN vinculo v ON v.id = l.vinculo_id
              WHERE v.pessoa_id = ?1 AND l.natureza IN ('credito_va', 'credito_vt', 'adiantamento')
                AND l.origem = 'manual'
                AND (?2 IS NULL OR l.competencia >= ?2) AND (?3 IS NULL OR l.competencia <= ?3)
              GROUP BY 1, 2, 3",
        )?;
        let linhas: Vec<(String, String, String, i64)> = stmt
            .query_map(params![pessoa_id, de, ate], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<Result<_, _>>()?;
        for (comp, vinculo_id, natureza, soma) in linhas {
            let r = match natureza.as_str() {
                "credito_va" => Rubrica::Va,
                "credito_vt" => Rubrica::Vt,
                _ => Rubrica::Adiantamento,
            };
            mapa.entry((comp, vinculo_id.clone(), r))
                .or_insert(PrevistoCreditado {
                    rubrica: r,
                    vinculo_id,
                    item_id: None,
                    ajustado: false,
                    previsto_centavos: None,
                    creditado_centavos: 0,
                    diferenca_centavos: None,
                    pendente: false,
                })
                .creditado_centavos = soma;
        }
    }
    // Compensações lançadas (retificação depois do envio) contam como creditado da competência
    // de origem.
    {
        let mut stmt = conn.prepare(
            "SELECT p.competencia, p.vinculo_id, p.rubrica, sum(l.valor_centavos) FROM pendencia_compensacao p
               JOIN lancamento l ON l.id = p.lancamento_id JOIN vinculo v ON v.id = p.vinculo_id
              WHERE v.pessoa_id = ?1 AND p.estado = 'lancada'
                AND (?2 IS NULL OR p.competencia >= ?2) AND (?3 IS NULL OR p.competencia <= ?3)
              GROUP BY 1, 2, 3",
        )?;
        let linhas: Vec<(String, String, String, i64)> = stmt
            .query_map(params![pessoa_id, de, ate], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<Result<_, _>>()?;
        for (comp, vinculo_id, rubrica, soma) in linhas {
            let Some(r) = Rubrica::de_codigo(&rubrica) else { continue };
            mapa.entry((comp, vinculo_id.clone(), r))
                .or_insert(PrevistoCreditado {
                    rubrica: r,
                    vinculo_id,
                    item_id: None,
                    ajustado: false,
                    previsto_centavos: None,
                    creditado_centavos: 0,
                    diferenca_centavos: None,
                    pendente: false,
                })
                .creditado_centavos += soma;
        }
    }
    let mut por_comp: BTreeMap<String, Vec<PrevistoCreditado>> = BTreeMap::new();
    for ((comp, _, _), mut p) in mapa {
        p.diferenca_centavos = p.previsto_centavos.map(|v| p.creditado_centavos - v);
        por_comp.entry(comp).or_default().push(p);
    }
    Ok(PrevistoDaPessoa {
        pessoa_id: pessoa_id.to_string(),
        competencias: por_comp
            .into_iter()
            .rev()
            .map(|(competencia, itens)| CompetenciaPrevista { competencia, itens })
            .collect(),
    })
}

fn opt(v: Option<i64>) -> String {
    v.map(reais).unwrap_or_default()
}

/// Tabela da competência para CSV/XLSX (texto neutralizado; valores crus).
pub fn tabela(a: &Apuracao) -> Tabela {
    let titulos = [
        "Pessoa",
        "Matrícula",
        "VA base (R$)",
        "VA diferença (R$)",
        "VA creditado (R$)",
        "VA calculado (R$)",
        "VA ajuste (R$)",
        "VA final (R$)",
        "VT base (R$)",
        "VT diferença (R$)",
        "VT creditado (R$)",
        "VT dias",
        "VT final (R$)",
        "Adiantamento (R$)",
        "Pendências",
        "VA ajustado",
        "VA sem ajuste (R$)",
        "VT ajustado",
        "VT sem ajuste (R$)",
        "Adiantamento ajustado",
        "Adiantamento sem ajuste (R$)",
    ];
    let res = |i: &Option<ItemApuracao>| i.as_ref().and_then(|i| i.memoria.resultado);
    let ajustado = |i: &Option<ItemApuracao>| i.as_ref().filter(|i| i.ajustado).cloned();
    let selo = |i: &Option<ItemApuracao>| ajustado(i).map(|_| "sim".to_string()).unwrap_or_default();
    let sem_ajuste =
        |i: &Option<ItemApuracao>| ajustado(i).and_then(|i| i.memoria.sem_concessoes.or(i.valor_calculado));
    let linhas = a
        .linhas
        .iter()
        .map(|l| {
            let (va, vt) = (res(&l.va), res(&l.vt));
            let pendencias: Vec<String> = [&l.va, &l.vt, &l.adiantamento]
                .into_iter()
                .flatten()
                .flat_map(|i| {
                    i.pendencias.iter().map(move |p| format!("{}: {p}", i.rubrica.codigo().to_uppercase()))
                })
                .collect();
            vec![
                neutralizar(&l.nome),
                l.matricula.map(|m| m.to_string()).unwrap_or_default(),
                opt(va.map(|r| r.base_centavos)),
                opt(va.map(|r| r.diferenca_centavos)),
                opt(va.map(|r| r.creditado_centavos)),
                opt(l.va.as_ref().and_then(|i| i.valor_calculado)),
                opt(l.va.as_ref().and_then(|i| i.ajuste.as_ref().map(|a| a.valor_centavos))),
                opt(l.va.as_ref().and_then(|i| i.valor_final)),
                opt(vt.map(|r| r.base_centavos)),
                opt(vt.map(|r| r.diferenca_centavos)),
                opt(vt.map(|r| r.creditado_centavos)),
                vt.and_then(|r| r.dias).map(|d| d.to_string()).unwrap_or_default(),
                opt(l.vt.as_ref().and_then(|i| i.valor_final)),
                opt(l.adiantamento.as_ref().and_then(|i| i.valor_final)),
                neutralizar(&pendencias.join("; ")),
                selo(&l.va),
                opt(sem_ajuste(&l.va)),
                selo(&l.vt),
                opt(sem_ajuste(&l.vt)),
                selo(&l.adiantamento),
                opt(sem_ajuste(&l.adiantamento)),
            ]
        })
        .collect();
    Tabela { titulos: titulos.iter().map(|t| t.to_string()).collect(), linhas }
}
