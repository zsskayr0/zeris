//! Quadro (F1, fatia 4a; D35): vínculos ativos numa data, agrupados pelo plantão (a "equipe" da
//! escala vigente, com os plantões vazios e o grupo "sem equipe") ou pelo departamento (com os
//! departamentos vazios e "sem departamento").

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use time::Date;
use zeris_dominio::formatar_data;

use crate::erro::Erro;
use crate::pessoas::{Turno, turno_de};
use crate::vigencias::{self, Serie};

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct MembroQuadro {
    pub pessoa_id: String,
    pub vinculo_id: String,
    pub matricula: Option<i64>,
    pub nome: String,
    pub apelido: Option<String>,
    /// Até duas letras, para o avatar sem foto.
    pub iniciais: String,
    pub cargo: Option<String>,
    pub departamento: Option<String>,
    pub departamento_id: Option<String>,
    /// `expediente_5x2`, `plantao_12x36`, `jornada_programada` ou nulo (sem escala).
    pub tipo_escala: Option<String>,
    pub lider: bool,
    /// Versão da série de escala (`versao_escala`), para mandar no movimento.
    pub versao_escala: String,
    /// Versão da série de departamento (`versoes.departamento`), para mandar no movimento.
    pub versao_departamento: String,
}

/// Como o quadro agrupa as pessoas.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Agrupamento {
    Departamento,
    /// Por plantão 12x36 (a "equipe"), como antes da D35.
    #[default]
    Plantao,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DepartamentoQuadro {
    pub departamento_id: String,
    pub nome: String,
    pub ordem: Option<i64>,
    /// `false` só aparece quando ainda tem gente nele na data.
    pub ativo: bool,
    pub responsavel_pessoa_id: Option<String>,
    pub responsavel_nome: Option<String>,
    /// Em ordem de nome; vazio = departamento vazio.
    pub membros: Vec<MembroQuadro>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct EquipeQuadro {
    pub equipe_id: String,
    pub codigo: String,
    pub nome: Option<String>,
    pub turno: Turno,
    pub hora_inicio: String,
    pub hora_fim: String,
    /// Versão da série de líderes, para mandar ao definir líder.
    pub versao_lideres: String,
    pub lider_pessoa_id: Option<String>,
    /// Em ordem de nome; vazio = equipe vazia.
    pub membros: Vec<MembroQuadro>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Quadro {
    pub data: String,
    pub agrupar: Agrupamento,
    /// Só com `agrupar=plantao`: plantões ativos, pela hora de início e código.
    pub equipes: Vec<EquipeQuadro>,
    /// Só com `agrupar=plantao`: ativos sem plantão 12x36 na data (expediente, jornada ou sem escala).
    pub sem_equipe: Vec<MembroQuadro>,
    /// Só com `agrupar=departamento`: departamentos ativos (e desativados com gente), pela ordem e nome.
    pub departamentos: Vec<DepartamentoQuadro>,
    /// Só com `agrupar=departamento`: todos os ativos sem departamento na data.
    pub sem_departamento: Vec<MembroQuadro>,
}

fn iniciais(nome: &str) -> String {
    let partes: Vec<&str> = nome.split_whitespace().filter(|p| p.chars().count() > 2).collect();
    let mut s: String = partes.first().and_then(|p| p.chars().next()).into_iter().collect();
    if partes.len() > 1
        && let Some(c) = partes.last().and_then(|p| p.chars().next())
    {
        s.push(c);
    }
    s.to_uppercase()
}

fn versao_serie(conn: &Connection, serie: Serie, dono: &str) -> Result<String, Erro> {
    Ok(vigencias::versao(&vigencias::carregar(conn, serie, dono)?))
}

pub fn quadro(conn: &Connection, dia: Date, agrupar: Agrupamento) -> Result<Quadro, Erro> {
    let d = formatar_data(dia);
    let mut stmt = conn.prepare(
        "SELECT e.id, e.codigo, e.nome, e.turno, e.hora_inicio, e.hora_fim,
                (SELECT l.pessoa_id FROM equipe_lider l WHERE l.equipe_id = e.id AND l.inicio <= ?1
                   AND (l.fim IS NULL OR ?1 < l.fim))
         FROM equipe e WHERE e.ativa = 1 ORDER BY e.hora_inicio, e.codigo",
    )?;
    type BrutoEquipe = (String, String, Option<String>, String, String, String, Option<String>);
    let brutas: Vec<BrutoEquipe> = stmt
        .query_map([&d], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?))
        })?
        .collect::<Result<_, _>>()?;
    let mut equipes = Vec::new();
    for (equipe_id, codigo, nome, turno, hora_inicio, hora_fim, lider) in brutas {
        equipes.push(EquipeQuadro {
            versao_lideres: versao_serie(conn, Serie::EquipeLider, &equipe_id)?,
            equipe_id,
            codigo,
            nome,
            turno: turno_de(&turno),
            hora_inicio,
            hora_fim,
            lider_pessoa_id: lider,
            membros: Vec::new(),
        });
    }

    let nao_afastado = crate::ocorrencias::nao_afastado_o_periodo("?1", "?1");
    let mut stmt = conn.prepare(&format!(
        "SELECT v.id, p.id, v.matricula, p.nome, p.apelido,
                (SELECT c.nome FROM vinculo_cargo x JOIN cargo c ON c.id = x.cargo_id
                 WHERE x.vinculo_id = v.id AND x.inicio <= ?1 AND (x.fim IS NULL OR ?1 < x.fim)),
                (SELECT dp.nome FROM vinculo_departamento x JOIN departamento dp ON dp.id = x.departamento_id
                 WHERE x.vinculo_id = v.id AND x.inicio <= ?1 AND (x.fim IS NULL OR ?1 < x.fim)),
                es.tipo_escala, es.equipe_id,
                (SELECT x.departamento_id FROM vinculo_departamento x
                 WHERE x.vinculo_id = v.id AND x.inicio <= ?1 AND (x.fim IS NULL OR ?1 < x.fim))
         FROM vinculo v JOIN pessoa p ON p.id = v.pessoa_id
         LEFT JOIN vinculo_escala es ON es.vinculo_id = v.id AND es.inicio <= ?1 AND (es.fim IS NULL OR ?1 < es.fim)
         WHERE p.mesclada_em IS NULL AND v.tipo <> 'externo_extra' AND coalesce(v.inicio, '') <= ?1
           AND (v.encerramento IS NULL OR v.encerramento >= ?1)
           AND (v.encerramento_desconhecido = 0 OR v.ultima_informacao >= ?1)
           AND {nao_afastado}
         ORDER BY p.nome COLLATE NOCASE, v.id"
    ))?;
    type Bruto = (
        String,
        String,
        Option<i64>,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    );
    let linhas: Vec<Bruto> = stmt
        .query_map(params![d], |r| {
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
                r.get(9)?,
            ))
        })?
        .collect::<Result<_, _>>()?;
    let mut departamentos = Vec::new();
    if agrupar == Agrupamento::Departamento {
        for d in crate::cadastros::listar_departamentos(conn)? {
            departamentos.push(DepartamentoQuadro {
                departamento_id: d.id,
                nome: d.nome,
                ordem: d.ordem,
                ativo: d.ativo,
                responsavel_pessoa_id: d.responsavel_pessoa_id,
                responsavel_nome: d.responsavel_nome,
                membros: Vec::new(),
            });
        }
    }
    let mut sem_equipe = Vec::new();
    let mut sem_departamento = Vec::new();
    for (
        vinculo_id,
        pessoa_id,
        matricula,
        nome,
        apelido,
        cargo,
        departamento,
        tipo_escala,
        equipe_id,
        departamento_id,
    ) in linhas
    {
        let destino = equipe_id.as_deref().and_then(|e| equipes.iter().position(|q| q.equipe_id == e));
        let m = MembroQuadro {
            versao_departamento: versao_serie(conn, Serie::VinculoDepartamento, &vinculo_id)?,
            departamento_id: departamento_id.clone(),
            versao_escala: versao_serie(conn, Serie::VinculoEscala, &vinculo_id)?,
            lider: destino.is_some_and(|i| equipes[i].lider_pessoa_id.as_deref() == Some(pessoa_id.as_str())),
            iniciais: iniciais(&nome),
            pessoa_id,
            vinculo_id,
            matricula,
            nome,
            apelido,
            cargo,
            departamento,
            tipo_escala,
        };
        match agrupar {
            Agrupamento::Plantao => match destino {
                Some(i) => equipes[i].membros.push(m),
                None => sem_equipe.push(m),
            },
            Agrupamento::Departamento => {
                match departamento_id
                    .and_then(|dp| departamentos.iter().position(|q| q.departamento_id == dp))
                {
                    Some(i) => departamentos[i].membros.push(m),
                    None => sem_departamento.push(m),
                }
            }
        }
    }
    if agrupar == Agrupamento::Departamento {
        equipes.clear();
        departamentos.retain(|q| q.ativo || !q.membros.is_empty());
    }
    Ok(Quadro { data: d, agrupar, equipes, sem_equipe, departamentos, sem_departamento })
}

#[cfg(test)]
mod testes {
    use super::iniciais;

    #[test]
    fn iniciais_ignoram_ligacoes() {
        assert_eq!(iniciais("Joana da Silva Prado"), "JP");
        assert_eq!(iniciais("Ana"), "A");
    }
}
