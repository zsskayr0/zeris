//! Fechamento da competência (F3, fatia 3; ADR 0008 e 0006), sem a folha do mês.
//!
//! - Rascunho → Aprovado → Enviado. Aprovar grava a v1: snapshot imutável da apuração inteira
//!   (itens, memória de cálculo, totais), em JSON canônico com SHA-256.
//! - Bloqueiam a aprovação só os itens de VA/VT em que não dá para contar os dias (sem escala, ou
//!   base sem dia) e sem valor manual. O resto é pendência, com "ciente", que não bloqueia.
//! - Depois de aprovada, M não se recalcula. O cálculo ao vivo é comparado com o snapshot:
//!   a diferença é a **deriva**, com o diff por pessoa e duas resoluções da Direção:
//!   **retificar** (versão nova; se já enviada, gera pendência de compensação = versão nova −
//!   anterior; item que não dá para recalcular mantém o valor aprovado) ou **levar para o
//!   próximo mês** (a diferença entra no cálculo de M+1, "referente a M"). Nada se compensa sozinho.

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use zeris_dominio::calendario::Competencia;
use zeris_dominio::formatar_data;

use crate::apuracao::{
    self, Apuracao, Computado, ItemApuracao, MemoriaCalculo, Rubrica, TotaisApuracao, br, mes_br, rs,
};
use crate::erro::Erro;
use crate::ficha::auditar;
use crate::livro::{self, Gravar, Meio, Natureza};
use crate::pessoas::{data_obrigatoria, opcional};
use crate::relogio;

// ---------------------------------------------------------------------------------------------
// Vistas
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum EstadoFechamento {
    Rascunho,
    Aprovado,
    Enviado,
}

impl EstadoFechamento {
    fn de_codigo(s: &str) -> Self {
        match s {
            "aprovado" => Self::Aprovado,
            "enviado" => Self::Enviado,
            _ => Self::Rascunho,
        }
    }

    fn rotulo(self) -> &'static str {
        match self {
            Self::Rascunho => "em rascunho",
            Self::Aprovado => "aprovada",
            Self::Enviado => "enviada",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct VersaoFechamento {
    pub versao: i64,
    /// Nulo na v1 (aprovação); motivo da retificação nas seguintes.
    pub motivo: Option<String>,
    /// SHA-256 do snapshot (JSON canônico).
    pub hash: String,
    pub criado_em: String,
    pub autor: Option<String>,
    pub totais: TotaisApuracao,
}

/// Impede a aprovação: não dá para contar os dias (ADR 0008).
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Bloqueio {
    pub vinculo_id: String,
    pub pessoa_id: String,
    pub nome: String,
    pub rubrica: Rubrica,
    pub texto: String,
    /// Bloqueio que o "ciente" libera: a `chave` da pendência correspondente.
    pub chave: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum TipoPendencia {
    /// Do cálculo: admissão ou desligamento no mês, sem parâmetro, sem salário...
    Pendencia,
    /// Aviso da memória de cálculo.
    Aviso,
    /// Resultado negativo (crédito a mais).
    Negativo,
    /// O calculado mudou depois do ajuste manual.
    RevisarAjuste,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Ciente {
    pub autor: Option<String>,
    pub em: String,
}

/// Pendência que não bloqueia; a Direção pode marcar "ciente".
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct PendenciaFechamento {
    /// Identifica a pendência no "ciente".
    pub chave: String,
    pub vinculo_id: String,
    pub pessoa_id: String,
    pub nome: String,
    pub rubrica: Rubrica,
    pub tipo: TipoPendencia,
    pub texto: String,
    pub ciente: Option<Ciente>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Resolucao {
    /// Versão nova da competência.
    Retificar,
    /// A diferença entra no cálculo do mês seguinte.
    Levar,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ResumoDeriva {
    pub itens: i64,
    pub total_centavos: i64,
    /// Sugestão: levar se já enviada; retificar se só aprovada.
    pub padrao: Resolucao,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Fechamento {
    pub competencia: String,
    pub estado: EstadoFechamento,
    /// Versão vigente (nula em rascunho).
    pub versao: Option<i64>,
    pub aprovado_em: Option<String>,
    pub aprovado_por: Option<String>,
    /// "Digitei na folha em": a data informada.
    pub enviado_data: Option<String>,
    pub enviado_em: Option<String>,
    pub enviado_por: Option<String>,
    /// Versão que foi enviada. Menor que `versao`: há Complemento do folha do mês.
    pub enviado_versao: Option<i64>,
    /// Totais da apuração (do snapshot vigente, depois de aprovada).
    pub totais: TotaisApuracao,
    /// Itens apurados (0: ainda não calculada).
    pub itens: i64,
    pub bloqueios: Vec<Bloqueio>,
    pub pendencias: Vec<PendenciaFechamento>,
    /// "Mudou desde a aprovação" (nulo sem deriva).
    pub deriva: Option<ResumoDeriva>,
    /// Quem teve o folha do mês mudado desde a versão aprovada (vale mesmo com `deriva` nula).
    pub folha_mudou: Vec<String>,
    pub compensacoes_abertas: i64,
    /// Vínculos ativos sem admissão: fora dos benefícios e da folha, sem bloquear os outros.
    pub admissao_a_confirmar: Vec<crate::folha::VinculoSemAdmissao>,
    /// CLT sem escala no mês: fora dos benefícios e da folha, sem bloquear os outros.
    #[serde(default)]
    pub escala_a_definir: Vec<crate::folha::VinculoSemAdmissao>,
    /// Valores com o selo "Ajustado" (itens dos benefícios e células da folha): aviso antes de
    /// aprovar, sem bloquear.
    pub ajustados: i64,
    /// Da mais nova para a mais antiga.
    pub versoes: Vec<VersaoFechamento>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SituacaoDeriva {
    /// Valor diferente do aprovado.
    Alterado,
    /// Item que não estava na versão aprovada.
    Novo,
    /// Item aprovado que deixou de valer.
    Removido,
    /// Agora com pendência e sem valor: só se resolve retificando.
    Pendente,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ItemDeriva {
    pub vinculo_id: String,
    pub pessoa_id: String,
    pub nome: String,
    pub rubrica: Rubrica,
    pub situacao: SituacaoDeriva,
    /// Valor final aprovado.
    pub antes_centavos: Option<i64>,
    /// Já levado para o mês seguinte nesta versão.
    pub levado_centavos: i64,
    /// Valor final ao vivo.
    pub depois_centavos: Option<i64>,
    /// Depois − (antes + levado).
    pub diferenca_centavos: i64,
    /// O que mudou na conta ("+ Atestado de 10/12/2026 a 11/12/2026: desconta 1 dia").
    pub mudancas: Vec<String>,
    /// Ocorrências e lançamentos que entraram, saíram ou mudaram de efeito (para link).
    pub causas: Vec<CausaDeriva>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum TipoCausa {
    Ocorrencia,
    Lancamento,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct CausaDeriva {
    pub tipo: TipoCausa,
    pub id: String,
    /// Tipo da ocorrência ("Atestado") ou natureza do lançamento.
    pub rotulo: String,
    /// Início da ocorrência ou data do lançamento.
    pub data: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Deriva {
    pub competencia: String,
    pub estado: EstadoFechamento,
    pub versao: Option<i64>,
    /// Nulo em rascunho.
    pub padrao: Option<Resolucao>,
    /// Identifica este diff: retificar e levar exigem a assinatura vista (409 `deriva_mudou`).
    pub assinatura: String,
    pub total_centavos: i64,
    pub itens: Vec<ItemDeriva>,
    /// Quem teve o folha do mês mudado desde a versão aprovada (nomes, como na folha). Só a
    /// retificação atualiza a folha; vale mesmo sem diferença de valor.
    pub folha_mudou: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct SnapshotFechamento {
    pub versao: VersaoFechamento,
    pub apuracao: Apuracao,
}

// ---------------------------------------------------------------------------------------------
// Pedidos
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct PedidoCiente {
    pub chave: String,
    /// `false` desfaz o ciente.
    pub ciente: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct PedidoEnviado {
    /// Dia em que foi digitado na folha (`YYYY-MM-DD`, não futuro).
    pub data: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct PedidoRetificar {
    pub motivo: String,
    /// `assinatura` do diff visto.
    pub assinatura: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ItemEscolhido {
    pub vinculo_id: String,
    pub rubrica: Rubrica,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct PedidoLevar {
    /// `assinatura` do diff visto.
    pub assinatura: String,
    /// Sem lista: todos os itens com valor.
    #[serde(default)]
    pub itens: Option<Vec<ItemEscolhido>>,
}

// ---------------------------------------------------------------------------------------------
// Leitura
// ---------------------------------------------------------------------------------------------

struct LinhaFechamento {
    estado: EstadoFechamento,
    versao: i64,
    aprovado_em: String,
    aprovado_por: Option<String>,
    enviado_data: Option<String>,
    enviado_em: Option<String>,
    enviado_por: Option<String>,
    enviado_versao: Option<i64>,
}

fn ler(conn: &Connection, c: Competencia) -> Result<Option<LinhaFechamento>, Erro> {
    Ok(conn
        .query_row(
            "SELECT f.estado, f.versao, f.aprovado_em, a.nome, f.enviado_data, f.enviado_em, e.nome, f.enviado_versao
               FROM fechamento f LEFT JOIN usuario a ON a.id = f.aprovado_por
               LEFT JOIN usuario e ON e.id = f.enviado_por
              WHERE f.competencia = ?1",
            [c.to_string()],
            |r| {
                Ok(LinhaFechamento {
                    estado: EstadoFechamento::de_codigo(&r.get::<_, String>(0)?),
                    versao: r.get(1)?,
                    aprovado_em: r.get(2)?,
                    aprovado_por: r.get(3)?,
                    enviado_data: r.get(4)?,
                    enviado_em: r.get(5)?,
                    enviado_por: r.get(6)?,
                    enviado_versao: r.get(7)?,
                })
            },
        )
        .optional()?
        .filter(|f| f.estado != EstadoFechamento::Rascunho))
}

fn aprovada(conn: &Connection, c: Competencia) -> Result<LinhaFechamento, Erro> {
    ler(conn, c)?.ok_or_else(|| Erro::ConflitoCodigo {
        codigo: "competencia_em_rascunho",
        mensagem: format!("a competência {} ainda não foi aprovada", mes_br(&c.to_string())),
    })
}

/// JSON canônico: chaves em ordem, sem espaços.
fn canonico(v: &Value, out: &mut String) {
    match v {
        Value::Object(m) => {
            out.push('{');
            let mut chaves: Vec<&String> = m.keys().collect();
            chaves.sort();
            for (i, k) in chaves.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&Value::String(k.clone()).to_string());
                out.push(':');
                canonico(&m[k], out);
            }
            out.push('}');
        }
        Value::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                canonico(x, out);
            }
            out.push(']');
        }
        outro => out.push_str(&outro.to_string()),
    }
}

fn json_canonico<T: Serialize>(v: &T) -> Result<String, Erro> {
    let v = serde_json::to_value(v).map_err(|e| Erro::interno(format!("snapshot: {e}")))?;
    let mut s = String::new();
    canonico(&v, &mut s);
    Ok(s)
}

fn gravar_versao(
    tx: &Transaction<'_>,
    usuario_id: &str,
    c: Competencia,
    versao: i64,
    motivo: Option<&str>,
) -> Result<String, Erro> {
    let a = apuracao::apuracao(tx, c)?;
    let conteudo = json_canonico(&a)?;
    let hash = hex::encode(Sha256::digest(conteudo.as_bytes()));
    tx.execute(
        "INSERT INTO fechamento_versao (id, competencia, versao, motivo, conteudo, hash, criado_em, criado_por)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![relogio::novo_id(), c.to_string(), versao, motivo, conteudo, hash, relogio::agora(), usuario_id],
    )?;
    crate::folha::congelar(tx, c, versao)?;
    lancar_no_extrato(tx, usuario_id, c, versao, &a)?;
    Ok(hash)
}

/// D41: grava no livro o VA, o VT e o adiantamento da versão. Na retificação entra só a
/// diferença para o que as versões anteriores já gravaram (v2 − v1); nada é estornado.
fn lancar_no_extrato(
    tx: &Transaction<'_>,
    usuario_id: &str,
    c: Competencia,
    versao: i64,
    a: &Apuracao,
) -> Result<(), Erro> {
    let comp = c.to_string();
    let mut gravado: BTreeMap<Chave, i64> = {
        let mut stmt = tx.prepare(
            "SELECT vinculo_id, natureza, sum(valor_centavos) FROM lancamento
              WHERE origem = 'fechamento' AND competencia = ?1 GROUP BY 1, 2",
        )?;
        let linhas: Vec<(String, String, i64)> =
            stmt.query_map([&comp], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?;
        linhas
            .into_iter()
            .filter_map(|(v, n, soma)| {
                Rubrica::TODAS.into_iter().find(|r| lancamento_de(*r).0.codigo() == n).map(|r| ((v, r), soma))
            })
            .collect()
    };
    let mut alvos: Vec<(Chave, i64)> = Vec::new();
    for (_, _, i) in itens_de(a) {
        let k = (i.vinculo_id.clone(), i.rubrica);
        // Item ainda sem valor (pendência): o extrato fica como está até haver um.
        let ja = gravado.remove(&k);
        let Some(valor) = i.valor_final else { continue };
        alvos.push((k, valor - ja.unwrap_or(0)));
    }
    // Deixou de existir na versão nova.
    alvos.extend(gravado.into_iter().map(|(k, soma)| (k, -soma)));
    let data = formatar_data(relogio::hoje());
    let observacao = if versao == 1 {
        "Fechamento aprovado (v1)".to_string()
    } else {
        format!("Retificação do fechamento (v{versao})")
    };
    for ((vinculo_id, rubrica), valor) in alvos {
        if valor == 0 {
            continue;
        }
        let (natureza, meio) = lancamento_de(rubrica);
        livro::gravar(
            tx,
            usuario_id,
            &Gravar {
                vinculo_id: Some(&vinculo_id),
                fornecedor_id: None,
                natureza,
                meio,
                competencia: &comp,
                data: &data,
                valor_centavos: valor,
                documento_id: None,
                observacao: Some(&observacao),
                estorno_de: None,
                fechamento_versao: Some(versao),
            },
        )?;
    }
    Ok(())
}

/// Natureza e meio da linha que o fechamento grava. O meio do adiantamento é o mesmo que a tela
/// sugere na compensação (PIX).
fn lancamento_de(r: Rubrica) -> (Natureza, Meio) {
    match r {
        Rubrica::Va => (Natureza::CreditoVa, Meio::Flash),
        Rubrica::Vt => (Natureza::CreditoVt, Meio::Gvbus),
        Rubrica::Adiantamento => (Natureza::Adiantamento, Meio::Pix),
    }
}

/// Preenche o "Como chegou" das linhas do extrato gravadas pelo fechamento.
pub(crate) fn como_chegou(conn: &Connection, linhas: &mut [livro::LancamentoVista]) -> Result<(), Erro> {
    let mut lidas: BTreeMap<(String, i64), Apuracao> = BTreeMap::new();
    for l in linhas {
        let (Some(versao), Some(vinculo_id)) = (l.fechamento_versao, l.vinculo_id.as_deref()) else {
            continue;
        };
        let k = (l.competencia.clone(), versao);
        if !lidas.contains_key(&k) {
            let c = apuracao::competencia(&l.competencia)?;
            lidas.insert(k.clone(), snapshot(conn, c, versao)?.apuracao);
        }
        l.item = lidas[&k]
            .linhas
            .iter()
            .filter(|x| x.vinculo_id == vinculo_id)
            .find_map(|x| match l.natureza {
                Natureza::CreditoVa => x.va.clone(),
                Natureza::CreditoVt => x.vt.clone(),
                Natureza::Adiantamento => x.adiantamento.clone(),
                _ => None,
            })
            .map(Box::new);
    }
    Ok(())
}

fn versoes(conn: &Connection, c: Competencia) -> Result<Vec<VersaoFechamento>, Erro> {
    let mut stmt = conn.prepare(
        "SELECT v.versao, v.motivo, v.hash, v.criado_em, u.nome, json_extract(v.conteudo, '$.totais')
           FROM fechamento_versao v LEFT JOIN usuario u ON u.id = v.criado_por
          WHERE v.competencia = ?1 ORDER BY v.versao DESC",
    )?;
    let brutos: Vec<(VersaoFechamento, String)> = stmt
        .query_map([c.to_string()], |r| {
            Ok((
                VersaoFechamento {
                    versao: r.get(0)?,
                    motivo: r.get(1)?,
                    hash: r.get(2)?,
                    criado_em: r.get(3)?,
                    autor: r.get(4)?,
                    totais: TotaisApuracao::default(),
                },
                r.get(5)?,
            ))
        })?
        .collect::<Result<_, _>>()?;
    brutos
        .into_iter()
        .map(|(mut v, totais)| {
            v.totais = serde_json::from_str(&totais).map_err(|e| Erro::interno(format!("snapshot: {e}")))?;
            Ok(v)
        })
        .collect()
}

/// O snapshot de uma versão.
pub fn snapshot(conn: &Connection, c: Competencia, versao: i64) -> Result<SnapshotFechamento, Erro> {
    let conteudo: String = conn
        .query_row(
            "SELECT conteudo FROM fechamento_versao WHERE competencia = ?1 AND versao = ?2",
            params![c.to_string(), versao],
            |r| r.get(0),
        )
        .optional()?
        .ok_or(Erro::NaoEncontrado)?;
    let mut apuracao: Apuracao =
        serde_json::from_str(&conteudo).map_err(|e| Erro::interno(format!("snapshot: {e}")))?;
    for l in &mut apuracao.linhas {
        for i in [&mut l.va, &mut l.vt, &mut l.adiantamento].into_iter().flatten() {
            i.marcar_ajustado();
        }
    }
    let versao = versoes(conn, c)?.into_iter().find(|v| v.versao == versao).ok_or(Erro::NaoEncontrado)?;
    Ok(SnapshotFechamento { versao, apuracao })
}

fn itens_de(a: &Apuracao) -> impl Iterator<Item = (&str, &str, &ItemApuracao)> {
    a.linhas.iter().flat_map(|l| {
        [&l.va, &l.vt, &l.adiantamento]
            .into_iter()
            .flatten()
            .map(move |i| (l.pessoa_id.as_str(), l.nome.as_str(), i))
    })
}

/// Não dá para contar os dias: VA/VT sem base (sem escala, sem âncora, escala sem regra) ou com
/// base vazia, e sem valor manual.
fn bloqueio_do_item(i: &ItemApuracao) -> Option<String> {
    if i.rubrica == Rubrica::Adiantamento || i.valor_final.is_some() {
        return None;
    }
    match &i.memoria.base {
        None => Some(if i.pendencias.is_empty() {
            "não é possível contar os dias".into()
        } else {
            i.pendencias.join("; ")
        }),
        Some(b) if b.dias == 0 => Some(format!("nenhum dia de trabalho em {}", mes_br(&b.competencia))),
        Some(_) => None,
    }
}

fn listar(
    conn: &Connection,
    c: Competencia,
    a: &Apuracao,
) -> Result<(Vec<Bloqueio>, Vec<PendenciaFechamento>), Erro> {
    let cientes: BTreeMap<String, Ciente> = {
        let mut stmt = conn.prepare(
            "SELECT f.chave, u.nome, f.em FROM fechamento_ciente f LEFT JOIN usuario u ON u.id = f.por
              WHERE f.competencia = ?1",
        )?;
        stmt.query_map([c.to_string()], |r| Ok((r.get(0)?, Ciente { autor: r.get(1)?, em: r.get(2)? })))?
            .collect::<Result<_, _>>()?
    };
    let mut bloqueios = Vec::new();
    let mut pendencias = Vec::new();
    for (pessoa_id, nome, i) in itens_de(a) {
        let mut textos: Vec<(TipoPendencia, String)> = Vec::new();
        match bloqueio_do_item(i) {
            Some(texto) => bloqueios.push(Bloqueio {
                vinculo_id: i.vinculo_id.clone(),
                pessoa_id: pessoa_id.to_string(),
                nome: nome.to_string(),
                rubrica: i.rubrica,
                texto,
                chave: None,
            }),
            None => textos.extend(i.pendencias.iter().map(|p| (TipoPendencia::Pendencia, p.clone()))),
        }
        textos.extend(i.memoria.avisos.iter().map(|p| (TipoPendencia::Aviso, p.clone())));
        if let Some(v) = i.valor_final.filter(|v| *v < 0) {
            textos.push((TipoPendencia::Negativo, format!("resultado negativo: {} (crédito a mais)", rs(v))));
        }
        let mut revisar_manual = None;
        if i.manual_convertido {
            let texto = format!(
                "valor manual e calculado se cruzaram: mantido {} (calculado {}, ajuste {}): revisar",
                i.valor_final.map_or_else(|| "sem valor".into(), rs),
                i.valor_calculado.map_or_else(|| "sem valor".into(), rs),
                i.ajuste.as_ref().map_or_else(|| "sem ajuste".into(), |a| rs(a.valor_centavos)),
            );
            revisar_manual = Some(texto.clone());
            textos.push((TipoPendencia::RevisarAjuste, texto));
        } else if i.base_mudou && concedido(i) {
            // Com o valor no texto, cada mudança pede um novo "ciente".
            let agora = i.valor_calculado.map_or_else(|| "sem cálculo".into(), rs);
            textos.push((
                TipoPendencia::RevisarAjuste,
                format!("o calculado mudou depois da concessão (agora {agora}): revisar"),
            ));
        } else if i.base_mudou {
            textos.push((TipoPendencia::RevisarAjuste, "o calculado mudou depois do ajuste: revisar".into()));
        }
        for (tipo, texto) in textos {
            let chave = format!("{}|{}|{}|{texto}", i.vinculo_id, i.rubrica.codigo(), codigo_tipo(tipo));
            if revisar_manual.as_deref() == Some(texto.as_str()) && !cientes.contains_key(&chave) {
                bloqueios.push(Bloqueio {
                    vinculo_id: i.vinculo_id.clone(),
                    pessoa_id: pessoa_id.to_string(),
                    nome: nome.to_string(),
                    rubrica: i.rubrica,
                    texto: texto.clone(),
                    chave: Some(chave.clone()),
                });
            }
            pendencias.push(PendenciaFechamento {
                ciente: cientes.get(&chave).cloned(),
                chave,
                vinculo_id: i.vinculo_id.clone(),
                pessoa_id: pessoa_id.to_string(),
                nome: nome.to_string(),
                rubrica: i.rubrica,
                tipo,
                texto,
            });
        }
    }
    Ok((bloqueios, pendencias))
}

fn codigo_tipo(t: TipoPendencia) -> &'static str {
    match t {
        TipoPendencia::Pendencia => "pendencia",
        TipoPendencia::Aviso => "aviso",
        TipoPendencia::Negativo => "negativo",
        TipoPendencia::RevisarAjuste => "revisar_ajuste",
    }
}

/// Estado do fechamento, com bloqueios, pendências e o resumo da deriva.
pub fn fechamento(conn: &Connection, c: Competencia) -> Result<Fechamento, Erro> {
    let f = ler(conn, c)?;
    let a = match &f {
        Some(f) => snapshot(conn, c, f.versao)?.apuracao,
        None => apuracao::apuracao(conn, c)?,
    };
    let (bloqueios, pendencias) = listar(conn, c, &a)?;
    let (deriva, folha_mudou) = match &f {
        Some(_) => {
            let d = deriva(conn, c)?;
            let resumo = (!d.itens.is_empty()).then(|| ResumoDeriva {
                itens: d.itens.len() as i64,
                total_centavos: d.total_centavos,
                padrao: d.padrao.unwrap_or(Resolucao::Retificar),
            });
            (resumo, d.folha_mudou)
        }
        None => (None, Vec::new()),
    };
    let compensacoes_abertas: i64 = conn.query_row(
        "SELECT count(*) FROM pendencia_compensacao WHERE competencia = ?1 AND estado = 'aberta'",
        [c.to_string()],
        |r| r.get(0),
    )?;
    let itens = itens_de(&a).count() as i64;
    let ajustados =
        itens_de(&a).filter(|(_, _, i)| i.ajustado).count() as i64 + crate::folha::ajustadas(conn, c)?;
    Ok(Fechamento {
        admissao_a_confirmar: crate::folha::sem_admissao(conn)?,
        escala_a_definir: crate::folha::sem_escala(conn, c)?,
        ajustados,
        competencia: c.to_string(),
        estado: f.as_ref().map_or(EstadoFechamento::Rascunho, |f| f.estado),
        versao: f.as_ref().map(|f| f.versao),
        aprovado_em: f.as_ref().map(|f| f.aprovado_em.clone()),
        aprovado_por: f.as_ref().and_then(|f| f.aprovado_por.clone()),
        enviado_data: f.as_ref().and_then(|f| f.enviado_data.clone()),
        enviado_em: f.as_ref().and_then(|f| f.enviado_em.clone()),
        enviado_por: f.as_ref().and_then(|f| f.enviado_por.clone()),
        enviado_versao: f.as_ref().and_then(|f| f.enviado_versao),
        totais: a.totais.clone(),
        itens,
        bloqueios,
        pendencias,
        deriva,
        folha_mudou,
        compensacoes_abertas,
        versoes: versoes(conn, c)?,
    })
}

// ---------------------------------------------------------------------------------------------
// Deriva
// ---------------------------------------------------------------------------------------------

type Chave = (String, Rubrica);

/// Pendência do item que não dá para recalcular e mantém o valor aprovado.
const MANTIDO: &str = "sem como recalcular na retificação: mantido o valor aprovado";

/// Não dá para recalcular o item: sem valor, ou VA/VT com a base sem dia.
fn sem_contagem(x: &Computado) -> bool {
    x.valor.is_none()
        || (x.rubrica != Rubrica::Adiantamento && x.memoria.base.as_ref().is_some_and(|b| b.dias == 0))
}

/// O item aprovado mantém o seu valor: o cálculo ao vivo não consegue contar, ou o valor foi
/// digitado à mão (somar o calculado ao valor manual contaria duas vezes).
fn mantem_o_aprovado(aprovado: &ItemApuracao, vivo: &Computado) -> bool {
    let manual = aprovado.valor_calculado.is_none();
    vivo.concedido.is_none()
        && !concedido(aprovado)
        && aprovado.valor_final.is_some()
        && (sem_contagem(vivo) || manual)
}

/// O ajuste do item veio de uma concessão de valor final.
fn concedido(i: &ItemApuracao) -> bool {
    i.ajuste.as_ref().is_some_and(|a| a.valor_concedido.is_some())
}

fn final_vivo(calc: &Computado, ajuste: Option<i64>) -> Option<i64> {
    match (calc.valor, ajuste) {
        (None, None) => None,
        (v, a) => Some(v.unwrap_or(0) + a.unwrap_or(0)),
    }
}

/// Levados para M+1 por item, na versão `versao`.
fn levados(conn: &Connection, c: Competencia, versao: i64) -> Result<BTreeMap<Chave, i64>, Erro> {
    let mut stmt = conn.prepare(
        "SELECT vinculo_id, rubrica, sum(diferenca_centavos) FROM deriva_resolucao
          WHERE competencia = ?1 AND versao = ?2 AND resolucao = 'levada' GROUP BY 1, 2",
    )?;
    let linhas: Vec<(String, String, i64)> = stmt
        .query_map(params![c.to_string(), versao], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;
    Ok(linhas.into_iter().filter_map(|(v, r, s)| Some(((v, Rubrica::de_codigo(&r)?), s))).collect())
}

fn pessoa_de(conn: &Connection, vinculo_id: &str) -> Result<(String, String), Erro> {
    Ok(conn.query_row(
        "SELECT v.pessoa_id, coalesce(nullif(trim(p.apelido), ''), p.nome)
           FROM vinculo v JOIN pessoa p ON p.id = v.pessoa_id WHERE v.id = ?1",
        [vinculo_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?)
}

/// O que mudou entre a memória aprovada e a ao vivo, em frases curtas.
fn mudancas(
    antes: Option<&MemoriaCalculo>,
    depois: Option<&MemoriaCalculo>,
) -> (Vec<String>, Vec<CausaDeriva>) {
    let vazia = MemoriaCalculo::default();
    let (a, d) = (antes.unwrap_or(&vazia), depois.unwrap_or(&vazia));
    let mut m = Vec::new();
    let mut causas = Vec::new();
    let ocorrencia = |o: &apuracao::OcorrenciaConsiderada| CausaDeriva {
        tipo: TipoCausa::Ocorrencia,
        id: o.id.clone(),
        rotulo: o.tipo.clone(),
        data: o.inicio.clone(),
    };
    let lancamento = |l: &apuracao::LancamentoConsiderado| CausaDeriva {
        tipo: TipoCausa::Lancamento,
        id: l.id.clone(),
        rotulo: l.natureza.clone(),
        data: l.data.clone(),
    };
    let periodo = |i: &str, f: &str| if i == f { br(i) } else { format!("{} a {}", br(i), br(f)) };
    let efeito = |o: &apuracao::OcorrenciaConsiderada| match o.efeito {
        apuracao::EfeitoNaConta::Soma => "soma 1 dia".to_string(),
        apuracao::EfeitoNaConta::Desconta => format!("desconta {} dia(s)", o.dias),
        apuracao::EfeitoNaConta::Ignorada => "sem efeito".to_string(),
    };
    for o in &d.ocorrencias {
        match a.ocorrencias.iter().find(|x| x.id == o.id) {
            None => {
                m.push(format!("+ {} de {}: {}", o.tipo, periodo(&o.inicio, &o.fim), efeito(o)));
                causas.push(ocorrencia(o));
            }
            Some(x) if x.dias != o.dias || x.efeito != o.efeito => {
                m.push(format!(
                    "{} de {}: {} → {}",
                    o.tipo,
                    periodo(&o.inicio, &o.fim),
                    efeito(x),
                    efeito(o)
                ));
                causas.push(ocorrencia(o));
            }
            Some(_) => {}
        }
    }
    for o in a.ocorrencias.iter().filter(|o| !d.ocorrencias.iter().any(|x| x.id == o.id)) {
        m.push(format!("− {} de {} (saiu)", o.tipo, periodo(&o.inicio, &o.fim)));
        causas.push(ocorrencia(o));
    }
    for l in d.lancamentos.iter().filter(|l| !a.lancamentos.iter().any(|x| x.id == l.id)) {
        m.push(format!("+ lançamento {} de {} ({})", l.natureza, rs(l.valor_centavos), br(&l.data)));
        causas.push(lancamento(l));
    }
    for l in a.lancamentos.iter().filter(|l| !d.lancamentos.iter().any(|x| x.id == l.id)) {
        m.push(format!("− lançamento {} de {} (saiu)", l.natureza, rs(l.valor_centavos)));
        causas.push(lancamento(l));
    }
    if let (Some(x), Some(y)) = (&a.base, &d.base)
        && x.dias != y.dias
    {
        m.push(format!("base: {} → {} dias", x.dias, y.dias));
    }
    for x in d.concessoes.iter().filter(|x| !a.concessoes.iter().any(|y| y.id == x.id)) {
        m.push(format!("concessão: {} ({})", x.texto, x.motivo));
    }
    for x in a.concessoes.iter().filter(|x| !d.concessoes.iter().any(|y| y.id == x.id)) {
        m.push(format!("concessão revogada: {}", x.texto));
    }
    for p in &d.parametros {
        if let Some(x) = a.parametros.iter().find(|x| x.chave == p.chave && x.valor != p.valor) {
            m.push(format!("{}: {} → {}", p.rotulo, x.valor, p.valor));
        }
    }
    if let (Some(x), Some(y)) = (&a.salario, &d.salario)
        && x.valor_centavos != y.valor_centavos
    {
        m.push(format!("salário: {} → {}", rs(x.valor_centavos), rs(y.valor_centavos)));
    }
    for l in d.levados.iter().filter(|l| !a.levados.iter().any(|x| x.id == l.id)) {
        m.push(format!("+ diferença levada de {}: {}", mes_br(&l.competencia), rs(l.diferenca_centavos)));
    }
    (m, causas)
}

fn assinar(itens: &[ItemDeriva]) -> Result<String, Erro> {
    let essencial: Vec<Value> = itens
        .iter()
        .map(|i| {
            json!([
                i.vinculo_id,
                i.rubrica,
                i.antes_centavos,
                i.levado_centavos,
                i.depois_centavos,
                i.diferenca_centavos
            ])
        })
        .collect();
    let s = json_canonico(&essencial)?;
    Ok(hex::encode(Sha256::digest(s.as_bytes()))[..16].to_string())
}

/// Diff do cálculo ao vivo contra a versão aprovada vigente.
pub fn deriva(conn: &Connection, c: Competencia) -> Result<Deriva, Erro> {
    let Some(f) = ler(conn, c)? else {
        return Ok(Deriva {
            competencia: c.to_string(),
            estado: EstadoFechamento::Rascunho,
            versao: None,
            padrao: None,
            assinatura: assinar(&[])?,
            total_centavos: 0,
            itens: Vec::new(),
            folha_mudou: Vec::new(),
        });
    };
    let snap = snapshot(conn, c, f.versao)?.apuracao;
    let mut antes: BTreeMap<Chave, (String, String, ItemApuracao)> = BTreeMap::new();
    for (pessoa_id, nome, i) in itens_de(&snap) {
        antes.insert((i.vinculo_id.clone(), i.rubrica), (pessoa_id.to_string(), nome.to_string(), i.clone()));
    }
    let levados = levados(conn, c, f.versao)?;
    let vivo: BTreeMap<Chave, Computado> =
        apuracao::computar(conn, c)?.into_iter().map(|x| ((x.vinculo_id.clone(), x.rubrica), x)).collect();
    let chaves: BTreeSet<Chave> = antes.keys().chain(vivo.keys()).chain(levados.keys()).cloned().collect();
    let mut itens = Vec::new();
    for k in chaves {
        let a = antes.get(&k);
        let v = vivo.get(&k);
        // O ajuste de uma concessão não se repete: vale a concessão que estiver de pé.
        let ajuste = a
            .filter(|(_, _, i)| !concedido(i))
            .and_then(|(_, _, i)| i.ajuste.as_ref().map(|j| j.valor_centavos));
        let antes_final = a.and_then(|(_, _, i)| i.valor_final);
        let mantido = matches!((a, v), (Some((_, _, i)), Some(x)) if mantem_o_aprovado(i, x));
        let depois_final = match v.and_then(|x| x.concedido.as_ref()) {
            _ if mantido => antes_final,
            Some(cc) => Some(cc.valor),
            None => v.and_then(|x| final_vivo(x, ajuste)),
        };
        let levado = levados.get(&k).copied().unwrap_or(0);
        let reconhecido = antes_final.unwrap_or(0) + levado;
        let situacao = match (a, v) {
            (None, Some(_)) => SituacaoDeriva::Novo,
            (Some(_), None) | (None, None) => SituacaoDeriva::Removido,
            (Some((_, _, i)), Some(x))
                if (mantido && i.valor_calculado.is_some() && sem_contagem(x)) || depois_final.is_none() =>
            {
                SituacaoDeriva::Pendente
            }
            _ => SituacaoDeriva::Alterado,
        };
        let mudou = match situacao {
            // Aparece uma vez, para a retificação marcar o item; depois de marcado, não volta.
            SituacaoDeriva::Pendente if mantido => {
                a.is_some_and(|(_, _, i)| !i.pendencias.iter().any(|p| p == MANTIDO))
            }
            SituacaoDeriva::Pendente => antes_final.is_some() || levado != 0,
            _ if mantido => false,
            SituacaoDeriva::Novo if depois_final.is_none() => false,
            _ => depois_final.unwrap_or(0) != reconhecido,
        };
        if !mudou {
            continue;
        }
        let (pessoa_id, nome) = match a {
            Some((p, n, _)) => (p.clone(), n.clone()),
            None => pessoa_de(conn, &k.0)?,
        };
        let (mut mudancas, causas) = mudancas(a.map(|(_, _, i)| &i.memoria), v.map(|x| &x.memoria));
        if mantido {
            mudancas.push("sem como contar os dias agora: mantém o valor aprovado".into());
        }
        itens.push(ItemDeriva {
            vinculo_id: k.0.clone(),
            pessoa_id,
            nome,
            rubrica: k.1,
            situacao,
            antes_centavos: antes_final,
            levado_centavos: levado,
            depois_centavos: depois_final,
            diferenca_centavos: if mantido { 0 } else { depois_final.unwrap_or(0) - reconhecido },
            mudancas,
            causas,
        });
    }
    itens.sort_by(|x, y| {
        crate::pessoas::normalizar_busca(&x.nome)
            .cmp(&crate::pessoas::normalizar_busca(&y.nome))
            .then(x.rubrica.cmp(&y.rubrica))
    });
    let folha = crate::folha::mudancas(conn, c)?;
    Ok(Deriva {
        competencia: c.to_string(),
        estado: f.estado,
        versao: Some(f.versao),
        padrao: Some(if f.estado == EstadoFechamento::Enviado {
            Resolucao::Levar
        } else {
            Resolucao::Retificar
        }),
        assinatura: {
            let base = assinar(&itens)?;
            if folha.is_empty() {
                base
            } else {
                let linhas: Vec<String> = folha.iter().map(|(n, m)| format!("{n}{m}")).collect();
                hex::encode(Sha256::digest(format!("{base}{}", linhas.join("\n")).as_bytes()))
            }
        },
        folha_mudou: folha.into_iter().map(|(n, _)| n).collect(),
        total_centavos: itens.iter().map(|i| i.diferenca_centavos).sum(),
        itens,
    })
}

/// `aceita_folha`: a mudança só no folha do mês também conta (retificar).
fn conferir_assinatura(d: &Deriva, vista: &str, aceita_folha: bool) -> Result<(), Erro> {
    if d.assinatura != vista.trim() {
        return Err(Erro::ConflitoCodigo {
            codigo: "deriva_mudou",
            mensagem: "o que mudou desde a aprovação mudou de novo: confira o diff e tente de novo".into(),
        });
    }
    if d.itens.is_empty() && !(aceita_folha && !d.folha_mudou.is_empty()) {
        return Err(Erro::ConflitoCodigo {
            codigo: "sem_deriva",
            mensagem: "nada mudou desde a aprovação".into(),
        });
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Ações
// ---------------------------------------------------------------------------------------------

/// Aprova a competência: grava a v1 (snapshot imutável).
pub fn aprovar(tx: &Transaction<'_>, usuario_id: &str, c: Competencia) -> Result<Fechamento, Erro> {
    if let Some(f) = ler(tx, c)? {
        return Err(Erro::ConflitoCodigo {
            codigo: "competencia_fechada",
            mensagem: format!("a competência {} já está {}", mes_br(&c.to_string()), f.estado.rotulo()),
        });
    }
    let a = apuracao::apuracao(tx, c)?;
    if a.linhas.is_empty() {
        return Err(Erro::InvalidoCodigo {
            codigo: "sem_apuracao",
            mensagem: "calcule a competência antes de aprovar".into(),
        });
    }
    // O que se aprova é o que a Direção viu: o rascunho gravado tem de bater com o cálculo ao vivo.
    let gravados: BTreeMap<Chave, &ItemApuracao> =
        itens_de(&a).map(|(_, _, i)| ((i.vinculo_id.clone(), i.rubrica), i)).collect();
    let vivo = apuracao::computar(tx, c)?;
    let igual = vivo.len() == gravados.len()
        && vivo.iter().all(|x| {
            gravados.get(&(x.vinculo_id.clone(), x.rubrica)).is_some_and(|i| {
                i.valor_calculado == x.valor && i.pendencias == x.pendencias && i.memoria == x.memoria
            })
        });
    if !igual {
        return Err(Erro::ConflitoCodigo {
            codigo: "apuracao_desatualizada",
            mensagem: "o cadastro mudou desde o último cálculo: recalcule e confira antes de aprovar".into(),
        });
    }
    let (bloqueios, _) = listar(tx, c, &a)?;
    if !bloqueios.is_empty() {
        return Err(Erro::InvalidoCodigo {
            codigo: "aprovacao_bloqueada",
            mensagem: format!(
                "{} item(ns) bloqueiam a aprovação: sem como contar os dias, ou valor manual a revisar",
                bloqueios.len()
            ),
        });
    }
    let agora = relogio::agora();
    tx.execute(
        "INSERT INTO fechamento (competencia, estado, versao, aprovado_em, aprovado_por, atualizado_em)
         VALUES (?1, 'aprovado', 1, ?2, ?3, ?2)",
        params![c.to_string(), agora, usuario_id],
    )?;
    let hash = gravar_versao(tx, usuario_id, c, 1, None)?;
    // Revisado e aprovado: daqui em diante é um ajuste como os outros.
    tx.execute(
        "UPDATE apuracao_item SET manual_convertido = 0, versao = versao + 1
          WHERE competencia = ?1 AND manual_convertido = 1",
        [c.to_string()],
    )?;
    auditar(
        tx,
        "aprovacao",
        "fechamento",
        &c.to_string(),
        usuario_id,
        None,
        Some(json!({ "versao": 1, "hash": hash, "totais": a.totais, "classe": "remuneracao" })),
    )?;
    fechamento(tx, c)
}

/// "Digitei na folha em dd/mm."
pub fn marcar_enviado(
    tx: &Transaction<'_>,
    usuario_id: &str,
    c: Competencia,
    p: &PedidoEnviado,
) -> Result<Fechamento, Erro> {
    let f = aprovada(tx, c)?;
    if f.estado != EstadoFechamento::Aprovado {
        return Err(Erro::ConflitoCodigo {
            codigo: "competencia_fechada",
            mensagem: format!("a competência {} já está {}", mes_br(&c.to_string()), f.estado.rotulo()),
        });
    }
    let data = data_obrigatoria(&p.data, "data")?;
    if data > relogio::hoje() {
        return Err(Erro::Invalido("a data do envio não pode ser futura".into()));
    }
    let agora = relogio::agora();
    tx.execute(
        "UPDATE fechamento SET estado = 'enviado', enviado_data = ?2, enviado_em = ?3, enviado_por = ?4,
                enviado_versao = versao, atualizado_em = ?3 WHERE competencia = ?1",
        params![c.to_string(), formatar_data(data), agora, usuario_id],
    )?;
    auditar(
        tx,
        "envio",
        "fechamento",
        &c.to_string(),
        usuario_id,
        Some(json!({ "estado": "aprovado" })),
        Some(json!({ "estado": "enviado", "data": formatar_data(data), "versao": f.versao })),
    )?;
    fechamento(tx, c)
}

/// Marca (ou desmarca) "ciente" numa pendência.
pub fn ciente(
    tx: &Transaction<'_>,
    usuario_id: &str,
    c: Competencia,
    p: &PedidoCiente,
) -> Result<Fechamento, Erro> {
    let atual = fechamento(tx, c)?;
    if !atual.pendencias.iter().any(|x| x.chave == p.chave) {
        return Err(Erro::InvalidoCodigo {
            codigo: "pendencia_inexistente",
            mensagem: "esta pendência não existe mais: atualize a tela".into(),
        });
    }
    if p.ciente {
        tx.execute(
            "INSERT OR IGNORE INTO fechamento_ciente (competencia, chave, por, em) VALUES (?1, ?2, ?3, ?4)",
            params![c.to_string(), p.chave, usuario_id, relogio::agora()],
        )?;
    } else {
        tx.execute(
            "DELETE FROM fechamento_ciente WHERE competencia = ?1 AND chave = ?2",
            params![c.to_string(), p.chave],
        )?;
    }
    auditar(
        tx,
        "mudanca",
        "fechamento",
        &c.to_string(),
        usuario_id,
        None,
        Some(json!({ "operacao": "ciente", "chave": p.chave, "ciente": p.ciente })),
    )?;
    fechamento(tx, c)
}

/// Devolve ao rascunho o valor, o ajuste e a memória aprovados dos itens que mantêm o valor,
/// marcados com pendência.
fn manter_aprovados(
    tx: &Transaction<'_>,
    c: Competencia,
    aprovada: &Apuracao,
    vivo: &BTreeMap<Chave, Computado>,
) -> Result<BTreeSet<Chave>, Erro> {
    let mut mantidos = BTreeSet::new();
    for (_, _, i) in itens_de(aprovada) {
        let k = (i.vinculo_id.clone(), i.rubrica);
        let Some(x) = vivo.get(&k) else { continue };
        if !mantem_o_aprovado(i, x) {
            continue;
        }
        let mut pendencias = x.pendencias.clone();
        // Valor manual que agora daria para calcular não é problema: não precisa de marca.
        if sem_contagem(x) {
            pendencias.push(MANTIDO.to_string());
        }
        let memoria = serde_json::to_string(&i.memoria).map_err(|e| Erro::interno(e.to_string()))?;
        let pendencias = serde_json::to_string(&pendencias).map_err(|e| Erro::interno(e.to_string()))?;
        tx.execute(
            "UPDATE apuracao_item SET valor_calculado = ?4, memoria = ?5, pendencias = ?6, base_mudou = 0,
                    ajuste_centavos = coalesce(?7, ajuste_centavos), ajuste_motivo = coalesce(?8, ajuste_motivo),
                    manual_convertido = 0
              WHERE vinculo_id = ?1 AND competencia = ?2 AND rubrica = ?3",
            params![
                i.vinculo_id,
                c.to_string(),
                i.rubrica.codigo(),
                i.valor_calculado,
                memoria,
                pendencias,
                i.ajuste.as_ref().filter(|a| a.valor_concedido.is_none()).map(|a| a.valor_centavos),
                i.ajuste.as_ref().filter(|a| a.valor_concedido.is_none()).map(|a| a.motivo.as_str())
            ],
        )?;
        mantidos.insert(k);
    }
    Ok(mantidos)
}

/// Retifica: recalcula M, grava a versão seguinte e resolve a deriva. Se a competência já foi
/// enviada, cada item que mudou vira pendência de compensação (versão nova − anterior).
pub fn retificar(
    tx: &Transaction<'_>,
    usuario_id: &str,
    c: Competencia,
    p: &PedidoRetificar,
) -> Result<Fechamento, Erro> {
    let f = aprovada(tx, c)?;
    let motivo = opcional(Some(&p.motivo), 500, "motivo")?.ok_or_else(|| Erro::InvalidoCodigo {
        codigo: "motivo_obrigatorio",
        mensagem: "informe o motivo da retificação".into(),
    })?;
    let d = deriva(tx, c)?;
    conferir_assinatura(&d, &p.assinatura, true)?;
    let antes = snapshot(tx, c, f.versao)?.apuracao;
    let levados = levados(tx, c, f.versao)?;
    let vivo: BTreeMap<Chave, Computado> =
        apuracao::computar(tx, c)?.into_iter().map(|x| ((x.vinculo_id.clone(), x.rubrica), x)).collect();
    apuracao::gravar_calculo(tx, usuario_id, c)?;
    let mantidos = manter_aprovados(tx, c, &antes, &vivo)?;
    // O que já foi levado para M+1 fica fora da versão nova: vira ajuste negativo, com motivo.
    let destino = mes_br(&c.proxima().to_string());
    let agora = relogio::agora();
    let ajustar_levados = levados.iter().filter(|(k, l)| **l != 0 && !mantidos.contains(*k));
    for ((vinculo_id, rubrica), levado) in ajustar_levados {
        let atual: Option<(String, Option<i64>, Option<String>)> = tx
            .query_row(
                "SELECT id, ajuste_centavos, ajuste_motivo FROM apuracao_item
                  WHERE vinculo_id = ?1 AND competencia = ?2 AND rubrica = ?3",
                params![vinculo_id, c.to_string(), rubrica.codigo()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((id, ajuste, motivo_antes)) = atual else { continue };
        let novo = ajuste.unwrap_or(0) - levado;
        let texto = format!("{} levado para {destino} (deriva da v{})", rs(*levado), f.versao);
        let motivo_novo: String = match motivo_antes {
            Some(m) => format!("{m}; {texto}"),
            None => texto,
        }
        .chars()
        .take(300)
        .collect();
        if novo == 0 {
            tx.execute(
                "UPDATE apuracao_item SET ajuste_centavos = NULL, ajuste_motivo = NULL, ajuste_por = NULL,
                        ajuste_em = NULL, versao = versao + 1 WHERE id = ?1",
                [&id],
            )?;
        } else {
            tx.execute(
                "UPDATE apuracao_item SET ajuste_centavos = ?2, ajuste_motivo = ?3, ajuste_por = ?4, ajuste_em = ?5,
                        versao = versao + 1 WHERE id = ?1",
                params![id, novo, motivo_novo, usuario_id, agora],
            )?;
        }
    }
    let nova = f.versao + 1;
    let hash = gravar_versao(tx, usuario_id, c, nova, Some(&motivo))?;
    tx.execute(
        "UPDATE fechamento SET versao = ?2, atualizado_em = ?3 WHERE competencia = ?1",
        params![c.to_string(), nova, agora],
    )?;
    for i in &d.itens {
        tx.execute(
            "INSERT INTO deriva_resolucao (id, competencia, versao, vinculo_id, rubrica, antes_centavos,
                    depois_centavos, diferenca_centavos, resolucao, versao_nova, criado_em, criado_por)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'retificada', ?9, ?10, ?11)",
            params![
                relogio::novo_id(),
                c.to_string(),
                f.versao,
                i.vinculo_id,
                i.rubrica.codigo(),
                i.antes_centavos,
                i.depois_centavos,
                i.diferenca_centavos,
                nova,
                agora,
                usuario_id
            ],
        )?;
    }
    let mut compensacoes = 0;
    if f.estado == EstadoFechamento::Enviado {
        let depois = snapshot(tx, c, nova)?.apuracao;
        let finais = |a: &Apuracao| -> BTreeMap<Chave, Option<i64>> {
            itens_de(a).map(|(_, _, i)| ((i.vinculo_id.clone(), i.rubrica), i.valor_final)).collect()
        };
        let (v1, v2) = (finais(&antes), finais(&depois));
        let chaves: BTreeSet<&Chave> = v1.keys().chain(v2.keys()).collect();
        for k in chaves {
            let (a, b) = (v1.get(k).copied().flatten(), v2.get(k).copied());
            // Item que segue sem valor (pendência): a compensação espera o valor manual.
            let previsto = match b {
                Some(None) => continue,
                Some(Some(v)) => v,
                None => 0,
            };
            let anterior = a.unwrap_or(0);
            if previsto == anterior {
                continue;
            }
            compensacoes += gerar_compensacao(tx, usuario_id, c, nova, &k.0, k.1, (anterior, previsto))?;
        }
    }
    auditar(
        tx,
        "correcao",
        "fechamento",
        &c.to_string(),
        usuario_id,
        Some(json!({ "versao": f.versao })),
        Some(json!({ "operacao": "retificacao", "versao": nova, "hash": hash, "motivo": motivo,
                     "itens": d.itens.len(), "compensacoes": compensacoes, "classe": "remuneracao" })),
    )?;
    fechamento(tx, c)
}

/// Compensação = versão nova − versão aprovada anterior (o que foi enviado). Se o item já tem
/// pendência aberta, a nova a absorve: fica uma só, com o total ainda por acertar.
fn gerar_compensacao(
    tx: &Transaction<'_>,
    usuario_id: &str,
    c: Competencia,
    versao: i64,
    vinculo_id: &str,
    r: Rubrica,
    (anterior, previsto): (i64, i64),
) -> Result<i64, Erro> {
    let agora = relogio::agora();
    let aberto: i64 = tx.query_row(
        "SELECT coalesce(sum(valor_centavos), 0) FROM pendencia_compensacao
          WHERE competencia = ?1 AND vinculo_id = ?2 AND rubrica = ?3 AND estado = 'aberta'",
        params![c.to_string(), vinculo_id, r.codigo()],
        |x| x.get(0),
    )?;
    tx.execute(
        "UPDATE pendencia_compensacao SET estado = 'substituida', resolvida_em = ?4, resolvida_por = ?5
          WHERE competencia = ?1 AND vinculo_id = ?2 AND rubrica = ?3 AND estado = 'aberta'",
        params![c.to_string(), vinculo_id, r.codigo(), agora, usuario_id],
    )?;
    let anterior = anterior - aberto;
    let valor = previsto - anterior;
    if valor == 0 {
        return Ok(0);
    }
    tx.execute(
        "INSERT INTO pendencia_compensacao (id, competencia, versao, vinculo_id, rubrica, anterior_centavos,
                previsto_centavos, valor_centavos, criado_em, criado_por)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            relogio::novo_id(),
            c.to_string(),
            versao,
            vinculo_id,
            r.codigo(),
            anterior,
            previsto,
            valor,
            agora,
            usuario_id
        ],
    )?;
    Ok(1)
}

/// Leva a diferença para o mês seguinte: M não muda; o item entra no cálculo de M+1,
/// "referente a M".
pub fn levar(
    tx: &Transaction<'_>,
    usuario_id: &str,
    c: Competencia,
    p: &PedidoLevar,
) -> Result<Deriva, Erro> {
    let f = aprovada(tx, c)?;
    let d = deriva(tx, c)?;
    conferir_assinatura(&d, &p.assinatura, false)?;
    let escolhidos: Vec<&ItemDeriva> = match &p.itens {
        None => d.itens.iter().filter(|i| i.situacao != SituacaoDeriva::Pendente).collect(),
        Some(lista) => {
            let mut v = Vec::new();
            for e in lista {
                let i = d
                    .itens
                    .iter()
                    .find(|i| i.vinculo_id == e.vinculo_id && i.rubrica == e.rubrica)
                    .ok_or_else(|| Erro::InvalidoCodigo {
                        codigo: "item_sem_deriva",
                        mensagem: "um dos itens escolhidos não mudou desde a aprovação".into(),
                    })?;
                if i.situacao == SituacaoDeriva::Pendente {
                    return Err(Erro::InvalidoCodigo {
                        codigo: "deriva_sem_valor",
                        mensagem: format!(
                            "{}: sem como recalcular o item; só se resolve retificando",
                            i.nome
                        ),
                    });
                }
                v.push(i);
            }
            v
        }
    };
    if escolhidos.is_empty() {
        return Err(Erro::ConflitoCodigo {
            codigo: "sem_deriva",
            mensagem: "nenhum item com valor para levar ao mês seguinte".into(),
        });
    }
    let destino = c.proxima().to_string();
    let agora = relogio::agora();
    for i in &escolhidos {
        tx.execute(
            "INSERT INTO deriva_resolucao (id, competencia, versao, vinculo_id, rubrica, antes_centavos,
                    depois_centavos, diferenca_centavos, resolucao, destino, criado_em, criado_por)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'levada', ?9, ?10, ?11)",
            params![
                relogio::novo_id(),
                c.to_string(),
                f.versao,
                i.vinculo_id,
                i.rubrica.codigo(),
                i.antes_centavos,
                i.depois_centavos,
                i.diferenca_centavos,
                destino,
                agora,
                usuario_id
            ],
        )?;
    }
    auditar(
        tx,
        "mudanca",
        "fechamento",
        &c.to_string(),
        usuario_id,
        None,
        Some(json!({ "operacao": "levar_deriva", "versao": f.versao, "destino": destino,
                     "itens": escolhidos.len(),
                     "total_centavos": escolhidos.iter().map(|i| i.diferenca_centavos).sum::<i64>(),
                     "classe": "remuneracao" })),
    )?;
    deriva(tx, c)
}

// ---------------------------------------------------------------------------------------------
// Pendência de compensação
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum EstadoCompensacao {
    Aberta,
    Lancada,
    Dispensada,
    /// Uma retificação seguinte refez a conta do mesmo item.
    Substituida,
}

impl EstadoCompensacao {
    fn codigo(self) -> &'static str {
        match self {
            Self::Aberta => "aberta",
            Self::Lancada => "lancada",
            Self::Dispensada => "dispensada",
            Self::Substituida => "substituida",
        }
    }

    fn de_codigo(s: &str) -> Self {
        match s {
            "lancada" => Self::Lancada,
            "dispensada" => Self::Dispensada,
            "substituida" => Self::Substituida,
            _ => Self::Aberta,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct LancamentoCompensacao {
    pub id: String,
    pub competencia: String,
    pub data: String,
    pub meio: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Compensacao {
    pub id: String,
    /// Competência retificada.
    pub competencia: String,
    pub versao: i64,
    pub vinculo_id: String,
    pub pessoa_id: String,
    pub nome: String,
    pub rubrica: Rubrica,
    /// Valor da versão aprovada anterior (o que foi enviado; com pendência aberta, o já
    /// acertado).
    pub anterior_centavos: i64,
    /// Valor final da versão retificada.
    pub previsto_centavos: i64,
    /// Previsto − anterior: positivo, a pagar; negativo, a descontar.
    pub valor_centavos: i64,
    pub estado: EstadoCompensacao,
    pub lancamento: Option<LancamentoCompensacao>,
    /// Motivo da dispensa.
    pub motivo: Option<String>,
    pub resolvida_em: Option<String>,
    pub resolvida_por: Option<String>,
    pub criado_em: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct FiltroCompensacoes {
    /// `aberta`, `lancada`, `dispensada` ou `substituida`; sem filtro, todas.
    pub estado: Option<EstadoCompensacao>,
    pub pessoa_id: Option<String>,
    /// Competência retificada (`YYYY-MM`).
    pub competencia: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct PedidoLancarCompensacao {
    /// Competência futura em que entra (`YYYY-MM`, depois da retificada).
    pub competencia: String,
    pub data: String,
    pub meio: Meio,
    #[serde(default)]
    pub observacao: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct PedidoDispensar {
    pub motivo: String,
}

const SELECT_COMPENSACAO: &str =
    "SELECT p.id, p.competencia, p.versao, p.vinculo_id, v.pessoa_id, coalesce(nullif(trim(pe.apelido), ''), pe.nome),
        p.rubrica, p.anterior_centavos, p.previsto_centavos, p.valor_centavos, p.estado, l.id, l.competencia,
        l.data, l.meio, p.motivo, p.resolvida_em, u.nome, p.criado_em
     FROM pendencia_compensacao p JOIN vinculo v ON v.id = p.vinculo_id JOIN pessoa pe ON pe.id = v.pessoa_id
     LEFT JOIN lancamento l ON l.id = p.lancamento_id LEFT JOIN usuario u ON u.id = p.resolvida_por";

fn de_linha(r: &rusqlite::Row<'_>) -> rusqlite::Result<Compensacao> {
    let lancamento_id: Option<String> = r.get(11)?;
    Ok(Compensacao {
        id: r.get(0)?,
        competencia: r.get(1)?,
        versao: r.get(2)?,
        vinculo_id: r.get(3)?,
        pessoa_id: r.get(4)?,
        nome: r.get(5)?,
        rubrica: Rubrica::de_codigo(&r.get::<_, String>(6)?).unwrap_or(Rubrica::Va),
        anterior_centavos: r.get(7)?,
        previsto_centavos: r.get(8)?,
        valor_centavos: r.get(9)?,
        estado: EstadoCompensacao::de_codigo(&r.get::<_, String>(10)?),
        lancamento: match lancamento_id {
            Some(id) => Some(LancamentoCompensacao {
                id,
                competencia: r.get(12)?,
                data: r.get(13)?,
                meio: r.get(14)?,
            }),
            None => None,
        },
        motivo: r.get(15)?,
        resolvida_em: r.get(16)?,
        resolvida_por: r.get(17)?,
        criado_em: r.get(18)?,
    })
}

pub fn compensacao(conn: &Connection, id: &str) -> Result<Compensacao, Erro> {
    conn.query_row(&format!("{SELECT_COMPENSACAO} WHERE p.id = ?1"), [id], de_linha)
        .optional()?
        .ok_or(Erro::NaoEncontrado)
}

pub fn compensacoes(conn: &Connection, f: &FiltroCompensacoes) -> Result<Vec<Compensacao>, Erro> {
    let competencia = f.competencia.as_deref().map(apuracao::competencia).transpose()?.map(|c| c.to_string());
    let mut stmt = conn.prepare(&format!(
        "{SELECT_COMPENSACAO} WHERE (?1 IS NULL OR p.estado = ?1) AND (?2 IS NULL OR v.pessoa_id = ?2)
           AND (?3 IS NULL OR p.competencia = ?3)
         ORDER BY p.estado = 'aberta' DESC, p.competencia DESC, 6 COLLATE NOCASE, p.rubrica, p.criado_em DESC"
    ))?;
    let v = stmt
        .query_map(params![f.estado.map(EstadoCompensacao::codigo), f.pessoa_id, competencia], de_linha)?
        .collect::<Result<_, _>>()?;
    Ok(v)
}

fn exigir_aberta(c: &Compensacao) -> Result<(), Erro> {
    if c.estado != EstadoCompensacao::Aberta {
        return Err(Erro::ConflitoCodigo {
            codigo: "compensacao_resolvida",
            mensagem: "esta compensação já foi resolvida".into(),
        });
    }
    Ok(())
}

/// Lança a compensação numa competência futura (natureza `compensacao`, com o sinal do valor).
pub fn lancar_compensacao(
    tx: &Transaction<'_>,
    usuario_id: &str,
    id: &str,
    p: &PedidoLancarCompensacao,
) -> Result<Compensacao, Erro> {
    let comp = compensacao(tx, id)?;
    exigir_aberta(&comp)?;
    let destino = livro::competencia_valida(&p.competencia)?;
    if destino <= comp.competencia {
        return Err(Erro::Invalido(format!(
            "lance numa competência depois de {}",
            mes_br(&comp.competencia)
        )));
    }
    let data = formatar_data(data_obrigatoria(&p.data, "data")?);
    let padrao = format!(
        "Compensação de {} {} (v{})",
        comp.rubrica.codigo().to_uppercase(),
        mes_br(&comp.competencia),
        comp.versao
    );
    let observacao = opcional(p.observacao.as_deref(), 500, "observação")?.unwrap_or(padrao);
    let lancamento_id = livro::gravar(
        tx,
        usuario_id,
        &Gravar {
            vinculo_id: Some(&comp.vinculo_id),
            fornecedor_id: None,
            natureza: Natureza::Compensacao,
            meio: p.meio,
            competencia: &destino,
            data: &data,
            valor_centavos: comp.valor_centavos,
            documento_id: None,
            observacao: Some(&observacao),
            estorno_de: None,
            fechamento_versao: None,
        },
    )?;
    tx.execute(
        "UPDATE pendencia_compensacao SET estado = 'lancada', lancamento_id = ?2, resolvida_em = ?3, resolvida_por = ?4
          WHERE id = ?1",
        params![id, lancamento_id, relogio::agora(), usuario_id],
    )?;
    auditar(
        tx,
        "mudanca",
        "pendencia_compensacao",
        id,
        usuario_id,
        Some(json!({ "estado": "aberta" })),
        Some(json!({ "estado": "lancada", "lancamento_id": lancamento_id, "competencia": destino,
                     "classe": "remuneracao" })),
    )?;
    compensacao(tx, id)
}

/// Dispensa a compensação, com motivo.
pub fn dispensar_compensacao(
    tx: &Transaction<'_>,
    usuario_id: &str,
    id: &str,
    p: &PedidoDispensar,
) -> Result<Compensacao, Erro> {
    let comp = compensacao(tx, id)?;
    exigir_aberta(&comp)?;
    let motivo = opcional(Some(&p.motivo), 500, "motivo")?.ok_or_else(|| Erro::InvalidoCodigo {
        codigo: "motivo_obrigatorio",
        mensagem: "informe o motivo da dispensa".into(),
    })?;
    tx.execute(
        "UPDATE pendencia_compensacao SET estado = 'dispensada', motivo = ?2, resolvida_em = ?3, resolvida_por = ?4
          WHERE id = ?1",
        params![id, motivo, relogio::agora(), usuario_id],
    )?;
    auditar(
        tx,
        "mudanca",
        "pendencia_compensacao",
        id,
        usuario_id,
        Some(json!({ "estado": "aberta" })),
        Some(json!({ "estado": "dispensada", "motivo": motivo, "classe": "remuneracao" })),
    )?;
    compensacao(tx, id)
}

/// O estorno de um lançamento de compensação reabre a pendência.
pub(crate) fn reabrir_compensacao(
    tx: &Transaction<'_>,
    usuario_id: &str,
    lancamento_id: &str,
) -> Result<(), Erro> {
    let id: Option<String> = tx
        .query_row("SELECT id FROM pendencia_compensacao WHERE lancamento_id = ?1", [lancamento_id], |r| {
            r.get(0)
        })
        .optional()?;
    let Some(id) = id else { return Ok(()) };
    tx.execute(
        "UPDATE pendencia_compensacao SET estado = 'aberta', lancamento_id = NULL, resolvida_em = NULL,
                resolvida_por = NULL WHERE id = ?1",
        [&id],
    )?;
    auditar(
        tx,
        "reabertura",
        "pendencia_compensacao",
        &id,
        usuario_id,
        Some(json!({ "estado": "lancada", "lancamento_id": lancamento_id })),
        Some(json!({ "estado": "aberta", "operacao": "estorno", "classe": "remuneracao" })),
    )?;
    Ok(())
}
