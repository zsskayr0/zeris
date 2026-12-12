//! Mesclar pessoas (cadastro duplicado, F1 fatia 4b). Só a Direção, com motivo.
//!
//! - **Prévia**: campo a campo, os valores das duas (dado sensível e bancário mascarados), qual
//!   fica por padrão (o mais recente não vazio) e quanto será movido.
//! - **Aplicar**, numa transação: copia para a sobrevivente os campos escolhidos da duplicada,
//!   move tudo o que aponta para a duplicada (`pessoa_id` em qualquer tabela) e a transforma em
//!   lápide (`mesclada_em`, `mesclada_para`), com auditoria antes/depois nas duas.
//! - Matrículas ficam no vínculo de origem (o vínculo muda de dono, o número não muda).
//! - Recusa se as duas tiverem vínculos sobrepostos no tempo: a Direção encerra um antes.
//! - Sem desfazer automático nesta fatia: a prévia é a proteção.

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use zeris_dominio::ClasseSensibilidade;

use crate::auditoria::{self, Registro};
use crate::erro::Erro;
use crate::pessoas::{self, CampoPessoa};
use crate::relogio;

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct PedidoPreviaMescla {
    /// Cadastro que fica.
    pub sobrevivente_id: String,
    /// Cadastro duplicado, que vira lápide.
    pub duplicada_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Lado {
    Sobrevivente,
    Duplicada,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct CampoMescla {
    pub campo: CampoPessoa,
    pub classe: ClasseSensibilidade,
    /// Pronto para mostrar; CPF, PIS e bancário mascarados, dado sensível nunca aparece.
    pub sobrevivente: Option<String>,
    pub duplicada: Option<String>,
    pub iguais: bool,
    /// O mais recente não vazio.
    pub padrao: Lado,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, utoipa::ToSchema)]
pub struct Contagem {
    pub vinculos: i64,
    pub documentos: i64,
    pub contatos: i64,
    pub dependentes: i64,
    pub ocorrencias: i64,
    /// Linhas de liderança de equipe.
    pub liderancas: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct LadoResumo {
    pub id: String,
    pub nome: String,
    /// Versão lida (mande de volta na aplicação).
    pub versao: i64,
    pub matriculas: Vec<i64>,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct PreviaMescla {
    pub sobrevivente: LadoResumo,
    pub duplicada: LadoResumo,
    /// Só os campos preenchidos em ao menos uma das duas.
    pub campos: Vec<CampoMescla>,
    /// O que passa da duplicada para a sobrevivente.
    pub mover: Contagem,
    /// Motivo de não poder mesclar (ex.: vínculos sobrepostos). `null` = pode.
    pub bloqueio: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct Escolha {
    pub campo: CampoPessoa,
    pub lado: Lado,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct PedidoMescla {
    pub sobrevivente_id: String,
    pub duplicada_id: String,
    /// Só os campos em que a escolha difere do padrão da prévia (os demais seguem o padrão).
    #[serde(default)]
    pub escolhas: Vec<Escolha>,
    pub motivo: String,
    pub versao_sobrevivente: i64,
    pub versao_duplicada: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct Mesclado {
    pub sobrevivente_id: String,
    pub movidos: Contagem,
}

fn resumo(conn: &Connection, id: &str) -> Result<LadoResumo, Erro> {
    let (nome, versao): (String, i64) = conn
        .query_row("SELECT nome, versao FROM pessoa WHERE id = ?1 AND mesclada_em IS NULL", [id], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .optional()?
        .ok_or(Erro::NaoEncontrado)?;
    let mut stmt = conn.prepare_cached(
        "SELECT matricula FROM vinculo WHERE pessoa_id = ?1 AND matricula IS NOT NULL ORDER BY matricula",
    )?;
    let matriculas = stmt.query_map([id], |r| r.get(0))?.collect::<Result<_, _>>()?;
    Ok(LadoResumo { id: id.to_string(), nome, versao, matriculas })
}

/// Tabelas com coluna `pessoa_id` (tudo o que aponta para a pessoa e muda de dono).
fn tabelas_com_pessoa(conn: &Connection) -> Result<Vec<String>, Erro> {
    let mut stmt = conn.prepare(
        "SELECT m.name FROM sqlite_master m JOIN pragma_table_info(m.name) c
         WHERE m.type = 'table' AND c.name = 'pessoa_id' ORDER BY m.name",
    )?;
    let t = stmt.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
    Ok(t)
}

fn contar(conn: &Connection, id: &str) -> Result<Contagem, Erro> {
    let n = |sql: &str| -> Result<i64, Erro> { Ok(conn.query_row(sql, [id], |r| r.get(0))?) };
    Ok(Contagem {
        vinculos: n("SELECT count(*) FROM vinculo WHERE pessoa_id = ?1")?,
        documentos: n("SELECT count(*) FROM documento WHERE pessoa_id = ?1")?,
        contatos: n("SELECT count(*) FROM pessoa_contato_emergencia WHERE pessoa_id = ?1")?,
        dependentes: n("SELECT count(*) FROM pessoa_dependente WHERE pessoa_id = ?1")?,
        ocorrencias: n(
            "SELECT count(*) FROM ocorrencia o JOIN vinculo v ON v.id = o.vinculo_id WHERE v.pessoa_id = ?1",
        )?,
        liderancas: n("SELECT count(*) FROM equipe_lider WHERE pessoa_id = ?1")?,
    })
}

/// Período `[inicio, fim]` de cada vínculo com início (fim aberto = 9999).
fn periodos(conn: &Connection, id: &str) -> Result<Vec<(String, String, Option<i64>)>, Erro> {
    let mut stmt = conn.prepare_cached(
        "SELECT inicio,
                CASE WHEN encerramento IS NOT NULL THEN encerramento
                     WHEN encerramento_desconhecido = 1 THEN coalesce(ultima_informacao, '9999-12-31')
                     ELSE '9999-12-31' END,
                matricula
         FROM vinculo WHERE pessoa_id = ?1 AND inicio IS NOT NULL",
    )?;
    let p = stmt.query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?;
    Ok(p)
}

fn bloqueio(conn: &Connection, a: &str, b: &str) -> Result<Option<String>, Erro> {
    // Uma pessoa tem no máximo um usuário: com dois, a Direção escolhe qual desvincular.
    let usuarios: Vec<String> = {
        let mut stmt =
            conn.prepare("SELECT login FROM usuario WHERE pessoa_id IN (?1, ?2) ORDER BY login")?;
        stmt.query_map([a, b], |r| r.get(0))?.collect::<Result<_, _>>()?
    };
    if usuarios.len() > 1 {
        return Ok(Some(format!(
            "as duas pessoas têm usuário ({}); desvincule um deles antes de mesclar",
            usuarios.join(" e ")
        )));
    }
    let (pa, pb) = (periodos(conn, a)?, periodos(conn, b)?);
    for (ia, fa, ma) in &pa {
        for (ib, fb, mb) in &pb {
            if ia <= fb && ib <= fa {
                let m =
                    |x: &Option<i64>| x.map(|n| format!("#{n}")).unwrap_or_else(|| "sem matrícula".into());
                return Ok(Some(format!(
                    "os vínculos {} e {} se sobrepõem no tempo; encerre um deles antes de mesclar",
                    m(ma),
                    m(mb)
                )));
            }
        }
    }
    Ok(None)
}

/// Quando o campo mudou pela última vez (auditoria), senão quando a pessoa foi criada.
fn alterado_em(conn: &Connection, pessoa: &str, campo: CampoPessoa) -> Result<String, Erro> {
    let ultima: Option<String> = conn.query_row(
        "SELECT max(ocorrido_em) FROM auditoria WHERE entidade = 'pessoa' AND entidade_id = ?1
           AND json_extract(depois, '$.campo') = ?2",
        params![pessoa, campo.como_str()],
        |r| r.get(0),
    )?;
    match ultima {
        Some(u) => Ok(u),
        None => Ok(conn.query_row("SELECT criado_em FROM pessoa WHERE id = ?1", [pessoa], |r| r.get(0))?),
    }
}

struct Comparacao {
    campo: CampoPessoa,
    sobrevivente: Value,
    duplicada: Value,
    padrao: Lado,
}

fn comparar(conn: &Connection, s: &str, d: &str) -> Result<Vec<Comparacao>, Erro> {
    let (vs, vd) = (pessoas::valores_json(conn, s)?, pessoas::valores_json(conn, d)?);
    let mut saida = Vec::new();
    for ((campo, a), (_, b)) in vs.into_iter().zip(vd) {
        let vazio = |v: &Value| v.is_null() || v.as_str().is_some_and(str::is_empty) || v == &json!([]);
        if vazio(&a) && vazio(&b) {
            continue;
        }
        let padrao = if vazio(&b) || a == b {
            Lado::Sobrevivente
        } else if vazio(&a) || alterado_em(conn, d, campo)? > alterado_em(conn, s, campo)? {
            Lado::Duplicada
        } else {
            Lado::Sobrevivente
        };
        saida.push(Comparacao { campo, sobrevivente: a, duplicada: b, padrao });
    }
    Ok(saida)
}

fn conferir_par(s: &str, d: &str) -> Result<(), Erro> {
    if s == d {
        return Err(Erro::Invalido("escolha duas pessoas diferentes".into()));
    }
    Ok(())
}

pub fn previa(conn: &Connection, p: &PedidoPreviaMescla) -> Result<PreviaMescla, Erro> {
    conferir_par(&p.sobrevivente_id, &p.duplicada_id)?;
    let sobrevivente = resumo(conn, &p.sobrevivente_id)?;
    let duplicada = resumo(conn, &p.duplicada_id)?;
    let campos = comparar(conn, &p.sobrevivente_id, &p.duplicada_id)?
        .into_iter()
        .map(|c| CampoMescla {
            classe: c.campo.classe(),
            sobrevivente: pessoas::mostrar_campo(c.campo.como_str(), &c.sobrevivente),
            duplicada: pessoas::mostrar_campo(c.campo.como_str(), &c.duplicada),
            iguais: c.sobrevivente == c.duplicada,
            campo: c.campo,
            padrao: c.padrao,
        })
        .collect();
    Ok(PreviaMescla {
        mover: contar(conn, &p.duplicada_id)?,
        bloqueio: bloqueio(conn, &p.sobrevivente_id, &p.duplicada_id)?,
        sobrevivente,
        duplicada,
        campos,
    })
}

pub fn aplicar(tx: &Transaction<'_>, usuario_id: &str, p: &PedidoMescla) -> Result<Mesclado, Erro> {
    let (s, d) = (p.sobrevivente_id.as_str(), p.duplicada_id.as_str());
    conferir_par(s, d)?;
    let motivo = p.motivo.trim();
    if motivo.is_empty() {
        return Err(Erro::Invalido("informe o motivo da mescla".into()));
    }
    let (rs, rd) = (resumo(tx, s)?, resumo(tx, d)?);
    if rs.versao != p.versao_sobrevivente || rd.versao != p.versao_duplicada {
        return Err(Erro::ConflitoCodigo {
            codigo: "pessoa_alterada",
            mensagem: "uma das pessoas foi alterada depois da prévia; gere a prévia de novo".into(),
        });
    }
    if let Some(b) = bloqueio(tx, s, d)? {
        return Err(Erro::InvalidoCodigo { codigo: "vinculos_sobrepostos", mensagem: b });
    }
    let comparacao = comparar(tx, s, d)?;
    let da_duplicada: Vec<&Comparacao> = comparacao
        .iter()
        .filter(|c| {
            let lado = p.escolhas.iter().find(|e| e.campo == c.campo).map_or(c.padrao, |e| e.lado);
            lado == Lado::Duplicada && c.sobrevivente != c.duplicada
        })
        .collect();
    let movidos = contar(tx, d)?;
    let antes_dup: serde_json::Map<String, Value> =
        comparacao.iter().map(|c| (c.campo.como_str().to_string(), c.duplicada.clone())).collect();

    // CPF e PIS são únicos: saem da lápide antes de irem (ou não) para a sobrevivente.
    tx.execute(
        "UPDATE pessoa SET cpf = NULL, pis = NULL, versao = versao + 1, atualizado_em = ?2 WHERE id = ?1",
        params![d, relogio::agora()],
    )?;
    let campos: Vec<CampoPessoa> = da_duplicada.iter().map(|c| c.campo).collect();
    // Os valores de CPF/PIS vêm da comparação (a lápide acabou de perdê-los).
    let (unicos, comuns): (Vec<CampoPessoa>, Vec<CampoPessoa>) =
        campos.iter().partition(|c| matches!(c, CampoPessoa::Cpf | CampoPessoa::Pis));
    pessoas::copiar_campos(tx, d, s, &comuns)?;
    for c in &unicos {
        let v = da_duplicada
            .iter()
            .find(|x| x.campo == *c)
            .and_then(|x| x.duplicada.as_str().map(str::to_string));
        let coluna = if *c == CampoPessoa::Cpf { "cpf" } else { "pis" };
        tx.execute(&format!("UPDATE pessoa SET {coluna} = ?2 WHERE id = ?1"), params![s, v])?;
    }

    for tabela in tabelas_com_pessoa(tx)? {
        tx.execute(&format!("UPDATE {tabela} SET pessoa_id = ?1 WHERE pessoa_id = ?2"), params![s, d])?;
    }
    let agora = relogio::agora();
    tx.execute(
        "UPDATE pessoa SET mesclada_em = ?2, mesclada_para = ?3, versao = versao + 1, atualizado_em = ?2 WHERE id = ?1",
        params![d, agora, s],
    )?;
    // Lápides antigas que apontavam para a duplicada passam a apontar para a sobrevivente.
    tx.execute("UPDATE pessoa SET mesclada_para = ?1 WHERE mesclada_para = ?2", params![s, d])?;

    let antes_sob: serde_json::Map<String, Value> =
        da_duplicada.iter().map(|c| (c.campo.como_str().to_string(), c.sobrevivente.clone())).collect();
    let depois_sob: serde_json::Map<String, Value> =
        da_duplicada.iter().map(|c| (c.campo.como_str().to_string(), c.duplicada.clone())).collect();
    auditoria::registrar(
        tx,
        Registro {
            acao: "mesclagem",
            entidade: "pessoa",
            entidade_id: d,
            usuario_id: Some(usuario_id),
            antes: Some(json!({ "campos": antes_dup, "matriculas": rd.matriculas })),
            depois: Some(json!({ "mesclada_para": s, "movidos": movidos })),
            motivo: Some(motivo),
            origem: "ui",
            ..Default::default()
        },
    )?;
    auditoria::registrar(
        tx,
        Registro {
            acao: "mesclagem",
            entidade: "pessoa",
            entidade_id: s,
            usuario_id: Some(usuario_id),
            antes: Some(json!({ "campos": antes_sob })),
            depois: Some(json!({ "campos": depois_sob, "absorveu": d, "movidos": movidos })),
            motivo: Some(motivo),
            origem: "ui",
            ..Default::default()
        },
    )?;
    Ok(Mesclado { sobrevivente_id: s.to_string(), movidos })
}

/// Para onde leva uma pessoa mesclada (segue a cadeia de lápides). `None` = não é lápide.
pub fn destino(conn: &Connection, id: &str) -> Result<Option<String>, Erro> {
    let mut atual = id.to_string();
    let mut destino = None;
    for _ in 0..32 {
        let para: Option<Option<String>> = conn
            .query_row(
                "SELECT mesclada_para FROM pessoa WHERE id = ?1 AND mesclada_em IS NOT NULL",
                [&atual],
                |r| r.get(0),
            )
            .optional()?;
        match para.flatten() {
            Some(p) => {
                destino = Some(p.clone());
                atual = p;
            }
            None => break,
        }
    }
    Ok(destino)
}
