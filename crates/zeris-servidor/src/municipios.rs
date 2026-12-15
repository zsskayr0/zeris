//! Municípios (código IBGE) para a cidade de nascimento.
//!
//! A tabela `municipio` é estática: a lista oficial entra por migração. A pessoa guarda o código
//! em `municipio_nascimento_ibge`; o texto livre antigo (`nascimento_cidade`) continua gravado e,
//! quando bate com um município da UF, [`ligar_texto_livre`] liga os dois.

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::json;
use zeris_dominio::ficha::Uf;

use crate::auditoria::{self, Registro};
use crate::erro::Erro;
use crate::pessoas::normalizar_busca;
use crate::relogio;

/// Quantos municípios a busca devolve, no máximo.
pub const LIMITE_BUSCA: usize = 20;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct MunicipioVista {
    /// Código IBGE, 7 dígitos.
    pub codigo_ibge: String,
    pub nome: String,
    pub uf: Uf,
}

pub(crate) fn uf_valida(uf: &str) -> Result<Uf, Erro> {
    Uf::de_codigo(&uf.trim().to_uppercase())
        .ok_or_else(|| Erro::InvalidoCodigo { codigo: "uf_desconhecida", mensagem: "UF desconhecida".into() })
}

/// Municípios da UF cujo nome contém `q`, sem acento e sem diferenciar maiúsculas. Os que começam
/// por `q` vêm primeiro; depois, ordem alfabética. Sem `q`, os primeiros da UF.
pub fn buscar(conn: &Connection, uf: &str, q: Option<&str>) -> Result<Vec<MunicipioVista>, Erro> {
    let uf = uf_valida(uf)?;
    let termo = normalizar_busca(q.unwrap_or("").trim()).replace(['%', '_'], "");
    let mut stmt = conn.prepare_cached(
        "SELECT codigo_ibge, nome FROM municipio
         WHERE uf = ?1 AND nome_busca LIKE '%' || ?2 || '%'
         ORDER BY (substr(nome_busca, 1, length(?2)) = ?2) DESC, nome_busca, codigo_ibge
         LIMIT ?3",
    )?;
    let linhas = stmt
        .query_map(params![uf.codigo(), termo, LIMITE_BUSCA as i64], |r| {
            Ok(MunicipioVista { codigo_ibge: r.get(0)?, nome: r.get(1)?, uf })
        })?
        .collect::<Result<_, _>>()?;
    Ok(linhas)
}

pub fn vista(conn: &Connection, codigo_ibge: &str) -> Result<Option<MunicipioVista>, Erro> {
    Ok(conn
        .query_row("SELECT nome, uf FROM municipio WHERE codigo_ibge = ?1", [codigo_ibge], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .optional()?
        .and_then(|(nome, uf)| {
            Some(MunicipioVista { codigo_ibge: codigo_ibge.to_string(), nome, uf: Uf::de_codigo(&uf)? })
        }))
}

/// O código existe e, se a pessoa tem UF de nascimento, é dessa UF.
pub(crate) fn conferir(
    conn: &Connection,
    codigo_ibge: &str,
    uf_nascimento: Option<&str>,
) -> Result<(), Erro> {
    let Some(m) = vista(conn, codigo_ibge)? else {
        return Err(Erro::InvalidoCodigo {
            codigo: "municipio_desconhecido",
            mensagem: "município desconhecido".into(),
        });
    };
    match uf_nascimento {
        Some(uf) if uf != m.uf.codigo() => Err(Erro::InvalidoCodigo {
            codigo: "municipio_fora_da_uf",
            mensagem: format!("{} não é de {uf}", m.nome),
        }),
        _ => Ok(()),
    }
}

/// Cadastra (ou corrige) um município. Usado pela carga da lista oficial e pelos testes.
pub fn cadastrar(conn: &Connection, codigo_ibge: &str, nome: &str, uf: &str) -> Result<(), Erro> {
    let uf = uf_valida(uf)?;
    conn.execute(
        "INSERT INTO municipio (codigo_ibge, nome, uf, nome_busca) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (codigo_ibge) DO UPDATE SET nome = excluded.nome, uf = excluded.uf,
            nome_busca = excluded.nome_busca",
        params![codigo_ibge, nome.trim(), uf.codigo(), normalizar_busca(nome.trim())],
    )?;
    Ok(())
}

/// Liga ao município o texto livre que bate exatamente (sem acento, sem diferenciar maiúsculas,
/// sem espaços nas pontas) com um único município da UF de nascimento. O texto não é apagado; o
/// que não bate fica só como texto, para revisão. Devolve quantas pessoas foram ligadas.
pub fn ligar_texto_livre(tx: &Transaction<'_>) -> Result<usize, Erro> {
    let pendentes: Vec<(String, String, String, i64)> = {
        let mut stmt = tx.prepare(
            "SELECT id, nascimento_uf, nascimento_cidade, versao FROM pessoa
             WHERE mesclada_em IS NULL AND municipio_nascimento_ibge IS NULL
               AND nascimento_uf IS NOT NULL AND trim(coalesce(nascimento_cidade, '')) <> ''",
        )?;
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<Result<_, _>>()?
    };
    let mut ligadas = 0;
    for (id, uf, cidade, versao) in pendentes {
        let alvo = normalizar_busca(cidade.trim());
        let codigos: Vec<String> = {
            let mut stmt = tx.prepare_cached(
                "SELECT codigo_ibge FROM municipio WHERE uf = ?1 AND nome_busca = ?2 LIMIT 2",
            )?;
            stmt.query_map(params![uf, alvo], |r| r.get(0))?.collect::<Result<_, _>>()?
        };
        let [codigo] = codigos.as_slice() else { continue };
        tx.execute(
            "UPDATE pessoa SET municipio_nascimento_ibge = ?2, versao = ?3, atualizado_em = ?4 WHERE id = ?1",
            params![id, codigo, versao + 1, relogio::agora()],
        )?;
        auditoria::registrar(
            tx,
            Registro {
                acao: "mudanca",
                entidade: "pessoa",
                entidade_id: &id,
                antes: Some(json!({ "campo": "nascimento_municipio_ibge", "valor": null })),
                depois: Some(
                    json!({ "campo": "nascimento_municipio_ibge", "valor": codigo, "versao": versao + 1 }),
                ),
                motivo: Some("cidade de nascimento ligada ao município pelo nome"),
                origem: "sistema",
                ..Default::default()
            },
        )?;
        ligadas += 1;
    }
    Ok(ligadas)
}
