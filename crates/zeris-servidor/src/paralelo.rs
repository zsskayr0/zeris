//! Competência em paralelo (F4, fatia 2; D43): a planilha "Cálculo de Benefícios" do mês,
//! enviada **em produção**, comparada com o ZERIS pessoa a pessoa e componente a componente.
//!
//! - Só se guardam as células já calculadas das duas abas (VA e VT); fórmula não é reavaliada.
//! - As colunas são achadas pelo rótulo do cabeçalho; a escolhida à mão fica lembrada.
//! - Toda diferença precisa de classificação; a competência fica reconciliada quando todas têm,
//!   não sobra nome sem correspondência e nenhum item do ZERIS está sem valor.
//! - Valores em centésimos: reais em centavos, quantidades × 100.
//! - A classificação vale para o par de valores visto: se um lado mudar, volta a ser pedida.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;

use calamine::{Data, Reader, Xlsx, open_workbook_from_rs};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::json;
use zeris_dominio::calendario::Competencia;

use crate::apuracao::{self, EfeitoNaConta, ItemApuracao, PapelLancamento};
use crate::erro::Erro;
use crate::exportacao::{Tabela, neutralizar};
use crate::ficha::auditar;
use crate::importacao_ocorrencias::{MIME_XLSX, PessoaRef};
use crate::livro::reais;
use crate::pessoas::{normalizar_busca, opcional};
use crate::relogio;

const MAX_LINHAS: usize = 2000;
const MAX_COLUNAS: usize = 60;
/// Linhas do topo em que o cabeçalho é procurado.
const LINHAS_DE_CABECALHO: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Beneficio {
    Va,
    Vt,
}

impl Beneficio {
    const TODOS: [Beneficio; 2] = [Beneficio::Va, Beneficio::Vt];

    fn codigo(self) -> &'static str {
        match self {
            Beneficio::Va => "va",
            Beneficio::Vt => "vt",
        }
    }

    fn rotulo(self) -> &'static str {
        match self {
            Beneficio::Va => "VA",
            Beneficio::Vt => "VT",
        }
    }

    /// Palavras que identificam a aba ("Alimentação - Flash App", "Transporte - Gvbus").
    fn da_aba(self, nome: &str) -> bool {
        let n = normalizar_busca(nome);
        match self {
            Beneficio::Va => n.contains("alimentacao") && n.contains("flash"),
            Beneficio::Vt => n.contains("transporte") && n.contains("gvbus"),
        }
    }

    fn campos(self) -> &'static [Campo] {
        use Campo::*;
        match self {
            Beneficio::Va => {
                &[Nome, Regime, Base, Faltas, Atestados, Extras, Marmitas, Depositado, Diferenca, Resultado]
            }
            Beneficio::Vt => {
                &[Nome, Regime, Base, Faltas, Atestados, Extras, Depositado, Diferenca, Resultado]
            }
        }
    }
}

/// Coluna lida da planilha.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Campo {
    Nome,
    Regime,
    Base,
    Faltas,
    Atestados,
    Extras,
    Marmitas,
    Depositado,
    Diferenca,
    Resultado,
}

impl Campo {
    fn codigo(self) -> &'static str {
        match self {
            Campo::Nome => "nome",
            Campo::Regime => "regime",
            Campo::Base => "base",
            Campo::Faltas => "faltas",
            Campo::Atestados => "atestados",
            Campo::Extras => "extras",
            Campo::Marmitas => "marmitas",
            Campo::Depositado => "depositado",
            Campo::Diferenca => "diferenca",
            Campo::Resultado => "resultado",
        }
    }

    fn rotulo(self) -> &'static str {
        match self {
            Campo::Nome => "Nome",
            Campo::Regime => "Regime/escala",
            Campo::Base => "Valor base",
            Campo::Faltas => "Faltas",
            Campo::Atestados => "Atestados",
            Campo::Extras => "Extras",
            Campo::Marmitas => "Marmitas",
            Campo::Depositado => "Depositado",
            Campo::Diferenca => "Diferença",
            Campo::Resultado => "Resultado",
        }
    }

    fn de_codigo(s: &str) -> Option<Campo> {
        use Campo::*;
        [Nome, Regime, Base, Faltas, Atestados, Extras, Marmitas, Depositado, Diferenca, Resultado]
            .into_iter()
            .find(|c| c.codigo() == s)
    }

    /// Cabeçalhos aceitos sem mapeamento (sem acento, minúsculas).
    fn rotulos_conhecidos(self) -> &'static [&'static str] {
        match self {
            Campo::Nome => &["nome", "funcionario", "funcionarios", "colaborador", "nome do funcionario"],
            Campo::Regime => &["regime/escala", "regime", "escala", "tipo de plantao", "plantao", "paridade"],
            Campo::Base => &["valor base"],
            Campo::Faltas => &["faltas"],
            Campo::Atestados => &["atestados", "atestado"],
            Campo::Extras => &["extras", "extra"],
            Campo::Marmitas => &["marmitas", "marmita"],
            Campo::Depositado => &["depositado", "valor depositado"],
            Campo::Diferenca => &["diferenca"],
            Campo::Resultado => &["resultado"],
        }
    }

    fn obrigatorio(self) -> bool {
        !matches!(self, Campo::Regime | Campo::Diferenca)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ClasseDiferenca {
    BugZeris,
    BugPlanilha,
    AjusteManual,
    RegraNova,
}

impl ClasseDiferenca {
    fn codigo(self) -> &'static str {
        match self {
            ClasseDiferenca::BugZeris => "bug_zeris",
            ClasseDiferenca::BugPlanilha => "bug_planilha",
            ClasseDiferenca::AjusteManual => "ajuste_manual",
            ClasseDiferenca::RegraNova => "regra_nova",
        }
    }

    fn rotulo(self) -> &'static str {
        match self {
            ClasseDiferenca::BugZeris => "bug do ZERIS",
            ClasseDiferenca::BugPlanilha => "bug da planilha",
            ClasseDiferenca::AjusteManual => "ajuste manual",
            ClasseDiferenca::RegraNova => "regra nova",
        }
    }

    fn de_codigo(s: &str) -> ClasseDiferenca {
        match s {
            "bug_zeris" => ClasseDiferenca::BugZeris,
            "bug_planilha" => ClasseDiferenca::BugPlanilha,
            "ajuste_manual" => ClasseDiferenca::AjusteManual,
            _ => ClasseDiferenca::RegraNova,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum UnidadeValor {
    /// Centavos.
    Reais,
    /// Quantidade × 100.
    Quantidade,
}

// ---------------------------------------------------------------------------------------------
// Vistas e pedidos
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct ArquivoParalelo {
    pub nome_arquivo: Option<String>,
    pub enviado_em: String,
    pub enviado_por: Option<String>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct ColunaLida {
    pub campo: Campo,
    pub rotulo: String,
    pub obrigatoria: bool,
    /// Índice em `cabecalho`; nulo = não achada.
    pub coluna: Option<i64>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct CelulaCabecalho {
    pub coluna: i64,
    pub texto: String,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct AbaParalelo {
    pub beneficio: Beneficio,
    /// Nome da aba na planilha; nulo se não existe.
    pub aba: Option<String>,
    pub colunas: Vec<ColunaLida>,
    pub cabecalho: Vec<CelulaCabecalho>,
    /// Falta coluna obrigatória: a aba não é comparada até mapear.
    pub falta_mapear: bool,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct SemCorrespondencia {
    pub nome: String,
    pub beneficios: Vec<Beneficio>,
    /// "nenhuma pessoa com este nome", "mais de uma pessoa", "pessoa repetida na aba".
    pub motivo: String,
    pub sugestoes: Vec<PessoaRef>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct ClassificacaoParalelo {
    pub classe: ClasseDiferenca,
    pub texto: String,
    pub por: Option<String>,
    pub em: String,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct SugestaoParalelo {
    pub classe: ClasseDiferenca,
    pub texto: String,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct ComponenteParalelo {
    pub componente: Campo,
    pub rotulo: String,
    pub unidade: UnidadeValor,
    pub planilha: i64,
    /// Nulo: item do ZERIS sem valor (pendência).
    pub zeris: Option<i64>,
    /// ZERIS − planilha.
    pub diferenca: Option<i64>,
    pub classificacao: Option<ClassificacaoParalelo>,
    /// Regra conhecida que explica a diferença; só vale depois de aceita.
    pub sugestao: Option<SugestaoParalelo>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct LinhaParalelo {
    pub pessoa_id: String,
    pub nome: String,
    pub beneficio: Beneficio,
    /// Como está na planilha; nulo se a pessoa só está no ZERIS.
    pub nome_na_planilha: Option<String>,
    pub regime: Option<String>,
    /// O item do ZERIS está sem valor: não dá para comparar.
    pub pendente: bool,
    pub iguais: bool,
    pub componentes: Vec<ComponenteParalelo>,
}

#[derive(Debug, Clone, Default, Serialize, utoipa::ToSchema)]
pub struct ResumoParalelo {
    /// Pessoa × benefício.
    pub linhas: i64,
    pub iguais: i64,
    pub diferencas: i64,
    pub classificadas: i64,
    pub reconciliada: bool,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct ParaleloVista {
    pub competencia: String,
    /// Nulo: nada enviado.
    pub arquivo: Option<ArquivoParalelo>,
    pub abas: Vec<AbaParalelo>,
    pub sem_correspondencia: Vec<SemCorrespondencia>,
    /// Nomes marcados como "não é funcionário".
    pub ignorados: Vec<String>,
    pub linhas: Vec<LinhaParalelo>,
    pub resumo: ResumoParalelo,
    pub avisos: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct MapearColuna {
    pub beneficio: Beneficio,
    pub campo: Campo,
    /// Índice da coluna em `cabecalho`.
    pub coluna: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct CasarNome {
    /// Como está na planilha.
    pub nome: String,
    /// Com `ignorar` falso e sem pessoa: desfaz o casamento.
    #[serde(default)]
    pub pessoa_id: Option<String>,
    /// A linha não é de funcionário.
    #[serde(default)]
    pub ignorar: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct ItemClassificacao {
    pub pessoa_id: String,
    pub beneficio: Beneficio,
    pub componente: Campo,
    /// Nulo tira a classificação.
    #[serde(default)]
    pub classe: Option<ClasseDiferenca>,
    #[serde(default)]
    pub texto: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct Classificar {
    pub itens: Vec<ItemClassificacao>,
}

// ---------------------------------------------------------------------------------------------
// Leitura do XLSX
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Celula {
    Numero(f64),
    Texto(String),
    Vazia,
}

impl Celula {
    fn texto(&self) -> String {
        match self {
            Celula::Numero(n) => n.to_string(),
            Celula::Texto(t) => t.trim().to_string(),
            Celula::Vazia => String::new(),
        }
    }

    /// Em centésimos. Vazia = 0; texto que não é número = `None`.
    fn centesimos(&self) -> Option<i64> {
        let n = match self {
            Celula::Vazia => return Some(0),
            Celula::Numero(n) => *n,
            Celula::Texto(t) => {
                let t = t.replace("R$", "").replace([' ', '\u{a0}'], "");
                if t.is_empty() || t == "-" {
                    return Some(0);
                }
                let t = if t.contains(',') { t.replace('.', "").replace(',', ".") } else { t };
                t.parse::<f64>().ok()?
            }
        };
        let c = (n * 100.0).round();
        (c.is_finite() && c.abs() < 1e13).then_some(c as i64)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AbaLida {
    pub aba: String,
    pub linhas: Vec<Vec<Celula>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PlanilhaLida {
    pub va: Option<AbaLida>,
    pub vt: Option<AbaLida>,
}

impl PlanilhaLida {
    fn aba(&self, b: Beneficio) -> Option<&AbaLida> {
        match b {
            Beneficio::Va => self.va.as_ref(),
            Beneficio::Vt => self.vt.as_ref(),
        }
    }
}

pub fn ler_planilha(bytes: &[u8]) -> Result<PlanilhaLida, Erro> {
    let invalida = |m: &str| Erro::InvalidoCodigo { codigo: "planilha_invalida", mensagem: m.into() };
    let mut livro: Xlsx<_> = open_workbook_from_rs(Cursor::new(bytes.to_vec()))
        .map_err(|_| invalida("o arquivo não é um XLSX"))?;
    let mut lida = PlanilhaLida::default();
    for nome in livro.sheet_names() {
        let Some(b) = Beneficio::TODOS.into_iter().find(|b| b.da_aba(&nome)) else { continue };
        let faixa =
            livro.worksheet_range(&nome).map_err(|_| invalida("não foi possível ler uma das abas"))?;
        let linhas: Vec<Vec<Celula>> = faixa
            .rows()
            .take(MAX_LINHAS)
            .map(|r| {
                r.iter()
                    .take(MAX_COLUNAS)
                    .map(|c| match c {
                        Data::Float(f) => Celula::Numero(*f),
                        Data::Int(i) => Celula::Numero(*i as f64),
                        Data::String(s) if !s.trim().is_empty() => {
                            Celula::Texto(s.chars().take(200).collect())
                        }
                        _ => Celula::Vazia,
                    })
                    .collect()
            })
            .collect();
        let aba = Some(AbaLida { aba: nome.chars().take(100).collect(), linhas });
        match b {
            Beneficio::Va => lida.va = aba,
            Beneficio::Vt => lida.vt = aba,
        }
    }
    if lida.va.is_none() && lida.vt.is_none() {
        return Err(invalida("sem as abas \"Alimentação - Flash App\" e \"Transporte - Gvbus\""));
    }
    Ok(lida)
}

fn rotulo_de_cabecalho(c: &Celula) -> String {
    normalizar_busca(&c.texto()).trim_end_matches([':', '*']).trim().to_string()
}

struct Colunas {
    linha: usize,
    por_campo: BTreeMap<Campo, usize>,
}

fn achar_colunas(b: Beneficio, aba: &AbaLida, lembradas: &BTreeMap<(Beneficio, Campo), String>) -> Colunas {
    let casar = |linha: &[Celula]| -> BTreeMap<Campo, usize> {
        let textos: Vec<String> = linha.iter().map(rotulo_de_cabecalho).collect();
        let mut usadas = BTreeSet::new();
        let mut achadas = BTreeMap::new();
        // Primeiro o que foi mapeado à mão, depois o rótulo exato, depois o que começa igual.
        for passada in 0..3 {
            for &campo in b.campos() {
                if achadas.contains_key(&campo) {
                    continue;
                }
                let i = textos.iter().enumerate().position(|(i, t)| {
                    !usadas.contains(&i)
                        && !t.is_empty()
                        && match passada {
                            0 => lembradas.get(&(b, campo)) == Some(t),
                            1 => campo.rotulos_conhecidos().contains(&t.as_str()),
                            _ => campo.rotulos_conhecidos().iter().any(|r| t.starts_with(&format!("{r} "))),
                        }
                });
                if let Some(i) = i {
                    usadas.insert(i);
                    achadas.insert(campo, i);
                }
            }
        }
        achadas
    };
    // A linha com mais rótulos reconhecidos; no empate (ou sem nenhum), a com mais textos.
    let melhor = aba
        .linhas
        .iter()
        .take(LINHAS_DE_CABECALHO)
        .enumerate()
        .map(|(n, l)| {
            let achadas = casar(l);
            let textos = l.iter().filter(|c| matches!(c, Celula::Texto(_))).count();
            (achadas.len(), textos, std::cmp::Reverse(n), achadas)
        })
        .max_by_key(|(a, t, n, _)| (*a, *t, *n));
    match melhor {
        Some((_, _, std::cmp::Reverse(linha), por_campo)) => Colunas { linha, por_campo },
        None => Colunas { linha: 0, por_campo: BTreeMap::new() },
    }
}

struct LinhaPlanilha {
    nome: String,
    regime: Option<String>,
    valores: BTreeMap<Campo, i64>,
    ilegiveis: Vec<Campo>,
}

fn linhas_da_aba(b: Beneficio, aba: &AbaLida, col: &Colunas) -> Vec<LinhaPlanilha> {
    let celula = |l: &[Celula], c: Campo| -> Celula {
        col.por_campo.get(&c).and_then(|i| l.get(*i)).cloned().unwrap_or(Celula::Vazia)
    };
    aba.linhas
        .iter()
        .skip(col.linha + 1)
        .filter_map(|l| {
            let Celula::Texto(nome) = celula(l, Campo::Nome) else { return None };
            let nome = nome.split_whitespace().collect::<Vec<_>>().join(" ");
            let n = normalizar_busca(&nome);
            if n.is_empty()
                || n.starts_with("total")
                || Campo::Nome.rotulos_conhecidos().contains(&n.as_str())
            {
                return None;
            }
            let mut valores = BTreeMap::new();
            let mut ilegiveis = Vec::new();
            for &c in b.campos().iter().filter(|c| !matches!(c, Campo::Nome | Campo::Regime)) {
                match celula(l, c).centesimos() {
                    Some(v) => {
                        valores.insert(c, v);
                    }
                    None => ilegiveis.push(c),
                }
            }
            let regime = Some(celula(l, Campo::Regime).texto()).filter(|t| !t.is_empty());
            Some(LinhaPlanilha { nome, regime, valores, ilegiveis })
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Lado do ZERIS
// ---------------------------------------------------------------------------------------------

fn parametro_de(i: &ItemApuracao, chave: &str) -> Option<i64> {
    i.memoria.parametros.iter().find(|p| p.chave == chave).map(|p| p.valor).filter(|v| *v > 0)
}

/// Os componentes do item em centésimos; `None` se o item está sem valor.
fn do_zeris(b: Beneficio, i: &ItemApuracao) -> Option<BTreeMap<Campo, i64>> {
    let res = i.memoria.resultado.as_ref();
    let valor = i.valor_final?;
    let dias = |efeito_tipo: &str| -> i64 {
        i.memoria
            .ocorrencias
            .iter()
            .filter(|o| o.efeito_tipo == efeito_tipo && o.efeito != EfeitoNaConta::Ignorada)
            .map(|o| o.dias)
            .sum::<i64>()
            * 100
    };
    let creditado = res.map_or(0, |r| r.creditado_centavos);
    let mut v = BTreeMap::from([
        (Campo::Base, res.map_or(0, |r| r.base_centavos)),
        (Campo::Faltas, dias("falta")),
        (Campo::Atestados, dias("atestado")),
        (Campo::Extras, dias("extra")),
        (Campo::Resultado, valor),
    ]);
    match b {
        Beneficio::Va => {
            let marmitas: i64 = -i
                .memoria
                .lancamentos
                .iter()
                .filter(|l| l.papel == PapelLancamento::Marmita)
                .map(|l| l.valor_centavos)
                .sum::<i64>();
            let quantidade = parametro_de(i, "marmita_valor").map_or(0, |m| (marmitas * 100 + m / 2) / m);
            v.insert(Campo::Marmitas, quantidade);
            v.insert(Campo::Depositado, creditado);
        }
        // No VT o "Depositado" da planilha é em dias.
        Beneficio::Vt => {
            let dias = parametro_de(i, "vt_dia").map_or(0, |d| (creditado * 100 + d / 2) / d);
            v.insert(Campo::Depositado, dias);
        }
    }
    Some(v)
}

fn comparados(b: Beneficio) -> impl Iterator<Item = Campo> {
    b.campos().iter().copied().filter(|c| !matches!(c, Campo::Nome | Campo::Regime | Campo::Diferenca))
}

fn unidade(b: Beneficio, c: Campo) -> UnidadeValor {
    match (b, c) {
        (_, Campo::Base | Campo::Resultado) | (Beneficio::Va, Campo::Depositado) => UnidadeValor::Reais,
        _ => UnidadeValor::Quantidade,
    }
}

/// Dias pares e ímpares do calendário do mês (a base 12x36 da planilha).
fn paridades(c: Competencia) -> (i64, i64) {
    let ultimo = c.fim_exclusivo().previous_day().map_or(30, |d| i64::from(d.day()));
    (ultimo / 2, ultimo - ultimo / 2)
}

/// Regras já decididas que explicam uma diferença (D37, D7, ajuste manual).
fn sugerir(
    b: Beneficio,
    c: Competencia,
    i: &ItemApuracao,
    planilha: &BTreeMap<Campo, i64>,
    zeris: &BTreeMap<Campo, i64>,
    regime: Option<&str>,
) -> BTreeMap<Campo, SugestaoParalelo> {
    let mut s = BTreeMap::new();
    let dif =
        |campo: Campo| zeris.get(&campo).copied().unwrap_or(0) - planilha.get(&campo).copied().unwrap_or(0);
    let regra = |texto: &str| SugestaoParalelo { classe: ClasseDiferenca::RegraNova, texto: texto.into() };
    let dia = parametro_de(i, if b == Beneficio::Va { "va_dia" } else { "vt_dia" });
    let plantao = i.memoria.base.as_ref().is_some_and(|base| base.escala == "plantao_12x36");
    if let (true, Some(dia)) = (plantao && dif(Campo::Base) != 0, dia) {
        let (pares, impares) = paridades(c);
        let esperadas: Vec<i64> = match regime.map(normalizar_busca) {
            Some(r) if r.contains("impar") => vec![impares],
            Some(r) if r.contains("par") => vec![pares],
            _ => vec![pares, impares],
        };
        if esperadas.iter().any(|d| planilha.get(&Campo::Base) == Some(&(d * dia))) {
            s.insert(Campo::Base, regra("D37: 12x36 pelos dias reais da escala"));
        }
    }
    if dif(Campo::Atestados) > 0 {
        s.insert(Campo::Atestados, regra("D7: todo atestado desconta, inclusive o de horas"));
    }
    if dif(Campo::Resultado) == 0 {
        return s;
    }
    if let Some(a) = &i.ajuste
        && zeris.get(&Campo::Resultado).map(|r| r - a.valor_centavos)
            == planilha.get(&Campo::Resultado).copied()
    {
        let texto = a.motivo.chars().take(200).collect();
        s.insert(Campo::Resultado, SugestaoParalelo { classe: ClasseDiferenca::AjusteManual, texto });
        return s;
    }
    // O resultado só é sugerido se as diferenças já explicadas dão exatamente a diferença dele.
    let outras = [Campo::Faltas, Campo::Extras, Campo::Marmitas, Campo::Depositado];
    let so_explicadas = !s.is_empty() && outras.iter().all(|c| dif(*c) == 0);
    let efeito = dif(Campo::Base) - dia.unwrap_or(0) * dif(Campo::Atestados) / 100;
    if so_explicadas && i.ajuste.is_none() && efeito == dif(Campo::Resultado) {
        let de: Vec<&str> = [(Campo::Base, "D37"), (Campo::Atestados, "D7")]
            .into_iter()
            .filter(|(c, _)| s.contains_key(c))
            .map(|(_, d)| d)
            .collect();
        s.insert(Campo::Resultado, regra(&format!("Efeito de {}", de.join(" e "))));
    }
    s
}

// ---------------------------------------------------------------------------------------------
// Vista
// ---------------------------------------------------------------------------------------------

struct Pessoa {
    id: String,
    nome: String,
    nomes: Vec<String>,
}

fn pessoas(conn: &Connection) -> Result<Vec<Pessoa>, Erro> {
    let mut stmt = conn.prepare(
        "SELECT id, nome, apelido, nome_social FROM pessoa WHERE mesclada_em IS NULL ORDER BY nome",
    )?;
    let v = stmt
        .query_map([], |r| {
            let (id, nome, apelido, social): (String, String, Option<String>, Option<String>) =
                (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?);
            let nomes = [Some(nome.as_str()), apelido.as_deref(), social.as_deref()]
                .into_iter()
                .flatten()
                .map(normalizar_busca)
                .collect();
            Ok(Pessoa { id, nome, nomes })
        })?
        .collect::<Result<_, _>>()?;
    Ok(v)
}

fn sugestoes(pessoas: &[Pessoa], nome: &str) -> Vec<PessoaRef> {
    let partes: Vec<&str> = nome.split_whitespace().filter(|t| t.chars().count() >= 3).collect();
    let mut pontos: Vec<(usize, &Pessoa)> = pessoas
        .iter()
        .map(|p| {
            let n = partes
                .iter()
                .filter(|t| p.nomes.iter().any(|x| x.split_whitespace().any(|w| w.starts_with(**t))))
                .count();
            (n, p)
        })
        .filter(|(n, _)| *n > 0)
        .collect();
    pontos.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.nome.cmp(&b.1.nome)));
    pontos.into_iter().take(5).map(|(_, p)| PessoaRef { id: p.id.clone(), nome: p.nome.clone() }).collect()
}

struct Arquivo {
    vista: ArquivoParalelo,
    planilha: PlanilhaLida,
}

fn arquivo(conn: &Connection, c: Competencia) -> Result<Option<Arquivo>, Erro> {
    let linha: Option<(Option<String>, String, Option<String>, String)> = conn
        .query_row(
            "SELECT a.nome_arquivo, a.criado_em, u.nome, a.conteudo FROM paralelo_arquivo a
               LEFT JOIN usuario u ON u.id = a.criado_por
              WHERE a.competencia = ?1 ORDER BY a.criado_em DESC, a.id DESC LIMIT 1",
            [c.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    linha
        .map(|(nome_arquivo, enviado_em, enviado_por, conteudo)| {
            let planilha = serde_json::from_str(&conteudo)
                .map_err(|e| Erro::interno(format!("planilha guardada: {e}")))?;
            Ok(Arquivo { vista: ArquivoParalelo { nome_arquivo, enviado_em, enviado_por }, planilha })
        })
        .transpose()
}

fn lembradas(conn: &Connection) -> Result<BTreeMap<(Beneficio, Campo), String>, Erro> {
    let mut stmt = conn.prepare("SELECT beneficio, campo, rotulo FROM paralelo_coluna")?;
    let linhas: Vec<(String, String, String)> =
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?;
    Ok(linhas
        .into_iter()
        .filter_map(|(b, campo, rotulo)| {
            let b = Beneficio::TODOS.into_iter().find(|x| x.codigo() == b)?;
            Some(((b, Campo::de_codigo(&campo)?), rotulo))
        })
        .collect())
}

type ChaveClasse = (String, Beneficio, Campo);

fn classificacoes(
    conn: &Connection,
    c: Competencia,
) -> Result<BTreeMap<ChaveClasse, (i64, i64, ClassificacaoParalelo)>, Erro> {
    let mut stmt = conn.prepare(
        "SELECT k.pessoa_id, k.beneficio, k.componente, k.planilha, k.zeris, k.classe, k.texto, u.nome, k.criado_em
           FROM paralelo_classificacao k LEFT JOIN usuario u ON u.id = k.criado_por WHERE k.competencia = ?1",
    )?;
    type Bruto = (String, String, String, i64, i64, String, String, Option<String>, String);
    let linhas: Vec<Bruto> = stmt
        .query_map([c.to_string()], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
                r.get(8)?,
            ))
        })?
        .collect::<Result<_, _>>()?;
    Ok(linhas
        .into_iter()
        .filter_map(|(p, b, campo, planilha, zeris, classe, texto, por, em)| {
            let b = Beneficio::TODOS.into_iter().find(|x| x.codigo() == b)?;
            let classe = ClasseDiferenca::de_codigo(&classe);
            Some((
                (p, b, Campo::de_codigo(&campo)?),
                (planilha, zeris, ClassificacaoParalelo { classe, texto, por, em }),
            ))
        })
        .collect())
}

pub fn vista(conn: &Connection, c: Competencia) -> Result<ParaleloVista, Erro> {
    let mut v = ParaleloVista {
        competencia: c.to_string(),
        arquivo: None,
        abas: Vec::new(),
        sem_correspondencia: Vec::new(),
        ignorados: Vec::new(),
        linhas: Vec::new(),
        resumo: ResumoParalelo::default(),
        avisos: Vec::new(),
    };
    let Some(a) = arquivo(conn, c)? else { return Ok(v) };
    v.arquivo = Some(a.vista);

    let apurada = apuracao::apuracao(conn, c)?;
    if apurada.linhas.is_empty() {
        v.avisos.push("calcule a competência no ZERIS antes de comparar".into());
    }
    let todas = pessoas(conn)?;
    let casamentos: BTreeMap<String, Option<String>> = {
        let mut stmt = conn.prepare("SELECT nome_busca, pessoa_id FROM paralelo_casamento")?;
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?
    };
    let classes = classificacoes(conn, c)?;
    let lembradas = lembradas(conn)?;
    let na_apuracao: BTreeSet<&str> = apurada.linhas.iter().map(|l| l.pessoa_id.as_str()).collect();
    let mut sem: BTreeMap<(String, &str), SemCorrespondencia> = BTreeMap::new();
    let mut ignorados = BTreeSet::new();
    let mut incompleta = false;

    for b in Beneficio::TODOS {
        let Some(aba) = a.planilha.aba(b) else {
            v.avisos.push(format!("a planilha não tem a aba do {}", b.rotulo()));
            v.abas.push(AbaParalelo {
                beneficio: b,
                aba: None,
                colunas: Vec::new(),
                cabecalho: Vec::new(),
                falta_mapear: false,
            });
            incompleta = true;
            continue;
        };
        let col = achar_colunas(b, aba, &lembradas);
        let falta = b.campos().iter().any(|c| c.obrigatorio() && !col.por_campo.contains_key(c));
        v.abas.push(AbaParalelo {
            beneficio: b,
            aba: Some(aba.aba.clone()),
            colunas: b
                .campos()
                .iter()
                .map(|&campo| ColunaLida {
                    campo,
                    rotulo: campo.rotulo().into(),
                    obrigatoria: campo.obrigatorio(),
                    coluna: col.por_campo.get(&campo).and_then(|i| i64::try_from(*i).ok()),
                })
                .collect(),
            cabecalho: aba
                .linhas
                .get(col.linha)
                .into_iter()
                .flatten()
                .zip(0i64..)
                .filter(|(x, _)| !x.texto().is_empty())
                .map(|(x, coluna)| CelulaCabecalho { coluna, texto: x.texto() })
                .collect(),
            falta_mapear: falta,
        });
        if falta {
            incompleta = true;
            continue;
        }

        // Linha da planilha → pessoa.
        let mut da_planilha: BTreeMap<String, LinhaPlanilha> = BTreeMap::new();
        for l in linhas_da_aba(b, aba, &col) {
            let busca = normalizar_busca(&l.nome);
            let pessoa = match casamentos.get(&busca) {
                Some(Some(p)) => Ok(p.clone()),
                Some(None) => {
                    ignorados.insert(l.nome.clone());
                    continue;
                }
                None => {
                    let mut iguais: Vec<&Pessoa> =
                        todas.iter().filter(|p| p.nomes.contains(&busca)).collect();
                    if iguais.len() > 1 {
                        iguais.retain(|p| na_apuracao.contains(p.id.as_str()));
                    }
                    match iguais.as_slice() {
                        [p] => Ok(p.id.clone()),
                        [] => Err("nenhuma pessoa com este nome"),
                        _ => Err("mais de uma pessoa com este nome"),
                    }
                }
            };
            let motivo = match pessoa {
                Ok(p) if !da_planilha.contains_key(&p) => {
                    da_planilha.insert(p, l);
                    continue;
                }
                Ok(_) => "pessoa repetida na aba",
                Err(m) => m,
            };
            sem.entry((busca.clone(), motivo))
                .or_insert_with(|| SemCorrespondencia {
                    nome: l.nome.clone(),
                    beneficios: Vec::new(),
                    motivo: motivo.into(),
                    sugestoes: sugestoes(&todas, &busca),
                })
                .beneficios
                .push(b);
        }
        if apurada.linhas.is_empty() {
            continue;
        }

        let itens: BTreeMap<&str, &ItemApuracao> = apurada
            .linhas
            .iter()
            .filter_map(|l| {
                let item = if b == Beneficio::Va { l.va.as_ref() } else { l.vt.as_ref() };
                item.map(|i| (l.pessoa_id.as_str(), i))
            })
            .collect();
        let ids: BTreeSet<String> =
            da_planilha.keys().cloned().chain(itens.keys().map(|k| (*k).to_string())).collect();
        for id in ids {
            let na_folha = da_planilha.get(&id);
            let item = itens.get(id.as_str()).copied();
            let zeris = match item {
                Some(i) => do_zeris(b, i),
                None => Some(comparados(b).map(|c| (c, 0)).collect()),
            };
            let planilha: BTreeMap<Campo, i64> = comparados(b)
                .map(|c| (c, na_folha.and_then(|l| l.valores.get(&c).copied()).unwrap_or(0)))
                .collect();
            // Só no ZERIS e sem nada a comparar.
            if na_folha.is_none() && zeris.as_ref().is_some_and(|z| z.values().all(|x| *x == 0)) {
                continue;
            }
            let nome = todas.iter().find(|p| p.id == id).map_or_else(String::new, |p| p.nome.clone());
            if let Some(l) = na_folha.filter(|l| !l.ilegiveis.is_empty()) {
                let quais: Vec<&str> = l.ilegiveis.iter().map(|c| c.rotulo()).collect();
                v.avisos.push(format!("{nome} ({}): célula sem número em {}", b.rotulo(), quais.join(", ")));
                incompleta = true;
            }
            let regime = na_folha.and_then(|l| l.regime.clone());
            let sugeridas = match (item, &zeris) {
                (Some(i), Some(z)) => sugerir(b, c, i, &planilha, z, regime.as_deref()),
                _ => BTreeMap::new(),
            };
            let componentes: Vec<ComponenteParalelo> = comparados(b)
                .map(|campo| {
                    let p = planilha[&campo];
                    let z = zeris.as_ref().and_then(|z| z.get(&campo).copied());
                    let diferenca = z.map(|z| z - p);
                    let difere = diferenca.is_some_and(|d| d != 0);
                    ComponenteParalelo {
                        componente: campo,
                        rotulo: campo.rotulo().into(),
                        unidade: unidade(b, campo),
                        planilha: p,
                        zeris: z,
                        diferenca,
                        classificacao: classes
                            .get(&(id.clone(), b, campo))
                            .filter(|(vp, vz, _)| difere && *vp == p && Some(*vz) == z)
                            .map(|(_, _, k)| k.clone()),
                        sugestao: sugeridas.get(&campo).filter(|_| difere).cloned(),
                    }
                })
                .collect();
            let pendente = zeris.is_none();
            v.linhas.push(LinhaParalelo {
                pessoa_id: id,
                nome,
                beneficio: b,
                nome_na_planilha: na_folha.map(|l| l.nome.clone()),
                regime,
                pendente,
                iguais: !pendente && componentes.iter().all(|c| c.diferenca == Some(0)),
                componentes,
            });
        }
    }

    v.linhas.sort_by_cached_key(|l| (normalizar_busca(&l.nome), l.pessoa_id.clone(), l.beneficio));
    v.sem_correspondencia = sem.into_values().collect();
    v.ignorados = ignorados.into_iter().collect();
    let (mut total, mut classificadas) = (0, 0);
    for c in v.linhas.iter().flat_map(|l| &l.componentes) {
        if c.diferenca.is_some_and(|d| d != 0) {
            total += 1;
            classificadas += i64::from(c.classificacao.is_some());
        }
    }
    v.resumo = ResumoParalelo {
        linhas: v.linhas.len() as i64,
        iguais: v.linhas.iter().filter(|l| l.iguais).count() as i64,
        diferencas: total,
        classificadas,
        reconciliada: !v.linhas.is_empty()
            && !incompleta
            && v.sem_correspondencia.is_empty()
            && v.linhas.iter().all(|l| !l.pendente)
            && total == classificadas,
    };
    Ok(v)
}

// ---------------------------------------------------------------------------------------------
// Ações (só a Direção)
// ---------------------------------------------------------------------------------------------

pub fn enviar(
    tx: &Transaction<'_>,
    usuario_id: &str,
    c: Competencia,
    sha256: &str,
    tamanho: i64,
    nome_arquivo: Option<&str>,
    lida: &PlanilhaLida,
) -> Result<ParaleloVista, Erro> {
    tx.execute(
        "INSERT OR IGNORE INTO blob (sha256, tamanho, mime, criado_em) VALUES (?1, ?2, ?3, ?4)",
        params![sha256, tamanho, MIME_XLSX, relogio::agora()],
    )?;
    let id = relogio::novo_id();
    let nome: Option<String> = nome_arquivo.map(|n| n.chars().take(200).collect());
    let conteudo = serde_json::to_string(lida).map_err(|e| Erro::interno(e.to_string()))?;
    tx.execute(
        "INSERT INTO paralelo_arquivo (id, competencia, arquivo_sha256, nome_arquivo, conteudo, criado_em, criado_por)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![id, c.to_string(), sha256, nome, conteudo, relogio::agora(), usuario_id],
    )?;
    auditar(
        tx,
        "criacao",
        "paralelo_arquivo",
        &id,
        usuario_id,
        None,
        Some(json!({ "competencia": c.to_string(), "arquivo_sha256": sha256, "classe": "remuneracao" })),
    )?;
    vista(tx, c)
}

pub fn mapear(
    tx: &Transaction<'_>,
    usuario_id: &str,
    c: Competencia,
    p: &MapearColuna,
) -> Result<ParaleloVista, Erro> {
    let a = arquivo(tx, c)?.ok_or(Erro::NaoEncontrado)?;
    let aba = a.planilha.aba(p.beneficio).ok_or(Erro::NaoEncontrado)?;
    if !p.beneficio.campos().contains(&p.campo) {
        return Err(Erro::Invalido("esta aba não tem este campo".into()));
    }
    let col = achar_colunas(p.beneficio, aba, &lembradas(tx)?);
    let rotulo = usize::try_from(p.coluna)
        .ok()
        .and_then(|i| aba.linhas.get(col.linha)?.get(i))
        .map(rotulo_de_cabecalho)
        .filter(|r| !r.is_empty())
        .ok_or_else(|| Erro::Invalido("escolha uma coluna com cabeçalho".into()))?;
    // Um cabeçalho vale para um campo só.
    tx.execute(
        "DELETE FROM paralelo_coluna WHERE beneficio = ?1 AND rotulo = ?2",
        params![p.beneficio.codigo(), rotulo],
    )?;
    tx.execute(
        "INSERT OR REPLACE INTO paralelo_coluna (beneficio, campo, rotulo) VALUES (?1, ?2, ?3)",
        params![p.beneficio.codigo(), p.campo.codigo(), rotulo],
    )?;
    auditar(
        tx,
        "mudanca",
        "paralelo_coluna",
        &format!("{}:{}", p.beneficio.codigo(), p.campo.codigo()),
        usuario_id,
        None,
        Some(json!({ "rotulo": rotulo })),
    )?;
    vista(tx, c)
}

pub fn casar(
    tx: &Transaction<'_>,
    usuario_id: &str,
    c: Competencia,
    p: &CasarNome,
) -> Result<ParaleloVista, Erro> {
    let busca = normalizar_busca(&p.nome);
    if busca.is_empty() {
        return Err(Erro::Invalido("informe o nome da planilha".into()));
    }
    let pessoa = p.pessoa_id.as_deref().filter(|_| !p.ignorar);
    if let Some(id) = pessoa {
        tx.query_row("SELECT 1 FROM pessoa WHERE id = ?1 AND mesclada_em IS NULL", [id], |_| Ok(()))
            .optional()?
            .ok_or_else(|| Erro::Invalido("pessoa inexistente".into()))?;
    }
    if pessoa.is_none() && !p.ignorar {
        tx.execute("DELETE FROM paralelo_casamento WHERE nome_busca = ?1", [&busca])?;
    } else {
        tx.execute(
            "INSERT OR REPLACE INTO paralelo_casamento (nome_busca, pessoa_id) VALUES (?1, ?2)",
            params![busca, pessoa],
        )?;
    }
    auditar(
        tx,
        "mudanca",
        "paralelo_casamento",
        &c.to_string(),
        usuario_id,
        None,
        Some(json!({ "nome": p.nome, "pessoa_id": pessoa, "ignorar": p.ignorar })),
    )?;
    vista(tx, c)
}

pub fn classificar(
    tx: &Transaction<'_>,
    usuario_id: &str,
    c: Competencia,
    p: &Classificar,
) -> Result<ParaleloVista, Erro> {
    let atual = vista(tx, c)?;
    let agora = relogio::agora();
    for i in &p.itens {
        let Some(classe) = i.classe else {
            tx.execute(
                "DELETE FROM paralelo_classificacao
                  WHERE competencia = ?1 AND pessoa_id = ?2 AND beneficio = ?3 AND componente = ?4",
                params![c.to_string(), i.pessoa_id, i.beneficio.codigo(), i.componente.codigo()],
            )?;
            continue;
        };
        let comp = atual
            .linhas
            .iter()
            .find(|l| l.pessoa_id == i.pessoa_id && l.beneficio == i.beneficio)
            .and_then(|l| l.componentes.iter().find(|x| x.componente == i.componente))
            .filter(|x| x.diferenca.is_some_and(|d| d != 0))
            .ok_or_else(|| Erro::ConflitoCodigo {
                codigo: "sem_diferenca",
                mensagem: "uma das diferenças não existe mais: atualize a tela".into(),
            })?;
        let texto = opcional(i.texto.as_deref(), 200, "texto")?.ok_or_else(|| Erro::InvalidoCodigo {
            codigo: "texto_obrigatorio",
            mensagem: "diga em poucas palavras o porquê".into(),
        })?;
        tx.execute(
            "INSERT OR REPLACE INTO paralelo_classificacao (competencia, pessoa_id, beneficio, componente,
                    planilha, zeris, classe, texto, criado_em, criado_por)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                c.to_string(),
                i.pessoa_id,
                i.beneficio.codigo(),
                i.componente.codigo(),
                comp.planilha,
                comp.zeris,
                classe.codigo(),
                texto,
                agora,
                usuario_id
            ],
        )?;
    }
    auditar(
        tx,
        "mudanca",
        "paralelo_classificacao",
        &c.to_string(),
        usuario_id,
        None,
        Some(json!({ "itens": p.itens, "classe": "remuneracao" })),
    )?;
    vista(tx, c)
}

/// As diferenças (e os nomes sem correspondência) em tabela, para CSV.
pub fn tabela(v: &ParaleloVista) -> Tabela {
    let titulos =
        ["Nome", "Benefício", "Componente", "Planilha", "ZERIS", "Diferença", "Classificação", "Texto"]
            .map(String::from)
            .to_vec();
    let mut linhas = Vec::new();
    for l in &v.linhas {
        for c in l.componentes.iter().filter(|c| c.diferenca != Some(0)) {
            let k = c.classificacao.as_ref();
            linhas.push(vec![
                neutralizar(&l.nome),
                l.beneficio.rotulo().into(),
                c.rotulo.clone(),
                reais(c.planilha),
                c.zeris.map(reais).unwrap_or_default(),
                c.diferenca.map(reais).unwrap_or_default(),
                k.map(|k| k.classe.rotulo().into()).unwrap_or_default(),
                k.map(|k| neutralizar(&k.texto)).unwrap_or_default(),
            ]);
        }
    }
    for s in &v.sem_correspondencia {
        let mut linha =
            vec![neutralizar(&s.nome), String::new(), format!("sem correspondência: {}", s.motivo)];
        linha.resize(titulos.len(), String::new());
        linhas.push(linha);
    }
    Tabela { titulos, linhas }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn celula_em_centesimos() {
        assert_eq!(Celula::Numero(10.2).centesimos(), Some(1020));
        assert_eq!(Celula::Texto("R$ 1.234,56".into()).centesimos(), Some(123_456));
        assert_eq!(Celula::Vazia.centesimos(), Some(0));
        assert_eq!(Celula::Texto("#REF!".into()).centesimos(), None);
    }
}
