//! F4, fatia 1: importar uma pasta de documentos (uma cópia local do Drive) pela linha de comando.
//! Só **lê** a origem. O documento é endereçado pelo conteúdo (ADR 0003): reimportar não duplica.
//! Pessoa e categoria são **sugestões**; tudo entra "a classificar".

use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use zeris_dominio::Papel;

use crate::auditoria::ComOrigem;
use crate::blobs::{ArmazemBlobs, BlobGravado, detectar_mime};
use crate::documentos::{
    self, CATEGORIA_A_DEFINIR, Gravacao, NovoArquivo, OrigemDataArquivo, OrigemDocumento,
};
use crate::erro::Erro;
use crate::pessoas::{Visibilidade, normalizar_busca};
use crate::{importacao_cargos, relogio, triagem};

const LIGACOES: [&str; 6] = ["de", "da", "do", "das", "dos", "e"];

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ArquivoIgnorado {
    pub caminho: String,
    pub motivo: String,
}

/// Quantos documentos novos têm cada pessoa sugerida (`None` = sem sugestão).
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct SugestaoPorPessoa {
    pub pessoa: Option<String>,
    pub quantidade: usize,
}

#[derive(Debug, Clone)]
pub struct Relatorio {
    pub novos: usize,
    /// Mesmo conteúdo já guardado (ou repetido dentro da própria pasta).
    pub ja_existiam: usize,
    pub ignorados: Vec<ArquivoIgnorado>,
    pub por_pessoa: Vec<SugestaoPorPessoa>,
    /// Lote gravado (nulo na simulação ou quando não há nada novo).
    pub lote_id: Option<String>,
    pub simulado: bool,
}

/// O que fica guardado no lote.
#[derive(Debug, Default, Serialize, Deserialize)]
struct RelatorioGravado {
    novos: usize,
    ja_existiam: usize,
    ignorados: Vec<ArquivoIgnorado>,
}

struct Candidato {
    origem: PathBuf,
    /// Relativo à pasta importada, com `/`.
    caminho: String,
    nome: String,
    sha: String,
    data: Option<String>,
    blob: Option<BlobGravado>,
}

fn io(acao: &str, caminho: &Path, e: std::io::Error) -> Erro {
    Erro::Invalido(format!("{acao} {}: {e}", caminho.display()))
}

/// Arquivos da pasta em ordem de nome. Atalhos (links) não são seguidos.
fn percorrer(
    pasta: &Path,
    rel: &str,
    arquivos: &mut Vec<(PathBuf, String)>,
    ignorados: &mut Vec<ArquivoIgnorado>,
) -> Result<(), Erro> {
    let mut entradas: Vec<_> = fs::read_dir(pasta)
        .and_then(Iterator::collect::<Result<Vec<_>, _>>)
        .map_err(|e| io("lendo a pasta", pasta, e))?;
    entradas.sort_by_key(std::fs::DirEntry::file_name);
    for e in entradas {
        let nome = e.file_name().to_string_lossy().into_owned();
        let caminho = if rel.is_empty() { nome.clone() } else { format!("{rel}/{nome}") };
        let tipo = e.file_type().map_err(|x| io("lendo", &e.path(), x))?;
        let oculto = nome.starts_with('.')
            || nome.starts_with("~$")
            || ["desktop.ini", "thumbs.db"].contains(&nome.to_lowercase().as_str());
        if tipo.is_symlink() {
            ignorados.push(ArquivoIgnorado { caminho, motivo: "atalho (não é seguido)".into() });
        } else if oculto {
            ignorados.push(ArquivoIgnorado { caminho, motivo: "arquivo do sistema ou oculto".into() });
        } else if tipo.is_dir() {
            percorrer(&e.path(), &caminho, arquivos, ignorados)?;
        } else {
            arquivos.push((e.path(), caminho));
        }
    }
    Ok(())
}

/// Hash do conteúdo, ou o motivo para ignorar o arquivo.
fn examinar(caminho: &Path, limite: u64) -> Result<Result<String, String>, Erro> {
    let mut arquivo = File::open(caminho).map_err(|e| io("abrindo", caminho, e))?;
    let tamanho = arquivo.metadata().map_err(|e| io("lendo", caminho, e))?.len();
    if tamanho == 0 {
        return Ok(Err("arquivo vazio".into()));
    }
    if tamanho > limite {
        return Ok(Err(format!("grande demais (limite de {} MB)", limite / (1024 * 1024))));
    }
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut cabecalho = Vec::new();
    loop {
        let n = arquivo.read(&mut buf).map_err(|e| io("lendo", caminho, e))?;
        if n == 0 {
            break;
        }
        if cabecalho.len() < 512 {
            cabecalho.extend_from_slice(&buf[..n.min(512 - cabecalho.len())]);
        }
        hasher.update(&buf[..n]);
    }
    match detectar_mime(&cabecalho) {
        Some(m) if documentos::MIMES_DOCUMENTO.contains(&m) => Ok(Ok(hex::encode(hasher.finalize()))),
        _ => Ok(Err("tipo de arquivo não aceito (use PDF, JPEG, PNG, WebP, HEIC ou DOCX)".into())),
    }
}

/// Data de modificação do arquivo, no fuso local.
fn data_do_arquivo(caminho: &Path) -> Option<String> {
    let t = fs::metadata(caminho).and_then(|m| m.modified()).ok()?;
    let d = time::OffsetDateTime::from(t).to_offset(relogio::FUSO_LOCAL).date();
    Some(zeris_dominio::formatar_data(d))
}

/// Já há documento (em qualquer estado, inclusive lixeira e descartado) com este conteúdo.
fn ja_guardado(conn: &Connection, sha: &str) -> Result<bool, Erro> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM documento_versao WHERE blob_sha256 = ?1
             UNION ALL SELECT 1 FROM documento_pagina WHERE blob_sha256 = ?1 LIMIT 1",
            [sha],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

struct Pessoa {
    id: String,
    nome: String,
    /// Nome, apelido e nome social, em palavras sem acento.
    nomes: Vec<String>,
    palavras: HashSet<String>,
}

fn pessoas(conn: &Connection) -> Result<Vec<Pessoa>, Erro> {
    let mut stmt = conn.prepare(
        "SELECT id, nome, apelido, nome_social FROM pessoa WHERE mesclada_em IS NULL ORDER BY nome",
    )?;
    let v = stmt
        .query_map([], |r| {
            let (id, nome, apelido, social): (String, String, Option<String>, Option<String>) =
                (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?);
            let nomes: Vec<String> = [Some(nome.as_str()), apelido.as_deref(), social.as_deref()]
                .into_iter()
                .flatten()
                .map(|n| triagem::palavras(&normalizar_busca(n)).join(" "))
                .collect();
            let palavras = nomes.iter().flat_map(|n| triagem::palavras(n)).collect();
            Ok(Pessoa { id, nome, nomes, palavras })
        })?
        .collect::<Result<_, _>>()?;
    Ok(v)
}

/// A pessoa de uma pasta: nome exato ou, com duas palavras ou mais, todas contidas no nome de uma
/// pessoa só. Na dúvida, nenhuma.
fn pessoa_da_pasta<'a>(todas: &'a [Pessoa], pasta: &str, so_parcial: bool) -> Option<&'a Pessoa> {
    let busca: Vec<String> =
        triagem::palavras(pasta).into_iter().filter(|p| !p.chars().all(|c| c.is_ascii_digit())).collect();
    let limpo = busca.join(" ");
    if !so_parcial {
        let exatas: Vec<&Pessoa> = todas.iter().filter(|p| p.nomes.contains(&limpo)).collect();
        if exatas.len() == 1 {
            return Some(exatas[0]);
        }
    }
    let fortes: Vec<&String> =
        busca.iter().filter(|p| p.chars().count() >= 3 && !LIGACOES.contains(&p.as_str())).collect();
    if fortes.len() < 2 {
        return None;
    }
    let mut achadas = todas.iter().filter(|p| fortes.iter().all(|x| p.palavras.contains(*x)));
    let primeira = achadas.next()?;
    achadas.next().is_none().then_some(primeira)
}

/// Importa (ou simula) `pasta` em nome de `login`, que precisa ser Direção ativa.
pub fn importar(
    conn: &mut Connection,
    blobs: &ArmazemBlobs,
    pasta: &Path,
    login: &str,
    simular: bool,
) -> Result<Relatorio, Erro> {
    importacao_cargos::conferir_versao(conn)?;
    let autor = importacao_cargos::autor_direcao(conn, login)?;
    if !pasta.is_dir() {
        return Err(Erro::Invalido(format!("{} não é uma pasta", pasta.display())));
    }
    let nome_raiz = fs::canonicalize(pasta)
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_default();

    let (mut arquivos, mut ignorados) = (Vec::new(), Vec::new());
    percorrer(pasta, "", &mut arquivos, &mut ignorados)?;
    let mut candidatos = Vec::new();
    let mut vistos = HashSet::new();
    let mut ja_existiam = 0;
    for (origem, caminho) in arquivos {
        match examinar(&origem, blobs.limite_bytes())? {
            Err(motivo) => ignorados.push(ArquivoIgnorado { caminho, motivo }),
            Ok(sha) => {
                if !vistos.insert(sha.clone()) || ja_guardado(conn, &sha)? {
                    ja_existiam += 1;
                    continue;
                }
                let nome = caminho.rsplit('/').next().unwrap_or(&caminho).to_string();
                let data = data_do_arquivo(&origem);
                candidatos.push(Candidato { origem, caminho, nome, sha, data, blob: None });
            }
        }
    }

    // Os blobs são gravados antes da transação, para a escrita no banco ser curta.
    if !simular {
        for c in &mut candidatos {
            let arquivo = File::open(&c.origem).map_err(|e| io("abrindo", &c.origem, e))?;
            let blob = blobs.gravar(arquivo).map_err(|e| Erro::Invalido(format!("{}: {e}", c.caminho)))?;
            if blob.sha256 != c.sha {
                return Err(Erro::Invalido(format!(
                    "{} mudou durante a importação; rode de novo",
                    c.caminho
                )));
            }
            c.blob = Some(blob);
        }
    }

    let _origem = ComOrigem::iniciar("cli");
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let todas = pessoas(&tx)?;
    let chaves = triagem::chaves_de_categoria(&tx)?;
    let mut por_pessoa: BTreeMap<Option<String>, usize> = BTreeMap::new();
    let lote_id = (!simular && !candidatos.is_empty()).then(relogio::novo_id);
    if let Some(lote) = &lote_id {
        criar_lote(&tx, &autor, lote, &nome_raiz)?;
    }
    let mut novos = 0;
    for c in &candidatos {
        // Outra escrita pode ter guardado o mesmo conteúdo enquanto os blobs eram copiados.
        if ja_guardado(&tx, &c.sha)? {
            ja_existiam += 1;
            continue;
        }
        let mut pastas: Vec<&str> = c.caminho.split('/').collect();
        pastas.pop();
        let achada = pastas
            .iter()
            .enumerate()
            .find_map(|(i, p)| pessoa_da_pasta(&todas, p, false).map(|x| (Some(i), x)))
            .or_else(|| pessoa_da_pasta(&todas, &nome_raiz, true).map(|x| (None, x)));
        let pasta_da_pessoa = achada.as_ref().and_then(|a| a.0);
        let do_arquivo = triagem::palavras(&c.nome);
        let da_pasta: Vec<String> = pastas
            .iter()
            .enumerate()
            .filter(|(i, _)| pasta_da_pessoa != Some(*i))
            .flat_map(|(_, p)| triagem::palavras(p))
            .collect();
        let categoria = triagem::categoria_por_palavras(&chaves, &do_arquivo, &da_pasta);
        let pessoa = achada.map(|a| a.1);
        *por_pessoa.entry(pessoa.map(|p| p.nome.clone())).or_default() += 1;
        novos += 1;
        if let (Some(lote), Some(blob)) = (&lote_id, &c.blob) {
            let sugestao = (pessoa.map(|p| p.id.as_str()), categoria.map(|k| k.categoria_id.as_str()));
            gravar_documento(&tx, &autor, lote, c, blob, sugestao)?;
        }
    }
    if let Some(lote) = &lote_id {
        let gravado = RelatorioGravado { novos, ja_existiam, ignorados: ignorados.clone() };
        let texto = serde_json::to_string(&gravado).map_err(|e| Erro::interno(e.to_string()))?;
        tx.execute("UPDATE importacao_lote SET relatorio = ?2 WHERE id = ?1", params![lote, texto])?;
        tx.commit()?;
    }
    Ok(Relatorio {
        novos,
        ja_existiam,
        ignorados,
        por_pessoa: por_pessoa
            .into_iter()
            .map(|(pessoa, quantidade)| SugestaoPorPessoa { pessoa, quantidade })
            .collect(),
        lote_id,
        simulado: simular,
    })
}

fn criar_lote(tx: &Transaction<'_>, autor: &str, id: &str, pasta: &str) -> Result<(), Erro> {
    let nome: String = pasta.chars().take(200).collect();
    tx.execute(
        "INSERT INTO importacao_lote (id, fonte, nome_arquivo, estado, criado_em, criado_por, aplicado_em, aplicado_por)
         VALUES (?1, 'drive', ?2, 'aplicado', ?3, ?4, ?3, ?4)",
        params![id, nome, relogio::agora(), autor],
    )?;
    Ok(())
}

fn gravar_documento(
    tx: &Transaction<'_>,
    autor: &str,
    lote: &str,
    c: &Candidato,
    blob: &BlobGravado,
    (pessoa, categoria): (Option<&str>, Option<&str>),
) -> Result<(), Erro> {
    documentos::registrar_envio(tx, autor, Visibilidade::de(Papel::Direcao), blob)?;
    let definir = documentos::categoria(tx, CATEGORIA_A_DEFINIR)?;
    let titulo = triagem::titulo_padrao(Some(&c.nome));
    let pasta: Option<String> = c.caminho.rsplit_once('/').map(|(p, _)| p.chars().take(300).collect());
    let nome: String = c.nome.chars().take(255).collect();
    let g = Gravacao {
        pessoa_id: None,
        categoria_id: CATEGORIA_A_DEFINIR,
        classe: definir.classe_sensibilidade,
        titulo: &titulo,
        data_referencia: None,
        valido_ate: None,
        observacao: None,
        a_classificar: true,
        origem: OrigemDocumento::ImportacaoDrive,
        caminho_origem: pasta.as_deref(),
        data_sugerida: c.data.as_deref().map(|d| (d, OrigemDataArquivo::Arquivo)),
    };
    let arquivos = [NovoArquivo { sha256: c.sha.clone(), nome_original: Some(nome) }];
    let id = documentos::gravar(tx, autor, &g, &arquivos, None)?;
    tx.execute(
        "INSERT INTO documento_importado (documento_id, lote_id, caminho, pessoa_id, categoria_id)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![id, lote, c.caminho, pessoa, categoria],
    )?;
    let d = documentos::carregar(tx, &id)?;
    let extra = json!({ "arquivo": c.sha, "origem": "importacao_drive", "lote": lote, "caminho": c.caminho });
    let resumo = documentos::resumo(&d, &definir.nome, extra);
    crate::ficha::auditar(tx, "criacao", "documento", &id, autor, None, Some(resumo))?;
    Ok(())
}

// =============================================================================================
// Lista dos lotes
// =============================================================================================

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct ImportacaoDocumentos {
    pub id: String,
    /// Nome da pasta importada.
    pub pasta: Option<String>,
    pub criado_em: String,
    pub criado_por: Option<String>,
    pub novos: usize,
    pub ja_existiam: usize,
    pub ignorados: Vec<ArquivoIgnorado>,
    /// Progresso dos documentos do lote.
    pub a_classificar: i64,
    pub classificados: i64,
    /// Lixeira, fora de escopo, descartados.
    pub descartados: i64,
    /// Pessoa sugerida pelo importador para os documentos do lote.
    pub por_pessoa: Vec<SugestaoPorPessoa>,
}

fn por_pessoa(conn: &Connection, lote: &str) -> Result<Vec<SugestaoPorPessoa>, Erro> {
    let mut stmt = conn.prepare_cached(
        "SELECT p.nome, count(*) FROM documento_importado i LEFT JOIN pessoa p ON p.id = i.pessoa_id
          WHERE i.lote_id = ?1 GROUP BY p.id ORDER BY p.nome IS NOT NULL, p.nome",
    )?;
    let v = stmt
        .query_map([lote], |r| {
            let quantidade = usize::try_from(r.get::<_, i64>(1)?).unwrap_or(0);
            Ok(SugestaoPorPessoa { pessoa: r.get(0)?, quantidade })
        })?
        .collect::<Result<_, _>>()?;
    Ok(v)
}

pub fn listar(conn: &Connection) -> Result<Vec<ImportacaoDocumentos>, Erro> {
    let mut stmt = conn.prepare(
        "SELECT l.id, l.nome_arquivo, l.criado_em, u.nome, l.relatorio,
                (SELECT count(*) FROM documento_importado i JOIN documento d ON d.id = i.documento_id
                  WHERE i.lote_id = l.id AND d.estado = 'a_classificar'),
                (SELECT count(*) FROM documento_importado i JOIN documento d ON d.id = i.documento_id
                  WHERE i.lote_id = l.id AND d.estado = 'ativo'),
                (SELECT count(*) FROM documento_importado i JOIN documento d ON d.id = i.documento_id
                  WHERE i.lote_id = l.id AND d.estado NOT IN ('ativo', 'a_classificar'))
           FROM importacao_lote l LEFT JOIN usuario u ON u.id = l.criado_por
          WHERE l.fonte = 'drive' ORDER BY l.criado_em DESC, l.id DESC",
    )?;
    let mut v: Vec<ImportacaoDocumentos> = stmt
        .query_map([], |r| {
            let relatorio: Option<String> = r.get(4)?;
            let g: RelatorioGravado =
                relatorio.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
            Ok(ImportacaoDocumentos {
                id: r.get(0)?,
                pasta: r.get(1)?,
                criado_em: r.get(2)?,
                criado_por: r.get(3)?,
                novos: g.novos,
                ja_existiam: g.ja_existiam,
                ignorados: g.ignorados,
                a_classificar: r.get(5)?,
                classificados: r.get(6)?,
                descartados: r.get(7)?,
                por_pessoa: Vec::new(),
            })
        })?
        .collect::<Result<_, _>>()?;
    for i in &mut v {
        i.por_pessoa = por_pessoa(conn, &i.id)?;
    }
    Ok(v)
}
