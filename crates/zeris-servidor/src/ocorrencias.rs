//! Ocorrências mínimas da fatia 1b (arquitetura §6, D29): férias e afastamentos, com o período
//! declarado `[inicio, fim]` (fim inclusive). Os dias por competência (`ocorrencia_dia`) e os
//! demais efeitos chegam com a F2.
//!
//! Sensibilidade: a classe vem do tipo. Quem não vê a classe recebe só "Ausência" e o período,
//! sem o tipo, a observação nem os dados das férias.
//!
//! [PENDENTE, D29] Nenhum cálculo de férias (período aquisitivo, concessivo, saldo, vencimento):
//! os dados das férias são só registrados.

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use zeris_dominio::ficha::EfeitoOcorrencia;
use zeris_dominio::vigencia::br;
use zeris_dominio::{ClasseSensibilidade, formatar_data, ler_data};

use crate::erro::Erro;
use crate::ficha::{IdCriado, auditar, classe_bd, conferir_versao};
use crate::pessoas::{self, Visibilidade, data_obrigatoria, data_opcional, opcional};
use crate::relogio;

/// Efeitos aceitos nesta fatia.
/// `atestado` entra na fatia 3 só como registro: nada é calculado com ele (F3, D30).
pub const EFEITOS_ACEITOS: [EfeitoOcorrencia; 3] =
    [EfeitoOcorrencia::Ferias, EfeitoOcorrencia::Afastamento, EfeitoOcorrencia::Atestado];

// =============================================================================================
// Tipos de ocorrência (cadastro da Direção)
// =============================================================================================

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct OcorrenciaTipoVista {
    pub id: String,
    pub nome: String,
    pub atalho: Option<String>,
    pub efeito: EfeitoOcorrencia,
    pub classe_sensibilidade: ClasseSensibilidade,
    pub ativo: bool,
    /// Ocorrências registradas com este tipo (com uso, o efeito não muda).
    pub em_uso: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct NovoOcorrenciaTipo {
    pub nome: String,
    #[serde(default)]
    pub atalho: Option<String>,
    /// Nesta fatia: `ferias` ou `afastamento`.
    pub efeito: EfeitoOcorrencia,
    pub classe_sensibilidade: ClasseSensibilidade,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, utoipa::ToSchema)]
pub struct AlteracaoOcorrenciaTipo {
    #[serde(default)]
    pub nome: Option<String>,
    /// Texto vazio apaga.
    #[serde(default)]
    pub atalho: Option<String>,
    /// Só enquanto o tipo não tem uso.
    #[serde(default)]
    pub efeito: Option<EfeitoOcorrencia>,
    #[serde(default)]
    pub classe_sensibilidade: Option<ClasseSensibilidade>,
    #[serde(default)]
    pub ativo: Option<bool>,
}

fn efeito_aceito(e: EfeitoOcorrencia) -> Result<EfeitoOcorrencia, Erro> {
    if EFEITOS_ACEITOS.contains(&e) {
        Ok(e)
    } else {
        Err(Erro::Invalido(format!("o efeito \"{}\" ainda não é aceito (chega com a F2)", e.rotulo())))
    }
}

pub fn listar_tipos(conn: &Connection) -> Result<Vec<OcorrenciaTipoVista>, Erro> {
    let mut stmt = conn.prepare_cached(
        "SELECT t.id, t.nome, t.atalho, t.efeito, t.classe_sensibilidade, t.ativo,
                (SELECT count(*) FROM ocorrencia WHERE tipo_id = t.id)
         FROM ocorrencia_tipo t ORDER BY t.nome COLLATE NOCASE",
    )?;
    type Bruto = (String, String, Option<String>, String, String, bool, i64);
    let brutos: Vec<Bruto> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)))?
        .collect::<Result<_, _>>()?;
    brutos
        .into_iter()
        .map(|(id, nome, atalho, efeito, classe, ativo, em_uso)| {
            Ok(OcorrenciaTipoVista {
                id,
                nome,
                atalho,
                efeito: EfeitoOcorrencia::de_codigo(&efeito)
                    .ok_or_else(|| Erro::interno(format!("efeito desconhecido no banco: {efeito}")))?,
                classe_sensibilidade: classe_bd(&classe)?,
                ativo,
                em_uso,
            })
        })
        .collect()
}

pub fn tipo(conn: &Connection, id: &str) -> Result<OcorrenciaTipoVista, Erro> {
    listar_tipos(conn)?.into_iter().find(|t| t.id == id).ok_or(Erro::NaoEncontrado)
}

fn nome_tipo_livre(conn: &Connection, nome: &str, exceto: Option<&str>) -> Result<(), Erro> {
    let dono: Option<String> = conn
        .query_row("SELECT id FROM ocorrencia_tipo WHERE nome = ?1 COLLATE NOCASE", [nome], |r| r.get(0))
        .optional()?;
    match dono {
        Some(d) if Some(d.as_str()) != exceto => Err(Erro::ConflitoCodigo {
            codigo: "tipo_existente",
            mensagem: "já existe um tipo de ocorrência com este nome".into(),
        }),
        _ => Ok(()),
    }
}

fn nome_do_tipo(nome: &str) -> Result<String, Erro> {
    opcional(Some(nome), 80, "nome do tipo")?
        .ok_or_else(|| Erro::Invalido("o nome do tipo é obrigatório".into()))
}

pub fn criar_tipo(tx: &Transaction<'_>, usuario_id: &str, n: &NovoOcorrenciaTipo) -> Result<String, Erro> {
    let nome = nome_do_tipo(&n.nome)?;
    nome_tipo_livre(tx, &nome, None)?;
    let efeito = efeito_aceito(n.efeito)?;
    let atalho = opcional(n.atalho.as_deref(), 10, "atalho")?;
    let id = relogio::novo_id();
    tx.execute(
        "INSERT INTO ocorrencia_tipo (id, nome, atalho, efeito, classe_sensibilidade, criado_em, atualizado_em)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
        params![id, nome, atalho, efeito.codigo(), n.classe_sensibilidade.como_str(), relogio::agora()],
    )?;
    let depois = json!({ "nome": nome, "atalho": atalho, "efeito": efeito.codigo(),
                         "classe_sensibilidade": n.classe_sensibilidade.como_str() });
    auditar(tx, "criacao", "ocorrencia_tipo", &id, usuario_id, None, Some(depois))?;
    Ok(id)
}

pub fn alterar_tipo(
    tx: &Transaction<'_>,
    usuario_id: &str,
    id: &str,
    a: &AlteracaoOcorrenciaTipo,
) -> Result<(), Erro> {
    let t = tipo(tx, id)?;
    let nome = a.nome.as_deref().map(nome_do_tipo).transpose()?.unwrap_or_else(|| t.nome.clone());
    if nome != t.nome {
        nome_tipo_livre(tx, &nome, Some(id))?;
    }
    let atalho = match a.atalho.as_deref() {
        Some(s) => opcional(Some(s), 10, "atalho")?,
        None => t.atalho.clone(),
    };
    let efeito = a.efeito.map(efeito_aceito).transpose()?.unwrap_or(t.efeito);
    if efeito != t.efeito && t.em_uso > 0 {
        return Err(Erro::ConflitoCodigo {
            codigo: "efeito_em_uso",
            mensagem: "o efeito não muda depois que o tipo foi usado; crie outro tipo".into(),
        });
    }
    let classe = a.classe_sensibilidade.unwrap_or(t.classe_sensibilidade);
    let ativo = a.ativo.unwrap_or(t.ativo);
    tx.execute(
        "UPDATE ocorrencia_tipo SET nome = ?2, atalho = ?3, efeito = ?4, classe_sensibilidade = ?5, ativo = ?6,
                atualizado_em = ?7 WHERE id = ?1",
        params![id, nome, atalho, efeito.codigo(), classe.como_str(), ativo, relogio::agora()],
    )?;
    auditar(
        tx,
        "mudanca",
        "ocorrencia_tipo",
        id,
        usuario_id,
        Some(json!({ "nome": t.nome, "atalho": t.atalho, "efeito": t.efeito.codigo(),
                     "classe_sensibilidade": t.classe_sensibilidade.como_str(), "ativo": t.ativo })),
        Some(json!({ "nome": nome, "atalho": atalho, "efeito": efeito.codigo(),
                     "classe_sensibilidade": classe.como_str(), "ativo": ativo })),
    )?;
    Ok(())
}

// =============================================================================================
// Ocorrências do vínculo
// =============================================================================================

/// Dados próprios das férias, só registrados.
#[derive(Debug, Clone, Default, Deserialize, Serialize, utoipa::ToSchema)]
pub struct DadosFerias {
    #[serde(default)]
    pub aquisitivo_inicio: Option<String>,
    #[serde(default)]
    pub aquisitivo_fim: Option<String>,
    #[serde(default)]
    pub dias: Option<i64>,
    #[serde(default)]
    pub abono_pecuniario: bool,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct OcorrenciaVista {
    pub id: String,
    /// Nulo quando o papel não vê a classe do tipo.
    pub tipo_id: Option<String>,
    /// "Ausência" quando o papel não vê a classe do tipo.
    pub tipo_nome: String,
    pub efeito: EfeitoOcorrencia,
    /// `false` = vista reduzida (sem tipo, observação nem dados de férias).
    pub completa: bool,
    pub inicio: String,
    /// Último dia (inclusive); nulo = sem data de volta.
    pub fim: Option<String>,
    pub observacao: Option<String>,
    pub ferias: Option<DadosFerias>,
    pub versao: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct DadosOcorrencia {
    pub tipo_id: String,
    pub inicio: String,
    /// Último dia (inclusive). Obrigatório nas férias.
    #[serde(default)]
    pub fim: Option<String>,
    #[serde(default)]
    pub observacao: Option<String>,
    /// Só com tipo de efeito `ferias`.
    #[serde(default)]
    pub ferias: Option<DadosFerias>,
    /// Versão lida (obrigatória na alteração).
    #[serde(default)]
    pub versao: Option<i64>,
}

pub fn do_vinculo(
    conn: &Connection,
    vinculo_id: &str,
    vis: Visibilidade,
) -> Result<Vec<OcorrenciaVista>, Erro> {
    let mut stmt = conn.prepare_cached(
        "SELECT o.id, o.tipo_id, t.nome, t.efeito, t.classe_sensibilidade, o.inicio, o.fim, o.observacao, o.versao,
                f.aquisitivo_inicio, f.aquisitivo_fim, f.dias, f.abono_pecuniario, f.ocorrencia_id IS NOT NULL
         FROM ocorrencia o JOIN ocorrencia_tipo t ON t.id = o.tipo_id
         LEFT JOIN ocorrencia_ferias f ON f.ocorrencia_id = o.id
         WHERE o.vinculo_id = ?1 AND o.excluida_em IS NULL
         ORDER BY o.inicio DESC",
    )?;
    let mut saida = Vec::new();
    let mut linhas = stmt.query([vinculo_id])?;
    while let Some(r) = linhas.next()? {
        let classe = classe_bd(&r.get::<_, String>(4)?)?;
        let efeito_txt: String = r.get(3)?;
        let efeito = EfeitoOcorrencia::de_codigo(&efeito_txt)
            .ok_or_else(|| Erro::interno(format!("efeito desconhecido no banco: {efeito_txt}")))?;
        let completa = vis.ve(classe);
        let tem_ferias: bool = r.get(13)?;
        saida.push(OcorrenciaVista {
            id: r.get(0)?,
            tipo_id: if completa { Some(r.get(1)?) } else { None },
            tipo_nome: if completa { r.get(2)? } else { "Ausência".into() },
            // Quem não vê a classe enxerga uma ausência genérica.
            efeito: if completa { efeito } else { EfeitoOcorrencia::Afastamento },
            completa,
            inicio: r.get(5)?,
            fim: r.get(6)?,
            observacao: if completa { r.get(7)? } else { None },
            versao: r.get(8)?,
            ferias: (completa && tem_ferias)
                .then(|| -> rusqlite::Result<DadosFerias> {
                    Ok(DadosFerias {
                        aquisitivo_inicio: r.get(9)?,
                        aquisitivo_fim: r.get(10)?,
                        dias: r.get(11)?,
                        abono_pecuniario: r.get(12)?,
                    })
                })
                .transpose()?,
        });
    }
    Ok(saida)
}

struct OcorrenciaValida {
    tipo: OcorrenciaTipoVista,
    inicio: String,
    fim: Option<String>,
    observacao: Option<String>,
    ferias: Option<DadosFerias>,
}

fn validar(
    conn: &Connection,
    vinculo_id: &str,
    d: &DadosOcorrencia,
    vis: Visibilidade,
) -> Result<OcorrenciaValida, Erro> {
    let tipo = tipo(conn, &d.tipo_id).map_err(|e| match e {
        Erro::NaoEncontrado => Erro::Invalido("tipo de ocorrência inexistente".into()),
        e => e,
    })?;
    if !vis.ve(tipo.classe_sensibilidade) {
        return Err(Erro::Proibido);
    }
    efeito_aceito(tipo.efeito)?;
    let inicio = data_obrigatoria(&d.inicio, "início")?;
    let fim = data_opcional(d.fim.as_deref(), "fim")?;
    if fim.is_some_and(|f| f < inicio) {
        return Err(Erro::Invalido("o fim não pode ser antes do início".into()));
    }
    let ferias = tipo.efeito == EfeitoOcorrencia::Ferias;
    if ferias && fim.is_none() {
        return Err(Erro::Invalido("informe o último dia das férias".into()));
    }
    if !ferias && d.ferias.is_some() {
        return Err(Erro::Invalido("dados de férias só em ocorrência de férias".into()));
    }
    // Dentro do vínculo.
    let (v_inicio, v_fim): (Option<String>, Option<String>) = conn
        .query_row("SELECT inicio, encerramento FROM vinculo WHERE id = ?1", [vinculo_id], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .optional()?
        .ok_or(Erro::NaoEncontrado)?;
    if v_inicio.as_deref().is_some_and(|vi| formatar_data(inicio).as_str() < vi) {
        return Err(Erro::Invalido("a ocorrência começa antes da admissão".into()));
    }
    if let Some(vf) = v_fim.as_deref() {
        let fim_ou_inicio = formatar_data(fim.unwrap_or(inicio));
        if fim_ou_inicio.as_str() > vf {
            return Err(Erro::Invalido("a ocorrência passa do desligamento".into()));
        }
    }
    let ferias_dados = match (&d.ferias, ferias) {
        (Some(f), true) => {
            let ai = data_opcional(f.aquisitivo_inicio.as_deref(), "início do período aquisitivo")?;
            let af = data_opcional(f.aquisitivo_fim.as_deref(), "fim do período aquisitivo")?;
            if let (Some(a), Some(b)) = (ai, af)
                && b < a
            {
                return Err(Erro::Invalido("o período aquisitivo termina antes de começar".into()));
            }
            if f.dias.is_some_and(|x| !(1..=366).contains(&x)) {
                return Err(Erro::Invalido("dias de férias inválidos".into()));
            }
            Some(DadosFerias {
                aquisitivo_inicio: ai.map(formatar_data),
                aquisitivo_fim: af.map(formatar_data),
                dias: f.dias,
                abono_pecuniario: f.abono_pecuniario,
            })
        }
        (None, true) => Some(DadosFerias::default()),
        _ => None,
    };
    Ok(OcorrenciaValida {
        tipo,
        inicio: formatar_data(inicio),
        fim: fim.map(formatar_data),
        observacao: opcional(d.observacao.as_deref(), 500, "observação")?,
        ferias: ferias_dados,
    })
}

fn resumo(pessoa_id: &str, vinculo_id: &str, o: &OcorrenciaValida) -> Value {
    let periodo = match o.fim.as_deref() {
        Some(f) if f == o.inicio => format!("em {}", data_br(&o.inicio)),
        Some(f) => format!("de {} a {}", data_br(&o.inicio), data_br(f)),
        None => format!("desde {}", data_br(&o.inicio)),
    };
    json!({
        "pessoa_id": pessoa_id,
        "vinculo_id": vinculo_id,
        "classe": o.tipo.classe_sensibilidade.como_str(),
        "resumo": format!("{} {periodo}", o.tipo.nome),
        "tipo_id": o.tipo.id, "inicio": o.inicio, "fim": o.fim, "observacao": o.observacao, "ferias": o.ferias,
    })
}

fn data_br(s: &str) -> String {
    ler_data(s).map(br).unwrap_or_else(|_| s.to_string())
}

fn gravar_ferias(tx: &Transaction<'_>, id: &str, f: Option<&DadosFerias>) -> Result<(), Erro> {
    tx.execute("DELETE FROM ocorrencia_ferias WHERE ocorrencia_id = ?1", [id])?;
    if let Some(f) = f {
        tx.execute(
            "INSERT INTO ocorrencia_ferias (ocorrencia_id, aquisitivo_inicio, aquisitivo_fim, dias, abono_pecuniario)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, f.aquisitivo_inicio, f.aquisitivo_fim, f.dias, f.abono_pecuniario],
        )?;
    }
    Ok(())
}

pub fn criar(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vis: Visibilidade,
    vinculo_id: &str,
    d: &DadosOcorrencia,
) -> Result<IdCriado, Erro> {
    let pessoa_id = pessoas::pessoa_do_vinculo(tx, vinculo_id)?;
    let o = validar(tx, vinculo_id, d, vis)?;
    let id = relogio::novo_id();
    tx.execute(
        "INSERT INTO ocorrencia (id, vinculo_id, tipo_id, inicio, fim, observacao, registrado_em, registrado_por)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![id, vinculo_id, o.tipo.id, o.inicio, o.fim, o.observacao, relogio::agora(), usuario_id],
    )?;
    gravar_ferias(tx, &id, o.ferias.as_ref())?;
    auditar(tx, "criacao", "ocorrencia", &id, usuario_id, None, Some(resumo(&pessoa_id, vinculo_id, &o)))?;
    Ok(IdCriado { id })
}

/// Vínculo, versão e o registro atual (para a auditoria e a permissão).
fn atual(conn: &Connection, id: &str) -> Result<(String, i64, OcorrenciaValida), Erro> {
    let (vinculo_id, versao, tipo_id, inicio, fim, observacao): (
        String,
        i64,
        String,
        String,
        Option<String>,
        Option<String>,
    ) = conn
        .query_row(
            "SELECT vinculo_id, versao, tipo_id, inicio, fim, observacao FROM ocorrencia
             WHERE id = ?1 AND excluida_em IS NULL",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )
        .optional()?
        .ok_or(Erro::NaoEncontrado)?;
    let ferias = conn
        .query_row(
            "SELECT aquisitivo_inicio, aquisitivo_fim, dias, abono_pecuniario FROM ocorrencia_ferias WHERE ocorrencia_id = ?1",
            [id],
            |r| Ok(DadosFerias { aquisitivo_inicio: r.get(0)?, aquisitivo_fim: r.get(1)?, dias: r.get(2)?, abono_pecuniario: r.get(3)? }),
        )
        .optional()?;
    Ok((
        vinculo_id,
        versao,
        OcorrenciaValida { tipo: tipo(conn, &tipo_id)?, inicio, fim, observacao, ferias },
    ))
}

pub fn alterar(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vis: Visibilidade,
    id: &str,
    d: &DadosOcorrencia,
) -> Result<String, Erro> {
    let (vinculo_id, versao, antes) = atual(tx, id)?;
    if !vis.ve(antes.tipo.classe_sensibilidade) {
        return Err(Erro::Proibido);
    }
    conferir_versao(d.versao, versao)?;
    let pessoa_id = pessoas::pessoa_do_vinculo(tx, &vinculo_id)?;
    let o = validar(tx, &vinculo_id, d, vis)?;
    tx.execute(
        "UPDATE ocorrencia SET tipo_id = ?2, inicio = ?3, fim = ?4, observacao = ?5, versao = versao + 1 WHERE id = ?1",
        params![id, o.tipo.id, o.inicio, o.fim, o.observacao],
    )?;
    gravar_ferias(tx, id, o.ferias.as_ref())?;
    auditar(
        tx,
        "correcao",
        "ocorrencia",
        id,
        usuario_id,
        Some(resumo(&pessoa_id, &vinculo_id, &antes)),
        Some(resumo(&pessoa_id, &vinculo_id, &o)),
    )?;
    Ok(pessoa_id)
}

/// Exclusão lógica: a linha fica (com `excluida_em`) para a auditoria.
pub fn excluir(tx: &Transaction<'_>, usuario_id: &str, vis: Visibilidade, id: &str) -> Result<String, Erro> {
    let (vinculo_id, _, antes) = atual(tx, id)?;
    if !vis.ve(antes.tipo.classe_sensibilidade) {
        return Err(Erro::Proibido);
    }
    let pessoa_id = pessoas::pessoa_do_vinculo(tx, &vinculo_id)?;
    tx.execute(
        "UPDATE ocorrencia SET excluida_em = ?2, versao = versao + 1 WHERE id = ?1",
        params![id, relogio::agora()],
    )?;
    auditar(
        tx,
        "exclusao_logica",
        "ocorrencia",
        id,
        usuario_id,
        Some(resumo(&pessoa_id, &vinculo_id, &antes)),
        None,
    )?;
    Ok(pessoa_id)
}
