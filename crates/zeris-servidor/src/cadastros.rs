//! Cadastros da instituição: cargos (com salário por vigência) e equipes de plantão (com âncora
//! de paridade e líder, ambos por vigência). Escrita só para a Direção (verificada nas rotas).

use rusqlite::types::Value as Sql;
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::json;
use zeris_dominio::{Papel, formatar_data, ler_data};

use crate::auditoria::{self, Registro};
use crate::erro::Erro;
use crate::pessoas::{ComoAlterar, Turno, Visibilidade, turno_de};
use crate::relogio;
use crate::vigencias::{self, Limite, Pedido, Serie, inteiro, texto};

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct LinhaSalarioCargo {
    pub id: String,
    pub inicio: String,
    pub fim: Option<String>,
    pub valor_centavos: i64,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct CargoVista {
    pub id: String,
    pub nome: String,
    /// Padrões herdados pelo vínculo na criação (não mudam vínculos existentes).
    pub padroes: PadroesCargo,
    /// Código CBO (6 dígitos), opcional.
    pub cbo: Option<String>,
    pub ativo: bool,
    /// Salário vigente hoje. `null` sem tabela ou para quem não vê remuneração.
    pub salario_centavos: Option<i64>,
    /// Tabela por vigência, inclusive reajustes agendados. Vazia para quem não vê remuneração.
    pub salarios: Vec<LinhaSalarioCargo>,
    pub versao_salarios: String,
    /// Vínculos com este cargo (em qualquer data).
    pub em_uso: i64,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct LinhaAncora {
    pub id: String,
    pub inicio: String,
    pub fim: Option<String>,
    /// Paridade = (data − âncora) mod 2.
    pub data_ancora: String,
}

/// Líder ou supervisora da equipe num período.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct LinhaLider {
    pub id: String,
    pub inicio: String,
    /// Exclusivo (`null` = vigente).
    pub fim: Option<String>,
    pub pessoa_id: String,
    pub nome: String,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct RefLider {
    pub pessoa_id: String,
    pub nome: String,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct EquipeVista {
    pub id: String,
    /// Estável (ex.: PL1D).
    pub codigo: String,
    pub nome: Option<String>,
    pub turno: Turno,
    /// `HH:MM`. No noturno, o fim é no dia seguinte.
    pub hora_inicio: String,
    pub hora_fim: String,
    pub ciclo: String,
    pub ativa: bool,
    /// Âncora vigente hoje.
    pub ancora: Option<String>,
    pub ancoras: Vec<LinhaAncora>,
    pub versao_ancoras: String,
    /// Líder vigente hoje (`null` = equipe sem líder).
    pub lider: Option<RefLider>,
    /// Histórico de líderes, inclusive o agendado. Buracos são períodos sem líder.
    pub lideres: Vec<LinhaLider>,
    pub versao_lideres: String,
    /// Vínculos com escala nesta equipe (em qualquer data).
    pub em_uso: i64,
}

/// Turno coerente com o horário: noturno atravessa a meia-noite (início ≥ fim); diurno não.
fn conferir_turno(turno: Turno, inicio: &str, fim: &str) -> Result<(), Erro> {
    match (turno, inicio >= fim) {
        (Turno::N, false) => Err(Erro::Invalido(format!(
            "turno noturno precisa atravessar a meia-noite ({inicio}–{fim} termina no mesmo dia): use diurno ou ajuste os horários"
        ))),
        (Turno::D, true) => Err(Erro::Invalido(format!(
            "turno diurno não atravessa a meia-noite ({inicio}–{fim} termina no dia seguinte): use noturno ou ajuste os horários"
        ))),
        _ => Ok(()),
    }
}

fn conferir_hora(h: &str) -> Result<String, Erro> {
    let h = h.trim();
    let ok = h.len() == 5
        && h.as_bytes()[2] == b':'
        && h[..2].parse::<u8>().is_ok_and(|x| x < 24)
        && h[3..].parse::<u8>().is_ok_and(|x| x < 60);
    if ok { Ok(h.to_string()) } else { Err(Erro::Invalido("hora inválida (use HH:MM)".into())) }
}

fn nome_cargo(nome: &str) -> Result<String, Erro> {
    let n = nome.trim();
    if n.is_empty() || n.chars().count() > 80 {
        return Err(Erro::Invalido("o nome do cargo precisa ter de 1 a 80 caracteres".into()));
    }
    Ok(n.to_string())
}

fn codigo_equipe(codigo: &str) -> Result<String, Erro> {
    let c = codigo.trim().to_uppercase();
    if c.is_empty() || c.chars().count() > 16 || !c.chars().all(|x| x.is_ascii_alphanumeric() || x == '-') {
        return Err(Erro::Invalido(
            "o código do plantão precisa ter de 1 a 16 letras, números ou hífen".into(),
        ));
    }
    Ok(c)
}

// ---------- cargos ----------

pub fn listar_cargos(conn: &Connection, papel: Papel) -> Result<Vec<CargoVista>, Erro> {
    let vis = Visibilidade::de(papel);
    let hoje = relogio::hoje();
    let mut stmt = conn.prepare_cached(
        "SELECT c.id, c.nome, c.ativo, (SELECT count(DISTINCT vinculo_id) FROM vinculo_cargo WHERE cargo_id = c.id),
                c.cbo
         FROM cargo c ORDER BY c.ordem IS NULL, c.ordem, c.nome COLLATE NOCASE",
    )?;
    type Bruto = (String, String, bool, i64, Option<String>);
    let brutos: Vec<Bruto> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
        .collect::<Result<_, _>>()?;
    let mut saida = Vec::with_capacity(brutos.len());
    for (id, nome, ativo, em_uso, cbo) in brutos {
        let linhas = vigencias::carregar(conn, Serie::CargoSalario, &id)?;
        let (salario_centavos, salarios) = if vis.remuneracao {
            (
                vigencias::vigente(&linhas, hoje).and_then(|l| inteiro(&l.valor, 0)),
                linhas
                    .iter()
                    .map(|l| LinhaSalarioCargo {
                        id: l.id.clone().unwrap_or_default(),
                        inicio: formatar_data(l.vigencia.inicio),
                        fim: l.vigencia.fim.map(formatar_data),
                        valor_centavos: inteiro(&l.valor, 0).unwrap_or(0),
                    })
                    .collect(),
            )
        } else {
            (None, Vec::new())
        };
        saida.push(CargoVista {
            padroes: padroes_cargo(conn, &id)?,
            versao_salarios: vigencias::versao(&linhas),
            id,
            nome,
            cbo,
            ativo,
            salario_centavos,
            salarios,
            em_uso,
        });
    }
    Ok(saida)
}

pub fn cargo(conn: &Connection, papel: Papel, id: &str) -> Result<CargoVista, Erro> {
    listar_cargos(conn, papel)?.into_iter().find(|c| c.id == id).ok_or(Erro::NaoEncontrado)
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct NovoCargo {
    pub nome: String,
    /// Código CBO (6 dígitos), opcional.
    #[serde(default)]
    pub cbo: Option<String>,
    /// Salário inicial do cargo (opcional).
    #[serde(default)]
    pub salario_centavos: Option<i64>,
    /// Obrigatório com o salário.
    #[serde(default)]
    pub a_partir_de: Option<String>,
    #[serde(default)]
    pub padroes: PadroesCargo,
}

/// Carga horária do cargo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, utoipa::ToSchema)]
pub struct CargaHoraria {
    /// Minutos (44 h = 2640).
    pub minutos: i64,
    pub unidade: UnidadeCarga,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum UnidadeCarga {
    Semanal,
    Mensal,
}

/// Padrões do cargo (todos opcionais). Só registro: nada é calculado com eles.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize, utoipa::ToSchema)]
pub struct PadroesCargo {
    /// Código curto da casa ("00", "13"), único.
    #[serde(default)]
    pub codigo: Option<String>,
    /// Ordem na lista (menor antes; sem ordem vai por último, por nome).
    #[serde(default)]
    pub ordem: Option<i64>,
    /// Sugerido ao criar o vínculo (a tela preenche; o pedido sempre manda o tipo).
    #[serde(default)]
    pub vinculo_padrao: Option<zeris_dominio::TipoVinculo>,
    /// Herdado como tipo de escala quando o vínculo é criado sem escala.
    #[serde(default)]
    pub regime: Option<crate::pessoas::TipoEscala>,
    /// Texto livre ("Segunda a Sexta", "Primeira quinta do mês").
    #[serde(default)]
    pub dias_trabalho: Option<String>,
    /// `HH:MM`.
    #[serde(default)]
    pub hora_inicio: Option<String>,
    #[serde(default)]
    pub hora_fim: Option<String>,
    #[serde(default)]
    pub carga_horaria: Option<CargaHoraria>,
    #[serde(default)]
    pub observacao: Option<String>,
    /// Herdado pelo vínculo criado sem departamento (D35).
    #[serde(default)]
    pub departamento_padrao_id: Option<String>,
    /// O extra interno de quem tem este cargo sai no holerite, com valor pela regra
    /// `extra_holerite_v1` (D36). Sem a marca, o extra no holerite fica "a definir".
    #[serde(default)]
    pub extra_em_holerite: bool,
}

fn hora_valida(h: Option<&str>, rotulo: &str) -> Result<Option<String>, Erro> {
    let Some(h) = h.map(str::trim).filter(|h| !h.is_empty()) else { return Ok(None) };
    conferir_hora(h).map(Some).map_err(|_| Erro::Invalido(format!("{rotulo}: use HH:MM")))
}

/// Normaliza e confere os padrões; `exceto` é o próprio cargo (código único).
fn validar_padroes(conn: &Connection, p: &PadroesCargo, exceto: Option<&str>) -> Result<PadroesCargo, Erro> {
    let texto = |t: Option<&str>, max: usize, rotulo: &str| -> Result<Option<String>, Erro> {
        let t = t.map(str::trim).filter(|t| !t.is_empty());
        match t {
            Some(t) if t.chars().count() > max => {
                Err(Erro::Invalido(format!("{rotulo}: no máximo {max} caracteres")))
            }
            t => Ok(t.map(str::to_string)),
        }
    };
    let codigo = texto(p.codigo.as_deref(), 10, "código")?;
    if let Some(c) = &codigo {
        let dono: Option<String> = conn
            .query_row("SELECT id FROM cargo WHERE codigo = ?1 COLLATE NOCASE", [c], |r| r.get(0))
            .optional()?;
        if dono.is_some_and(|d| Some(d.as_str()) != exceto) {
            return Err(Erro::ConflitoCodigo {
                codigo: "codigo_existente",
                mensagem: "já existe um cargo com este código".into(),
            });
        }
    }
    if p.ordem.is_some_and(|o| !(0..=9999).contains(&o)) {
        return Err(Erro::Invalido("ordem: de 0 a 9999".into()));
    }
    if let Some(c) = p.carga_horaria
        && !(1..=44_640).contains(&c.minutos)
    {
        return Err(Erro::Invalido("carga horária inválida".into()));
    }
    let departamento_padrao_id = p.departamento_padrao_id.as_deref().map(str::trim).filter(|d| !d.is_empty());
    if let Some(d) = departamento_padrao_id {
        let ativo: Option<bool> =
            conn.query_row("SELECT ativo FROM departamento WHERE id = ?1", [d], |r| r.get(0)).optional()?;
        // Um departamento desativado depois continua aceito no cargo que já o tinha.
        let ja_era = match exceto {
            Some(c) => conn
                .query_row(
                    "SELECT 1 FROM cargo WHERE id = ?1 AND departamento_padrao_id = ?2",
                    [c, d],
                    |_| Ok(()),
                )
                .optional()?
                .is_some(),
            None => false,
        };
        match ativo {
            None => return Err(Erro::Invalido("departamento padrão inexistente".into())),
            Some(false) if !ja_era => return Err(Erro::Invalido("departamento padrão desativado".into())),
            _ => {}
        }
    }
    Ok(PadroesCargo {
        extra_em_holerite: p.extra_em_holerite,
        departamento_padrao_id: departamento_padrao_id.map(str::to_string),
        codigo,
        ordem: p.ordem,
        vinculo_padrao: p.vinculo_padrao,
        regime: p.regime,
        dias_trabalho: texto(p.dias_trabalho.as_deref(), 120, "dias de trabalho")?,
        hora_inicio: hora_valida(p.hora_inicio.as_deref(), "hora de início")?,
        hora_fim: hora_valida(p.hora_fim.as_deref(), "hora de fim")?,
        carga_horaria: p.carga_horaria,
        observacao: texto(p.observacao.as_deref(), 500, "observação")?,
    })
}

fn gravar_padroes(tx: &Transaction<'_>, id: &str, p: &PadroesCargo) -> Result<(), Erro> {
    tx.execute(
        "UPDATE cargo SET codigo = ?2, ordem = ?3, vinculo_padrao = ?4, regime = ?5, dias_trabalho = ?6,
                hora_inicio = ?7, hora_fim = ?8, carga_minutos = ?9, carga_unidade = ?10, observacao = ?11,
                departamento_padrao_id = ?12, extra_em_holerite = ?13
         WHERE id = ?1",
        params![
            id,
            p.codigo,
            p.ordem,
            p.vinculo_padrao.map(|t| t.como_str()),
            p.regime.map(crate::pessoas::TipoEscala::como_str),
            p.dias_trabalho,
            p.hora_inicio,
            p.hora_fim,
            p.carga_horaria.map(|c| c.minutos),
            p.carga_horaria.map(|c| match c.unidade {
                UnidadeCarga::Semanal => "semanal",
                UnidadeCarga::Mensal => "mensal",
            }),
            p.observacao,
            p.departamento_padrao_id,
            p.extra_em_holerite
        ],
    )?;
    Ok(())
}

fn de_json<T: serde::de::DeserializeOwned>(s: Option<String>) -> Option<T> {
    s.and_then(|s| serde_json::from_value(serde_json::Value::String(s)).ok())
}

pub fn padroes_cargo(conn: &Connection, id: &str) -> Result<PadroesCargo, Erro> {
    type Bruto = (
        Option<String>,
        Option<i64>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<i64>,
        Option<String>,
        Option<String>,
        Option<String>,
        bool,
    );
    let b: Bruto = conn.query_row(
        "SELECT codigo, ordem, vinculo_padrao, regime, dias_trabalho, hora_inicio, hora_fim, carga_minutos,
                carga_unidade, observacao, departamento_padrao_id, extra_em_holerite FROM cargo WHERE id = ?1",
        [id],
        |r| {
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
                r.get(10)?,
                r.get(11)?,
            ))
        },
    )?;
    Ok(PadroesCargo {
        extra_em_holerite: b.11,
        departamento_padrao_id: b.10,
        codigo: b.0,
        ordem: b.1,
        vinculo_padrao: de_json(b.2),
        regime: de_json(b.3),
        dias_trabalho: b.4,
        hora_inicio: b.5,
        hora_fim: b.6,
        carga_horaria: match (b.7, b.8.as_deref()) {
            (Some(minutos), Some("mensal")) => Some(CargaHoraria { minutos, unidade: UnidadeCarga::Mensal }),
            (Some(minutos), Some(_)) => Some(CargaHoraria { minutos, unidade: UnidadeCarga::Semanal }),
            _ => None,
        },
        observacao: b.9,
    })
}

fn conferir_nome_cargo_livre(conn: &Connection, nome: &str, exceto: Option<&str>) -> Result<(), Erro> {
    let dono: Option<String> = conn
        .query_row("SELECT id FROM cargo WHERE nome = ?1 COLLATE NOCASE", [nome], |r| r.get(0))
        .optional()?;
    match dono {
        Some(d) if Some(d.as_str()) != exceto => Err(Erro::ConflitoCodigo {
            codigo: "cargo_existente",
            mensagem: "já existe um cargo com este nome".into(),
        }),
        _ => Ok(()),
    }
}

pub fn criar_cargo(tx: &Transaction<'_>, usuario_id: &str, n: &NovoCargo) -> Result<String, Erro> {
    let nome = nome_cargo(&n.nome)?;
    conferir_nome_cargo_livre(tx, &nome, None)?;
    let cbo = n.cbo.as_deref().map(validar_cbo).transpose()?.flatten();
    let padroes = validar_padroes(tx, &n.padroes, None)?;
    let id = relogio::novo_id();
    let agora = relogio::agora();
    tx.execute(
        "INSERT INTO cargo (id, nome, cbo, criado_em, atualizado_em) VALUES (?1, ?2, ?3, ?4, ?4)",
        params![id, nome, cbo, agora],
    )?;
    gravar_padroes(tx, &id, &padroes)?;
    let inicio = match (n.salario_centavos, n.a_partir_de.as_deref()) {
        (Some(v), Some(d)) => {
            if v < 0 {
                return Err(Erro::Invalido("o salário não pode ser negativo".into()));
            }
            let d = ler_data(d).map_err(|_| Erro::Invalido("a partir de: data inválida".into()))?;
            vigencias::abrir(tx, Serie::CargoSalario, &id, d, vec![Sql::Integer(v)])?;
            Some(formatar_data(d))
        }
        (Some(_), None) => return Err(Erro::Invalido("informe a partir de quando vale o salário".into())),
        _ => None,
    };
    auditoria::registrar(
        tx,
        Registro {
            acao: "criacao",
            entidade: "cargo",
            entidade_id: &id,
            usuario_id: Some(usuario_id),
            depois: Some(
                json!({ "nome": nome, "cbo": cbo, "salario_centavos": n.salario_centavos, "a_partir_de": inicio,
                        "padroes": padroes }),
            ),
            origem: "ui",
            ..Default::default()
        },
    )?;
    Ok(id)
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, utoipa::ToSchema)]
pub struct AlteracaoCargo {
    #[serde(default)]
    pub nome: Option<String>,
    /// `false` esconde o cargo das escolhas novas; quem já o tem continua com ele.
    #[serde(default)]
    pub ativo: Option<bool>,
    /// Texto vazio apaga.
    #[serde(default)]
    pub cbo: Option<String>,
    /// Presente = substitui todos os padrões (campo ausente dentro dele = vazio).
    #[serde(default)]
    pub padroes: Option<PadroesCargo>,
}

/// CBO: 6 dígitos (pontuação e traço ignorados). Vazio = sem CBO.
fn validar_cbo(t: &str) -> Result<Option<String>, Erro> {
    let d: String = t.chars().filter(|c| !matches!(c, '-' | '.' | ' ')).collect();
    if d.is_empty() {
        return Ok(None);
    }
    if d.len() != 6 || !d.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Erro::Invalido("CBO inválido (6 dígitos)".into()));
    }
    Ok(Some(d))
}

pub fn alterar_cargo(
    tx: &Transaction<'_>,
    usuario_id: &str,
    id: &str,
    a: &AlteracaoCargo,
) -> Result<(), Erro> {
    let (nome_antes, ativo_antes, cbo_antes): (String, bool, Option<String>) = tx
        .query_row("SELECT nome, ativo, cbo FROM cargo WHERE id = ?1", [id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .optional()?
        .ok_or(Erro::NaoEncontrado)?;
    let cbo = match a.cbo.as_deref() {
        Some(t) => validar_cbo(t)?,
        None => cbo_antes.clone(),
    };
    let nome = a.nome.as_deref().map(nome_cargo).transpose()?.unwrap_or_else(|| nome_antes.clone());
    if nome != nome_antes {
        conferir_nome_cargo_livre(tx, &nome, Some(id))?;
    }
    let ativo = a.ativo.unwrap_or(ativo_antes);
    let padroes_antes = padroes_cargo(tx, id)?;
    let padroes = match &a.padroes {
        Some(p) => validar_padroes(tx, p, Some(id))?,
        None => padroes_antes.clone(),
    };
    if nome == nome_antes && ativo == ativo_antes && cbo == cbo_antes && padroes == padroes_antes {
        return Ok(());
    }
    gravar_padroes(tx, id, &padroes)?;
    tx.execute(
        "UPDATE cargo SET nome = ?2, ativo = ?3, cbo = ?4, atualizado_em = ?5 WHERE id = ?1",
        params![id, nome, ativo, cbo, relogio::agora()],
    )?;
    auditoria::registrar(
        tx,
        Registro {
            acao: "mudanca",
            entidade: "cargo",
            entidade_id: id,
            usuario_id: Some(usuario_id),
            antes: Some(
                json!({ "nome": nome_antes, "ativo": ativo_antes, "cbo": cbo_antes, "padroes": padroes_antes }),
            ),
            depois: Some(json!({ "nome": nome, "ativo": ativo, "cbo": cbo, "padroes": padroes })),
            origem: "ui",
            ..Default::default()
        },
    )?;
    Ok(())
}

/// Reajuste (mudança) ou correção da tabela de salário do cargo. `valor: None` = sem salário
/// a partir da data.
pub fn alterar_salario_cargo(
    tx: &Transaction<'_>,
    usuario_id: &str,
    cargo_id: &str,
    valor: Option<i64>,
    como: ComoAlterar<'_>,
) -> Result<(), Erro> {
    tx.query_row("SELECT 1 FROM cargo WHERE id = ?1", [cargo_id], |_| Ok(()))
        .optional()?
        .ok_or(Erro::NaoEncontrado)?;
    if valor.is_some_and(|v| v < 0) {
        return Err(Erro::Invalido("o salário não pode ser negativo".into()));
    }
    let alteracao = como.alteracao(valor.map(|v| vec![Sql::Integer(v)]))?;
    vigencias::alterar(
        tx,
        Pedido {
            serie: Serie::CargoSalario,
            dono_id: cargo_id,
            alteracao,
            limite: Limite::Livre,
            motivo: como.motivo,
            versao_vista: como.versao_vista,
            usuario_id,
            origem: "ui",
        },
    )?;
    Ok(())
}

// ---------- equipes ----------

pub fn listar_equipes(conn: &Connection) -> Result<Vec<EquipeVista>, Erro> {
    let hoje = relogio::hoje();
    let mut stmt = conn.prepare_cached(
        "SELECT e.id, e.codigo, e.nome, e.turno, e.hora_inicio, e.hora_fim, e.ciclo, e.ativa,
                (SELECT count(DISTINCT vinculo_id) FROM vinculo_escala WHERE equipe_id = e.id)
         FROM equipe e ORDER BY e.codigo",
    )?;
    type Bruto = (String, String, Option<String>, String, String, String, String, bool, i64);
    let brutos: Vec<Bruto> = stmt
        .query_map([], |r| {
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
    let mut saida = Vec::with_capacity(brutos.len());
    for (id, codigo, nome, turno, hora_inicio, hora_fim, ciclo, ativa, em_uso) in brutos {
        let linhas = vigencias::carregar(conn, Serie::EquipeAncora, &id)?;
        let lideres_bd = vigencias::carregar(conn, Serie::EquipeLider, &id)?;
        let mut lideres = Vec::with_capacity(lideres_bd.len());
        for l in &lideres_bd {
            let pessoa_id = texto(&l.valor, 0).unwrap_or_default();
            lideres.push(LinhaLider {
                id: l.id.clone().unwrap_or_default(),
                inicio: formatar_data(l.vigencia.inicio),
                fim: l.vigencia.fim.map(formatar_data),
                nome: nome_pessoa(conn, &pessoa_id)?,
                pessoa_id,
            });
        }
        let lider = vigencias::vigente(&lideres_bd, hoje).and_then(|l| texto(&l.valor, 0));
        let lider = lider
            .map(|p| Ok::<_, Erro>(RefLider { nome: nome_pessoa(conn, &p)?, pessoa_id: p }))
            .transpose()?;
        saida.push(EquipeVista {
            versao_lideres: vigencias::versao(&lideres_bd),
            lider,
            lideres,
            ancora: vigencias::vigente(&linhas, hoje).and_then(|l| texto(&l.valor, 0)),
            ancoras: linhas
                .iter()
                .map(|l| LinhaAncora {
                    id: l.id.clone().unwrap_or_default(),
                    inicio: formatar_data(l.vigencia.inicio),
                    fim: l.vigencia.fim.map(formatar_data),
                    data_ancora: texto(&l.valor, 0).unwrap_or_default(),
                })
                .collect(),
            versao_ancoras: vigencias::versao(&linhas),
            id,
            codigo,
            nome,
            turno: turno_de(&turno),
            hora_inicio,
            hora_fim,
            ciclo,
            ativa,
            em_uso,
        });
    }
    Ok(saida)
}

pub fn equipe(conn: &Connection, id: &str) -> Result<EquipeVista, Erro> {
    listar_equipes(conn)?.into_iter().find(|e| e.id == id).ok_or(Erro::NaoEncontrado)
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct NovaEquipe {
    pub codigo: String,
    #[serde(default)]
    pub nome: Option<String>,
    pub turno: Turno,
    pub hora_inicio: String,
    pub hora_fim: String,
    /// Um dia de plantão da equipe (define a paridade).
    pub ancora: String,
    /// Desde quando a âncora vale. Sem ele, vale desde a própria âncora.
    #[serde(default)]
    pub vigente_desde: Option<String>,
}

fn conferir_codigo_livre(conn: &Connection, codigo: &str, exceto: Option<&str>) -> Result<(), Erro> {
    let dono: Option<String> = conn
        .query_row("SELECT id FROM equipe WHERE codigo = ?1 COLLATE NOCASE", [codigo], |r| r.get(0))
        .optional()?;
    match dono {
        Some(d) if Some(d.as_str()) != exceto => Err(Erro::ConflitoCodigo {
            codigo: "equipe_existente",
            mensagem: "já existe um plantão com este código".into(),
        }),
        _ => Ok(()),
    }
}

pub fn criar_equipe(tx: &Transaction<'_>, usuario_id: &str, n: &NovaEquipe) -> Result<String, Erro> {
    let codigo = codigo_equipe(&n.codigo)?;
    conferir_codigo_livre(tx, &codigo, None)?;
    let (hora_inicio, hora_fim) = (conferir_hora(&n.hora_inicio)?, conferir_hora(&n.hora_fim)?);
    conferir_turno(n.turno, &hora_inicio, &hora_fim)?;
    let ancora = ler_data(&n.ancora).map_err(|_| Erro::Invalido("âncora: data inválida".into()))?;
    let desde = match n.vigente_desde.as_deref() {
        Some(d) => ler_data(d).map_err(|_| Erro::Invalido("vigente desde: data inválida".into()))?,
        None => ancora,
    };
    let nome = n.nome.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    let id = relogio::novo_id();
    let agora = relogio::agora();
    tx.execute(
        "INSERT INTO equipe (id, codigo, nome, turno, hora_inicio, hora_fim, criado_em, atualizado_em)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
        params![id, codigo, nome, n.turno.como_str(), hora_inicio, hora_fim, agora],
    )?;
    vigencias::abrir(tx, Serie::EquipeAncora, &id, desde, vec![Sql::Text(formatar_data(ancora))])?;
    auditoria::registrar(
        tx,
        Registro {
            acao: "criacao",
            entidade: "equipe",
            entidade_id: &id,
            usuario_id: Some(usuario_id),
            depois: Some(json!({
                "codigo": codigo, "nome": nome, "turno": n.turno.como_str(), "hora_inicio": hora_inicio,
                "hora_fim": hora_fim, "ancora": formatar_data(ancora), "vigente_desde": formatar_data(desde),
            })),
            origem: "ui",
            ..Default::default()
        },
    )?;
    Ok(id)
}

/// Correção do cadastro da equipe. Turno e horários precisam ser coerentes entre si; mudar o
/// turno vale para todas as datas (o "Agora" e a escala leem a definição atual).
#[derive(Debug, Clone, Default, Deserialize, Serialize, utoipa::ToSchema)]
pub struct AlteracaoEquipe {
    #[serde(default)]
    pub codigo: Option<String>,
    #[serde(default)]
    pub turno: Option<Turno>,
    #[serde(default)]
    pub nome: Option<String>,
    #[serde(default)]
    pub hora_inicio: Option<String>,
    #[serde(default)]
    pub hora_fim: Option<String>,
    #[serde(default)]
    pub ativa: Option<bool>,
}

pub fn alterar_equipe(
    tx: &Transaction<'_>,
    usuario_id: &str,
    id: &str,
    a: &AlteracaoEquipe,
) -> Result<(), Erro> {
    type Linha = (String, Option<String>, String, String, bool, String);
    let antes: Linha = tx
        .query_row(
            "SELECT codigo, nome, hora_inicio, hora_fim, ativa, turno FROM equipe WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )
        .optional()?
        .ok_or(Erro::NaoEncontrado)?;
    let codigo = a.codigo.as_deref().map(codigo_equipe).transpose()?.unwrap_or_else(|| antes.0.clone());
    if codigo != antes.0 {
        conferir_codigo_livre(tx, &codigo, Some(id))?;
    }
    let nome = match &a.nome {
        Some(n) => Some(n.trim().to_string()).filter(|s| !s.is_empty()),
        None => antes.1.clone(),
    };
    let hora_inicio =
        a.hora_inicio.as_deref().map(conferir_hora).transpose()?.unwrap_or_else(|| antes.2.clone());
    let hora_fim = a.hora_fim.as_deref().map(conferir_hora).transpose()?.unwrap_or_else(|| antes.3.clone());
    let ativa = a.ativa.unwrap_or(antes.4);
    let turno = a.turno.unwrap_or_else(|| turno_de(&antes.5));
    let depois: Linha = (codigo, nome, hora_inicio, hora_fim, ativa, turno.como_str().to_string());
    if depois == antes {
        return Ok(());
    }
    // Só confere quando turno ou horário mudam: um cadastro antigo incoerente ainda aceita outras edições.
    if (&depois.2, &depois.3, &depois.5) != (&antes.2, &antes.3, &antes.5) {
        conferir_turno(turno, &depois.2, &depois.3)?;
    }
    tx.execute(
        "UPDATE equipe SET codigo = ?2, nome = ?3, hora_inicio = ?4, hora_fim = ?5, ativa = ?6, turno = ?8,
                atualizado_em = ?7
         WHERE id = ?1",
        params![id, depois.0, depois.1, depois.2, depois.3, depois.4, relogio::agora(), depois.5],
    )?;
    let js = |l: &Linha| json!({ "codigo": l.0, "nome": l.1, "hora_inicio": l.2, "hora_fim": l.3, "ativa": l.4, "turno": l.5 });
    auditoria::registrar(
        tx,
        Registro {
            acao: "mudanca",
            entidade: "equipe",
            entidade_id: id,
            usuario_id: Some(usuario_id),
            antes: Some(js(&antes)),
            depois: Some(js(&depois)),
            origem: "ui",
            ..Default::default()
        },
    )?;
    Ok(())
}

pub fn alterar_ancora(
    tx: &Transaction<'_>,
    usuario_id: &str,
    equipe_id: &str,
    ancora: &str,
    como: ComoAlterar<'_>,
) -> Result<(), Erro> {
    tx.query_row("SELECT 1 FROM equipe WHERE id = ?1", [equipe_id], |_| Ok(()))
        .optional()?
        .ok_or(Erro::NaoEncontrado)?;
    let ancora = ler_data(ancora).map_err(|_| Erro::Invalido("âncora: data inválida".into()))?;
    let alteracao = como.alteracao(Some(vec![Sql::Text(formatar_data(ancora))]))?;
    vigencias::alterar(
        tx,
        Pedido {
            serie: Serie::EquipeAncora,
            dono_id: equipe_id,
            alteracao,
            limite: Limite::Livre,
            motivo: como.motivo,
            versao_vista: como.versao_vista,
            usuario_id,
            origem: "ui",
        },
    )?;
    Ok(())
}

fn nome_pessoa(conn: &Connection, id: &str) -> Result<String, Erro> {
    Ok(conn
        .query_row("SELECT nome FROM pessoa WHERE id = ?1", [id], |r| r.get(0))
        .optional()?
        .unwrap_or_default())
}

/// Troca (mudança) ou corrige a líder da equipe a partir de uma data. `pessoa_id` nulo deixa a
/// equipe sem líder desde a data. A líder não precisa ser da equipe (pode ser supervisora de
/// outra escala); a casa decide.
pub fn alterar_lider(
    tx: &Transaction<'_>,
    usuario_id: &str,
    equipe_id: &str,
    pessoa_id: Option<&str>,
    como: ComoAlterar<'_>,
) -> Result<(), Erro> {
    tx.query_row("SELECT 1 FROM equipe WHERE id = ?1", [equipe_id], |_| Ok(()))
        .optional()?
        .ok_or(Erro::NaoEncontrado)?;
    let valor = match pessoa_id.map(str::trim).filter(|p| !p.is_empty()) {
        Some(p) => {
            tx.query_row("SELECT 1 FROM pessoa WHERE id = ?1 AND mesclada_em IS NULL", [p], |_| Ok(()))
                .optional()?
                .ok_or_else(|| Erro::Invalido("pessoa inexistente".into()))?;
            Some(vec![Sql::Text(p.to_string())])
        }
        None => None,
    };
    let alteracao = como.alteracao(valor)?;
    vigencias::alterar(
        tx,
        Pedido {
            serie: Serie::EquipeLider,
            dono_id: equipe_id,
            alteracao,
            limite: Limite::Livre,
            motivo: como.motivo,
            versao_vista: como.versao_vista,
            usuario_id,
            origem: "ui",
        },
    )?;
    Ok(())
}

// ---------- departamentos e sindicatos ----------

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct DepartamentoVista {
    pub id: String,
    pub nome: String,
    pub ativo: bool,
    /// Ordem na lista e no quadro (menor antes; sem ordem vai por último, por nome).
    pub ordem: Option<i64>,
    pub responsavel_pessoa_id: Option<String>,
    /// Nome (ou apelido) do responsável.
    pub responsavel_nome: Option<String>,
    /// Vínculos com este departamento (em qualquer data).
    pub em_uso: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct NovoDepartamento {
    pub nome: String,
    #[serde(default)]
    pub ordem: Option<i64>,
    #[serde(default)]
    pub responsavel_pessoa_id: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, utoipa::ToSchema)]
pub struct AlteracaoDepartamento {
    #[serde(default)]
    pub nome: Option<String>,
    /// `false` esconde das escolhas novas; quem já está nele continua.
    #[serde(default)]
    pub ativo: Option<bool>,
    /// Ausente = mantém; `-1` apaga (sem ordem).
    #[serde(default)]
    pub ordem: Option<i64>,
    /// Ausente = mantém; texto vazio apaga.
    #[serde(default)]
    pub responsavel_pessoa_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct SindicatoVista {
    pub id: String,
    pub nome: String,
    /// 14 dígitos.
    pub cnpj: Option<String>,
    pub ativo: bool,
    /// Vínculos ligados a este sindicato.
    pub em_uso: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct NovoSindicato {
    pub nome: String,
    #[serde(default)]
    pub cnpj: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, utoipa::ToSchema)]
pub struct AlteracaoSindicato {
    #[serde(default)]
    pub nome: Option<String>,
    /// Texto vazio apaga.
    #[serde(default)]
    pub cnpj: Option<String>,
    #[serde(default)]
    pub ativo: Option<bool>,
}

fn nome_cadastro(nome: &str, o_que: &str) -> Result<String, Erro> {
    let n = nome.trim();
    if n.is_empty() || n.chars().count() > 120 {
        return Err(Erro::Invalido(format!("o nome do {o_que} precisa ter de 1 a 120 caracteres")));
    }
    Ok(n.to_string())
}

/// 14 dígitos (pontuação ignorada). [HIPÓTESE] Sem conferir o dígito verificador e sem o
/// CNPJ alfanumérico: pendente.
fn validar_cnpj(t: &str) -> Result<Option<String>, Erro> {
    let d: String = t.chars().filter(|c| !matches!(c, '-' | '.' | '/' | ' ')).collect();
    if d.is_empty() {
        return Ok(None);
    }
    if d.len() != 14 || !d.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Erro::Invalido("CNPJ inválido (14 dígitos)".into()));
    }
    Ok(Some(d))
}

fn nome_livre(
    conn: &Connection,
    tabela: &str,
    nome: &str,
    exceto: Option<&str>,
    codigo: &'static str,
) -> Result<(), Erro> {
    let dono: Option<String> = conn
        .query_row(&format!("SELECT id FROM {tabela} WHERE nome = ?1 COLLATE NOCASE"), [nome], |r| r.get(0))
        .optional()?;
    match dono {
        Some(d) if Some(d.as_str()) != exceto => {
            Err(Erro::ConflitoCodigo { codigo, mensagem: "já existe um cadastro com este nome".into() })
        }
        _ => Ok(()),
    }
}

pub fn listar_departamentos(conn: &Connection) -> Result<Vec<DepartamentoVista>, Erro> {
    let mut stmt = conn.prepare_cached(
        "SELECT d.id, d.nome, d.ativo,
                (SELECT count(DISTINCT vinculo_id) FROM vinculo_departamento WHERE departamento_id = d.id),
                d.ordem, d.responsavel_pessoa_id, coalesce(p.apelido, p.nome)
         FROM departamento d LEFT JOIN pessoa p ON p.id = d.responsavel_pessoa_id
         ORDER BY d.ordem IS NULL, d.ordem, d.nome COLLATE NOCASE",
    )?;
    Ok(stmt
        .query_map([], |r| {
            Ok(DepartamentoVista {
                id: r.get(0)?,
                nome: r.get(1)?,
                ativo: r.get(2)?,
                em_uso: r.get(3)?,
                ordem: r.get(4)?,
                responsavel_pessoa_id: r.get(5)?,
                responsavel_nome: r.get(6)?,
            })
        })?
        .collect::<Result<_, _>>()?)
}

fn ordem_departamento(o: Option<i64>) -> Result<Option<i64>, Erro> {
    match o {
        Some(o) if !(0..=9999).contains(&o) => Err(Erro::Invalido("ordem: de 0 a 9999".into())),
        o => Ok(o),
    }
}

/// Responsável: pessoa existente e não mesclada. Vazio = sem responsável.
fn responsavel_departamento(conn: &Connection, p: Option<&str>) -> Result<Option<String>, Erro> {
    let Some(p) = p.map(str::trim).filter(|p| !p.is_empty()) else { return Ok(None) };
    conn.query_row("SELECT 1 FROM pessoa WHERE id = ?1 AND mesclada_em IS NULL", [p], |_| Ok(()))
        .optional()?
        .ok_or_else(|| Erro::Invalido("responsável inexistente".into()))?;
    Ok(Some(p.to_string()))
}

pub fn departamento(conn: &Connection, id: &str) -> Result<DepartamentoVista, Erro> {
    listar_departamentos(conn)?.into_iter().find(|d| d.id == id).ok_or(Erro::NaoEncontrado)
}

pub fn criar_departamento(
    tx: &Transaction<'_>,
    usuario_id: &str,
    n: &NovoDepartamento,
) -> Result<String, Erro> {
    let nome = nome_cadastro(&n.nome, "departamento")?;
    nome_livre(tx, "departamento", &nome, None, "departamento_existente")?;
    let ordem = ordem_departamento(n.ordem)?;
    let responsavel = responsavel_departamento(tx, n.responsavel_pessoa_id.as_deref())?;
    let id = relogio::novo_id();
    tx.execute(
        "INSERT INTO departamento (id, nome, ordem, responsavel_pessoa_id, criado_em, atualizado_em)
         VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
        params![id, nome, ordem, responsavel, relogio::agora()],
    )?;
    auditoria::registrar(
        tx,
        Registro {
            acao: "criacao",
            entidade: "departamento",
            entidade_id: &id,
            usuario_id: Some(usuario_id),
            depois: Some(json!({ "nome": nome, "ordem": ordem, "responsavel_pessoa_id": responsavel })),
            origem: "ui",
            ..Default::default()
        },
    )?;
    Ok(id)
}

pub fn alterar_departamento(
    tx: &Transaction<'_>,
    usuario_id: &str,
    id: &str,
    a: &AlteracaoDepartamento,
) -> Result<(), Erro> {
    type Antes = (String, bool, Option<i64>, Option<String>);
    let (nome_antes, ativo_antes, ordem_antes, resp_antes): Antes = tx
        .query_row(
            "SELECT nome, ativo, ordem, responsavel_pessoa_id FROM departamento WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?
        .ok_or(Erro::NaoEncontrado)?;
    let nome = a
        .nome
        .as_deref()
        .map(|n| nome_cadastro(n, "departamento"))
        .transpose()?
        .unwrap_or_else(|| nome_antes.clone());
    if nome != nome_antes {
        nome_livre(tx, "departamento", &nome, Some(id), "departamento_existente")?;
    }
    let ativo = a.ativo.unwrap_or(ativo_antes);
    let ordem = match a.ordem {
        None => ordem_antes,
        Some(-1) => None,
        o => ordem_departamento(o)?,
    };
    let responsavel = match a.responsavel_pessoa_id.as_deref() {
        None => resp_antes.clone(),
        Some(p) if Some(p.trim()) == resp_antes.as_deref() => resp_antes.clone(),
        Some(p) => responsavel_departamento(tx, Some(p))?,
    };
    if nome == nome_antes && ativo == ativo_antes && ordem == ordem_antes && responsavel == resp_antes {
        return Ok(());
    }
    tx.execute(
        "UPDATE departamento SET nome = ?2, ativo = ?3, ordem = ?4, responsavel_pessoa_id = ?5, atualizado_em = ?6
         WHERE id = ?1",
        params![id, nome, ativo, ordem, responsavel, relogio::agora()],
    )?;
    auditoria::registrar(
        tx,
        Registro {
            acao: "mudanca",
            entidade: "departamento",
            entidade_id: id,
            usuario_id: Some(usuario_id),
            antes: Some(json!({
                "nome": nome_antes, "ativo": ativo_antes, "ordem": ordem_antes, "responsavel_pessoa_id": resp_antes
            })),
            depois: Some(json!({
                "nome": nome, "ativo": ativo, "ordem": ordem, "responsavel_pessoa_id": responsavel
            })),
            origem: "ui",
            ..Default::default()
        },
    )?;
    Ok(())
}

pub fn listar_sindicatos(conn: &Connection) -> Result<Vec<SindicatoVista>, Erro> {
    let mut stmt = conn.prepare_cached(
        "SELECT s.id, s.nome, s.cnpj, s.ativo, (SELECT count(*) FROM vinculo WHERE sindicato_id = s.id)
         FROM sindicato s ORDER BY s.nome COLLATE NOCASE",
    )?;
    Ok(stmt
        .query_map([], |r| {
            Ok(SindicatoVista {
                id: r.get(0)?,
                nome: r.get(1)?,
                cnpj: r.get(2)?,
                ativo: r.get(3)?,
                em_uso: r.get(4)?,
            })
        })?
        .collect::<Result<_, _>>()?)
}

pub fn sindicato(conn: &Connection, id: &str) -> Result<SindicatoVista, Erro> {
    listar_sindicatos(conn)?.into_iter().find(|d| d.id == id).ok_or(Erro::NaoEncontrado)
}

pub fn criar_sindicato(tx: &Transaction<'_>, usuario_id: &str, n: &NovoSindicato) -> Result<String, Erro> {
    let nome = nome_cadastro(&n.nome, "sindicato")?;
    nome_livre(tx, "sindicato", &nome, None, "sindicato_existente")?;
    let cnpj = n.cnpj.as_deref().map(validar_cnpj).transpose()?.flatten();
    let id = relogio::novo_id();
    tx.execute(
        "INSERT INTO sindicato (id, nome, cnpj, criado_em, atualizado_em) VALUES (?1, ?2, ?3, ?4, ?4)",
        params![id, nome, cnpj, relogio::agora()],
    )?;
    auditoria::registrar(
        tx,
        Registro {
            acao: "criacao",
            entidade: "sindicato",
            entidade_id: &id,
            usuario_id: Some(usuario_id),
            depois: Some(json!({ "nome": nome, "cnpj": cnpj })),
            origem: "ui",
            ..Default::default()
        },
    )?;
    Ok(id)
}

pub fn alterar_sindicato(
    tx: &Transaction<'_>,
    usuario_id: &str,
    id: &str,
    a: &AlteracaoSindicato,
) -> Result<(), Erro> {
    let (nome_antes, cnpj_antes, ativo_antes): (String, Option<String>, bool) = tx
        .query_row("SELECT nome, cnpj, ativo FROM sindicato WHERE id = ?1", [id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .optional()?
        .ok_or(Erro::NaoEncontrado)?;
    let nome = a
        .nome
        .as_deref()
        .map(|n| nome_cadastro(n, "sindicato"))
        .transpose()?
        .unwrap_or_else(|| nome_antes.clone());
    if nome != nome_antes {
        nome_livre(tx, "sindicato", &nome, Some(id), "sindicato_existente")?;
    }
    let cnpj = match a.cnpj.as_deref() {
        Some(t) => validar_cnpj(t)?,
        None => cnpj_antes.clone(),
    };
    let ativo = a.ativo.unwrap_or(ativo_antes);
    if nome == nome_antes && cnpj == cnpj_antes && ativo == ativo_antes {
        return Ok(());
    }
    tx.execute(
        "UPDATE sindicato SET nome = ?2, cnpj = ?3, ativo = ?4, atualizado_em = ?5 WHERE id = ?1",
        params![id, nome, cnpj, ativo, relogio::agora()],
    )?;
    auditoria::registrar(
        tx,
        Registro {
            acao: "mudanca",
            entidade: "sindicato",
            entidade_id: id,
            usuario_id: Some(usuario_id),
            antes: Some(json!({ "nome": nome_antes, "cnpj": cnpj_antes, "ativo": ativo_antes })),
            depois: Some(json!({ "nome": nome, "cnpj": cnpj, "ativo": ativo })),
            origem: "ui",
            ..Default::default()
        },
    )?;
    Ok(())
}
