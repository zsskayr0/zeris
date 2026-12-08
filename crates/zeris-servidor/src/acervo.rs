//! Acervo de documentos (F1, fatia 3): filtros, busca e ordem Pessoa › Categoria.

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use time::{Date, Duration};
use zeris_dominio::formatar_data;

use crate::documentos::{self, DocumentoVista, EstadoDocumento, OrigemDocumento};
use crate::erro::Erro;
use crate::pessoas::{Visibilidade, data_opcional, normalizar_busca};
use crate::triagem::SQL_PESSOA_ATIVA;

/// [HIPÓTESE] "a vencer" = validade nos próximos 30 dias.
pub const DIAS_A_VENCER: i64 = 30;
/// [HIPÓTESE] tamanho padrão e máximo da página.
pub const LIMITE_PADRAO: u32 = 50;
pub const LIMITE_MAXIMO: u32 = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SituacaoPessoaFiltro {
    /// Com vínculo aberto.
    Ativo,
    /// Sem vínculo aberto.
    Desligado,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum FiltroValidade {
    Vencido,
    /// Vence nos próximos 30 dias.
    AVencer,
    /// Válido por mais de 30 dias.
    Valido,
    SemValidade,
}

/// Filtros do acervo; todos opcionais.
#[derive(Debug, Clone, Default, Deserialize, Serialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct FiltroAcervo {
    pub categoria_id: Option<String>,
    pub pessoa_id: Option<String>,
    pub situacao: Option<SituacaoPessoaFiltro>,
    /// Data do documento (referência ou, sem ela, o envio) a partir de.
    pub de: Option<String>,
    /// Data do documento até (inclusive).
    pub ate: Option<String>,
    pub validade: Option<FiltroValidade>,
    pub origem: Option<OrigemDocumento>,
    /// Ausente = `ativo`.
    pub estado: Option<EstadoDocumento>,
    /// No título e no nome original dos arquivos (sem acento, sem caixa).
    pub busca: Option<String>,
    /// Posição devolvida em `proximo_cursor`.
    pub cursor: Option<u32>,
    pub limite: Option<u32>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct Acervo {
    /// Total com os filtros.
    pub total: i64,
    /// Em ordem Pessoa › Categoria › data (mais nova antes); sem pessoa por último.
    pub itens: Vec<DocumentoVista>,
    pub proximo_cursor: Option<u32>,
}

fn estado_bd(e: EstadoDocumento) -> (&'static str, Option<&'static str>) {
    match e {
        EstadoDocumento::AClassificar => ("a_classificar", None),
        EstadoDocumento::Ativo => ("ativo", None),
        EstadoDocumento::Lixeira => ("lixeira", None),
        EstadoDocumento::ForaDeEscopo => ("descartado", Some("fora")),
        EstadoDocumento::Descartado => ("descartado", Some("outro")),
    }
}

pub fn listar(conn: &Connection, vis: Visibilidade, f: &FiltroAcervo, hoje: Date) -> Result<Acervo, Erro> {
    if !vis.documentos {
        return Err(Erro::Proibido);
    }
    let de = data_opcional(f.de.as_deref(), "data inicial")?.map(formatar_data);
    let ate = data_opcional(f.ate.as_deref(), "data final")?.map(formatar_data);
    let hoje_txt = formatar_data(hoje);
    let limite_vencer = formatar_data(hoje + Duration::days(DIAS_A_VENCER));
    let (estado, descarte) = estado_bd(f.estado.unwrap_or(EstadoDocumento::Ativo));
    let situacao = f.situacao.map(|s| s == SituacaoPessoaFiltro::Ativo);
    let validade = f.validade.map(|v| match v {
        FiltroValidade::Vencido => "vencido",
        FiltroValidade::AVencer => "a_vencer",
        FiltroValidade::Valido => "valido",
        FiltroValidade::SemValidade => "sem",
    });
    let ativa = SQL_PESSOA_ATIVA.replace("{p}", "d.pessoa_id").replace("{hoje}", "?6");
    // Ids na ordem final, com o texto da busca; detalhes só da página.
    let sql = format!(
        "SELECT d.id, d.classe_sensibilidade, d.titulo || ' ' || coalesce((SELECT group_concat(v.nome_original, ' ')
                FROM documento_versao v WHERE v.documento_id = d.id), '')
              || ' ' || coalesce((SELECT group_concat(g.nome_original, ' ') FROM documento_pagina g
                JOIN documento_versao v ON v.id = g.versao_id WHERE v.documento_id = d.id), '')
         FROM documento d JOIN documento_categoria c ON c.id = d.categoria_id
         LEFT JOIN pessoa p ON p.id = d.pessoa_id
         WHERE d.estado = ?1
           AND (?2 IS NULL OR (?2 = 'fora') = (d.descarte_tipo = 'fora_de_escopo'))
           AND (?3 IS NULL OR d.categoria_id = ?3)
           AND (?4 IS NULL OR d.pessoa_id = ?4)
           AND (?5 IS NULL OR (d.pessoa_id IS NOT NULL AND ({ativa}) = ?5))
           AND (?7 IS NULL OR coalesce(d.data_referencia, substr(d.criado_em, 1, 10)) >= ?7)
           AND (?8 IS NULL OR coalesce(d.data_referencia, substr(d.criado_em, 1, 10)) <= ?8)
           AND (?9 IS NULL
                OR (?9 = 'vencido' AND d.valido_ate < ?6)
                OR (?9 = 'a_vencer' AND d.valido_ate >= ?6 AND d.valido_ate <= ?10)
                OR (?9 = 'valido' AND d.valido_ate > ?10)
                OR (?9 = 'sem' AND d.valido_ate IS NULL))
           AND (?11 IS NULL OR d.origem = ?11)
         ORDER BY p.nome IS NULL, p.nome COLLATE NOCASE, d.pessoa_id, c.ordem, c.nome COLLATE NOCASE,
                  coalesce(d.data_referencia, substr(d.criado_em, 1, 10)) DESC, d.id"
    );
    let mut stmt = conn.prepare(&sql)?;
    let origem = f.origem.map(OrigemDocumento::como_str);
    let mut linhas = stmt.query(rusqlite::params![
        estado,
        descarte,
        f.categoria_id,
        f.pessoa_id,
        situacao,
        hoje_txt,
        de,
        ate,
        validade,
        limite_vencer,
        origem
    ])?;
    let termos: Vec<String> = f
        .busca
        .as_deref()
        .map(normalizar_busca)
        .unwrap_or_default()
        .split_whitespace()
        .map(str::to_string)
        .collect();
    let mut ids = Vec::new();
    while let Some(r) = linhas.next()? {
        let classe = crate::ficha::classe_bd(&r.get::<_, String>(1)?)?;
        if !vis.ve(classe) {
            continue;
        }
        if !termos.is_empty() {
            let texto = normalizar_busca(&r.get::<_, String>(2)?);
            if !termos.iter().all(|t| texto.contains(t.as_str())) {
                continue;
            }
        }
        ids.push(r.get::<_, String>(0)?);
    }
    drop(linhas);
    let total = i64::try_from(ids.len()).unwrap_or(i64::MAX);
    let inicio = f.cursor.unwrap_or(0) as usize;
    let limite = f.limite.unwrap_or(LIMITE_PADRAO).clamp(1, LIMITE_MAXIMO) as usize;
    let pagina: Vec<String> = ids.iter().skip(inicio).take(limite).cloned().collect();
    let proximo_cursor =
        (inicio + pagina.len() < ids.len()).then(|| u32::try_from(inicio + pagina.len()).unwrap_or(u32::MAX));
    let lista = serde_json::to_string(&pagina).map_err(|e| Erro::interno(e.to_string()))?;
    let mut itens =
        documentos::vistas(conn, vis, "WHERE d.id IN (SELECT value FROM json_each(?1))", &[&lista], hoje)?;
    itens.sort_by_key(|d| pagina.iter().position(|i| *i == d.id));
    Ok(Acervo { total, itens, proximo_cursor })
}
