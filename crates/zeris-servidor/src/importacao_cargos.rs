//! `zeris cargos importar <arquivo.csv>`: cria cargos e reajusta salários em massa, sem a
//! interface. Tudo numa transação só (uma linha com erro e nada é gravado), auditado com
//! `origem = cli` e em nome de um usuário Direção. Rodar o mesmo arquivo de novo não muda nada.
//! Não apaga nem desativa cargo.
//!
//! Formato: CSV com cabeçalho, separado por `;` (padrão do Excel em português) ou `,`.
//! Colunas: `nome` (obrigatória), `cbo`, `salario` (em reais: `2.000,00`, `2000,00` ou `2000`) e
//! `a_partir_de` (`AAAA-MM-DD` ou `dd/mm/aaaa`, obrigatória com o salário).

use std::collections::HashSet;

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior};
use zeris_dominio::{Papel, formatar_data, ler_data};

use crate::auditoria::{ComOrigem, EmLote};
use crate::cadastros::{self, NovoCargo};
use crate::erro::Erro;
use crate::pessoas::{ComoAlterar, TipoAlteracao};
use crate::{contas, migracoes, relogio};

/// O que a importação fez (ou faria, na simulação) com uma linha.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Acao {
    Criar,
    /// Salário novo a partir da data (o anterior fica no histórico).
    Reajustar {
        de: Option<i64>,
        para: i64,
    },
    SemMudanca,
    Erro(String),
}

#[derive(Debug, Clone)]
pub struct Linha {
    /// Linha do arquivo (o cabeçalho é a 1).
    pub numero: usize,
    pub nome: String,
    pub acao: Acao,
}

#[derive(Debug, Clone)]
pub struct Relatorio {
    pub linhas: Vec<Linha>,
    /// Gravado de fato (não simulado e sem erro).
    pub aplicado: bool,
    pub lote_id: String,
}

impl Relatorio {
    pub fn erros(&self) -> usize {
        self.linhas.iter().filter(|l| matches!(l.acao, Acao::Erro(_))).count()
    }
}

/// Recusa banco em versão diferente da deste binário (não migra: isso é do `migrate`/`serve`).
pub fn conferir_versao(conn: &Connection) -> Result<(), Erro> {
    let (banco, binario) = (migracoes::versao_atual(conn)?, migracoes::versao_suportada());
    if banco != binario {
        return Err(Erro::ConflitoCodigo {
            codigo: "versao_do_banco",
            mensagem: format!(
                "o banco está na versão {banco} e este binário espera a {binario}; \
                 rode o comando com o mesmo binário do servidor (ou `zeris migrate` antes)"
            ),
        });
    }
    Ok(())
}

/// Importa (ou simula) o texto CSV em nome de `login`, que precisa ser Direção ativa.
pub fn importar(conn: &mut Connection, texto: &str, login: &str, simular: bool) -> Result<Relatorio, Erro> {
    conferir_versao(conn)?;
    let registros = ler_csv(texto)?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let autor = autor_direcao(&tx, login)?;
    let lote_id = relogio::novo_id();
    let linhas = {
        let _origem = ComOrigem::iniciar("cli");
        let _lote = EmLote::iniciar(&lote_id);
        aplicar(&tx, &autor, &registros)?
    };
    let erros = linhas.iter().any(|l| matches!(l.acao, Acao::Erro(_)));
    let aplicado = !simular && !erros;
    if aplicado {
        tx.commit()?;
    }
    // Simulação ou erro: a transação cai sem commit (rollback).
    Ok(Relatorio { linhas, aplicado, lote_id })
}

pub(crate) fn autor_direcao(conn: &Connection, login: &str) -> Result<String, Erro> {
    let id = contas::usuario_por_login(conn, login)?;
    let (papel, ativo): (String, bool) =
        conn.query_row("SELECT papel, ativo FROM usuario WHERE id = ?1", [&id], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    if papel != Papel::Direcao.como_str() || !ativo {
        return Err(Erro::Invalido(format!("{login} precisa ser um usuário Direção ativo")));
    }
    Ok(id)
}

struct Registro {
    numero: usize,
    nome: String,
    cbo: Option<String>,
    salario: Option<String>,
    a_partir_de: Option<String>,
}

fn aplicar(tx: &Transaction<'_>, autor: &str, registros: &[Registro]) -> Result<Vec<Linha>, Erro> {
    let mut vistos = HashSet::new();
    let mut linhas = Vec::new();
    for r in registros {
        let chave = r.nome.trim().to_lowercase();
        let acao = if !vistos.insert(chave) {
            Acao::Erro("cargo repetido no arquivo".into())
        } else {
            // Cada linha num savepoint: o erro de uma não deixa meia escrita para as outras.
            tx.execute_batch("SAVEPOINT linha")?;
            match linha(tx, autor, r) {
                Ok(a) => {
                    tx.execute_batch("RELEASE linha")?;
                    a
                }
                Err(e) => {
                    tx.execute_batch("ROLLBACK TO linha; RELEASE linha")?;
                    Acao::Erro(e.mensagem_usuario())
                }
            }
        };
        linhas.push(Linha { numero: r.numero, nome: r.nome.trim().to_string(), acao });
    }
    Ok(linhas)
}

fn linha(tx: &Transaction<'_>, autor: &str, r: &Registro) -> Result<Acao, Erro> {
    let salario = r.salario.as_deref().map(reais_em_centavos).transpose()?;
    let a_partir_de = r.a_partir_de.as_deref().map(data).transpose()?;
    if salario.is_some() && a_partir_de.is_none() {
        return Err(Erro::Invalido("informe a_partir_de junto com o salário".into()));
    }
    let existente: Option<(String, Option<String>)> = tx
        .query_row("SELECT id, cbo FROM cargo WHERE nome = ?1 COLLATE NOCASE", [r.nome.trim()], |x| {
            Ok((x.get(0)?, x.get(1)?))
        })
        .optional()?;
    let Some((id, cbo_atual)) = existente else {
        let novo = NovoCargo {
            nome: r.nome.clone(),
            cbo: r.cbo.clone(),
            salario_centavos: salario,
            a_partir_de: a_partir_de.clone(),
            padroes: Default::default(),
        };
        cadastros::criar_cargo(tx, autor, &novo)?;
        return Ok(Acao::Criar);
    };
    let cbo_arquivo = r.cbo.as_deref().map(|c| c.chars().filter(char::is_ascii_digit).collect::<String>());
    if let Some(c) = cbo_arquivo.filter(|c| !c.is_empty())
        && cbo_atual.as_deref() != Some(c.as_str())
    {
        return Err(Erro::Invalido(format!(
            "o cargo já existe com CBO {}; a importação não muda CBO (use a interface)",
            cbo_atual.as_deref().unwrap_or("vazio")
        )));
    }
    let (Some(valor), Some(dia)) = (salario, a_partir_de) else {
        return Ok(Acao::SemMudanca);
    };
    let vigente: Option<i64> = tx
        .query_row(
            "SELECT valor_centavos FROM cargo_salario
             WHERE cargo_id = ?1 AND inicio <= ?2 AND (fim IS NULL OR fim > ?2)",
            [&id, &dia],
            |x| x.get(0),
        )
        .optional()?;
    if vigente == Some(valor) {
        return Ok(Acao::SemMudanca);
    }
    let como =
        ComoAlterar { a_partir_de: &dia, tipo: TipoAlteracao::Mudanca, motivo: None, versao_vista: None };
    cadastros::alterar_salario_cargo(tx, autor, &id, Some(valor), como)?;
    Ok(Acao::Reajustar { de: vigente, para: valor })
}

fn data(s: &str) -> Result<String, Erro> {
    let s = s.trim();
    let iso = match s.split('/').collect::<Vec<_>>().as_slice() {
        [d, m, a] if a.len() == 4 => format!("{a}-{m:0>2}-{d:0>2}"),
        _ => s.to_string(),
    };
    ler_data(&iso)
        .map(formatar_data)
        .map_err(|_| Erro::Invalido(format!("a_partir_de inválida: {s:?} (use AAAA-MM-DD ou dd/mm/aaaa)")))
}

/// `R$ 2.000,50`, `2000,50`, `2000` → centavos. Ponto só como separador de milhar.
pub fn reais_em_centavos(s: &str) -> Result<i64, Erro> {
    let invalido = || Erro::Invalido(format!("salário inválido: {s:?} (use 2.000,00)"));
    let limpo: String = s.trim().trim_start_matches("R$").chars().filter(|c| !c.is_whitespace()).collect();
    let (inteiro, centavos) = match limpo.split_once(',') {
        Some((i, c)) if c.len() <= 2 && !c.is_empty() && c.chars().all(|x| x.is_ascii_digit()) => {
            (i.to_string(), format!("{c:0<2}"))
        }
        Some(_) => return Err(invalido()),
        None => (limpo.clone(), "00".to_string()),
    };
    // Milhar: grupos de 3 depois do primeiro.
    let grupos: Vec<&str> = inteiro.split('.').collect();
    let milhar_ok = grupos.len() == 1 || grupos[1..].iter().all(|g| g.len() == 3);
    let digitos: String = grupos.concat();
    if digitos.is_empty() || !milhar_ok || !digitos.chars().all(|c| c.is_ascii_digit()) || digitos.len() > 12
    {
        return Err(invalido());
    }
    Ok(digitos.parse::<i64>().map_err(|_| invalido())? * 100
        + centavos.parse::<i64>().map_err(|_| invalido())?)
}

/// CSV simples, com aspas duplas opcionais. Separador `;` ou `,`, deduzido do cabeçalho.
fn ler_csv(texto: &str) -> Result<Vec<Registro>, Erro> {
    let texto = texto.trim_start_matches('\u{feff}');
    let mut linhas = texto.lines().enumerate().filter(|(_, l)| !l.trim().is_empty());
    let (_, cabecalho) = linhas.next().ok_or_else(|| Erro::Invalido("arquivo vazio".into()))?;
    let sep = if cabecalho.contains(';') { ';' } else { ',' };
    let colunas: Vec<String> = campos(cabecalho, sep).iter().map(|c| c.trim().to_lowercase()).collect();
    let pos = |nome: &str| colunas.iter().position(|c| c == nome);
    let Some(i_nome) = pos("nome") else {
        return Err(Erro::Invalido("o cabeçalho precisa da coluna nome".into()));
    };
    let conhecidas = ["nome", "cbo", "salario", "a_partir_de"];
    if let Some(c) = colunas.iter().find(|c| !conhecidas.contains(&c.as_str())) {
        return Err(Erro::Invalido(format!("coluna desconhecida: {c} (aceitas: {})", conhecidas.join(", "))));
    }
    let (i_cbo, i_sal, i_data) = (pos("cbo"), pos("salario"), pos("a_partir_de"));
    let mut saida = Vec::new();
    for (n, l) in linhas {
        let c = campos(l, sep);
        let pega = |i: Option<usize>| {
            i.and_then(|i| c.get(i)).map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
        };
        saida.push(Registro {
            numero: n + 1,
            nome: pega(Some(i_nome)).unwrap_or_default(),
            cbo: pega(i_cbo),
            salario: pega(i_sal),
            a_partir_de: pega(i_data),
        });
    }
    if saida.len() > 1000 {
        return Err(Erro::Invalido("no máximo 1000 linhas por arquivo".into()));
    }
    Ok(saida)
}

pub(crate) fn campos(linha: &str, sep: char) -> Vec<String> {
    let mut saida = Vec::new();
    let mut atual = String::new();
    let mut aspas = false;
    let mut chars = linha.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if aspas && chars.peek() == Some(&'"') => {
                atual.push('"');
                chars.next();
            }
            '"' => aspas = !aspas,
            c if c == sep && !aspas => saida.push(std::mem::take(&mut atual)),
            c => atual.push(c),
        }
    }
    saida.push(atual);
    saida
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn salario_em_reais() {
        assert_eq!(reais_em_centavos("2.000,50").unwrap(), 200_050);
        assert_eq!(reais_em_centavos("R$ 1.234.567,8").unwrap(), 123_456_780);
        assert_eq!(reais_em_centavos("2000").unwrap(), 200_000);
        assert!(reais_em_centavos("2,000.50").is_err());
        assert!(reais_em_centavos("20.00").is_err());
        assert!(reais_em_centavos("-10").is_err());
    }

    #[test]
    fn csv_com_aspas_e_ponto_e_virgula() {
        let r =
            ler_csv("\u{feff}nome;cbo;salario;a_partir_de\n\"Cuidador; noite\";;\"1.500,00\";01/01/2027\n")
                .unwrap();
        assert_eq!(r[0].nome, "Cuidador; noite");
        assert_eq!(r[0].salario.as_deref(), Some("1.500,00"));
        assert_eq!(r[0].numero, 2);
        assert!(ler_csv("nome;desconto\nX;1\n").is_err());
    }
}
