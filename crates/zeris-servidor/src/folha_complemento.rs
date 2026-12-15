//! F3: Complemento da folha do mês. Depois do envio, uma retificação muda a folha; aqui sai só o
//! que mudou, para digitar a diferença. Compara as folhas **congeladas** de cada versão.
//!
//! A base de cada pessoa é a última versão que ela teve marcada como lançada no complemento; sem
//! marca, a versão enviada. Assim uma segunda retificação não manda digitar a mesma diferença.

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::json;
use zeris_dominio::Competencia;

use crate::erro::Erro;
use crate::folha::{
    CelulaFaltas, CelulaHoras, CelulasFolha, LinhaCalculada, colunas_de, congelado_na_versao,
};
use crate::folha_rubricas::ColunaFolha;
use crate::pessoas::normalizar_busca;
use crate::relogio;

/// Uma célula em horas que mudou. Os textos são `hhh:mm`; a diferença negativa leva `-`.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct DiferencaHoras {
    pub antes_minutos: i64,
    pub agora_minutos: i64,
    pub diferenca_minutos: i64,
    pub antes: String,
    pub agora: String,
    pub diferenca: String,
}

/// Dias de falta que mudaram.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct DiferencaFaltas {
    pub antes_dias: i64,
    pub agora_dias: i64,
    pub diferenca_dias: i64,
    /// `DD/MM/AAAA`.
    pub datas_novas: Vec<String>,
    pub datas_removidas: Vec<String>,
}

/// Uma célula por medida (`MedidaFolha`); nula = não mudou.
#[derive(Debug, Clone, Default, Serialize, utoipa::ToSchema)]
pub struct CelulasComplemento {
    pub adicional_noturno: Option<DiferencaHoras>,
    pub he_feriado: Option<DiferencaHoras>,
    pub dias_faltas: Option<DiferencaFaltas>,
    pub horas_falta_parcial: Option<DiferencaHoras>,
    pub he_comum: Option<DiferencaHoras>,
    pub feriado_trabalhado: Option<DiferencaHoras>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct MarcaComplemento {
    pub em: String,
    pub por: Option<String>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct LinhaComplemento {
    pub vinculo_id: String,
    pub pessoa_id: String,
    pub nome: String,
    /// Versão cujos valores são o "antes" desta linha.
    pub versao_base: i64,
    pub celulas: CelulasComplemento,
    /// Marca desta linha na versão atual.
    pub lancado: Option<MarcaComplemento>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct ComplementoFolha {
    pub competencia: String,
    /// Nula: ainda não foi enviada (não há complemento).
    pub versao_enviada: Option<i64>,
    /// Versão vigente.
    pub versao: Option<i64>,
    pub avisos: Vec<String>,
    /// As rubricas da versão atual (vazio sem complemento).
    pub colunas: Vec<ColunaFolha>,
    /// Só quem mudou, em ordem alfabética.
    pub linhas: Vec<LinhaComplemento>,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct MarcarComplemento {
    pub lancado: bool,
    /// A versão que estava na tela.
    pub versao: i64,
}

fn hhh_mm(minutos: i64) -> String {
    let sinal = if minutos < 0 { "-" } else { "" };
    let m = minutos.abs();
    format!("{sinal}{:03}:{:02}", m / 60, m % 60)
}

fn horas(antes: &CelulaHoras, agora: &CelulaHoras) -> Option<DiferencaHoras> {
    let (a, b) = (antes.minutos, agora.minutos);
    (a != b).then(|| DiferencaHoras {
        antes_minutos: a,
        agora_minutos: b,
        diferenca_minutos: b - a,
        antes: hhh_mm(a),
        agora: hhh_mm(b),
        diferenca: hhh_mm(b - a),
    })
}

fn faltas(antes: &CelulaFaltas, agora: &CelulaFaltas) -> Option<DiferencaFaltas> {
    (antes.datas != agora.datas).then(|| {
        let fora = |de: &[String], em: &[String]| de.iter().filter(|d| !em.contains(d)).cloned().collect();
        DiferencaFaltas {
            antes_dias: antes.dias,
            agora_dias: agora.dias,
            diferenca_dias: agora.dias - antes.dias,
            datas_novas: fora(&agora.datas, &antes.datas),
            datas_removidas: fora(&antes.datas, &agora.datas),
        }
    })
}

/// Nulo quando nenhuma célula mudou.
fn diferencas(a: &CelulasFolha, b: &CelulasFolha) -> Option<CelulasComplemento> {
    let d = CelulasComplemento {
        adicional_noturno: horas(&a.adicional_noturno, &b.adicional_noturno),
        he_feriado: horas(&a.he_feriado, &b.he_feriado),
        dias_faltas: faltas(&a.dias_faltas, &b.dias_faltas),
        horas_falta_parcial: horas(&a.horas_falta_parcial, &b.horas_falta_parcial),
        he_comum: horas(&a.he_comum, &b.he_comum),
        feriado_trabalhado: horas(&a.feriado_trabalhado, &b.feriado_trabalhado),
    };
    let mudou = d.adicional_noturno.is_some()
        || d.he_feriado.is_some()
        || d.dias_faltas.is_some()
        || d.horas_falta_parcial.is_some()
        || d.he_comum.is_some()
        || d.feriado_trabalhado.is_some();
    mudou.then_some(d)
}

/// As linhas da folha de uma versão, por vínculo.
fn linhas_da_versao(
    conn: &Connection,
    c: Competencia,
    versao: i64,
) -> Result<Option<BTreeMap<String, LinhaCalculada>>, Erro> {
    Ok(congelado_na_versao(conn, c, versao)?
        .map(|p| p.linhas.into_iter().map(|l| (l.vinculo_id.clone(), l)).collect()))
}

pub fn complemento(conn: &Connection, c: Competencia) -> Result<ComplementoFolha, Erro> {
    let f: Option<(i64, Option<i64>)> = conn
        .query_row(
            "SELECT versao, enviado_versao FROM fechamento WHERE competencia = ?1",
            [c.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let mut saida = ComplementoFolha {
        competencia: c.to_string(),
        versao_enviada: f.and_then(|(_, e)| e),
        versao: f.map(|(v, _)| v),
        avisos: Vec::new(),
        colunas: Vec::new(),
        linhas: Vec::new(),
    };
    let (Some(versao), Some(enviada)) = (saida.versao, saida.versao_enviada) else {
        return Ok(saida);
    };
    if versao == enviada {
        return Ok(saida);
    }
    let (Some(atual), Some(da_enviada)) =
        (linhas_da_versao(conn, c, versao)?, linhas_da_versao(conn, c, enviada)?)
    else {
        saida.avisos.push("uma das versões não guardou a folha: confira à mão".into());
        return Ok(saida);
    };

    if let Some(folha) = congelado_na_versao(conn, c, versao)? {
        saida.colunas = colunas_de(conn, folha.colunas)?;
    }

    let mut stmt = conn.prepare(
        "SELECT l.vinculo_id, l.versao, l.lancado_em, u.nome FROM folha_complemento_lancado l
           LEFT JOIN usuario u ON u.id = l.lancado_por WHERE l.competencia = ?1 ORDER BY l.versao",
    )?;
    let marcas: Vec<(String, i64, String, Option<String>)> = stmt
        .query_map([c.to_string()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<Result<_, _>>()?;
    let mut bases: BTreeMap<&str, i64> = BTreeMap::new();
    let mut atuais: BTreeMap<&str, MarcaComplemento> = BTreeMap::new();
    for (vinculo, v, em, por) in &marcas {
        if *v == versao {
            atuais.insert(vinculo, MarcaComplemento { em: em.clone(), por: por.clone() });
        } else if *v < versao && *v > enviada {
            bases.insert(vinculo, *v);
        }
    }

    let mut pacotes = BTreeMap::from([(enviada, da_enviada)]);
    for v in bases.values().copied().collect::<BTreeSet<_>>() {
        if let Some(p) = linhas_da_versao(conn, c, v)? {
            pacotes.insert(v, p);
        }
    }
    let mut vinculos: BTreeSet<&String> = atual.keys().collect();
    vinculos.extend(pacotes.values().flat_map(BTreeMap::keys));

    for vinculo in vinculos {
        let base = bases.get(vinculo.as_str()).copied().unwrap_or(enviada);
        let antes = pacotes.get(&base).and_then(|p| p.get(vinculo));
        let agora = atual.get(vinculo);
        // Quem entrou ou saiu da folha conta como zero do outro lado.
        let Some(quem) = agora.or(antes) else { continue };
        let vazio = CelulasFolha::default();
        let Some(celulas) =
            diferencas(antes.map_or(&vazio, |l| &l.celulas), agora.map_or(&vazio, |l| &l.celulas))
        else {
            continue;
        };
        saida.linhas.push(LinhaComplemento {
            vinculo_id: vinculo.clone(),
            pessoa_id: quem.pessoa_id.clone(),
            nome: quem.nome.clone(),
            versao_base: base,
            celulas,
            lancado: atuais.remove(vinculo.as_str()),
        });
    }
    saida.linhas.sort_by_cached_key(|l| (normalizar_busca(&l.nome), l.vinculo_id.clone()));
    Ok(saida)
}

pub fn marcar(
    tx: &Transaction<'_>,
    usuario_id: &str,
    c: Competencia,
    vinculo_id: &str,
    m: &MarcarComplemento,
) -> Result<ComplementoFolha, Erro> {
    let atual = complemento(tx, c)?;
    if atual.versao != Some(m.versao) {
        return Err(Erro::ConflitoCodigo {
            codigo: "versao_mudou",
            mensagem: "o fechamento ganhou outra versão: confira o complemento e tente de novo".into(),
        });
    }
    let linha = atual.linhas.iter().find(|l| l.vinculo_id == vinculo_id).ok_or(Erro::NaoEncontrado)?;
    if m.lancado {
        tx.execute(
            "INSERT INTO folha_complemento_lancado (competencia, vinculo_id, versao, lancado_em, lancado_por)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (competencia, vinculo_id, versao) DO UPDATE SET lancado_em = excluded.lancado_em,
                 lancado_por = excluded.lancado_por",
            params![c.to_string(), vinculo_id, m.versao, relogio::agora(), usuario_id],
        )?;
    } else {
        tx.execute(
            "DELETE FROM folha_complemento_lancado WHERE competencia = ?1 AND vinculo_id = ?2 AND versao = ?3",
            params![c.to_string(), vinculo_id, m.versao],
        )?;
    }
    crate::ficha::auditar(
        tx,
        "mudanca",
        "folha_complemento",
        &format!("{c}:{vinculo_id}:{}", m.versao),
        usuario_id,
        Some(json!({ "lancado": linha.lancado.is_some() })),
        Some(json!({ "lancado": m.lancado })),
    )?;
    complemento(tx, c)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn diferenca_leva_sinal_e_celula_igual_fica_de_fora() {
        let horas = |minutos| CelulaHoras { minutos, ..CelulaHoras::default() };
        let antes = CelulasFolha { adicional_noturno: horas(420), ..CelulasFolha::default() };
        let agora = CelulasFolha { he_comum: horas(720), ..CelulasFolha::default() };
        let d = diferencas(&antes, &agora).unwrap();
        assert_eq!(d.adicional_noturno.unwrap().diferenca, "-007:00");
        assert_eq!(d.he_comum.unwrap().diferenca, "012:00");
        assert!(d.he_feriado.is_none() && d.dias_faltas.is_none());
        assert!(diferencas(&antes, &antes).is_none());
    }
}
