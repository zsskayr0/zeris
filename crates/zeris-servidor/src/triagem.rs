//! "A classificar" (F1, fatia 3): documentos que chegam sem pessoa nem categoria, sugestões
//! sem IA, classificação (um a um ou em lote), fora de escopo, descarte e duplicatas.
//!
//! Nada aqui apaga blob: descartar e "fora de escopo" só mudam o estado, com auditoria.
//! Sugestões só usam texto (nome do arquivo e pasta), a tabela editável de palavras-chave, a
//! escala de hoje e ontem e a data que o navegador leu (EXIF ou data do arquivo). O servidor
//! não interpreta o conteúdo do arquivo.

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::{Date, Duration};
use zeris_dominio::{ClasseSensibilidade, formatar_data};

use crate::blobs::BlobGravado;
use crate::documentos::{
    self, AlvoLigacao, CATEGORIA_A_DEFINIR, DocumentoVista, EstadoDocumento, Gravacao, NovaLigacao,
    NovoArquivo, OrigemDataArquivo, OrigemDocumento, RefDuplicata, SQL_GRUPO, TipoDescarte,
};
use crate::erro::Erro;
use crate::escala;
use crate::ficha::{auditar, classe_bd, conferir_versao};
use crate::ocorrencias::{self, DadosOcorrencia};
use crate::pessoas::{Visibilidade, data_opcional, normalizar_busca, opcional};
use crate::relogio;

/// Tipo de ocorrência "Atestado" (migração 0009).
pub const TIPO_ATESTADO: &str = "01a25104-d192-7012-8012-000000000012";
/// [HIPÓTESE] tamanho padrão e máximo da página da fila.
pub const LIMITE_PADRAO: u32 = 50;
pub const LIMITE_MAXIMO: u32 = 200;
/// [HIPÓTESE] máximo de documentos em "aplicar a selecionados".
pub const MAX_SELECIONADOS: usize = 200;
/// Janela das ocorrências sugeridas, em dias, em volta da data do documento.
pub const JANELA_OCORRENCIA_DIAS: i64 = 7;
/// [HIPÓTESE] máximo de pessoas sugeridas.
const MAX_SUGESTOES_PESSOA: usize = 5;

pub(crate) fn data_br(d: Date) -> String {
    format!("{:02}/{:02}/{}", d.day(), u8::from(d.month()), d.year())
}

fn nao_a_classificar() -> Erro {
    Erro::ConflitoCodigo {
        codigo: "nao_esta_a_classificar",
        mensagem: "o documento já foi classificado ou descartado".into(),
    }
}

// =============================================================================================
// Envio para "a classificar"
// =============================================================================================

/// Documento enviado sem pessoa nem categoria (qualquer papel; a Consulta só faz isto).
#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct NovoAClassificar {
    /// SHA-256 devolvido por `POST /arquivos` (a primeira página).
    pub arquivo_sha256: String,
    #[serde(default)]
    pub nome_original: Option<String>,
    /// Demais fotos do mesmo documento, em ordem.
    #[serde(default)]
    pub mais_paginas: Vec<NovoArquivo>,
    /// Ausente = `upload`.
    #[serde(default)]
    pub origem: Option<OrigemDocumento>,
    /// Pasta de onde veio (ex.: `Atestados/2026`), se o navegador souber.
    #[serde(default)]
    pub caminho_origem: Option<String>,
    /// Data lida pelo navegador (`YYYY-MM-DD`): EXIF da foto ou data do arquivo.
    #[serde(default)]
    pub data_sugerida: Option<String>,
    /// Obrigatória com `data_sugerida`.
    #[serde(default)]
    pub data_sugerida_origem: Option<OrigemDataArquivo>,
    /// Ausente = o nome do arquivo sem a extensão.
    #[serde(default)]
    pub titulo: Option<String>,
}

impl NovoAClassificar {
    pub fn arquivos(&self) -> Vec<NovoArquivo> {
        let primeiro =
            NovoArquivo { sha256: self.arquivo_sha256.clone(), nome_original: self.nome_original.clone() };
        std::iter::once(primeiro).chain(self.mais_paginas.iter().cloned()).collect()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CriadoAClassificar {
    pub id: String,
    /// Documentos que já têm o mesmo arquivo (vazio para a Consulta, que não vê documentos).
    pub duplicata_de: Vec<RefDuplicata>,
}

pub(crate) fn titulo_padrao(nome: Option<&str>) -> String {
    let base = nome.map(|n| n.rsplit(['/', '\\']).next().unwrap_or(n)).unwrap_or("");
    let sem_ext = match base.rfind('.') {
        Some(i) if i > 0 => &base[..i],
        _ => base,
    };
    let t: String = sem_ext.trim().chars().take(200).collect();
    if t.is_empty() { "Documento sem nome".into() } else { t }
}

pub fn criar(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vis: Visibilidade,
    n: &NovoAClassificar,
    derivado: Option<&BlobGravado>,
) -> Result<CriadoAClassificar, Erro> {
    let cat = documentos::categoria(tx, CATEGORIA_A_DEFINIR)?;
    let titulo = match n.titulo.as_deref() {
        Some(t) => {
            opcional(Some(t), 200, "título")?.unwrap_or_else(|| titulo_padrao(n.nome_original.as_deref()))
        }
        None => titulo_padrao(n.nome_original.as_deref()),
    };
    let caminho = opcional(n.caminho_origem.as_deref(), 300, "pasta de origem")?;
    let data = data_opcional(n.data_sugerida.as_deref(), "data sugerida")?.map(formatar_data);
    let data_sugerida = match (data.as_deref(), n.data_sugerida_origem) {
        (Some(d), Some(o)) => Some((d, o)),
        (None, None) => None,
        _ => return Err(Erro::Invalido("informe a data sugerida junto com a origem dela".into())),
    };
    let arquivos = n.arquivos();
    let g = Gravacao {
        pessoa_id: None,
        categoria_id: CATEGORIA_A_DEFINIR,
        classe: cat.classe_sensibilidade,
        titulo: &titulo,
        data_referencia: None,
        valido_ate: None,
        observacao: None,
        a_classificar: true,
        origem: n.origem.unwrap_or(OrigemDocumento::Upload),
        caminho_origem: caminho.as_deref(),
        data_sugerida,
    };
    let id = documentos::gravar(tx, usuario_id, &g, &arquivos, derivado)?;
    let d = documentos::carregar(tx, &id)?;
    let extra = json!({ "arquivo": n.arquivo_sha256, "paginas": arquivos.len(), "origem": g.origem.como_str(),
                        "caminho_origem": caminho });
    auditar(
        tx,
        "criacao",
        "documento",
        &id,
        usuario_id,
        None,
        Some(documentos::resumo(&d, &cat.nome, extra)),
    )?;
    let duplicata_de = if vis.documentos {
        documentos::duplicatas(tx, Some(&id), &arquivos.iter().map(|a| a.sha256.clone()).collect::<Vec<_>>())?
    } else {
        Vec::new()
    };
    Ok(CriadoAClassificar { id, duplicata_de })
}

// =============================================================================================
// Fila
// =============================================================================================

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct GrupoFila {
    /// Pasta de origem ou "Compartilhados pelo celular", "Enviados pelo computador"…
    pub grupo: String,
    pub total: i64,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct FilaAClassificar {
    /// Total na fila (todos os grupos).
    pub total: i64,
    pub grupos: Vec<GrupoFila>,
    /// Do mais antigo para o mais novo.
    pub itens: Vec<DocumentoVista>,
    /// Mandar em `cursor` para a próxima página; nulo no fim.
    pub proximo_cursor: Option<String>,
}

pub fn fila(
    conn: &Connection,
    vis: Visibilidade,
    grupo: Option<&str>,
    cursor: Option<&str>,
    limite: Option<u32>,
    hoje: Date,
) -> Result<FilaAClassificar, Erro> {
    if !vis.documentos {
        return Err(Erro::Proibido);
    }
    let limite = limite.unwrap_or(LIMITE_PADRAO).clamp(1, LIMITE_MAXIMO);
    let (c_em, c_id) = match cursor {
        Some(c) => {
            let (em, id) = c.split_once('|').ok_or_else(|| Erro::Invalido("cursor inválido".into()))?;
            (Some(em.to_string()), Some(id.to_string()))
        }
        None => (None, None),
    };
    let total: i64 =
        conn.query_row("SELECT count(*) FROM documento WHERE estado = 'a_classificar'", [], |r| r.get(0))?;
    let mut stmt = conn.prepare(&format!(
        "SELECT {SQL_GRUPO} AS g, count(*) FROM documento d WHERE d.estado = 'a_classificar'
         GROUP BY g ORDER BY g COLLATE NOCASE"
    ))?;
    let grupos = stmt
        .query_map([], |r| Ok(GrupoFila { grupo: r.get(0)?, total: r.get(1)? }))?
        .collect::<Result<Vec<_>, _>>()?;
    let resto = format!(
        "WHERE d.estado = 'a_classificar' AND (?1 IS NULL OR {SQL_GRUPO} = ?1)
           AND (?2 IS NULL OR (d.criado_em, d.id) > (?2, ?3))
         ORDER BY d.criado_em, d.id LIMIT ?4"
    );
    let mais_um = i64::from(limite) + 1;
    let mut itens = documentos::vistas(conn, vis, &resto, &[&grupo, &c_em, &c_id, &mais_um], hoje)?;
    let proximo_cursor = if itens.len() > limite as usize {
        itens.truncate(limite as usize);
        itens.last().map(|d| format!("{}|{}", d.criado_em, d.id))
    } else {
        None
    };
    Ok(FilaAClassificar { total, grupos, itens, proximo_cursor })
}

// =============================================================================================
// Sugestões
// =============================================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum MotivoSugestaoPessoa {
    /// O nome aparece no nome do arquivo.
    NomeDoArquivo,
    /// O nome aparece na pasta de origem.
    Pasta,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct SugestaoPessoa {
    pub pessoa_id: String,
    pub nome: String,
    pub motivo: MotivoSugestaoPessoa,
    /// Partes do nome (ou apelido) encontradas.
    pub partes: i64,
    /// Escalada hoje ou ontem (desempate).
    pub escalada_recente: bool,
    pub ativa: bool,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct SugestaoCategoria {
    pub categoria_id: String,
    pub nome: String,
    /// Palavra-chave encontrada.
    pub palavra: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum OrigemSugestaoData {
    Exif,
    Arquivo,
    /// Sem data do navegador: o dia do envio.
    Envio,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct SugestaoData {
    pub data: String,
    pub origem: OrigemSugestaoData,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct SugestaoOcorrencia {
    pub ocorrencia_id: String,
    pub tipo_nome: String,
    pub inicio: String,
    pub fim: Option<String>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct Sugestoes {
    /// Melhores primeiro; vazio se nada casou.
    pub pessoas: Vec<SugestaoPessoa>,
    pub categoria: Option<SugestaoCategoria>,
    pub data: SugestaoData,
    /// Atestados ou afastamentos da pessoa (a pedida, a do documento ou a primeira sugerida)
    /// sem documento, a até 7 dias da data sugerida.
    pub ocorrencias: Vec<SugestaoOcorrencia>,
}

/// Palavras (minúsculas, sem acento) de um texto: tudo que não é letra ou dígito separa.
pub(crate) fn palavras(texto: &str) -> Vec<String> {
    normalizar_busca(texto)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .map(str::to_string)
        .collect()
}

const LIGACOES_DE_NOME: [&str; 6] = ["de", "da", "do", "das", "dos", "e"];

/// Quantas partes do nome (com 3+ letras) aparecem nas palavras.
fn partes_encontradas(nome: &str, apelido: Option<&str>, alvo: &[String]) -> i64 {
    let mut n = palavras(nome)
        .into_iter()
        .filter(|p| p.chars().count() >= 3 && !LIGACOES_DE_NOME.contains(&p.as_str()))
        .filter(|p| alvo.contains(p))
        .count();
    if n == 0
        && let Some(a) = apelido
    {
        let ap = palavras(a);
        if !ap.is_empty() && ap.iter().all(|p| alvo.contains(p)) {
            n = 1;
        }
    }
    i64::try_from(n).unwrap_or(0)
}

/// A palavra-chave casa com uma palavra igual ou que começa com ela (4+ letras: "atestados").
fn casa_palavra(chave: &str, alvo: &[String]) -> bool {
    alvo.iter().any(|p| p == chave || (chave.chars().count() >= 4 && p.starts_with(chave)))
}

/// Palavras-chave de categorias ativas, a mais longa primeiro.
pub(crate) fn chaves_de_categoria(conn: &Connection) -> Result<Vec<PalavraChave>, Erro> {
    let mut chaves = listar_palavras(conn)?;
    chaves.retain(|c| c.categoria_ativa);
    chaves.sort_by(|a, b| b.palavra.len().cmp(&a.palavra.len()).then_with(|| a.palavra.cmp(&b.palavra)));
    Ok(chaves)
}

/// A primeira palavra-chave que casar, no nome do arquivo antes da pasta.
pub(crate) fn categoria_por_palavras<'a>(
    chaves: &'a [PalavraChave],
    do_arquivo: &[String],
    da_pasta: &[String],
) -> Option<&'a PalavraChave> {
    chaves
        .iter()
        .find(|c| casa_palavra(&c.palavra, do_arquivo))
        .or_else(|| chaves.iter().find(|c| casa_palavra(&c.palavra, da_pasta)))
}

/// Pessoa com vínculo aberto (sem encerramento passado nem encerramento desconhecido).
pub(crate) const SQL_PESSOA_ATIVA: &str = "EXISTS (SELECT 1 FROM vinculo v WHERE v.pessoa_id = {p}
    AND v.encerramento_desconhecido = 0 AND (v.encerramento IS NULL OR v.encerramento >= {hoje}))";

pub fn sugestoes(
    conn: &Connection,
    vis: Visibilidade,
    id: &str,
    pessoa_pedida: Option<&str>,
    hoje: Date,
) -> Result<Sugestoes, Erro> {
    let d = documentos::carregar_visivel(conn, id, vis)?;
    let (caminho, data_sug, origem_sug, criado_em): (Option<String>, Option<String>, Option<String>, String) = conn
        .query_row(
            "SELECT caminho_origem, data_sugerida, data_sugerida_origem, criado_em FROM documento WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?;
    let mut stmt = conn.prepare_cached(
        "SELECT nome_original FROM documento_versao WHERE documento_id = ?1 AND nome_original IS NOT NULL
         UNION ALL
         SELECT g.nome_original FROM documento_pagina g JOIN documento_versao v ON v.id = g.versao_id
         WHERE v.documento_id = ?1 AND g.nome_original IS NOT NULL",
    )?;
    let nomes: Vec<String> = stmt.query_map([id], |r| r.get(0))?.collect::<Result<_, _>>()?;
    let mut do_arquivo = palavras(&d.titulo);
    for n in &nomes {
        do_arquivo.extend(palavras(n));
    }
    let da_pasta = caminho.as_deref().map(palavras).unwrap_or_default();

    // Pessoas.
    let ontem = hoje.previous_day().unwrap_or(hoje);
    let escaladas = escala::pessoas_escaladas(conn, vis, &[hoje, ontem])?;
    let sql = format!(
        "SELECT p.id, p.nome, p.apelido, {} FROM pessoa p WHERE p.mesclada_em IS NULL",
        SQL_PESSOA_ATIVA.replace("{p}", "p.id").replace("{hoje}", "?1")
    );
    let mut stmt = conn.prepare(&sql)?;
    let todas: Vec<(String, String, Option<String>, bool)> = stmt
        .query_map([formatar_data(hoje)], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<Result<_, _>>()?;
    let mut pessoas: Vec<SugestaoPessoa> = todas
        .into_iter()
        .filter_map(|(pid, nome, apelido, ativa)| {
            let no_arquivo = partes_encontradas(&nome, apelido.as_deref(), &do_arquivo);
            let na_pasta = partes_encontradas(&nome, apelido.as_deref(), &da_pasta);
            let (partes, motivo) = if no_arquivo >= na_pasta {
                (no_arquivo, MotivoSugestaoPessoa::NomeDoArquivo)
            } else {
                (na_pasta, MotivoSugestaoPessoa::Pasta)
            };
            (partes > 0).then(|| SugestaoPessoa {
                escalada_recente: escaladas.binary_search(&pid).is_ok(),
                pessoa_id: pid,
                nome,
                motivo,
                partes,
                ativa,
            })
        })
        .collect();
    pessoas.sort_by(|a, b| {
        b.partes
            .cmp(&a.partes)
            .then(b.escalada_recente.cmp(&a.escalada_recente))
            .then(b.ativa.cmp(&a.ativa))
            .then_with(|| normalizar_busca(&a.nome).cmp(&normalizar_busca(&b.nome)))
    });
    pessoas.truncate(MAX_SUGESTOES_PESSOA);

    // Categoria: a palavra-chave mais longa que casar (arquivo antes de pasta).
    let chaves = chaves_de_categoria(conn)?;
    let categoria = categoria_por_palavras(&chaves, &do_arquivo, &da_pasta).map(|c| SugestaoCategoria {
        categoria_id: c.categoria_id.clone(),
        nome: c.categoria_nome.clone(),
        palavra: c.palavra.clone(),
    });

    // Data.
    let data = match (data_sug, origem_sug.as_deref()) {
        (Some(dt), Some("exif")) => SugestaoData { data: dt, origem: OrigemSugestaoData::Exif },
        (Some(dt), _) => SugestaoData { data: dt, origem: OrigemSugestaoData::Arquivo },
        (None, _) => SugestaoData {
            data: relogio::ler(&criado_em)
                .map(|t| formatar_data(t.to_offset(relogio::FUSO_LOCAL).date()))
                .unwrap_or_else(|| criado_em.chars().take(10).collect()),
            origem: OrigemSugestaoData::Envio,
        },
    };

    // Ocorrências sem documento perto da data.
    let pessoa = pessoa_pedida
        .map(str::to_string)
        .or(d.pessoa_id.clone())
        .or_else(|| pessoas.first().map(|p| p.pessoa_id.clone()));
    let ocorrencias = match pessoa {
        Some(p) => ocorrencias_sem_documento(conn, vis, &p, &data.data)?,
        None => Vec::new(),
    };
    Ok(Sugestoes { pessoas, categoria, data, ocorrencias })
}

/// Atestados e afastamentos da pessoa, sem documento ativo ou a classificar ligado, que tocam
/// `data ± 7 dias`.
fn ocorrencias_sem_documento(
    conn: &Connection,
    vis: Visibilidade,
    pessoa_id: &str,
    data: &str,
) -> Result<Vec<SugestaoOcorrencia>, Erro> {
    let Some(dia) = data_opcional(Some(data), "data")? else {
        return Ok(Vec::new());
    };
    let de = formatar_data(dia - Duration::days(JANELA_OCORRENCIA_DIAS));
    let ate = formatar_data(dia + Duration::days(JANELA_OCORRENCIA_DIAS));
    let mut stmt = conn.prepare_cached(
        "SELECT o.id, t.nome, t.classe_sensibilidade, o.inicio, o.fim
         FROM ocorrencia o JOIN vinculo v ON v.id = o.vinculo_id JOIN ocorrencia_tipo t ON t.id = o.tipo_id
         WHERE v.pessoa_id = ?1 AND o.excluida_em IS NULL
           AND (o.tipo_id = ?4 OR t.efeito IN ('atestado', 'afastamento'))
           AND o.inicio <= ?3 AND coalesce(o.fim, o.inicio) >= ?2
           AND NOT EXISTS (SELECT 1 FROM documento_ligacao l JOIN documento d ON d.id = l.documento_id
                           WHERE l.alvo_tipo = 'ocorrencia' AND l.alvo_id = o.id
                             AND d.estado IN ('ativo', 'a_classificar'))
         ORDER BY abs(julianday(o.inicio) - julianday(?5)), o.inicio",
    )?;
    let brutos: Vec<(String, String, String, String, Option<String>)> = stmt
        .query_map(params![pessoa_id, de, ate, TIPO_ATESTADO, data], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .collect::<Result<_, _>>()?;
    let mut saida = Vec::new();
    for (ocorrencia_id, tipo_nome, classe, inicio, fim) in brutos {
        if vis.ve(classe_bd(&classe)?) {
            saida.push(SugestaoOcorrencia { ocorrencia_id, tipo_nome, inicio, fim });
        }
    }
    Ok(saida)
}

// =============================================================================================
// Classificar
// =============================================================================================

/// O que ligar ao classificar.
#[derive(Debug, Clone, Default, Deserialize, Serialize, utoipa::ToSchema)]
#[serde(tag = "tipo", rename_all = "snake_case")]
pub enum LigacaoClassificacao {
    #[default]
    Nenhuma,
    /// Ocorrência que já existe (de um vínculo da pessoa).
    Ocorrencia { ocorrencia_id: String },
    /// Cria a ocorrência no vínculo da pessoa que cobre o início.
    NovaOcorrencia {
        tipo_id: String,
        inicio: String,
        #[serde(default)]
        fim: Option<String>,
        #[serde(default)]
        observacao: Option<String>,
    },
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct Classificacao {
    pub pessoa_id: String,
    pub categoria_id: String,
    /// Ausente = mantém o título atual.
    #[serde(default)]
    pub titulo: Option<String>,
    #[serde(default)]
    pub data_referencia: Option<String>,
    #[serde(default)]
    pub valido_ate: Option<String>,
    #[serde(default)]
    pub classe_sensibilidade: Option<ClasseSensibilidade>,
    #[serde(default)]
    pub ligacao: LigacaoClassificacao,
    pub versao: i64,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct Classificado {
    pub documento: DocumentoVista,
    /// Ocorrência criada junto, se pedida.
    pub ocorrencia_criada: Option<String>,
}

/// Vínculo da pessoa que cobre a data (o mais recente, se houver mais de um).
pub(crate) fn vinculo_na_data(conn: &Connection, pessoa_id: &str, dia: &str) -> Result<Option<String>, Erro> {
    Ok(conn
        .query_row(
            "SELECT id FROM vinculo WHERE pessoa_id = ?1 AND (tipo <> 'externo_extra' OR inicio IS NOT NULL)
               AND coalesce(inicio, '') <= ?2
               AND (encerramento IS NULL OR encerramento >= ?2)
               AND (encerramento_desconhecido = 0 OR ultima_informacao >= ?2)
             ORDER BY inicio DESC, id DESC LIMIT 1",
            params![pessoa_id, dia],
            |r| r.get(0),
        )
        .optional()?)
}

pub(crate) fn sem_vinculo(conn: &Connection, pessoa_id: &str, dia: Date) -> Erro {
    let nome: String = conn
        .query_row("SELECT nome FROM pessoa WHERE id = ?1", [pessoa_id], |r| r.get(0))
        .unwrap_or_else(|_| "A pessoa".into());
    Erro::InvalidoCodigo {
        codigo: "sem_vinculo_ativo",
        mensagem: format!(
            "{nome} não tem vínculo ativo em {}: confira a admissão e o desligamento na ficha",
            data_br(dia)
        ),
    }
}

/// Muda o documento de lugar (pessoa, categoria, estado), sem auditar.
#[allow(clippy::too_many_arguments)]
fn mover(
    tx: &Transaction<'_>,
    id: &str,
    pessoa_id: Option<&str>,
    categoria_id: &str,
    classe: ClasseSensibilidade,
    titulo: &str,
    data_referencia: Option<&str>,
    valido_ate: Option<&str>,
) -> Result<(), Erro> {
    let ativo = pessoa_id.is_some() && categoria_id != CATEGORIA_A_DEFINIR;
    tx.execute(
        "UPDATE documento SET pessoa_id = ?2, categoria_id = ?3, classe_sensibilidade = ?4, titulo = ?5,
                data_referencia = ?6, valido_ate = ?7, estado = ?8, versao = versao + 1, atualizado_em = ?9
         WHERE id = ?1",
        params![
            id,
            pessoa_id,
            categoria_id,
            classe.como_str(),
            titulo,
            data_referencia,
            valido_ate,
            if ativo { "ativo" } else { "a_classificar" },
            relogio::agora()
        ],
    )?;
    Ok(())
}

pub fn classificar(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vis: Visibilidade,
    id: &str,
    c: &Classificacao,
) -> Result<Option<String>, Erro> {
    let antes = documentos::carregar_visivel(tx, id, vis)?;
    conferir_versao(Some(c.versao), antes.versao)?;
    if antes.estado != EstadoDocumento::AClassificar {
        return Err(nao_a_classificar());
    }
    documentos::existe_pessoa(tx, &c.pessoa_id).map_err(|_| Erro::Invalido("pessoa inexistente".into()))?;
    let cat = documentos::categoria_escolhida(tx, &c.categoria_id)?;
    let classe = documentos::classe_final(cat.classe_sensibilidade, c.classe_sensibilidade)?;
    if !vis.ve(classe) {
        return Err(Erro::Proibido);
    }
    let titulo = match c.titulo.as_deref() {
        Some(t) => opcional(Some(t), 200, "título")?
            .ok_or_else(|| Erro::Invalido("o título é obrigatório".into()))?,
        None => antes.titulo.clone(),
    };
    let data_referencia =
        data_opcional(c.data_referencia.as_deref(), "data de referência")?.map(formatar_data);
    let valido_ate = data_opcional(c.valido_ate.as_deref(), "validade")?.map(formatar_data);
    documentos::conferir_validade(&cat, valido_ate.as_deref())?;

    let (ligacao, criada) = match &c.ligacao {
        LigacaoClassificacao::Nenhuma => (None, None),
        LigacaoClassificacao::Ocorrencia { ocorrencia_id } => {
            let l = NovaLigacao { alvo_tipo: AlvoLigacao::Ocorrencia, alvo_id: ocorrencia_id.clone() };
            documentos::conferir_alvo(tx, &c.pessoa_id, &l)?;
            (Some(l), None)
        }
        LigacaoClassificacao::NovaOcorrencia { tipo_id, inicio, fim, observacao } => {
            let dia = data_opcional(Some(inicio), "início")?
                .ok_or_else(|| Erro::Invalido("informe o início da ocorrência".into()))?;
            let vinculo = vinculo_na_data(tx, &c.pessoa_id, &formatar_data(dia))?
                .ok_or_else(|| sem_vinculo(tx, &c.pessoa_id, dia))?;
            let dados = DadosOcorrencia {
                tipo_id: tipo_id.clone(),
                inicio: inicio.clone(),
                fim: fim.clone(),
                observacao: observacao.clone(),
                ..Default::default()
            };
            let o = ocorrencias::criar(tx, usuario_id, vis, &vinculo, &dados)?;
            (Some(NovaLigacao { alvo_tipo: AlvoLigacao::Ocorrencia, alvo_id: o.id.clone() }), Some(o.id))
        }
    };
    let cat_antes = documentos::nome_da_categoria(tx, &antes.categoria_id)?;
    mover(
        tx,
        id,
        Some(&c.pessoa_id),
        &cat.id,
        classe,
        &titulo,
        data_referencia.as_deref(),
        valido_ate.as_deref(),
    )?;
    if let Some(l) = &ligacao {
        documentos::inserir_ligacao(tx, id, l)?;
    }
    let depois = documentos::carregar(tx, id)?;
    auditar(
        tx,
        "mudanca",
        "documento",
        id,
        usuario_id,
        Some(documentos::resumo(&antes, &cat_antes, json!({}))),
        Some(documentos::resumo(&depois, &cat.nome, json!({ "acao": "classificacao", "ligacao": ligacao }))),
    )?;
    Ok(criada)
}

// =============================================================================================
// Aplicar a selecionados
// =============================================================================================

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct AplicarSelecionados {
    pub ids: Vec<String>,
    #[serde(default)]
    pub pessoa_id: Option<String>,
    #[serde(default)]
    pub categoria_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ResultadoItem {
    pub id: String,
    pub ok: bool,
    /// Estado depois (ativo quando ficou com pessoa e categoria).
    pub estado: Option<EstadoDocumento>,
    /// Por que este item não mudou (os outros mudam assim mesmo).
    pub erro: Option<String>,
    /// Lote para desfazer (`POST /documentos/lotes/{id}/desfazer`); só nos itens que mudaram.
    #[serde(default)]
    pub lote_id: Option<String>,
}

fn aplicar_um(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vis: Visibilidade,
    id: &str,
    pessoa: Option<&str>,
    cat_nova: Option<&documentos::CategoriaVista>,
) -> Result<EstadoDocumento, Erro> {
    let antes = documentos::carregar_visivel(tx, id, vis)?;
    if antes.estado != EstadoDocumento::AClassificar {
        return Err(nao_a_classificar());
    }
    let cat = match cat_nova {
        Some(c) => c.clone(),
        None => documentos::categoria(tx, &antes.categoria_id)?,
    };
    let classe = if cat_nova.is_some() { cat.classe_sensibilidade } else { antes.classe };
    if !vis.ve(classe) {
        return Err(Erro::Proibido);
    }
    let pessoa_final = pessoa.map(str::to_string).or(antes.pessoa_id.clone());
    if pessoa_final.is_some()
        && cat.id != CATEGORIA_A_DEFINIR
        && cat.exige_validade
        && antes.valido_ate.is_none()
    {
        return Err(Erro::Invalido(format!(
            "a categoria {} exige a data de validade: classifique este documento sozinho",
            cat.nome
        )));
    }
    let cat_antes = documentos::nome_da_categoria(tx, &antes.categoria_id)?;
    mover(
        tx,
        id,
        pessoa_final.as_deref(),
        &cat.id,
        classe,
        &antes.titulo,
        antes.data_referencia.as_deref(),
        antes.valido_ate.as_deref(),
    )?;
    let depois = documentos::carregar(tx, id)?;
    auditar(
        tx,
        "mudanca",
        "documento",
        id,
        usuario_id,
        Some(documentos::resumo(&antes, &cat_antes, json!({}))),
        Some(documentos::resumo(&depois, &cat.nome, json!({ "acao": "aplicar_a_selecionados" }))),
    )?;
    Ok(depois.estado)
}

/// Lote de classificação em massa: guarda o estado anterior de cada documento que mudou.
struct LoteDocumentos<'a> {
    id: String,
    tipo: &'static str,
    usuario_id: &'a str,
    criado: bool,
}

impl<'a> LoteDocumentos<'a> {
    fn novo(tipo: &'static str, usuario_id: &'a str) -> Self {
        Self { id: relogio::novo_id(), tipo, usuario_id, criado: false }
    }

    fn registrar(
        &mut self,
        tx: &Transaction<'_>,
        id: &str,
        antes: &documentos::DocumentoBd,
    ) -> Result<(), Erro> {
        if !self.criado {
            tx.execute(
                "INSERT INTO documento_lote (id, tipo, criado_em, criado_por) VALUES (?1, ?2, ?3, ?4)",
                params![self.id, self.tipo, relogio::agora(), self.usuario_id],
            )?;
            self.criado = true;
        }
        tx.execute(
            "INSERT INTO documento_lote_item (lote_id, documento_id, pessoa_antes, categoria_antes, classe_antes, versao_depois)
             SELECT ?1, id, ?3, ?4, ?5, versao FROM documento WHERE id = ?2",
            params![self.id, id, antes.pessoa_id, antes.categoria_id, antes.classe.como_str()],
        )?;
        Ok(())
    }

    /// Um item num savepoint: se falhar, só ele volta atrás.
    fn aplicar(
        &mut self,
        tx: &Transaction<'_>,
        id: &str,
        fazer: impl FnOnce() -> Result<EstadoDocumento, Erro>,
    ) -> Result<ResultadoItem, Erro> {
        tx.execute_batch("SAVEPOINT item")?;
        let antes = documentos::carregar(tx, id).ok();
        match fazer() {
            Ok(estado) => {
                if let Some(a) = &antes {
                    self.registrar(tx, id, a)?;
                }
                tx.execute_batch("RELEASE item")?;
                Ok(ResultadoItem {
                    id: id.to_string(),
                    ok: true,
                    estado: Some(estado),
                    erro: None,
                    lote_id: Some(self.id.clone()),
                })
            }
            Err(e) => {
                tx.execute_batch("ROLLBACK TO item; RELEASE item")?;
                let erro = match e {
                    Erro::NaoEncontrado => "documento inexistente".to_string(),
                    e => e.mensagem_usuario(),
                };
                Ok(ResultadoItem {
                    id: id.to_string(),
                    ok: false,
                    estado: None,
                    erro: Some(erro),
                    lote_id: None,
                })
            }
        }
    }
}

/// A mesma pessoa e/ou categoria em vários documentos "a classificar", numa transação; cada
/// item tem o seu resultado (um item inválido não desfaz os outros).
pub fn aplicar(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vis: Visibilidade,
    a: &AplicarSelecionados,
) -> Result<Vec<ResultadoItem>, Erro> {
    if a.pessoa_id.is_none() && a.categoria_id.is_none() {
        return Err(Erro::Invalido("escolha a pessoa, a categoria ou as duas".into()));
    }
    if a.ids.is_empty() || a.ids.len() > MAX_SELECIONADOS {
        return Err(Erro::Invalido(format!("selecione de 1 a {MAX_SELECIONADOS} documentos")));
    }
    if let Some(p) = &a.pessoa_id {
        documentos::existe_pessoa(tx, p).map_err(|_| Erro::Invalido("pessoa inexistente".into()))?;
    }
    let cat = a.categoria_id.as_deref().map(|c| documentos::categoria_escolhida(tx, c)).transpose()?;
    let mut lote = LoteDocumentos::novo("aplicar", usuario_id);
    let mut saida = Vec::with_capacity(a.ids.len());
    let mut vistos = std::collections::HashSet::new();
    for id in &a.ids {
        if !vistos.insert(id.as_str()) {
            continue;
        }
        saida.push(
            lote.aplicar(tx, id, || {
                aplicar_um(tx, usuario_id, vis, id, a.pessoa_id.as_deref(), cat.as_ref())
            })?,
        );
    }
    Ok(saida)
}

// =============================================================================================
// Aceitar as sugestões de uma pasta (com prévia) e desfazer
// =============================================================================================

/// Máximo de documentos numa prévia (e num aceite).
pub const MAX_PASTA: usize = 500;

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct ItemSugestaoPasta {
    pub id: String,
    pub titulo: String,
    /// Mandar de volta no aceite.
    pub versao: i64,
    /// Caminho do arquivo dentro da pasta importada.
    pub caminho: String,
    pub pessoa_id: Option<String>,
    pub pessoa_nome: Option<String>,
    pub categoria_id: Option<String>,
    pub categoria_nome: Option<String>,
    /// Como o documento fica depois de aceitar.
    pub fica: EstadoDocumento,
    /// Parte da sugestão que não entra (ex.: categoria que exige validade).
    pub aviso: Option<String>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct PreviaSugestoes {
    pub grupo: String,
    /// Documentos da pasta com alguma sugestão a aceitar.
    pub itens: Vec<ItemSugestaoPasta>,
    /// Documentos da pasta sem nada a aceitar (ficam como estão).
    pub sem_sugestao: usize,
    /// A pasta tem mais de 500 documentos com sugestão: aceite e peça a prévia de novo.
    pub truncado: bool,
}

/// O que entra ao aceitar: a sugestão que ainda falta no documento.
struct Aceite {
    pessoa: Option<(String, String)>,
    categoria: Option<documentos::CategoriaVista>,
    aviso: Option<String>,
}

fn aceite(
    conn: &Connection,
    vis: Visibilidade,
    id: &str,
    d: &documentos::DocumentoBd,
) -> Result<Aceite, Erro> {
    let (pessoa, categoria): (Option<String>, Option<String>) = conn
        .query_row(
            "SELECT pessoa_id, categoria_id FROM documento_importado WHERE documento_id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .unwrap_or_default();
    let pessoa = match pessoa.filter(|_| d.pessoa_id.is_none()) {
        Some(p) => conn
            .query_row("SELECT id, nome FROM pessoa WHERE id = ?1 AND mesclada_em IS NULL", [p], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()?,
        None => None,
    };
    let mut aviso = None;
    let mut cat = None;
    if let Some(c) = categoria.filter(|_| d.categoria_id == CATEGORIA_A_DEFINIR) {
        let c = documentos::categoria(conn, &c)?;
        if !c.ativa || !vis.ve(c.classe_sensibilidade) {
            aviso = Some(format!("a categoria {} não pode ser aplicada", c.nome));
        } else if c.exige_validade && d.valido_ate.is_none() && (pessoa.is_some() || d.pessoa_id.is_some()) {
            aviso = Some(format!("a categoria {} exige validade: classifique este sozinho", c.nome));
        } else {
            cat = Some(c);
        }
    }
    Ok(Aceite { pessoa, categoria: cat, aviso })
}

/// Só leitura: nada muda até o aceite.
pub fn previa_sugestoes(conn: &Connection, vis: Visibilidade, grupo: &str) -> Result<PreviaSugestoes, Erro> {
    if !vis.documentos {
        return Err(Erro::Proibido);
    }
    let mut stmt = conn.prepare(&format!(
        "SELECT d.id, coalesce(i.caminho, d.titulo) FROM documento d
           LEFT JOIN documento_importado i ON i.documento_id = d.id
          WHERE d.estado = 'a_classificar' AND {SQL_GRUPO} = ?1
          ORDER BY d.criado_em, d.id"
    ))?;
    let docs: Vec<(String, String)> =
        stmt.query_map([grupo], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
    let mut itens = Vec::new();
    let (mut sem_sugestao, mut truncado) = (0, false);
    for (id, caminho) in docs {
        let Ok(d) = documentos::carregar_visivel(conn, &id, vis) else {
            continue;
        };
        let a = aceite(conn, vis, &id, &d)?;
        if a.pessoa.is_none() && a.categoria.is_none() {
            sem_sugestao += 1;
            continue;
        }
        if itens.len() == MAX_PASTA {
            truncado = true;
            break;
        }
        let tem_pessoa = a.pessoa.is_some() || d.pessoa_id.is_some();
        let tem_categoria = a.categoria.is_some() || d.categoria_id != CATEGORIA_A_DEFINIR;
        let (pessoa_id, pessoa_nome) = a.pessoa.map_or((None, None), |(i, n)| (Some(i), Some(n)));
        let (categoria_id, categoria_nome) = a.categoria.map_or((None, None), |c| (Some(c.id), Some(c.nome)));
        itens.push(ItemSugestaoPasta {
            id,
            titulo: d.titulo,
            versao: d.versao,
            caminho,
            pessoa_id,
            pessoa_nome,
            categoria_id,
            categoria_nome,
            fica: if tem_pessoa && tem_categoria {
                EstadoDocumento::Ativo
            } else {
                EstadoDocumento::AClassificar
            },
            aviso: a.aviso,
        });
    }
    Ok(PreviaSugestoes { grupo: grupo.to_string(), itens, sem_sugestao, truncado })
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct DocumentoVersionado {
    pub id: String,
    pub versao: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct AceitarSugestoes {
    /// Só os documentos que apareceram na prévia, com a versão vista.
    pub itens: Vec<DocumentoVersionado>,
}

pub fn aceitar_sugestoes(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vis: Visibilidade,
    a: &AceitarSugestoes,
) -> Result<Vec<ResultadoItem>, Erro> {
    if a.itens.is_empty() || a.itens.len() > MAX_PASTA {
        return Err(Erro::Invalido(format!("selecione de 1 a {MAX_PASTA} documentos")));
    }
    let mut lote = LoteDocumentos::novo("aceitar_sugestoes", usuario_id);
    let mut saida = Vec::with_capacity(a.itens.len());
    let mut vistos = std::collections::HashSet::new();
    for item in &a.itens {
        if !vistos.insert(item.id.as_str()) {
            continue;
        }
        saida.push(lote.aplicar(tx, &item.id, || {
            let d = documentos::carregar_visivel(tx, &item.id, vis)?;
            conferir_versao(Some(item.versao), d.versao)?;
            let a = aceite(tx, vis, &item.id, &d)?;
            if a.pessoa.is_none() && a.categoria.is_none() {
                return Err(Erro::Invalido(
                    a.aviso.unwrap_or_else(|| "nada a aceitar neste documento".into()),
                ));
            }
            let pessoa = a.pessoa.map(|p| p.0);
            aplicar_um(tx, usuario_id, vis, &item.id, pessoa.as_deref(), a.categoria.as_ref())
        })?);
    }
    Ok(saida)
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct LoteDesfeito {
    /// Documentos que voltaram a "a classificar" como estavam antes.
    pub revertidos: usize,
}

/// Desfaz o lote inteiro. Como nos outros lotes, se algum documento mudou depois, nada é desfeito.
pub fn desfazer_lote(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vis: Visibilidade,
    lote_id: &str,
) -> Result<LoteDesfeito, Erro> {
    let desfeito: Option<String> = tx
        .query_row("SELECT desfeito_em FROM documento_lote WHERE id = ?1", [lote_id], |r| r.get(0))
        .optional()?
        .ok_or(Erro::NaoEncontrado)?;
    if desfeito.is_some() {
        return Err(Erro::ConflitoCodigo {
            codigo: "lote_ja_desfeito",
            mensagem: "este lote já foi desfeito".into(),
        });
    }
    let mut stmt = tx.prepare(
        "SELECT documento_id, pessoa_antes, categoria_antes, classe_antes, versao_depois
           FROM documento_lote_item WHERE lote_id = ?1",
    )?;
    let itens: Vec<(String, Option<String>, String, String, i64)> = stmt
        .query_map([lote_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
        .collect::<Result<_, _>>()?;
    drop(stmt);
    let mut mudaram = Vec::new();
    for (id, .., versao) in &itens {
        let d = documentos::carregar_visivel(tx, id, vis)?;
        if d.versao != *versao {
            mudaram.push(d.titulo);
        }
    }
    if !mudaram.is_empty() {
        mudaram.truncate(5);
        return Err(Erro::ConflitoCodigo {
            codigo: "lote_editado_depois",
            mensagem: format!("não dá para desfazer: {} foi alterado depois do lote", mudaram.join(", ")),
        });
    }
    for (id, pessoa, categoria, classe, _) in &itens {
        let antes = documentos::carregar(tx, id)?;
        let cat_antes = documentos::nome_da_categoria(tx, &antes.categoria_id)?;
        tx.execute(
            "UPDATE documento SET pessoa_id = ?2, categoria_id = ?3, classe_sensibilidade = ?4,
                    estado = 'a_classificar', versao = versao + 1, atualizado_em = ?5 WHERE id = ?1",
            params![id, pessoa, categoria, classe, relogio::agora()],
        )?;
        let depois = documentos::carregar(tx, id)?;
        let cat = documentos::nome_da_categoria(tx, categoria)?;
        auditar(
            tx,
            "mudanca",
            "documento",
            id,
            usuario_id,
            Some(documentos::resumo(&antes, &cat_antes, json!({}))),
            Some(documentos::resumo(&depois, &cat, json!({ "acao": "desfazer_lote", "lote": lote_id }))),
        )?;
    }
    tx.execute(
        "UPDATE documento_lote SET desfeito_em = ?2, desfeito_por = ?3 WHERE id = ?1",
        params![lote_id, relogio::agora(), usuario_id],
    )?;
    Ok(LoteDesfeito { revertidos: itens.len() })
}

// =============================================================================================
// Fora de escopo, descarte e duplicatas (nenhum blob é apagado)
// =============================================================================================

fn descartar_como(
    tx: &Transaction<'_>,
    usuario_id: &str,
    id: &str,
    antes: &documentos::DocumentoBd,
    tipo: TipoDescarte,
    motivo: Option<&str>,
    extra: serde_json::Value,
) -> Result<(), Erro> {
    tx.execute(
        "UPDATE documento SET estado = 'descartado', descarte_tipo = ?2, descarte_motivo = ?3, descartado_em = ?4,
                descartado_por = ?5, versao = versao + 1, atualizado_em = ?4
         WHERE id = ?1",
        params![id, tipo.como_str(), motivo, relogio::agora(), usuario_id],
    )?;
    let cat = documentos::nome_da_categoria(tx, &antes.categoria_id)?;
    let depois = documentos::carregar(tx, id)?;
    let mut e = json!({ "descarte": tipo.como_str(), "motivo": motivo });
    if let (Some(o), serde_json::Value::Object(x)) = (e.as_object_mut(), extra) {
        o.extend(x);
    }
    auditar(
        tx,
        "exclusao_logica",
        "documento",
        id,
        usuario_id,
        Some(documentos::resumo(antes, &cat, json!({}))),
        Some(documentos::resumo(&depois, &cat, e)),
    )
}

/// Arquivo de residente ou administrativo: sai da fila, fica guardado.
pub fn fora_de_escopo(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vis: Visibilidade,
    id: &str,
    versao: i64,
) -> Result<(), Erro> {
    let antes = documentos::carregar_visivel(tx, id, vis)?;
    conferir_versao(Some(versao), antes.versao)?;
    if antes.estado != EstadoDocumento::AClassificar {
        return Err(nao_a_classificar());
    }
    descartar_como(tx, usuario_id, id, &antes, TipoDescarte::ForaDeEscopo, None, json!({}))
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct PedidoDescarte {
    /// Obrigatório (3 a 500 caracteres).
    pub motivo: String,
    pub versao: i64,
}

/// Descarte pela Direção, com motivo. O arquivo continua no armazém.
pub fn descartar(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vis: Visibilidade,
    id: &str,
    p: &PedidoDescarte,
) -> Result<(), Erro> {
    let antes = documentos::carregar_visivel(tx, id, vis)?;
    conferir_versao(Some(p.versao), antes.versao)?;
    if matches!(antes.estado, EstadoDocumento::Descartado | EstadoDocumento::ForaDeEscopo) {
        return Err(Erro::ConflitoCodigo {
            codigo: "documento_descartado",
            mensagem: "o documento já foi descartado".into(),
        });
    }
    let motivo = opcional(Some(&p.motivo), 500, "motivo")?
        .filter(|m| m.chars().count() >= 3)
        .ok_or_else(|| Erro::Invalido("informe o motivo do descarte".into()))?;
    descartar_como(tx, usuario_id, id, &antes, TipoDescarte::Descarte, Some(&motivo), json!({}))
}

fn conferir_duplicata(
    tx: &Transaction<'_>,
    vis: Visibilidade,
    id: &str,
    versao: i64,
) -> Result<(documentos::DocumentoBd, Vec<RefDuplicata>), Erro> {
    let antes = documentos::carregar_visivel(tx, id, vis)?;
    conferir_versao(Some(versao), antes.versao)?;
    if !matches!(antes.estado, EstadoDocumento::AClassificar | EstadoDocumento::Ativo) {
        return Err(Erro::ConflitoCodigo {
            codigo: "nao_e_duplicata",
            mensagem: "só documento ativo ou a classificar pode ser tratado como duplicata".into(),
        });
    }
    let iguais = documentos::duplicatas(tx, Some(id), &documentos::arquivos_atuais(tx, id)?)?;
    if iguais.is_empty() {
        return Err(Erro::ConflitoCodigo {
            codigo: "nao_e_duplicata",
            mensagem: "nenhum outro documento tem este mesmo arquivo".into(),
        });
    }
    Ok((antes, iguais))
}

/// "Descartar este": o conteúdo continua no outro documento (e no armazém).
pub fn descartar_duplicata(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vis: Visibilidade,
    id: &str,
    versao: i64,
) -> Result<(), Erro> {
    let (antes, iguais) = conferir_duplicata(tx, vis, id, versao)?;
    let motivo = format!("duplicata de \"{}\"", iguais[0].titulo);
    let ids: Vec<&str> = iguais.iter().map(|d| d.documento_id.as_str()).collect();
    descartar_como(
        tx,
        usuario_id,
        id,
        &antes,
        TipoDescarte::Duplicata,
        Some(&motivo),
        json!({ "duplicata_de": ids }),
    )
}

/// "Manter mesmo assim": a duplicata deixa de ser apontada neste documento.
pub fn manter_duplicata(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vis: Visibilidade,
    id: &str,
    versao: i64,
) -> Result<(), Erro> {
    let (antes, iguais) = conferir_duplicata(tx, vis, id, versao)?;
    tx.execute(
        "UPDATE documento SET duplicata_mantida = 1, versao = versao + 1, atualizado_em = ?2 WHERE id = ?1",
        params![id, relogio::agora()],
    )?;
    let cat = documentos::nome_da_categoria(tx, &antes.categoria_id)?;
    let ids: Vec<&str> = iguais.iter().map(|d| d.documento_id.as_str()).collect();
    auditar(
        tx,
        "mudanca",
        "documento",
        id,
        usuario_id,
        Some(documentos::resumo(&antes, &cat, json!({ "duplicata_mantida": false }))),
        Some(documentos::resumo(&antes, &cat, json!({ "duplicata_mantida": true, "duplicata_de": ids }))),
    )
}

// =============================================================================================
// Palavras-chave (sugestão de categoria)
// =============================================================================================

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct PalavraChave {
    pub id: String,
    /// Minúsculas, sem acento.
    pub palavra: String,
    pub categoria_id: String,
    pub categoria_nome: String,
    pub categoria_ativa: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct NovaPalavraChave {
    /// Uma palavra (2 a 40 letras ou dígitos); acentos e maiúsculas são ignorados.
    pub palavra: String,
    pub categoria_id: String,
}

pub fn listar_palavras(conn: &Connection) -> Result<Vec<PalavraChave>, Erro> {
    let mut stmt = conn.prepare_cached(
        "SELECT k.id, k.palavra, k.categoria_id, c.nome, c.ativa
         FROM documento_palavra_chave k JOIN documento_categoria c ON c.id = k.categoria_id
         ORDER BY k.palavra",
    )?;
    Ok(stmt
        .query_map([], |r| {
            Ok(PalavraChave {
                id: r.get(0)?,
                palavra: r.get(1)?,
                categoria_id: r.get(2)?,
                categoria_nome: r.get(3)?,
                categoria_ativa: r.get(4)?,
            })
        })?
        .collect::<Result<_, _>>()?)
}

fn palavra_valida(conn: &Connection, n: &NovaPalavraChave, exceto: Option<&str>) -> Result<String, Erro> {
    let p = normalizar_busca(&n.palavra);
    let ok = (2..=40).contains(&p.chars().count()) && p.chars().all(char::is_alphanumeric);
    if !ok {
        return Err(Erro::Invalido("use uma palavra só, de 2 a 40 letras ou dígitos".into()));
    }
    documentos::categoria_escolhida(conn, &n.categoria_id)?;
    let dono: Option<String> = conn
        .query_row("SELECT id FROM documento_palavra_chave WHERE palavra = ?1", [&p], |r| r.get(0))
        .optional()?;
    if dono.is_some_and(|d| Some(d.as_str()) != exceto) {
        return Err(Erro::ConflitoCodigo {
            codigo: "palavra_existente",
            mensagem: "esta palavra já existe".into(),
        });
    }
    Ok(p)
}

pub fn criar_palavra(tx: &Transaction<'_>, usuario_id: &str, n: &NovaPalavraChave) -> Result<String, Erro> {
    let palavra = palavra_valida(tx, n, None)?;
    let id = relogio::novo_id();
    let agora = relogio::agora();
    tx.execute(
        "INSERT INTO documento_palavra_chave (id, palavra, categoria_id, criado_em, atualizado_em)
         VALUES (?1, ?2, ?3, ?4, ?4)",
        params![id, palavra, n.categoria_id, agora],
    )?;
    let depois = json!({ "palavra": palavra, "categoria_id": n.categoria_id });
    auditar(tx, "criacao", "documento_palavra_chave", &id, usuario_id, None, Some(depois))?;
    Ok(id)
}

fn palavra(conn: &Connection, id: &str) -> Result<PalavraChave, Erro> {
    listar_palavras(conn)?.into_iter().find(|p| p.id == id).ok_or(Erro::NaoEncontrado)
}

pub fn alterar_palavra(
    tx: &Transaction<'_>,
    usuario_id: &str,
    id: &str,
    n: &NovaPalavraChave,
) -> Result<(), Erro> {
    let antes = palavra(tx, id)?;
    let nova = palavra_valida(tx, n, Some(id))?;
    tx.execute(
        "UPDATE documento_palavra_chave SET palavra = ?2, categoria_id = ?3, atualizado_em = ?4 WHERE id = ?1",
        params![id, nova, n.categoria_id, relogio::agora()],
    )?;
    auditar(
        tx,
        "mudanca",
        "documento_palavra_chave",
        id,
        usuario_id,
        Some(json!({ "palavra": antes.palavra, "categoria_id": antes.categoria_id })),
        Some(json!({ "palavra": nova, "categoria_id": n.categoria_id })),
    )
}

pub fn excluir_palavra(tx: &Transaction<'_>, usuario_id: &str, id: &str) -> Result<(), Erro> {
    let antes = palavra(tx, id)?;
    tx.execute("DELETE FROM documento_palavra_chave WHERE id = ?1", [id])?;
    auditar(
        tx,
        "exclusao_logica",
        "documento_palavra_chave",
        id,
        usuario_id,
        Some(json!({ "palavra": antes.palavra, "categoria_id": antes.categoria_id })),
        None,
    )
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn titulo_vem_do_nome_sem_extensao() {
        assert_eq!(titulo_padrao(Some("Atestados/atestado_ana.jpg")), "atestado_ana");
        assert_eq!(titulo_padrao(Some(".oculto")), ".oculto");
        assert_eq!(titulo_padrao(None), "Documento sem nome");
    }

    #[test]
    fn partes_do_nome_ignoram_acento_caixa_e_ligacao() {
        let alvo = palavras("ATESTADO_Joao-da_Silva (2).JPG");
        assert_eq!(partes_encontradas("João da Silva", None, &alvo), 2);
        assert_eq!(partes_encontradas("Ana Souza", None, &alvo), 0);
        assert_eq!(partes_encontradas("Maria Aparecida", Some("Cida"), &palavras("cida.pdf")), 1);
    }

    #[test]
    fn palavra_chave_casa_inicio_de_palavra() {
        let alvo = palavras("Atestados 2026/ctps.pdf");
        assert!(casa_palavra("atestado", &alvo));
        assert!(casa_palavra("ctps", &alvo));
        assert!(!casa_palavra("rg", &palavras("cargo.pdf")), "curta não casa por prefixo");
    }
}
