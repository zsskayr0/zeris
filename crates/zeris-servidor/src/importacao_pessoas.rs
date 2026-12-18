//! `zeris pessoas importar <arquivo.csv>`: pessoas e vínculos em massa, uma linha por vínculo.
//! Tudo numa transação (uma linha com erro e nada é gravado), auditado com `origem = cli` em
//! nome de um usuário Direção. Só preenche o que está vazio: o que diverge é relatado e não é
//! sobrescrito, e rodar o mesmo arquivo de novo não muda nada.
//!
//! **O relatório nunca leva nome nem CPF**: a saída pode ir parar em log.

use std::collections::{BTreeSet, HashMap, HashSet};

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior};
use zeris_dominio::cpf::Cpf;
use zeris_dominio::vinculo::TipoVinculo;
use zeris_dominio::{formatar_data, ler_data};

use crate::auditoria::{ComOrigem, EmLote};
use crate::erro::Erro;
use crate::importacao_cargos::{autor_direcao, campos, conferir_versao, reais_em_centavos};
use crate::pessoas::{
    self, CampoPessoa, CampoVinculo, CorrecaoAdmissao, Desligamento, Efeito, Elegibilidade, NovaPessoa,
    NovoVinculo, Readmissao, TipoEscala, Turno, ValorVinculo, normalizar_busca, sim_ou_nao,
};
use crate::relogio;

/// Colunas do vínculo tratadas aqui; as demais são campos da pessoa ou do vínculo.
const DO_VINCULO: &[&str] = &[
    "matricula",
    "regime",
    "admissao",
    "situacao",
    "desligamento",
    "ultima_informacao",
    "motivo_desligamento",
    "cargo",
    "cargo_confianca",
    "departamento",
    "escala",
    "plantao",
    "turno",
    "sindicato",
    "salario_individual",
    "recebe_va",
    "recebe_vt",
    "recebe_adiantamento",
];

const CAMPOS_VINCULO: &[CampoVinculo] = &[
    CampoVinculo::CodigoContabilidade,
    CampoVinculo::Especialidade,
    CampoVinculo::InicioAtividades,
    CampoVinculo::PrimeiroEmprego,
    CampoVinculo::AsoData,
];

/// Ordem do modelo: o essencial primeiro, o resto opcional.
const PRINCIPAIS: &[&str] = &[
    "matricula",
    "nome",
    "cpf",
    "nascimento",
    "admissao",
    "situacao",
    "desligamento",
    "motivo_desligamento",
    "cargo",
    "departamento",
    "escala",
    "plantao",
    "regime",
    "recebe_va",
    "recebe_vt",
];

fn colunas_aceitas() -> Vec<&'static str> {
    let mut v = PRINCIPAIS.to_vec();
    let resto = DO_VINCULO
        .iter()
        .copied()
        .chain(CAMPOS_VINCULO.iter().map(|c| c.como_str()))
        .chain(CampoPessoa::TODOS.iter().map(|c| c.como_str()));
    for c in resto {
        if !v.contains(&c) {
            v.push(c);
        }
    }
    v
}

/// Cabeçalho completo e uma linha fictícia.
pub fn modelo() -> String {
    let exemplo = |c: &str| match c {
        "matricula" => "900",
        "nome" => "Pessoa Fictícia de Exemplo",
        "nascimento" => "31/01/1990",
        "admissao" => "02/02/2026",
        "cargo" => "Nome de um cargo cadastrado",
        "escala" => "12x36",
        "plantao" => "Código ou nome de um plantão cadastrado",
        "regime" => "clt",
        "recebe_va" | "recebe_vt" => "sim",
        _ => "",
    };
    let colunas = colunas_aceitas();
    let linha: Vec<&str> = colunas.iter().map(|c| exemplo(c)).collect();
    format!("{}\n{}\n", colunas.join(";"), linha.join(";"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Situacao {
    Criada,
    Completada,
    JaExiste,
    /// Colunas em que o cadastro tem outro valor (o que estava vazio foi preenchido).
    Diverge(Vec<String>),
    Erro(String),
}

#[derive(Debug, Clone)]
pub struct Linha {
    /// Linha do arquivo (o cabeçalho é a 1).
    pub numero: usize,
    pub matricula: Option<i64>,
    pub situacao: Situacao,
}

#[derive(Debug, Clone)]
pub struct Relatorio {
    pub linhas: Vec<Linha>,
    /// Gravado de fato (não simulado e sem erro).
    pub aplicado: bool,
    pub lote_id: String,
}

impl Relatorio {
    pub fn erros(&self) -> usize {
        self.linhas.iter().filter(|l| matches!(l.situacao, Situacao::Erro(_))).count()
    }
}

struct Registro {
    numero: usize,
    campos: HashMap<String, String>,
}

impl Registro {
    fn get(&self, c: &str) -> Option<&str> {
        self.campos.get(c).map(String::as_str)
    }
}

fn invalido(m: impl Into<String>) -> Erro {
    Erro::Invalido(m.into())
}

fn ler_csv(texto: &str) -> Result<Vec<Registro>, Erro> {
    let texto = texto.trim_start_matches('\u{feff}');
    let mut linhas = texto.lines().enumerate().filter(|(_, l)| !l.trim().is_empty());
    let (_, cabecalho) = linhas.next().ok_or_else(|| invalido("arquivo vazio"))?;
    let colunas: Vec<String> = campos(cabecalho, ';').iter().map(|c| c.trim().to_lowercase()).collect();
    let aceitas = colunas_aceitas();
    let mut vistas = HashSet::new();
    for (i, c) in colunas.iter().enumerate() {
        // Sem repetir o texto: um cabeçalho trocado por dados poderia mostrar um nome.
        if !aceitas.contains(&c.as_str()) {
            return Err(invalido(format!(
                "coluna {} do cabeçalho desconhecida (separador `;`; veja `zeris pessoas modelo`)",
                i + 1
            )));
        }
        if !vistas.insert(c) {
            return Err(invalido(format!("coluna repetida: {c}")));
        }
    }
    if !colunas.iter().any(|c| c == "nome") || !colunas.iter().any(|c| c == "regime") {
        return Err(invalido("o cabeçalho precisa das colunas nome e regime"));
    }
    let mut saida = Vec::new();
    for (n, l) in linhas {
        let valores = campos(l, ';');
        if valores.len() > colunas.len() {
            return Err(invalido(format!("linha {}: mais campos que o cabeçalho", n + 1)));
        }
        let campos = colunas
            .iter()
            .cloned()
            .zip(valores.into_iter().map(|v| v.trim().to_string()))
            .filter(|(_, v)| !v.is_empty())
            .collect();
        saida.push(Registro { numero: n + 1, campos });
    }
    if saida.len() > 1000 {
        return Err(invalido("no máximo 1000 linhas por arquivo"));
    }
    Ok(saida)
}

/// `DD/MM/AAAA` (ou `AAAA-MM-DD`) → `AAAA-MM-DD`. A mensagem não repete o que veio.
fn data(s: &str, coluna: &str) -> Result<String, Erro> {
    let iso = match s.split('/').collect::<Vec<_>>().as_slice() {
        [d, m, a] if a.len() == 4 => format!("{a}-{m:0>2}-{d:0>2}"),
        _ => s.to_string(),
    };
    ler_data(&iso)
        .map(formatar_data)
        .map_err(|_| invalido(format!("{coluna}: data inválida (use DD/MM/AAAA)")))
}

fn matricula(r: &Registro) -> Result<Option<i64>, Erro> {
    r.get("matricula")
        .map(|m| {
            m.trim_start_matches('#').parse::<i64>().map_err(|_| invalido("matrícula: informe um número"))
        })
        .transpose()
}

fn tipo_vinculo(s: &str) -> Result<TipoVinculo, Erro> {
    match normalizar_busca(s).as_str() {
        "clt" => Ok(TipoVinculo::Clt),
        "informal" => Ok(TipoVinculo::Informal),
        "contrato" => Ok(TipoVinculo::Contrato),
        "externo" | "externo_extra" => Ok(TipoVinculo::ExternoExtra),
        _ => Err(invalido("regime: use clt, informal, contrato ou externo")),
    }
}

fn tipo_escala(s: &str) -> Result<TipoEscala, Erro> {
    match normalizar_busca(s).as_str() {
        "12x36" | "plantao_12x36" => Ok(TipoEscala::Plantao12x36),
        "5x2" | "expediente_5x2" => Ok(TipoEscala::Expediente5x2),
        "programada" | "jornada_programada" => Ok(TipoEscala::JornadaProgramada),
        _ => Err(invalido("escala: use 12x36, 5x2 ou programada")),
    }
}

/// Id do cadastro auxiliar com este nome, sem criar nenhum.
fn por_nome(tx: &Transaction<'_>, sql: &str, nome: &str, o_que: &str) -> Result<String, Erro> {
    let alvo = normalizar_busca(nome);
    let mut stmt = tx.prepare(sql)?;
    let achados: BTreeSet<String> = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)))?
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .filter(|(_, n)| n.as_deref().is_some_and(|n| normalizar_busca(n.trim()) == alvo))
        .map(|(id, _)| id)
        .collect();
    let mut achados = achados.into_iter();
    match (achados.next(), achados.next()) {
        (Some(id), None) => Ok(id),
        (None, _) => Err(invalido(format!("{o_que}: nenhum cadastro com este nome"))),
        _ => Err(invalido(format!("{o_que}: mais de um cadastro com este nome"))),
    }
}

/// O vínculo da linha, já conferido nos cadastros auxiliares.
struct Vinculo {
    novo: NovoVinculo,
    elegibilidade: Option<Elegibilidade>,
    /// Desligado: a data e o motivo, quando se sabe.
    desligamento: Option<(Option<String>, Option<String>)>,
    /// Desligado sem data: o último dia em que se sabe que estava ativo.
    ultima_informacao: Option<String>,
}

fn vinculo(tx: &Transaction<'_>, r: &Registro) -> Result<Vinculo, Erro> {
    let tipo = tipo_vinculo(r.get("regime").ok_or_else(|| invalido("informe o regime"))?)?;
    let dia = |c: &str| r.get(c).map(|v| data(v, c)).transpose();
    let nomeado = |c: &str, sql: &str, o_que: &str| r.get(c).map(|n| por_nome(tx, sql, n, o_que)).transpose();
    let cargo_id = nomeado("cargo", "SELECT id, nome FROM cargo", "cargo")?;
    let departamento_id = nomeado("departamento", "SELECT id, nome FROM departamento", "departamento")?;
    let equipe_id =
        nomeado("plantao", "SELECT id, codigo FROM equipe UNION ALL SELECT id, nome FROM equipe", "plantão")?;
    let sindicato_id = nomeado("sindicato", "SELECT id, nome FROM sindicato", "sindicato")?;
    let turno = r
        .get("turno")
        .map(|t| match normalizar_busca(t).as_str() {
            "d" | "dia" => Ok(Turno::D),
            "n" | "noite" => Ok(Turno::N),
            _ => Err(invalido("turno: use D ou N")),
        })
        .transpose()?;
    let marcado = |c: &str| r.get(c).map(|v| sim_ou_nao(v, c)).transpose();
    let (va, vt, adiantamento) =
        (marcado("recebe_va")?, marcado("recebe_vt")?, marcado("recebe_adiantamento")?);
    let elegibilidade = (va.is_some() || vt.is_some() || adiantamento.is_some()).then(|| Elegibilidade {
        va: va.unwrap_or(false),
        vt: vt.unwrap_or(false),
        vt_passagens_dia: vt.unwrap_or(false).then_some(Elegibilidade::PASSAGENS_PADRAO),
        adiantamento: adiantamento.unwrap_or(false),
    });
    let data_desligamento = dia("desligamento")?;
    let desligado = match r.get("situacao").map(normalizar_busca).as_deref() {
        None => data_desligamento.is_some(),
        Some("desligado") => true,
        Some("ativo") if data_desligamento.is_none() => false,
        Some("ativo") => return Err(invalido("situação ativo com data de desligamento")),
        Some(_) => return Err(invalido("situação: use ativo ou desligado")),
    };
    let motivo = r.get("motivo_desligamento").map(str::to_string);
    if !desligado && motivo.is_some() {
        return Err(invalido("motivo de desligamento numa pessoa ativa"));
    }
    let ultima_informacao = dia("ultima_informacao")?;
    if ultima_informacao.is_some()
        && (data_desligamento.is_some()
            || r.get("situacao").map(normalizar_busca).as_deref() == Some("ativo"))
    {
        return Err(invalido("ultima_informacao: só vale para desligado sem data de desligamento"));
    }
    let desligamento = desligado.then_some((data_desligamento, motivo));
    let salario = r
        .get("salario_individual")
        .map(|s| reais_em_centavos(s).map_err(|_| invalido("salário individual inválido (use 2.000,00)")))
        .transpose()?;
    let tipo_escala = r.get("escala").map(tipo_escala).transpose()?;
    let plantao_a_definir = tipo_escala == Some(TipoEscala::Plantao12x36) && equipe_id.is_none();
    let novo = NovoVinculo {
        tipo,
        inicio: dia("admissao")?,
        cargo_id,
        cargo_confianca: marcado("cargo_confianca")?.unwrap_or(false),
        departamento_id,
        inicio_atividades: dia("inicio_atividades")?,
        primeiro_emprego: marcado("primeiro_emprego")?,
        aso_data: dia("aso_data")?,
        sindicato_id,
        tipo_escala: tipo_escala.filter(|_| !plantao_a_definir),
        plantao_a_definir,
        equipe_id,
        turno,
        codigo_contabilidade: r.get("codigo_contabilidade").map(str::to_string),
        matricula: matricula(r)?,
        especialidade: r.get("especialidade").map(str::to_string),
        salario_individual_centavos: salario,
        historico: desligamento.is_some(),
    };
    Ok(Vinculo { novo, elegibilidade, desligamento, ultima_informacao })
}

/// Mesmo CPF; ou, entre as demais, mesmo nome e mesma data de nascimento.
fn achar_pessoa(tx: &Transaction<'_>, r: &Registro) -> Result<Option<String>, Erro> {
    let nome = normalizar_busca(r.get("nome").ok_or_else(|| invalido("informe o nome"))?.trim());
    let cpf = r
        .get("cpf")
        .map(|c| Cpf::ler(c).map_err(|e| invalido(e.to_string())))
        .transpose()?
        .map(|c| c.digitos().to_string());
    let nascimento = r.get("nascimento").map(|n| data(n, "nascimento")).transpose()?;
    if let Some(c) = &cpf {
        let dono: Option<String> = tx
            .query_row("SELECT id FROM pessoa WHERE cpf = ?1 AND mesclada_em IS NULL", [c], |x| x.get(0))
            .optional()?;
        if dono.is_some() {
            return Ok(dono);
        }
    }
    type Candidata = (String, String, Option<String>, Option<String>);
    let mut stmt =
        tx.prepare("SELECT id, nome, cpf, data_nascimento FROM pessoa WHERE mesclada_em IS NULL")?;
    let homonimas: Vec<Candidata> = stmt
        .query_map([], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?)))?
        .collect::<Result<Vec<Candidata>, _>>()?
        .into_iter()
        // Outro CPF é outra pessoa.
        .filter(|(_, n, c, _)| normalizar_busca(n.trim()) == nome && (cpf.is_none() || c.is_none()))
        .collect();
    let mut iguais = homonimas.iter().filter(|h| h.3 == nascimento);
    match (iguais.next(), iguais.next()) {
        (Some(h), None) => return Ok(Some(h.0.clone())),
        (Some(_), Some(_)) => {
            return Err(invalido("há mais de uma pessoa com este nome: confira o cadastro"));
        }
        _ => {}
    }
    // Falta o dado de um dos lados: não dá para saber se é a mesma, e duplicar seria pior.
    if homonimas.iter().any(|h| h.3.is_none() || nascimento.is_none()) {
        return Err(invalido(
            "já há pessoa com este nome e não dá para confirmar se é a mesma: complete o nascimento ou o CPF",
        ));
    }
    Ok(None)
}

fn criar(tx: &Transaction<'_>, autor: &str, r: &Registro, v: &Vinculo) -> Result<(String, String), Erro> {
    let t = |c: &str| r.get(c).map(str::to_string);
    let nova = NovaPessoa {
        nome: t("nome").unwrap_or_default(),
        nome_social: t("nome_social"),
        apelido: t("apelido"),
        cpf: t("cpf"),
        telefone: t("telefone"),
        email: t("email"),
        nascimento: r.get("nascimento").map(|n| data(n, "nascimento")).transpose()?,
        pix_chave: t("pix_chave"),
        vinculo: v.novo.clone(),
    };
    let c = pessoas::criar(tx, autor, &nova, "cli")?;
    Ok((c.id, c.vinculo_id))
}

/// O vínculo da pessoa com a mesma matrícula; sem matrícula no arquivo, o do mesmo regime e
/// admissão.
fn achar_vinculo(
    tx: &Transaction<'_>,
    pessoa_id: &str,
    v: &NovoVinculo,
    desligado: bool,
    usados: &Usados,
) -> Result<Option<String>, Erro> {
    Ok(match v.matricula {
        Some(m) => tx
            .query_row(
                "SELECT id FROM vinculo WHERE pessoa_id = ?1 AND matricula = ?2",
                rusqlite::params![pessoa_id, m],
                |x| x.get(0),
            )
            .optional()?,
        // Sem a matrícula: mesmo regime e admissão. Faltando a data num dos lados, serve o do mesmo
        // regime, menos o que outra linha deste arquivo já tomou com a situação oposta (quem saiu
        // e voltou são dois vínculos, mesmo sem data nenhuma).
        None => {
            let candidatos = tx
                .prepare(
                    "SELECT id, inicio IS NULL OR ?3 IS NULL FROM vinculo
                      WHERE pessoa_id = ?1 AND tipo = ?2 AND (inicio IS ?3 OR inicio IS NULL)
                      ORDER BY inicio IS ?3 DESC,
                               (encerramento IS NOT NULL OR encerramento_desconhecido = 1) = ?4 DESC, criado_em",
                )?
                .query_map(rusqlite::params![pessoa_id, v.tipo.como_str(), v.inicio, desligado], |x| {
                    Ok((x.get::<_, String>(0)?, x.get::<_, bool>(1)?))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            candidatos
                .into_iter()
                .find(|(id, sem_data)| !sem_data || usados.get(id).is_none_or(|d| *d == desligado))
                .map(|(id, _)| id)
        }
    })
}

/// Num vínculo que já existe: preenche o vazio e aponta o que diverge.
fn completar_vinculo(
    tx: &Transaction<'_>,
    autor: &str,
    r: &Registro,
    vinculo_id: &str,
    novo: &NovoVinculo,
    efeitos: &mut Vec<(String, Efeito)>,
) -> Result<(), Erro> {
    let (admissao, tipo): (Option<String>, String) =
        tx.query_row("SELECT inicio, tipo FROM vinculo WHERE id = ?1", [vinculo_id], |x| {
            Ok((x.get(0)?, x.get(1)?))
        })?;
    if tipo != novo.tipo.como_str() {
        efeitos.push(("regime".into(), Efeito::Diverge));
    }
    let mut admissao = admissao;
    match (&admissao, &novo.inicio) {
        // Admissão que estava a confirmar: preenche.
        (None, Some(inicio)) if tipo != "externo_extra" => {
            let versao =
                tx.query_row("SELECT versao FROM vinculo WHERE id = ?1", [vinculo_id], |x| x.get(0))?;
            let c = CorrecaoAdmissao { inicio: inicio.clone(), motivo: None, versao };
            pessoas::corrigir_admissao(tx, autor, vinculo_id, &c)?;
            efeitos.push(("admissao".into(), Efeito::Completado));
            admissao = Some(inicio.clone());
        }
        (a, Some(inicio)) if a.as_ref() != Some(inicio) => efeitos.push(("admissao".into(), Efeito::Diverge)),
        _ => {}
    }
    for campo in CAMPOS_VINCULO {
        let Some(texto) = r.get(campo.como_str()) else { continue };
        let texto = if campo.e_data() { data(texto, campo.como_str())? } else { texto.to_string() };
        let e = pessoas::completar_campo_vinculo(tx, autor, vinculo_id, *campo, &texto)?;
        efeitos.push((campo.como_str().into(), e));
    }
    if let Some(s) = &novo.sindicato_id {
        let e = pessoas::completar_campo_vinculo(tx, autor, vinculo_id, CampoVinculo::SindicatoId, s)?;
        efeitos.push(("sindicato".into(), e));
    }
    if tipo == "externo_extra" {
        return Ok(());
    }
    let admissao = admissao.unwrap_or_else(|| formatar_data(pessoas::inicio_a_confirmar()));
    let series = [
        ("cargo", novo.cargo_id.clone().map(|c| ValorVinculo::Cargo(Some((c, novo.cargo_confianca))))),
        ("departamento", novo.departamento_id.clone().map(|d| ValorVinculo::Departamento(Some(d)))),
        (
            "escala",
            novo.tipo_escala.map(|t| ValorVinculo::Escala(Some((t, novo.equipe_id.clone(), novo.turno)))),
        ),
        ("salario_individual", novo.salario_individual_centavos.map(|s| ValorVinculo::Salario(Some(s)))),
    ];
    for (coluna, valor) in series {
        let Some(valor) = valor else { continue };
        let e = pessoas::completar_serie_vinculo(tx, autor, vinculo_id, valor, &admissao)?;
        efeitos.push((coluna.into(), e));
    }
    Ok(())
}

/// Vínculos já tomados por uma linha deste arquivo, e se a linha era de desligado.
type Usados = HashMap<String, bool>;

fn linha(tx: &Transaction<'_>, autor: &str, r: &Registro, usados: &mut Usados) -> Result<Situacao, Erro> {
    let v = vinculo(tx, r)?;
    let pessoa = achar_pessoa(tx, r)?;
    let saiu = v.desligamento.is_some() || v.ultima_informacao.is_some();
    let existente = match &pessoa {
        Some(p) => achar_vinculo(tx, p, &v.novo, saiu, usados)?,
        None => None,
    };
    // Vínculo novo, de pessoa nova ou já cadastrada: é uma criação.
    let criada = existente.is_none();
    let (pessoa_id, vinculo_id) = match (pessoa, existente) {
        (Some(p), Some(id)) => (p, id),
        (Some(p), None) => {
            let pedido = Readmissao { vinculo: v.novo.clone(), encerrar_anterior: None };
            let c = pessoas::readmitir(tx, autor, &p, &pedido, "cli")?;
            (p, c.vinculo_id)
        }
        (None, _) => criar(tx, autor, r, &v)?,
    };

    let mut efeitos: Vec<(String, Efeito)> = Vec::new();
    for campo in CampoPessoa::TODOS {
        let Some(texto) = r.get(campo.como_str()) else { continue };
        let texto = if campo.e_data() { data(texto, campo.como_str())? } else { texto.to_string() };
        let e = pessoas::completar_campo_pessoa(tx, autor, &pessoa_id, *campo, &texto)?;
        efeitos.push((campo.como_str().into(), e));
    }
    if !criada {
        completar_vinculo(tx, autor, r, &vinculo_id, &v.novo, &mut efeitos)?;
    }

    // Antes do desligamento, que fecha as séries.
    usados.insert(vinculo_id.clone(), saiu);
    let (admissao, tipo): (Option<String>, String) =
        tx.query_row("SELECT inicio, tipo FROM vinculo WHERE id = ?1", [&vinculo_id], |x| {
            Ok((x.get(0)?, x.get(1)?))
        })?;
    if let Some(e) = v.elegibilidade.filter(|_| tipo != "externo_extra") {
        let desde = admissao.unwrap_or_else(|| formatar_data(pessoas::inicio_a_confirmar()));
        let valor = ValorVinculo::Elegibilidade(Some(e));
        let efeito = pessoas::completar_serie_vinculo(tx, autor, &vinculo_id, valor, &desde)?;
        efeitos.push(("recebe_va/recebe_vt/recebe_adiantamento".into(), efeito));
    }

    if let Some((dia, motivo)) = &v.desligamento {
        let (fim, desconhecido): (Option<String>, bool) = tx.query_row(
            "SELECT encerramento, encerramento_desconhecido FROM vinculo WHERE id = ?1",
            [&vinculo_id],
            |x| Ok((x.get(0)?, x.get(1)?)),
        )?;
        let efeito = match (fim, dia) {
            (Some(f), Some(dia)) if f != *dia => Efeito::Diverge,
            (Some(_), _) => Efeito::Igual,
            (None, None) if desconhecido => Efeito::Igual,
            (None, dia) => {
                let d = Desligamento {
                    data: dia.clone(),
                    desconhecida: dia.is_none(),
                    motivo: motivo.clone(),
                    ultima_informacao: None,
                };
                pessoas::desligar(tx, autor, &vinculo_id, &d, "cli")?;
                Efeito::Completado
            }
        };
        efeitos.push(("desligamento".into(), efeito));
    }
    if let Some(dia) = &v.ultima_informacao {
        let dia = ler_data(dia).map_err(|_| invalido("ultima_informacao: data inválida"))?;
        let efeito = pessoas::registrar_ultima_informacao(tx, autor, &vinculo_id, dia, "cli")?;
        efeitos.push(("ultima_informacao".into(), efeito));
    }

    let divergentes: Vec<String> =
        efeitos.iter().filter(|(_, e)| *e == Efeito::Diverge).map(|(c, _)| c.clone()).collect();
    Ok(if !divergentes.is_empty() {
        Situacao::Diverge(divergentes)
    } else if criada {
        Situacao::Criada
    } else if efeitos.iter().any(|(_, e)| *e == Efeito::Completado) {
        Situacao::Completada
    } else {
        Situacao::JaExiste
    })
}

/// Nenhuma mensagem de erro leva o nome ou o CPF da linha.
fn sem_dados_pessoais(mensagem: String, r: &Registro) -> String {
    ["nome", "cpf"].iter().filter_map(|c| r.get(c)).fold(mensagem, |m, v| m.replace(v, "…"))
}

/// Importa (ou simula) o texto CSV em nome de `login`, que precisa ser Direção ativa.
pub fn importar(conn: &mut Connection, texto: &str, login: &str, simular: bool) -> Result<Relatorio, Erro> {
    conferir_versao(conn)?;
    let mut registros = ler_csv(texto)?;
    // Os vínculos antigos primeiro: o novo começa depois do fim do anterior.
    registros.sort_by_cached_key(|r| {
        let ativo = r.get("desligamento").is_none()
            && r.get("situacao").is_none_or(|s| normalizar_busca(s) != "desligado");
        (ativo, r.get("admissao").and_then(|a| data(a, "admissao").ok()).unwrap_or_default(), r.numero)
    });
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let autor = autor_direcao(&tx, login)?;
    let lote_id = relogio::novo_id();
    let mut usados = Usados::new();
    let mut linhas = Vec::with_capacity(registros.len());
    {
        let _origem = ComOrigem::iniciar("cli");
        let _lote = EmLote::iniciar(&lote_id);
        for r in &registros {
            // Cada linha num savepoint: o erro de uma não deixa meia escrita para as outras.
            tx.execute_batch("SAVEPOINT linha")?;
            let situacao = match linha(&tx, &autor, r, &mut usados) {
                Ok(s) => {
                    tx.execute_batch("RELEASE linha")?;
                    s
                }
                Err(e) => {
                    tx.execute_batch("ROLLBACK TO linha; RELEASE linha")?;
                    Situacao::Erro(sem_dados_pessoais(e.mensagem_usuario(), r))
                }
            };
            linhas.push(Linha { numero: r.numero, matricula: matricula(r).ok().flatten(), situacao });
        }
    }
    linhas.sort_by_key(|l| l.numero);
    let aplicado = !simular && !linhas.iter().any(|l| matches!(l.situacao, Situacao::Erro(_)));
    if aplicado {
        tx.commit()?;
    }
    // Simulação ou erro: a transação cai sem commit (rollback).
    Ok(Relatorio { linhas, aplicado, lote_id })
}
