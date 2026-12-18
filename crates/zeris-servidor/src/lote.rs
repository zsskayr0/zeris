//! Alteração em lote (F1, fatia 4b): um campo, um valor, N pessoas ou vínculos.
//!
//! - **Prévia**: aplica cada item num `SAVEPOINT` e desfaz. Nada fica gravado, e a validação é
//!   exatamente a da aplicação (vínculo desligado, equipe desativada, vigência…).
//! - **Aplicação**: uma transação só; cada item no seu `SAVEPOINT`, então item inválido é pulado
//!   e listado sem derrubar os outros. Toda linha de auditoria leva o `lote_id`.
//! - **Desfazer** (D17): reverte tudo a partir do "antes" da auditoria, só se nenhum item foi
//!   editado depois; senão recusa e diz quais mudaram.

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::Date;
use zeris_dominio::vinculo::Situacao;
use zeris_dominio::{ClasseSensibilidade, Papel, ler_data};

use crate::auditoria::EmLote;
use crate::erro::Erro;
use crate::ficha::{self, DadosAdicional};
use crate::pessoas::{
    self, AlteracaoCampo, AlteracaoCampoVinculo, CampoPessoa, CampoVinculo, ComoAlterar, TipoAlteracao,
    ValorCampo, ValorVinculo, Visibilidade,
};
use crate::relogio;
use crate::rotas_pessoas::ValorEscala;
use crate::vigencias::{self, Serie};

/// Data e tipo de uma alteração com vigência (classe B).
#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct VigenciaLote {
    pub a_partir_de: String,
    pub tipo: TipoAlteracao,
    #[serde(default)]
    pub motivo: Option<String>,
}

/// O campo e o valor novo. `pessoa` age sobre pessoas; os demais, sobre vínculos.
#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
#[serde(tag = "campo", rename_all = "snake_case")]
pub enum AlteracaoLote {
    /// Campo da pessoa (classe A). Fora: nome, CPF, PIS, sensível e bancário.
    Pessoa {
        nome: CampoPessoa,
        #[serde(default)]
        valor: Option<ValorCampo>,
    },
    /// Campo do vínculo sem vigência.
    Vinculo {
        nome: CampoVinculo,
        #[serde(default)]
        valor: Option<ValorCampo>,
    },
    Cargo {
        #[serde(default)]
        cargo_id: Option<String>,
        #[serde(default)]
        confianca: bool,
        vigencia: VigenciaLote,
    },
    /// Equipe/escala. `valor` nulo = sem escala desde a data.
    Escala {
        #[serde(default)]
        valor: Option<ValorEscala>,
        vigencia: VigenciaLote,
    },
    Departamento {
        #[serde(default)]
        departamento_id: Option<String>,
        vigencia: VigenciaLote,
    },
    /// O que o vínculo recebe (VA, VT, adiantamento). `valor` nulo = nada registrado desde a data.
    Elegibilidade {
        #[serde(default)]
        valor: Option<crate::pessoas::Elegibilidade>,
        vigencia: VigenciaLote,
    },
    /// Adicional novo desde `dados.inicio` (o aberto do mesmo tipo fecha na véspera).
    Adicional { dados: DadosAdicional },
}

impl AlteracaoLote {
    fn alvo_pessoa(&self) -> bool {
        matches!(self, AlteracaoLote::Pessoa { .. })
    }

    fn classe(&self) -> ClasseSensibilidade {
        match self {
            AlteracaoLote::Pessoa { nome, .. } => nome.classe(),
            AlteracaoLote::Vinculo { nome, .. } => nome.classe(),
            AlteracaoLote::Adicional { .. } => ClasseSensibilidade::Remuneracao,
            AlteracaoLote::Elegibilidade { .. } => ClasseSensibilidade::Beneficios,
            _ => ClasseSensibilidade::Geral,
        }
    }

    /// Nome do campo na auditoria (para a versão do item e o desfazer).
    fn campo_auditado(&self) -> &'static str {
        match self {
            AlteracaoLote::Pessoa { nome, .. } => nome.como_str(),
            AlteracaoLote::Vinculo { nome, .. } => nome.como_str(),
            AlteracaoLote::Cargo { .. } => "cargo",
            AlteracaoLote::Escala { .. } => "escala",
            AlteracaoLote::Departamento { .. } => "departamento",
            AlteracaoLote::Elegibilidade { .. } => "elegibilidade",
            AlteracaoLote::Adicional { .. } => "adicional",
        }
    }

    /// Data de referência: a de "a partir de"; sem vigência, hoje.
    fn data(&self) -> Result<Date, Erro> {
        let texto = match self {
            AlteracaoLote::Cargo { vigencia, .. }
            | AlteracaoLote::Escala { vigencia, .. }
            | AlteracaoLote::Departamento { vigencia, .. }
            | AlteracaoLote::Elegibilidade { vigencia, .. } => Some(vigencia.a_partir_de.as_str()),
            AlteracaoLote::Adicional { dados } => Some(dados.inicio.as_str()),
            _ => None,
        };
        match texto {
            Some(t) => ler_data(t).map_err(|_| Erro::Invalido("a partir de: data inválida".into())),
            None => Ok(relogio::hoje()),
        }
    }

    /// Recusa o lote inteiro para campos que não entram em lote ou que o papel não vê.
    fn conferir(&self, papel: Papel) -> Result<(), Erro> {
        if let AlteracaoLote::Pessoa { nome, .. } = self
            && (matches!(nome, CampoPessoa::Nome | CampoPessoa::Cpf | CampoPessoa::Pis)
                || matches!(nome.classe(), ClasseSensibilidade::Sensivel | ClasseSensibilidade::Bancario))
        {
            return Err(Erro::InvalidoCodigo {
                codigo: "campo_fora_do_lote",
                mensagem: "este campo não pode ser alterado em lote".into(),
            });
        }
        if !Visibilidade::de(papel).ve(self.classe()) {
            return Err(Erro::Proibido);
        }
        Ok(())
    }

    fn aplicar(&self, tx: &Transaction<'_>, usuario_id: &str, alvo: &str) -> Result<(), Erro> {
        fn como(v: &VigenciaLote) -> ComoAlterar<'_> {
            ComoAlterar {
                a_partir_de: &v.a_partir_de,
                tipo: v.tipo,
                motivo: v.motivo.as_deref(),
                versao_vista: None,
            }
        }
        match self {
            AlteracaoLote::Pessoa { nome, valor } => {
                let versao: i64 = tx
                    .query_row(
                        "SELECT versao FROM pessoa WHERE id = ?1 AND mesclada_em IS NULL",
                        [alvo],
                        |r| r.get(0),
                    )
                    .optional()?
                    .ok_or(Erro::NaoEncontrado)?;
                pessoas::alterar_campo(
                    tx,
                    usuario_id,
                    alvo,
                    &AlteracaoCampo { campo: *nome, valor: valor.clone(), versao },
                )?;
            }
            AlteracaoLote::Vinculo { nome, valor } => {
                let versao: i64 = tx
                    .query_row("SELECT versao FROM vinculo WHERE id = ?1", [alvo], |r| r.get(0))
                    .optional()?
                    .ok_or(Erro::NaoEncontrado)?;
                pessoas::alterar_campo_vinculo(
                    tx,
                    usuario_id,
                    alvo,
                    &AlteracaoCampoVinculo {
                        campo: Some(*nome),
                        valor: valor.clone(),
                        versao,
                        ..Default::default()
                    },
                )?;
            }
            AlteracaoLote::Cargo { cargo_id, confianca, vigencia } => {
                let v = ValorVinculo::Cargo(cargo_id.clone().map(|c| (c, *confianca)));
                pessoas::alterar_serie_vinculo(tx, usuario_id, alvo, v, como(vigencia))?;
            }
            AlteracaoLote::Escala { valor, vigencia } => {
                let v = ValorVinculo::Escala(valor.as_ref().map(|e| (e.tipo, e.equipe_id.clone(), e.turno)));
                pessoas::alterar_serie_vinculo(tx, usuario_id, alvo, v, como(vigencia))?;
            }
            AlteracaoLote::Departamento { departamento_id, vigencia } => {
                let v = ValorVinculo::Departamento(departamento_id.clone());
                pessoas::alterar_serie_vinculo(tx, usuario_id, alvo, v, como(vigencia))?;
            }
            AlteracaoLote::Elegibilidade { valor, vigencia } => {
                let v = ValorVinculo::Elegibilidade(*valor);
                pessoas::alterar_serie_vinculo(tx, usuario_id, alvo, v, como(vigencia))?;
            }
            AlteracaoLote::Adicional { dados } => {
                ficha::criar_adicional(
                    tx,
                    usuario_id,
                    alvo,
                    &DadosAdicional { versao: None, ..dados.clone() },
                )?;
            }
        }
        Ok(())
    }

    /// Versão do item: o último registro de auditoria deste campo neste alvo (0 = nunca mudou).
    /// Muda quando alguém altera o mesmo campo entre a prévia e a aplicação.
    fn versao(&self, conn: &Connection, alvo: &str) -> Result<i64, Erro> {
        let seq: Option<i64> = match self {
            AlteracaoLote::Adicional { .. } => conn.query_row(
                "SELECT max(seq) FROM auditoria WHERE entidade = 'vinculo_adicional'
                   AND coalesce(json_extract(depois, '$.vinculo_id'), json_extract(antes, '$.vinculo_id')) = ?1",
                [alvo],
                |r| r.get(0),
            )?,
            _ => conn.query_row(
                "SELECT max(seq) FROM auditoria WHERE entidade = ?1 AND entidade_id = ?2
                   AND coalesce(json_extract(depois, '$.campo'), json_extract(antes, '$.campo')) = ?3",
                params![if self.alvo_pessoa() { "pessoa" } else { "vinculo" }, alvo, self.campo_auditado()],
                |r| r.get(0),
            )?,
        };
        Ok(seq.unwrap_or(0))
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct PedidoPrevia {
    pub alteracao: AlteracaoLote,
    /// Ids das pessoas (campo `pessoa`) ou dos vínculos (os demais). Até 500.
    pub alvos: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct ItemPedido {
    pub id: String,
    /// `versao` do item na prévia: se o campo mudou desde então, o item volta `conflito` (409).
    pub versao: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct PedidoLote {
    pub alteracao: AlteracaoLote,
    pub itens: Vec<ItemPedido>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Aviso {
    /// A pessoa ou o vínculo não está ativo na data.
    Desligado,
    /// Há mudança agendada depois da data nesta série: confira o resultado.
    AgendadaDepois,
    /// Campo de classe sensível (o acesso é auditado).
    CampoSensivel,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct ItemPrevia {
    pub id: String,
    pub pessoa_id: Option<String>,
    pub nome: Option<String>,
    pub matricula: Option<i64>,
    /// Valor na data, pronto para mostrar (sem dado sensível).
    pub atual: Option<String>,
    pub novo: Option<String>,
    pub muda: bool,
    pub avisos: Vec<Aviso>,
    /// Motivo de o item não poder ser gravado (ele será pulado).
    pub erro: Option<String>,
    pub versao: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct Previa {
    pub itens: Vec<ItemPrevia>,
    /// Itens que vão mudar.
    pub mudam: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SituacaoItem {
    Gravado,
    SemMudanca,
    /// Mudou desde a prévia (409).
    Conflito,
    /// Recusado pela validação (pulado).
    Invalido,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct ItemResultado {
    pub id: String,
    pub nome: Option<String>,
    pub situacao: SituacaoItem,
    /// Status HTTP equivalente do item (200, 409, 422…).
    pub status: u16,
    pub codigo: Option<String>,
    pub mensagem: Option<String>,
    pub atual: Option<String>,
    pub novo: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct ResultadoLote {
    /// Para desfazer (`POST /lotes/{id}/desfazer`). Nulo se nada foi gravado.
    pub lote_id: Option<String>,
    pub gravados: usize,
    pub itens: Vec<ItemResultado>,
}

const MAX_ITENS: usize = 500;

/// Registro de auditoria gravado por um item (para descrever antes → depois).
struct Registro {
    entidade: String,
    antes: Value,
    depois: Value,
}

fn ultimo_seq(conn: &Connection) -> Result<i64, Erro> {
    Ok(conn.query_row("SELECT coalesce(max(seq), 0) FROM auditoria", [], |r| r.get(0))?)
}

fn registros_desde(conn: &Connection, seq: i64) -> Result<Vec<Registro>, Erro> {
    let mut stmt =
        conn.prepare_cached("SELECT entidade, antes, depois FROM auditoria WHERE seq > ?1 ORDER BY seq")?;
    let linhas = stmt
        .query_map([seq], |r| {
            let j = |s: Option<String>| s.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null);
            Ok(Registro { entidade: r.get(0)?, antes: j(r.get(1)?), depois: j(r.get(2)?) })
        })?
        .collect::<Result<_, _>>()?;
    Ok(linhas)
}

/// Aplica um item num savepoint. `gravar = false` desfaz sempre (prévia).
fn no_savepoint(
    tx: &Transaction<'_>,
    gravar: bool,
    f: impl FnOnce() -> Result<(), Erro>,
) -> Result<Vec<Registro>, Erro> {
    let seq = ultimo_seq(tx)?;
    tx.execute_batch("SAVEPOINT lote_item")?;
    let r = f().and_then(|()| registros_desde(tx, seq));
    if gravar && r.is_ok() {
        tx.execute_batch("RELEASE lote_item")?;
    } else {
        tx.execute_batch("ROLLBACK TO lote_item; RELEASE lote_item")?;
    }
    r
}

/// "Antes → depois" na data, a partir dos registros do item.
fn descrever(cat: &pessoas::Catalogo, regs: &[Registro], d: Date) -> (Option<String>, Option<String>) {
    let mut atual = None;
    let mut novo = None;
    for r in regs {
        if r.entidade == "vinculo_adicional" {
            if r.antes.is_object() && atual.is_none() {
                atual = r.antes["resumo"].as_str().map(str::to_string);
            }
            if !r.antes.is_object() {
                novo = r.depois["resumo"].as_str().map(str::to_string);
            }
            continue;
        }
        let campo = r.depois["campo"].as_str().or(r.antes["campo"].as_str()).unwrap_or("");
        if let Some(serie) = pessoas::serie_do_campo(campo).filter(|_| r.depois.get("linhas").is_some()) {
            atual = pessoas::valor_em_json(serie, &r.antes["linhas"], d, cat);
            novo = pessoas::valor_em_json(serie, &r.depois["linhas"], d, cat);
        } else {
            atual = pessoas::mostrar_campo(campo, &r.antes["valor"]);
            novo = pessoas::mostrar_campo(campo, &r.depois["valor"]);
        }
    }
    (atual, novo)
}

struct Alvo {
    pessoa_id: Option<String>,
    nome: Option<String>,
    matricula: Option<i64>,
}

fn alvo(conn: &Connection, pessoa: bool, id: &str) -> Result<Alvo, Erro> {
    let r = if pessoa {
        conn.query_row(
            "SELECT p.id, p.nome, (SELECT max(matricula) FROM vinculo WHERE pessoa_id = p.id)
             FROM pessoa p WHERE p.id = ?1 AND p.mesclada_em IS NULL",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
    } else {
        conn.query_row(
            "SELECT p.id, p.nome, v.matricula FROM vinculo v JOIN pessoa p ON p.id = v.pessoa_id WHERE v.id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
    }
    .optional()?;
    Ok(match r {
        Some((p, n, m)) => Alvo { pessoa_id: Some(p), nome: Some(n), matricula: m },
        None => Alvo { pessoa_id: None, nome: None, matricula: None },
    })
}

fn avisos(conn: &Connection, a: &AlteracaoLote, id: &str, d: Date) -> Result<Vec<Aviso>, Erro> {
    let mut av = Vec::new();
    let situacao = if a.alvo_pessoa() {
        pessoas::situacao_da_pessoa(conn, id, d)
    } else {
        pessoas::situacao_do_vinculo(conn, id, d)
    };
    if !matches!(situacao, Ok(Some(Situacao::Ativo | Situacao::Afastado))) {
        av.push(Aviso::Desligado);
    }
    let serie = match a {
        AlteracaoLote::Cargo { .. } => Some(Serie::VinculoCargo),
        AlteracaoLote::Escala { .. } => Some(Serie::VinculoEscala),
        AlteracaoLote::Departamento { .. } => Some(Serie::VinculoDepartamento),
        AlteracaoLote::Elegibilidade { .. } => Some(Serie::VinculoElegibilidade),
        _ => None,
    };
    if let Some(s) = serie
        && vigencias::carregar(conn, s, id)?.iter().any(|l| l.vigencia.inicio > d)
    {
        av.push(Aviso::AgendadaDepois);
    }
    if a.classe() != ClasseSensibilidade::Geral {
        av.push(Aviso::CampoSensivel);
    }
    Ok(av)
}

fn sem_duplicados(ids: impl Iterator<Item = String>) -> Result<Vec<String>, Erro> {
    let mut vistos = std::collections::HashSet::new();
    let lista: Vec<String> = ids.filter(|i| vistos.insert(i.clone())).collect();
    if lista.is_empty() {
        return Err(Erro::Invalido("escolha ao menos um item".into()));
    }
    if lista.len() > MAX_ITENS {
        return Err(Erro::Invalido(format!("no máximo {MAX_ITENS} itens por lote")));
    }
    Ok(lista)
}

pub fn previa(
    tx: &Transaction<'_>,
    usuario_id: &str,
    papel: Papel,
    p: &PedidoPrevia,
) -> Result<Previa, Erro> {
    p.alteracao.conferir(papel)?;
    let d = p.alteracao.data()?;
    let cat = pessoas::carregar_catalogo(tx)?;
    let mut itens = Vec::new();
    for id in sem_duplicados(p.alvos.iter().cloned())? {
        let a = alvo(tx, p.alteracao.alvo_pessoa(), &id)?;
        let versao = p.alteracao.versao(tx, &id)?;
        let r = no_savepoint(tx, false, || p.alteracao.aplicar(tx, usuario_id, &id));
        let (atual, novo, muda, erro) = match &r {
            Ok(regs) => {
                let (at, nv) = descrever(&cat, regs, d);
                (at, nv, !regs.is_empty(), None)
            }
            Err(e) => (None, None, false, Some(e.mensagem_usuario())),
        };
        let avisos = if a.pessoa_id.is_some() { avisos(tx, &p.alteracao, &id, d)? } else { Vec::new() };
        itens.push(ItemPrevia {
            id,
            pessoa_id: a.pessoa_id,
            nome: a.nome,
            matricula: a.matricula,
            atual,
            novo,
            muda,
            avisos,
            erro,
            versao,
        });
    }
    let mudam = itens.iter().filter(|i| i.muda).count();
    Ok(Previa { itens, mudam })
}

pub fn aplicar(
    tx: &Transaction<'_>,
    usuario_id: &str,
    papel: Papel,
    p: &PedidoLote,
) -> Result<ResultadoLote, Erro> {
    p.alteracao.conferir(papel)?;
    let d = p.alteracao.data()?;
    let ids = sem_duplicados(p.itens.iter().map(|i| i.id.clone()))?;
    let cat = pessoas::carregar_catalogo(tx)?;
    let lote_id = relogio::novo_id();
    let _lote = EmLote::iniciar(&lote_id);
    let mut itens = Vec::new();
    for id in ids {
        let item = p.itens.iter().find(|i| i.id == id).expect("id veio dos itens");
        let a = alvo(tx, p.alteracao.alvo_pessoa(), &id)?;
        let base = ItemResultado {
            id: id.clone(),
            nome: a.nome.clone(),
            situacao: SituacaoItem::Invalido,
            status: 422,
            codigo: None,
            mensagem: None,
            atual: None,
            novo: None,
        };
        if p.alteracao.versao(tx, &id)? != item.versao {
            itens.push(ItemResultado {
                situacao: SituacaoItem::Conflito,
                status: 409,
                codigo: Some("item_alterado".into()),
                mensagem: Some("este item mudou desde a prévia; gere a prévia de novo".into()),
                ..base
            });
            continue;
        }
        match no_savepoint(tx, true, || p.alteracao.aplicar(tx, usuario_id, &id)) {
            Ok(regs) => {
                let (atual, novo) = descrever(&cat, &regs, d);
                let situacao = if regs.is_empty() { SituacaoItem::SemMudanca } else { SituacaoItem::Gravado };
                itens.push(ItemResultado { situacao, status: 200, atual, novo, ..base });
            }
            Err(e) => {
                let (status, codigo) = e.status_e_codigo();
                itens.push(ItemResultado {
                    situacao: if status.as_u16() == 409 {
                        SituacaoItem::Conflito
                    } else {
                        SituacaoItem::Invalido
                    },
                    status: status.as_u16(),
                    codigo: Some(codigo.to_string()),
                    mensagem: Some(e.mensagem_usuario()),
                    ..base
                });
            }
        }
    }
    let gravados = itens.iter().filter(|i| i.situacao == SituacaoItem::Gravado).count();
    Ok(ResultadoLote { lote_id: (gravados > 0).then_some(lote_id), gravados, itens })
}

// ---------- desfazer (D17) ----------

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct Desfeito {
    /// Lote do desfazer (as linhas de auditoria da reversão levam este id).
    pub lote_id: String,
    pub revertidos: usize,
}

struct Linha {
    seq: i64,
    acao: String,
    entidade: String,
    entidade_id: String,
    antes: Value,
    depois: Value,
}

fn campo_de(l: &Linha) -> Option<String> {
    l.depois["campo"].as_str().or(l.antes["campo"].as_str()).map(str::to_string)
}

pub fn desfazer(
    tx: &Transaction<'_>,
    usuario_id: &str,
    papel: Papel,
    lote_id: &str,
) -> Result<Desfeito, Erro> {
    let mut stmt = tx.prepare(
        "SELECT seq, acao, entidade, entidade_id, antes, depois FROM auditoria WHERE lote_id = ?1 ORDER BY seq DESC",
    )?;
    let linhas: Vec<Linha> = stmt
        .query_map([lote_id], |r| {
            let j = |s: Option<String>| s.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null);
            Ok(Linha {
                seq: r.get(0)?,
                acao: r.get(1)?,
                entidade: r.get(2)?,
                entidade_id: r.get(3)?,
                antes: j(r.get(4)?),
                depois: j(r.get(5)?),
            })
        })?
        .collect::<Result<_, _>>()?;
    drop(stmt);
    if linhas.is_empty() {
        return Err(Erro::NaoEncontrado);
    }
    // Edição posterior (fora deste lote) no mesmo campo do mesmo alvo: recusa, dizendo quais.
    let mut mudaram = Vec::new();
    for l in &linhas {
        let depois: Option<i64> = match (l.entidade.as_str(), campo_de(l)) {
            ("vinculo_adicional", _) | (_, None) => tx.query_row(
                "SELECT min(seq) FROM auditoria WHERE entidade = ?1 AND entidade_id = ?2 AND seq > ?3
                   AND coalesce(lote_id, '') <> ?4",
                params![l.entidade, l.entidade_id, l.seq, lote_id],
                |r| r.get(0),
            )?,
            (_, Some(campo)) => tx.query_row(
                "SELECT min(seq) FROM auditoria WHERE entidade = ?1 AND entidade_id = ?2 AND seq > ?3
                   AND coalesce(lote_id, '') <> ?4
                   AND coalesce(json_extract(depois, '$.campo'), json_extract(antes, '$.campo')) = ?5",
                params![l.entidade, l.entidade_id, l.seq, lote_id, campo],
                |r| r.get(0),
            )?,
        };
        if depois.is_some() {
            mudaram.push(nome_do_alvo(tx, l)?);
        }
    }
    if !mudaram.is_empty() {
        mudaram.sort();
        mudaram.dedup();
        return Err(Erro::ConflitoCodigo {
            codigo: "lote_editado_depois",
            mensagem: format!(
                "não dá para desfazer: {} foi alterado depois do lote (ou o lote já foi desfeito)",
                mudaram.join(", ")
            ),
        });
    }
    let novo_lote = relogio::novo_id();
    let _lote = EmLote::iniciar(&novo_lote);
    for l in &linhas {
        reverter(tx, usuario_id, papel, l)?;
    }
    Ok(Desfeito { lote_id: novo_lote, revertidos: linhas.len() })
}

fn nome_do_alvo(conn: &Connection, l: &Linha) -> Result<String, Erro> {
    let pessoa: Option<String> = match l.entidade.as_str() {
        "pessoa" => Some(l.entidade_id.clone()),
        "vinculo" => Some(pessoas::pessoa_do_vinculo(conn, &l.entidade_id)?),
        _ => l.depois["pessoa_id"].as_str().or(l.antes["pessoa_id"].as_str()).map(str::to_string),
    };
    Ok(match pessoa {
        Some(p) => conn
            .query_row("SELECT nome FROM pessoa WHERE id = ?1", [&p], |r| r.get(0))
            .optional()?
            .unwrap_or(p),
        None => l.entidade_id.clone(),
    })
}

fn valor_campo(v: &Value) -> Result<Option<ValorCampo>, Erro> {
    if v.is_null() {
        return Ok(None);
    }
    serde_json::from_value(v.clone())
        .map(Some)
        .map_err(|e| Erro::interno(format!("valor auditado ilegível: {e}")))
}

fn reverter(tx: &Transaction<'_>, usuario_id: &str, papel: Papel, l: &Linha) -> Result<(), Erro> {
    match l.entidade.as_str() {
        "pessoa" => {
            let campo =
                campo_de(l).and_then(|c| CampoPessoa::de_str(&c)).ok_or_else(|| Erro::interno("campo"))?;
            let versao: i64 =
                tx.query_row("SELECT versao FROM pessoa WHERE id = ?1", [&l.entidade_id], |r| r.get(0))?;
            let valor = valor_campo(&l.antes["valor"])?;
            pessoas::alterar_campo(tx, usuario_id, &l.entidade_id, &AlteracaoCampo { campo, valor, versao })?;
        }
        "vinculo" if l.depois.get("linhas").is_some() => {
            let serie = campo_de(l)
                .as_deref()
                .and_then(pessoas::serie_do_campo)
                .ok_or_else(|| Erro::interno("série do lote desconhecida"))?;
            vigencias::restaurar(tx, serie, &l.entidade_id, &l.antes["linhas"], usuario_id)?;
        }
        "vinculo" => {
            let campo =
                campo_de(l).and_then(|c| CampoVinculo::de_str(&c)).ok_or_else(|| Erro::interno("campo"))?;
            let versao: i64 =
                tx.query_row("SELECT versao FROM vinculo WHERE id = ?1", [&l.entidade_id], |r| r.get(0))?;
            let valor = valor_campo(&l.antes["valor"])?;
            pessoas::alterar_campo_vinculo(
                tx,
                usuario_id,
                &l.entidade_id,
                &AlteracaoCampoVinculo { campo: Some(campo), valor, versao, ..Default::default() },
            )?;
        }
        "vinculo_adicional" if l.acao == "criacao" => {
            ficha::excluir_adicional(tx, usuario_id, &l.entidade_id)?;
        }
        "vinculo_adicional" => {
            // O lote só fecha a linha aberta anterior: volta o fim que ela tinha.
            let fim = l.antes["fim"].as_str().map(str::to_string);
            tx.execute(
                "UPDATE vinculo_adicional SET fim = ?2, versao = versao + 1, atualizado_em = ?3 WHERE id = ?1",
                params![l.entidade_id, fim, relogio::agora()],
            )?;
            ficha::auditar(
                tx,
                "correcao",
                "vinculo_adicional",
                &l.entidade_id,
                usuario_id,
                Some(l.depois.clone()),
                Some(l.antes.clone()),
            )?;
        }
        // Linhas coladas na grade de ocorrências (F2, fatia 1): só criação.
        "ocorrencia" if l.acao == "criacao" => {
            let vis = crate::pessoas::Visibilidade::de(papel);
            crate::ocorrencias::excluir_em(tx, usuario_id, vis, &l.entidade_id, None)?;
        }
        // Troca de plantão (F2, fatia 2): a perna é a ocorrência, excluída pelo braço acima.
        "ocorrencia_troca" if l.acao == "criacao" => {}
        // Importação de ocorrências (D51): desfeita, volta a cancelada (o arquivo fica livre
        // para ser enviado de novo). As ocorrências do mesmo lote são excluídas pelo braço acima.
        "importacao_lote" if l.depois["estado"] == "aplicado" => {
            tx.execute(
                "UPDATE importacao_lote SET estado = 'cancelado', versao = versao + 1 WHERE id = ?1",
                [&l.entidade_id],
            )?;
            crate::auditoria::registrar(
                tx,
                crate::auditoria::Registro {
                    acao: "mudanca",
                    entidade: "importacao_lote",
                    entidade_id: &l.entidade_id,
                    usuario_id: Some(usuario_id),
                    antes: Some(serde_json::json!({ "estado": "aplicado" })),
                    depois: Some(serde_json::json!({ "estado": "cancelado", "motivo": "desfeita" })),
                    origem: "ui",
                    ..Default::default()
                },
            )?;
        }
        outra => return Err(Erro::interno(format!("lote com entidade inesperada: {outra}"))),
    }
    Ok(())
}
