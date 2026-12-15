//! F3, fatia 4 (D40): o pacote do "Lançamento de Rubricas" do Onvio. O ZERIS manda **horas** e
//! datas; o valor do holerite é da contabilidade.
//!
//! As células saem da escala ("quem trabalha") e das ocorrências. Cada versão aprovada do
//! fechamento guarda o seu pacote; sem aprovação, o cálculo é ao vivo, como rascunho.

use std::collections::BTreeMap;

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::{Date, Duration, PrimitiveDateTime, Time};
use zeris_dominio::escala::{self as dominio_escala, Horario};
use zeris_dominio::{Competencia, Papel, formatar_data};

use crate::erro::Erro;
use crate::escala::{MotivoEntrada, Quadro, listar_feriados};
use crate::parametros::{self, Chave};
use crate::pessoas::{Visibilidade, data_opcional, normalizar_busca};
use crate::relogio;

// =============================================================================================
// Vista
// =============================================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SituacaoPacote {
    /// Sem fechamento aprovado: calculado agora.
    Rascunho,
    /// Congelado na versão aprovada.
    Aprovado,
}

/// Uma parcela do "Como chegou".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ParcelaOnvio {
    /// `YYYY-MM-DD`.
    pub data: String,
    pub texto: String,
    pub minutos: i64,
}

/// Célula em horas.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CelulaHoras {
    pub minutos: i64,
    /// `hhh:mm`, como o Onvio pede; vazio quando é zero.
    pub texto: String,
    pub como_chegou: Vec<ParcelaOnvio>,
}

/// Rubrica 8792: quantidade e as datas que o diálogo do Onvio pede.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CelulaFaltas {
    pub dias: i64,
    /// `DD/MM/AAAA`.
    pub datas: Vec<String>,
}

/// As seis rubricas, na ordem da tela do Onvio.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CelulasOnvio {
    /// 25, adicional noturno.
    pub adicional_noturno: CelulaHoras,
    /// 200, horas extras 100%: extra em feriado.
    pub horas_extras_100: CelulaHoras,
    /// 8792, dias faltas.
    pub dias_faltas: CelulaFaltas,
    /// 8069, horas faltas parcial.
    pub horas_falta_parcial: CelulaHoras,
    /// 160, horas extras 60%: extra comum.
    pub horas_extras_60: CelulaHoras,
    /// 326, feriado trabalhado.
    pub feriado_trabalhado: CelulaHoras,
}

/// Uma linha do cálculo, como fica guardada.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinhaCalculada {
    pub vinculo_id: String,
    pub pessoa_id: String,
    pub nome: String,
    pub celulas: CelulasOnvio,
    /// O que o cálculo não conseguiu contar.
    pub avisos: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Calculo {
    pub linhas: Vec<LinhaCalculada>,
    pub avisos: Vec<String>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct LancadoOnvio {
    pub em: String,
    pub por: Option<String>,
    /// Alguma célula mudou depois de marcada como lançada.
    pub mudou: bool,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct LinhaOnvio {
    pub vinculo_id: String,
    pub pessoa_id: String,
    /// Em maiúsculas, como no Onvio.
    pub nome: String,
    pub celulas: CelulasOnvio,
    pub avisos: Vec<String>,
    pub lancado: Option<LancadoOnvio>,
    /// Aprovado: a escala ou as ocorrências mudaram depois (o pacote continua o da versão).
    pub mudou_depois_da_aprovacao: bool,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct PacoteOnvio {
    pub competencia: String,
    pub situacao: SituacaoPacote,
    pub versao: Option<i64>,
    pub avisos: Vec<String>,
    /// Em ordem alfabética.
    pub linhas: Vec<LinhaOnvio>,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct MarcarLancado {
    pub lancado: bool,
}

// =============================================================================================
// Cálculo
// =============================================================================================

fn hhh_mm(minutos: i64) -> String {
    if minutos == 0 { String::new() } else { format!("{:03}:{:02}", minutos / 60, minutos % 60) }
}

fn data(s: &str) -> Result<Date, Erro> {
    data_opcional(Some(s), "data")?.ok_or_else(|| Erro::interno("data vazia"))
}

fn br(d: Date) -> String {
    format!("{:02}/{:02}/{}", d.day(), u8::from(d.month()), d.year())
}

fn dia_mes(d: Date) -> String {
    format!("{:02}/{:02}", d.day(), u8::from(d.month()))
}

type Intervalo = (PrimitiveDateTime, PrimitiveDateTime);

fn minutos_em_comum(a: Intervalo, b: Intervalo) -> i64 {
    let ini = a.0.max(b.0);
    let fim = a.1.min(b.1);
    if fim > ini { (fim - ini).whole_minutes() } else { 0 }
}

/// Minutos do intervalo entre 22h e 5h (D40).
fn minutos_noturnos(x: Intervalo) -> i64 {
    let h = |hora| Time::from_hms(hora, 0, 0).unwrap_or(Time::MIDNIGHT);
    let mut total = 0;
    let mut dia = x.0.date().previous_day().unwrap_or(x.0.date());
    while dia <= x.1.date() {
        let amanha = dia.next_day().unwrap_or(dia);
        let janela = (PrimitiveDateTime::new(dia, h(22)), PrimitiveDateTime::new(amanha, h(5)));
        total += minutos_em_comum(x, janela);
        if amanha == dia {
            break;
        }
        dia = amanha;
    }
    total
}

/// Junta intervalos que se sobrepõem, para a mesma hora não contar duas vezes.
fn unir(mut v: Vec<Intervalo>) -> Vec<Intervalo> {
    v.sort();
    let mut saida: Vec<Intervalo> = Vec::with_capacity(v.len());
    for x in v {
        match saida.last_mut() {
            Some(u) if x.0 <= u.1 => u.1 = u.1.max(x.1),
            _ => saida.push(x),
        }
    }
    saida
}

/// O que se junta de um vínculo enquanto o mês é percorrido.
#[derive(Default)]
struct Acumulado {
    /// Intervalos que contam no noturno, pelo dia de início.
    noturno: BTreeMap<Date, Vec<Intervalo>>,
    /// Intervalos que contam no feriado trabalhado, pelo dia do feriado.
    feriado: BTreeMap<Date, Vec<Intervalo>>,
    extras_100: Vec<ParcelaOnvio>,
    extras_60: Vec<ParcelaOnvio>,
    faltas: Vec<Date>,
    parciais: Vec<ParcelaOnvio>,
    avisos: Vec<String>,
}

struct Vinculo {
    id: String,
    pessoa_id: String,
    nome: String,
}

fn vinculos_clt(conn: &Connection, ini: Date, fim: Date) -> Result<Vec<Vinculo>, Erro> {
    let mut stmt = conn.prepare(
        "SELECT v.id, p.id, p.nome FROM vinculo v JOIN pessoa p ON p.id = v.pessoa_id
          WHERE v.tipo = 'clt' AND p.mesclada_em IS NULL
            AND (v.inicio IS NULL OR v.inicio <= ?2)
            AND (v.encerramento IS NULL OR v.encerramento >= ?1)
            AND (v.encerramento_desconhecido = 0 OR v.ultima_informacao >= ?1)",
    )?;
    let mut v = stmt
        .query_map([formatar_data(ini), formatar_data(fim)], |r| {
            Ok(Vinculo { id: r.get(0)?, pessoa_id: r.get(1)?, nome: r.get(2)? })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    v.sort_by_cached_key(|v| (normalizar_busca(&v.nome), v.id.clone()));
    Ok(v)
}

/// O pacote como está agora (escala + ocorrências).
pub fn calcular(conn: &Connection, c: Competencia) -> Result<Calculo, Erro> {
    let ini = c.primeiro_dia();
    let fim = c.fim_exclusivo().previous_day().unwrap_or(ini);
    let vinculos = vinculos_clt(conn, ini, fim)?;
    let mut acc: BTreeMap<String, Acumulado> =
        vinculos.iter().map(|v| (v.id.clone(), Acumulado::default())).collect();
    let por_pessoa: BTreeMap<&str, &str> =
        vinculos.iter().map(|v| (v.pessoa_id.as_str(), v.id.as_str())).collect();

    let mut feriados: BTreeMap<Date, String> = BTreeMap::new();
    for ano in [ini.year(), fim.year()] {
        for f in listar_feriados(conn, Some(ano))? {
            feriados.insert(data(&f.data)?, f.nome);
        }
    }

    // Plantões: da véspera do mês (para o feriado no dia 1º) até o último dia.
    let quadro = Quadro::ler(conn)?;
    let vis = Visibilidade::de(Papel::Direcao);
    let mut dia = ini.previous_day().unwrap_or(ini);
    while dia <= fim {
        for p in quadro.plantoes_do_dia(vis, dia) {
            let (Some(a), Some(b)) =
                (dominio_escala::ler_instante(&p.inicio), dominio_escala::ler_instante(&p.fim))
            else {
                return Err(Erro::interno("plantão sem horário"));
            };
            let escalados = p.lider.iter().chain(p.membros.iter()).map(|m| (m, false));
            let entradas = p
                .entradas
                .iter()
                .filter_map(|e| e.pessoa.as_ref().map(|m| (m, e.motivo == MotivoEntrada::Extra)));
            for (m, e_extra) in escalados.chain(entradas).filter(|(m, _)| m.saida.is_none()) {
                let Some(x) = por_pessoa.get(m.pessoa_id.as_str()).and_then(|v| acc.get_mut(*v)) else {
                    continue;
                };
                // O extra entra pelo lançamento (turno e rubrica 200), não pelo plantão.
                if e_extra {
                    continue;
                }
                if dia >= ini {
                    x.noturno.entry(dia).or_default().push((a, b));
                }
                for f in [dia, dia.next_day().unwrap_or(dia)] {
                    if f >= ini && f <= fim && feriados.contains_key(&f) {
                        let meia_noite = PrimitiveDateTime::new(f, Time::MIDNIGHT);
                        let corte = (a.max(meia_noite), b.min(meia_noite + Duration::days(1)));
                        if corte.1 > corte.0 {
                            x.feriado.entry(f).or_default().push(corte);
                        }
                    }
                }
            }
        }
        dia = match dia.next_day() {
            Some(d) => d,
            None => break,
        };
    }

    ocorrencias(conn, c, &feriados, &mut acc)?;

    let mut avisos = Vec::new();
    let mut linhas = Vec::with_capacity(vinculos.len());
    for v in &vinculos {
        let Some(x) = acc.remove(&v.id) else { continue };
        linhas.push(linha(conn, v, x, &feriados, &mut avisos)?);
    }
    avisos.sort();
    avisos.dedup();
    Ok(Calculo { linhas, avisos })
}

/// Extras no holerite, faltas, faltas parciais e feriados registrados à mão.
fn ocorrencias(
    conn: &Connection,
    c: Competencia,
    feriados: &BTreeMap<Date, String>,
    acc: &mut BTreeMap<String, Acumulado>,
) -> Result<(), Erro> {
    let ini = c.primeiro_dia();
    let fim = c.fim_exclusivo().previous_day().unwrap_or(ini);
    let mut stmt = conn.prepare(
        "SELECT o.vinculo_id, t.efeito, d.data, d.hora_inicio, d.hora_fim, x.turno
           FROM ocorrencia o JOIN ocorrencia_tipo t ON t.id = o.tipo_id
           JOIN ocorrencia_dia d ON d.ocorrencia_id = o.id
           LEFT JOIN ocorrencia_extra x ON x.ocorrencia_id = o.id
          WHERE o.excluida_em IS NULL AND d.competencia = ?1 AND o.vinculo_id IS NOT NULL
            AND (t.efeito IN ('falta', 'feriado_trabalhado')
                 OR (t.efeito = 'extra' AND x.modalidade = 'interno_holerite'))
          ORDER BY d.data, o.id",
    )?;
    type Dia = (String, String, String, Option<String>, Option<String>, Option<String>);
    let dias: Vec<Dia> = stmt
        .query_map([c.to_string()], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))
        })?
        .collect::<Result<_, _>>()?;
    for (vinculo, efeito, d, hora_inicio, hora_fim, turno) in dias {
        let Some(x) = acc.get_mut(&vinculo) else { continue };
        let d = data(&d)?;
        let horario = match (&hora_inicio, &hora_fim) {
            (Some(a), Some(b)) => Horario::ler(a, b).map(|h| h.intervalo(d)),
            _ => None,
        };
        match efeito.as_str() {
            "falta" => x.faltas.push(d),
            "extra" => {
                let minutos = parametros::vigente(conn, Chave::ExtraHoleriteHoras, d)?
                    .map(|(_, h)| h * 60)
                    .unwrap_or_else(|| {
                        x.avisos.push(format!("extra de {} sem horas definidas", dia_mes(d)));
                        0
                    });
                // D40: o extra de Noite (19h–07h) conta no noturno; sem turno é Dia.
                if turno.as_deref() == Some("N")
                    && let Some(h) = Horario::ler("19:00", "07:00")
                {
                    x.noturno.entry(d).or_default().push(h.intervalo(d));
                }
                let feriado = feriados.get(&d);
                let texto = match feriado {
                    Some(n) => format!("extra em {} ({n})", dia_mes(d)),
                    None => format!("extra em {}", dia_mes(d)),
                };
                let parcela = ParcelaOnvio { data: formatar_data(d), texto, minutos };
                if feriado.is_some() {
                    x.extras_100.push(parcela);
                } else {
                    x.extras_60.push(parcela);
                }
            }
            _ => match horario {
                Some(h) => x.feriado.entry(d).or_default().push(h),
                None if !x.feriado.contains_key(&d) => x
                    .avisos
                    .push(format!("feriado trabalhado registrado em {} sem horário: confira", dia_mes(d))),
                None => {}
            },
        }
    }

    let mut stmt = conn.prepare(
        "SELECT o.vinculo_id, o.inicio, o.minutos FROM ocorrencia o JOIN ocorrencia_tipo t ON t.id = o.tipo_id
          WHERE o.excluida_em IS NULL AND t.efeito = 'falta_parcial' AND o.vinculo_id IS NOT NULL
            AND o.inicio BETWEEN ?1 AND ?2
          ORDER BY o.inicio, o.id",
    )?;
    let parciais: Vec<(String, String, Option<i64>)> = stmt
        .query_map([formatar_data(ini), formatar_data(fim)], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;
    for (vinculo, d, minutos) in parciais {
        let Some(x) = acc.get_mut(&vinculo) else { continue };
        let d = data(&d)?;
        match minutos {
            Some(m) => x.parciais.push(ParcelaOnvio {
                data: formatar_data(d),
                texto: format!("falta parcial em {}", dia_mes(d)),
                minutos: m,
            }),
            None => x.avisos.push(format!("falta parcial de {} sem duração", dia_mes(d))),
        }
    }
    Ok(())
}

fn horas(como_chegou: Vec<ParcelaOnvio>) -> CelulaHoras {
    let minutos = como_chegou.iter().map(|p| p.minutos).sum();
    CelulaHoras { minutos, texto: hhh_mm(minutos), como_chegou }
}

fn linha(
    conn: &Connection,
    v: &Vinculo,
    mut x: Acumulado,
    feriados: &BTreeMap<Date, String>,
    avisos: &mut Vec<String>,
) -> Result<LinhaCalculada, Erro> {
    // Noturno: cada dia de início com a regra vigente nele (52min30s = 1 hora, se reduzida).
    let mut noturno = Vec::new();
    let (mut reais, mut a_reduzir) = (0, 0);
    for (dia, intervalos) in std::mem::take(&mut x.noturno) {
        let minutos: i64 = unir(intervalos).into_iter().map(minutos_noturnos).sum();
        if minutos == 0 {
            continue;
        }
        let reduzida = match parametros::vigente(conn, Chave::NoturnoHoraReduzida, dia)? {
            Some((_, v)) => v == 1,
            None => {
                avisos.push("noturno_hora_reduzida sem valor no período: contado em hora de relógio".into());
                false
            }
        };
        if reduzida {
            a_reduzir += minutos;
        } else {
            reais += minutos;
        }
        noturno.push(ParcelaOnvio {
            data: formatar_data(dia),
            texto: format!("22h às 5h em {}", dia_mes(dia)),
            minutos,
        });
    }
    let total = reais + (a_reduzir * 8 + 3) / 7;
    if a_reduzir > 0 {
        noturno.push(ParcelaOnvio {
            data: noturno.last().map_or_else(String::new, |p| p.data.clone()),
            texto: "hora noturna reduzida (52min30s)".into(),
            minutos: total - reais - a_reduzir,
        });
    }

    let feriado = x
        .feriado
        .into_iter()
        .map(|(dia, intervalos)| ParcelaOnvio {
            data: formatar_data(dia),
            texto: format!("{} em {}", feriados.get(&dia).map_or("feriado", String::as_str), dia_mes(dia)),
            minutos: unir(intervalos).into_iter().map(|(a, b)| (b - a).whole_minutes()).sum(),
        })
        .collect();

    x.faltas.sort();
    x.faltas.dedup();
    Ok(LinhaCalculada {
        vinculo_id: v.id.clone(),
        pessoa_id: v.pessoa_id.clone(),
        nome: v.nome.to_uppercase(),
        celulas: CelulasOnvio {
            adicional_noturno: horas(noturno),
            horas_extras_100: horas(x.extras_100),
            dias_faltas: CelulaFaltas {
                dias: i64::try_from(x.faltas.len()).unwrap_or(0),
                datas: x.faltas.into_iter().map(br).collect(),
            },
            horas_falta_parcial: horas(x.parciais),
            horas_extras_60: horas(x.extras_60),
            feriado_trabalhado: horas(feriado),
        },
        avisos: x.avisos,
    })
}

// =============================================================================================
// Pacote, congelamento e marca de "lançado"
// =============================================================================================

/// Quem teve alguma célula mudada desde a última versão aprovada: `(nome, números de agora)`.
pub(crate) fn mudancas(conn: &Connection, c: Competencia) -> Result<Vec<(String, String)>, Erro> {
    let Some((_, guardado)) = congelado(conn, c)? else {
        return Ok(Vec::new());
    };
    let mut antes: BTreeMap<String, (String, String)> =
        guardado.linhas.into_iter().map(|l| (l.vinculo_id, (l.nome, marca(&l.celulas)))).collect();
    let mut saida = Vec::new();
    for l in calcular(conn, c)?.linhas {
        let agora = marca(&l.celulas);
        if antes.remove(&l.vinculo_id).is_none_or(|(_, m)| m != agora) {
            saida.push((l.nome, agora));
        }
    }
    saida.extend(antes.into_values().map(|(nome, _)| (nome, String::new())));
    saida.sort();
    Ok(saida)
}

/// Guarda o pacote junto da versão do fechamento (aprovar e retificar).
pub(crate) fn congelar(tx: &Transaction<'_>, c: Competencia, versao: i64) -> Result<(), Erro> {
    let calculo = calcular(tx, c)?;
    let conteudo = serde_json::to_string(&calculo).map_err(|e| Erro::interno(e.to_string()))?;
    tx.execute(
        "INSERT INTO fechamento_onvio (competencia, versao, conteudo, criado_em) VALUES (?1, ?2, ?3, ?4)",
        params![c.to_string(), versao, conteudo, relogio::agora()],
    )?;
    Ok(())
}

fn congelado(conn: &Connection, c: Competencia) -> Result<Option<(i64, Calculo)>, Erro> {
    let linha: Option<(i64, String)> = conn
        .query_row(
            "SELECT versao, conteudo FROM fechamento_onvio WHERE competencia = ?1 ORDER BY versao DESC LIMIT 1",
            [c.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    linha
        .map(|(v, t)| {
            let calculo =
                serde_json::from_str(&t).map_err(|e| Erro::interno(format!("pacote guardado: {e}")))?;
            Ok((v, calculo))
        })
        .transpose()
}

/// Versão pedida (ou a última) do pacote congelado.
pub(crate) fn versao_congelada(
    conn: &Connection,
    c: Competencia,
    versao: Option<i64>,
) -> Result<Option<(i64, Calculo)>, Erro> {
    match versao {
        None => congelado(conn, c),
        Some(v) => Ok(congelado_na_versao(conn, c, v)?.map(|calculo| (v, calculo))),
    }
}

pub(crate) fn congelado_na_versao(
    conn: &Connection,
    c: Competencia,
    versao: i64,
) -> Result<Option<Calculo>, Erro> {
    let texto: Option<String> = conn
        .query_row(
            "SELECT conteudo FROM fechamento_onvio WHERE competencia = ?1 AND versao = ?2",
            params![c.to_string(), versao],
            |r| r.get(0),
        )
        .optional()?;
    texto
        .map(|t| serde_json::from_str(&t).map_err(|e| Erro::interno(format!("pacote guardado: {e}"))))
        .transpose()
}

/// Os números de uma linha (sem os textos), para saber se mudou.
fn marca(c: &CelulasOnvio) -> String {
    json!([
        c.adicional_noturno.minutos,
        c.horas_extras_100.minutos,
        c.dias_faltas.datas,
        c.horas_falta_parcial.minutos,
        c.horas_extras_60.minutos,
        c.feriado_trabalhado.minutos
    ])
    .to_string()
}

pub fn pacote(conn: &Connection, c: Competencia) -> Result<PacoteOnvio, Erro> {
    let vivo = calcular(conn, c)?;
    let (situacao, versao, calculo) = match congelado(conn, c)? {
        Some((v, guardado)) => (SituacaoPacote::Aprovado, Some(v), guardado),
        None => (SituacaoPacote::Rascunho, None, vivo.clone()),
    };
    let mut avisos = calculo.avisos.clone();
    if situacao == SituacaoPacote::Rascunho {
        avisos.insert(0, "rascunho: o fechamento da competência ainda não foi aprovado".into());
    }
    let agora: BTreeMap<&str, String> =
        vivo.linhas.iter().map(|l| (l.vinculo_id.as_str(), marca(&l.celulas))).collect();
    if situacao == SituacaoPacote::Aprovado
        && vivo.linhas.iter().any(|l| !calculo.linhas.iter().any(|g| g.vinculo_id == l.vinculo_id))
    {
        avisos.push("há vínculo CLT que não estava na versão aprovada".into());
    }

    let mut stmt = conn.prepare(
        "SELECT l.vinculo_id, l.conteudo, l.lancado_em, u.nome FROM onvio_lancado l
           LEFT JOIN usuario u ON u.id = l.lancado_por WHERE l.competencia = ?1",
    )?;
    let marcas: BTreeMap<String, (String, String, Option<String>)> = stmt
        .query_map([c.to_string()], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?))))?
        .collect::<Result<_, _>>()?;

    let linhas = calculo
        .linhas
        .into_iter()
        .map(|l| {
            let guardada = marca(&l.celulas);
            let lancado = marcas.get(&l.vinculo_id).map(|(conteudo, em, por)| LancadoOnvio {
                em: em.clone(),
                por: por.clone(),
                mudou: *conteudo != guardada,
            });
            LinhaOnvio {
                mudou_depois_da_aprovacao: situacao == SituacaoPacote::Aprovado
                    && agora.get(l.vinculo_id.as_str()) != Some(&guardada),
                vinculo_id: l.vinculo_id,
                pessoa_id: l.pessoa_id,
                nome: l.nome,
                celulas: l.celulas,
                avisos: l.avisos,
                lancado,
            }
        })
        .collect();
    Ok(PacoteOnvio { competencia: c.to_string(), situacao, versao, avisos, linhas })
}

pub fn marcar_lancado(
    tx: &Transaction<'_>,
    usuario_id: &str,
    c: Competencia,
    vinculo_id: &str,
    m: &MarcarLancado,
) -> Result<PacoteOnvio, Erro> {
    let linha =
        pacote(tx, c)?.linhas.into_iter().find(|l| l.vinculo_id == vinculo_id).ok_or(Erro::NaoEncontrado)?;
    if m.lancado {
        tx.execute(
            "INSERT INTO onvio_lancado (competencia, vinculo_id, conteudo, lancado_em, lancado_por)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (competencia, vinculo_id) DO UPDATE SET conteudo = excluded.conteudo,
                 lancado_em = excluded.lancado_em, lancado_por = excluded.lancado_por",
            params![c.to_string(), vinculo_id, marca(&linha.celulas), relogio::agora(), usuario_id],
        )?;
    } else {
        tx.execute(
            "DELETE FROM onvio_lancado WHERE competencia = ?1 AND vinculo_id = ?2",
            params![c.to_string(), vinculo_id],
        )?;
    }
    crate::ficha::auditar(
        tx,
        "mudanca",
        "onvio_lancado",
        &format!("{c}:{vinculo_id}"),
        usuario_id,
        Some(json!({ "lancado": linha.lancado.is_some() })),
        Some(json!({ "lancado": m.lancado })),
    )?;
    pacote(tx, c)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn intervalo(dia: u8, inicio: &str, fim: &str) -> Intervalo {
        let d = Date::from_calendar_date(2026, time::Month::December, dia).unwrap();
        Horario::ler(inicio, fim).unwrap().intervalo(d)
    }

    #[test]
    fn noturno_conta_das_22_as_5_e_formata_como_o_onvio() {
        assert_eq!(minutos_noturnos(intervalo(10, "19:00", "07:00")), 420);
        assert_eq!(minutos_noturnos(intervalo(10, "07:00", "19:00")), 0);
        assert_eq!(minutos_noturnos(intervalo(10, "00:00", "08:00")), 300);
        assert_eq!(minutos_noturnos(intervalo(10, "14:00", "23:30")), 90);
        assert_eq!((hhh_mm(0), hhh_mm(240), hhh_mm(6030)), (String::new(), "004:00".into(), "100:30".into()));
    }
}
