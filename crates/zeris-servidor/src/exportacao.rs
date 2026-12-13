//! Exportação da lista de Pessoas em CSV ou XLSX (F1, fatia 4b).
//!
//! - Respeita os mesmos filtros da lista (`visao`, `em`, `busca`, `vinculo`, `equipe`, `situacao`).
//! - Neutraliza fórmulas: célula que começa com `=`, `+`, `-`, `@`, tab ou CR ganha `'` na frente.
//! - Colunas de classe não-`geral` só entram se pedidas **e** marcadas (`sensiveis=true`); o
//!   acesso fica em `acesso_sensivel` (quem, quando, quantas linhas, quais colunas).
//! - XLSX com `rust_xlsxwriter` (MIT OR Apache-2.0); toda célula de texto é escrita como texto.

use rusqlite::{Connection, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::json;
use zeris_dominio::{ClasseSensibilidade, Papel, Situacao};

use crate::erro::Erro;
use crate::pessoas::{self, CampoPessoa, FiltroLista, PessoaLinha, Visibilidade};
use crate::relogio;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Formato {
    #[default]
    Csv,
    Xlsx,
}

/// Colunas da própria lista (classe `geral`). Além delas, qualquer campo da pessoa pelo nome
/// (`telefone`, `email`, `cpf`…), com a classe do campo.
pub const COLUNAS_LISTA: [&str; 9] =
    ["matricula", "nome", "apelido", "situacao", "vinculo", "inicio", "cargo", "departamento", "equipe"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Coluna {
    Lista(&'static str),
    Campo(CampoPessoa),
}

impl Coluna {
    fn de(nome: &str) -> Result<Self, Erro> {
        if let Some(c) = COLUNAS_LISTA.iter().find(|c| **c == nome) {
            return Ok(Coluna::Lista(c));
        }
        CampoPessoa::de_str(nome)
            .map(Coluna::Campo)
            .ok_or_else(|| Erro::Invalido(format!("coluna desconhecida: {nome}")))
    }

    fn nome(self) -> &'static str {
        match self {
            Coluna::Lista(c) => c,
            Coluna::Campo(c) => c.como_str(),
        }
    }

    fn classe(self) -> ClasseSensibilidade {
        match self {
            Coluna::Lista(_) => ClasseSensibilidade::Geral,
            Coluna::Campo(c) => c.classe(),
        }
    }

    fn titulo(self) -> String {
        match self {
            Coluna::Lista("matricula") => "Matrícula".into(),
            Coluna::Lista("situacao") => "Situação".into(),
            Coluna::Lista("vinculo") => "Vínculo".into(),
            Coluna::Lista("inicio") => "Início".into(),
            outra => {
                let n = outra.nome().replace('_', " ");
                let mut c = n.chars();
                c.next().map(|p| p.to_uppercase().chain(c).collect()).unwrap_or_default()
            }
        }
    }
}

/// Pedido lido da query string.
#[derive(Debug, Clone)]
pub struct PedidoExportacao {
    pub filtro: FiltroLista,
    pub formato: Formato,
    colunas: Vec<Coluna>,
    pub sensiveis: bool,
}

impl PedidoExportacao {
    pub fn da_query(query: Option<&str>) -> Result<Self, Erro> {
        let filtro = FiltroLista::da_query(query)?;
        let mut formato = Formato::Csv;
        let mut colunas = Vec::new();
        let mut sensiveis = false;
        for par in query.unwrap_or("").split('&').filter(|p| !p.is_empty()) {
            let (k, v) = par.split_once('=').unwrap_or((par, ""));
            let v = pessoas::decodificar(v);
            match pessoas::decodificar(k).as_str() {
                "formato" => {
                    formato = match v.as_str() {
                        "csv" => Formato::Csv,
                        "xlsx" => Formato::Xlsx,
                        _ => return Err(Erro::Invalido("formato: csv ou xlsx".into())),
                    }
                }
                "coluna" => {
                    let c = Coluna::de(&v)?;
                    if !colunas.contains(&c) {
                        colunas.push(c);
                    }
                }
                "sensiveis" => sensiveis = v == "true",
                _ => {}
            }
        }
        if colunas.is_empty() {
            colunas = COLUNAS_LISTA.iter().map(|c| Coluna::Lista(c)).collect();
            colunas.push(Coluna::Campo(CampoPessoa::Telefone));
        }
        Ok(PedidoExportacao { filtro, formato, colunas, sensiveis })
    }

    /// Classes não-`geral` pedidas.
    fn classes_sensiveis(&self) -> Vec<ClasseSensibilidade> {
        let mut cs: Vec<ClasseSensibilidade> = Vec::new();
        for c in &self.colunas {
            let k = c.classe();
            if k != ClasseSensibilidade::Geral && !cs.contains(&k) {
                cs.push(k);
            }
        }
        cs
    }

    /// Recusa coluna sensível não marcada (422) ou que o papel não vê (403).
    pub fn conferir(&self, papel: Papel) -> Result<(), Erro> {
        let classes = self.classes_sensiveis();
        if !classes.is_empty() && !self.sensiveis {
            return Err(Erro::InvalidoCodigo {
                codigo: "coluna_sensivel_nao_marcada",
                mensagem:
                    "há coluna com dado pessoal ou sensível: marque a inclusão (o acesso fica registrado)"
                        .into(),
            });
        }
        let vis = Visibilidade::de(papel);
        if classes.iter().any(|c| !vis.ve(*c)) {
            return Err(Erro::Proibido);
        }
        Ok(())
    }
}

/// Planilha pronta: títulos e linhas de texto (já neutralizadas).
pub struct Tabela {
    pub titulos: Vec<String>,
    pub linhas: Vec<Vec<String>>,
}

/// Neutraliza fórmula: o texto que o Excel/LibreOffice leria como fórmula vira texto.
pub fn neutralizar(s: &str) -> String {
    match s.chars().next() {
        Some('=' | '+' | '-' | '@' | '\t' | '\r') => format!("'{s}"),
        _ => s.to_string(),
    }
}

fn situacao(s: Option<Situacao>) -> &'static str {
    match s {
        Some(Situacao::Ativo) => "Ativo",
        Some(Situacao::Afastado) => "Afastado",
        Some(Situacao::Desligado) => "Desligado",
        Some(Situacao::Desconhecida) => "Desconhecida",
        None => "",
    }
}

fn valor_lista(c: &str, l: &PessoaLinha) -> String {
    match c {
        "matricula" => l.matricula.map(|m| m.to_string()).unwrap_or_default(),
        "nome" => l.nome.clone(),
        "apelido" => l.apelido.clone().unwrap_or_default(),
        "situacao" => situacao(l.situacao).into(),
        "vinculo" => l.vinculo.as_ref().map(|v| v.tipo.como_str().to_string()).unwrap_or_default(),
        "inicio" => l.vinculo.as_ref().and_then(|v| v.inicio.clone()).unwrap_or_default(),
        "cargo" => l.cargo.as_ref().map(|c| c.nome.clone()).unwrap_or_default(),
        "departamento" => l.departamento.as_ref().map(|d| d.nome.clone()).unwrap_or_default(),
        "equipe" => l.equipe.as_ref().map(|e| e.codigo.clone()).unwrap_or_default(),
        _ => String::new(),
    }
}

pub fn montar(conn: &Connection, papel: Papel, p: &PedidoExportacao) -> Result<Tabela, Erro> {
    p.conferir(papel)?;
    let linhas_lista = pessoas::listar(conn, papel, &p.filtro)?;
    let campos: Vec<CampoPessoa> = p
        .colunas
        .iter()
        .filter_map(|c| match c {
            Coluna::Campo(c) => Some(*c),
            Coluna::Lista(_) => None,
        })
        .collect();
    let mut linhas = Vec::with_capacity(linhas_lista.len());
    for l in &linhas_lista {
        let valores =
            if campos.is_empty() { Vec::new() } else { pessoas::valores_exportacao(conn, &l.id, &campos)? };
        let linha = p
            .colunas
            .iter()
            .map(|c| {
                let bruto = match c {
                    Coluna::Lista(n) => valor_lista(n, l),
                    Coluna::Campo(k) => {
                        let i = campos.iter().position(|x| x == k).expect("campo pedido");
                        valores[i].clone().unwrap_or_default()
                    }
                };
                neutralizar(&bruto)
            })
            .collect();
        linhas.push(linha);
    }
    Ok(Tabela { titulos: p.colunas.iter().map(|c| c.titulo()).collect(), linhas })
}

/// Registra a exportação com colunas sensíveis em `acesso_sensivel` (uma linha por classe).
pub fn registrar(
    tx: &Transaction<'_>,
    usuario_id: &str,
    p: &PedidoExportacao,
    linhas: usize,
) -> Result<(), Erro> {
    let colunas: Vec<&str> = p.colunas.iter().map(|c| c.nome()).collect();
    for classe in p.classes_sensiveis() {
        let alvo = json!({
            "formato": p.formato,
            "linhas": linhas,
            "colunas": colunas,
            "colunas_da_classe": p.colunas.iter().filter(|c| c.classe() == classe).map(|c| c.nome()).collect::<Vec<_>>(),
        });
        tx.execute(
            "INSERT INTO acesso_sensivel (ocorrido_em, usuario_id, classe, tipo, alvo) VALUES (?1, ?2, ?3, 'exportacao', ?4)",
            params![relogio::agora(), usuario_id, classe.como_str(), alvo.to_string()],
        )?;
    }
    Ok(())
}

/// CSV com `;` (padrão do Excel em pt-BR), BOM UTF-8 e CRLF.
pub fn csv(t: &Tabela) -> Vec<u8> {
    fn campo(s: &str) -> String {
        if s.contains([';', '"', '\n', '\r']) {
            format!("\"{}\"", s.replace('"', "\"\""))
        } else {
            s.to_string()
        }
    }
    let mut saida = String::from("\u{feff}");
    for linha in std::iter::once(&t.titulos).chain(t.linhas.iter()) {
        saida.push_str(&linha.iter().map(|s| campo(s)).collect::<Vec<_>>().join(";"));
        saida.push_str("\r\n");
    }
    saida.into_bytes()
}

pub fn xlsx(t: &Tabela) -> Result<Vec<u8>, Erro> {
    xlsx_com_aba(t, "Pessoas")
}

pub fn xlsx_com_aba(t: &Tabela, aba: &str) -> Result<Vec<u8>, Erro> {
    use rust_xlsxwriter::{Format, Workbook};
    let erro = |e: rust_xlsxwriter::XlsxError| Erro::interno(format!("gerar xlsx: {e}"));
    let mut wb = Workbook::new();
    let negrito = Format::new().set_bold();
    let ws = wb.add_worksheet();
    ws.set_name(aba).map_err(erro)?;
    for (c, titulo) in t.titulos.iter().enumerate() {
        ws.write_string_with_format(0, c as u16, titulo, &negrito).map_err(erro)?;
    }
    for (r, linha) in t.linhas.iter().enumerate() {
        for (c, v) in linha.iter().enumerate() {
            if !v.is_empty() {
                ws.write_string((r + 1) as u32, c as u16, v).map_err(erro)?;
            }
        }
    }
    ws.set_freeze_panes(1, 0).map_err(erro)?;
    wb.save_to_buffer().map_err(erro)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn neutraliza_formulas() {
        for s in ["=1+1", "+1", "-1", "@SOMA(A1)", "\tx", "\rx"] {
            assert!(neutralizar(s).starts_with('\''), "{s:?}");
        }
        assert_eq!(neutralizar("Ana"), "Ana");
    }

    #[test]
    fn csv_com_aspas_e_bom() {
        let t = Tabela { titulos: vec!["Nome".into()], linhas: vec![vec!["a;b \"c\"".into()]] };
        let s = String::from_utf8(csv(&t)).unwrap();
        assert_eq!(s, "\u{feff}Nome\r\n\"a;b \"\"c\"\"\"\r\n");
    }
}
