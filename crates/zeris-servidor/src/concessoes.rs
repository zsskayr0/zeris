//! F3, fatia 5 (D46): concessões da administração. Perdoar um dia (abono), somar ou tirar dias
//! do VA/VT, ou fixar um valor final. Ficam num livro só por acréscimo; a apuração e a folha
//! leem daqui, e o que já passou pela aprovação muda pelo caminho de sempre (deriva e
//! retificação).

use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::json;
use zeris_dominio::Competencia;

use crate::apuracao::{self, Rubrica};
use crate::erro::Erro;
use crate::ficha::auditar;
use crate::folha_rubricas::MedidaFolha;
use crate::pessoas::opcional;
use crate::relogio;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum TipoConcessao {
    /// Perdoar uma falta, falta parcial ou atestado.
    Abono,
    /// ± dias de VA e/ou VT.
    Dias,
    /// Valor final diferente do calculado.
    Valor,
}

impl TipoConcessao {
    fn como_str(self) -> &'static str {
        match self {
            TipoConcessao::Abono => "abono",
            TipoConcessao::Dias => "dias",
            TipoConcessao::Valor => "valor",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AlcanceAbono {
    #[default]
    Beneficios,
    Folha,
    Ambos,
}

impl AlcanceAbono {
    fn como_str(self) -> &'static str {
        match self {
            AlcanceAbono::Beneficios => "beneficios",
            AlcanceAbono::Folha => "folha",
            AlcanceAbono::Ambos => "ambos",
        }
    }

    fn de_str(s: &str) -> Option<Self> {
        [AlcanceAbono::Beneficios, AlcanceAbono::Folha, AlcanceAbono::Ambos]
            .into_iter()
            .find(|a| a.como_str() == s)
    }

    pub fn nos_beneficios(self) -> bool {
        self != AlcanceAbono::Folha
    }

    pub fn na_folha(self) -> bool {
        self != AlcanceAbono::Beneficios
    }

    pub fn rotulo(self) -> &'static str {
        match self {
            AlcanceAbono::Beneficios => "Benefícios",
            AlcanceAbono::Folha => "Folha",
            AlcanceAbono::Ambos => "Benefícios e Folha",
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct NovaConcessao {
    pub tipo: TipoConcessao,
    pub motivo: String,
    /// `abono`: a ocorrência.
    #[serde(default)]
    pub ocorrencia_id: Option<String>,
    /// `abono`: sem ele, `beneficios`.
    #[serde(default)]
    pub alcance: Option<AlcanceAbono>,
    /// `dias` e `valor`.
    #[serde(default)]
    pub vinculo_id: Option<String>,
    /// `dias` e `valor` (`YYYY-MM`).
    #[serde(default)]
    pub competencia: Option<String>,
    /// `valor` nos benefícios.
    #[serde(default)]
    pub rubrica: Option<Rubrica>,
    /// `valor` numa célula da folha (no lugar de `rubrica`).
    #[serde(default)]
    pub medida: Option<MedidaFolha>,
    /// `valor`: centavos (benefícios), minutos, ou dias em `dias_faltas`.
    #[serde(default)]
    pub valor: Option<i64>,
    /// `dias`: positivo dá, negativo tira.
    #[serde(default)]
    pub dias_va: Option<i64>,
    #[serde(default)]
    pub dias_vt: Option<i64>,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct RevogarConcessao {
    pub motivo: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Concessao {
    pub id: String,
    pub tipo: TipoConcessao,
    pub vinculo_id: String,
    pub pessoa_id: String,
    pub nome: String,
    pub competencia: Option<String>,
    pub ocorrencia_id: Option<String>,
    pub alcance: Option<AlcanceAbono>,
    pub rubrica: Option<Rubrica>,
    pub medida: Option<MedidaFolha>,
    pub dias_va: Option<i64>,
    pub dias_vt: Option<i64>,
    pub valor: Option<i64>,
    /// O calculado na hora da concessão (só em `valor`).
    pub calculado: Option<i64>,
    pub motivo: String,
    /// Nome de quem concedeu.
    pub por: String,
    pub em: String,
    pub revogada_em: Option<String>,
    pub revogada_por: Option<String>,
    pub revogada_motivo: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct FiltroConcessoes {
    pub competencia: Option<String>,
    pub vinculo_id: Option<String>,
    pub ocorrencia_id: Option<String>,
}

const SQL: &str =
    "SELECT c.id, c.tipo, c.vinculo_id, p.id, p.nome, c.competencia, c.ocorrencia_id, c.alcance,
        c.alvo, c.dias_va, c.dias_vt, c.valor, c.calculado, c.motivo, u.nome, c.em, c.revogada_em, r.nome,
        c.revogada_motivo, c.por
   FROM concessao c JOIN vinculo v ON v.id = c.vinculo_id JOIN pessoa p ON p.id = v.pessoa_id
   JOIN usuario u ON u.id = c.por LEFT JOIN usuario r ON r.id = c.revogada_por";

fn de_texto<T: serde::de::DeserializeOwned>(s: Option<String>) -> Option<T> {
    s.and_then(|s| serde_json::from_value(serde_json::Value::String(s)).ok())
}

fn ler(r: &Row<'_>) -> rusqlite::Result<Concessao> {
    let tipo: String = r.get(1)?;
    let alvo: Option<String> = r.get(8)?;
    Ok(Concessao {
        id: r.get(0)?,
        tipo: de_texto(Some(tipo)).unwrap_or(TipoConcessao::Valor),
        vinculo_id: r.get(2)?,
        pessoa_id: r.get(3)?,
        nome: r.get(4)?,
        competencia: r.get(5)?,
        ocorrencia_id: r.get(6)?,
        alcance: r.get::<_, Option<String>>(7)?.as_deref().and_then(AlcanceAbono::de_str),
        rubrica: alvo.as_deref().and_then(Rubrica::de_codigo),
        medida: de_texto(alvo),
        dias_va: r.get(9)?,
        dias_vt: r.get(10)?,
        valor: r.get(11)?,
        calculado: r.get(12)?,
        motivo: r.get(13)?,
        por: r.get(14)?,
        em: r.get(15)?,
        revogada_em: r.get(16)?,
        revogada_por: r.get(17)?,
        revogada_motivo: r.get(18)?,
    })
}

/// Todas, inclusive as revogadas, da mais nova para a mais antiga.
pub fn listar(conn: &Connection, f: &FiltroConcessoes) -> Result<Vec<Concessao>, Erro> {
    let mut stmt = conn.prepare(&format!(
        "{SQL} WHERE (?1 IS NULL OR c.competencia = ?1) AND (?2 IS NULL OR c.vinculo_id = ?2)
           AND (?3 IS NULL OR c.ocorrencia_id = ?3) ORDER BY c.em DESC, c.id DESC"
    ))?;
    let v = stmt
        .query_map(params![f.competencia, f.vinculo_id, f.ocorrencia_id], ler)?
        .collect::<Result<_, _>>()?;
    Ok(v)
}

fn uma(conn: &Connection, id: &str) -> Result<Concessao, Erro> {
    conn.query_row(&format!("{SQL} WHERE c.id = ?1"), [id], ler).optional()?.ok_or(Erro::NaoEncontrado)
}

/// As que valem: as da competência (`dias` e `valor`) e todos os abonos, na ordem em que foram
/// dadas.
pub(crate) fn ativas(conn: &Connection, c: Competencia) -> Result<Vec<Concessao>, Erro> {
    let mut stmt = conn.prepare_cached(&format!(
        "{SQL} WHERE c.revogada_em IS NULL AND (c.competencia = ?1 OR c.tipo = 'abono') ORDER BY c.em, c.id"
    ))?;
    let v = stmt.query_map([c.to_string()], ler)?.collect::<Result<_, _>>()?;
    Ok(v)
}

/// O perdão vigente de uma ocorrência.
pub(crate) fn abono_de(conn: &Connection, ocorrencia_id: &str) -> Result<Option<Concessao>, Erro> {
    Ok(conn
        .query_row(
            &format!("{SQL} WHERE c.revogada_em IS NULL AND c.tipo = 'abono' AND c.ocorrencia_id = ?1"),
            [ocorrencia_id],
            ler,
        )
        .optional()?)
}

fn invalido(codigo: &'static str, mensagem: &str) -> Erro {
    Erro::InvalidoCodigo { codigo, mensagem: mensagem.into() }
}

fn motivo_obrigatorio(motivo: &str) -> Result<String, Erro> {
    opcional(Some(motivo), 300, "o motivo")?.ok_or_else(|| invalido("motivo_obrigatorio", "informe o motivo"))
}

/// O que vai para o banco.
#[derive(Default)]
struct Linha {
    vinculo_id: String,
    competencia: Option<String>,
    ocorrencia_id: Option<String>,
    alcance: Option<AlcanceAbono>,
    alvo: Option<String>,
    dias_va: Option<i64>,
    dias_vt: Option<i64>,
    valor: Option<i64>,
    calculado: Option<i64>,
}

fn montar(conn: &Connection, n: &NovaConcessao) -> Result<Linha, Erro> {
    let falta = |m: &str| invalido("concessao_incompleta", m);
    if n.tipo == TipoConcessao::Abono {
        let id = n.ocorrencia_id.as_deref().ok_or_else(|| falta("informe a ocorrência"))?;
        let (vinculo, efeito): (Option<String>, String) = conn
            .query_row(
                "SELECT o.vinculo_id, t.efeito FROM ocorrencia o JOIN ocorrencia_tipo t ON t.id = o.tipo_id
                  WHERE o.id = ?1 AND o.excluida_em IS NULL",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or(Erro::NaoEncontrado)?;
        let (Some(vinculo_id), "falta" | "falta_parcial" | "atestado") = (vinculo, efeito.as_str()) else {
            return Err(invalido(
                "sem_o_que_perdoar",
                "só falta, falta parcial e atestado podem ser perdoados",
            ));
        };
        return Ok(Linha {
            vinculo_id,
            ocorrencia_id: Some(id.to_string()),
            alcance: Some(n.alcance.unwrap_or_default()),
            ..Linha::default()
        });
    }
    let vinculo_id = n.vinculo_id.clone().ok_or_else(|| falta("informe o vínculo"))?;
    let c = apuracao::competencia(n.competencia.as_deref().ok_or_else(|| falta("informe a competência"))?)?;
    let mut l = Linha { vinculo_id, competencia: Some(c.to_string()), ..Linha::default() };
    let sem_item = || invalido("sem_item", "a pessoa não tem esse valor nesta competência");
    if n.tipo == TipoConcessao::Dias {
        let (va, vt) = (n.dias_va.unwrap_or(0), n.dias_vt.unwrap_or(0));
        if (va == 0 && vt == 0) || va.abs() > 31 || vt.abs() > 31 {
            return Err(invalido("dias_invalidos", "informe de −31 a 31 dias, no VA ou no VT"));
        }
        let itens = apuracao::computar(conn, c)?;
        let tem = |r| itens.iter().any(|i| i.vinculo_id == l.vinculo_id && i.rubrica == r);
        if (va != 0 && !tem(Rubrica::Va)) || (vt != 0 && !tem(Rubrica::Vt)) {
            return Err(sem_item());
        }
        l.dias_va = (va != 0).then_some(va);
        l.dias_vt = (vt != 0).then_some(vt);
        return Ok(l);
    }
    let valor = n.valor.ok_or_else(|| falta("informe o valor"))?;
    if valor.abs() > 100_000_000 {
        return Err(invalido("valor_invalido", "valor fora do limite"));
    }
    l.valor = Some(valor);
    match (n.rubrica, n.medida) {
        (Some(r), None) => {
            let itens = apuracao::computar(conn, c)?;
            let item =
                itens.iter().find(|i| i.vinculo_id == l.vinculo_id && i.rubrica == r).ok_or_else(sem_item)?;
            l.calculado = item.valor;
            l.alvo = Some(r.codigo().to_string());
        }
        (None, Some(m)) => {
            if valor < 0 {
                return Err(invalido("valor_invalido", "horas e dias não podem ser negativos"));
            }
            l.calculado = Some(crate::folha::calculado(conn, c, &l.vinculo_id, m)?.ok_or_else(sem_item)?);
            l.alvo = serde_json::to_value(m).ok().and_then(|v| v.as_str().map(str::to_string));
        }
        _ => return Err(falta("informe a rubrica ou a medida da folha")),
    }
    Ok(l)
}

/// A competência dos benefícios que a concessão mexe (a do abono é a seguinte à da ocorrência).
fn competencias_afetadas(conn: &Connection, c: &Concessao) -> Result<Vec<Competencia>, Erro> {
    if let Some(comp) = &c.competencia {
        return Ok(vec![apuracao::competencia(comp)?]);
    }
    let Some(o) = &c.ocorrencia_id else { return Ok(Vec::new()) };
    let mut stmt =
        conn.prepare("SELECT DISTINCT competencia FROM ocorrencia_dia WHERE ocorrencia_id = ?1")?;
    let mut meses = stmt.query_map([o], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
    let inicio: String =
        conn.query_row("SELECT substr(inicio, 1, 7) FROM ocorrencia WHERE id = ?1", [o], |r| r.get(0))?;
    meses.push(inicio);
    meses.sort();
    meses.dedup();
    meses.iter().map(|m| Ok(apuracao::competencia(m)?.proxima())).collect()
}

/// Rascunho já calculado: o efeito aparece na hora. Aprovado: fica para a deriva.
fn recalcular(tx: &Transaction<'_>, usuario_id: &str, c: &Concessao) -> Result<(), Erro> {
    for comp in competencias_afetadas(tx, c)? {
        let calculada: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM apuracao_item WHERE competencia = ?1)",
            [comp.to_string()],
            |r| r.get(0),
        )?;
        if calculada && apuracao::exigir_rascunho(tx, comp).is_ok() {
            apuracao::gravar_calculo(tx, usuario_id, comp)?;
        }
    }
    Ok(())
}

fn marcar_revogada(tx: &Transaction<'_>, usuario_id: &str, id: &str, motivo: &str) -> Result<(), Erro> {
    tx.execute(
        "UPDATE concessao SET revogada_em = ?2, revogada_por = ?3, revogada_motivo = ?4 WHERE id = ?1",
        params![id, relogio::agora(), usuario_id, motivo],
    )?;
    auditar(
        tx,
        "mudanca",
        "concessao",
        id,
        usuario_id,
        Some(json!({ "revogada": false })),
        Some(json!({ "revogada": true, "motivo": motivo })),
    )
}

pub fn conceder(tx: &Transaction<'_>, usuario_id: &str, n: &NovaConcessao) -> Result<Concessao, Erro> {
    let motivo = motivo_obrigatorio(&n.motivo)?;
    let l = montar(tx, n)?;
    // Um abono por ocorrência e um valor por alvo: o novo substitui, e o antigo fica no livro.
    let anterior: Option<String> = match n.tipo {
        TipoConcessao::Dias => None,
        _ => tx
            .query_row(
                "SELECT id FROM concessao WHERE revogada_em IS NULL AND tipo = ?1 AND vinculo_id = ?2
                   AND competencia IS ?3 AND ocorrencia_id IS ?4 AND alvo IS ?5",
                params![n.tipo.como_str(), l.vinculo_id, l.competencia, l.ocorrencia_id, l.alvo],
                |r| r.get(0),
            )
            .optional()?,
    };
    if let Some(a) = anterior {
        marcar_revogada(tx, usuario_id, &a, "substituída por outra concessão")?;
    }
    let id = relogio::novo_id();
    tx.execute(
        "INSERT INTO concessao (id, tipo, vinculo_id, competencia, ocorrencia_id, alcance, alvo, dias_va,
                                dias_vt, valor, calculado, motivo, por, em)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
        params![
            id,
            n.tipo.como_str(),
            l.vinculo_id,
            l.competencia,
            l.ocorrencia_id,
            l.alcance.map(AlcanceAbono::como_str),
            l.alvo,
            l.dias_va,
            l.dias_vt,
            l.valor,
            l.calculado,
            motivo,
            usuario_id,
            relogio::agora()
        ],
    )?;
    let c = uma(tx, &id)?;
    auditar(
        tx,
        "criacao",
        "concessao",
        &id,
        usuario_id,
        None,
        Some(serde_json::to_value(&c).map_err(|e| Erro::interno(e.to_string()))?),
    )?;
    recalcular(tx, usuario_id, &c)?;
    Ok(c)
}

pub fn revogar(
    tx: &Transaction<'_>,
    usuario_id: &str,
    id: &str,
    p: &RevogarConcessao,
) -> Result<Concessao, Erro> {
    let motivo = motivo_obrigatorio(&p.motivo)?;
    let c = uma(tx, id)?;
    if c.revogada_em.is_some() {
        return Err(Erro::ConflitoCodigo {
            codigo: "ja_revogada",
            mensagem: "esta concessão já foi revogada".into(),
        });
    }
    marcar_revogada(tx, usuario_id, id, &motivo)?;
    recalcular(tx, usuario_id, &c)?;
    uma(tx, id)
}
