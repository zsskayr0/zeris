//! Persistência do helper único de vigência ([`zeris_dominio::vigencia`]).
//!
//! Toda tabela com vigência é uma [`Serie`]: o helper do domínio planeja a alteração em
//! memória, este módulo confere os limites (ex.: o período do vínculo), grava os passos na
//! ordem segura para os triggers de não sobreposição e audita antes e depois, tudo na mesma
//! transação.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::str::FromStr;

use rusqlite::types::Value as Sql;
use rusqlite::{Connection, Transaction};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use time::Date;
use zeris_dominio::vigencia::{self, Alteracao, ErroVigencia, Lacuna, Linha, Passo, Vigencia};
use zeris_dominio::{formatar_data, ler_data};

use crate::auditoria::{self, Registro};
use crate::erro::Erro;
use crate::relogio;

/// As tabelas com vigência desta fatia.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Serie {
    VinculoCargo,
    VinculoEscala,
    VinculoSalarioExcecao,
    VinculoDepartamento,
    /// O que o vínculo recebe: VA, VT (com passagens por dia) e adiantamento (F3).
    VinculoElegibilidade,
    CargoSalario,
    EquipeAncora,
    EquipeLider,
}

pub type Valor = Vec<Sql>;
pub type LinhaSerie = Linha<String, Valor>;

impl Serie {
    pub const TODAS: [Serie; 8] = [
        Serie::VinculoCargo,
        Serie::VinculoEscala,
        Serie::VinculoSalarioExcecao,
        Serie::VinculoDepartamento,
        Serie::VinculoElegibilidade,
        Serie::CargoSalario,
        Serie::EquipeAncora,
        Serie::EquipeLider,
    ];

    /// Nome da tabela (também é o nome usado na rota `/vigencias/{tabela}/{id}`).
    pub fn tabela(self) -> &'static str {
        match self {
            Serie::VinculoCargo => "vinculo_cargo",
            Serie::VinculoEscala => "vinculo_escala",
            Serie::VinculoSalarioExcecao => "vinculo_salario_excecao",
            Serie::VinculoDepartamento => "vinculo_departamento",
            Serie::VinculoElegibilidade => "vinculo_elegibilidade",
            Serie::CargoSalario => "cargo_salario",
            Serie::EquipeAncora => "equipe_ancora",
            Serie::EquipeLider => "equipe_lider",
        }
    }

    /// Coluna do dono da série.
    pub fn dono(self) -> &'static str {
        match self {
            Serie::VinculoCargo
            | Serie::VinculoEscala
            | Serie::VinculoSalarioExcecao
            | Serie::VinculoDepartamento
            | Serie::VinculoElegibilidade => "vinculo_id",
            Serie::CargoSalario => "cargo_id",
            Serie::EquipeAncora | Serie::EquipeLider => "equipe_id",
        }
    }

    /// Entidade auditada (o dono): `vinculo`, `cargo` ou `equipe`.
    pub fn entidade(self) -> &'static str {
        match self {
            Serie::VinculoCargo
            | Serie::VinculoEscala
            | Serie::VinculoSalarioExcecao
            | Serie::VinculoDepartamento
            | Serie::VinculoElegibilidade => "vinculo",
            Serie::CargoSalario => "cargo",
            Serie::EquipeAncora | Serie::EquipeLider => "equipe",
        }
    }

    /// Nome do campo na auditoria e no histórico.
    pub fn campo(self) -> &'static str {
        match self {
            Serie::VinculoCargo => "cargo",
            Serie::VinculoEscala => "escala",
            Serie::VinculoSalarioExcecao => "salario_individual",
            Serie::VinculoDepartamento => "departamento",
            Serie::VinculoElegibilidade => "elegibilidade",
            Serie::CargoSalario => "salario_do_cargo",
            Serie::EquipeAncora => "ancora",
            Serie::EquipeLider => "lider",
        }
    }

    /// Colunas de valor (comparadas para juntar linhas iguais).
    pub fn colunas(self) -> &'static [&'static str] {
        match self {
            Serie::VinculoCargo => &["cargo_id", "cargo_confianca"],
            Serie::VinculoDepartamento => &["departamento_id"],
            Serie::VinculoElegibilidade => &["va", "vt", "vt_passagens_dia", "adiantamento"],
            Serie::VinculoEscala => &["tipo_escala", "equipe_id", "turno"],
            Serie::VinculoSalarioExcecao | Serie::CargoSalario => &["valor_centavos"],
            Serie::EquipeAncora => &["data_ancora"],
            Serie::EquipeLider => &["pessoa_id"],
        }
    }

    /// Valor financeiro: a correção exige motivo (arquitetura §4).
    pub fn financeira(self) -> bool {
        matches!(self, Serie::VinculoSalarioExcecao | Serie::CargoSalario)
    }
}

impl FromStr for Serie {
    type Err = Erro;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Serie::TODAS.into_iter().find(|t| t.tabela() == s).ok_or(Erro::NaoEncontrado)
    }
}

fn data(texto: &str) -> Result<Date, Erro> {
    ler_data(texto).map_err(|e| Erro::interno(format!("data gravada inválida: {e}")))
}

/// Linhas atuais da série de um dono, em ordem de início.
pub fn carregar(conn: &Connection, serie: Serie, dono_id: &str) -> Result<Vec<LinhaSerie>, Erro> {
    let filtro = format!("{} = ?1", serie.dono());
    Ok(consultar(conn, serie, &filtro, Some(dono_id))?.into_iter().map(|(_, l)| l).collect())
}

/// As séries de todos os vínculos (ou só os da pessoa) numa consulta só, por dono.
pub(crate) fn carregar_por_vinculo(
    conn: &Connection,
    serie: Serie,
    pessoa_id: Option<&str>,
) -> Result<HashMap<String, Vec<LinhaSerie>>, Erro> {
    let filtro = format!("?1 IS NULL OR {} IN (SELECT id FROM vinculo WHERE pessoa_id = ?1)", serie.dono());
    let mut saida: HashMap<String, Vec<LinhaSerie>> = HashMap::new();
    for (dono, linha) in consultar(conn, serie, &filtro, pessoa_id)? {
        saida.entry(dono).or_default().push(linha);
    }
    Ok(saida)
}

/// Linhas da série como `(dono, linha)`, por dono e início.
fn consultar(
    conn: &Connection,
    serie: Serie,
    filtro: &str,
    parametro: Option<&str>,
) -> Result<Vec<(String, LinhaSerie)>, Erro> {
    let colunas = serie.colunas();
    let dono = serie.dono();
    let sql = format!(
        "SELECT id, inicio, fim, {dono}, {} FROM {} WHERE {filtro} ORDER BY {dono}, inicio",
        colunas.join(", "),
        serie.tabela()
    );
    let mut stmt = conn.prepare_cached(&sql)?;
    let brutas = stmt
        .query_map([parametro], |r| {
            let id: String = r.get(0)?;
            let inicio: String = r.get(1)?;
            let fim: Option<String> = r.get(2)?;
            let dono: String = r.get(3)?;
            let mut valor = Vec::with_capacity(colunas.len());
            for i in 0..colunas.len() {
                valor.push(r.get::<_, Sql>(4 + i)?);
            }
            Ok((id, inicio, fim, dono, valor))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    brutas
        .into_iter()
        .map(|(id, inicio, fim, dono, valor)| {
            let vigencia = Vigencia { inicio: data(&inicio)?, fim: fim.as_deref().map(data).transpose()? };
            Ok((dono, Linha::existente(id, vigencia, valor)))
        })
        .collect()
}

/// Impressão digital da série: muda quando qualquer linha muda. Serve para o conflito por
/// "linhas de vigência afetadas" (arquitetura §12): o cliente manda a versão que viu.
pub fn versao(linhas: &[LinhaSerie]) -> String {
    let mut h = Sha256::new();
    for l in linhas {
        let mut s = String::new();
        let _ = write!(
            s,
            "{}|{}|{}|",
            l.id.as_deref().unwrap_or(""),
            formatar_data(l.vigencia.inicio),
            l.vigencia.fim.map(formatar_data).unwrap_or_default()
        );
        for v in &l.valor {
            let _ = write!(s, "{v:?}|");
        }
        h.update(s.as_bytes());
        h.update(b"\n");
    }
    hex::encode(&h.finalize()[..8])
}

fn sql_para_json(v: &Sql) -> Value {
    match v {
        Sql::Null => Value::Null,
        Sql::Integer(i) => json!(i),
        Sql::Real(f) => json!(f),
        Sql::Text(t) => json!(t),
        Sql::Blob(_) => Value::Null,
    }
}

/// Linha como JSON (para auditoria): `{id, inicio, fim, <colunas>}`.
pub fn linha_json(serie: Serie, l: &LinhaSerie) -> Value {
    let mut m = serde_json::Map::new();
    m.insert("id".into(), json!(l.id));
    m.insert("inicio".into(), json!(formatar_data(l.vigencia.inicio)));
    m.insert("fim".into(), json!(l.vigencia.fim.map(formatar_data)));
    for (c, v) in serie.colunas().iter().zip(&l.valor) {
        m.insert((*c).into(), sql_para_json(v));
    }
    Value::Object(m)
}

fn linhas_json(serie: Serie, linhas: &[LinhaSerie]) -> Value {
    Value::Array(linhas.iter().map(|l| linha_json(serie, l)).collect())
}

/// Grava os passos de um plano. `motivo` só é usado nas linhas inseridas da exceção de salário.
fn gravar(
    tx: &Transaction<'_>,
    serie: Serie,
    dono_id: &str,
    passos: &[Passo<String, Valor>],
    motivo: Option<&str>,
) -> Result<(), Erro> {
    let (tabela, dono, colunas) = (serie.tabela(), serie.dono(), serie.colunas());
    for passo in passos {
        match passo {
            Passo::Remover { id } => {
                tx.execute(&format!("DELETE FROM {tabela} WHERE id = ?1 AND {dono} = ?2"), [id, dono_id])?;
            }
            Passo::Ajustar { id, vigencia, valor } => {
                let sets: Vec<String> =
                    colunas.iter().enumerate().map(|(i, c)| format!("{c} = ?{}", i + 3)).collect();
                let sql = format!(
                    "UPDATE {tabela} SET inicio = ?1, fim = ?2, {} WHERE id = ?{} AND {dono} = ?{}",
                    sets.join(", "),
                    colunas.len() + 3,
                    colunas.len() + 4
                );
                let mut params: Vec<Sql> =
                    vec![Sql::Text(formatar_data(vigencia.inicio)), vigencia.fim.map(formatar_data).into()];
                params.extend(valor.iter().cloned());
                params.push(Sql::Text(id.clone()));
                params.push(Sql::Text(dono_id.to_string()));
                tx.execute(&sql, rusqlite::params_from_iter(params))?;
            }
            Passo::Inserir { vigencia, valor } => {
                let mut nomes = vec!["id", dono, "inicio", "fim"];
                nomes.extend_from_slice(colunas);
                let mut params: Vec<Sql> = vec![
                    Sql::Text(relogio::novo_id()),
                    Sql::Text(dono_id.to_string()),
                    Sql::Text(formatar_data(vigencia.inicio)),
                    vigencia.fim.map(formatar_data).into(),
                ];
                params.extend(valor.iter().cloned());
                if serie == Serie::VinculoSalarioExcecao {
                    nomes.push("motivo");
                    params.push(motivo.map(str::to_string).into());
                }
                let marcadores: Vec<String> = (1..=nomes.len()).map(|i| format!("?{i}")).collect();
                let sql =
                    format!("INSERT INTO {tabela} ({}) VALUES ({})", nomes.join(", "), marcadores.join(", "));
                tx.execute(&sql, rusqlite::params_from_iter(params))?;
            }
        }
    }
    Ok(())
}

/// Limites externos que a série precisa respeitar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Limite {
    /// Cobrir `[inicio, fim)` sem buracos (cargo e escala durante o vínculo).
    Cobertura { inicio: Date, fim: Option<Date> },
    /// Caber em `[inicio, fim)`, com buracos permitidos (exceção de salário).
    Dentro { inicio: Date, fim: Option<Date> },
    /// Sem limite (catálogos: salário do cargo, âncora da equipe).
    Livre,
}

impl Limite {
    pub fn conferir(self, linhas: &[LinhaSerie]) -> Result<(), Erro> {
        let r = match self {
            Limite::Cobertura { inicio, fim } => vigencia::validar_cobertura(linhas, inicio, fim),
            Limite::Dentro { inicio, fim } => vigencia::validar_dentro(linhas, inicio, fim),
            Limite::Livre => Ok(()),
        };
        r.map_err(oferta)
    }
}

fn dia(d: Date) -> String {
    formatar_data(d)
}

fn periodo_json(v: Vigencia) -> Value {
    json!({ "inicio": dia(v.inicio), "fim": v.fim.map(dia) })
}

/// Erro de vigência com a oferta de ajuste no corpo (`dados`), para a interface propor a saída.
pub(crate) fn oferta(e: ErroVigencia) -> Erro {
    let texto = e.to_string();
    let (codigo, mensagem, dados) = match e {
        ErroVigencia::Sobreposicao { a, b } => {
            let (antes, depois) = if a.inicio <= b.inicio { (a, b) } else { (b, a) };
            (
                "vigencias_sobrepostas",
                format!(
                    "{texto}. Encurtar a que começa em {} para terminar na véspera de {}?",
                    vigencia::br(antes.inicio),
                    vigencia::br(depois.inicio)
                ),
                json!({
                    "linhas": [periodo_json(antes), periodo_json(depois)],
                    "ajuste": {
                        "encurtar_linha_que_comeca_em": dia(antes.inicio),
                        "ultimo_dia": depois.inicio.previous_day().map(dia),
                    },
                }),
            )
        }
        ErroVigencia::Buraco { de, ate } => (
            "serie_com_buraco",
            format!("{texto}. Estender a linha anterior até lá?"),
            json!({ "de": dia(de), "ate": ate.map(dia), "ajuste": { "estender_linha_anterior_ate": ate.map(dia) } }),
        ),
        ErroVigencia::ForaDoPeriodo { data } => (
            "fora_do_periodo",
            format!("{texto}. Cortar a linha no fim do vínculo?"),
            json!({ "a_partir_de": dia(data), "ajuste": { "cortar_em": dia(data) } }),
        ),
        ErroVigencia::AntesDoInicio { data, inicio } => (
            "antes_da_admissao",
            format!(
                "o vínculo começa em {}; para valer a partir de {}, mude a data de admissão para essa data ou comece a linha na admissão",
                vigencia::br(inicio),
                vigencia::br(data)
            ),
            json!({ "linha_comeca_em": dia(data), "admissao": dia(inicio),
                    "ajuste": { "admissao_para": dia(data), "ou_linha_comecar_em": dia(inicio) } }),
        ),
        ErroVigencia::SemValor { inicio } => (
            "serie_sem_valor",
            format!("{texto}. Comece a primeira linha na admissão?"),
            json!({ "admissao": dia(inicio), "ajuste": { "primeira_linha_comecar_em": dia(inicio) } }),
        ),
        _ => return Erro::Invalido(texto),
    };
    Erro::ComOferta { codigo, mensagem, dados, conflito: false }
}

/// Correção da data de admissão de `antigo` para `novo`: as linhas que começavam em `antigo`
/// (para antes) ou antes de `novo` (para depois) passam a começar em `novo`. Recusa
/// (`linha_engolida`) se a admissão para depois engolir uma linha inteira. Audita como correção;
/// devolve se mudou algo.
pub fn mover_inicio(
    tx: &Transaction<'_>,
    serie: Serie,
    dono_id: &str,
    antigo: Date,
    novo: Date,
    usuario_id: &str,
    motivo: Option<&str>,
) -> Result<bool, Erro> {
    mover_inicio_como(tx, serie, dono_id, antigo, novo, usuario_id, motivo, "admissao")
}

/// Igual a [`mover_inicio`], com o `tipo` que a auditoria registra na operação (`admissao`,
/// `inicio`…).
#[allow(clippy::too_many_arguments)]
pub fn mover_inicio_como(
    tx: &Transaction<'_>,
    serie: Serie,
    dono_id: &str,
    antigo: Date,
    novo: Date,
    usuario_id: &str,
    motivo: Option<&str>,
    tipo: &str,
) -> Result<bool, Erro> {
    let antes = carregar(tx, serie, dono_id)?;
    if novo > antigo
        && let Some(l) = antes.iter().find(|l| l.vigencia.fim.is_some_and(|f| f <= novo))
    {
        let ultimo = l.vigencia.fim.and_then(Date::previous_day).unwrap_or(l.vigencia.inicio);
        return Err(Erro::ConflitoCodigo {
            codigo: "linha_engolida",
            mensagem: format!(
                "{} de {} a {} ficaria inteiro antes da nova admissão ({}); corrija essa linha antes",
                match serie {
                    Serie::VinculoEscala => "a linha de escala",
                    Serie::VinculoSalarioExcecao => "o salário individual",
                    Serie::VinculoDepartamento => "o departamento",
                    Serie::VinculoElegibilidade => "a linha de benefícios",
                    _ => "o cargo",
                },
                vigencia::br(l.vigencia.inicio),
                vigencia::br(ultimo),
                vigencia::br(novo)
            ),
        });
    }
    let passos: Vec<Passo<String, Valor>> = antes
        .iter()
        .filter(|l| if novo < antigo { l.vigencia.inicio == antigo } else { l.vigencia.inicio < novo })
        .filter_map(|l| {
            Some(Passo::Ajustar {
                id: l.id.clone()?,
                vigencia: Vigencia { inicio: novo, fim: l.vigencia.fim },
                valor: l.valor.clone(),
            })
        })
        .collect();
    if passos.is_empty() {
        return Ok(false);
    }
    gravar(tx, serie, dono_id, &passos, None)?;
    let depois = carregar(tx, serie, dono_id)?;
    auditoria::registrar(
        tx,
        Registro {
            acao: "correcao",
            entidade: serie.entidade(),
            entidade_id: dono_id,
            usuario_id: Some(usuario_id),
            antes: Some(json!({ "campo": serie.campo(), "linhas": linhas_json(serie, &antes) })),
            depois: Some(json!({
                "campo": serie.campo(),
                "operacao": { "tipo": tipo, "de": formatar_data(antigo), "para": formatar_data(novo) },
                "linhas": linhas_json(serie, &depois),
            })),
            motivo,
            origem: "ui",
            ..Default::default()
        },
    )?;
    Ok(true)
}

/// Pedido de alteração de uma série.
pub struct Pedido<'a> {
    pub serie: Serie,
    pub dono_id: &'a str,
    pub alteracao: Alteracao<String, Valor>,
    pub limite: Limite,
    pub motivo: Option<&'a str>,
    /// Versão da série que o cliente viu ([`versao`]). Se diferente da atual, 409.
    pub versao_vista: Option<&'a str>,
    pub usuario_id: &'a str,
    pub origem: &'a str,
}

/// Aplica a alteração, grava, audita e devolve as linhas resultantes (já com ids).
pub fn alterar(tx: &Transaction<'_>, p: Pedido<'_>) -> Result<Vec<LinhaSerie>, Erro> {
    let motivo = p.motivo.map(str::trim).filter(|m| !m.is_empty());
    let e_mudanca = p.alteracao.e_mudanca();
    let antes = carregar(tx, p.serie, p.dono_id)?;
    if let Some(vista) = p.versao_vista
        && vista != versao(&antes)
    {
        return Err(Erro::ConflitoCodigo {
            codigo: "vigencia_alterada",
            mensagem:
                "este histórico foi alterado por outra pessoa enquanto você editava; confira e tente de novo"
                    .into(),
        });
    }
    let descricao = descrever(&p.alteracao);
    let plano = vigencia::planejar(&antes, p.alteracao).map_err(oferta)?;
    p.limite.conferir(&plano.resultado)?;
    // Valor financeiro: o motivo só é obrigatório quando um valor muda (entra, sai ou é trocado);
    // mover fronteira ou ajustar fim não exige.
    if p.serie.financeira() && !e_mudanca && motivo.is_none() {
        let valores = |ls: &[LinhaSerie]| {
            let mut v: Vec<String> = ls.iter().map(|l| format!("{:?}", l.valor)).collect();
            v.sort();
            v.dedup();
            v
        };
        if valores(&antes) != valores(&plano.resultado) {
            return Err(Erro::Invalido("a correção de valor financeiro exige motivo".into()));
        }
    }
    gravar(tx, p.serie, p.dono_id, &plano.passos, motivo)?;
    let depois = carregar(tx, p.serie, p.dono_id)?;
    // As linhas que saíram, uma a uma, para o histórico dizer o que foi excluído.
    let excluidas: Vec<LinhaSerie> =
        antes.iter().filter(|a| !depois.iter().any(|d| d.id.is_some() && d.id == a.id)).cloned().collect();
    auditoria::registrar(
        tx,
        Registro {
            acao: if e_mudanca { "mudanca" } else { "correcao" },
            entidade: p.serie.entidade(),
            entidade_id: p.dono_id,
            usuario_id: Some(p.usuario_id),
            antes: Some(json!({ "campo": p.serie.campo(), "linhas": linhas_json(p.serie, &antes) })),
            depois: Some(json!({
                "campo": p.serie.campo(),
                "operacao": descricao,
                "linhas": linhas_json(p.serie, &depois),
                "excluidas": linhas_json(p.serie, &excluidas),
            })),
            motivo,
            origem: p.origem,
            ..Default::default()
        },
    )?;
    Ok(depois)
}

/// Volta a série às linhas de um "antes" auditado (desfazer lote). As linhas atuais saem e
/// as antigas voltam com os mesmos ids; a auditoria registra como correção.
pub fn restaurar(
    tx: &Transaction<'_>,
    serie: Serie,
    dono_id: &str,
    linhas: &Value,
    usuario_id: &str,
) -> Result<Vec<LinhaSerie>, Erro> {
    let antes = carregar(tx, serie, dono_id)?;
    let (tabela, dono, colunas) = (serie.tabela(), serie.dono(), serie.colunas());
    tx.execute(&format!("DELETE FROM {tabela} WHERE {dono} = ?1"), [dono_id])?;
    for l in linhas.as_array().map(Vec::as_slice).unwrap_or_default() {
        let mut nomes = vec!["id", dono, "inicio", "fim"];
        nomes.extend_from_slice(colunas);
        let texto = |v: &Value| v.as_str().map_or(Sql::Null, |s| Sql::Text(s.to_string()));
        let mut params: Vec<Sql> = vec![
            l["id"].as_str().map_or_else(|| Sql::Text(relogio::novo_id()), |s| Sql::Text(s.to_string())),
            Sql::Text(dono_id.to_string()),
            texto(&l["inicio"]),
            texto(&l["fim"]),
        ];
        for c in colunas {
            params.push(match &l[*c] {
                Value::Number(n) => n.as_i64().map_or(Sql::Null, Sql::Integer),
                v => texto(v),
            });
        }
        let marcadores: Vec<String> = (1..=nomes.len()).map(|i| format!("?{i}")).collect();
        tx.execute(
            &format!("INSERT INTO {tabela} ({}) VALUES ({})", nomes.join(", "), marcadores.join(", ")),
            rusqlite::params_from_iter(params),
        )?;
    }
    let depois = carregar(tx, serie, dono_id)?;
    auditoria::registrar(
        tx,
        Registro {
            acao: "correcao",
            entidade: serie.entidade(),
            entidade_id: dono_id,
            usuario_id: Some(usuario_id),
            antes: Some(json!({ "campo": serie.campo(), "linhas": linhas_json(serie, &antes) })),
            depois: Some(json!({
                "campo": serie.campo(),
                "operacao": { "tipo": "desfazer_lote" },
                "linhas": linhas_json(serie, &depois),
            })),
            origem: "ui",
            ..Default::default()
        },
    )?;
    Ok(depois)
}

fn descrever(a: &Alteracao<String, Valor>) -> Value {
    match a {
        Alteracao::Mudanca { data, .. } => json!({ "tipo": "mudanca", "a_partir_de": formatar_data(*data) }),
        Alteracao::Correcao { data, .. } => {
            json!({ "tipo": "correcao", "a_partir_de": formatar_data(*data) })
        }
        Alteracao::MoverInicio { id, inicio } => {
            json!({ "tipo": "mover_inicio", "linha_id": id, "inicio": formatar_data(*inicio) })
        }
        Alteracao::Editar { id, vigencia, .. } => {
            json!({ "tipo": "editar_linha", "linha_id": id, "inicio": dia(vigencia.inicio), "fim": vigencia.fim.map(dia) })
        }
        Alteracao::Excluir { id, lacuna } => json!({
            "tipo": "excluir_linha",
            "linha_id": id,
            "lacuna": match lacuna { Lacuna::Anterior => "anterior", Lacuna::Seguinte => "seguinte", Lacuna::Buraco => "buraco" },
        }),
        Alteracao::Substituir { .. } => json!({ "tipo": "substituir" }),
        Alteracao::Remover { id } => json!({ "tipo": "remover", "linha_id": id }),
        Alteracao::Periodo { inicio, fim, .. } => json!({
            "tipo": "periodo",
            "inicio": formatar_data(*inicio),
            // Último dia do período (inclusive); ausente = até hoje.
            "fim": fim.and_then(|f| f.previous_day()).map(formatar_data),
        }),
    }
}

/// Insere a primeira linha de uma série nova (criação do vínculo, do cargo ou da equipe), sem
/// auditoria própria: a criação do dono já audita.
pub fn abrir(
    tx: &Transaction<'_>,
    serie: Serie,
    dono_id: &str,
    inicio: Date,
    valor: Valor,
) -> Result<(), Erro> {
    let passos = [Passo::Inserir { vigencia: Vigencia::aberta(inicio), valor }];
    gravar(tx, serie, dono_id, &passos, None)
}

/// Fecha toda linha aberta da série em `fim` (exclusivo). Recusa se houver linha começando em
/// `fim` ou depois (mudança agendada para depois do encerramento).
pub fn fechar_tudo(tx: &Transaction<'_>, serie: Serie, dono_id: &str, fim: Date) -> Result<(), Erro> {
    let linhas = carregar(tx, serie, dono_id)?;
    if linhas.iter().any(|l| l.vigencia.inicio >= fim) {
        return Err(Erro::ConflitoCodigo {
            codigo: "mudanca_agendada_depois",
            mensagem: format!(
                "há {} agendado para depois do encerramento; cancele essa mudança antes",
                serie.campo().replace('_', " ")
            ),
        });
    }
    let passos: Vec<Passo<String, Valor>> = linhas
        .into_iter()
        .filter(|l| l.vigencia.fim.is_none_or(|f| f > fim))
        .filter_map(|l| {
            Some(Passo::Ajustar {
                id: l.id?,
                vigencia: Vigencia { inicio: l.vigencia.inicio, fim: Some(fim) },
                valor: l.valor,
            })
        })
        .collect();
    gravar(tx, serie, dono_id, &passos, None)
}

/// Leva até `ate` o fim das linhas que terminavam em `de` (ambos exclusivos).
pub(crate) fn estender_fim(
    tx: &Transaction<'_>,
    serie: Serie,
    dono_id: &str,
    de: Date,
    ate: Date,
) -> Result<(), Erro> {
    let passos: Vec<Passo<String, Valor>> = carregar(tx, serie, dono_id)?
        .into_iter()
        .filter(|l| l.vigencia.fim == Some(de))
        .filter_map(|l| {
            Some(Passo::Ajustar {
                id: l.id?,
                vigencia: Vigencia { inicio: l.vigencia.inicio, fim: Some(ate) },
                valor: l.valor,
            })
        })
        .collect();
    gravar(tx, serie, dono_id, &passos, None)
}

/// Valor vigente na data, se houver.
pub fn vigente(linhas: &[LinhaSerie], d: Date) -> Option<&LinhaSerie> {
    linhas.iter().find(|l| l.vigencia.contem(d))
}

/// Texto de uma coluna de valor (ex.: `cargo_id`).
pub fn texto(v: &Valor, i: usize) -> Option<String> {
    match v.get(i) {
        Some(Sql::Text(t)) => Some(t.clone()),
        _ => None,
    }
}

/// Inteiro de uma coluna de valor (ex.: `valor_centavos`).
pub fn inteiro(v: &Valor, i: usize) -> Option<i64> {
    match v.get(i) {
        Some(Sql::Integer(n)) => Some(*n),
        _ => None,
    }
}
