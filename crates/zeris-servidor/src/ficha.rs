//! Partes da ficha que são listas próprias (F1, fatia 1b, D29): contatos de emergência,
//! dependentes, período de experiência com prorrogações e benefícios do vínculo.
//!
//! Toda escrita grava auditoria na mesma transação, com `pessoa_id`, `classe` e `resumo` no
//! registro, para o histórico da pessoa mostrar (ou esconder, pela classe) o evento.
//!
//! [PENDENTE, D29] Nada aqui impõe limite legal de experiência ou de prorrogação: o servidor
//! só registra o que a casa informa.

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::{Date, Duration};
use zeris_dominio::ficha::{RelacaoDependente, TipoAdicional, TipoBeneficio};
use zeris_dominio::vigencia::br;
use zeris_dominio::{ClasseSensibilidade, formatar_data, ler_data};

use crate::auditoria::{self, Registro};
use crate::erro::Erro;
use crate::pessoas::{self, cpf_opcional, data_obrigatoria, data_opcional, opcional};
use crate::relogio;

// =============================================================================================
// Tipos do contrato
// =============================================================================================

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct ContatoEmergencia {
    pub id: String,
    pub nome: String,
    pub relacao: Option<String>,
    pub celular: String,
    /// 1 = primeiro a chamar.
    pub ordem: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct DadosContato {
    pub nome: String,
    #[serde(default)]
    pub relacao: Option<String>,
    pub celular: String,
    #[serde(default)]
    pub ordem: Option<i64>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct Dependente {
    pub id: String,
    pub nome: String,
    pub relacao: RelacaoDependente,
    pub data_nascimento: Option<String>,
    /// Calculada na leitura (anos completos hoje); nunca gravada.
    pub idade: Option<i64>,
    /// O valor completo só pelo "revelar" (`dependente_cpf`).
    pub cpf_mascarado: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct DadosDependente {
    pub nome: String,
    pub relacao: RelacaoDependente,
    #[serde(default)]
    pub data_nascimento: Option<String>,
    /// Na alteração: ausente ou `null` mantém o CPF gravado; texto vazio apaga.
    #[serde(default)]
    pub cpf: Option<String>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct Prorrogacao {
    pub id: String,
    pub data_prorrogacao: String,
    pub novo_termino: String,
    pub observacao: Option<String>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct ExperienciaVista {
    pub id: String,
    pub inicio: String,
    pub duracao_dias: i64,
    /// Último dia do período original (inclusive).
    pub termino: String,
    /// Último dia depois das prorrogações (inclusive).
    pub termino_atual: String,
    pub observacao: Option<String>,
    /// Mandar de volta no `PUT`; se mudou, 409 `registro_alterado`.
    pub versao: i64,
    pub prorrogacoes: Vec<Prorrogacao>,
}

/// [PENDENTE, D29] Sem limite de duração: o servidor só confere que é positiva.
#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct DadosExperiencia {
    pub inicio: String,
    pub duracao_dias: i64,
    #[serde(default)]
    pub observacao: Option<String>,
    /// Versão lida (obrigatória para alterar uma experiência já registrada).
    #[serde(default)]
    pub versao: Option<i64>,
}

/// [PENDENTE, D29] Sem limite de quantidade nem de soma: só confere que o término avança.
#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct NovaProrrogacao {
    pub data_prorrogacao: String,
    /// Novo último dia (inclusive), depois do término atual.
    pub novo_termino: String,
    #[serde(default)]
    pub observacao: Option<String>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct BeneficioVista {
    pub id: String,
    pub tipo: TipoBeneficio,
    pub modalidade: Option<String>,
    pub quantidade: Option<i64>,
    pub descricao: Option<String>,
    pub inicio: String,
    /// Exclusivo (`[inicio, fim)`); nulo = vigente.
    pub fim: Option<String>,
    pub versao: i64,
}

/// Elegibilidade e valores ficam para a F3 (D18): aqui só o registro.
#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct DadosBeneficio {
    pub tipo: TipoBeneficio,
    #[serde(default)]
    pub modalidade: Option<String>,
    #[serde(default)]
    pub quantidade: Option<i64>,
    #[serde(default)]
    pub descricao: Option<String>,
    pub inicio: String,
    #[serde(default)]
    pub fim: Option<String>,
    /// Versão lida (obrigatória na alteração).
    #[serde(default)]
    pub versao: Option<i64>,
}

/// Id do registro criado.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct IdCriado {
    pub id: String,
}

// =============================================================================================
// Apoio
// =============================================================================================

pub(crate) fn auditar(
    tx: &Transaction<'_>,
    acao: &str,
    entidade: &str,
    id: &str,
    usuario_id: &str,
    antes: Option<Value>,
    depois: Option<Value>,
) -> Result<(), Erro> {
    auditoria::registrar(
        tx,
        Registro {
            acao,
            entidade,
            entidade_id: id,
            usuario_id: Some(usuario_id),
            antes,
            depois,
            origem: "ui",
            ..Default::default()
        },
    )?;
    Ok(())
}

/// Recusa a gravação se o registro mudou depois da versão lida.
pub(crate) fn conferir_versao(vista: Option<i64>, atual: i64) -> Result<(), Erro> {
    match vista {
        None => Err(Erro::Invalido("envie a versão lida (`versao`)".into())),
        Some(v) if v != atual => Err(Erro::ConflitoCodigo {
            codigo: "registro_alterado",
            mensagem: "outra pessoa alterou este registro depois da sua leitura; recarregue".into(),
        }),
        Some(_) => Ok(()),
    }
}

/// Classe gravada no banco (o CHECK garante o valor; o erro é interno).
pub(crate) fn classe_bd(s: &str) -> Result<ClasseSensibilidade, Erro> {
    s.parse().map_err(|_| Erro::interno(format!("classe de sensibilidade desconhecida no banco: {s}")))
}

fn nome_obrigatorio(nome: &str, rotulo: &str) -> Result<String, Erro> {
    opcional(Some(nome), 120, rotulo)?.ok_or_else(|| Erro::Invalido(format!("{rotulo} é obrigatório")))
}

fn idade(nascimento: Date, hoje: Date) -> i64 {
    let mut anos = i64::from(hoje.year() - nascimento.year());
    if (hoje.month() as u8, hoje.day()) < (nascimento.month() as u8, nascimento.day()) {
        anos -= 1;
    }
    anos
}

// =============================================================================================
// Contatos de emergência (classe pessoal)
// =============================================================================================

pub fn contatos(conn: &Connection, pessoa_id: &str) -> Result<Vec<ContatoEmergencia>, Erro> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, nome, relacao, celular, ordem FROM pessoa_contato_emergencia
         WHERE pessoa_id = ?1 ORDER BY ordem, nome COLLATE NOCASE",
    )?;
    Ok(stmt
        .query_map([pessoa_id], |r| {
            Ok(ContatoEmergencia {
                id: r.get(0)?,
                nome: r.get(1)?,
                relacao: r.get(2)?,
                celular: r.get(3)?,
                ordem: r.get(4)?,
            })
        })?
        .collect::<Result<_, _>>()?)
}

struct ContatoValido {
    nome: String,
    relacao: Option<String>,
    celular: String,
    ordem: i64,
}

fn validar_contato(d: &DadosContato) -> Result<ContatoValido, Erro> {
    let celular = opcional(Some(&d.celular), 30, "celular")?
        .ok_or_else(|| Erro::Invalido("o celular do contato é obrigatório".into()))?;
    let ordem = d.ordem.unwrap_or(1);
    if !(1..=99).contains(&ordem) {
        return Err(Erro::Invalido("ordem de 1 a 99".into()));
    }
    Ok(ContatoValido {
        nome: nome_obrigatorio(&d.nome, "o nome do contato")?,
        relacao: opcional(d.relacao.as_deref(), 60, "relação")?,
        celular,
        ordem,
    })
}

fn resumo_contato(pessoa_id: &str, c: &ContatoValido) -> Value {
    let rel = c.relacao.as_deref().map(|r| format!(" ({r})")).unwrap_or_default();
    json!({
        "pessoa_id": pessoa_id,
        "classe": ClasseSensibilidade::Pessoal.como_str(),
        "resumo": format!("{}{rel}", c.nome),
        "nome": c.nome, "relacao": c.relacao, "celular": c.celular, "ordem": c.ordem,
    })
}

fn existe_pessoa(conn: &Connection, pessoa_id: &str) -> Result<(), Erro> {
    let ok: Option<i64> =
        conn.query_row("SELECT 1 FROM pessoa WHERE id = ?1", [pessoa_id], |r| r.get(0)).optional()?;
    ok.map(|_| ()).ok_or(Erro::NaoEncontrado)
}

pub fn criar_contato(
    tx: &Transaction<'_>,
    usuario_id: &str,
    pessoa_id: &str,
    d: &DadosContato,
) -> Result<IdCriado, Erro> {
    existe_pessoa(tx, pessoa_id)?;
    let c = validar_contato(d)?;
    let id = relogio::novo_id();
    tx.execute(
        "INSERT INTO pessoa_contato_emergencia (id, pessoa_id, nome, relacao, celular, ordem, criado_em, atualizado_em)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
        params![id, pessoa_id, c.nome, c.relacao, c.celular, c.ordem, relogio::agora()],
    )?;
    auditar(
        tx,
        "criacao",
        "pessoa_contato_emergencia",
        &id,
        usuario_id,
        None,
        Some(resumo_contato(pessoa_id, &c)),
    )?;
    Ok(IdCriado { id })
}

fn contato_atual(conn: &Connection, id: &str) -> Result<(String, ContatoValido), Erro> {
    conn.query_row(
        "SELECT pessoa_id, nome, relacao, celular, ordem FROM pessoa_contato_emergencia WHERE id = ?1",
        [id],
        |r| {
            Ok((
                r.get(0)?,
                ContatoValido { nome: r.get(1)?, relacao: r.get(2)?, celular: r.get(3)?, ordem: r.get(4)? },
            ))
        },
    )
    .optional()?
    .ok_or(Erro::NaoEncontrado)
}

/// Substitui os dados do contato. Devolve o id da pessoa.
pub fn alterar_contato(
    tx: &Transaction<'_>,
    usuario_id: &str,
    id: &str,
    d: &DadosContato,
) -> Result<String, Erro> {
    let (pessoa_id, antes) = contato_atual(tx, id)?;
    let c = validar_contato(d)?;
    tx.execute(
        "UPDATE pessoa_contato_emergencia SET nome = ?2, relacao = ?3, celular = ?4, ordem = ?5, atualizado_em = ?6
         WHERE id = ?1",
        params![id, c.nome, c.relacao, c.celular, c.ordem, relogio::agora()],
    )?;
    auditar(
        tx,
        "correcao",
        "pessoa_contato_emergencia",
        id,
        usuario_id,
        Some(resumo_contato(&pessoa_id, &antes)),
        Some(resumo_contato(&pessoa_id, &c)),
    )?;
    Ok(pessoa_id)
}

pub fn excluir_contato(tx: &Transaction<'_>, usuario_id: &str, id: &str) -> Result<String, Erro> {
    let (pessoa_id, antes) = contato_atual(tx, id)?;
    tx.execute("DELETE FROM pessoa_contato_emergencia WHERE id = ?1", [id])?;
    auditar(
        tx,
        "exclusao_logica",
        "pessoa_contato_emergencia",
        id,
        usuario_id,
        Some(resumo_contato(&pessoa_id, &antes)),
        None,
    )?;
    Ok(pessoa_id)
}

// =============================================================================================
// Dependentes (classe pessoal; CPF mascarado, inteiro só pelo "revelar")
// =============================================================================================

pub fn dependentes(conn: &Connection, pessoa_id: &str, hoje: Date) -> Result<Vec<Dependente>, Erro> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, nome, relacao, data_nascimento, cpf FROM pessoa_dependente
         WHERE pessoa_id = ?1 ORDER BY data_nascimento IS NULL, data_nascimento, nome COLLATE NOCASE",
    )?;
    type Bruto = (String, String, String, Option<String>, Option<String>);
    let brutos: Vec<Bruto> = stmt
        .query_map([pessoa_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
        .collect::<Result<_, _>>()?;
    Ok(brutos
        .into_iter()
        .map(|(id, nome, relacao, nascimento, cpf)| Dependente {
            id,
            nome,
            relacao: RelacaoDependente::de_codigo(&relacao).unwrap_or(RelacaoDependente::Outro),
            idade: nascimento.as_deref().and_then(|n| ler_data(n).ok()).map(|n| idade(n, hoje)),
            data_nascimento: nascimento,
            cpf_mascarado: cpf.as_deref().map(zeris_dominio::cpf::mascarar),
        })
        .collect())
}

/// CPF completo de um dependente da pessoa (para o "revelar").
pub fn cpf_do_dependente(conn: &Connection, pessoa_id: &str, id: &str) -> Result<Option<String>, Erro> {
    conn.query_row(
        "SELECT cpf FROM pessoa_dependente WHERE id = ?1 AND pessoa_id = ?2",
        [id, pessoa_id],
        |r| r.get(0),
    )
    .optional()?
    .ok_or(Erro::NaoEncontrado)
}

struct DependenteValido {
    nome: String,
    relacao: RelacaoDependente,
    nascimento: Option<String>,
    cpf: Option<String>,
}

fn resumo_dependente(pessoa_id: &str, d: &DependenteValido) -> Value {
    let nasc =
        d.nascimento.as_deref().and_then(|n| ler_data(n).ok()).map(|n| format!(", nascido(a) em {}", br(n)));
    json!({
        "pessoa_id": pessoa_id,
        "classe": ClasseSensibilidade::Pessoal.como_str(),
        "resumo": format!("{} ({}){}", d.nome, d.relacao.rotulo(), nasc.unwrap_or_default()),
        "nome": d.nome, "relacao": d.relacao.codigo(), "data_nascimento": d.nascimento,
        // Nunca o CPF inteiro na auditoria.
        "cpf": d.cpf.as_deref().map(zeris_dominio::cpf::mascarar),
    })
}

fn validar_dependente(d: &DadosDependente, cpf_atual: Option<String>) -> Result<DependenteValido, Erro> {
    let nascimento = data_opcional(d.data_nascimento.as_deref(), "nascimento do dependente")?;
    if let Some(n) = nascimento
        && n > relogio::hoje()
    {
        return Err(Erro::Invalido("o nascimento do dependente está no futuro".into()));
    }
    let cpf = match d.cpf.as_deref() {
        None => cpf_atual,
        Some(t) => cpf_opcional(Some(t))?.map(|c| c.digitos().to_string()),
    };
    Ok(DependenteValido {
        nome: nome_obrigatorio(&d.nome, "o nome do dependente")?,
        relacao: d.relacao,
        nascimento: nascimento.map(formatar_data),
        cpf,
    })
}

pub fn criar_dependente(
    tx: &Transaction<'_>,
    usuario_id: &str,
    pessoa_id: &str,
    d: &DadosDependente,
) -> Result<IdCriado, Erro> {
    existe_pessoa(tx, pessoa_id)?;
    let v = validar_dependente(d, None)?;
    let id = relogio::novo_id();
    tx.execute(
        "INSERT INTO pessoa_dependente (id, pessoa_id, nome, relacao, data_nascimento, cpf, criado_em, atualizado_em)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
        params![id, pessoa_id, v.nome, v.relacao.codigo(), v.nascimento, v.cpf, relogio::agora()],
    )?;
    auditar(
        tx,
        "criacao",
        "pessoa_dependente",
        &id,
        usuario_id,
        None,
        Some(resumo_dependente(pessoa_id, &v)),
    )?;
    Ok(IdCriado { id })
}

fn dependente_atual(conn: &Connection, id: &str) -> Result<(String, DependenteValido), Erro> {
    let (pessoa_id, nome, relacao, nascimento, cpf): (
        String,
        String,
        String,
        Option<String>,
        Option<String>,
    ) = conn
        .query_row(
            "SELECT pessoa_id, nome, relacao, data_nascimento, cpf FROM pessoa_dependente WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?
        .ok_or(Erro::NaoEncontrado)?;
    let relacao = RelacaoDependente::de_codigo(&relacao).unwrap_or(RelacaoDependente::Outro);
    Ok((pessoa_id, DependenteValido { nome, relacao, nascimento, cpf }))
}

pub fn alterar_dependente(
    tx: &Transaction<'_>,
    usuario_id: &str,
    id: &str,
    d: &DadosDependente,
) -> Result<String, Erro> {
    let (pessoa_id, antes) = dependente_atual(tx, id)?;
    let v = validar_dependente(d, antes.cpf.clone())?;
    tx.execute(
        "UPDATE pessoa_dependente SET nome = ?2, relacao = ?3, data_nascimento = ?4, cpf = ?5, atualizado_em = ?6
         WHERE id = ?1",
        params![id, v.nome, v.relacao.codigo(), v.nascimento, v.cpf, relogio::agora()],
    )?;
    auditar(
        tx,
        "correcao",
        "pessoa_dependente",
        id,
        usuario_id,
        Some(resumo_dependente(&pessoa_id, &antes)),
        Some(resumo_dependente(&pessoa_id, &v)),
    )?;
    Ok(pessoa_id)
}

pub fn excluir_dependente(tx: &Transaction<'_>, usuario_id: &str, id: &str) -> Result<String, Erro> {
    let (pessoa_id, antes) = dependente_atual(tx, id)?;
    tx.execute("DELETE FROM pessoa_dependente WHERE id = ?1", [id])?;
    auditar(
        tx,
        "exclusao_logica",
        "pessoa_dependente",
        id,
        usuario_id,
        Some(resumo_dependente(&pessoa_id, &antes)),
        None,
    )?;
    Ok(pessoa_id)
}

// =============================================================================================
// Período de experiência (classe geral)
// =============================================================================================

pub fn experiencia(conn: &Connection, vinculo_id: &str) -> Result<Option<ExperienciaVista>, Erro> {
    let base: Option<(String, String, i64, String, Option<String>, i64)> = conn
        .query_row(
            "SELECT id, inicio, duracao_dias, termino, observacao, versao FROM vinculo_experiencia WHERE vinculo_id = ?1",
            [vinculo_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )
        .optional()?;
    let Some((id, inicio, duracao_dias, termino, observacao, versao)) = base else {
        return Ok(None);
    };
    let mut stmt = conn.prepare_cached(
        "SELECT id, data_prorrogacao, novo_termino, observacao FROM vinculo_experiencia_prorrogacao
         WHERE experiencia_id = ?1 ORDER BY novo_termino, data_prorrogacao",
    )?;
    let prorrogacoes: Vec<Prorrogacao> = stmt
        .query_map([&id], |r| {
            Ok(Prorrogacao {
                id: r.get(0)?,
                data_prorrogacao: r.get(1)?,
                novo_termino: r.get(2)?,
                observacao: r.get(3)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    let termino_atual =
        prorrogacoes.last().map(|p| p.novo_termino.clone()).unwrap_or_else(|| termino.clone());
    Ok(Some(ExperienciaVista {
        id,
        inicio,
        duracao_dias,
        termino,
        termino_atual,
        observacao,
        versao,
        prorrogacoes,
    }))
}

fn resumo_experiencia(pessoa_id: &str, vinculo_id: &str, texto: String, extra: Value) -> Value {
    let mut v = json!({
        "pessoa_id": pessoa_id,
        "vinculo_id": vinculo_id,
        "classe": ClasseSensibilidade::Geral.como_str(),
        "resumo": texto,
    });
    if let (Some(o), Value::Object(e)) = (v.as_object_mut(), extra) {
        o.extend(e);
    }
    v
}

/// Registra ou corrige a experiência do vínculo. Término = início + duração − 1 (inclusive).
/// [HIPÓTESE] A contagem inclui o dia do início. Devolve o id da pessoa.
pub fn definir_experiencia(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vinculo_id: &str,
    d: &DadosExperiencia,
) -> Result<String, Erro> {
    let pessoa_id = pessoas::pessoa_do_vinculo(tx, vinculo_id)?;
    let inicio = data_obrigatoria(&d.inicio, "início da experiência")?;
    if !(1..=3650).contains(&d.duracao_dias) {
        return Err(Erro::Invalido("a duração precisa ser um número positivo de dias".into()));
    }
    let termino = inicio + Duration::days(d.duracao_dias - 1);
    let observacao = opcional(d.observacao.as_deref(), 500, "observação")?;
    let atual: Option<(String, i64, String, i64)> = tx
        .query_row(
            "SELECT id, versao, inicio, duracao_dias FROM vinculo_experiencia WHERE vinculo_id = ?1",
            [vinculo_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let texto = format!("{} dias a partir de {} (até {})", d.duracao_dias, br(inicio), br(termino));
    let dados = json!({ "inicio": formatar_data(inicio), "duracao_dias": d.duracao_dias, "termino": formatar_data(termino) });
    let agora = relogio::agora();
    match atual {
        None => {
            let id = relogio::novo_id();
            tx.execute(
                "INSERT INTO vinculo_experiencia (id, vinculo_id, inicio, duracao_dias, termino, observacao, criado_em, atualizado_em)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
                params![id, vinculo_id, formatar_data(inicio), d.duracao_dias, formatar_data(termino), observacao, agora],
            )?;
            auditar(
                tx,
                "criacao",
                "vinculo_experiencia",
                &id,
                usuario_id,
                None,
                Some(resumo_experiencia(&pessoa_id, vinculo_id, texto, dados)),
            )?;
        }
        Some((id, versao, inicio_antes, duracao_antes)) => {
            conferir_versao(d.versao, versao)?;
            let primeira: Option<String> = tx.query_row(
                "SELECT min(novo_termino) FROM vinculo_experiencia_prorrogacao WHERE experiencia_id = ?1",
                [&id],
                |r| r.get(0),
            )?;
            if let Some(m) = primeira
                && m.as_str() <= formatar_data(termino).as_str()
            {
                return Err(Erro::Invalido(
                    "há prorrogação que termina antes do novo término; corrija ou exclua a prorrogação"
                        .into(),
                ));
            }
            tx.execute(
                "UPDATE vinculo_experiencia SET inicio = ?2, duracao_dias = ?3, termino = ?4, observacao = ?5,
                        versao = versao + 1, atualizado_em = ?6 WHERE id = ?1",
                params![id, formatar_data(inicio), d.duracao_dias, formatar_data(termino), observacao, agora],
            )?;
            let antes_txt = ler_data(&inicio_antes)
                .map(|i| format!("{duracao_antes} dias a partir de {}", br(i)))
                .unwrap_or_default();
            auditar(
                tx,
                "correcao",
                "vinculo_experiencia",
                &id,
                usuario_id,
                Some(resumo_experiencia(&pessoa_id, vinculo_id, antes_txt, json!({ "versao": versao }))),
                Some(resumo_experiencia(&pessoa_id, vinculo_id, texto, dados)),
            )?;
        }
    }
    Ok(pessoa_id)
}

fn experiencia_do_vinculo(conn: &Connection, vinculo_id: &str) -> Result<(String, String), Erro> {
    conn.query_row("SELECT id, termino FROM vinculo_experiencia WHERE vinculo_id = ?1", [vinculo_id], |r| {
        Ok((r.get(0)?, r.get(1)?))
    })
    .optional()?
    .ok_or(Erro::NaoEncontrado)
}

/// Apaga a experiência (registro errado), com prorrogações e ligações de documento.
pub fn excluir_experiencia(tx: &Transaction<'_>, usuario_id: &str, vinculo_id: &str) -> Result<String, Erro> {
    let pessoa_id = pessoas::pessoa_do_vinculo(tx, vinculo_id)?;
    let (id, termino) = experiencia_do_vinculo(tx, vinculo_id)?;
    tx.execute("DELETE FROM vinculo_experiencia_prorrogacao WHERE experiencia_id = ?1", [&id])?;
    tx.execute("DELETE FROM documento_ligacao WHERE alvo_tipo = 'experiencia' AND alvo_id = ?1", [&id])?;
    tx.execute("DELETE FROM vinculo_experiencia WHERE id = ?1", [&id])?;
    let texto = format!("Experiência até {termino} excluída");
    auditar(
        tx,
        "exclusao_logica",
        "vinculo_experiencia",
        &id,
        usuario_id,
        Some(resumo_experiencia(&pessoa_id, vinculo_id, texto, json!({ "termino": termino }))),
        None,
    )?;
    Ok(pessoa_id)
}

pub fn prorrogar(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vinculo_id: &str,
    p: &NovaProrrogacao,
) -> Result<IdCriado, Erro> {
    let pessoa_id = pessoas::pessoa_do_vinculo(tx, vinculo_id)?;
    let atual = experiencia(tx, vinculo_id)?.ok_or_else(|| Erro::ConflitoCodigo {
        codigo: "sem_experiencia",
        mensagem: "registre o período de experiência antes de prorrogar".into(),
    })?;
    let data = data_obrigatoria(&p.data_prorrogacao, "data da prorrogação")?;
    let novo = data_obrigatoria(&p.novo_termino, "novo término")?;
    if formatar_data(novo) <= atual.termino_atual {
        return Err(Erro::Invalido("o novo término precisa ser depois do término atual".into()));
    }
    let observacao = opcional(p.observacao.as_deref(), 500, "observação")?;
    let id = relogio::novo_id();
    tx.execute(
        "INSERT INTO vinculo_experiencia_prorrogacao (id, experiencia_id, data_prorrogacao, novo_termino, observacao, criado_em)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![id, atual.id, formatar_data(data), formatar_data(novo), observacao, relogio::agora()],
    )?;
    tx.execute("UPDATE vinculo_experiencia SET versao = versao + 1 WHERE id = ?1", [&atual.id])?;
    let texto = format!("Experiência prorrogada até {}", br(novo));
    auditar(
        tx,
        "mudanca",
        "vinculo_experiencia",
        &atual.id,
        usuario_id,
        None,
        Some(resumo_experiencia(
            &pessoa_id,
            vinculo_id,
            texto,
            json!({ "prorrogacao_id": id, "novo_termino": formatar_data(novo), "data_prorrogacao": formatar_data(data) }),
        )),
    )?;
    Ok(IdCriado { id })
}

pub fn excluir_prorrogacao(tx: &Transaction<'_>, usuario_id: &str, id: &str) -> Result<String, Erro> {
    let (experiencia_id, vinculo_id, novo): (String, String, String) = tx
        .query_row(
            "SELECT p.experiencia_id, e.vinculo_id, p.novo_termino FROM vinculo_experiencia_prorrogacao p
             JOIN vinculo_experiencia e ON e.id = p.experiencia_id WHERE p.id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
        .ok_or(Erro::NaoEncontrado)?;
    let pessoa_id = pessoas::pessoa_do_vinculo(tx, &vinculo_id)?;
    tx.execute("DELETE FROM vinculo_experiencia_prorrogacao WHERE id = ?1", [id])?;
    tx.execute("UPDATE vinculo_experiencia SET versao = versao + 1 WHERE id = ?1", [&experiencia_id])?;
    auditar(
        tx,
        "exclusao_logica",
        "vinculo_experiencia",
        &experiencia_id,
        usuario_id,
        Some(resumo_experiencia(
            &pessoa_id,
            &vinculo_id,
            format!("Prorrogação até {novo} excluída"),
            json!({ "prorrogacao_id": id, "novo_termino": novo }),
        )),
        None,
    )?;
    Ok(pessoa_id)
}

// =============================================================================================
// Benefícios do vínculo (classe benefícios)
// =============================================================================================

pub fn beneficios(conn: &Connection, vinculo_id: &str) -> Result<Vec<BeneficioVista>, Erro> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, tipo, modalidade, quantidade, descricao, inicio, fim, versao FROM vinculo_beneficio
         WHERE vinculo_id = ?1 ORDER BY inicio DESC, tipo",
    )?;
    type Bruto = (String, String, Option<String>, Option<i64>, Option<String>, String, Option<String>, i64);
    let brutos: Vec<Bruto> = stmt
        .query_map([vinculo_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?))
        })?
        .collect::<Result<_, _>>()?;
    Ok(brutos
        .into_iter()
        .map(|(id, tipo, modalidade, quantidade, descricao, inicio, fim, versao)| BeneficioVista {
            id,
            tipo: TipoBeneficio::de_codigo(&tipo).unwrap_or(TipoBeneficio::Outro),
            modalidade,
            quantidade,
            descricao,
            inicio,
            fim,
            versao,
        })
        .collect())
}

struct BeneficioValido {
    tipo: TipoBeneficio,
    modalidade: Option<String>,
    quantidade: Option<i64>,
    descricao: Option<String>,
    inicio: String,
    fim: Option<String>,
}

fn validar_beneficio(d: &DadosBeneficio) -> Result<BeneficioValido, Erro> {
    let inicio = data_obrigatoria(&d.inicio, "início do benefício")?;
    let fim = data_opcional(d.fim.as_deref(), "fim do benefício")?;
    if fim.is_some_and(|f| f <= inicio) {
        return Err(Erro::Invalido("o fim precisa ser depois do início".into()));
    }
    if d.quantidade.is_some_and(|q| !(0..=1000).contains(&q)) {
        return Err(Erro::Invalido("quantidade de 0 a 1000".into()));
    }
    Ok(BeneficioValido {
        tipo: d.tipo,
        modalidade: opcional(d.modalidade.as_deref(), 60, "modalidade")?,
        quantidade: d.quantidade,
        descricao: opcional(d.descricao.as_deref(), 200, "descrição")?,
        inicio: formatar_data(inicio),
        fim: fim.map(formatar_data),
    })
}

fn resumo_beneficio(pessoa_id: &str, vinculo_id: &str, b: &BeneficioValido) -> Value {
    let periodo = match &b.fim {
        Some(f) => format!("de {} a {f} (exclusivo)", b.inicio),
        None => format!("desde {}", b.inicio),
    };
    json!({
        "pessoa_id": pessoa_id,
        "vinculo_id": vinculo_id,
        "classe": ClasseSensibilidade::Beneficios.como_str(),
        "resumo": format!("{} {periodo}", b.tipo.rotulo()),
        "tipo": b.tipo.codigo(), "modalidade": b.modalidade, "quantidade": b.quantidade,
        "descricao": b.descricao, "inicio": b.inicio, "fim": b.fim,
    })
}

pub fn criar_beneficio(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vinculo_id: &str,
    d: &DadosBeneficio,
) -> Result<IdCriado, Erro> {
    let pessoa_id = pessoas::pessoa_do_vinculo(tx, vinculo_id)?;
    let b = validar_beneficio(d)?;
    let id = relogio::novo_id();
    tx.execute(
        "INSERT INTO vinculo_beneficio (id, vinculo_id, tipo, modalidade, quantidade, descricao, inicio, fim, criado_em, atualizado_em)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
        params![id, vinculo_id, b.tipo.codigo(), b.modalidade, b.quantidade, b.descricao, b.inicio, b.fim, relogio::agora()],
    )?;
    auditar(
        tx,
        "criacao",
        "vinculo_beneficio",
        &id,
        usuario_id,
        None,
        Some(resumo_beneficio(&pessoa_id, vinculo_id, &b)),
    )?;
    Ok(IdCriado { id })
}

fn beneficio_atual(conn: &Connection, id: &str) -> Result<(String, i64, BeneficioValido), Erro> {
    type Bruto = (String, i64, String, Option<String>, Option<i64>, Option<String>, String, Option<String>);
    let (vinculo_id, versao, tipo, modalidade, quantidade, descricao, inicio, fim): Bruto = conn
        .query_row(
            "SELECT vinculo_id, versao, tipo, modalidade, quantidade, descricao, inicio, fim FROM vinculo_beneficio WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?)),
        )
        .optional()?
        .ok_or(Erro::NaoEncontrado)?;
    let tipo = TipoBeneficio::de_codigo(&tipo).unwrap_or(TipoBeneficio::Outro);
    Ok((vinculo_id, versao, BeneficioValido { tipo, modalidade, quantidade, descricao, inicio, fim }))
}

pub fn alterar_beneficio(
    tx: &Transaction<'_>,
    usuario_id: &str,
    id: &str,
    d: &DadosBeneficio,
) -> Result<String, Erro> {
    let (vinculo_id, versao, antes) = beneficio_atual(tx, id)?;
    conferir_versao(d.versao, versao)?;
    let pessoa_id = pessoas::pessoa_do_vinculo(tx, &vinculo_id)?;
    let b = validar_beneficio(d)?;
    tx.execute(
        "UPDATE vinculo_beneficio SET tipo = ?2, modalidade = ?3, quantidade = ?4, descricao = ?5, inicio = ?6, fim = ?7,
                versao = versao + 1, atualizado_em = ?8 WHERE id = ?1",
        params![id, b.tipo.codigo(), b.modalidade, b.quantidade, b.descricao, b.inicio, b.fim, relogio::agora()],
    )?;
    auditar(
        tx,
        "correcao",
        "vinculo_beneficio",
        id,
        usuario_id,
        Some(resumo_beneficio(&pessoa_id, &vinculo_id, &antes)),
        Some(resumo_beneficio(&pessoa_id, &vinculo_id, &b)),
    )?;
    Ok(pessoa_id)
}

pub fn excluir_beneficio(tx: &Transaction<'_>, usuario_id: &str, id: &str) -> Result<String, Erro> {
    let (vinculo_id, _, antes) = beneficio_atual(tx, id)?;
    let pessoa_id = pessoas::pessoa_do_vinculo(tx, &vinculo_id)?;
    tx.execute("DELETE FROM vinculo_beneficio WHERE id = ?1", [id])?;
    auditar(
        tx,
        "exclusao_logica",
        "vinculo_beneficio",
        id,
        usuario_id,
        Some(resumo_beneficio(&pessoa_id, &vinculo_id, &antes)),
        None,
    )?;
    Ok(pessoa_id)
}

// =============================================================================================
// Adicionais do vínculo (F1, fatia 2; classe remuneração)
// =============================================================================================

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct AdicionalVista {
    pub id: String,
    pub tipo: TipoAdicional,
    /// Texto livre, como a casa informa (ex.: o grau da insalubridade).
    pub parametros: Option<String>,
    pub observacao: Option<String>,
    pub inicio: String,
    /// Exclusivo (`[inicio, fim)`); nulo = vigente.
    pub fim: Option<String>,
    pub versao: i64,
}

/// Só registro. [PENDENTE: o cálculo de cada adicional fica para a F3.]
///
/// Na criação, uma linha aberta do mesmo tipo que começou antes é fechada na véspera da nova
/// (mudança). Qualquer outra sobreposição do mesmo tipo é recusada com 409
/// `adicional_sobreposto`. A alteração (`PATCH`) corrige no lugar.
#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct DadosAdicional {
    pub tipo: TipoAdicional,
    #[serde(default)]
    pub parametros: Option<String>,
    #[serde(default)]
    pub observacao: Option<String>,
    pub inicio: String,
    /// Exclusivo.
    #[serde(default)]
    pub fim: Option<String>,
    /// Versão lida (obrigatória na alteração).
    #[serde(default)]
    pub versao: Option<i64>,
}

pub fn adicionais(conn: &Connection, vinculo_id: &str) -> Result<Vec<AdicionalVista>, Erro> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, tipo, parametros, observacao, inicio, fim, versao FROM vinculo_adicional
         WHERE vinculo_id = ?1 ORDER BY tipo, inicio DESC",
    )?;
    type Bruto = (String, String, Option<String>, Option<String>, String, Option<String>, i64);
    let brutos: Vec<Bruto> = stmt
        .query_map([vinculo_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?))
        })?
        .collect::<Result<_, _>>()?;
    brutos
        .into_iter()
        .map(|(id, tipo, parametros, observacao, inicio, fim, versao)| {
            Ok(AdicionalVista {
                id,
                tipo: TipoAdicional::de_codigo(&tipo)
                    .ok_or_else(|| Erro::interno(format!("tipo de adicional desconhecido: {tipo}")))?,
                parametros,
                observacao,
                inicio,
                fim,
                versao,
            })
        })
        .collect()
}

struct AdicionalValido {
    tipo: TipoAdicional,
    parametros: Option<String>,
    observacao: Option<String>,
    inicio: Date,
    fim: Option<Date>,
}

fn validar_adicional(
    conn: &Connection,
    vinculo_id: &str,
    d: &DadosAdicional,
) -> Result<AdicionalValido, Erro> {
    let inicio = data_obrigatoria(&d.inicio, "início do adicional")?;
    let fim = data_opcional(d.fim.as_deref(), "fim do adicional")?;
    if fim.is_some_and(|f| f <= inicio) {
        return Err(Erro::Invalido("o fim precisa ser depois do início".into()));
    }
    // Dentro do período do vínculo (o fim do vínculo é o dia seguinte ao último dia).
    let (v_inicio, v_fim) = pessoas::periodo_do_vinculo(conn, vinculo_id)?;
    let Some(v_inicio) = v_inicio else {
        return Err(Erro::Invalido("o vínculo externo não tem adicionais".into()));
    };
    if inicio < v_inicio || v_fim.is_some_and(|vf| inicio >= vf || fim.is_none_or(|f| f > vf)) {
        return Err(Erro::Invalido("o adicional precisa caber no período do vínculo".into()));
    }
    Ok(AdicionalValido {
        tipo: d.tipo,
        parametros: opcional(d.parametros.as_deref(), 200, "parâmetros")?,
        observacao: opcional(d.observacao.as_deref(), 500, "observação")?,
        inicio,
        fim,
    })
}

fn resumo_adicional(pessoa_id: &str, vinculo_id: &str, a: &AdicionalValido) -> Value {
    let periodo = match a.fim {
        Some(f) => format!("de {} a {}", br(a.inicio), br(f.previous_day().unwrap_or(f))),
        None => format!("desde {}", br(a.inicio)),
    };
    let param = a.parametros.as_deref().map(|p| format!(" ({p})")).unwrap_or_default();
    json!({
        "pessoa_id": pessoa_id,
        "vinculo_id": vinculo_id,
        "classe": ClasseSensibilidade::Remuneracao.como_str(),
        "resumo": format!("{}{param} {periodo}", a.tipo.rotulo()),
        "tipo": a.tipo.codigo(), "parametros": a.parametros, "observacao": a.observacao,
        "inicio": formatar_data(a.inicio), "fim": a.fim.map(formatar_data),
    })
}

fn sobreposto() -> Erro {
    Erro::ConflitoCodigo {
        codigo: "adicional_sobreposto",
        mensagem: "já há este adicional no período; altere o existente ou escolha outra data".into(),
    }
}

/// Sobreposição com outra linha do mesmo tipo (exceto `exceto`).
fn conflito_adicional(
    conn: &Connection,
    vinculo_id: &str,
    a: &AdicionalValido,
    exceto: Option<&str>,
) -> Result<Option<(String, String, Option<String>)>, Erro> {
    Ok(conn
        .query_row(
            "SELECT id, inicio, fim FROM vinculo_adicional
             WHERE vinculo_id = ?1 AND tipo = ?2 AND id <> coalesce(?3, '')
               AND inicio < coalesce(?5, '9999-12-31') AND ?4 < coalesce(fim, '9999-12-31')
             ORDER BY inicio LIMIT 1",
            params![vinculo_id, a.tipo.codigo(), exceto, formatar_data(a.inicio), a.fim.map(formatar_data)],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?)
}

pub fn criar_adicional(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vinculo_id: &str,
    d: &DadosAdicional,
) -> Result<IdCriado, Erro> {
    let pessoa_id = pessoas::pessoa_do_vinculo(tx, vinculo_id)?;
    let a = validar_adicional(tx, vinculo_id, d)?;
    // Mudança: a linha aberta do mesmo tipo que começou antes fecha na véspera da nova.
    if let Some((id, inicio, fim)) = conflito_adicional(tx, vinculo_id, &a, None)? {
        let anterior_aberta = fim.is_none() && inicio < formatar_data(a.inicio);
        if !anterior_aberta {
            return Err(sobreposto());
        }
        let (_, _, antes) = adicional_atual(tx, &id)?;
        tx.execute(
            "UPDATE vinculo_adicional SET fim = ?2, versao = versao + 1, atualizado_em = ?3 WHERE id = ?1",
            params![id, formatar_data(a.inicio), relogio::agora()],
        )?;
        let antes_json = resumo_adicional(&pessoa_id, vinculo_id, &antes);
        let depois = AdicionalValido { fim: Some(a.inicio), ..antes };
        auditar(
            tx,
            "mudanca",
            "vinculo_adicional",
            &id,
            usuario_id,
            Some(antes_json),
            Some(resumo_adicional(&pessoa_id, vinculo_id, &depois)),
        )?;
        if conflito_adicional(tx, vinculo_id, &a, None)?.is_some() {
            return Err(sobreposto());
        }
    }
    let id = relogio::novo_id();
    tx.execute(
        "INSERT INTO vinculo_adicional (id, vinculo_id, tipo, parametros, observacao, inicio, fim, criado_em, atualizado_em)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
        params![
            id,
            vinculo_id,
            a.tipo.codigo(),
            a.parametros,
            a.observacao,
            formatar_data(a.inicio),
            a.fim.map(formatar_data),
            relogio::agora()
        ],
    )?;
    auditar(
        tx,
        "criacao",
        "vinculo_adicional",
        &id,
        usuario_id,
        None,
        Some(resumo_adicional(&pessoa_id, vinculo_id, &a)),
    )?;
    Ok(IdCriado { id })
}

fn adicional_atual(conn: &Connection, id: &str) -> Result<(String, i64, AdicionalValido), Erro> {
    type Bruto = (String, i64, String, Option<String>, Option<String>, String, Option<String>);
    let (vinculo_id, versao, tipo, parametros, observacao, inicio, fim): Bruto = conn
        .query_row(
            "SELECT vinculo_id, versao, tipo, parametros, observacao, inicio, fim FROM vinculo_adicional WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
        )
        .optional()?
        .ok_or(Erro::NaoEncontrado)?;
    let ler = |s: &str| ler_data(s).map_err(|e| Erro::interno(format!("data gravada inválida: {e}")));
    let tipo = TipoAdicional::de_codigo(&tipo)
        .ok_or_else(|| Erro::interno(format!("tipo de adicional desconhecido: {tipo}")))?;
    let a = AdicionalValido {
        tipo,
        parametros,
        observacao,
        inicio: ler(&inicio)?,
        fim: fim.as_deref().map(ler).transpose()?,
    };
    Ok((vinculo_id, versao, a))
}

/// Correção no lugar. Devolve o id da pessoa.
pub fn alterar_adicional(
    tx: &Transaction<'_>,
    usuario_id: &str,
    id: &str,
    d: &DadosAdicional,
) -> Result<String, Erro> {
    let (vinculo_id, versao, antes) = adicional_atual(tx, id)?;
    conferir_versao(d.versao, versao)?;
    let pessoa_id = pessoas::pessoa_do_vinculo(tx, &vinculo_id)?;
    let a = validar_adicional(tx, &vinculo_id, d)?;
    if conflito_adicional(tx, &vinculo_id, &a, Some(id))?.is_some() {
        return Err(sobreposto());
    }
    tx.execute(
        "UPDATE vinculo_adicional SET tipo = ?2, parametros = ?3, observacao = ?4, inicio = ?5, fim = ?6,
                versao = versao + 1, atualizado_em = ?7 WHERE id = ?1",
        params![
            id,
            a.tipo.codigo(),
            a.parametros,
            a.observacao,
            formatar_data(a.inicio),
            a.fim.map(formatar_data),
            relogio::agora()
        ],
    )?;
    auditar(
        tx,
        "correcao",
        "vinculo_adicional",
        id,
        usuario_id,
        Some(resumo_adicional(&pessoa_id, &vinculo_id, &antes)),
        Some(resumo_adicional(&pessoa_id, &vinculo_id, &a)),
    )?;
    Ok(pessoa_id)
}

pub fn excluir_adicional(tx: &Transaction<'_>, usuario_id: &str, id: &str) -> Result<String, Erro> {
    let (vinculo_id, _, antes) = adicional_atual(tx, id)?;
    let pessoa_id = pessoas::pessoa_do_vinculo(tx, &vinculo_id)?;
    tx.execute("DELETE FROM vinculo_adicional WHERE id = ?1", [id])?;
    auditar(
        tx,
        "exclusao_logica",
        "vinculo_adicional",
        id,
        usuario_id,
        Some(resumo_adicional(&pessoa_id, &vinculo_id, &antes)),
        None,
    )?;
    Ok(pessoa_id)
}

#[cfg(test)]
mod testes {
    use time::macros::date;

    use super::*;

    #[test]
    fn idade_em_anos_completos() {
        assert_eq!(idade(date!(2010 - 05 - 20), date!(2026 - 05 - 19)), 15);
        assert_eq!(idade(date!(2010 - 05 - 20), date!(2026 - 05 - 20)), 16);
    }

    #[test]
    fn versao_conferida() {
        assert!(conferir_versao(Some(2), 2).is_ok());
        assert!(matches!(
            conferir_versao(Some(1), 2),
            Err(Erro::ConflitoCodigo { codigo: "registro_alterado", .. })
        ));
        assert!(matches!(conferir_versao(None, 2), Err(Erro::Invalido(_))));
    }
}
