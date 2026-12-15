//! Folha do mês (F3, fatia 4; D40, D44): o que se digita no sistema de folha. O ZERIS manda
//! **horas** e datas; o valor do holerite é da contabilidade.
//!
//! As células saem da escala ("quem trabalha") e das ocorrências. Cada versão aprovada do
//! fechamento guarda a sua folha; sem aprovação, o cálculo é ao vivo, como rascunho.

use std::collections::BTreeMap;

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::{Date, Duration, PrimitiveDateTime, Time};
use zeris_dominio::escala::{self as dominio_escala, Horario};
use zeris_dominio::ficha::TipoFeriado;
use zeris_dominio::{Competencia, Papel, formatar_data};

use crate::apuracao::ConcessaoAplicada;
use crate::concessoes::{self, Concessao, TipoConcessao};
use crate::erro::Erro;
use crate::escala::{MotivoEntrada, Quadro, listar_feriados};
use crate::folha_rubricas::{self, ColunaFolha, MedidaFolha};
use crate::parametros::{self, Chave};
use crate::pessoas::{Visibilidade, data_opcional, normalizar_busca};
use crate::relogio;

// =============================================================================================
// Vista
// =============================================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SituacaoFolha {
    /// Sem fechamento aprovado: calculado agora.
    Rascunho,
    /// Congelado na versão aprovada.
    Aprovado,
}

/// Uma parcela do "Como chegou".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ParcelaFolha {
    /// `YYYY-MM-DD`.
    pub data: String,
    pub texto: String,
    pub minutos: i64,
}

/// Célula em horas.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CelulaHoras {
    pub minutos: i64,
    /// `hhh:mm`; vazio quando é zero.
    pub texto: String,
    pub como_chegou: Vec<ParcelaFolha>,
}

/// Dias de falta: quantidade e as datas.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CelulaFaltas {
    pub dias: i64,
    /// `DD/MM/AAAA`.
    pub datas: Vec<String>,
}

/// Uma célula por medida (`MedidaFolha`); a ordem, o rótulo e o código vêm em `colunas`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CelulasFolha {
    pub adicional_noturno: CelulaHoras,
    /// Extra em feriado.
    #[serde(alias = "horas_extras_100")]
    pub he_feriado: CelulaHoras,
    pub dias_faltas: CelulaFaltas,
    pub horas_falta_parcial: CelulaHoras,
    /// Extra fora de feriado.
    #[serde(alias = "horas_extras_60")]
    pub he_comum: CelulaHoras,
    pub feriado_trabalhado: CelulaHoras,
}

/// Concessões (D46) numa célula: o selo "Ajustado".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AjusteCelula {
    pub medida: MedidaFolha,
    /// Sem as concessões: minutos, ou dias em `dias_faltas`.
    pub calculado: i64,
    /// Como ficou, na mesma unidade.
    pub valor: i64,
    pub concessoes: Vec<ConcessaoAplicada>,
    /// O calculado mudou depois de concedido o valor final.
    pub revisar: bool,
}

/// Uma linha do cálculo, como fica guardada.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinhaCalculada {
    pub vinculo_id: String,
    pub pessoa_id: String,
    pub nome: String,
    pub celulas: CelulasFolha,
    /// O que o cálculo não conseguiu contar.
    pub avisos: Vec<String>,
    #[serde(default)]
    pub ajustes: Vec<AjusteCelula>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Calculo {
    /// Vazio nas folhas congeladas antes de as colunas serem guardadas.
    #[serde(default)]
    pub colunas: Vec<ColunaFolha>,
    pub linhas: Vec<LinhaCalculada>,
    pub avisos: Vec<String>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct LancadoFolha {
    pub em: String,
    pub por: Option<String>,
    /// Alguma célula mudou depois de marcada como lançada.
    pub mudou: bool,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct LinhaFolha {
    pub vinculo_id: String,
    pub pessoa_id: String,
    /// Em maiúsculas.
    pub nome: String,
    pub celulas: CelulasFolha,
    pub avisos: Vec<String>,
    /// Células com o selo "Ajustado".
    pub ajustes: Vec<AjusteCelula>,
    pub lancado: Option<LancadoFolha>,
    /// Aprovado: a escala ou as ocorrências mudaram depois (a folha continua a da versão).
    pub mudou_depois_da_aprovacao: bool,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct FolhaDoMes {
    pub competencia: String,
    pub situacao: SituacaoFolha,
    pub versao: Option<i64>,
    pub avisos: Vec<String>,
    /// As rubricas da folha: as da versão aprovada, ou as vigentes no rascunho.
    pub colunas: Vec<ColunaFolha>,
    /// Em ordem alfabética.
    pub linhas: Vec<LinhaFolha>,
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
    extras_feriado: Vec<ParcelaFolha>,
    extras_comuns: Vec<ParcelaFolha>,
    faltas: Vec<Date>,
    parciais: Vec<ParcelaFolha>,
    avisos: Vec<String>,
    /// O que o perdão tirou, para mostrar o calculado.
    faltas_abonadas: Vec<Date>,
    parciais_abonadas: Vec<(i64, ConcessaoAplicada)>,
    abonos_faltas: Vec<ConcessaoAplicada>,
}

struct Vinculo {
    id: String,
    pessoa_id: String,
    nome: String,
}

fn vinculos_clt(conn: &Connection, ini: Date, fim: Date) -> Result<Vec<Vinculo>, Erro> {
    let nao_afastado = crate::ocorrencias::nao_afastado_o_periodo("?1", "?2");
    let mut stmt = conn.prepare(&format!(
        "SELECT v.id, p.id, p.nome FROM vinculo v JOIN pessoa p ON p.id = v.pessoa_id
          WHERE v.tipo = 'clt' AND p.mesclada_em IS NULL
            AND v.inicio IS NOT NULL AND v.inicio <= ?2
            AND (v.encerramento IS NULL OR v.encerramento >= ?1)
            AND (v.encerramento_desconhecido = 0 OR v.ultima_informacao >= ?1)
            AND EXISTS (SELECT 1 FROM vinculo_escala s
                 WHERE s.vinculo_id = v.id AND s.inicio <= ?2 AND (s.fim IS NULL OR s.fim > ?1))
            AND {nao_afastado}"
    ))?;
    let mut v = stmt
        .query_map([formatar_data(ini), formatar_data(fim)], |r| {
            Ok(Vinculo { id: r.get(0)?, pessoa_id: r.get(1)?, nome: r.get(2)? })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    v.sort_by_cached_key(|v| (normalizar_busca(&v.nome), v.id.clone()));
    Ok(v)
}

/// Vínculo ativo sem admissão: fica fora dos benefícios e da folha até a data ser informada (D47).
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct VinculoSemAdmissao {
    pub vinculo_id: String,
    pub pessoa_id: String,
    pub nome: String,
    /// `clt`, `informal` ou `contrato`.
    pub tipo: String,
}

pub(crate) fn sem_admissao(conn: &Connection) -> Result<Vec<VinculoSemAdmissao>, Erro> {
    let mut stmt = conn.prepare(
        "SELECT v.id, p.id, p.nome, v.tipo FROM vinculo v JOIN pessoa p ON p.id = v.pessoa_id
          WHERE v.tipo <> 'externo_extra' AND p.mesclada_em IS NULL AND v.inicio IS NULL
            AND v.encerramento IS NULL AND v.encerramento_desconhecido = 0",
    )?;
    let mut v = stmt
        .query_map([], |r| {
            Ok(VinculoSemAdmissao {
                vinculo_id: r.get(0)?,
                pessoa_id: r.get(1)?,
                nome: r.get(2)?,
                tipo: r.get(3)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    v.sort_by_cached_key(|v| (normalizar_busca(&v.nome), v.vinculo_id.clone()));
    Ok(v)
}

/// CLT que entraria no mês mas não tem escala nele: fica de fora até ela ser definida (D48).
pub(crate) fn sem_escala(conn: &Connection, c: Competencia) -> Result<Vec<VinculoSemAdmissao>, Erro> {
    let nao_afastado = crate::ocorrencias::nao_afastado_o_periodo("?1", "date(?2, '-1 day')");
    let mut stmt = conn.prepare(&format!(
        "SELECT v.id, p.id, p.nome, v.tipo FROM vinculo v JOIN pessoa p ON p.id = v.pessoa_id
          WHERE v.tipo = 'clt' AND p.mesclada_em IS NULL AND v.inicio IS NOT NULL AND v.inicio < ?2
            AND (v.encerramento IS NULL OR v.encerramento >= ?1)
            AND (v.encerramento_desconhecido = 0 OR v.ultima_informacao >= ?1)
            AND NOT EXISTS (SELECT 1 FROM vinculo_escala s
                 WHERE s.vinculo_id = v.id AND s.inicio < ?2 AND (s.fim IS NULL OR s.fim > ?1))
            AND {nao_afastado}"
    ))?;
    let mes = [formatar_data(c.primeiro_dia()), formatar_data(c.fim_exclusivo())];
    let mut v = stmt
        .query_map(mes, |r| {
            Ok(VinculoSemAdmissao {
                vinculo_id: r.get(0)?,
                pessoa_id: r.get(1)?,
                nome: r.get(2)?,
                tipo: r.get(3)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    v.sort_by_cached_key(|v| (normalizar_busca(&v.nome), v.vinculo_id.clone()));
    Ok(v)
}

/// A folha como está agora (escala + ocorrências).
pub fn calcular(conn: &Connection, c: Competencia) -> Result<Calculo, Erro> {
    let concedidas = concessoes::ativas(conn, c)?;
    let mut calculo = sem_valores(conn, c, &concedidas)?;
    for l in &mut calculo.linhas {
        let vinculo = l.vinculo_id.clone();
        for x in concedidas.iter().filter(|x| x.vinculo_id == vinculo && x.tipo == TipoConcessao::Valor) {
            if let (Some(medida), Some(valor)) = (x.medida, x.valor) {
                fixar(l, x, medida, valor, c);
            }
        }
    }
    Ok(calculo)
}

/// A célula sem o valor final concedido (com os perdões): é sobre ela que se concede.
pub(crate) fn calculado(
    conn: &Connection,
    c: Competencia,
    vinculo_id: &str,
    medida: MedidaFolha,
) -> Result<Option<i64>, Erro> {
    let concedidas = concessoes::ativas(conn, c)?;
    Ok(sem_valores(conn, c, &concedidas)?
        .linhas
        .iter()
        .find(|l| l.vinculo_id == vinculo_id)
        .map(|l| numero(&l.celulas, medida)))
}

fn numero(c: &CelulasFolha, medida: MedidaFolha) -> i64 {
    match medida {
        MedidaFolha::AdicionalNoturno => c.adicional_noturno.minutos,
        MedidaFolha::HeFeriado => c.he_feriado.minutos,
        MedidaFolha::DiasFaltas => c.dias_faltas.dias,
        MedidaFolha::HorasFaltaParcial => c.horas_falta_parcial.minutos,
        MedidaFolha::HeComum => c.he_comum.minutos,
        MedidaFolha::FeriadoTrabalhado => c.feriado_trabalhado.minutos,
    }
}

/// Põe o valor final concedido na célula, guardando o calculado.
fn fixar(l: &mut LinhaCalculada, x: &Concessao, medida: MedidaFolha, valor: i64, c: Competencia) {
    let antes = numero(&l.celulas, medida);
    let celula = match medida {
        MedidaFolha::AdicionalNoturno => Some(&mut l.celulas.adicional_noturno),
        MedidaFolha::HeFeriado => Some(&mut l.celulas.he_feriado),
        MedidaFolha::DiasFaltas => None,
        MedidaFolha::HorasFaltaParcial => Some(&mut l.celulas.horas_falta_parcial),
        MedidaFolha::HeComum => Some(&mut l.celulas.he_comum),
        MedidaFolha::FeriadoTrabalhado => Some(&mut l.celulas.feriado_trabalhado),
    };
    match celula {
        None => l.celulas.dias_faltas.dias = valor,
        Some(h) => {
            h.como_chegou.push(ParcelaFolha {
                data: formatar_data(c.primeiro_dia()),
                texto: format!("Ajustado: valor final concedido ({})", x.motivo),
                minutos: valor - h.minutos,
            });
            h.minutos = valor;
            h.texto = hhh_mm(valor);
        }
    }
    let texto = match medida {
        MedidaFolha::DiasFaltas => format!("Valor final concedido: {valor} dia(s)"),
        _ => format!("Valor final concedido: {}", if valor == 0 { "0".into() } else { hhh_mm(valor) }),
    };
    let aplicada = ConcessaoAplicada::nova(x, texto);
    let revisar = x.calculado != Some(antes);
    match l.ajustes.iter_mut().find(|a| a.medida == medida) {
        Some(a) => {
            a.valor = valor;
            a.revisar = revisar;
            a.concessoes.push(aplicada);
        }
        None => l.ajustes.push(AjusteCelula {
            medida,
            calculado: antes,
            valor,
            concessoes: vec![aplicada],
            revisar,
        }),
    }
}

fn sem_valores(conn: &Connection, c: Competencia, concedidas: &[Concessao]) -> Result<Calculo, Erro> {
    let ini = c.primeiro_dia();
    let fim = c.fim_exclusivo().previous_day().unwrap_or(ini);
    let vinculos = vinculos_clt(conn, ini, fim)?;
    let mut acc: BTreeMap<String, Acumulado> =
        vinculos.iter().map(|v| (v.id.clone(), Acumulado::default())).collect();
    let por_pessoa: BTreeMap<&str, &str> =
        vinculos.iter().map(|v| (v.pessoa_id.as_str(), v.id.as_str())).collect();

    let mut feriados: BTreeMap<Date, String> = BTreeMap::new();
    for ano in [ini.year(), fim.year()] {
        for f in listar_feriados(conn, Some(ano))?.into_iter().filter(|f| f.tipo == TipoFeriado::Feriado) {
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
                // O extra entra pelo lançamento (turno e coluna de extra), não pelo plantão.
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

    ocorrencias(conn, c, &feriados, concedidas, &mut acc)?;

    let mut avisos = Vec::new();
    let mut linhas = Vec::with_capacity(vinculos.len());
    for v in &vinculos {
        let Some(x) = acc.remove(&v.id) else { continue };
        linhas.push(linha(conn, v, x, &feriados, &mut avisos)?);
    }
    let sem_admissao = sem_admissao(conn)?.into_iter().filter(|v| v.tipo == "clt").count();
    if sem_admissao > 0 {
        avisos.push(format!("{sem_admissao} vínculo(s) CLT com a admissão a confirmar ficaram de fora"));
    }
    let sem_escala = sem_escala(conn, c)?.len();
    if sem_escala > 0 {
        avisos.push(format!("{sem_escala} vínculo(s) CLT com a escala a definir ficaram de fora"));
    }
    avisos.sort();
    avisos.dedup();
    Ok(Calculo { colunas: folha_rubricas::vigentes(conn)?.colunas, linhas, avisos })
}

/// Extras no holerite, faltas, faltas parciais e feriados registrados à mão.
fn ocorrencias(
    conn: &Connection,
    c: Competencia,
    feriados: &BTreeMap<Date, String>,
    concedidas: &[Concessao],
    acc: &mut BTreeMap<String, Acumulado>,
) -> Result<(), Erro> {
    let perdoada = |id: &str| {
        concedidas
            .iter()
            .find(|x| x.ocorrencia_id.as_deref() == Some(id) && x.alcance.is_some_and(|a| a.na_folha()))
    };
    let ini = c.primeiro_dia();
    let fim = c.fim_exclusivo().previous_day().unwrap_or(ini);
    let mut stmt = conn.prepare(
        "SELECT o.vinculo_id, t.efeito, d.data, d.hora_inicio, d.hora_fim, x.turno, o.id
           FROM ocorrencia o JOIN ocorrencia_tipo t ON t.id = o.tipo_id
           JOIN ocorrencia_dia d ON d.ocorrencia_id = o.id
           LEFT JOIN ocorrencia_extra x ON x.ocorrencia_id = o.id
          WHERE o.excluida_em IS NULL AND d.competencia = ?1 AND o.vinculo_id IS NOT NULL
            AND (t.efeito IN ('falta', 'feriado_trabalhado')
                 OR (t.efeito = 'extra' AND x.modalidade = 'interno_holerite'))
          ORDER BY d.data, o.id",
    )?;
    type Dia = (String, String, String, Option<String>, Option<String>, Option<String>, String);
    let dias: Vec<Dia> = stmt
        .query_map([c.to_string()], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?))
        })?
        .collect::<Result<_, _>>()?;
    for (vinculo, efeito, d, hora_inicio, hora_fim, turno, ocorrencia) in dias {
        let Some(x) = acc.get_mut(&vinculo) else { continue };
        let d = data(&d)?;
        let horario = match (&hora_inicio, &hora_fim) {
            (Some(a), Some(b)) => Horario::ler(a, b).map(|h| h.intervalo(d)),
            _ => None,
        };
        match efeito.as_str() {
            "falta" => match perdoada(&ocorrencia) {
                Some(p) => {
                    x.faltas_abonadas.push(d);
                    x.abonos_faltas.push(ConcessaoAplicada::nova(p, format!("Perdoada: falta de {}", br(d))));
                }
                None => x.faltas.push(d),
            },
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
                let parcela = ParcelaFolha { data: formatar_data(d), texto, minutos };
                if feriado.is_some() {
                    x.extras_feriado.push(parcela);
                } else {
                    x.extras_comuns.push(parcela);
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
        "SELECT o.vinculo_id, o.inicio, o.minutos, o.id FROM ocorrencia o JOIN ocorrencia_tipo t ON t.id = o.tipo_id
          WHERE o.excluida_em IS NULL AND t.efeito = 'falta_parcial' AND o.vinculo_id IS NOT NULL
            AND o.inicio BETWEEN ?1 AND ?2
          ORDER BY o.inicio, o.id",
    )?;
    let parciais: Vec<(String, String, Option<i64>, String)> = stmt
        .query_map([formatar_data(ini), formatar_data(fim)], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?
        .collect::<Result<_, _>>()?;
    for (vinculo, d, minutos, ocorrencia) in parciais {
        let Some(x) = acc.get_mut(&vinculo) else { continue };
        let d = data(&d)?;
        if let Some(p) = perdoada(&ocorrencia) {
            let texto = format!("Perdoada: falta parcial de {}", br(d));
            x.parciais_abonadas.push((minutos.unwrap_or(0), ConcessaoAplicada::nova(p, texto)));
            continue;
        }
        match minutos {
            Some(m) => x.parciais.push(ParcelaFolha {
                data: formatar_data(d),
                texto: format!("falta parcial em {}", dia_mes(d)),
                minutos: m,
            }),
            None => x.avisos.push(format!("falta parcial de {} sem duração", dia_mes(d))),
        }
    }
    Ok(())
}

fn horas(como_chegou: Vec<ParcelaFolha>) -> CelulaHoras {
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
        noturno.push(ParcelaFolha {
            data: formatar_data(dia),
            texto: format!("22h às 5h em {}", dia_mes(dia)),
            minutos,
        });
    }
    let total = reais + (a_reduzir * 8 + 3) / 7;
    if a_reduzir > 0 {
        noturno.push(ParcelaFolha {
            data: noturno.last().map_or_else(String::new, |p| p.data.clone()),
            texto: "hora noturna reduzida (52min30s)".into(),
            minutos: total - reais - a_reduzir,
        });
    }

    let feriado = x
        .feriado
        .into_iter()
        .map(|(dia, intervalos)| ParcelaFolha {
            data: formatar_data(dia),
            texto: format!("{} em {}", feriados.get(&dia).map_or("feriado", String::as_str), dia_mes(dia)),
            minutos: unir(intervalos).into_iter().map(|(a, b)| (b - a).whole_minutes()).sum(),
        })
        .collect();

    x.faltas.sort();
    x.faltas.dedup();
    let dias = i64::try_from(x.faltas.len()).unwrap_or(0);
    let mut ajustes = Vec::new();
    if !x.abonos_faltas.is_empty() {
        let mut antes = x.faltas.clone();
        antes.extend(x.faltas_abonadas);
        antes.sort();
        antes.dedup();
        ajustes.push(AjusteCelula {
            medida: MedidaFolha::DiasFaltas,
            calculado: i64::try_from(antes.len()).unwrap_or(0),
            valor: dias,
            concessoes: x.abonos_faltas,
            revisar: false,
        });
    }
    if !x.parciais_abonadas.is_empty() {
        let valor: i64 = x.parciais.iter().map(|p| p.minutos).sum();
        let (minutos, concessoes): (Vec<i64>, Vec<ConcessaoAplicada>) =
            x.parciais_abonadas.into_iter().unzip();
        ajustes.push(AjusteCelula {
            medida: MedidaFolha::HorasFaltaParcial,
            calculado: valor + minutos.iter().sum::<i64>(),
            valor,
            concessoes,
            revisar: false,
        });
    }
    Ok(LinhaCalculada {
        vinculo_id: v.id.clone(),
        pessoa_id: v.pessoa_id.clone(),
        nome: v.nome.to_uppercase(),
        celulas: CelulasFolha {
            adicional_noturno: horas(noturno),
            he_feriado: horas(x.extras_feriado),
            dias_faltas: CelulaFaltas { dias, datas: x.faltas.into_iter().map(br).collect() },
            horas_falta_parcial: horas(x.parciais),
            he_comum: horas(x.extras_comuns),
            feriado_trabalhado: horas(feriado),
        },
        avisos: x.avisos,
        ajustes,
    })
}

// =============================================================================================
// Folha, congelamento e marca de "lançado"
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

/// Guarda a folha junto da versão do fechamento (aprovar e retificar).
pub(crate) fn congelar(tx: &Transaction<'_>, c: Competencia, versao: i64) -> Result<(), Erro> {
    let calculo = calcular(tx, c)?;
    let conteudo = serde_json::to_string(&calculo).map_err(|e| Erro::interno(e.to_string()))?;
    tx.execute(
        "INSERT INTO fechamento_folha (competencia, versao, conteudo, criado_em) VALUES (?1, ?2, ?3, ?4)",
        params![c.to_string(), versao, conteudo, relogio::agora()],
    )?;
    Ok(())
}

fn congelado(conn: &Connection, c: Competencia) -> Result<Option<(i64, Calculo)>, Erro> {
    let linha: Option<(i64, String)> = conn
        .query_row(
            "SELECT versao, conteudo FROM fechamento_folha WHERE competencia = ?1 ORDER BY versao DESC LIMIT 1",
            [c.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    linha
        .map(|(v, t)| {
            let calculo =
                serde_json::from_str(&t).map_err(|e| Erro::interno(format!("folha guardada: {e}")))?;
            Ok((v, calculo))
        })
        .transpose()
}

/// Versão pedida (ou a última) da folha congelada.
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
            "SELECT conteudo FROM fechamento_folha WHERE competencia = ?1 AND versao = ?2",
            params![c.to_string(), versao],
            |r| r.get(0),
        )
        .optional()?;
    texto
        .map(|t| serde_json::from_str(&t).map_err(|e| Erro::interno(format!("folha guardada: {e}"))))
        .transpose()
}

/// As colunas guardadas; as folhas antigas, sem elas, usam a configuração inicial.
pub(crate) fn colunas_de(conn: &Connection, guardadas: Vec<ColunaFolha>) -> Result<Vec<ColunaFolha>, Erro> {
    if guardadas.is_empty() { folha_rubricas::iniciais(conn) } else { Ok(guardadas) }
}

/// Os números de uma linha (sem os textos), para saber se mudou.
fn marca(c: &CelulasFolha) -> String {
    json!([
        c.adicional_noturno.minutos,
        c.he_feriado.minutos,
        c.dias_faltas.datas,
        c.horas_falta_parcial.minutos,
        c.he_comum.minutos,
        c.feriado_trabalhado.minutos
    ])
    .to_string()
}

/// Quantas células têm o selo "Ajustado" (na versão aprovada, se houver).
pub(crate) fn ajustadas(conn: &Connection, c: Competencia) -> Result<i64, Erro> {
    let calculo = match congelado(conn, c)? {
        Some((_, guardado)) => guardado,
        None => calcular(conn, c)?,
    };
    Ok(calculo.linhas.iter().map(|l| l.ajustes.len() as i64).sum())
}

pub fn do_mes(conn: &Connection, c: Competencia) -> Result<FolhaDoMes, Erro> {
    let vivo = calcular(conn, c)?;
    let (situacao, versao, calculo) = match congelado(conn, c)? {
        Some((v, guardado)) => (SituacaoFolha::Aprovado, Some(v), guardado),
        None => (SituacaoFolha::Rascunho, None, vivo.clone()),
    };
    let calculo_colunas = calculo.colunas.clone();
    let mut avisos = calculo.avisos.clone();
    if situacao == SituacaoFolha::Rascunho {
        avisos.insert(0, "rascunho: o fechamento da competência ainda não foi aprovado".into());
    }
    let agora: BTreeMap<&str, String> =
        vivo.linhas.iter().map(|l| (l.vinculo_id.as_str(), marca(&l.celulas))).collect();
    if situacao == SituacaoFolha::Aprovado
        && vivo.linhas.iter().any(|l| !calculo.linhas.iter().any(|g| g.vinculo_id == l.vinculo_id))
    {
        avisos.push("há vínculo CLT que não estava na versão aprovada".into());
    }

    let mut stmt = conn.prepare(
        "SELECT l.vinculo_id, l.conteudo, l.lancado_em, u.nome FROM folha_lancado l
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
            let lancado = marcas.get(&l.vinculo_id).map(|(conteudo, em, por)| LancadoFolha {
                em: em.clone(),
                por: por.clone(),
                mudou: *conteudo != guardada,
            });
            LinhaFolha {
                mudou_depois_da_aprovacao: situacao == SituacaoFolha::Aprovado
                    && agora.get(l.vinculo_id.as_str()) != Some(&guardada),
                vinculo_id: l.vinculo_id,
                pessoa_id: l.pessoa_id,
                nome: l.nome,
                celulas: l.celulas,
                avisos: l.avisos,
                ajustes: l.ajustes,
                lancado,
            }
        })
        .collect();
    let colunas = colunas_de(conn, calculo_colunas)?;
    Ok(FolhaDoMes { competencia: c.to_string(), situacao, versao, avisos, colunas, linhas })
}

pub fn marcar_lancado(
    tx: &Transaction<'_>,
    usuario_id: &str,
    c: Competencia,
    vinculo_id: &str,
    m: &MarcarLancado,
) -> Result<FolhaDoMes, Erro> {
    let linha =
        do_mes(tx, c)?.linhas.into_iter().find(|l| l.vinculo_id == vinculo_id).ok_or(Erro::NaoEncontrado)?;
    if m.lancado {
        tx.execute(
            "INSERT INTO folha_lancado (competencia, vinculo_id, conteudo, lancado_em, lancado_por)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (competencia, vinculo_id) DO UPDATE SET conteudo = excluded.conteudo,
                 lancado_em = excluded.lancado_em, lancado_por = excluded.lancado_por",
            params![c.to_string(), vinculo_id, marca(&linha.celulas), relogio::agora(), usuario_id],
        )?;
    } else {
        tx.execute(
            "DELETE FROM folha_lancado WHERE competencia = ?1 AND vinculo_id = ?2",
            params![c.to_string(), vinculo_id],
        )?;
    }
    crate::ficha::auditar(
        tx,
        "mudanca",
        "folha_lancado",
        &format!("{c}:{vinculo_id}"),
        usuario_id,
        Some(json!({ "lancado": linha.lancado.is_some() })),
        Some(json!({ "lancado": m.lancado })),
    )?;
    do_mes(tx, c)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn intervalo(dia: u8, inicio: &str, fim: &str) -> Intervalo {
        let d = Date::from_calendar_date(2026, time::Month::December, dia).unwrap();
        Horario::ler(inicio, fim).unwrap().intervalo(d)
    }

    #[test]
    fn folha_congelada_antes_da_d44_ainda_le() {
        let mut celulas = serde_json::to_value(CelulasFolha::default()).unwrap();
        let mapa = celulas.as_object_mut().unwrap();
        let mut antiga = mapa.remove("he_feriado").unwrap();
        antiga["minutos"] = json!(720);
        mapa.insert("horas_extras_100".into(), antiga);
        let c: CelulasFolha = serde_json::from_value(celulas).unwrap();
        assert_eq!(c.he_feriado.minutos, 720);
    }

    #[test]
    fn noturno_conta_das_22_as_5_e_formata_em_hhh_mm() {
        assert_eq!(minutos_noturnos(intervalo(10, "19:00", "07:00")), 420);
        assert_eq!(minutos_noturnos(intervalo(10, "07:00", "19:00")), 0);
        assert_eq!(minutos_noturnos(intervalo(10, "00:00", "08:00")), 300);
        assert_eq!(minutos_noturnos(intervalo(10, "14:00", "23:30")), 90);
        assert_eq!((hhh_mm(0), hhh_mm(240), hhh_mm(6030)), (String::new(), "004:00".into(), "100:30".into()));
    }
}
