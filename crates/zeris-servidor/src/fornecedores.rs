//! Fornecedores (D31): a empresa que manda o cuidador no extra terceirizado. Cadastro mínimo;
//! o nome fica nos dados, nunca no código.

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::erro::Erro;
use crate::ficha::{auditar, conferir_versao};
use crate::pessoas::opcional;
use crate::relogio;

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct FornecedorVista {
    pub id: String,
    pub nome: String,
    /// Documento da empresa (opcional, texto livre).
    pub documento: Option<String>,
    /// Telefone, e-mail ou nome de quem atende.
    pub contato: Option<String>,
    pub ativo: bool,
    pub versao: i64,
    /// Extras lançados com este fornecedor.
    pub em_uso: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct NovoFornecedor {
    pub nome: String,
    #[serde(default)]
    pub documento: Option<String>,
    #[serde(default)]
    pub contato: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, utoipa::ToSchema)]
pub struct AlteracaoFornecedor {
    #[serde(default)]
    pub nome: Option<String>,
    /// Texto vazio apaga.
    #[serde(default)]
    pub documento: Option<String>,
    /// Texto vazio apaga.
    #[serde(default)]
    pub contato: Option<String>,
    #[serde(default)]
    pub ativo: Option<bool>,
    pub versao: i64,
}

pub fn listar(conn: &Connection) -> Result<Vec<FornecedorVista>, Erro> {
    let mut stmt = conn.prepare_cached(
        "SELECT f.id, f.nome, f.documento, f.contato, f.ativo, f.versao,
                (SELECT count(*) FROM ocorrencia o WHERE o.fornecedor_id = f.id AND o.excluida_em IS NULL)
         FROM fornecedor f ORDER BY f.ativo DESC, f.nome COLLATE NOCASE",
    )?;
    let linhas = stmt.query_map([], |r| {
        Ok(FornecedorVista {
            id: r.get(0)?,
            nome: r.get(1)?,
            documento: r.get(2)?,
            contato: r.get(3)?,
            ativo: r.get(4)?,
            versao: r.get(5)?,
            em_uso: r.get(6)?,
        })
    })?;
    Ok(linhas.collect::<Result<_, _>>()?)
}

pub fn um(conn: &Connection, id: &str) -> Result<FornecedorVista, Erro> {
    listar(conn)?.into_iter().find(|f| f.id == id).ok_or(Erro::NaoEncontrado)
}

fn nome_valido(nome: &str) -> Result<String, Erro> {
    opcional(Some(nome), 120, "nome do fornecedor")?.ok_or_else(|| Erro::Invalido("informe o nome".into()))
}

fn nome_livre(conn: &Connection, nome: &str, exceto: Option<&str>) -> Result<(), Erro> {
    let dono: Option<String> = conn
        .query_row("SELECT id FROM fornecedor WHERE nome = ?1 COLLATE NOCASE", [nome], |r| r.get(0))
        .optional()?;
    match dono {
        Some(d) if Some(d.as_str()) != exceto => Err(Erro::ConflitoCodigo {
            codigo: "fornecedor_existente",
            mensagem: "já existe um fornecedor com este nome".into(),
        }),
        _ => Ok(()),
    }
}

pub fn criar(tx: &Transaction<'_>, usuario_id: &str, n: &NovoFornecedor) -> Result<String, Erro> {
    let nome = nome_valido(&n.nome)?;
    nome_livre(tx, &nome, None)?;
    let documento = opcional(n.documento.as_deref(), 40, "documento")?;
    let contato = opcional(n.contato.as_deref(), 200, "contato")?;
    let id = relogio::novo_id();
    tx.execute(
        "INSERT INTO fornecedor (id, nome, documento, contato, criado_em, atualizado_em) VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
        params![id, nome, documento, contato, relogio::agora()],
    )?;
    auditar(
        tx,
        "criacao",
        "fornecedor",
        &id,
        usuario_id,
        None,
        Some(json!({ "nome": nome, "documento": documento, "contato": contato, "ativo": true })),
    )?;
    Ok(id)
}

pub fn alterar(
    tx: &Transaction<'_>,
    usuario_id: &str,
    id: &str,
    a: &AlteracaoFornecedor,
) -> Result<(), Erro> {
    let f = um(tx, id)?;
    conferir_versao(Some(a.versao), f.versao)?;
    let nome = a.nome.as_deref().map(nome_valido).transpose()?.unwrap_or_else(|| f.nome.clone());
    if nome != f.nome {
        nome_livre(tx, &nome, Some(id))?;
    }
    let documento = match a.documento.as_deref() {
        Some(s) => opcional(Some(s), 40, "documento")?,
        None => f.documento.clone(),
    };
    let contato = match a.contato.as_deref() {
        Some(s) => opcional(Some(s), 200, "contato")?,
        None => f.contato.clone(),
    };
    let ativo = a.ativo.unwrap_or(f.ativo);
    tx.execute(
        "UPDATE fornecedor SET nome = ?2, documento = ?3, contato = ?4, ativo = ?5, versao = versao + 1,
                atualizado_em = ?6 WHERE id = ?1",
        params![id, nome, documento, contato, ativo, relogio::agora()],
    )?;
    auditar(
        tx,
        "mudanca",
        "fornecedor",
        id,
        usuario_id,
        Some(json!({ "nome": f.nome, "documento": f.documento, "contato": f.contato, "ativo": f.ativo })),
        Some(json!({ "nome": nome, "documento": documento, "contato": contato, "ativo": ativo })),
    )?;
    Ok(())
}
