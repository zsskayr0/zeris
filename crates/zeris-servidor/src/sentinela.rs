//! Importação do histórico de ocorrências do Relatório Sentinela (F2, fatia 1b; D33/D34).
//!
//! Fluxo em staging: enviar o XLSX → análise (as linhas lidas ficam em `importacao_linha`) →
//! decisões (nomes sem correspondência, linhas sem tipo, duplicatas) → prévia → aplicar numa
//! transação. A identidade, os tipos e o "já importado" são recalculados contra o banco a cada
//! prévia, então cadastrar uma pessoa depois de enviar o arquivo resolve a pendência sozinho.
//!
//! - Abas `Eventos - Interno` (Data, Competência, Nome, Evento, Check) e `Eventos - Externo`
//!   (Data, Nome, Equipe, Tipo, Pago). As colunas são achadas pelo cabeçalho, sem acento.
//! - Competência vem da data, nunca do texto "Out./2025". "Check" é ignorado (D34).
//! - Tipos legados (D7): Atestado Plantão, Atestado Diaria e Atestado → `atestado`; Extra (e os
//!   extras da aba Externo) → `extra`; Falta → `falta`. Outro texto ou vazio → decisão.
//! - "Pago" = 1 → pago sem data, só se a Direção confirmar a hipótese na aplicação (D34).
//! - Nunca cria pessoa em silêncio: nome sem correspondência vai para decisão.
//! - Uma ocorrência viva por chave (`origem = legado_planilha`, `ref_externa`): reenviar o mesmo
//!   arquivo reabre o mesmo lote; uma versão nova do arquivo mostra o que já entrou como "igual".
//! - Desfazer: `POST /lotes/{id}/desfazer` com o id do lote exclui as ocorrências criadas (as
//!   pessoas externas criadas na aplicação ficam).

use std::collections::{BTreeMap, HashMap};
use std::io::Cursor;

use calamine::{Data, Reader, Xlsx, open_workbook_from_rs};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::{Date, Duration, Month};
use zeris_dominio::{TipoVinculo, formatar_data, ler_data};

use crate::auditoria::{self, EmLote, Registro};
use crate::erro::Erro;
use crate::ficha::conferir_versao;
use crate::pessoas::{self, NovaPessoa, normalizar_busca};
use crate::{ocorrencias, relogio};

/// Tipos criados nas migrações 0009 e 0011.
const TIPO_ATESTADO: &str = "01a25104-d192-7012-8012-000000000012";
const TIPO_FALTA: &str = "01a25104-d198-7018-8018-000000000018";
const TIPO_EXTRA: &str = "01a25104-d19a-701a-801a-00000000001a";

pub const MIME_XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
const MAX_LINHAS: usize = 5000;
const MAX_SUGESTOES: usize = 5;

// =============================================================================================
// Leitura do XLSX
// =============================================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Aba {
    Interno,
    Externo,
}

impl Aba {
    fn de_nome(nome: &str) -> Option<Self> {
        let n = normalizar_busca(nome);
        if !n.contains("evento") {
            return None;
        }
        if n.contains("intern") {
            Some(Aba::Interno)
        } else if n.contains("extern") {
            Some(Aba::Externo)
        } else {
            None
        }
    }

    fn chave(self) -> &'static str {
        match self {
            Aba::Interno => "interno",
            Aba::Externo => "externo",
        }
    }
}

/// Uma linha de dado da planilha, já normalizada.
#[derive(Debug, Clone)]
pub struct LinhaLida {
    pub aba: String,
    pub linha: u32,
    pub bruto: Value,
    pub data: Option<String>,
    pub nome: Option<String>,
    pub tipo_legado: Option<String>,
    pub equipe: Option<String>,
    pub pago: Option<bool>,
    pub erro: Option<String>,
    pub chave: String,
}

fn texto(c: &Data) -> Option<String> {
    let t = match c {
        Data::String(s) | Data::DateTimeIso(s) => s.trim().to_string(),
        Data::Int(i) => i.to_string(),
        Data::Float(f) => f.to_string(),
        Data::Bool(b) => b.to_string(),
        Data::DateTime(d) => d.as_f64().to_string(),
        _ => String::new(),
    };
    (!t.is_empty()).then_some(t)
}

/// Data do Excel (número de série a partir de 30/12/1899) ou texto `dd/mm/aaaa` / `aaaa-mm-dd`.
fn data_da_celula(c: &Data) -> Option<Date> {
    let serial = |f: f64| -> Option<Date> {
        let base = Date::from_calendar_date(1899, Month::December, 30).ok()?;
        if !(1.0..2_958_466.0).contains(&f) {
            return None;
        }
        base.checked_add(Duration::days(f.floor() as i64))
    };
    match c {
        Data::DateTime(d) => serial(d.as_f64()),
        Data::Float(f) => serial(*f),
        Data::Int(i) => serial(*i as f64),
        Data::String(s) | Data::DateTimeIso(s) => {
            let s = s.trim();
            let iso = match s.split('/').collect::<Vec<_>>().as_slice() {
                [d, m, a] if a.len() == 4 => format!("{a}-{m:0>2}-{d:0>2}"),
                _ => s.get(..10).unwrap_or(s).to_string(),
            };
            ler_data(&iso).ok()
        }
        _ => None,
    }
}

fn pago_da_celula(c: &Data) -> Option<bool> {
    match c {
        Data::Bool(b) => Some(*b),
        Data::Int(i) => Some(*i != 0),
        Data::Float(f) => Some(*f != 0.0),
        Data::String(s) => match normalizar_busca(s).as_str() {
            "1" | "sim" | "s" | "pago" | "verdadeiro" | "true" => Some(true),
            "0" | "nao" | "n" | "" | "falso" | "false" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

/// Colunas achadas no cabeçalho.
#[derive(Default)]
struct Colunas {
    data: Option<usize>,
    nome: Option<usize>,
    tipo: Option<usize>,
    equipe: Option<usize>,
    pago: Option<usize>,
}

fn colunas(cabecalho: &[Data]) -> Colunas {
    let mut c = Colunas::default();
    for (i, cel) in cabecalho.iter().enumerate() {
        let n = texto(cel).map(|t| normalizar_busca(&t)).unwrap_or_default();
        match n.as_str() {
            "data" | "data do evento" => c.data = c.data.or(Some(i)),
            "nome" | "funcionario" | "pessoa" => c.nome = c.nome.or(Some(i)),
            "evento" | "tipo" | "tipo de evento" => c.tipo = c.tipo.or(Some(i)),
            "equipe" | "plantao" | "equipe de plantao" => c.equipe = c.equipe.or(Some(i)),
            "pago" => c.pago = c.pago.or(Some(i)),
            _ => {}
        }
    }
    c
}

/// Lê as abas de eventos. Erro se não for XLSX ou se nenhuma aba de eventos for achada.
pub fn ler_planilha(bytes: &[u8]) -> Result<Vec<LinhaLida>, Erro> {
    let invalida = |m: String| Erro::InvalidoCodigo { codigo: "planilha_invalida", mensagem: m };
    let mut wb: Xlsx<_> = open_workbook_from_rs(Cursor::new(bytes))
        .map_err(|e| invalida(format!("não é um XLSX legível: {e}")))?;
    let mut saida = Vec::new();
    let mut achou = false;
    for nome_aba in wb.sheet_names() {
        let Some(aba) = Aba::de_nome(&nome_aba) else { continue };
        let range = wb.worksheet_range(&nome_aba).map_err(|e| invalida(format!("aba {nome_aba}: {e}")))?;
        let inicio = range.start().map_or(0, |(l, _)| l);
        let linhas: Vec<&[Data]> = range.rows().collect();
        // Cabeçalho: a primeira linha (até a 10ª) com "data" e "nome".
        let Some((i_cab, col)) = linhas.iter().take(10).enumerate().find_map(|(i, l)| {
            let c = colunas(l);
            (c.data.is_some() && c.nome.is_some()).then_some((i, c))
        }) else {
            return Err(invalida(format!("aba {nome_aba}: cabeçalho com Data e Nome não encontrado")));
        };
        achou = true;
        let mut repeticao: HashMap<String, usize> = HashMap::new();
        for (i, l) in linhas.iter().enumerate().skip(i_cab + 1) {
            if l.iter().all(|c| texto(c).is_none()) {
                continue;
            }
            let pega = |c: Option<usize>| c.and_then(|i| l.get(i));
            let data = pega(col.data).and_then(data_da_celula).map(formatar_data);
            let nome =
                pega(col.nome).and_then(texto).map(|t| t.split_whitespace().collect::<Vec<_>>().join(" "));
            let tipo_legado = pega(col.tipo).and_then(texto);
            let equipe = pega(col.equipe).and_then(texto);
            let pago = pega(col.pago).and_then(pago_da_celula);
            let erro = match (&data, &nome) {
                (None, _) => Some("data ausente ou inválida".to_string()),
                (_, None) => Some("nome vazio".to_string()),
                _ => None,
            };
            let bruto = Value::Array(l.iter().map(|c| texto(c).map_or(Value::Null, Value::String)).collect());
            let numero = inicio + u32::try_from(i).unwrap_or(u32::MAX) + 1;
            // Chave natural: aba, data, nome e tipo legado; repetições exatas ganham `#2`, `#3`…
            let base = format!(
                "sentinela:{}:{}:{}:{}",
                aba.chave(),
                data.as_deref().unwrap_or("?"),
                nome.as_deref().map(normalizar_busca).unwrap_or_default(),
                tipo_legado.as_deref().map(normalizar_busca).unwrap_or_default()
            );
            let k = repeticao.entry(base.clone()).or_insert(0);
            *k += 1;
            let chave = if *k == 1 { base } else { format!("{base}#{k}") };
            saida.push(LinhaLida {
                aba: nome_aba.clone(),
                linha: numero,
                bruto,
                data,
                nome,
                tipo_legado,
                equipe,
                pago,
                erro,
                chave,
            });
            if saida.len() > MAX_LINHAS {
                return Err(invalida(format!("no máximo {MAX_LINHAS} linhas por importação")));
            }
        }
    }
    if !achou {
        return Err(invalida("nenhuma aba \"Eventos - Interno\" ou \"Eventos - Externo\" encontrada".into()));
    }
    Ok(saida)
}

/// Tipo do ZERIS para o texto legado (D7). `None`: decisão.
fn tipo_do_legado(t: Option<&str>) -> Option<&'static str> {
    let n = normalizar_busca(t?);
    if n.starts_with("atestado") {
        Some(TIPO_ATESTADO)
    } else if n.starts_with("extra") {
        Some(TIPO_EXTRA)
    } else if n == "falta" {
        Some(TIPO_FALTA)
    } else {
        None
    }
}

// =============================================================================================
// Lote: enviar
// =============================================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum EstadoImportacao {
    Analisado,
    Aplicado,
    Cancelado,
}

/// Cria o lote a partir do arquivo já gravado no armazém, ou reabre o lote do mesmo arquivo.
/// Devolve `(id, novo)`.
pub fn enviar(
    tx: &Transaction<'_>,
    usuario_id: &str,
    sha256: &str,
    tamanho: i64,
    nome_arquivo: Option<&str>,
    linhas: &[LinhaLida],
) -> Result<(String, bool), Erro> {
    let existente: Option<String> = tx
        .query_row(
            "SELECT id FROM importacao_lote WHERE fonte = 'sentinela' AND arquivo_sha256 = ?1 AND estado <> 'cancelado'",
            [sha256],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = existente {
        return Ok((id, false));
    }
    tx.execute(
        "INSERT OR IGNORE INTO blob (sha256, tamanho, mime, criado_em) VALUES (?1, ?2, ?3, ?4)",
        params![sha256, tamanho, MIME_XLSX, relogio::agora()],
    )?;
    let id = relogio::novo_id();
    let nome = nome_arquivo.map(|n| n.chars().take(200).collect::<String>());
    tx.execute(
        "INSERT INTO importacao_lote (id, fonte, arquivo_sha256, nome_arquivo, estado, criado_em, criado_por)
         VALUES (?1, 'sentinela', ?2, ?3, 'analisado', ?4, ?5)",
        params![id, sha256, nome, relogio::agora(), usuario_id],
    )?;
    let mut stmt = tx.prepare(
        "INSERT INTO importacao_linha (lote_id, n, aba, linha, bruto, data, nome, nome_busca, tipo_legado, equipe,
                                       pago, erro, chave)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
    )?;
    for (n, l) in linhas.iter().enumerate() {
        stmt.execute(params![
            id,
            i64::try_from(n + 1).unwrap_or(i64::MAX),
            l.aba,
            l.linha,
            l.bruto.to_string(),
            l.data,
            l.nome,
            l.nome.as_deref().map(normalizar_busca),
            l.tipo_legado,
            l.equipe,
            l.pago,
            l.erro,
            l.chave
        ])?;
    }
    auditoria::registrar(
        tx,
        Registro {
            acao: "criacao",
            entidade: "importacao_lote",
            entidade_id: &id,
            usuario_id: Some(usuario_id),
            depois: Some(json!({ "fonte": "sentinela", "arquivo_sha256": sha256, "linhas": linhas.len() })),
            origem: "ui",
            ..Default::default()
        },
    )?;
    Ok((id, true))
}

// =============================================================================================
// Prévia
// =============================================================================================

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct PessoaRef {
    pub id: String,
    pub nome: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AcaoNome {
    /// Usar a pessoa escolhida.
    Pessoa,
    /// Criar pessoa externa (`externo_extra`) com telefone e PIX (D31) na aplicação.
    Externo,
    /// Não importar as linhas deste nome.
    Ignorar,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DecisaoNome {
    /// `nome_busca` do nome, como a prévia devolve.
    pub nome_busca: String,
    pub acao: AcaoNome,
    #[serde(default)]
    pub pessoa_id: Option<String>,
    #[serde(default)]
    pub telefone: Option<String>,
    #[serde(default)]
    pub pix_chave: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SituacaoNome {
    /// Nome, apelido ou nome social idêntico (sem acento) a uma pessoa só.
    Reconhecido,
    /// Decidido na importação.
    Decidido,
    /// Nenhuma pessoa com esse nome.
    SemCorrespondencia,
    /// Mais de uma pessoa com esse nome.
    Ambiguo,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct NomeImportado {
    pub nome: String,
    pub nome_busca: String,
    pub linhas: usize,
    pub primeira_data: Option<String>,
    pub situacao: SituacaoNome,
    pub pessoa: Option<PessoaRef>,
    pub decisao: Option<DecisaoNome>,
    /// Pessoas parecidas (nome com partes em comum), para escolher.
    pub sugestoes: Vec<PessoaRef>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SituacaoLinha {
    /// Entra na aplicação.
    Nova,
    /// Já importada antes (mesma chave, ocorrência viva).
    Igual,
    /// Não entra (decisão, duplicata ou nome ignorado).
    Ignorada,
    /// Falta decidir algo (ver `pendencia`).
    Pendente,
    /// Linha ilegível (data ou nome); não entra.
    Erro,
    /// Já aplicada neste lote.
    Importada,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PendenciaLinha {
    SemPessoa,
    PessoaAmbigua,
    SemTipo,
    /// A pessoa não tem vínculo na data: corrija o cadastro ou ignore a linha.
    SemVinculo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum DecisaoLinha {
    /// Importar mesmo sendo duplicata exata de outra linha.
    Importar,
    Ignorar,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct LinhaImportada {
    pub n: i64,
    pub aba: String,
    /// Linha na planilha (1 = primeira).
    pub linha: i64,
    pub data: Option<String>,
    pub nome: Option<String>,
    pub nome_busca: Option<String>,
    pub tipo_legado: Option<String>,
    pub tipo_id: Option<String>,
    pub tipo_nome: Option<String>,
    pub equipe: Option<String>,
    pub pago: Option<bool>,
    pub situacao: SituacaoLinha,
    pub pendencia: Option<PendenciaLinha>,
    /// Texto curto do porquê (erro de leitura, sem vínculo, duplicata…).
    pub motivo: Option<String>,
    /// Duplicata exata de outra linha do arquivo (por padrão, ignorada).
    pub duplicata: bool,
    pub decisao: Option<DecisaoLinha>,
    pub ocorrencia_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ContagemTipo {
    pub tipo_legado: Option<String>,
    pub tipo_nome: Option<String>,
    pub novas: usize,
    pub iguais: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Periodo {
    pub inicio: String,
    pub fim: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ContagemAba {
    pub nome: String,
    pub linhas: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ContagemCompetencia {
    /// `AAAA-MM`.
    pub competencia: String,
    pub novas: usize,
}

/// Linhas pendentes por motivo; `nomes` conta nomes (não linhas) ainda sem decisão.
#[derive(Debug, Clone, Default, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Pendencias {
    pub nomes: usize,
    pub sem_pessoa: usize,
    pub pessoa_ambigua: usize,
    pub sem_tipo: usize,
    pub sem_vinculo: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ResumoImportacao {
    pub total: usize,
    pub novas: usize,
    pub iguais: usize,
    pub ignoradas: usize,
    pub pendentes: usize,
    pub erros: usize,
    pub importadas: usize,
    /// Extras com "Pago" = 1 entre as novas: a hipótese (pago, sem data) precisa de confirmação.
    pub pago_sem_data: usize,
    /// Pessoas externas que a aplicação vai criar.
    pub externos_a_criar: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ImportacaoVista {
    pub id: String,
    pub nome_arquivo: Option<String>,
    pub arquivo_sha256: String,
    pub estado: EstadoImportacao,
    pub versao: i64,
    pub criado_em: String,
    pub aplicado_em: Option<String>,
    pub pago_sem_data: Option<bool>,
    /// Nome de quem enviou.
    pub criado_por: Option<String>,
    pub aplicado_por: Option<String>,
    /// Primeira e última data lidas.
    pub periodo: Option<Periodo>,
    /// Linhas lidas por aba.
    pub abas: Vec<ContagemAba>,
    pub resumo: ResumoImportacao,
    /// Quantas decisões faltam, por motivo.
    pub pendencias: Pendencias,
    pub por_tipo: Vec<ContagemTipo>,
    /// Novas (ou importadas, depois de aplicar) por competência da data do evento.
    pub por_competencia: Vec<ContagemCompetencia>,
    pub nomes: Vec<NomeImportado>,
    pub linhas: Vec<LinhaImportada>,
    /// Sem pendências e ainda não aplicado.
    pub pode_aplicar: bool,
    /// Hipóteses que a Direção confirma ao aplicar.
    pub hipoteses: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ImportacaoResumida {
    pub id: String,
    pub nome_arquivo: Option<String>,
    pub estado: EstadoImportacao,
    pub linhas: i64,
    pub criado_em: String,
    pub criado_por: Option<String>,
    pub aplicado_em: Option<String>,
}

/// `abertos`: só as ainda não aplicadas nem canceladas ("continuar de onde parou").
pub fn listar(conn: &Connection, abertos: bool) -> Result<Vec<ImportacaoResumida>, Erro> {
    let mut stmt = conn.prepare(
        "SELECT l.id, l.nome_arquivo, l.estado, (SELECT count(*) FROM importacao_linha x WHERE x.lote_id = l.id),
                l.criado_em, l.aplicado_em, u.nome
         FROM importacao_lote l LEFT JOIN usuario u ON u.id = l.criado_por
         WHERE l.fonte = 'sentinela' AND (?1 = 0 OR l.estado = 'analisado')
         ORDER BY l.criado_em DESC",
    )?;
    let v = stmt
        .query_map([abertos], |r| {
            Ok(ImportacaoResumida {
                id: r.get(0)?,
                nome_arquivo: r.get(1)?,
                estado: estado(&r.get::<_, String>(2)?),
                linhas: r.get(3)?,
                criado_em: r.get(4)?,
                aplicado_em: r.get(5)?,
                criado_por: r.get(6)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(v)
}

fn estado(s: &str) -> EstadoImportacao {
    match s {
        "aplicado" => EstadoImportacao::Aplicado,
        "cancelado" => EstadoImportacao::Cancelado,
        _ => EstadoImportacao::Analisado,
    }
}

struct Lote {
    nome_arquivo: Option<String>,
    sha: String,
    estado: EstadoImportacao,
    versao: i64,
    criado_em: String,
    aplicado_em: Option<String>,
    pago_sem_data: Option<bool>,
    criado_por: Option<String>,
    aplicado_por: Option<String>,
}

fn lote(conn: &Connection, id: &str) -> Result<Lote, Erro> {
    conn.query_row(
        "SELECT l.nome_arquivo, l.arquivo_sha256, l.estado, l.versao, l.criado_em, l.aplicado_em, l.pago_sem_data,
                c.nome, a.nome
         FROM importacao_lote l LEFT JOIN usuario c ON c.id = l.criado_por LEFT JOIN usuario a ON a.id = l.aplicado_por
         WHERE l.id = ?1 AND l.fonte = 'sentinela'",
        [id],
        |r| {
            Ok(Lote {
                nome_arquivo: r.get(0)?,
                sha: r.get(1)?,
                estado: estado(&r.get::<_, String>(2)?),
                versao: r.get(3)?,
                criado_em: r.get(4)?,
                aplicado_em: r.get(5)?,
                pago_sem_data: r.get(6)?,
                criado_por: r.get(7)?,
                aplicado_por: r.get(8)?,
            })
        },
    )
    .optional()?
    .ok_or(Erro::NaoEncontrado)
}

struct LinhaBanco {
    n: i64,
    aba: String,
    linha: i64,
    data: Option<String>,
    nome: Option<String>,
    nome_busca: Option<String>,
    tipo_legado: Option<String>,
    equipe: Option<String>,
    pago: Option<bool>,
    erro: Option<String>,
    chave: String,
    decisao: Option<String>,
    tipo_id: Option<String>,
    ocorrencia_id: Option<String>,
}

fn linhas_do_lote(conn: &Connection, id: &str) -> Result<Vec<LinhaBanco>, Erro> {
    let mut stmt = conn.prepare(
        "SELECT n, aba, linha, data, nome, nome_busca, tipo_legado, equipe, pago, erro, chave, decisao, tipo_id,
                ocorrencia_id
         FROM importacao_linha WHERE lote_id = ?1 ORDER BY n",
    )?;
    let v = stmt
        .query_map([id], |r| {
            Ok(LinhaBanco {
                n: r.get(0)?,
                aba: r.get(1)?,
                linha: r.get(2)?,
                data: r.get(3)?,
                nome: r.get(4)?,
                nome_busca: r.get(5)?,
                tipo_legado: r.get(6)?,
                equipe: r.get(7)?,
                pago: r.get(8)?,
                erro: r.get(9)?,
                chave: r.get(10)?,
                decisao: r.get(11)?,
                tipo_id: r.get(12)?,
                ocorrencia_id: r.get(13)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(v)
}

struct PessoaBusca {
    id: String,
    nome: String,
    nomes: Vec<String>,
    tokens: Vec<String>,
}

fn pessoas_para_busca(conn: &Connection) -> Result<Vec<PessoaBusca>, Erro> {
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
                .map(normalizar_busca)
                .collect();
            let tokens = nomes.iter().flat_map(|n| n.split_whitespace().map(str::to_string)).collect();
            Ok(PessoaBusca { id, nome, nomes, tokens })
        })?
        .collect::<Result<_, _>>()?;
    Ok(v)
}

fn sugestoes(pessoas: &[PessoaBusca], nome_busca: &str) -> Vec<PessoaRef> {
    let partes: Vec<&str> = nome_busca.split_whitespace().filter(|t| t.chars().count() >= 3).collect();
    let mut pontos: Vec<(usize, &PessoaBusca)> = pessoas
        .iter()
        .map(|p| (partes.iter().filter(|t| p.tokens.iter().any(|x| x.starts_with(**t))).count(), p))
        .filter(|(n, _)| *n > 0)
        .collect();
    pontos.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.nome.cmp(&b.1.nome)));
    pontos
        .into_iter()
        .take(MAX_SUGESTOES)
        .map(|(_, p)| PessoaRef { id: p.id.clone(), nome: p.nome.clone() })
        .collect()
}

fn decisoes_nome(conn: &Connection, id: &str) -> Result<HashMap<String, DecisaoNome>, Erro> {
    let mut stmt = conn.prepare(
        "SELECT nome_busca, acao, pessoa_id, telefone, pix_chave FROM importacao_nome WHERE lote_id = ?1",
    )?;
    let v = stmt
        .query_map([id], |r| {
            let acao: String = r.get(1)?;
            Ok(DecisaoNome {
                nome_busca: r.get(0)?,
                acao: match acao.as_str() {
                    "pessoa" => AcaoNome::Pessoa,
                    "externo" => AcaoNome::Externo,
                    _ => AcaoNome::Ignorar,
                },
                pessoa_id: r.get(2)?,
                telefone: r.get(3)?,
                pix_chave: r.get(4)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(v.into_iter().map(|d| (d.nome_busca.clone(), d)).collect())
}

fn nome_tipo(conn: &Connection, id: &str) -> Result<Option<String>, Erro> {
    Ok(conn.query_row("SELECT nome FROM ocorrencia_tipo WHERE id = ?1", [id], |r| r.get(0)).optional()?)
}

/// Como cada nome resolve: pessoa, externo a criar, ignorar ou pendência.
enum Identidade {
    Pessoa(PessoaRef),
    Externo,
    Ignorar,
    SemCorrespondencia,
    Ambiguo,
}

/// Prévia recalculada contra o banco (pessoas, vínculos e o que já foi importado).
pub fn vista(conn: &Connection, id: &str) -> Result<ImportacaoVista, Erro> {
    let l = lote(conn, id)?;
    let linhas = linhas_do_lote(conn, id)?;
    let pessoas = pessoas_para_busca(conn)?;
    let decididos = decisoes_nome(conn, id)?;
    let nomes_pessoa: HashMap<&str, &str> =
        pessoas.iter().map(|p| (p.id.as_str(), p.nome.as_str())).collect();

    // Identidade por nome.
    let mut por_nome: BTreeMap<String, (String, usize, Option<String>)> = BTreeMap::new();
    for x in &linhas {
        if let (Some(nb), Some(nome)) = (&x.nome_busca, &x.nome) {
            let e = por_nome.entry(nb.clone()).or_insert_with(|| (nome.clone(), 0, None));
            e.1 += 1;
            if let Some(d) = &x.data
                && e.2.as_ref().is_none_or(|p| d < p)
            {
                e.2 = Some(d.clone());
            }
        }
    }
    let mut identidade: HashMap<String, Identidade> = HashMap::new();
    let mut nomes = Vec::new();
    for (nb, (nome, n, primeira)) in &por_nome {
        let achadas: Vec<&PessoaBusca> = pessoas.iter().filter(|p| p.nomes.iter().any(|x| x == nb)).collect();
        let decisao = decididos.get(nb).cloned();
        let (situacao, ident) = match (&decisao, achadas.as_slice()) {
            (Some(d), _) => (
                SituacaoNome::Decidido,
                match d.acao {
                    AcaoNome::Pessoa => {
                        match d.pessoa_id.as_deref().and_then(|i| nomes_pessoa.get_key_value(i)) {
                            Some((i, nm)) => Identidade::Pessoa(PessoaRef {
                                id: (*i).to_string(),
                                nome: (*nm).to_string(),
                            }),
                            // Pessoa escolhida foi mesclada ou não existe mais: volta a pendente.
                            None => Identidade::SemCorrespondencia,
                        }
                    }
                    AcaoNome::Externo => Identidade::Externo,
                    AcaoNome::Ignorar => Identidade::Ignorar,
                },
            ),
            (None, [p]) => (
                SituacaoNome::Reconhecido,
                Identidade::Pessoa(PessoaRef { id: p.id.clone(), nome: p.nome.clone() }),
            ),
            (None, []) => (SituacaoNome::SemCorrespondencia, Identidade::SemCorrespondencia),
            (None, _) => (SituacaoNome::Ambiguo, Identidade::Ambiguo),
        };
        let situacao = match (&ident, situacao) {
            (Identidade::SemCorrespondencia, SituacaoNome::Decidido) => SituacaoNome::SemCorrespondencia,
            (_, s) => s,
        };
        let pessoa = match &ident {
            Identidade::Pessoa(p) => Some(p.clone()),
            _ => None,
        };
        let sugestoes = match situacao {
            SituacaoNome::SemCorrespondencia => sugestoes(&pessoas, nb),
            SituacaoNome::Ambiguo => {
                achadas.iter().map(|p| PessoaRef { id: p.id.clone(), nome: p.nome.clone() }).collect()
            }
            _ => Vec::new(),
        };
        nomes.push(NomeImportado {
            nome: nome.clone(),
            nome_busca: nb.clone(),
            linhas: *n,
            primeira_data: primeira.clone(),
            situacao,
            pessoa,
            decisao,
            sugestoes,
        });
        identidade.insert(nb.clone(), ident);
    }

    // Linha a linha.
    let aplicado = l.estado == EstadoImportacao::Aplicado;
    let mut tipos_nome: HashMap<String, Option<String>> = HashMap::new();
    let mut saida = Vec::new();
    let mut resumo = ResumoImportacao { total: linhas.len(), ..Default::default() };
    let mut por_tipo: BTreeMap<(Option<String>, Option<String>), (usize, usize)> = BTreeMap::new();
    let mut por_competencia: BTreeMap<String, usize> = BTreeMap::new();
    let mut abas: Vec<ContagemAba> = Vec::new();
    let mut pendencias = Pendencias::default();
    let mut periodo: Option<Periodo> = None;
    for x in &linhas {
        let tipo_id =
            x.tipo_id.clone().or_else(|| tipo_do_legado(x.tipo_legado.as_deref()).map(str::to_string));
        let tipo_nome = match &tipo_id {
            Some(t) => match tipos_nome.get(t) {
                Some(n) => n.clone(),
                None => {
                    let n = nome_tipo(conn, t)?;
                    tipos_nome.insert(t.clone(), n.clone());
                    n
                }
            },
            None => None,
        };
        let duplicata = x.chave.contains('#');
        let decisao = match x.decisao.as_deref() {
            Some("importar") => Some(DecisaoLinha::Importar),
            Some("ignorar") => Some(DecisaoLinha::Ignorar),
            _ => None,
        };
        let ident = x.nome_busca.as_ref().and_then(|nb| identidade.get(nb));
        let (situacao, pendencia, motivo) = if aplicado {
            match &x.ocorrencia_id {
                Some(_) => (SituacaoLinha::Importada, None, None),
                None => (SituacaoLinha::Ignorada, None, None),
            }
        } else if let Some(e) = &x.erro {
            (SituacaoLinha::Erro, None, Some(e.clone()))
        } else if decisao == Some(DecisaoLinha::Ignorar) {
            (SituacaoLinha::Ignorada, None, Some("ignorada por decisão".into()))
        } else if duplicata && decisao != Some(DecisaoLinha::Importar) {
            (SituacaoLinha::Ignorada, None, Some("duplicata exata de outra linha".into()))
        } else if ja_importada(conn, &x.chave)? {
            (SituacaoLinha::Igual, None, Some("já importada".into()))
        } else if matches!(ident, Some(Identidade::Ignorar)) {
            (SituacaoLinha::Ignorada, None, Some("nome ignorado".into()))
        } else if tipo_id.is_none() {
            (
                SituacaoLinha::Pendente,
                Some(PendenciaLinha::SemTipo),
                Some("tipo vazio ou desconhecido".into()),
            )
        } else {
            match ident {
                Some(Identidade::Pessoa(p)) => {
                    let dia = x
                        .data
                        .as_deref()
                        .and_then(|d| ler_data(d).ok())
                        .ok_or_else(|| Erro::interno("data"))?;
                    match ocorrencias::vinculo_da_pessoa(conn, &p.id, dia) {
                        Ok(_) => (SituacaoLinha::Nova, None, None),
                        Err(_) => (
                            SituacaoLinha::Pendente,
                            Some(PendenciaLinha::SemVinculo),
                            Some(format!("{} sem vínculo nesta data", p.nome)),
                        ),
                    }
                }
                Some(Identidade::Externo) => (SituacaoLinha::Nova, None, None),
                Some(Identidade::Ambiguo) => (
                    SituacaoLinha::Pendente,
                    Some(PendenciaLinha::PessoaAmbigua),
                    Some("mais de uma pessoa".into()),
                ),
                _ => (
                    SituacaoLinha::Pendente,
                    Some(PendenciaLinha::SemPessoa),
                    Some("nome sem correspondência".into()),
                ),
            }
        };
        match abas.iter_mut().find(|a| a.nome == x.aba) {
            Some(a) => a.linhas += 1,
            None => abas.push(ContagemAba { nome: x.aba.clone(), linhas: 1 }),
        }
        if let Some(d) = &x.data {
            let p = periodo.get_or_insert_with(|| Periodo { inicio: d.clone(), fim: d.clone() });
            if *d < p.inicio {
                p.inicio = d.clone();
            }
            if *d > p.fim {
                p.fim = d.clone();
            }
            if matches!(situacao, SituacaoLinha::Nova | SituacaoLinha::Importada) {
                *por_competencia.entry(d[..7].to_string()).or_insert(0) += 1;
            }
        }
        match pendencia {
            Some(PendenciaLinha::SemPessoa) => pendencias.sem_pessoa += 1,
            Some(PendenciaLinha::PessoaAmbigua) => pendencias.pessoa_ambigua += 1,
            Some(PendenciaLinha::SemTipo) => pendencias.sem_tipo += 1,
            Some(PendenciaLinha::SemVinculo) => pendencias.sem_vinculo += 1,
            None => {}
        }
        match situacao {
            SituacaoLinha::Nova => {
                resumo.novas += 1;
                if x.pago == Some(true) && tipo_id.as_deref() == Some(TIPO_EXTRA) {
                    resumo.pago_sem_data += 1;
                }
            }
            SituacaoLinha::Igual => resumo.iguais += 1,
            SituacaoLinha::Ignorada => resumo.ignoradas += 1,
            SituacaoLinha::Pendente => resumo.pendentes += 1,
            SituacaoLinha::Erro => resumo.erros += 1,
            SituacaoLinha::Importada => resumo.importadas += 1,
        }
        if matches!(situacao, SituacaoLinha::Nova | SituacaoLinha::Igual | SituacaoLinha::Importada) {
            let e = por_tipo.entry((x.tipo_legado.clone(), tipo_nome.clone())).or_insert((0, 0));
            if situacao == SituacaoLinha::Igual {
                e.1 += 1;
            } else {
                e.0 += 1;
            }
        }
        saida.push(LinhaImportada {
            n: x.n,
            aba: x.aba.clone(),
            linha: x.linha,
            data: x.data.clone(),
            nome: x.nome.clone(),
            nome_busca: x.nome_busca.clone(),
            tipo_legado: x.tipo_legado.clone(),
            tipo_id,
            tipo_nome,
            equipe: x.equipe.clone(),
            pago: x.pago,
            situacao,
            pendencia,
            motivo,
            duplicata,
            decisao,
            ocorrencia_id: x.ocorrencia_id.clone(),
        });
    }
    resumo.externos_a_criar = nomes
        .iter()
        .filter(|n| n.decisao.as_ref().is_some_and(|d| d.acao == AcaoNome::Externo))
        .filter(|n| {
            saida.iter().any(|x| {
                x.nome_busca.as_deref() == Some(n.nome_busca.as_str()) && x.situacao == SituacaoLinha::Nova
            })
        })
        .count();
    pendencias.nomes = nomes
        .iter()
        .filter(|n| matches!(n.situacao, SituacaoNome::SemCorrespondencia | SituacaoNome::Ambiguo))
        .filter(|n| {
            saida.iter().any(|x| {
                x.nome_busca.as_deref() == Some(n.nome_busca.as_str())
                    && matches!(x.pendencia, Some(PendenciaLinha::SemPessoa | PendenciaLinha::PessoaAmbigua))
            })
        })
        .count();
    let mut hipoteses = Vec::new();
    if resumo.pago_sem_data > 0 {
        hipoteses.push(format!(
            "{} extra(s) com \"Pago\" = 1: entram como pagos, sem data (D34). Confirme ao aplicar.",
            resumo.pago_sem_data
        ));
    }
    Ok(ImportacaoVista {
        id: id.to_string(),
        nome_arquivo: l.nome_arquivo,
        arquivo_sha256: l.sha,
        estado: l.estado,
        versao: l.versao,
        criado_em: l.criado_em,
        aplicado_em: l.aplicado_em,
        pago_sem_data: l.pago_sem_data,
        criado_por: l.criado_por,
        aplicado_por: l.aplicado_por,
        periodo,
        abas,
        pendencias,
        por_competencia: por_competencia
            .into_iter()
            .map(|(competencia, novas)| ContagemCompetencia { competencia, novas })
            .collect(),
        pode_aplicar: l.estado == EstadoImportacao::Analisado && resumo.pendentes == 0 && resumo.novas > 0,
        resumo,
        por_tipo: por_tipo
            .into_iter()
            .map(|((tipo_legado, tipo_nome), (novas, iguais))| ContagemTipo {
                tipo_legado,
                tipo_nome,
                novas,
                iguais,
            })
            .collect(),
        nomes,
        linhas: saida,
        hipoteses,
    })
}

/// Relatório baixável: uma linha por linha da planilha, com o resultado e o motivo.
pub fn relatorio(conn: &Connection, id: &str) -> Result<crate::exportacao::Tabela, Erro> {
    let v = vista(conn, id)?;
    let situacao = |s: SituacaoLinha| match s {
        SituacaoLinha::Nova => "nova",
        SituacaoLinha::Igual => "igual",
        SituacaoLinha::Ignorada => "ignorada",
        SituacaoLinha::Pendente => "pendente",
        SituacaoLinha::Erro => "erro",
        SituacaoLinha::Importada => "importada",
    };
    let titulos = [
        "Aba",
        "Linha",
        "Data",
        "Nome",
        "Tipo na planilha",
        "Tipo no ZERIS",
        "Equipe",
        "Pago",
        "Resultado",
        "Motivo",
    ];
    Ok(crate::exportacao::Tabela {
        titulos: titulos.iter().map(|t| (*t).to_string()).collect(),
        linhas: v
            .linhas
            .iter()
            .map(|x| {
                vec![
                    x.aba.clone(),
                    x.linha.to_string(),
                    x.data.clone().unwrap_or_default(),
                    x.nome.clone().unwrap_or_default(),
                    x.tipo_legado.clone().unwrap_or_default(),
                    x.tipo_nome.clone().unwrap_or_default(),
                    x.equipe.clone().unwrap_or_default(),
                    x.pago.map_or(String::new(), |p| if p { "1".into() } else { "0".into() }),
                    situacao(x.situacao).into(),
                    x.motivo.clone().unwrap_or_default(),
                ]
            })
            .collect(),
    })
}

fn ja_importada(conn: &Connection, chave: &str) -> Result<bool, Erro> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM ocorrencia WHERE origem = 'legado_planilha' AND ref_externa = ?1
                         AND excluida_em IS NULL)",
        [chave],
        |r| r.get(0),
    )?)
}

// =============================================================================================
// Decisões
// =============================================================================================

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DecisaoDeLinha {
    pub n: i64,
    /// `importar` (duplicata), `ignorar`; `null` volta ao automático.
    #[serde(default)]
    pub acao: Option<DecisaoLinha>,
    /// Tipo escolhido para linha sem tipo (ou para trocar o mapeado).
    #[serde(default)]
    pub tipo_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct PedidoDecisoes {
    /// `versao` da importação que a tela leu.
    pub versao: i64,
    #[serde(default)]
    pub nomes: Vec<DecisaoNome>,
    /// Nomes cuja decisão volta ao automático.
    #[serde(default)]
    pub nomes_desfeitos: Vec<String>,
    #[serde(default)]
    pub linhas: Vec<DecisaoDeLinha>,
}

fn exigir_analisado(l: &Lote) -> Result<(), Erro> {
    if l.estado != EstadoImportacao::Analisado {
        return Err(Erro::ConflitoCodigo {
            codigo: "importacao_encerrada",
            mensagem: "esta importação já foi aplicada ou cancelada".into(),
        });
    }
    Ok(())
}

pub fn decidir(tx: &Transaction<'_>, id: &str, p: &PedidoDecisoes) -> Result<ImportacaoVista, Erro> {
    let l = lote(tx, id)?;
    exigir_analisado(&l)?;
    conferir_versao(Some(p.versao), l.versao)?;
    for d in &p.nomes {
        let existe: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM importacao_linha WHERE lote_id = ?1 AND nome_busca = ?2)",
            [id, &d.nome_busca],
            |r| r.get(0),
        )?;
        if !existe {
            return Err(Erro::Invalido(format!("nome {:?} não está nesta importação", d.nome_busca)));
        }
        let limpo =
            |s: &Option<String>| s.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
        let (pessoa, tel, pix) = match d.acao {
            AcaoNome::Pessoa => {
                let pid = d.pessoa_id.as_deref().ok_or_else(|| Erro::Invalido("escolha a pessoa".into()))?;
                let ok: bool = tx.query_row(
                    "SELECT EXISTS (SELECT 1 FROM pessoa WHERE id = ?1 AND mesclada_em IS NULL)",
                    [pid],
                    |r| r.get(0),
                )?;
                if !ok {
                    return Err(Erro::Invalido("pessoa inexistente".into()));
                }
                (Some(pid.to_string()), None, None)
            }
            AcaoNome::Externo => {
                let (t, x) = (limpo(&d.telefone), limpo(&d.pix_chave));
                if t.is_none() || x.is_none() {
                    return Err(Erro::Invalido("pessoa externa nova precisa de telefone e PIX (D31)".into()));
                }
                (None, t, x)
            }
            AcaoNome::Ignorar => (None, None, None),
        };
        let acao = match d.acao {
            AcaoNome::Pessoa => "pessoa",
            AcaoNome::Externo => "externo",
            AcaoNome::Ignorar => "ignorar",
        };
        tx.execute(
            "INSERT INTO importacao_nome (lote_id, nome_busca, acao, pessoa_id, telefone, pix_chave)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (lote_id, nome_busca) DO UPDATE SET acao = excluded.acao, pessoa_id = excluded.pessoa_id,
                 telefone = excluded.telefone, pix_chave = excluded.pix_chave",
            params![id, d.nome_busca, acao, pessoa, tel, pix],
        )?;
    }
    for nb in &p.nomes_desfeitos {
        tx.execute("DELETE FROM importacao_nome WHERE lote_id = ?1 AND nome_busca = ?2", [id, nb])?;
    }
    for d in &p.linhas {
        if let Some(t) = &d.tipo_id
            && nome_tipo(tx, t)?.is_none()
        {
            return Err(Erro::Invalido("tipo de ocorrência inexistente".into()));
        }
        let acao = d.acao.map(|a| match a {
            DecisaoLinha::Importar => "importar",
            DecisaoLinha::Ignorar => "ignorar",
        });
        let n = tx.execute(
            "UPDATE importacao_linha SET decisao = ?3, tipo_id = ?4 WHERE lote_id = ?1 AND n = ?2",
            params![id, d.n, acao, d.tipo_id],
        )?;
        if n == 0 {
            return Err(Erro::Invalido(format!("linha {} não está nesta importação", d.n)));
        }
    }
    tx.execute("UPDATE importacao_lote SET versao = versao + 1 WHERE id = ?1", [id])?;
    vista(tx, id)
}

pub fn cancelar(tx: &Transaction<'_>, usuario_id: &str, id: &str) -> Result<ImportacaoVista, Erro> {
    let l = lote(tx, id)?;
    exigir_analisado(&l)?;
    tx.execute("UPDATE importacao_lote SET estado = 'cancelado', versao = versao + 1 WHERE id = ?1", [id])?;
    auditoria::registrar(
        tx,
        Registro {
            acao: "mudanca",
            entidade: "importacao_lote",
            entidade_id: id,
            usuario_id: Some(usuario_id),
            antes: Some(json!({ "estado": "analisado" })),
            depois: Some(json!({ "estado": "cancelado" })),
            origem: "ui",
            ..Default::default()
        },
    )?;
    vista(tx, id)
}

// =============================================================================================
// Aplicar
// =============================================================================================

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct PedidoAplicar {
    pub versao: i64,
    /// Obrigatório quando há extras com "Pago" = 1: `true` grava "pago, sem data"; `false` importa
    /// o extra sem a informação de pagamento (D34, HIPÓTESE).
    #[serde(default)]
    pub pago_sem_data: Option<bool>,
}

/// Aplica numa transação: cria os externos decididos, as ocorrências (origem `legado_planilha`,
/// `ref_externa` = chave) e o registro de legado; deriva os dias; marca o lote como aplicado.
pub fn aplicar(
    tx: &Transaction<'_>,
    usuario_id: &str,
    id: &str,
    p: &PedidoAplicar,
) -> Result<ImportacaoVista, Erro> {
    let l = lote(tx, id)?;
    exigir_analisado(&l)?;
    conferir_versao(Some(p.versao), l.versao)?;
    let v = vista(tx, id)?;
    if v.resumo.pendentes > 0 {
        return Err(Erro::ConflitoCodigo {
            codigo: "importacao_pendente",
            mensagem: format!("ainda há {} linha(s) com decisão pendente", v.resumo.pendentes),
        });
    }
    if v.resumo.pago_sem_data > 0 && p.pago_sem_data.is_none() {
        return Err(Erro::InvalidoCodigo {
            codigo: "confirmar_pago",
            mensagem: "confirme se os extras com \"Pago\" = 1 entram como pagos sem data".into(),
        });
    }

    // Externos decididos (fora do lote de desfazer: a pessoa criada fica).
    let mut externos: HashMap<String, String> = HashMap::new();
    for n in v.nomes.iter().filter(|n| n.decisao.as_ref().is_some_and(|d| d.acao == AcaoNome::Externo)) {
        if !v.linhas.iter().any(|x| {
            x.nome_busca.as_deref() == Some(n.nome_busca.as_str()) && x.situacao == SituacaoLinha::Nova
        }) {
            continue;
        }
        let d = n.decisao.as_ref().ok_or_else(|| Erro::interno("decisão"))?;
        let nova: NovaPessoa = serde_json::from_value(json!({
            "nome": n.nome, "telefone": d.telefone, "pix_chave": d.pix_chave, "tipo": TipoVinculo::ExternoExtra,
        }))
        .map_err(|e| Erro::interno(e.to_string()))?;
        let criada = pessoas::criar(tx, usuario_id, &nova, "ui")?;
        externos.insert(n.nome_busca.clone(), criada.id);
    }
    let pessoa_de: HashMap<&str, &str> = v
        .nomes
        .iter()
        .filter_map(|n| n.pessoa.as_ref().map(|p| (n.nome_busca.as_str(), p.id.as_str())))
        .collect();

    let origem = format!("importacao:{id}");
    let _lote = EmLote::iniciar(id);
    let agora = relogio::agora();
    let mut criadas = 0usize;
    for x in v.linhas.iter().filter(|x| x.situacao == SituacaoLinha::Nova) {
        let nb = x.nome_busca.as_deref().ok_or_else(|| Erro::interno("nome"))?;
        let pessoa = pessoa_de
            .get(nb)
            .copied()
            .or_else(|| externos.get(nb).map(String::as_str))
            .ok_or_else(|| Erro::interno("pessoa da linha"))?;
        let data = x.data.as_deref().ok_or_else(|| Erro::interno("data"))?;
        let tipo_id = x.tipo_id.as_deref().ok_or_else(|| Erro::interno("tipo"))?;
        let vinculo = ocorrencias::vinculo_da_pessoa(
            tx,
            pessoa,
            ler_data(data).map_err(|e| Erro::interno(e.to_string()))?,
        )?;
        let chave: String = tx.query_row(
            "SELECT chave FROM importacao_linha WHERE lote_id = ?1 AND n = ?2",
            params![id, x.n],
            |r| r.get(0),
        )?;
        let oid = relogio::novo_id();
        let observacao = format!("Importado do Sentinela ({}, linha {})", x.aba, x.linha);
        tx.execute(
            "INSERT INTO ocorrencia (id, vinculo_id, tipo_id, inicio, fim, observacao, origem, ref_externa,
                                     registrado_em, registrado_por)
             VALUES (?1, ?2, ?3, ?4, ?4, ?5, 'legado_planilha', ?6, ?7, ?8)",
            params![oid, vinculo, tipo_id, data, observacao, chave, agora, usuario_id],
        )?;
        let pago = match (x.pago, tipo_id == TIPO_EXTRA, p.pago_sem_data) {
            (Some(true), true, Some(true)) => Some(true),
            (Some(false), true, _) => Some(false),
            _ => None,
        };
        tx.execute(
            "INSERT INTO ocorrencia_legado (ocorrencia_id, lote_id, aba, linha, tipo_legado, equipe, pago)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![oid, id, x.aba, x.linha, x.tipo_legado, x.equipe, pago],
        )?;
        tx.execute(
            "UPDATE importacao_linha SET resultado = 'novo', ocorrencia_id = ?3 WHERE lote_id = ?1 AND n = ?2",
            params![id, x.n, oid],
        )?;
        let classe: String =
            tx.query_row("SELECT classe_sensibilidade FROM ocorrencia_tipo WHERE id = ?1", [tipo_id], |r| {
                r.get(0)
            })?;
        auditoria::registrar(
            tx,
            Registro {
                acao: "criacao",
                entidade: "ocorrencia",
                entidade_id: &oid,
                usuario_id: Some(usuario_id),
                depois: Some(json!({
                    "pessoa_id": pessoa, "vinculo_id": vinculo, "classe": classe, "tipo_id": tipo_id,
                    "resumo": format!("{} em {} (Sentinela)", x.tipo_nome.as_deref().unwrap_or("Ocorrência"), data_br(data)),
                    "inicio": data, "fim": data, "origem": "legado_planilha", "ref_externa": chave,
                    "tipo_legado": x.tipo_legado, "pago": pago,
                })),
                origem: &origem,
                ..Default::default()
            },
        )?;
        criadas += 1;
    }
    for (situacao, resultado) in [
        (SituacaoLinha::Igual, "igual"),
        (SituacaoLinha::Ignorada, "ignorado"),
        (SituacaoLinha::Erro, "ignorado"),
    ] {
        for x in v.linhas.iter().filter(|x| x.situacao == situacao) {
            tx.execute(
                "UPDATE importacao_linha SET resultado = ?3 WHERE lote_id = ?1 AND n = ?2",
                params![id, x.n, resultado],
            )?;
        }
    }
    let dias = ocorrencias::derivar_faltantes(tx)?;
    let relatorio = json!({
        "criadas": criadas, "iguais": v.resumo.iguais, "ignoradas": v.resumo.ignoradas, "erros": v.resumo.erros,
        "externos_criados": externos.len(), "dias_derivados": dias, "pago_sem_data": p.pago_sem_data,
    });
    tx.execute(
        "UPDATE importacao_lote SET estado = 'aplicado', aplicado_em = ?2, aplicado_por = ?3, pago_sem_data = ?4,
                relatorio = ?5, versao = versao + 1
         WHERE id = ?1",
        params![id, agora, usuario_id, p.pago_sem_data, relatorio.to_string()],
    )?;
    auditoria::registrar(
        tx,
        Registro {
            acao: "mudanca",
            entidade: "importacao_lote",
            entidade_id: id,
            usuario_id: Some(usuario_id),
            antes: Some(json!({ "estado": "analisado" })),
            depois: Some(json!({ "estado": "aplicado", "relatorio": relatorio })),
            origem: &origem,
            ..Default::default()
        },
    )?;
    vista(tx, id)
}

fn data_br(d: &str) -> String {
    match d.split('-').collect::<Vec<_>>().as_slice() {
        [a, m, dia] => format!("{dia}/{m}/{a}"),
        _ => d.to_string(),
    }
}

// =============================================================================================
// Planilha sintética (ADR 0016): só para testes e desenvolvimento
// =============================================================================================

/// XLSX que imita as abas do Sentinela, com os nomes dados (pessoas já cadastradas), um nome
/// desconhecido, uma duplicata exata, uma linha sem tipo, uma linha sem data e extras de
/// externos com "Pago". `externos`: nomes da aba Externo. Datas a partir de `inicio`.
pub fn planilha_sintetica(nomes: &[&str], externos: &[&str], inicio: Date) -> Result<Vec<u8>, Erro> {
    use rust_xlsxwriter::{ExcelDateTime, Format, Workbook};
    let erro = |e: rust_xlsxwriter::XlsxError| Erro::interno(format!("planilha sintética: {e}"));
    let mut wb = Workbook::new();
    let formato = Format::new().set_num_format("dd/mm/yyyy");
    let dia = |n: i64| -> Result<ExcelDateTime, Erro> {
        let d = inicio + Duration::days(n);
        ExcelDateTime::from_ymd(d.year() as u16, d.month() as u8, d.day()).map_err(erro)
    };
    let meses =
        ["Jan.", "Fev.", "Mar.", "Abr.", "Mai.", "Jun.", "Jul.", "Ago.", "Set.", "Out.", "Nov.", "Dez."];
    {
        let ws = wb.add_worksheet().set_name("Eventos - Interno").map_err(erro)?;
        for (c, t) in ["Data", "Competência", "Nome", "Evento", "Check"].iter().enumerate() {
            ws.write_string(0, c as u16, *t).map_err(erro)?;
        }
        let tipos = ["Atestado Plantão", "Extra", "Falta", "Atestado", "Atestado Diaria"];
        let mut linha = 1u32;
        let mut escrever = |ws: &mut rust_xlsxwriter::Worksheet,
                            n: i64,
                            nome: &str,
                            tipo: &str,
                            check: u8|
         -> Result<(), Erro> {
            let d = inicio + Duration::days(n);
            ws.write_datetime_with_format(linha, 0, &dia(n)?, &formato).map_err(erro)?;
            ws.write_string(linha, 1, format!("{}/{}", meses[d.month() as usize - 1], d.year()))
                .map_err(erro)?;
            ws.write_string(linha, 2, nome).map_err(erro)?;
            if !tipo.is_empty() {
                ws.write_string(linha, 3, tipo).map_err(erro)?;
            }
            ws.write_number(linha, 4, f64::from(check)).map_err(erro)?;
            linha += 1;
            Ok(())
        };
        for (i, nome) in nomes.iter().enumerate() {
            for (j, tipo) in tipos.iter().enumerate() {
                escrever(ws, (i * 3 + j * 7) as i64, nome, tipo, u8::from(j == 1))?;
            }
        }
        // Duplicata exata da primeira linha, um nome desconhecido e uma linha sem tipo.
        if let Some(primeiro) = nomes.first() {
            escrever(ws, 0, primeiro, tipos[0], 0)?;
            escrever(ws, 2, primeiro, "", 0)?;
        }
        escrever(ws, 4, "Pessoa Desconhecida Exemplo", "Falta", 0)?;
        // Linha sem data.
        ws.write_string(linha, 2, nomes.first().copied().unwrap_or("Sem Data Exemplo")).map_err(erro)?;
        ws.write_string(linha, 3, "Falta").map_err(erro)?;
    }
    {
        let ws = wb.add_worksheet().set_name("Eventos - Externo").map_err(erro)?;
        for (c, t) in ["Data", "Nome", "Equipe", "Tipo", "Pago"].iter().enumerate() {
            ws.write_string(0, c as u16, *t).map_err(erro)?;
        }
        let mut linha = 1u32;
        for (i, nome) in externos.iter().enumerate() {
            for k in 0..2i64 {
                ws.write_datetime_with_format(linha, 0, &dia(i as i64 * 2 + k * 5)?, &formato)
                    .map_err(erro)?;
                ws.write_string(linha, 1, *nome).map_err(erro)?;
                ws.write_string(linha, 2, if k == 0 { "PL1D" } else { "PL2N" }).map_err(erro)?;
                ws.write_string(
                    linha,
                    3,
                    if k == 0 { "Extra Externo – Cuidador" } else { "Extra da Casa – Cuidador" },
                )
                .map_err(erro)?;
                ws.write_number(linha, 4, if k == 0 { 1.0 } else { 0.0 }).map_err(erro)?;
                linha += 1;
            }
        }
    }
    wb.save_to_buffer().map_err(erro)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn le_a_planilha_sintetica() {
        let inicio = Date::from_calendar_date(2025, Month::October, 1).unwrap();
        let b = planilha_sintetica(&["Ana Exemplo", "Bruno Exemplo"], &["Externa Exemplo"], inicio).unwrap();
        let l = ler_planilha(&b).unwrap();
        // 2 × 5 tipos + duplicata + sem tipo + desconhecido + sem data, e 2 externos.
        assert_eq!(l.len(), 16, "{l:?}");
        assert_eq!(l[0].data.as_deref(), Some("2025-10-01"));
        assert_eq!(l[0].tipo_legado.as_deref(), Some("Atestado Plantão"));
        assert!(l.iter().any(|x| x.chave.ends_with("#2")), "duplicata exata ganha #2");
        assert!(l.iter().any(|x| x.erro.as_deref() == Some("data ausente ou inválida")));
        let ext: Vec<&LinhaLida> = l.iter().filter(|x| x.aba == "Eventos - Externo").collect();
        assert_eq!((ext[0].pago, ext[1].pago), (Some(true), Some(false)));
        assert_eq!(ext[0].equipe.as_deref(), Some("PL1D"));
    }

    #[test]
    fn tipos_legados_d7() {
        for t in ["Atestado Plantão", "Atestado Diaria", "Atestado", "ATESTADO PLANTAO"] {
            assert_eq!(tipo_do_legado(Some(t)), Some(TIPO_ATESTADO), "{t}");
        }
        assert_eq!(tipo_do_legado(Some("Extra Externo – Cuidador")), Some(TIPO_EXTRA));
        assert_eq!(tipo_do_legado(Some("Falta")), Some(TIPO_FALTA));
        assert_eq!(tipo_do_legado(Some("Folga")), None);
        assert_eq!(tipo_do_legado(None), None);
    }

    #[test]
    fn recusa_arquivo_que_nao_e_planilha() {
        assert!(ler_planilha(b"%PDF-1.4 qualquer").is_err());
    }
}
