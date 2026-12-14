//! F4, fatia 1: cruzamento (só leitura) entre os atestados guardados como documento e as
//! ocorrências de atestado.

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use time::Duration;
use zeris_dominio::{ClasseSensibilidade, formatar_data};

use crate::documentos::CATEGORIA_ATESTADO;
use crate::erro::Erro;
use crate::pessoas::{Visibilidade, data_opcional};
use crate::triagem::{JANELA_OCORRENCIA_DIAS, LIMITE_MAXIMO, LIMITE_PADRAO};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum LadoCruzamento {
    /// Atestado (documento) sem ocorrência de atestado da pessoa no período.
    #[default]
    Documentos,
    /// Ocorrência de atestado sem documento ligado.
    Ocorrencias,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct DocumentoSemOcorrencia {
    pub documento_id: String,
    pub titulo: String,
    pub pessoa_id: String,
    pub nome: String,
    /// Data de referência do documento; sem ela, a data sugerida ou a do envio.
    pub data: String,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct DocumentoProximo {
    pub documento_id: String,
    pub titulo: String,
    pub data: String,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct OcorrenciaSemDocumento {
    pub ocorrencia_id: String,
    pub pessoa_id: String,
    pub vinculo_id: String,
    pub nome: String,
    pub tipo_nome: String,
    pub inicio: String,
    pub fim: Option<String>,
    /// Atestados da pessoa a até 7 dias do período: candidatos a anexar.
    pub documentos_proximos: Vec<DocumentoProximo>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct Cruzamento {
    pub total_documentos: usize,
    pub total_ocorrencias: usize,
    /// Preenchido quando `lado = documentos`.
    pub documentos: Vec<DocumentoSemOcorrencia>,
    /// Preenchido quando `lado = ocorrencias`.
    pub ocorrencias: Vec<OcorrenciaSemDocumento>,
    pub proximo_cursor: Option<String>,
}

/// Data do documento usada no cruzamento.
const DATA_DOC: &str = "coalesce(d.data_referencia, d.data_sugerida, substr(d.criado_em, 1, 10))";

/// Mantém só o que a classe permite ver.
fn visiveis<T>(vis: Visibilidade, brutos: Vec<(T, String)>) -> Result<Vec<T>, Erro> {
    let mut saida = Vec::with_capacity(brutos.len());
    for (item, classe) in brutos {
        if vis.ve(crate::ficha::classe_bd(&classe)?) {
            saida.push(item);
        }
    }
    Ok(saida)
}

fn documentos_sem_ocorrencia(
    conn: &Connection,
    vis: Visibilidade,
) -> Result<Vec<DocumentoSemOcorrencia>, Erro> {
    let j = JANELA_OCORRENCIA_DIAS;
    let mut stmt = conn.prepare(&format!(
        "SELECT d.id, d.titulo, p.id, p.nome, {DATA_DOC} AS dia, d.classe_sensibilidade
           FROM documento d JOIN pessoa p ON p.id = d.pessoa_id
          WHERE d.estado = 'ativo' AND d.categoria_id = ?1
            AND NOT EXISTS (SELECT 1 FROM documento_ligacao l
                              JOIN ocorrencia o ON o.id = l.alvo_id AND o.excluida_em IS NULL
                              JOIN ocorrencia_tipo t ON t.id = o.tipo_id AND t.efeito = 'atestado'
                             WHERE l.documento_id = d.id AND l.alvo_tipo = 'ocorrencia')
            AND NOT EXISTS (SELECT 1 FROM ocorrencia o JOIN vinculo v ON v.id = o.vinculo_id
                              JOIN ocorrencia_tipo t ON t.id = o.tipo_id AND t.efeito = 'atestado'
                             WHERE v.pessoa_id = d.pessoa_id AND o.excluida_em IS NULL
                               AND o.inicio <= date({DATA_DOC}, '+{j} days')
                               AND coalesce(o.fim, o.inicio) >= date({DATA_DOC}, '-{j} days'))
          ORDER BY dia DESC, d.id DESC"
    ))?;
    let brutos: Vec<(DocumentoSemOcorrencia, String)> = stmt
        .query_map([CATEGORIA_ATESTADO], |r| {
            let d = DocumentoSemOcorrencia {
                documento_id: r.get(0)?,
                titulo: r.get(1)?,
                pessoa_id: r.get(2)?,
                nome: r.get(3)?,
                data: r.get(4)?,
            };
            Ok((d, r.get(5)?))
        })?
        .collect::<Result<_, _>>()?;
    visiveis(vis, brutos)
}

fn ocorrencias_sem_documento(
    conn: &Connection,
    vis: Visibilidade,
) -> Result<Vec<OcorrenciaSemDocumento>, Erro> {
    let mut stmt = conn.prepare(
        "SELECT o.id, p.id, v.id, p.nome, t.nome, o.inicio, o.fim, t.classe_sensibilidade
           FROM ocorrencia o JOIN vinculo v ON v.id = o.vinculo_id JOIN pessoa p ON p.id = v.pessoa_id
           JOIN ocorrencia_tipo t ON t.id = o.tipo_id
          WHERE o.excluida_em IS NULL AND t.efeito = 'atestado'
            AND NOT EXISTS (SELECT 1 FROM documento_ligacao l JOIN documento d ON d.id = l.documento_id
                             WHERE l.alvo_tipo = 'ocorrencia' AND l.alvo_id = o.id
                               AND d.estado IN ('ativo', 'a_classificar'))
          ORDER BY o.inicio DESC, o.id DESC",
    )?;
    let brutos: Vec<(OcorrenciaSemDocumento, String)> = stmt
        .query_map([], |r| {
            let o = OcorrenciaSemDocumento {
                ocorrencia_id: r.get(0)?,
                pessoa_id: r.get(1)?,
                vinculo_id: r.get(2)?,
                nome: r.get(3)?,
                tipo_nome: r.get(4)?,
                inicio: r.get(5)?,
                fim: r.get(6)?,
                documentos_proximos: Vec::new(),
            };
            Ok((o, r.get(7)?))
        })?
        .collect::<Result<_, _>>()?;
    visiveis(vis, brutos)
}

fn proximos(
    conn: &Connection,
    vis: Visibilidade,
    o: &OcorrenciaSemDocumento,
) -> Result<Vec<DocumentoProximo>, Erro> {
    let dia = |s: &str| data_opcional(Some(s), "data")?.ok_or_else(|| Erro::interno("data vazia"));
    let j = Duration::days(JANELA_OCORRENCIA_DIAS);
    let de = formatar_data(dia(&o.inicio)? - j);
    let ate = formatar_data(dia(o.fim.as_deref().unwrap_or(&o.inicio))? + j);
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT d.id, d.titulo, {DATA_DOC} AS dia, d.classe_sensibilidade FROM documento d
          WHERE d.estado = 'ativo' AND d.categoria_id = ?1 AND d.pessoa_id = ?2
            AND {DATA_DOC} BETWEEN ?3 AND ?4
          ORDER BY dia, d.id"
    ))?;
    let brutos: Vec<(DocumentoProximo, String)> = stmt
        .query_map(params![CATEGORIA_ATESTADO, o.pessoa_id, de, ate], |r| {
            let d = DocumentoProximo { documento_id: r.get(0)?, titulo: r.get(1)?, data: r.get(2)? };
            Ok((d, r.get(3)?))
        })?
        .collect::<Result<_, _>>()?;
    visiveis(vis, brutos)
}

/// Corta a página depois do id `cursor` (a ordem é estável).
fn pagina<T>(
    mut itens: Vec<T>,
    id: impl Fn(&T) -> &str,
    cursor: Option<&str>,
    limite: usize,
) -> Result<(Vec<T>, Option<String>), Erro> {
    if let Some(c) = cursor {
        let i = itens
            .iter()
            .position(|x| id(x) == c)
            .ok_or_else(|| Erro::Invalido("a lista mudou: recarregue".into()))?;
        itens.drain(..=i);
    }
    let mais = itens.len() > limite;
    itens.truncate(limite);
    let proximo = if mais { itens.last().map(|x| id(x).to_string()) } else { None };
    Ok((itens, proximo))
}

pub fn cruzar(
    conn: &Connection,
    vis: Visibilidade,
    lado: LadoCruzamento,
    cursor: Option<&str>,
    limite: Option<u32>,
) -> Result<Cruzamento, Erro> {
    if !vis.documentos || !vis.ve(ClasseSensibilidade::Saude) {
        return Err(Erro::Proibido);
    }
    let limite = limite.unwrap_or(LIMITE_PADRAO).clamp(1, LIMITE_MAXIMO) as usize;
    let docs = documentos_sem_ocorrencia(conn, vis)?;
    let ocs = ocorrencias_sem_documento(conn, vis)?;
    let mut saida = Cruzamento {
        total_documentos: docs.len(),
        total_ocorrencias: ocs.len(),
        documentos: Vec::new(),
        ocorrencias: Vec::new(),
        proximo_cursor: None,
    };
    match lado {
        LadoCruzamento::Documentos => {
            (saida.documentos, saida.proximo_cursor) = pagina(docs, |d| &d.documento_id, cursor, limite)?;
        }
        LadoCruzamento::Ocorrencias => {
            (saida.ocorrencias, saida.proximo_cursor) = pagina(ocs, |o| &o.ocorrencia_id, cursor, limite)?;
            for o in &mut saida.ocorrencias {
                o.documentos_proximos = proximos(conn, vis, o)?;
            }
        }
    }
    Ok(saida)
}
