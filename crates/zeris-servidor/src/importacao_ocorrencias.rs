//! Importação de ocorrências por um modelo do ZERIS (D51): XLSX ou CSV, uma linha por
//! ocorrência, com as colunas achadas pelo cabeçalho (sem acento nem maiúscula):
//!
//! - **Pessoa** (obrigatória): matrícula (`#88` ou `88`), CPF ou nome completo.
//! - **Tipo** (obrigatória): nome ou atalho de um tipo de ocorrência cadastrado.
//! - **Início** (obrigatória): `dd/mm/aaaa`, `aaaa-mm-dd` ou data nativa do XLSX.
//! - **Fim**, **Horas** (`hh:mm` ou minutos) e **Observação** (opcionais).
//!
//! Fluxo em staging: enviar → análise (linhas lidas em `importacao_linha`) → decisões (pessoa
//! não encontrada ou ambígua, tipo desconhecido, repetidas) → prévia → aplicar numa transação →
//! relatório → desfazer o lote. Cada linha passa pelas **mesmas regras do lançamento manual**
//! (vínculo na data, fim, minutos, tipo ativo): o que elas recusam aparece como erro e não entra.
//! Tipos que pedem dados fora do modelo (extra, troca) também são recusados.
//!
//! A identidade, os tipos e o "já existe" são recalculados contra o banco a cada prévia.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Cursor;

use calamine::{Data, Reader, Xlsx, open_workbook_from_rs};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::{Date, Duration, Month};
use zeris_dominio::ficha::{EfeitoOcorrencia, ModalidadeExtra};
use zeris_dominio::{Papel, formatar_data, ler_data};

use crate::auditoria::{self, ComOrigem, EmLote, Registro};
use crate::erro::Erro;
use crate::ficha::conferir_versao;
use crate::ocorrencias::{self, DadosOcorrencia, ExtraImportado};
use crate::pessoas::{Visibilidade, normalizar_busca};
use crate::relogio;

pub const MIME_XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
pub const MIME_CSV: &str = "text/csv";
const MAX_LINHAS: usize = 5000;
const MAX_SUGESTOES: usize = 5;
const ABA_MODELO: &str = "Ocorrências";
const CABECALHO: [&str; 9] =
    ["Pessoa", "Tipo", "Início", "Fim", "Horas", "Observação", "Modalidade", "Pago", "Fornecedor"];

// =============================================================================================
// Leitura
// =============================================================================================

/// Uma linha de dado do arquivo, já normalizada.
#[derive(Debug, Clone, Default)]
pub struct LinhaLida {
    pub linha: u32,
    pub bruto: Value,
    pub pessoa: Option<String>,
    pub pessoa_chave: Option<String>,
    pub tipo: Option<String>,
    pub inicio: Option<String>,
    pub fim: Option<String>,
    pub minutos: Option<i64>,
    pub observacao: Option<String>,
    /// Coluna Modalidade, como veio (só vale em extra).
    pub modalidade: Option<String>,
    /// Coluna Pago: `sim`, `nao` ou a data.
    pub pago: Option<String>,
    /// Coluna Fornecedor, como veio.
    pub fornecedor: Option<String>,
    pub erro: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Arquivo {
    pub linhas: Vec<LinhaLida>,
    /// Ex.: colunas desconhecidas, que foram ignoradas.
    pub avisos: Vec<String>,
    pub mime: &'static str,
}

fn invalido(m: impl Into<String>) -> Erro {
    Erro::InvalidoCodigo { codigo: "planilha_invalida", mensagem: m.into() }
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

fn data_de_serie(f: f64) -> Option<Date> {
    let base = Date::from_calendar_date(1899, Month::December, 30).ok()?;
    if !(1.0..2_958_466.0).contains(&f) {
        return None;
    }
    base.checked_add(Duration::days(f.floor() as i64))
}

fn data_de_texto(s: &str) -> Option<Date> {
    let s = s.trim();
    let iso = match s.split('/').collect::<Vec<_>>().as_slice() {
        [d, m, a] if a.len() == 4 => format!("{a}-{m:0>2}-{d:0>2}"),
        _ => s.to_string(),
    };
    // Data com hora (`2026-12-01T00:00:00`): só o dia.
    let iso = match iso.split_once(['T', ' ']) {
        Some((d, _)) => d.to_string(),
        None => iso,
    };
    ler_data(&iso).ok()
}

/// Célula de data: número de série do Excel ou texto.
fn data_da_celula(c: &Data) -> Option<Date> {
    match c {
        Data::DateTime(d) => data_de_serie(d.as_f64()),
        Data::Float(f) => data_de_serie(*f),
        Data::Int(i) => data_de_serie(*i as f64),
        Data::String(s) | Data::DateTimeIso(s) => data_de_texto(s),
        _ => None,
    }
}

/// `hh:mm` (ou `hh:mm:ss`) ou número de minutos. Célula de hora do XLSX é a fração do dia.
fn minutos_da_celula(c: &Data) -> Result<Option<i64>, ()> {
    let fracao = |f: f64| (f * 1440.0).round() as i64;
    match c {
        Data::Empty => Ok(None),
        Data::DateTime(d) if d.as_f64() < 1.0 => Ok(Some(fracao(d.as_f64()))),
        Data::Float(f) if *f > 0.0 && *f < 1.0 => Ok(Some(fracao(*f))),
        Data::Float(f) if f.fract() == 0.0 => Ok(Some(*f as i64)),
        Data::Int(i) => Ok(Some(*i)),
        Data::String(s) | Data::DateTimeIso(s) => {
            let s = s.trim();
            if s.is_empty() {
                return Ok(None);
            }
            let n = |p: &str| p.trim().parse::<i64>().map_err(|_| ());
            match s.split(':').collect::<Vec<_>>().as_slice() {
                [m] => n(m).map(Some),
                [h, m] | [h, m, _] => {
                    let (h, m) = (n(h)?, n(m)?);
                    if !(0..60).contains(&m) || !(0..=24).contains(&h) {
                        return Err(());
                    }
                    Ok(Some(h * 60 + m))
                }
                _ => Err(()),
            }
        }
        _ => Err(()),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Coluna {
    Pessoa,
    Tipo,
    Inicio,
    Fim,
    Horas,
    Observacao,
    Modalidade,
    Pago,
    Fornecedor,
}

fn coluna(titulo: &str) -> Option<Coluna> {
    match normalizar_busca(titulo).as_str() {
        "pessoa" => Some(Coluna::Pessoa),
        "tipo" => Some(Coluna::Tipo),
        "inicio" => Some(Coluna::Inicio),
        "fim" => Some(Coluna::Fim),
        "horas" => Some(Coluna::Horas),
        "observacao" => Some(Coluna::Observacao),
        "modalidade" => Some(Coluna::Modalidade),
        "pago" => Some(Coluna::Pago),
        "fornecedor" => Some(Coluna::Fornecedor),
        _ => None,
    }
}

/// `sim`, `nao` ou a data em que foi pago.
fn pago_da_celula(c: &Data) -> Result<Option<String>, ()> {
    let Some(t) = texto(c) else { return Ok(None) };
    match normalizar_busca(&t).as_str() {
        "sim" | "true" => Ok(Some("sim".into())),
        "nao" | "false" => Ok(Some("nao".into())),
        _ => data_da_celula(c).map(|d| Some(formatar_data(d))).ok_or(()),
    }
}

/// Os mesmos nomes da tela.
fn modalidade_do_texto(t: &str) -> Option<ModalidadeExtra> {
    use ModalidadeExtra as M;
    let t = normalizar_busca(t);
    let curto = |m: M| match m {
        M::InternoHolerite => "no contracheque",
        M::InternoPorFora => "por fora",
        M::ExternoConhecido => "externo conhecido",
        M::ExternoEmergencia => "emergencia",
        M::Terceirizado => "terceirizado",
    };
    [M::InternoHolerite, M::InternoPorFora, M::ExternoConhecido, M::ExternoEmergencia, M::Terceirizado]
        .into_iter()
        .find(|m| [m.codigo(), &normalizar_busca(m.rotulo()), curto(*m)].contains(&t.as_str()))
}

/// Posição das colunas; `None` se não há Pessoa, Tipo e Início (não é o cabeçalho).
fn colunas(cabecalho: &[Data]) -> Option<(HashMap<Coluna, usize>, Vec<String>)> {
    let mut mapa = HashMap::new();
    let mut desconhecidas = Vec::new();
    for (i, cel) in cabecalho.iter().enumerate() {
        let Some(t) = texto(cel) else { continue };
        match coluna(&t) {
            Some(c) => {
                mapa.entry(c).or_insert(i);
            }
            None => desconhecidas.push(t),
        }
    }
    [Coluna::Pessoa, Coluna::Tipo, Coluna::Inicio]
        .iter()
        .all(|c| mapa.contains_key(c))
        .then_some((mapa, desconhecidas))
}

/// Chave de identidade do que foi digitado em "Pessoa": matrícula, CPF ou nome.
fn chave_pessoa(c: &Data, texto: &str) -> String {
    let t = texto.trim();
    let numerico = matches!(c, Data::Float(_) | Data::Int(_));
    let sem_marca = t.strip_prefix('#').unwrap_or(t);
    let so_numero =
        !sem_marca.is_empty() && sem_marca.chars().all(|c| c.is_ascii_digit() || ".- ".contains(c));
    let digitos: String = sem_marca.chars().filter(char::is_ascii_digit).collect();
    if so_numero && !digitos.is_empty() {
        // 9 a 11 dígitos é CPF (o Excel come os zeros à esquerda); menos que isso, matrícula.
        if (9..=11).contains(&digitos.len()) && !t.starts_with('#') {
            return format!("cpf:{digitos:0>11}");
        }
        if !numerico || digitos.len() < 9 {
            return format!("mat:{}", digitos.trim_start_matches('0'));
        }
    }
    format!("nome:{}", normalizar_busca(t))
}

fn montar(linhas: &[(u32, Vec<Data>)]) -> Result<(Vec<LinhaLida>, Vec<String>), Erro> {
    let Some((i_cab, (col, desconhecidas))) =
        linhas.iter().take(10).enumerate().find_map(|(i, (_, l))| colunas(l).map(|c| (i, c)))
    else {
        return Err(invalido("cabeçalho não encontrado: são obrigatórias as colunas Pessoa, Tipo e Início"));
    };
    let mut saida = Vec::new();
    for (numero, l) in linhas.iter().skip(i_cab + 1) {
        if l.iter().all(|c| texto(c).is_none()) {
            continue;
        }
        let cel = |c: Coluna| col.get(&c).and_then(|i| l.get(*i));
        let pessoa =
            cel(Coluna::Pessoa).and_then(texto).map(|t| t.split_whitespace().collect::<Vec<_>>().join(" "));
        let pessoa_chave = pessoa.as_deref().zip(cel(Coluna::Pessoa)).map(|(t, c)| chave_pessoa(c, t));
        let tipo = cel(Coluna::Tipo).and_then(texto);
        let inicio = cel(Coluna::Inicio).and_then(data_da_celula).map(formatar_data);
        let celula_fim = cel(Coluna::Fim).filter(|c| texto(c).is_some());
        let fim = celula_fim.and_then(data_da_celula).map(formatar_data);
        let minutos = cel(Coluna::Horas).map_or(Ok(None), minutos_da_celula);
        let observacao = cel(Coluna::Observacao).and_then(texto);
        let modalidade = cel(Coluna::Modalidade).and_then(texto);
        let pago = cel(Coluna::Pago).map_or(Ok(None), pago_da_celula);
        let fornecedor = cel(Coluna::Fornecedor).and_then(texto);
        let erro = if pessoa.is_none() && fornecedor.is_none() {
            Some("pessoa vazia".to_string())
        } else if tipo.is_none() {
            Some("tipo vazio".to_string())
        } else if inicio.is_none() {
            Some("início ausente ou inválido".to_string())
        } else if celula_fim.is_some() && fim.is_none() {
            Some("fim inválido".to_string())
        } else if minutos.is_err() {
            Some("horas inválidas (use hh:mm ou minutos)".to_string())
        } else if pago.is_err() {
            Some("pago inválido (use sim, não ou a data)".to_string())
        } else {
            None
        };
        let bruto = Value::Array(l.iter().map(|c| texto(c).map_or(Value::Null, Value::String)).collect());
        saida.push(LinhaLida {
            linha: *numero,
            bruto,
            pessoa,
            pessoa_chave,
            tipo,
            inicio,
            fim,
            minutos: minutos.ok().flatten(),
            observacao,
            modalidade,
            pago: pago.ok().flatten(),
            fornecedor,
            erro,
        });
        if saida.len() > MAX_LINHAS {
            return Err(invalido(format!("no máximo {MAX_LINHAS} linhas por importação")));
        }
    }
    if saida.is_empty() {
        return Err(invalido("o arquivo não tem linhas de dados"));
    }
    let avisos = if desconhecidas.is_empty() {
        Vec::new()
    } else {
        vec![format!("colunas desconhecidas, ignoradas: {}", desconhecidas.join(", "))]
    };
    Ok((saida, avisos))
}

type LinhasBrutas = Vec<(u32, Vec<Data>)>;

fn ler_xlsx(bytes: &[u8]) -> Result<LinhasBrutas, Erro> {
    let mut wb: Xlsx<_> = open_workbook_from_rs(Cursor::new(bytes))
        .map_err(|e| invalido(format!("não é um XLSX legível: {e}")))?;
    let mut nomes = wb.sheet_names();
    // A aba "Ocorrências" primeiro; a aba "Tipos" do modelo nunca tem as três colunas.
    nomes.sort_by_key(|n| normalizar_busca(n) != normalizar_busca(ABA_MODELO));
    for nome in nomes {
        let range = wb.worksheet_range(&nome).map_err(|e| invalido(format!("aba {nome}: {e}")))?;
        let primeira = range.start().map_or(0, |(l, _)| l);
        let linhas: LinhasBrutas = range
            .rows()
            .enumerate()
            .map(|(i, l)| (primeira + u32::try_from(i).unwrap_or(u32::MAX - primeira - 1) + 1, l.to_vec()))
            .collect();
        if linhas.iter().take(10).any(|(_, l)| colunas(l).is_some()) {
            return Ok(linhas);
        }
    }
    Err(invalido("nenhuma aba com o cabeçalho Pessoa, Tipo e Início"))
}

/// CSV com aspas (e quebra de linha dentro delas). O separador é o que mais aparece, fora de
/// aspas, na primeira linha: `;` ou `,`.
fn ler_csv(bytes: &[u8]) -> Result<(LinhasBrutas, char), Erro> {
    let t = std::str::from_utf8(bytes)
        .map_err(|_| invalido("o CSV precisa estar em UTF-8 (no Excel: \"CSV UTF-8\")"))?;
    let t = t.trim_start_matches('\u{feff}');
    let (mut pv, mut v, mut aspas) = (0, 0, false);
    for c in t.chars() {
        match c {
            '"' => aspas = !aspas,
            ';' if !aspas => pv += 1,
            ',' if !aspas => v += 1,
            '\n' if !aspas => break,
            _ => {}
        }
    }
    let sep = if pv >= v { ';' } else { ',' };
    let mut linhas = Vec::new();
    let mut atual: Vec<Data> = Vec::new();
    let mut campo = String::new();
    let (mut aspas, mut numero, mut comeco) = (false, 1u32, 1u32);
    let fecha_campo = |campo: &mut String, atual: &mut Vec<Data>| {
        let c = std::mem::take(campo);
        atual.push(if c.trim().is_empty() { Data::Empty } else { Data::String(c) });
    };
    let mut chars = t.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if aspas && chars.peek() == Some(&'"') => {
                campo.push('"');
                chars.next();
            }
            '"' => aspas = !aspas,
            '\r' if !aspas => {}
            '\n' if !aspas => {
                fecha_campo(&mut campo, &mut atual);
                linhas.push((comeco, std::mem::take(&mut atual)));
                numero += 1;
                comeco = numero;
            }
            c if c == sep && !aspas => fecha_campo(&mut campo, &mut atual),
            c => {
                if c == '\n' {
                    numero += 1;
                }
                campo.push(c);
            }
        }
        if linhas.len() > MAX_LINHAS + 20 {
            return Err(invalido(format!("no máximo {MAX_LINHAS} linhas por importação")));
        }
    }
    if aspas {
        return Err(invalido("CSV com aspas sem fechar"));
    }
    if !campo.is_empty() || !atual.is_empty() {
        fecha_campo(&mut campo, &mut atual);
        linhas.push((comeco, atual));
    }
    Ok((linhas, sep))
}

/// Um separador na Observação sem aspas empurra as colunas seguintes para a direita. Quando a
/// linha tem mais campos que o cabeçalho e isso aparece (há conteúdo além da última coluna, ou o
/// que caiu em Modalidade não é uma modalidade), o excesso volta para a Observação. Devolve as
/// linhas ajustadas.
fn juntar_observacao(linhas: &mut LinhasBrutas, sep: char) -> Vec<u32> {
    let Some((i_cab, largura, col)) = linhas
        .iter()
        .take(10)
        .enumerate()
        .find_map(|(i, (_, l))| colunas(l).map(|(col, _)| (i, l.len(), col)))
    else {
        return Vec::new();
    };
    let Some(&obs) = col.get(&Coluna::Observacao) else { return Vec::new() };
    let mut ajustadas = Vec::new();
    for (numero, l) in linhas.iter_mut().skip(i_cab + 1) {
        let excesso = l.len().saturating_sub(largura);
        if excesso == 0 {
            continue;
        }
        let sobra = l[largura..].iter().any(|c| texto(c).is_some());
        let fora_de_lugar = col.get(&Coluna::Modalidade) == Some(&(obs + 1))
            && l.get(obs + 1).and_then(texto).is_some_and(|t| modalidade_do_texto(&t).is_none());
        if !sobra && !fora_de_lugar {
            continue;
        }
        let junto = l[obs..=obs + excesso].iter().map(texto_cru).collect::<Vec<_>>().join(&sep.to_string());
        l.splice(obs..=obs + excesso, [Data::String(junto)]);
        ajustadas.push(*numero);
    }
    ajustadas
}

fn texto_cru(c: &Data) -> String {
    match c {
        Data::String(s) => s.clone(),
        _ => String::new(),
    }
}

/// Lê um XLSX (detectado pela assinatura de ZIP) ou um CSV.
pub fn ler_arquivo(bytes: &[u8]) -> Result<Arquivo, Erro> {
    let mut juntadas = Vec::new();
    let (brutas, mime) = if bytes.starts_with(b"PK\x03\x04") {
        (ler_xlsx(bytes)?, MIME_XLSX)
    } else if bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
        return Err(invalido("arquivo do Excel antigo (.xls): salve como .xlsx ou CSV"));
    } else if bytes.starts_with(b"%PDF") || bytes.contains(&0) {
        return Err(invalido("o arquivo não é um XLSX nem um CSV"));
    } else {
        let (mut linhas, sep) = ler_csv(bytes)?;
        juntadas = juntar_observacao(&mut linhas, sep);
        (linhas, MIME_CSV)
    };
    let (linhas, mut avisos) = montar(&brutas)?;
    if !juntadas.is_empty() {
        let quais: Vec<String> = juntadas.iter().take(20).map(u32::to_string).collect();
        avisos.push(format!(
            "{} linha(s) com separador na Observação sem aspas: o texto foi juntado na Observação (linhas {}{})",
            juntadas.len(),
            quais.join(", "),
            if juntadas.len() > quais.len() { ", …" } else { "" }
        ));
    }
    Ok(Arquivo { linhas, avisos, mime })
}

// =============================================================================================
// Modelo para baixar
// =============================================================================================

fn importavel(e: EfeitoOcorrencia) -> bool {
    e != EfeitoOcorrencia::Troca
}

/// CSV (`;`, com BOM para o Excel) só com o cabeçalho.
pub fn modelo_csv() -> String {
    format!("\u{feff}{}\r\n", CABECALHO.join(";"))
}

/// XLSX: aba "Ocorrências" só com o cabeçalho e aba "Tipos" com os tipos ativos. Sem pessoas.
pub fn modelo_xlsx(conn: &Connection) -> Result<Vec<u8>, Erro> {
    use rust_xlsxwriter::{Format, Workbook};
    let erro = |e: rust_xlsxwriter::XlsxError| Erro::interno(format!("modelo: {e}"));
    let mut wb = Workbook::new();
    let negrito = Format::new().set_bold();
    let texto_fmt = Format::new().set_num_format("@");
    let data_fmt = Format::new().set_num_format("dd/mm/yyyy");
    let ws = wb.add_worksheet().set_name(ABA_MODELO).map_err(erro)?;
    for (c, t) in CABECALHO.iter().enumerate() {
        ws.write_string_with_format(0, c as u16, *t, &negrito).map_err(erro)?;
    }
    for (c, largura, f) in [
        (0, 34.0, &texto_fmt),
        (1, 26.0, &texto_fmt),
        (2, 12.0, &data_fmt),
        (3, 12.0, &data_fmt),
        (4, 8.0, &texto_fmt),
        (5, 40.0, &texto_fmt),
        (6, 24.0, &texto_fmt),
        (7, 12.0, &texto_fmt),
        (8, 24.0, &texto_fmt),
    ] {
        ws.set_column_width(c, largura).map_err(erro)?;
        ws.set_column_format(c, f).map_err(erro)?;
    }
    let ws = wb.add_worksheet().set_name("Tipos").map_err(erro)?;
    for (c, t) in ["Tipo", "Atalho", "Usa Fim", "Usa Horas", "Pode importar"].iter().enumerate() {
        ws.write_string_with_format(0, c as u16, *t, &negrito).map_err(erro)?;
    }
    ws.set_column_width(0, 34.0).map_err(erro)?;
    ws.set_column_width(4, 40.0).map_err(erro)?;
    let tipos = ocorrencias::listar_tipos(conn)?;
    for (i, t) in tipos.iter().filter(|t| t.ativo).enumerate() {
        let l = u32::try_from(i + 1).unwrap_or(u32::MAX);
        let fim = if t.efeito == EfeitoOcorrencia::Ferias {
            "obrigatório"
        } else if t.efeito.aceita_periodo_aberto() {
            "opcional (vazio: sem volta)"
        } else {
            "opcional (vazio: um dia)"
        };
        let horas = if t.efeito == EfeitoOcorrencia::FaltaParcial { "sim" } else { "não" };
        let pode = if importavel(t.efeito) { "sim" } else { "não: lance pela tela" };
        for (c, v) in
            [t.nome.as_str(), t.atalho.as_deref().unwrap_or(""), fim, horas, pode].iter().enumerate()
        {
            ws.write_string(l, c as u16, *v).map_err(erro)?;
        }
    }
    wb.save_to_buffer().map_err(erro)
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
    arquivo: &Arquivo,
) -> Result<(String, bool), Erro> {
    let existente: Option<String> = tx
        .query_row(
            "SELECT id FROM importacao_lote WHERE fonte = 'ocorrencias' AND arquivo_sha256 = ?1 AND estado <> 'cancelado'",
            [sha256],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = existente {
        return Ok((id, false));
    }
    tx.execute(
        "INSERT OR IGNORE INTO blob (sha256, tamanho, mime, criado_em) VALUES (?1, ?2, ?3, ?4)",
        params![sha256, tamanho, arquivo.mime, relogio::agora()],
    )?;
    let id = relogio::novo_id();
    let nome = nome_arquivo.map(|n| n.chars().take(200).collect::<String>());
    let avisos = json!(arquivo.avisos).to_string();
    tx.execute(
        "INSERT INTO importacao_lote (id, fonte, arquivo_sha256, nome_arquivo, estado, avisos, criado_em, criado_por)
         VALUES (?1, 'ocorrencias', ?2, ?3, 'analisado', ?4, ?5, ?6)",
        params![id, sha256, nome, avisos, relogio::agora(), usuario_id],
    )?;
    let mut stmt = tx.prepare(
        "INSERT INTO importacao_linha (lote_id, n, linha, bruto, pessoa, pessoa_chave, tipo_texto, inicio, fim,
                                       minutos, observacao, erro, modalidade, pago,
                                       fornecedor)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
    )?;
    for (n, l) in arquivo.linhas.iter().enumerate() {
        stmt.execute(params![
            id,
            i64::try_from(n + 1).unwrap_or(i64::MAX),
            l.linha,
            l.bruto.to_string(),
            l.pessoa,
            l.pessoa_chave,
            l.tipo,
            l.inicio,
            l.fim,
            l.minutos,
            l.observacao,
            l.erro,
            l.modalidade,
            l.pago,
            l.fornecedor
        ])?;
    }
    auditoria::registrar(
        tx,
        Registro {
            acao: "criacao",
            entidade: "importacao_lote",
            entidade_id: &id,
            usuario_id: Some(usuario_id),
            depois: Some(
                json!({ "fonte": "ocorrencias", "arquivo_sha256": sha256, "linhas": arquivo.linhas.len() }),
            ),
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
pub enum AcaoPessoa {
    /// Usar a pessoa escolhida.
    Pessoa,
    /// Não importar as linhas desta pessoa.
    Ignorar,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DecisaoPessoa {
    /// `chave` que a prévia devolve.
    pub chave: String,
    pub acao: AcaoPessoa,
    #[serde(default)]
    pub pessoa_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SituacaoPessoa {
    /// Matrícula, CPF ou nome idêntico (sem acento) a uma pessoa só.
    Reconhecida,
    Decidida,
    SemCorrespondencia,
    Ambigua,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct PessoaImportada {
    /// Como veio no arquivo (matrícula, CPF ou nome).
    pub texto: String,
    pub chave: String,
    pub linhas: usize,
    pub primeira_data: Option<String>,
    pub situacao: SituacaoPessoa,
    pub pessoa: Option<PessoaRef>,
    pub decisao: Option<DecisaoPessoa>,
    pub sugestoes: Vec<PessoaRef>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DecisaoTipo {
    /// `chave` que a prévia devolve em `tipos`.
    pub chave: String,
    pub tipo_id: String,
}

/// Um texto da coluna Tipo e o tipo do ZERIS para ele.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct TipoImportado {
    pub texto: String,
    pub chave: String,
    pub linhas: usize,
    pub tipo_id: Option<String>,
    pub tipo_nome: Option<String>,
    /// Escolhido nesta importação (senão, reconhecido pelo nome ou atalho).
    pub decidido: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SituacaoLinha {
    /// Entra na aplicação.
    Nova,
    /// Já existe uma ocorrência da mesma pessoa, tipo e início.
    Igual,
    /// Não entra (decisão, repetida ou pessoa ignorada).
    Ignorada,
    /// Falta decidir algo (ver `pendencia`).
    Pendente,
    /// Linha ilegível ou recusada pelas regras do lançamento; não entra.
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
    /// Fornecedor não cadastrado: mapeie em `decisoes.fornecedores`.
    SemFornecedor,
    /// Extra cuja modalidade não dá para deduzir: escolha em `decisoes.linhas`.
    SemModalidade,
    /// A pessoa não tem vínculo na data (ex.: antes da admissão). Não bloqueia: a linha fica
    /// ignorada, com aviso; corrigido o cadastro, volta como nova.
    SemVinculo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum DecisaoLinha {
    /// Importar mesmo sendo repetida de outra linha do arquivo.
    Importar,
    Ignorar,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct LinhaImportada {
    pub n: i64,
    /// Linha no arquivo (1 = primeira).
    pub linha: i64,
    pub pessoa_texto: Option<String>,
    pub pessoa_chave: Option<String>,
    pub tipo_texto: Option<String>,
    pub tipo_id: Option<String>,
    pub tipo_nome: Option<String>,
    pub inicio: Option<String>,
    pub fim: Option<String>,
    pub minutos: Option<i64>,
    pub observacao: Option<String>,
    pub situacao: SituacaoLinha,
    pub pendencia: Option<PendenciaLinha>,
    /// Texto curto do porquê.
    pub motivo: Option<String>,
    /// Repete outra linha do arquivo (mesma pessoa, tipo e início); por padrão, ignorada.
    pub repetida: bool,
    pub decisao: Option<DecisaoLinha>,
    pub ocorrencia_id: Option<String>,
    /// Só em extra: da coluna, da decisão ou deduzida do vínculo.
    pub modalidade: Option<ModalidadeExtra>,
    /// Só em extra: entra como pago (sem valor; sem o dia, se não veio a data).
    pub pago: Option<bool>,
    pub pago_em: Option<String>,
    pub fornecedor_texto: Option<String>,
    pub fornecedor_id: Option<String>,
    pub fornecedor_nome: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct FornecedorImportado {
    pub texto: String,
    pub chave: String,
    pub linhas: usize,
    pub fornecedor_id: Option<String>,
    pub fornecedor_nome: Option<String>,
    pub decidido: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DecisaoFornecedor {
    pub chave: String,
    pub fornecedor_id: String,
}

/// A opção de lote "Extras até a competência X já foram pagos". Só há quando o arquivo tem extra.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ExtrasImportados {
    pub marcado: bool,
    /// `AAAA-MM` em vigor.
    pub pagos_ate: String,
    /// `AAAA-MM` sugerido: a competência anterior à primeira com fechamento (sem fechamento, o mês
    /// anterior ao atual).
    pub padrao: String,
    /// Extras novos (ou importados) que entram como pagos e como a pagar.
    pub pagos: usize,
    pub a_pagar: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ContagemTipo {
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
pub struct ContagemCompetencia {
    /// `AAAA-MM`.
    pub competencia: String,
    pub novas: usize,
}

/// Linhas pendentes por motivo; `pessoas` e `tipos` contam textos (não linhas) sem decisão.
#[derive(Debug, Clone, Default, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Pendencias {
    pub pessoas: usize,
    pub tipos: usize,
    pub sem_pessoa: usize,
    pub pessoa_ambigua: usize,
    pub sem_tipo: usize,
    pub sem_vinculo: usize,
    pub sem_modalidade: usize,
    /// Textos da coluna Fornecedor sem decisão, e as linhas paradas por isso.
    pub fornecedores: usize,
    pub sem_fornecedor: usize,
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
    pub criado_por: Option<String>,
    pub aplicado_por: Option<String>,
    /// Primeiro e último início lidos.
    pub periodo: Option<Periodo>,
    /// Avisos da leitura (ex.: colunas desconhecidas).
    pub avisos: Vec<String>,
    pub resumo: ResumoImportacao,
    pub pendencias: Pendencias,
    pub por_tipo: Vec<ContagemTipo>,
    /// Novas (ou importadas) por competência do início.
    pub por_competencia: Vec<ContagemCompetencia>,
    pub pessoas: Vec<PessoaImportada>,
    pub tipos: Vec<TipoImportado>,
    pub linhas: Vec<LinhaImportada>,
    pub extras: Option<ExtrasImportados>,
    pub fornecedores: Vec<FornecedorImportado>,
    /// Sem pendências e ainda não aplicado.
    pub pode_aplicar: bool,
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
         WHERE l.fonte = 'ocorrencias' AND (?1 = 0 OR l.estado = 'analisado')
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
    avisos: Vec<String>,
    criado_em: String,
    aplicado_em: Option<String>,
    criado_por: Option<String>,
    aplicado_por: Option<String>,
    extras_pagos: bool,
    extras_pagos_ate: Option<String>,
}

fn lote(conn: &Connection, id: &str) -> Result<Lote, Erro> {
    conn.query_row(
        "SELECT l.nome_arquivo, l.arquivo_sha256, l.estado, l.versao, l.criado_em, l.aplicado_em, l.avisos,
                c.nome, a.nome, l.extras_pagos, l.extras_pagos_ate
         FROM importacao_lote l LEFT JOIN usuario c ON c.id = l.criado_por LEFT JOIN usuario a ON a.id = l.aplicado_por
         WHERE l.id = ?1 AND l.fonte = 'ocorrencias'",
        [id],
        |r| {
            let avisos: Option<String> = r.get(6)?;
            Ok(Lote {
                nome_arquivo: r.get(0)?,
                sha: r.get(1)?,
                estado: estado(&r.get::<_, String>(2)?),
                versao: r.get(3)?,
                criado_em: r.get(4)?,
                aplicado_em: r.get(5)?,
                avisos: avisos.and_then(|a| serde_json::from_str(&a).ok()).unwrap_or_default(),
                criado_por: r.get(7)?,
                aplicado_por: r.get(8)?,
                extras_pagos: r.get(9)?,
                extras_pagos_ate: r.get(10)?,
            })
        },
    )
    .optional()?
    .ok_or(Erro::NaoEncontrado)
}

struct LinhaBanco {
    n: i64,
    linha: i64,
    pessoa: Option<String>,
    pessoa_chave: Option<String>,
    tipo_texto: Option<String>,
    inicio: Option<String>,
    fim: Option<String>,
    minutos: Option<i64>,
    observacao: Option<String>,
    erro: Option<String>,
    decisao: Option<String>,
    ocorrencia_id: Option<String>,
    modalidade: Option<String>,
    pago: Option<String>,
    decisao_modalidade: Option<String>,
    fornecedor: Option<String>,
}

fn linhas_do_lote(conn: &Connection, id: &str) -> Result<Vec<LinhaBanco>, Erro> {
    let mut stmt = conn.prepare(
        "SELECT n, linha, pessoa, pessoa_chave, tipo_texto, inicio, fim, minutos, observacao, erro, decisao,
                ocorrencia_id, modalidade, pago, decisao_modalidade, fornecedor
         FROM importacao_linha WHERE lote_id = ?1 ORDER BY n",
    )?;
    let v = stmt
        .query_map([id], |r| {
            Ok(LinhaBanco {
                n: r.get(0)?,
                linha: r.get(1)?,
                pessoa: r.get(2)?,
                pessoa_chave: r.get(3)?,
                tipo_texto: r.get(4)?,
                inicio: r.get(5)?,
                fim: r.get(6)?,
                minutos: r.get(7)?,
                observacao: r.get(8)?,
                erro: r.get(9)?,
                decisao: r.get(10)?,
                ocorrencia_id: r.get(11)?,
                modalidade: r.get(12)?,
                pago: r.get(13)?,
                decisao_modalidade: r.get(14)?,
                fornecedor: r.get(15)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(v)
}

struct PessoaBusca {
    id: String,
    nome: String,
    cpf: Option<String>,
    matriculas: Vec<i64>,
    nomes: Vec<String>,
}

fn pessoas_para_busca(conn: &Connection) -> Result<Vec<PessoaBusca>, Erro> {
    let mut matriculas: HashMap<String, Vec<i64>> = HashMap::new();
    let mut stmt = conn.prepare("SELECT pessoa_id, matricula FROM vinculo WHERE matricula IS NOT NULL")?;
    let mut linhas = stmt.query([])?;
    while let Some(r) = linhas.next()? {
        // Matrícula é texto na tabela; só as numéricas casam com o `#88` do arquivo.
        let m: rusqlite::types::Value = r.get(1)?;
        let m = match m {
            rusqlite::types::Value::Integer(i) => Some(i),
            rusqlite::types::Value::Text(t) => t.trim().parse().ok(),
            _ => None,
        };
        if let Some(m) = m {
            matriculas.entry(r.get(0)?).or_default().push(m);
        }
    }
    let mut stmt = conn.prepare(
        "SELECT id, nome, apelido, nome_social, cpf FROM pessoa WHERE mesclada_em IS NULL ORDER BY nome",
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
            let matriculas = matriculas.get(&id).cloned().unwrap_or_default();
            Ok(PessoaBusca { id, nome, cpf: r.get(4)?, matriculas, nomes })
        })?
        .collect::<Result<_, _>>()?;
    Ok(v)
}

fn achar<'a>(pessoas: &'a [PessoaBusca], chave: &str) -> Vec<&'a PessoaBusca> {
    match chave.split_once(':') {
        Some(("cpf", c)) => pessoas.iter().filter(|p| p.cpf.as_deref() == Some(c)).collect(),
        Some(("mat", m)) => match m.parse::<i64>() {
            Ok(m) => pessoas.iter().filter(|p| p.matriculas.contains(&m)).collect(),
            Err(_) => Vec::new(),
        },
        Some(("nome", n)) => pessoas.iter().filter(|p| p.nomes.iter().any(|x| x == n)).collect(),
        _ => Vec::new(),
    }
}

/// Pessoas com partes do nome em comum, para escolher (só quando o texto é um nome).
fn sugestoes(pessoas: &[PessoaBusca], chave: &str) -> Vec<PessoaRef> {
    let Some(("nome", n)) = chave.split_once(':') else { return Vec::new() };
    let partes: Vec<&str> = n.split_whitespace().filter(|t| t.chars().count() >= 3).collect();
    let mut pontos: Vec<(usize, &PessoaBusca)> = pessoas
        .iter()
        .map(|p| {
            let achou = |t: &str| p.nomes.iter().any(|x| x.split_whitespace().any(|y| y.starts_with(t)));
            (partes.iter().filter(|t| achou(t)).count(), p)
        })
        .filter(|(n, _)| *n > 0)
        .collect();
    pontos.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.nome.cmp(&b.1.nome)));
    pontos.into_iter().take(MAX_SUGESTOES).map(|(_, p)| referencia(p)).collect()
}

fn referencia(p: &PessoaBusca) -> PessoaRef {
    PessoaRef { id: p.id.clone(), nome: p.nome.clone() }
}

fn decisoes_pessoa(conn: &Connection, id: &str) -> Result<HashMap<String, DecisaoPessoa>, Erro> {
    let mut stmt = conn.prepare("SELECT chave, acao, pessoa_id FROM importacao_pessoa WHERE lote_id = ?1")?;
    let v = stmt
        .query_map([id], |r| {
            let acao: String = r.get(1)?;
            Ok(DecisaoPessoa {
                chave: r.get(0)?,
                acao: if acao == "pessoa" { AcaoPessoa::Pessoa } else { AcaoPessoa::Ignorar },
                pessoa_id: r.get(2)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(v.into_iter().map(|d| (d.chave.clone(), d)).collect())
}

fn decisoes_tipo(conn: &Connection, id: &str) -> Result<HashMap<String, String>, Erro> {
    let mut stmt = conn.prepare("SELECT chave, tipo_id FROM importacao_tipo WHERE lote_id = ?1")?;
    let v = stmt
        .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<HashMap<String, String>, _>>()?;
    Ok(v)
}

/// Fornecedores do arquivo: pelo nome, senão a decisão.
fn fornecedores_do_arquivo(
    conn: &Connection,
    id: &str,
    linhas: &[LinhaBanco],
) -> Result<BTreeMap<String, FornecedorImportado>, Erro> {
    let pares = |sql: &str, p: &[&str]| -> Result<Vec<(String, String)>, Erro> {
        let mut stmt = conn.prepare(sql)?;
        let v = stmt
            .query_map(rusqlite::params_from_iter(p), |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        Ok(v)
    };
    let cadastrados = pares("SELECT id, nome FROM fornecedor ORDER BY ativo DESC, criado_em", &[])?;
    let decididos: HashMap<String, String> =
        pares("SELECT chave, fornecedor_id FROM importacao_fornecedor WHERE lote_id = ?1", &[id])?
            .into_iter()
            .collect();
    let mut saida = BTreeMap::new();
    for t in linhas.iter().filter_map(|x| x.fornecedor.as_deref()) {
        let chave = normalizar_busca(t);
        saida
            .entry(chave.clone())
            .or_insert_with(|| {
                let decidido = decididos.get(&chave);
                let achado = match decidido {
                    Some(d) => cadastrados.iter().find(|(id, _)| id == d),
                    None => cadastrados.iter().find(|(_, nome)| normalizar_busca(nome) == chave),
                };
                FornecedorImportado {
                    texto: t.to_string(),
                    chave: chave.clone(),
                    linhas: 0,
                    fornecedor_id: achado.map(|a| a.0.clone()),
                    fornecedor_nome: achado.map(|a| a.1.clone()),
                    decidido: decidido.is_some(),
                }
            })
            .linhas += 1;
    }
    Ok(saida)
}

/// Extras do fornecedor (sem pessoa) já gravados neste tipo e dia.
fn do_fornecedor(conn: &Connection, fornecedor_id: &str, tipo_id: &str, inicio: &str) -> Result<usize, Erro> {
    let n: i64 = conn.query_row(
        "SELECT count(*) FROM ocorrencia
         WHERE vinculo_id IS NULL AND fornecedor_id = ?1 AND tipo_id = ?2 AND inicio = ?3 AND excluida_em IS NULL",
        [fornecedor_id, tipo_id, inicio],
        |r| r.get(0),
    )?;
    Ok(usize::try_from(n).unwrap_or(0))
}

/// Como cada pessoa do arquivo resolve.
enum Identidade {
    Pessoa(PessoaRef),
    Ignorar,
    SemCorrespondencia,
    Ambigua,
}

fn ja_existe(conn: &Connection, pessoa_id: &str, tipo_id: &str, inicio: &str) -> Result<bool, Erro> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM ocorrencia o JOIN vinculo v ON v.id = o.vinculo_id
                         WHERE v.pessoa_id = ?1 AND o.tipo_id = ?2 AND o.inicio = ?3 AND o.excluida_em IS NULL)",
        [pessoa_id, tipo_id, inicio],
        |r| r.get(0),
    )?)
}

fn dados(pessoa_id: Option<&str>, tipo_id: &str, x: &LinhaBanco) -> DadosOcorrencia {
    DadosOcorrencia {
        pessoa_id: pessoa_id.map(str::to_string),
        tipo_id: tipo_id.to_string(),
        inicio: x.inicio.clone().unwrap_or_default(),
        fim: x.fim.clone(),
        minutos: x.minutos,
        observacao: x.observacao.clone(),
        ..Default::default()
    }
}

/// Prévia recalculada contra o banco (pessoas, vínculos, tipos e o que já existe).
pub fn vista(conn: &Connection, id: &str) -> Result<ImportacaoVista, Erro> {
    let l = lote(conn, id)?;
    let linhas = linhas_do_lote(conn, id)?;
    let pessoas_banco = pessoas_para_busca(conn)?;
    let decididas = decisoes_pessoa(conn, id)?;
    let tipos_decididos = decisoes_tipo(conn, id)?;
    let tipos_banco = ocorrencias::listar_tipos(conn)?;
    let vis = Visibilidade::de(Papel::Direcao);
    let padrao = competencia_paga_padrao(conn)?;
    let pagos_ate = l.extras_pagos_ate.clone().unwrap_or_else(|| padrao.clone());
    let marcado = l.extras_pagos;
    let mut extras = ExtrasImportados { marcado, pagos_ate, padrao, pagos: 0, a_pagar: 0 };
    let mut tem_extra = false;
    let fornecedores = fornecedores_do_arquivo(conn, id, &linhas)?;
    // Extras só de fornecedor não têm quem trabalhou: várias linhas iguais são vários extras.
    let mut ordem_fornecedor: HashMap<(String, String, String), usize> = HashMap::new();

    // Pessoas do arquivo.
    let mut por_chave: BTreeMap<&str, (&str, usize, Option<&str>)> = BTreeMap::new();
    for x in &linhas {
        if let (Some(k), Some(t)) = (&x.pessoa_chave, &x.pessoa) {
            let e = por_chave.entry(k).or_insert((t, 0, None));
            e.1 += 1;
            if let Some(d) = x.inicio.as_deref()
                && e.2.is_none_or(|p| d < p)
            {
                e.2 = Some(d);
            }
        }
    }
    let mut identidade: HashMap<&str, Identidade> = HashMap::new();
    let mut pessoas = Vec::new();
    for (chave, (texto, n, primeira)) in &por_chave {
        let achadas = achar(&pessoas_banco, chave);
        let decisao = decididas.get(*chave).cloned();
        let (situacao, ident) = match (&decisao, achadas.as_slice()) {
            (Some(d), _) if d.acao == AcaoPessoa::Ignorar => (SituacaoPessoa::Decidida, Identidade::Ignorar),
            (Some(d), _) => match pessoas_banco.iter().find(|p| Some(&p.id) == d.pessoa_id.as_ref()) {
                Some(p) => (SituacaoPessoa::Decidida, Identidade::Pessoa(referencia(p))),
                // A escolhida foi mesclada ou não existe mais: volta a pendente.
                None => (SituacaoPessoa::SemCorrespondencia, Identidade::SemCorrespondencia),
            },
            (None, [p]) => (SituacaoPessoa::Reconhecida, Identidade::Pessoa(referencia(p))),
            (None, []) => (SituacaoPessoa::SemCorrespondencia, Identidade::SemCorrespondencia),
            (None, _) => (SituacaoPessoa::Ambigua, Identidade::Ambigua),
        };
        let sugestoes = match situacao {
            SituacaoPessoa::SemCorrespondencia => sugestoes(&pessoas_banco, chave),
            SituacaoPessoa::Ambigua => achadas.iter().map(|p| referencia(p)).collect(),
            _ => Vec::new(),
        };
        pessoas.push(PessoaImportada {
            texto: (*texto).to_string(),
            chave: (*chave).to_string(),
            linhas: *n,
            primeira_data: primeira.map(str::to_string),
            situacao,
            pessoa: match &ident {
                Identidade::Pessoa(p) => Some(p.clone()),
                _ => None,
            },
            decisao,
            sugestoes,
        });
        identidade.insert(chave, ident);
    }

    // Tipos do arquivo: nome ou atalho, senão a decisão.
    let mut tipos: BTreeMap<String, TipoImportado> = BTreeMap::new();
    for x in &linhas {
        let Some(t) = &x.tipo_texto else { continue };
        let chave = normalizar_busca(t);
        tipos
            .entry(chave.clone())
            .or_insert_with(|| {
                let decidido = tipos_decididos.get(&chave);
                let tipo = match decidido {
                    Some(d) => tipos_banco.iter().find(|y| &y.id == d),
                    None => tipos_banco.iter().find(|y| normalizar_busca(&y.nome) == chave).or_else(|| {
                        tipos_banco
                            .iter()
                            .find(|y| y.atalho.as_deref().is_some_and(|a| normalizar_busca(a) == chave))
                    }),
                };
                TipoImportado {
                    texto: t.clone(),
                    chave: chave.clone(),
                    linhas: 0,
                    tipo_id: tipo.map(|y| y.id.clone()),
                    tipo_nome: tipo.map(|y| y.nome.clone()),
                    decidido: decidido.is_some(),
                }
            })
            .linhas += 1;
    }

    // Linha a linha.
    let aplicado = l.estado == EstadoImportacao::Aplicado;
    let mut saida = Vec::new();
    let mut resumo = ResumoImportacao { total: linhas.len(), ..Default::default() };
    let mut por_tipo: BTreeMap<Option<String>, (usize, usize)> = BTreeMap::new();
    let mut por_competencia: BTreeMap<String, usize> = BTreeMap::new();
    let mut pendencias = Pendencias::default();
    let mut periodo: Option<Periodo> = None;
    let mut vistas: HashSet<(String, String, String)> = HashSet::new();
    for x in &linhas {
        let tipo = x.tipo_texto.as_deref().and_then(|t| tipos.get(&normalizar_busca(t)));
        let tipo_id = tipo.and_then(|t| t.tipo_id.clone());
        let tipo_nome = tipo.and_then(|t| t.tipo_nome.clone());
        let decisao = match x.decisao.as_deref() {
            Some("importar") => Some(DecisaoLinha::Importar),
            Some("ignorar") => Some(DecisaoLinha::Ignorar),
            _ => None,
        };
        let ident = x.pessoa_chave.as_deref().and_then(|k| identidade.get(k));
        let pessoa = match ident {
            Some(Identidade::Pessoa(p)) => Some(p),
            _ => None,
        };
        let chave_repeticao = match (pessoa, &tipo_id, &x.inicio) {
            (Some(p), Some(t), Some(i)) => Some((p.id.clone(), t.clone(), i.clone())),
            _ => None,
        };
        let repetida = chave_repeticao.as_ref().is_some_and(|k| !vistas.insert(k.clone()));
        let efeito =
            tipo_id.as_deref().and_then(|t| tipos_banco.iter().find(|y| y.id == t)).map(|y| y.efeito);
        let fornecedor = x.fornecedor.as_deref().and_then(|t| fornecedores.get(&normalizar_busca(t)));
        let fornecedor_id = fornecedor.and_then(|f| f.fornecedor_id.clone());
        let sem_pessoa_no_arquivo = x.pessoa.is_none();
        let e_extra = efeito.is_some_and(EfeitoOcorrencia::e_extra);
        let ja_do_fornecedor = match (&fornecedor_id, &tipo_id, &x.inicio) {
            (Some(f), Some(t), Some(i)) if sem_pessoa_no_arquivo && x.erro.is_none() => {
                let n = ordem_fornecedor.entry((f.clone(), t.clone(), i.clone())).or_insert(0);
                *n += 1;
                do_fornecedor(conn, f, t, i)? >= *n
            }
            _ => false,
        };
        let (modalidade, pago) = if e_extra {
            tem_extra = true;
            let modalidade = match (&x.decisao_modalidade, &x.modalidade) {
                (Some(d), _) => ModalidadeExtra::de_codigo(d),
                (None, Some(t)) => modalidade_do_texto(t),
                (None, None) if x.fornecedor.is_some() => Some(ModalidadeExtra::Terceirizado),
                (None, None) => pessoa.map(|p| deduzir(conn, &p.id, x)).transpose()?.flatten(),
            };
            let pago = match x.pago.as_deref() {
                Some("sim") => (true, None),
                Some("nao") => (false, None),
                Some(dia) => (true, Some(dia.to_string())),
                None => {
                    let ate = extras.pagos_ate.as_str();
                    (extras.marcado && x.inicio.as_deref().is_some_and(|i| &i[..7] <= ate), None)
                }
            };
            (modalidade, Some(pago))
        } else {
            (None, None)
        };
        let (situacao, pendencia, motivo) = if aplicado {
            match &x.ocorrencia_id {
                Some(_) => (SituacaoLinha::Importada, None, None),
                None => (SituacaoLinha::Ignorada, None, None),
            }
        } else if let Some(e) = &x.erro {
            (SituacaoLinha::Erro, None, Some(e.clone()))
        } else if decisao == Some(DecisaoLinha::Ignorar) {
            (SituacaoLinha::Ignorada, None, Some("ignorada por decisão".to_string()))
        } else if matches!(ident, Some(Identidade::Ignorar)) {
            (SituacaoLinha::Ignorada, None, Some("pessoa ignorada".to_string()))
        } else if let (Some(p), Some(t), Some(i)) = (pessoa, &tipo_id, &x.inicio)
            && ja_existe(conn, &p.id, t, i)?
        {
            (SituacaoLinha::Igual, None, Some("já existe (pessoa, tipo e início)".to_string()))
        } else if ja_do_fornecedor {
            (SituacaoLinha::Igual, None, Some("já existe (fornecedor, tipo e início)".to_string()))
        } else if repetida && decisao != Some(DecisaoLinha::Importar) {
            (SituacaoLinha::Ignorada, None, Some("repetida de outra linha do arquivo".to_string()))
        } else {
            let sem_fornecedor = x.fornecedor.is_some() && fornecedor_id.is_none();
            let extra =
                || pago.clone().map(|(pago, pago_em)| (modalidade, pago, pago_em, fornecedor_id.clone()));
            match (ident, &tipo_id) {
                _ if tipo_id.is_some() && x.fornecedor.is_some() && !e_extra => {
                    (SituacaoLinha::Erro, None, Some("fornecedor só em extra".to_string()))
                }
                (_, Some(_)) if sem_fornecedor => (
                    SituacaoLinha::Pendente,
                    Some(PendenciaLinha::SemFornecedor),
                    Some("fornecedor não cadastrado".to_string()),
                ),
                (None, Some(t)) if sem_pessoa_no_arquivo => conferir(conn, vis, None, t, x, efeito, extra())?,
                (None, None) if sem_pessoa_no_arquivo => (
                    SituacaoLinha::Pendente,
                    Some(PendenciaLinha::SemTipo),
                    Some("tipo desconhecido".to_string()),
                ),
                (Some(Identidade::Ambigua), _) => (
                    SituacaoLinha::Pendente,
                    Some(PendenciaLinha::PessoaAmbigua),
                    Some("mais de uma pessoa".to_string()),
                ),
                (Some(Identidade::Pessoa(_)), None) => (
                    SituacaoLinha::Pendente,
                    Some(PendenciaLinha::SemTipo),
                    Some("tipo desconhecido".to_string()),
                ),
                (Some(Identidade::Pessoa(p)), Some(t)) => {
                    conferir(conn, vis, Some(p), t, x, efeito, extra())?
                }
                _ => (
                    SituacaoLinha::Pendente,
                    Some(PendenciaLinha::SemPessoa),
                    Some("pessoa não encontrada".to_string()),
                ),
            }
        };
        if let Some(d) = &x.inicio {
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
            Some(PendenciaLinha::SemModalidade) => pendencias.sem_modalidade += 1,
            Some(PendenciaLinha::SemFornecedor) => pendencias.sem_fornecedor += 1,
            None => {}
        }
        match situacao {
            SituacaoLinha::Nova => resumo.novas += 1,
            SituacaoLinha::Igual => resumo.iguais += 1,
            SituacaoLinha::Ignorada => resumo.ignoradas += 1,
            SituacaoLinha::Pendente => resumo.pendentes += 1,
            SituacaoLinha::Erro => resumo.erros += 1,
            SituacaoLinha::Importada => resumo.importadas += 1,
        }
        if matches!(situacao, SituacaoLinha::Nova | SituacaoLinha::Igual | SituacaoLinha::Importada) {
            let e = por_tipo.entry(tipo_nome.clone()).or_insert((0, 0));
            if situacao == SituacaoLinha::Igual {
                e.1 += 1;
            } else {
                e.0 += 1;
            }
        }
        if let Some((ja_pago, _)) = &pago
            && matches!(situacao, SituacaoLinha::Nova | SituacaoLinha::Importada)
        {
            *if *ja_pago { &mut extras.pagos } else { &mut extras.a_pagar } += 1;
        }
        saida.push(LinhaImportada {
            n: x.n,
            linha: x.linha,
            pessoa_texto: x.pessoa.clone(),
            pessoa_chave: x.pessoa_chave.clone(),
            tipo_texto: x.tipo_texto.clone(),
            tipo_id,
            tipo_nome,
            inicio: x.inicio.clone(),
            fim: x.fim.clone(),
            minutos: x.minutos,
            observacao: x.observacao.clone(),
            situacao,
            pendencia,
            motivo,
            repetida,
            decisao,
            ocorrencia_id: x.ocorrencia_id.clone(),
            modalidade,
            pago: pago.as_ref().map(|p| p.0),
            pago_em: pago.and_then(|p| p.1),
            fornecedor_texto: x.fornecedor.clone(),
            fornecedor_id,
            fornecedor_nome: fornecedor.and_then(|f| f.fornecedor_nome.clone()),
        });
    }
    pendencias.pessoas = pessoas
        .iter()
        .filter(|p| {
            saida.iter().any(|x| {
                x.pessoa_chave.as_deref() == Some(p.chave.as_str())
                    && matches!(x.pendencia, Some(PendenciaLinha::SemPessoa | PendenciaLinha::PessoaAmbigua))
            })
        })
        .count();
    pendencias.fornecedores = fornecedores
        .values()
        .filter(|f| {
            saida.iter().any(|x| {
                x.pendencia == Some(PendenciaLinha::SemFornecedor)
                    && x.fornecedor_texto.as_deref().is_some_and(|y| normalizar_busca(y) == f.chave)
            })
        })
        .count();
    pendencias.tipos = tipos
        .values()
        .filter(|t| {
            saida.iter().any(|x| {
                x.pendencia == Some(PendenciaLinha::SemTipo)
                    && x.tipo_texto.as_deref().is_some_and(|y| normalizar_busca(y) == t.chave)
            })
        })
        .count();
    Ok(ImportacaoVista {
        id: id.to_string(),
        nome_arquivo: l.nome_arquivo,
        arquivo_sha256: l.sha,
        estado: l.estado,
        versao: l.versao,
        criado_em: l.criado_em,
        aplicado_em: l.aplicado_em,
        criado_por: l.criado_por,
        aplicado_por: l.aplicado_por,
        periodo,
        avisos: {
            let mut avisos = l.avisos;
            if pendencias.sem_vinculo > 0 {
                avisos.push(format!(
                    "{} linha(s) em data sem vínculo (ex.: antes da admissão) não entram. Se o cadastro estiver errado, corrija antes de aplicar.",
                    pendencias.sem_vinculo
                ));
            }
            avisos
        },
        pode_aplicar: l.estado == EstadoImportacao::Analisado && resumo.pendentes == 0 && resumo.novas > 0,
        resumo,
        pendencias,
        por_tipo: por_tipo
            .into_iter()
            .map(|(tipo_nome, (novas, iguais))| ContagemTipo { tipo_nome, novas, iguais })
            .collect(),
        por_competencia: por_competencia
            .into_iter()
            .map(|(competencia, novas)| ContagemCompetencia { competencia, novas })
            .collect(),
        pessoas,
        tipos: tipos.into_values().collect(),
        linhas: saida,
        extras: tem_extra.then_some(extras),
        fornecedores: fornecedores.into_values().collect(),
    })
}

/// (modalidade, pago, dia do pagamento, fornecedor).
type ExtraLido = (Option<ModalidadeExtra>, bool, Option<String>, Option<String>);

type Resultado = (SituacaoLinha, Option<PendenciaLinha>, Option<String>);

/// Competência até a qual os extras são dados como pagos, se ninguém disser outra.
fn competencia_paga_padrao(conn: &Connection) -> Result<String, Erro> {
    let primeira: Option<String> =
        conn.query_row("SELECT min(competencia) FROM fechamento", [], |r| r.get(0))?;
    let primeira = primeira.unwrap_or_else(|| relogio::agora()[..7].to_string());
    let dia = ler_data(&format!("{primeira}-01")).map_err(|e| Erro::interno(e.to_string()))?;
    Ok(formatar_data(dia - Duration::days(1))[..7].to_string())
}

/// A mesma sugestão da tela: pessoa externa é "externo conhecido"; da casa, "interno por fora".
fn deduzir(conn: &Connection, pessoa_id: &str, x: &LinhaBanco) -> Result<Option<ModalidadeExtra>, Erro> {
    let Some(dia) = x.inicio.as_deref().and_then(|d| ler_data(d).ok()) else { return Ok(None) };
    let Ok(v) = ocorrencias::vinculo_da_pessoa(conn, pessoa_id, dia) else { return Ok(None) };
    let tipo: String = conn.query_row("SELECT tipo FROM vinculo WHERE id = ?1", [v], |r| r.get(0))?;
    Ok(Some(if tipo == "externo_extra" {
        ModalidadeExtra::ExternoConhecido
    } else {
        ModalidadeExtra::InternoPorFora
    }))
}

/// As regras do lançamento manual, sem gravar. `extra`: (modalidade, pago, dia do pagamento).
fn conferir(
    conn: &Connection,
    vis: Visibilidade,
    pessoa: Option<&PessoaRef>,
    tipo_id: &str,
    x: &LinhaBanco,
    efeito: Option<EfeitoOcorrencia>,
    extra: Option<ExtraLido>,
) -> Result<Resultado, Erro> {
    if efeito.is_some_and(|e| !importavel(e)) {
        let motivo = "a troca de plantão pede a outra perna: lance pela tela";
        return Ok((SituacaoLinha::Erro, None, Some(motivo.to_string())));
    }
    let dia = x.inicio.as_deref().and_then(|d| ler_data(d).ok()).ok_or_else(|| Erro::interno("início"))?;
    let vinculo = pessoa.map(|p| ocorrencias::vinculo_da_pessoa(conn, &p.id, dia)).transpose();
    let Ok(vinculo) = vinculo else {
        // Não trava o arquivo: a linha fica de fora, com aviso. Corrigido o cadastro, a prévia
        // (recalculada a cada leitura) passa a mostrá-la como nova.
        return Ok((
            SituacaoLinha::Ignorada,
            Some(PendenciaLinha::SemVinculo),
            Some(format!(
                "{} sem vínculo nesta data (antes da admissão ou depois do desligamento): não entra",
                pessoa.map_or("", |p| p.nome.as_str())
            )),
        ));
    };
    let extra = match extra {
        None => None,
        Some((modalidade, pago, pago_em, fornecedor_id)) => {
            let pedir = |motivo: String| {
                Ok((SituacaoLinha::Pendente, Some(PendenciaLinha::SemModalidade), Some(motivo)))
            };
            let Some(modalidade) = modalidade else {
                return pedir("modalidade do extra não reconhecida: escolha".to_string());
            };
            let tipo: Option<String> = vinculo
                .map(|v| conn.query_row("SELECT tipo FROM vinculo WHERE id = ?1", [v], |r| r.get(0)))
                .transpose()?;
            if modalidade == ModalidadeExtra::Terceirizado && fornecedor_id.is_none() {
                return pedir(
                    "o terceirizado pede o fornecedor: escolha outra ou ignore a linha".to_string(),
                );
            }
            if let Some(e) = efeito
                && let Err(Erro::Invalido(m)) =
                    ocorrencias::conferir_modalidade(modalidade, e, tipo.as_deref())
            {
                return pedir(m);
            }
            Some(ExtraImportado { modalidade, pago, pago_em, fornecedor_id })
        }
    };
    match ocorrencias::conferir_dados(
        conn,
        vis,
        &dados(pessoa.map(|p| p.id.as_str()), tipo_id, x),
        extra.as_ref(),
    ) {
        Ok(()) => Ok((SituacaoLinha::Nova, None, None)),
        Err(Erro::Invalido(m) | Erro::InvalidoCodigo { mensagem: m, .. }) => {
            Ok((SituacaoLinha::Erro, None, Some(m)))
        }
        Err(e) => Err(e),
    }
}

/// Relatório baixável: uma linha por linha do arquivo, com o resultado e o motivo.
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
        "Linha",
        "Pessoa",
        "Tipo no arquivo",
        "Tipo no ZERIS",
        "Início",
        "Fim",
        "Minutos",
        "Observação",
        "Modalidade",
        "Pago",
        "Fornecedor",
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
                    x.linha.to_string(),
                    x.pessoa_texto.clone().unwrap_or_default(),
                    x.tipo_texto.clone().unwrap_or_default(),
                    x.tipo_nome.clone().unwrap_or_default(),
                    x.inicio.clone().unwrap_or_default(),
                    x.fim.clone().unwrap_or_default(),
                    x.minutos.map(|m| m.to_string()).unwrap_or_default(),
                    x.observacao.clone().unwrap_or_default(),
                    x.modalidade.map(|m| m.rotulo().to_string()).unwrap_or_default(),
                    match (&x.pago_em, x.pago) {
                        (Some(d), _) => d.clone(),
                        (None, Some(true)) => "sim".into(),
                        (None, Some(false)) => "não".into(),
                        (None, None) => String::new(),
                    },
                    x.fornecedor_nome.clone().or_else(|| x.fornecedor_texto.clone()).unwrap_or_default(),
                    situacao(x.situacao).into(),
                    x.motivo.clone().unwrap_or_default(),
                ]
            })
            .collect(),
    })
}

// =============================================================================================
// Decisões
// =============================================================================================

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DecisaoDeLinha {
    pub n: i64,
    /// `importar` (repetida) ou `ignorar`; `null` volta ao automático.
    #[serde(default)]
    pub acao: Option<DecisaoLinha>,
    /// Modalidade do extra desta linha; `null` volta ao automático. Cada item substitui as duas
    /// escolhas da linha.
    #[serde(default)]
    pub modalidade: Option<ModalidadeExtra>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DecisaoExtrasPagos {
    pub marcado: bool,
    /// `AAAA-MM`; `null` = o padrão.
    #[serde(default)]
    pub ate: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct PedidoDecisoes {
    /// `versao` da importação que a tela leu.
    pub versao: i64,
    #[serde(default)]
    pub pessoas: Vec<DecisaoPessoa>,
    /// Pessoas cuja decisão volta ao automático.
    #[serde(default)]
    pub pessoas_desfeitas: Vec<String>,
    #[serde(default)]
    pub tipos: Vec<DecisaoTipo>,
    #[serde(default)]
    pub tipos_desfeitos: Vec<String>,
    #[serde(default)]
    pub linhas: Vec<DecisaoDeLinha>,
    #[serde(default)]
    pub extras_pagos: Option<DecisaoExtrasPagos>,
    #[serde(default)]
    pub fornecedores: Vec<DecisaoFornecedor>,
    #[serde(default)]
    pub fornecedores_desfeitos: Vec<String>,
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
    let atual = vista(tx, id)?;
    for d in &p.pessoas {
        if !atual.pessoas.iter().any(|x| x.chave == d.chave) {
            return Err(Erro::Invalido("pessoa que não está nesta importação".into()));
        }
        let pessoa = match d.acao {
            AcaoPessoa::Pessoa => {
                let pid = d.pessoa_id.as_deref().ok_or_else(|| Erro::Invalido("escolha a pessoa".into()))?;
                let ok: bool = tx.query_row(
                    "SELECT EXISTS (SELECT 1 FROM pessoa WHERE id = ?1 AND mesclada_em IS NULL)",
                    [pid],
                    |r| r.get(0),
                )?;
                if !ok {
                    return Err(Erro::Invalido("pessoa inexistente".into()));
                }
                Some(pid.to_string())
            }
            AcaoPessoa::Ignorar => None,
        };
        let acao = if pessoa.is_some() { "pessoa" } else { "ignorar" };
        tx.execute(
            "INSERT INTO importacao_pessoa (lote_id, chave, acao, pessoa_id) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (lote_id, chave) DO UPDATE SET acao = excluded.acao, pessoa_id = excluded.pessoa_id",
            params![id, d.chave, acao, pessoa],
        )?;
    }
    for chave in &p.pessoas_desfeitas {
        tx.execute("DELETE FROM importacao_pessoa WHERE lote_id = ?1 AND chave = ?2", [id, chave])?;
    }
    for d in &p.tipos {
        if !atual.tipos.iter().any(|x| x.chave == d.chave) {
            return Err(Erro::Invalido("tipo que não está nesta importação".into()));
        }
        let existe: bool =
            tx.query_row("SELECT EXISTS (SELECT 1 FROM ocorrencia_tipo WHERE id = ?1)", [&d.tipo_id], |r| {
                r.get(0)
            })?;
        if !existe {
            return Err(Erro::Invalido("tipo de ocorrência inexistente".into()));
        }
        tx.execute(
            "INSERT INTO importacao_tipo (lote_id, chave, tipo_id) VALUES (?1, ?2, ?3)
             ON CONFLICT (lote_id, chave) DO UPDATE SET tipo_id = excluded.tipo_id",
            params![id, d.chave, d.tipo_id],
        )?;
    }
    for chave in &p.tipos_desfeitos {
        tx.execute("DELETE FROM importacao_tipo WHERE lote_id = ?1 AND chave = ?2", [id, chave])?;
    }
    for d in &p.linhas {
        let acao = d.acao.map(|a| match a {
            DecisaoLinha::Importar => "importar",
            DecisaoLinha::Ignorar => "ignorar",
        });
        let n = tx.execute(
            "UPDATE importacao_linha SET decisao = ?3, decisao_modalidade = ?4 WHERE lote_id = ?1 AND n = ?2",
            params![id, d.n, acao, d.modalidade.map(ModalidadeExtra::codigo)],
        )?;
        if n == 0 {
            return Err(Erro::Invalido(format!("linha {} não está nesta importação", d.n)));
        }
    }
    for d in &p.fornecedores {
        if !atual.fornecedores.iter().any(|x| x.chave == d.chave) {
            return Err(Erro::Invalido("fornecedor que não está nesta importação".into()));
        }
        let existe: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM fornecedor WHERE id = ?1)",
            [&d.fornecedor_id],
            |r| r.get(0),
        )?;
        if !existe {
            return Err(Erro::Invalido("fornecedor inexistente".into()));
        }
        tx.execute(
            "INSERT INTO importacao_fornecedor (lote_id, chave, fornecedor_id) VALUES (?1, ?2, ?3)
             ON CONFLICT (lote_id, chave) DO UPDATE SET fornecedor_id = excluded.fornecedor_id",
            params![id, d.chave, d.fornecedor_id],
        )?;
    }
    for chave in &p.fornecedores_desfeitos {
        tx.execute("DELETE FROM importacao_fornecedor WHERE lote_id = ?1 AND chave = ?2", [id, chave])?;
    }
    if let Some(e) = &p.extras_pagos {
        if let Some(a) = &e.ate
            && (a.len() != 7 || ler_data(&format!("{a}-01")).is_err())
        {
            return Err(Erro::Invalido("competência inválida (use AAAA-MM)".into()));
        }
        tx.execute(
            "UPDATE importacao_lote SET extras_pagos = ?2, extras_pagos_ate = ?3 WHERE id = ?1",
            params![id, e.marcado, e.ate],
        )?;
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
}

/// Aplica numa transação: cria as ocorrências pelas mesmas regras do lançamento manual (origem
/// `importacao`), guarda a procedência e marca o lote como aplicado.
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
    let pessoa_de: HashMap<&str, &str> = v
        .pessoas
        .iter()
        .filter_map(|x| x.pessoa.as_ref().map(|p| (x.chave.as_str(), p.id.as_str())))
        .collect();
    let brutas: HashMap<i64, LinhaBanco> = linhas_do_lote(tx, id)?.into_iter().map(|x| (x.n, x)).collect();
    let vis = Visibilidade::de(Papel::Direcao);
    let mut criadas = 0usize;
    {
        let _lote = EmLote::iniciar(id);
        let _origem = ComOrigem::iniciar("importacao");
        for x in v.linhas.iter().filter(|x| x.situacao == SituacaoLinha::Nova) {
            let pessoa = x.pessoa_chave.as_deref().and_then(|k| pessoa_de.get(k)).copied();
            if pessoa.is_none() && x.pessoa_texto.is_some() {
                return Err(Erro::interno("pessoa da linha"));
            }
            let tipo = x.tipo_id.as_deref().ok_or_else(|| Erro::interno("tipo"))?;
            let bruta = brutas.get(&x.n).ok_or_else(|| Erro::interno("linha"))?;
            let extra = x.modalidade.zip(x.pago).map(|(modalidade, pago)| ExtraImportado {
                modalidade,
                pago,
                pago_em: x.pago_em.clone(),
                fornecedor_id: x.fornecedor_id.clone(),
            });
            let d = dados(pessoa, tipo, bruta);
            let oid = ocorrencias::criar_importada(tx, usuario_id, vis, &d, extra.as_ref())?.id;
            tx.execute(
                "UPDATE ocorrencia SET origem = 'importacao', ref_externa = ?2 WHERE id = ?1",
                params![oid, format!("{id}:{}", x.n)],
            )?;
            tx.execute(
                "INSERT INTO ocorrencia_importada (ocorrencia_id, lote_id, linha) VALUES (?1, ?2, ?3)",
                params![oid, id, x.linha],
            )?;
            tx.execute(
                "UPDATE importacao_linha SET resultado = 'novo', ocorrencia_id = ?3 WHERE lote_id = ?1 AND n = ?2",
                params![id, x.n, oid],
            )?;
            criadas += 1;
        }
    }
    for x in &v.linhas {
        let resultado = match x.situacao {
            SituacaoLinha::Igual => "igual",
            SituacaoLinha::Ignorada | SituacaoLinha::Erro => "ignorado",
            _ => continue,
        };
        tx.execute(
            "UPDATE importacao_linha SET resultado = ?3 WHERE lote_id = ?1 AND n = ?2",
            params![id, x.n, resultado],
        )?;
    }
    let relatorio = json!({
        "criadas": criadas, "iguais": v.resumo.iguais, "ignoradas": v.resumo.ignoradas, "erros": v.resumo.erros,
    });
    tx.execute(
        "UPDATE importacao_lote SET estado = 'aplicado', aplicado_em = ?2, aplicado_por = ?3, relatorio = ?4,
                versao = versao + 1
         WHERE id = ?1",
        params![id, relogio::agora(), usuario_id, relatorio.to_string()],
    )?;
    let _lote = EmLote::iniciar(id);
    let _origem = ComOrigem::iniciar("importacao");
    auditoria::registrar(
        tx,
        Registro {
            acao: "mudanca",
            entidade: "importacao_lote",
            entidade_id: id,
            usuario_id: Some(usuario_id),
            antes: Some(json!({ "estado": "analisado" })),
            depois: Some(json!({ "estado": "aplicado", "relatorio": relatorio })),
            origem: "ui",
            ..Default::default()
        },
    )?;
    vista(tx, id)
}

// =============================================================================================
// Arquivo sintético (ADR 0016): só para testes e desenvolvimento
// =============================================================================================

/// Linhas inventadas no modelo, para os `nomes` dados: falta, atestado e anotação de cada um,
/// uma repetida, um tipo desconhecido e uma pessoa desconhecida. Datas a partir de `inicio`.
pub fn linhas_sinteticas(nomes: &[&str], inicio: Date) -> Vec<[String; 9]> {
    let dia = |n: i64| {
        let d = inicio + Duration::days(n);
        format!("{:02}/{:02}/{}", d.day(), u8::from(d.month()), d.year())
    };
    let linha = |p: &str, t: &str, n: i64| {
        let v = String::new;
        [p.to_string(), t.to_string(), dia(n), v(), v(), v(), v(), v(), v()]
    };
    let mut saida = Vec::new();
    for (i, nome) in nomes.iter().enumerate() {
        for (j, tipo) in ["Falta", "Atestado", "Anotação"].iter().enumerate() {
            saida.push(linha(nome, tipo, (i * 3 + j * 7) as i64));
        }
    }
    if let Some(primeiro) = nomes.first() {
        saida.push(linha(primeiro, "Falta", 0));
        saida.push(linha(primeiro, "Tipo Inventado", 2));
    }
    saida.push(linha("Pessoa Desconhecida Exemplo", "Falta", 4));
    saida
}

/// O mesmo conteúdo como XLSX ou CSV (`;`).
pub fn arquivo_sintetico(nomes: &[&str], inicio: Date, csv: bool) -> Result<Vec<u8>, Erro> {
    let linhas = linhas_sinteticas(nomes, inicio);
    if csv {
        let mut t = modelo_csv();
        for l in &linhas {
            t.push_str(&l.join(";"));
            t.push_str("\r\n");
        }
        return Ok(t.into_bytes());
    }
    let mut wb = rust_xlsxwriter::Workbook::new();
    let erro = |e: rust_xlsxwriter::XlsxError| Erro::interno(format!("arquivo sintético: {e}"));
    let ws = wb.add_worksheet().set_name(ABA_MODELO).map_err(erro)?;
    for (c, t) in CABECALHO.iter().enumerate() {
        ws.write_string(0, c as u16, *t).map_err(erro)?;
    }
    for (i, l) in linhas.iter().enumerate() {
        for (c, v) in l.iter().enumerate() {
            if !v.is_empty() {
                ws.write_string(u32::try_from(i + 1).unwrap_or(u32::MAX), c as u16, v).map_err(erro)?;
            }
        }
    }
    wb.save_to_buffer().map_err(erro)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn csv_detecta_separador_bom_e_aspas() {
        for (sep, bom) in [(';', "\u{feff}"), (',', "")] {
            let texto = format!(
                "{bom}pessoa{sep}TIPO{sep}Início{sep}fim{sep}Horas{sep}observacao{sep}Outra\r\n\
                 \"Ana{sep} Exemplo\"{sep}Falta{sep}01/10/2025{sep}{sep}01:30{sep}\"duas\nlinhas\"{sep}x\r\n\
                 #88{sep}Falta{sep}2025-10-02{sep}{sep}45{sep}{sep}\r\n"
            );
            let a = ler_arquivo(texto.as_bytes()).unwrap();
            assert_eq!(a.mime, MIME_CSV);
            assert_eq!(a.linhas.len(), 2, "{:?}", a.linhas);
            assert_eq!(a.linhas[0].pessoa.as_deref().unwrap(), format!("Ana{sep} Exemplo"));
            assert_eq!(a.linhas[0].inicio.as_deref(), Some("2025-10-01"));
            assert_eq!(a.linhas[0].minutos, Some(90));
            assert_eq!(a.linhas[0].observacao.as_deref(), Some("duas\nlinhas"));
            assert_eq!(a.linhas[1].pessoa_chave.as_deref(), Some("mat:88"));
            assert_eq!((a.linhas[1].linha, a.linhas[1].minutos), (4, Some(45)));
            assert_eq!(a.avisos, ["colunas desconhecidas, ignoradas: Outra"]);
        }
    }

    #[test]
    fn separador_na_observacao_sem_aspas() {
        let cab = "Pessoa;Tipo;Início;Fim;Horas;Observação;Modalidade;Pago;Fornecedor";
        let a = ler_arquivo(
            format!(
                "{cab}\n;Extra;01/03/2026;01/03/2026;;Extra Externo – Cuidador; cobertura X;;;Nonis\n\
                 ;Extra;01/03/2026;;;\"Com aspas; cobertura X\";;;Nonis\n\
                 88;Falta;02/03/2026;;;um; dois;;;\n\
                 88;Extra;03/03/2026;;;sem deslocamento;por fora;sim;;;\n"
            )
            .as_bytes(),
        )
        .unwrap();
        let ver: Vec<_> = a
            .linhas
            .iter()
            .map(|l| {
                (l.observacao.as_deref(), l.modalidade.as_deref(), l.fornecedor.as_deref(), l.erro.as_deref())
            })
            .collect();
        assert_eq!(
            ver,
            [
                (Some("Extra Externo – Cuidador; cobertura X"), None, Some("Nonis"), None),
                (Some("Com aspas; cobertura X"), None, Some("Nonis"), None),
                (Some("um; dois"), None, None, None),
                (Some("sem deslocamento"), Some("por fora"), None, None),
            ]
        );
        assert!(a.avisos.iter().any(|v| v.contains("linhas 2, 4")), "{:?}", a.avisos);
    }

    #[test]
    fn chave_da_pessoa() {
        let t = |s: &str| chave_pessoa(&Data::String(s.into()), s);
        assert_eq!(t("88"), "mat:88");
        assert_eq!(t("#0088"), "mat:88");
        assert_eq!(t("Ana  Exêmplo"), "nome:ana exemplo");
        assert!(t(&"1".repeat(11)).starts_with("cpf:"));
        // Excel guarda o CPF como número e come o zero à esquerda.
        assert_eq!(
            chave_pessoa(&Data::Float(123_456_789.0), "123456789"),
            format!("cpf:{:0>11}", 123_456_789)
        );
    }

    #[test]
    fn linhas_ruins_viram_erro_e_arquivos_ruins_sao_recusados() {
        let a = ler_arquivo("Pessoa;Tipo;Início;Fim;Horas\nAna;Falta;31/02/2025\nAna;Falta;01/10/2025;x\nAna;Falta;01/10/2025;;9h\n;Falta;01/10/2025\n".as_bytes())
            .unwrap();
        let erros: Vec<&str> = a.linhas.iter().filter_map(|l| l.erro.as_deref()).collect();
        assert_eq!(
            erros,
            [
                "início ausente ou inválido",
                "fim inválido",
                "horas inválidas (use hh:mm ou minutos)",
                "pessoa vazia"
            ]
        );
        for ruim in
            [&b"%PDF-1.4 x"[..], b"nome;data\nx;y", b"Pessoa;Tipo;Inicio\n", &[0xD0, 0xCF, 0x11, 0xE0]]
        {
            assert!(ler_arquivo(ruim).is_err());
        }
    }
}
