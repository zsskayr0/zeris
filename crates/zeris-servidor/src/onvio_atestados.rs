//! ZIP dos atestados do mês para a contabilidade (F4, fatia 2; D42): os documentos da categoria
//! Atestado ligados a ocorrências de atestado da competência, só dos vínculos CLT do pacote
//! Onvio. Gerado sob demanda, sem guardar no disco; a geração é registrada como acesso à saúde.
//!
//! A versão escolhe **quem** entra (as linhas do pacote congelado); os atestados e os
//! documentos são os de agora.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};

use rusqlite::{Connection, Transaction, params};
use serde::Serialize;
use serde_json::json;
use zeris_dominio::calendario::Competencia;
use zeris_dominio::{ClasseSensibilidade, formatar_data};

use crate::blobs::ArmazemBlobs;
use crate::documentos::CATEGORIA_ATESTADO;
use crate::erro::Erro;
use crate::grade::ItemZip;
use crate::pessoas::Visibilidade;
use crate::{ocorrencias, onvio, relogio};

/// Atestado sem documento no acervo (pendência; não bloqueia).
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct AtestadoSemDocumento {
    pub ocorrencia_id: String,
    pub vinculo_id: String,
    pub pessoa_id: String,
    pub nome: String,
    pub matricula: Option<i64>,
    pub inicio: String,
    /// Nulo no período aberto.
    pub fim: Option<String>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct AtestadosDoPacote {
    pub competencia: String,
    /// Versão do pacote (nula em rascunho).
    pub versao: Option<i64>,
    /// Nomes dos arquivos que o ZIP terá, em ordem.
    pub arquivos: Vec<String>,
    pub faltando: Vec<AtestadoSemDocumento>,
}

pub struct Selecao {
    pub vista: AtestadosDoPacote,
    pub itens: Vec<ItemZip>,
    documentos: Vec<String>,
}

/// Sem acento, mantendo maiúsculas, e sem o que não pode ir num nome de arquivo.
fn nome_de_arquivo(s: &str) -> String {
    let sem_acento: String = s
        .chars()
        .map(|c| {
            let base = match c.to_lowercase().next().unwrap_or(c) {
                'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
                'é' | 'è' | 'ê' | 'ë' => 'e',
                'í' | 'ì' | 'î' | 'ï' => 'i',
                'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
                'ú' | 'ù' | 'û' | 'ü' => 'u',
                'ç' => 'c',
                'ñ' => 'n',
                _ => return if c.is_ascii_alphanumeric() || c == '-' { c } else { ' ' },
            };
            if c.is_uppercase() { base.to_ascii_uppercase() } else { base }
        })
        .collect();
    sem_acento.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn extensao(mime: &str) -> &'static str {
    match mime {
        "application/pdf" => "pdf",
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/webp" => "webp",
        "image/heic" => "heic",
        _ => "bin",
    }
}

/// Os arquivos de um documento: a versão atual (o PDF original, a foto, ou o PDF derivado das
/// fotos). Sem PDF derivado (HEIC), vai cada página.
fn arquivos_do_documento(conn: &Connection, documento_id: &str) -> Result<Vec<(String, String)>, Erro> {
    let (versao_id, sha, mime, derivado): (String, String, String, bool) = conn.query_row(
        "SELECT v.id, v.blob_sha256, b.mime, v.derivado FROM documento_versao v
           JOIN blob b ON b.sha256 = v.blob_sha256
          WHERE v.documento_id = ?1 ORDER BY v.n DESC LIMIT 1",
        [documento_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    if !derivado {
        let mut stmt = conn.prepare_cached(
            "SELECT g.blob_sha256, b.mime FROM documento_pagina g JOIN blob b ON b.sha256 = g.blob_sha256
              WHERE g.versao_id = ?1 ORDER BY g.n",
        )?;
        let paginas: Vec<(String, String)> =
            stmt.query_map([&versao_id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
        if paginas.len() > 1 {
            return Ok(paginas);
        }
    }
    Ok(vec![(sha, mime)])
}

pub fn selecionar(
    conn: &Connection,
    vis: Visibilidade,
    c: Competencia,
    versao: Option<i64>,
) -> Result<Selecao, Erro> {
    if !vis.documentos || !vis.saude {
        return Err(Erro::Proibido);
    }
    let (versao, calculo) = match onvio::versao_congelada(conn, c, versao)? {
        Some((v, calculo)) => (Some(v), calculo),
        None if versao.is_none() => (None, onvio::calcular(conn, c)?),
        None => return Err(Erro::NaoEncontrado),
    };
    let do_pacote: BTreeSet<&str> = calculo.linhas.iter().map(|l| l.vinculo_id.as_str()).collect();

    let ini = formatar_data(c.primeiro_dia());
    let ultimo = formatar_data(c.fim_exclusivo().previous_day().unwrap_or(c.primeiro_dia()));
    struct Ocorrencia {
        id: String,
        vinculo_id: String,
        pessoa_id: String,
        nome: String,
        matricula: Option<i64>,
        inicio: String,
        fim: Option<String>,
    }
    let mut stmt = conn.prepare(&format!(
        "SELECT o.id, v.id, p.id, p.nome, v.matricula, o.inicio, o.fim
           FROM ocorrencia o JOIN ocorrencia_tipo t ON t.id = o.tipo_id
           JOIN vinculo v ON v.id = o.vinculo_id JOIN pessoa p ON p.id = v.pessoa_id
          WHERE o.excluida_em IS NULL AND t.efeito = 'atestado' AND o.inicio <= ?2 AND {fim} >= ?1
          ORDER BY p.nome COLLATE NOCASE, o.inicio, o.id",
        fim = ocorrencias::FIM_EFETIVO_SQL
    ))?;
    let ocorrencias: Vec<Ocorrencia> = stmt
        .query_map(params![ini, ultimo], |r| {
            Ok(Ocorrencia {
                id: r.get(0)?,
                vinculo_id: r.get(1)?,
                pessoa_id: r.get(2)?,
                nome: r.get(3)?,
                matricula: r.get(4)?,
                inicio: r.get(5)?,
                fim: r.get(6)?,
            })
        })?
        .collect::<Result<_, _>>()?;

    let mut ligados = conn.prepare(
        "SELECT d.id, d.classe_sensibilidade FROM documento_ligacao l JOIN documento d ON d.id = l.documento_id
          WHERE l.alvo_tipo = 'ocorrencia' AND l.alvo_id = ?1 AND d.estado = 'ativo' AND d.categoria_id = ?2
          ORDER BY d.criado_em, d.id",
    )?;
    let mut faltando = Vec::new();
    let mut vistos = BTreeSet::new();
    let mut documentos = Vec::new();
    // Nome sem número e extensão → os arquivos dele, na ordem.
    let mut por_base: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    for o in ocorrencias.into_iter().filter(|o| do_pacote.contains(o.vinculo_id.as_str())) {
        let docs: Vec<(String, String)> = ligados
            .query_map(params![o.id, CATEGORIA_ATESTADO], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        let mut tem = false;
        for (id, classe) in docs {
            if !vis.ve(crate::ficha::classe_bd(&classe)?) {
                continue;
            }
            tem = true;
            if !vistos.insert(id.clone()) {
                continue;
            }
            let matricula = o.matricula.map_or_else(|| "sem-matricula".to_string(), |m| m.to_string());
            let base = format!("{matricula}_{}_{}", nome_de_arquivo(&o.nome), o.inicio);
            por_base.entry(base).or_default().extend(arquivos_do_documento(conn, &id)?);
            documentos.push(id);
        }
        if !tem {
            faltando.push(AtestadoSemDocumento {
                ocorrencia_id: o.id,
                vinculo_id: o.vinculo_id,
                pessoa_id: o.pessoa_id,
                nome: o.nome,
                matricula: o.matricula,
                inicio: o.inicio,
                fim: o.fim,
            });
        }
    }

    let mut itens = Vec::new();
    for (base, arquivos) in por_base {
        let varios = arquivos.len() > 1;
        for (n, (sha256, mime)) in arquivos.into_iter().enumerate() {
            let numero = if varios { format!("_{}", n + 1) } else { String::new() };
            itens.push(ItemZip { sha256, nome: format!("{base}{numero}.{}", extensao(&mime)) });
        }
    }
    let vista = AtestadosDoPacote {
        competencia: c.to_string(),
        versao,
        arquivos: itens.iter().map(|i| i.nome.clone()).collect(),
        faltando,
    };
    Ok(Selecao { vista, itens, documentos })
}

/// Seleciona e registra a geração em `acesso_sensivel`, na mesma transação.
pub fn preparar(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vis: Visibilidade,
    c: Competencia,
    versao: Option<i64>,
) -> Result<Selecao, Erro> {
    let s = selecionar(tx, vis, c, versao)?;
    if s.itens.is_empty() && s.vista.faltando.is_empty() {
        return Err(Erro::InvalidoCodigo {
            codigo: "sem_atestados",
            mensagem: format!("nenhum atestado em {c}"),
        });
    }
    tx.execute(
        "INSERT INTO acesso_sensivel (ocorrido_em, usuario_id, classe, tipo, alvo) VALUES (?1, ?2, ?3, 'zip', ?4)",
        params![
            relogio::agora(),
            usuario_id,
            ClasseSensibilidade::Saude.como_str(),
            json!({ "visao": "atestados_onvio", "competencia": c.to_string(), "versao": s.vista.versao,
                    "n": s.documentos.len(), "documentos": s.documentos })
            .to_string()
        ],
    )?;
    Ok(s)
}

/// O ZIP, em memória (sem compressão: PDF e fotos já vêm comprimidos).
pub fn montar(armazem: &ArmazemBlobs, s: &Selecao) -> Result<Vec<u8>, Erro> {
    let erro = |e: &dyn std::fmt::Display| Erro::interno(e.to_string());
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opcoes = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for i in &s.itens {
        let mut bytes = Vec::new();
        armazem
            .abrir_leitura(&i.sha256)
            .map_err(|e| erro(&e))?
            .read_to_end(&mut bytes)
            .map_err(|e| erro(&e))?;
        zip.start_file(i.nome.as_str(), opcoes).map_err(|e| erro(&e))?;
        zip.write_all(&bytes).map_err(|e| erro(&e))?;
    }
    if !s.vista.faltando.is_empty() {
        let mut texto = String::from("Atestados sem documento:\r\n");
        for f in &s.vista.faltando {
            let matricula = f.matricula.map_or_else(|| "sem matrícula".to_string(), |m| m.to_string());
            texto.push_str(&format!(
                "{matricula} - {} - {} a {}\r\n",
                f.nome,
                crate::apuracao::br(&f.inicio),
                f.fim.as_deref().map_or_else(|| "em aberto".to_string(), crate::apuracao::br),
            ));
        }
        zip.start_file("faltando.txt", opcoes).map_err(|e| erro(&e))?;
        zip.write_all(texto.as_bytes()).map_err(|e| erro(&e))?;
    }
    Ok(zip.finish().map_err(|e| erro(&e))?.into_inner())
}

#[cfg(test)]
mod testes {
    use super::nome_de_arquivo;

    #[test]
    fn nome_sem_acento_e_sem_caractere_de_caminho() {
        assert_eq!(nome_de_arquivo("  Conceição  D'Ávila/Ünal "), "Conceicao D Avila Unal");
    }
}
