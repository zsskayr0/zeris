//! `zeris vinculos tornar-externo --matricula N [--simular] --usuario U` (D52), auditado com
//! `origem = cli`: corrige um vínculo CLT, informal ou contrato criado por engano, que na verdade
//! é de um externo. Só vale para vínculo sem uso; com uso, recusa e diz o que encontrou.
//!
//! Vira `externo_extra` sem matrícula, cargo, escala, departamento nem elegibilidade, e o
//! desligamento sem data deixa de existir. O número da matrícula continua gasto (não é reusado).

use rusqlite::{Connection, OptionalExtension, TransactionBehavior};
use serde_json::json;

use crate::auditoria::{self, ComOrigem, EmLote, Registro};
use crate::erro::Erro;
use crate::importacao_cargos::{autor_direcao, conferir_versao};
use crate::relogio;

#[derive(Debug, Clone)]
pub struct Relatorio {
    pub matricula: i64,
    pub aplicado: bool,
}

/// O que conta como uso: (o que dizer, SQL que conta as linhas do vínculo `?1`).
pub(crate) const USOS: &[(&str, &str)] = &[
    ("ocorrências (inclusive excluídas)", "SELECT count(*) FROM ocorrencia WHERE vinculo_id = ?1"),
    ("troca de plantão", "SELECT count(*) FROM ocorrencia_troca WHERE substituto_vinculo_id = ?1"),
    ("apuração de benefício", "SELECT count(*) FROM apuracao_item WHERE vinculo_id = ?1"),
    ("concessões", "SELECT count(*) FROM concessao WHERE vinculo_id = ?1"),
    ("compensação de fechamento", "SELECT count(*) FROM pendencia_compensacao WHERE vinculo_id = ?1"),
    ("deriva de fechamento", "SELECT count(*) FROM deriva_resolucao WHERE vinculo_id = ?1"),
    ("lançamentos no livro", "SELECT count(*) FROM lancamento WHERE vinculo_id = ?1"),
    ("folha", "SELECT count(*) FROM folha_lancado WHERE vinculo_id = ?1"),
    ("complemento de folha", "SELECT count(*) FROM folha_complemento_lancado WHERE vinculo_id = ?1"),
    ("benefícios cadastrados", "SELECT count(*) FROM vinculo_beneficio WHERE vinculo_id = ?1"),
    ("adicionais", "SELECT count(*) FROM vinculo_adicional WHERE vinculo_id = ?1"),
    ("salário individual", "SELECT count(*) FROM vinculo_salario_excecao WHERE vinculo_id = ?1"),
    ("experiência", "SELECT count(*) FROM vinculo_experiencia WHERE vinculo_id = ?1"),
    (
        "documentos ligados",
        "SELECT count(*) FROM documento_ligacao WHERE alvo_tipo = 'vinculo' AND alvo_id = ?1",
    ),
];

/// Tabelas de histórico que o vínculo externo não tem.
pub(crate) const LIMPAR: &[&str] = &[
    "DELETE FROM vinculo_cargo WHERE vinculo_id = ?1",
    "DELETE FROM vinculo_escala WHERE vinculo_id = ?1",
    "DELETE FROM vinculo_departamento WHERE vinculo_id = ?1",
    "DELETE FROM vinculo_elegibilidade WHERE vinculo_id = ?1",
];

/// Os usos de um vínculo (o que impede de apagá-lo ou de torná-lo externo): nome e quantidade.
pub(crate) fn usos_do_vinculo(conn: &Connection, vinculo_id: &str) -> Result<Vec<(&'static str, i64)>, Erro> {
    let mut usos = Vec::new();
    for (nome, sql) in USOS {
        let n: i64 = conn.query_row(sql, [vinculo_id], |r| r.get(0))?;
        if n > 0 {
            usos.push((*nome, n));
        }
    }
    Ok(usos)
}

pub fn tornar_externo(
    conn: &mut Connection,
    matricula: i64,
    login: &str,
    simular: bool,
) -> Result<Relatorio, Erro> {
    conferir_versao(conn)?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let autor = autor_direcao(&tx, login)?;
    let _origem = ComOrigem::iniciar("cli");
    let lote_id = relogio::novo_id();
    let _lote = EmLote::iniciar(&lote_id);

    type Vinculo = (String, String, String, bool);
    let achado: Option<Vinculo> = tx
        .query_row(
            "SELECT id, pessoa_id, tipo, encerramento_desconhecido FROM vinculo WHERE matricula = ?1",
            [matricula],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let Some((id, pessoa_id, tipo, sem_data)) = achado else {
        return Err(Erro::Invalido(format!("não há vínculo com a matrícula {matricula}")));
    };
    if tipo == "externo_extra" {
        return Err(Erro::Invalido(format!("o vínculo {matricula} já é externo")));
    }
    let mut usos = Vec::new();
    for (nome, sql) in USOS {
        let n: i64 = tx.query_row(sql, [&id], |r| r.get(0))?;
        if n > 0 {
            usos.push(format!("{nome}: {n}"));
        }
    }
    let outro: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM vinculo WHERE pessoa_id = ?1 AND id <> ?2 AND tipo = 'externo_extra'
                          AND encerramento IS NULL AND encerramento_desconhecido = 0)",
        [&pessoa_id, &id],
        |r| r.get(0),
    )?;
    if outro {
        usos.push("a pessoa já tem um vínculo externo aberto".into());
    }
    if !usos.is_empty() {
        return Err(Erro::Invalido(format!("o vínculo {matricula} já tem uso ({})", usos.join("; "))));
    }

    for sql in LIMPAR {
        tx.execute(sql, [&id])?;
    }
    tx.execute(
        "UPDATE vinculo SET tipo = 'externo_extra', matricula = NULL, encerramento_desconhecido = 0,
                ultima_informacao = CASE WHEN ?2 THEN NULL ELSE ultima_informacao END,
                versao = versao + 1, atualizado_em = ?3
         WHERE id = ?1",
        rusqlite::params![id, sem_data, relogio::agora()],
    )?;
    auditoria::registrar(
        &tx,
        Registro {
            acao: "correcao",
            entidade: "vinculo",
            entidade_id: &id,
            usuario_id: Some(&autor),
            antes: Some(
                json!({ "tipo": tipo, "matricula": matricula, "encerramento_desconhecido": sem_data }),
            ),
            depois: Some(json!({ "tipo": "externo_extra", "matricula": null })),
            origem: "cli",
            ..Default::default()
        },
    )?;
    if simular {
        tx.rollback()?;
    } else {
        tx.commit()?;
    }
    Ok(Relatorio { matricula, aplicado: !simular })
}
