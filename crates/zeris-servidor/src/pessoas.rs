//! Pessoas e vínculos (F1, fatia 1): lista com "situação em", perfil com vigências e
//! histórico, criação com idempotência, readmissão, campos classe A com conflito por campo,
//! campos classe B pelo helper de vigência, desligamento e "revelar" (ADR 0004, 0005, 0013).
//!
//! Sensibilidade (arquitetura §10): quem não vê uma classe recebe o campo `null`, nunca o
//! valor. CPF e dados bancários vêm mascarados até para quem pode vê-los; o valor só sai pela
//! chamada [`revelar`], que grava em `acesso_sensivel`.

use std::collections::HashMap;

use rusqlite::types::Value as Sql;
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::Date;
use zeris_dominio::cpf::mascarar;
use zeris_dominio::vigencia::{Alteracao, Vigencia, br};
use zeris_dominio::vinculo::{DatasVinculo, OrigemSalario, salario_efetivo};
use zeris_dominio::{
    Centavos, ClasseSensibilidade, Cpf, Papel, Situacao, TipoVinculo, formatar_data, ler_data,
};

use crate::auditoria::{self, Registro};
use crate::auth;
use crate::erro::{ConflitoCampo, Erro};
use crate::relogio;
use crate::vigencias::{self, Limite, LinhaSerie, Pedido, Serie, Valor, inteiro, texto};

// =============================================================================================
// Tipos do contrato
// =============================================================================================

/// Tipo de escala. Só o plantão 12x36 tem equipe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub enum TipoEscala {
    #[serde(rename = "expediente_5x2")]
    Expediente5x2,
    #[serde(rename = "plantao_12x36")]
    Plantao12x36,
    #[serde(rename = "jornada_programada")]
    JornadaProgramada,
}

impl TipoEscala {
    pub fn como_str(self) -> &'static str {
        match self {
            TipoEscala::Expediente5x2 => "expediente_5x2",
            TipoEscala::Plantao12x36 => "plantao_12x36",
            TipoEscala::JornadaProgramada => "jornada_programada",
        }
    }

    fn de_str(s: &str) -> Option<Self> {
        [TipoEscala::Expediente5x2, TipoEscala::Plantao12x36, TipoEscala::JornadaProgramada]
            .into_iter()
            .find(|t| t.como_str() == s)
    }

    fn rotulo(self) -> &'static str {
        match self {
            TipoEscala::Expediente5x2 => "Expediente 5x2",
            TipoEscala::Plantao12x36 => "Plantão 12x36",
            TipoEscala::JornadaProgramada => "Jornada programada",
        }
    }
}

/// Turno: diurno ou noturno.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub enum Turno {
    D,
    N,
}

impl Turno {
    pub fn como_str(self) -> &'static str {
        match self {
            Turno::D => "D",
            Turno::N => "N",
        }
    }
}

/// Visões de fábrica da lista.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Visao {
    /// CLT, Informal e Contrato ativos na data.
    #[default]
    EquipeAtual,
    /// Externos ativos na data.
    Externos,
    /// Sem vínculo ativo na data (desligados ou situação desconhecida).
    Desligados,
    Todos,
}

impl Visao {
    fn de_str(s: &str) -> Option<Self> {
        match s {
            "equipe_atual" => Some(Visao::EquipeAtual),
            "externos" => Some(Visao::Externos),
            "desligados" => Some(Visao::Desligados),
            "todos" => Some(Visao::Todos),
            _ => None,
        }
    }
}

/// O que o papel do usuário pode ver (ADR 0013). A interface usa para distinguir "vazio" de
/// "sem permissão".
#[derive(Debug, Clone, Copy, Serialize, utoipa::ToSchema)]
pub struct Visibilidade {
    /// Nascimento, CPF, RG, e-mail, endereço, observação.
    pub pessoal: bool,
    /// Salário (do cargo e individual).
    pub remuneracao: bool,
    /// Banco, agência, conta, PIX.
    pub bancario: bool,
}

impl Visibilidade {
    pub fn de(papel: Papel) -> Self {
        Self {
            pessoal: papel.ve_classe(ClasseSensibilidade::Pessoal),
            remuneracao: papel.ve_classe(ClasseSensibilidade::Remuneracao),
            bancario: papel.ve_classe(ClasseSensibilidade::Bancario),
        }
    }
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct RefCargo {
    pub id: String,
    pub nome: String,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct RefEquipe {
    pub id: String,
    pub codigo: String,
    pub turno: Turno,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct VinculoResumo {
    pub id: String,
    pub tipo: TipoVinculo,
    pub inicio: Option<String>,
    /// Último dia do vínculo (inclusive).
    pub encerramento: Option<String>,
    pub encerramento_desconhecido: bool,
    /// 1 = primeiro vínculo da pessoa, 2 = readmissão…
    pub numero: u32,
}

/// Mudança agendada (data futura), mostrada como chip na célula.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct Agendada {
    /// `cargo`, `escala` ou `salario_individual`.
    pub campo: String,
    /// Texto pronto para mostrar (nome do cargo, escala e equipe, valor).
    pub valor: String,
    pub a_partir_de: String,
}

/// Uma linha da lista de Pessoas (uma por pessoa).
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct PessoaLinha {
    pub id: String,
    /// Matrícula `#N` (D29): número da pessoa, mantido na readmissão.
    pub matricula: i64,
    pub nome: String,
    pub apelido: Option<String>,
    /// Situação na data consultada. `null` = ainda não tinha vínculo começado nessa data.
    pub situacao: Option<Situacao>,
    /// Vínculo principal na data (o ativo; senão o mais recente).
    pub vinculo: Option<VinculoResumo>,
    pub cargo: Option<RefCargo>,
    pub equipe: Option<RefEquipe>,
    pub telefone: Option<String>,
    /// `null` para quem não vê a classe `pessoal`.
    pub nascimento: Option<String>,
    /// `•••.•••.•••-NN`; `null` se não há CPF ou para quem não vê a classe `pessoal`.
    pub cpf_mascarado: Option<String>,
    pub agendadas: Vec<Agendada>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct LinhaCargo {
    pub id: String,
    pub inicio: String,
    /// Exclusivo (`null` = vigente). O último dia é a véspera.
    pub fim: Option<String>,
    pub valor: RefCargo,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct Escala {
    pub tipo: TipoEscala,
    pub equipe: Option<RefEquipe>,
    /// No plantão, o turno da equipe.
    pub turno: Option<Turno>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct LinhaEscala {
    pub id: String,
    pub inicio: String,
    pub fim: Option<String>,
    pub valor: Escala,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct LinhaSalario {
    pub id: String,
    pub inicio: String,
    pub fim: Option<String>,
    pub valor_centavos: i64,
    pub motivo: Option<String>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct SalarioEfetivoVista {
    pub valor_centavos: i64,
    pub origem: OrigemSalario,
    /// Data em que foi calculado (hoje, limitada ao período do vínculo).
    pub em: String,
}

/// Versão de cada série, para mandar de volta numa alteração (conflito por linhas afetadas).
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct VersoesSeries {
    pub cargo: String,
    pub escala: String,
    pub salario: String,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct VinculoVista {
    pub id: String,
    pub tipo: TipoVinculo,
    pub numero: u32,
    pub inicio: Option<String>,
    pub encerramento: Option<String>,
    pub encerramento_desconhecido: bool,
    pub ultima_informacao: Option<String>,
    pub motivo_encerramento: Option<String>,
    /// Código do empregado no sistema da contabilidade (Onvio). Era `matricula` na fatia 1.
    pub codigo_contabilidade: Option<String>,
    pub especialidade: Option<String>,
    /// Situação hoje (`null` = admissão futura).
    pub situacao: Option<Situacao>,
    /// Todas as linhas, inclusive as agendadas (início depois de hoje).
    pub cargo: Vec<LinhaCargo>,
    pub escala: Vec<LinhaEscala>,
    /// Vazio para quem não vê remuneração.
    pub salario_excecao: Vec<LinhaSalario>,
    /// Exceção individual vigente, senão o salário do cargo. `null` sem permissão ou sem tabela.
    pub salario_efetivo: Option<SalarioEfetivoVista>,
    pub versoes: VersoesSeries,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct BancarioMascarado {
    pub banco: Option<String>,
    pub agencia: Option<String>,
    pub conta: Option<String>,
    pub pix_chave: Option<String>,
    pub conta_situacao: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AcaoHistorico {
    Criacao,
    Mudanca,
    Correcao,
    /// Mudança com data futura que ainda não chegou.
    Agendada,
    Desligamento,
    Readmissao,
}

/// Item do histórico, derivado da auditoria e das vigências.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct EventoHistorico {
    pub id: String,
    /// Data do fato (`YYYY-MM-DD`). Para dados sem vigência, a data do registro.
    pub data: String,
    /// Momento do registro (UTC).
    pub registrado_em: String,
    pub acao: AcaoHistorico,
    /// `cadastro`, `vinculo`, `cargo`, `escala`, `salario_individual` ou o campo da pessoa.
    pub campo: String,
    pub antes: Option<String>,
    pub depois: Option<String>,
    pub usuario: Option<String>,
    pub motivo: Option<String>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct PessoaPerfil {
    pub id: String,
    /// Matrícula `#N` (D29).
    pub matricula: i64,
    /// Mandar de volta no PATCH de campo.
    pub versao: i64,
    pub nome: String,
    pub nome_social: Option<String>,
    pub apelido: Option<String>,
    pub telefone: Option<String>,
    pub nascimento: Option<String>,
    pub cpf_mascarado: Option<String>,
    pub rg: Option<String>,
    pub email: Option<String>,
    pub endereco: Option<String>,
    pub observacao: Option<String>,
    /// Mascarado; `null` se nada cadastrado ou sem permissão.
    pub bancario: Option<BancarioMascarado>,
    /// Situação hoje pelo vínculo principal.
    pub situacao: Option<Situacao>,
    /// Do mais recente para o mais antigo.
    pub vinculos: Vec<VinculoVista>,
    /// Do fato mais recente para o mais antigo.
    pub historico: Vec<EventoHistorico>,
    pub visivel: Visibilidade,
}

// =============================================================================================
// Normalização e validação
// =============================================================================================

/// Minúsculas e sem acento, para a busca.
pub fn normalizar_busca(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            c => c,
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn nome_busca(nome: &str, nome_social: Option<&str>, apelido: Option<&str>) -> String {
    let partes: Vec<&str> = [Some(nome), nome_social, apelido].into_iter().flatten().collect();
    normalizar_busca(&partes.join(" "))
}

/// Texto opcional: vazio vira `None`; recusa acima de `max` caracteres.
fn opcional(valor: Option<&str>, max: usize, rotulo: &str) -> Result<Option<String>, Erro> {
    let Some(v) = valor.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    if v.chars().count() > max {
        return Err(Erro::Invalido(format!("{rotulo} pode ter no máximo {max} caracteres")));
    }
    Ok(Some(v.to_string()))
}

fn data_obrigatoria(texto: &str, rotulo: &str) -> Result<Date, Erro> {
    ler_data(texto).map_err(|_| Erro::Invalido(format!("{rotulo}: data inválida (use AAAA-MM-DD)")))
}

fn data_opcional(texto: Option<&str>, rotulo: &str) -> Result<Option<Date>, Erro> {
    texto.map(str::trim).filter(|t| !t.is_empty()).map(|t| data_obrigatoria(t, rotulo)).transpose()
}

fn cpf_opcional(texto: Option<&str>) -> Result<Option<Cpf>, Erro> {
    texto
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(|t| Cpf::ler(t).map_err(|e| Erro::Invalido(e.to_string())))
        .transpose()
}

fn conferir_cpf_livre(conn: &Connection, cpf: &Cpf, exceto: Option<&str>) -> Result<(), Erro> {
    let dono: Option<String> =
        conn.query_row("SELECT id FROM pessoa WHERE cpf = ?1", [cpf.digitos()], |r| r.get(0)).optional()?;
    match dono {
        Some(id) if Some(id.as_str()) != exceto => Err(Erro::ConflitoCodigo {
            codigo: "cpf_em_uso",
            mensagem: "já existe uma pessoa com este CPF; use a busca de readmissão".into(),
        }),
        _ => Ok(()),
    }
}

/// Próximo número de matrícula: um depois do maior já usado (nunca reaproveita).
pub fn matricula_sugerida(conn: &Connection) -> Result<i64, Erro> {
    Ok(conn.query_row("SELECT coalesce(max(numero), 0) + 1 FROM matricula_usada", [], |r| r.get(0))?)
}

/// Recusa número inválido ou já usado (por outra pessoa, ou antes, pela mesma).
fn conferir_matricula_livre(conn: &Connection, numero: i64, dono: Option<&str>) -> Result<(), Erro> {
    if !(1..=9_999_999).contains(&numero) {
        return Err(Erro::Invalido("a matrícula precisa ser um número de 1 a 9999999".into()));
    }
    let usada: Option<String> = conn
        .query_row("SELECT pessoa_id FROM matricula_usada WHERE numero = ?1", [numero], |r| r.get(0))
        .optional()?;
    match usada {
        None => Ok(()),
        Some(p) if dono == Some(p.as_str()) => Err(Erro::ConflitoCodigo {
            codigo: "matricula_ja_usada",
            mensagem: format!("a matrícula #{numero} já foi desta pessoa; números não voltam a ser usados"),
        }),
        Some(_) => Err(Erro::ConflitoCodigo {
            codigo: "matricula_em_uso",
            mensagem: format!("a matrícula #{numero} já foi usada; sugestão: a próxima livre"),
        }),
    }
}

fn mascarar_texto(s: &str) -> String {
    let n = s.chars().count();
    let fim: String = s.chars().skip(n.saturating_sub(2)).collect();
    format!("••••{fim}")
}

// =============================================================================================
// Carga do banco
// =============================================================================================

struct PessoaBd {
    id: String,
    matricula: i64,
    nome: String,
    nome_social: Option<String>,
    apelido: Option<String>,
    nascimento: Option<String>,
    cpf: Option<String>,
    rg: Option<String>,
    telefone: Option<String>,
    email: Option<String>,
    endereco: Option<String>,
    banco: Option<String>,
    agencia: Option<String>,
    conta: Option<String>,
    pix_chave: Option<String>,
    conta_situacao: Option<String>,
    observacao: Option<String>,
    versao: i64,
    nome_busca: String,
}

const COLUNAS_PESSOA: &str = "id, nome, nome_social, apelido, data_nascimento, cpf, rg, telefone, email, endereco, \
     banco, agencia, conta, pix_chave, conta_situacao, observacao, versao, nome_busca, matricula";

fn pessoa_de(r: &Row<'_>) -> rusqlite::Result<PessoaBd> {
    Ok(PessoaBd {
        id: r.get(0)?,
        nome: r.get(1)?,
        nome_social: r.get(2)?,
        apelido: r.get(3)?,
        nascimento: r.get(4)?,
        cpf: r.get(5)?,
        rg: r.get(6)?,
        telefone: r.get(7)?,
        email: r.get(8)?,
        endereco: r.get(9)?,
        banco: r.get(10)?,
        agencia: r.get(11)?,
        conta: r.get(12)?,
        pix_chave: r.get(13)?,
        conta_situacao: r.get(14)?,
        observacao: r.get(15)?,
        versao: r.get(16)?,
        nome_busca: r.get(17)?,
        matricula: r.get(18)?,
    })
}

fn carregar_pessoa(conn: &Connection, id: &str) -> Result<PessoaBd, Erro> {
    conn.query_row(
        &format!("SELECT {COLUNAS_PESSOA} FROM pessoa WHERE id = ?1 AND mesclada_em IS NULL"),
        [id],
        pessoa_de,
    )
    .optional()?
    .ok_or(Erro::NaoEncontrado)
}

struct VinculoBd {
    id: String,
    pessoa_id: String,
    tipo: TipoVinculo,
    datas: DatasVinculo,
    motivo_encerramento: Option<String>,
    codigo_contabilidade: Option<String>,
    especialidade: Option<String>,
    criado_em: String,
    cargo: Vec<LinhaSerie>,
    escala: Vec<LinhaSerie>,
    salario: Vec<LinhaSerie>,
}

impl VinculoBd {
    /// Data de referência para "valor em D": D limitada ao período do vínculo.
    fn data_ref(&self, d: Date) -> Date {
        let mut r = d;
        if let Some(fim) = self.datas.fim_exclusivo().and_then(|f| f.previous_day())
            && r > fim
        {
            r = fim;
        }
        if let Some(i) = self.datas.inicio
            && r < i
        {
            r = i;
        }
        r
    }

    /// Chave para ordenar vínculos de uma pessoa (o externo sem início usa a data do cadastro).
    fn ordem(&self) -> (String, String) {
        (self.datas.inicio.map(formatar_data).unwrap_or_else(|| self.criado_em.clone()), self.id.clone())
    }

    fn limite(&self, serie: Serie) -> Result<Limite, Erro> {
        let Some(inicio) = self.datas.inicio else {
            return Err(Erro::Invalido("o vínculo externo não tem cargo, escala nem salário".into()));
        };
        let fim = self.datas.fim_exclusivo();
        let cobre = match serie {
            Serie::VinculoCargo => self.tipo.exige_cargo(),
            Serie::VinculoEscala => self.tipo.exige_escala(),
            _ => false,
        };
        Ok(if cobre { Limite::Cobertura { inicio, fim } } else { Limite::Dentro { inicio, fim } })
    }
}

fn data_bd(s: Option<String>) -> Result<Option<Date>, Erro> {
    s.map(|t| ler_data(&t).map_err(|e| Erro::interno(format!("data gravada inválida: {e}")))).transpose()
}

fn carregar_vinculos(conn: &Connection, pessoa_id: Option<&str>) -> Result<Vec<VinculoBd>, Erro> {
    let sql = "SELECT id, pessoa_id, tipo, inicio, encerramento, encerramento_desconhecido, ultima_informacao, \
               motivo_encerramento, codigo_contabilidade, especialidade, criado_em FROM vinculo \
               WHERE ?1 IS NULL OR pessoa_id = ?1";
    let mut stmt = conn.prepare_cached(sql)?;
    type Bruto = (
        String,
        String,
        String,
        Option<String>,
        Option<String>,
        bool,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        String,
    );
    let brutos: Vec<Bruto> = stmt
        .query_map([pessoa_id], |r| {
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
            ))
        })?
        .collect::<Result<_, _>>()?;
    let mut saida = Vec::with_capacity(brutos.len());
    for (
        id,
        pessoa_id,
        tipo,
        inicio,
        enc,
        desconhecido,
        ultima,
        motivo,
        codigo_contabilidade,
        especialidade,
        criado_em,
    ) in brutos
    {
        let tipo: TipoVinculo =
            tipo.parse().map_err(|_| Erro::interno("tipo de vínculo gravado inválido"))?;
        saida.push(VinculoBd {
            cargo: vigencias::carregar(conn, Serie::VinculoCargo, &id)?,
            escala: vigencias::carregar(conn, Serie::VinculoEscala, &id)?,
            salario: vigencias::carregar(conn, Serie::VinculoSalarioExcecao, &id)?,
            datas: DatasVinculo {
                inicio: data_bd(inicio)?,
                encerramento: data_bd(enc)?,
                encerramento_desconhecido: desconhecido,
                ultima_informacao: data_bd(ultima)?,
            },
            id,
            pessoa_id,
            tipo,
            motivo_encerramento: motivo,
            codigo_contabilidade,
            especialidade,
            criado_em,
        });
    }
    Ok(saida)
}

fn carregar_vinculo(conn: &Connection, id: &str) -> Result<VinculoBd, Erro> {
    let pessoa: String = conn
        .query_row("SELECT pessoa_id FROM vinculo WHERE id = ?1", [id], |r| r.get(0))
        .optional()?
        .ok_or(Erro::NaoEncontrado)?;
    carregar_vinculos(conn, Some(&pessoa))?.into_iter().find(|v| v.id == id).ok_or(Erro::NaoEncontrado)
}

pub(crate) struct CargoBd {
    pub nome: String,
    pub ativo: bool,
}

pub(crate) struct EquipeBd {
    pub codigo: String,
    pub turno: Turno,
    pub ativa: bool,
}

/// Cargos, equipes e a tabela de salário dos cargos.
pub(crate) struct Catalogo {
    pub cargos: HashMap<String, CargoBd>,
    pub equipes: HashMap<String, EquipeBd>,
    pub salarios: HashMap<String, Vec<LinhaSerie>>,
}

pub(crate) fn turno_de(s: &str) -> Turno {
    if s == "N" { Turno::N } else { Turno::D }
}

pub(crate) fn carregar_catalogo(conn: &Connection) -> Result<Catalogo, Erro> {
    let mut stmt = conn.prepare_cached("SELECT id, nome, ativo FROM cargo")?;
    let cargos: HashMap<String, CargoBd> = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, CargoBd { nome: r.get(1)?, ativo: r.get(2)? })))?
        .collect::<Result<_, _>>()?;
    let mut stmt = conn.prepare_cached("SELECT id, codigo, turno, ativa FROM equipe")?;
    let equipes: HashMap<String, EquipeBd> = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                EquipeBd { codigo: r.get(1)?, turno: turno_de(&r.get::<_, String>(2)?), ativa: r.get(3)? },
            ))
        })?
        .collect::<Result<_, _>>()?;
    let mut salarios = HashMap::new();
    for id in cargos.keys() {
        salarios.insert(id.clone(), vigencias::carregar(conn, Serie::CargoSalario, id)?);
    }
    Ok(Catalogo { cargos, equipes, salarios })
}

impl Catalogo {
    fn ref_cargo(&self, id: &str) -> RefCargo {
        RefCargo {
            id: id.to_string(),
            nome: self.cargos.get(id).map_or_else(|| "(cargo inexistente)".into(), |c| c.nome.clone()),
        }
    }

    fn ref_equipe(&self, id: &str) -> Option<RefEquipe> {
        self.equipes.get(id).map(|e| RefEquipe {
            id: id.to_string(),
            codigo: e.codigo.clone(),
            turno: e.turno,
        })
    }

    fn escala(&self, v: &Valor) -> Escala {
        let tipo = texto(v, 0).and_then(|t| TipoEscala::de_str(&t)).unwrap_or(TipoEscala::Expediente5x2);
        let equipe = texto(v, 1).and_then(|id| self.ref_equipe(&id));
        let turno = match &equipe {
            Some(e) => Some(e.turno),
            None => texto(v, 2).map(|t| turno_de(&t)),
        };
        Escala { tipo, equipe, turno }
    }

    fn texto_escala(&self, v: &Valor) -> String {
        let e = self.escala(v);
        match (e.equipe, e.turno) {
            (Some(eq), _) => format!("{} · {}", e.tipo.rotulo(), eq.codigo),
            (None, Some(t)) => {
                format!("{} · {}", e.tipo.rotulo(), if t == Turno::N { "noturno" } else { "diurno" })
            }
            (None, None) => e.tipo.rotulo().to_string(),
        }
    }

    /// Texto do valor de uma linha de série, para o histórico e os chips.
    fn texto_valor(&self, serie: Serie, v: &Valor) -> String {
        match serie {
            Serie::VinculoCargo => self.ref_cargo(&texto(v, 0).unwrap_or_default()).nome,
            Serie::VinculoEscala => self.texto_escala(v),
            Serie::VinculoSalarioExcecao | Serie::CargoSalario => {
                Centavos(inteiro(v, 0).unwrap_or(0)).to_string()
            }
            Serie::EquipeAncora => texto(v, 0).and_then(|d| ler_data(&d).ok()).map(br).unwrap_or_default(),
        }
    }

    fn salario_do_cargo(&self, cargo_id: &str, d: Date) -> Option<Centavos> {
        let linhas = self.salarios.get(cargo_id)?;
        vigencias::vigente(linhas, d).and_then(|l| inteiro(&l.valor, 0)).map(Centavos)
    }
}

// =============================================================================================
// Vínculo principal e situação
// =============================================================================================

/// Vínculo principal de uma pessoa em `d`: o ativo (por prioridade de tipo); senão o encerrado
/// mais recente; senão (só admissões futuras) o próximo.
fn principal<'a>(vinculos: &[&'a VinculoBd], d: Date) -> Option<(&'a VinculoBd, Option<Situacao>)> {
    let com_situacao: Vec<(&VinculoBd, Option<Situacao>)> =
        vinculos.iter().map(|v| (*v, v.datas.situacao_em(d))).collect();
    if let Some(a) = com_situacao
        .iter()
        .filter(|(_, s)| *s == Some(Situacao::Ativo))
        .min_by_key(|(v, _)| (v.tipo.prioridade(), std::cmp::Reverse(v.ordem())))
    {
        return Some(*a);
    }
    if let Some(e) = com_situacao.iter().filter(|(_, s)| s.is_some()).max_by_key(|(v, _)| v.ordem()) {
        return Some(*e);
    }
    com_situacao.iter().min_by_key(|(v, _)| v.ordem()).copied()
}

fn numeros(vinculos: &[&VinculoBd]) -> HashMap<String, u32> {
    let mut ordenados: Vec<&&VinculoBd> = vinculos.iter().collect();
    ordenados.sort_by_key(|v| v.ordem());
    ordenados.iter().enumerate().map(|(i, v)| (v.id.clone(), i as u32 + 1)).collect()
}

fn resumo(v: &VinculoBd, numero: u32) -> VinculoResumo {
    VinculoResumo {
        id: v.id.clone(),
        tipo: v.tipo,
        inicio: v.datas.inicio.map(formatar_data),
        encerramento: v.datas.encerramento.map(formatar_data),
        encerramento_desconhecido: v.datas.encerramento_desconhecido,
        numero,
    }
}

fn agendadas(v: &VinculoBd, depois_de: Date, cat: &Catalogo, vis: Visibilidade) -> Vec<Agendada> {
    let mut saida = Vec::new();
    let series: [(Serie, &Vec<LinhaSerie>); 3] = [
        (Serie::VinculoCargo, &v.cargo),
        (Serie::VinculoEscala, &v.escala),
        (Serie::VinculoSalarioExcecao, &v.salario),
    ];
    for (serie, linhas) in series {
        if serie.financeira() && !vis.remuneracao {
            continue;
        }
        for l in linhas.iter().filter(|l| l.vigencia.inicio > depois_de) {
            saida.push(Agendada {
                campo: serie.campo().into(),
                valor: cat.texto_valor(serie, &l.valor),
                a_partir_de: formatar_data(l.vigencia.inicio),
            });
        }
    }
    saida.sort_by(|a, b| a.a_partir_de.cmp(&b.a_partir_de));
    saida
}

// =============================================================================================
// Lista
// =============================================================================================

#[derive(Debug, Clone, Default)]
pub struct FiltroLista {
    pub visao: Visao,
    pub em: Option<Date>,
    pub busca: Option<String>,
    pub tipos: Vec<TipoVinculo>,
    pub equipes: Vec<String>,
    pub situacoes: Vec<Situacao>,
}

/// Decodifica `a=1&b=2&b=3` (com `%XX` e `+`). As listas usam a chave repetida.
fn decodificar(s: &str) -> String {
    let b = s.as_bytes();
    let mut saida = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => saida.push(b' '),
            b'%' if i + 2 < b.len() => {
                match u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("zz"), 16) {
                    Ok(x) => {
                        saida.push(x);
                        i += 2;
                    }
                    Err(_) => saida.push(b'%'),
                }
            }
            c => saida.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&saida).into_owned()
}

impl FiltroLista {
    /// Lê a query string da lista (`visao`, `em`, `busca`, `vinculo`*, `equipe`*, `situacao`*).
    pub fn da_query(query: Option<&str>) -> Result<Self, Erro> {
        let mut f = FiltroLista::default();
        for par in query.unwrap_or("").split('&').filter(|p| !p.is_empty()) {
            let (k, v) = par.split_once('=').unwrap_or((par, ""));
            let v = decodificar(v);
            match decodificar(k).as_str() {
                "visao" => {
                    f.visao = Visao::de_str(&v).ok_or_else(|| Erro::Invalido("visão desconhecida".into()))?
                }
                "em" => f.em = data_opcional(Some(&v), "situação em")?,
                "busca" => f.busca = Some(v).filter(|b| !b.trim().is_empty()),
                "vinculo" => f
                    .tipos
                    .push(v.parse().map_err(|_| Erro::Invalido("tipo de vínculo desconhecido".into()))?),
                "equipe" => f.equipes.push(v),
                "situacao" => f.situacoes.push(match v.as_str() {
                    "ativo" => Situacao::Ativo,
                    "desligado" => Situacao::Desligado,
                    "desconhecida" => Situacao::Desconhecida,
                    _ => return Err(Erro::Invalido("situação desconhecida".into())),
                }),
                _ => {}
            }
        }
        Ok(f)
    }
}

pub fn listar(conn: &Connection, papel: Papel, f: &FiltroLista) -> Result<Vec<PessoaLinha>, Erro> {
    let vis = Visibilidade::de(papel);
    let em = f.em.unwrap_or_else(relogio::hoje);
    let cat = carregar_catalogo(conn)?;
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT {COLUNAS_PESSOA} FROM pessoa WHERE mesclada_em IS NULL ORDER BY nome_busca, id"
    ))?;
    let pessoas: Vec<PessoaBd> = stmt.query_map([], pessoa_de)?.collect::<Result<_, _>>()?;
    let todos = carregar_vinculos(conn, None)?;
    let mut por_pessoa: HashMap<&str, Vec<&VinculoBd>> = HashMap::new();
    for v in &todos {
        por_pessoa.entry(v.pessoa_id.as_str()).or_default().push(v);
    }
    let busca = f.busca.as_deref().map(normalizar_busca).filter(|b| !b.is_empty());
    let busca_cpf: Option<String> = f
        .busca
        .as_deref()
        .map(|b| b.chars().filter(char::is_ascii_digit).collect::<String>())
        .filter(|d| d.len() == 11 && vis.pessoal);

    let mut saida = Vec::new();
    for p in &pessoas {
        if let Some(b) = &busca {
            let por_nome = p.nome_busca.contains(b.as_str());
            let por_cpf = busca_cpf.as_deref().is_some_and(|c| p.cpf.as_deref() == Some(c));
            if !por_nome && !por_cpf {
                continue;
            }
        }
        let vinculos = por_pessoa.get(p.id.as_str()).cloned().unwrap_or_default();
        let princ = principal(&vinculos, em);
        let (situacao, tipo) = (princ.and_then(|(_, s)| s), princ.map(|(v, _)| v.tipo));
        let na_visao = match f.visao {
            Visao::EquipeAtual => {
                situacao == Some(Situacao::Ativo) && tipo.is_some_and(|t| t != TipoVinculo::ExternoExtra)
            }
            Visao::Externos => situacao == Some(Situacao::Ativo) && tipo == Some(TipoVinculo::ExternoExtra),
            Visao::Desligados => matches!(situacao, Some(Situacao::Desligado | Situacao::Desconhecida)),
            Visao::Todos => true,
        };
        if !na_visao {
            continue;
        }
        if !f.tipos.is_empty() && !tipo.is_some_and(|t| f.tipos.contains(&t)) {
            continue;
        }
        if !f.situacoes.is_empty() && !situacao.is_some_and(|s| f.situacoes.contains(&s)) {
            continue;
        }
        let (cargo, equipe, vinculo, agend) = match princ {
            Some((v, _)) => {
                let d = v.data_ref(em);
                let cargo = vigencias::vigente(&v.cargo, d)
                    .and_then(|l| texto(&l.valor, 0))
                    .map(|id| cat.ref_cargo(&id));
                let equipe = vigencias::vigente(&v.escala, d)
                    .and_then(|l| texto(&l.valor, 1))
                    .and_then(|id| cat.ref_equipe(&id));
                let numero = numeros(&vinculos).get(&v.id).copied().unwrap_or(1);
                (cargo, equipe, Some(resumo(v, numero)), agendadas(v, em, &cat, vis))
            }
            None => (None, None, None, Vec::new()),
        };
        if !f.equipes.is_empty() && !equipe.as_ref().is_some_and(|e| f.equipes.contains(&e.id)) {
            continue;
        }
        saida.push(PessoaLinha {
            id: p.id.clone(),
            matricula: p.matricula,
            nome: p.nome.clone(),
            apelido: p.apelido.clone(),
            situacao,
            vinculo,
            cargo,
            equipe,
            telefone: p.telefone.clone(),
            nascimento: p.nascimento.clone().filter(|_| vis.pessoal),
            cpf_mascarado: p.cpf.as_deref().filter(|_| vis.pessoal).map(mascarar),
            agendadas: agend,
        });
    }
    Ok(saida)
}

// =============================================================================================
// Perfil e histórico
// =============================================================================================

fn vista_vinculo(v: &VinculoBd, numero: u32, cat: &Catalogo, vis: Visibilidade, hoje: Date) -> VinculoVista {
    let fmt = |vg: &Vigencia| (formatar_data(vg.inicio), vg.fim.map(formatar_data));
    let cargo = v
        .cargo
        .iter()
        .map(|l| {
            let (inicio, fim) = fmt(&l.vigencia);
            LinhaCargo {
                id: l.id.clone().unwrap_or_default(),
                inicio,
                fim,
                valor: cat.ref_cargo(&texto(&l.valor, 0).unwrap_or_default()),
            }
        })
        .collect();
    let escala = v
        .escala
        .iter()
        .map(|l| {
            let (inicio, fim) = fmt(&l.vigencia);
            LinhaEscala { id: l.id.clone().unwrap_or_default(), inicio, fim, valor: cat.escala(&l.valor) }
        })
        .collect();
    let (salario_excecao, salario_efetivo_v) = if vis.remuneracao {
        let linhas = v
            .salario
            .iter()
            .map(|l| {
                let (inicio, fim) = fmt(&l.vigencia);
                LinhaSalario {
                    id: l.id.clone().unwrap_or_default(),
                    inicio,
                    fim,
                    valor_centavos: inteiro(&l.valor, 0).unwrap_or(0),
                    motivo: None,
                }
            })
            .collect();
        let d = v.data_ref(hoje);
        let excecoes: Vec<(Vigencia, Centavos)> =
            v.salario.iter().map(|l| (l.vigencia, Centavos(inteiro(&l.valor, 0).unwrap_or(0)))).collect();
        let cargos: Vec<(Vigencia, String)> =
            v.cargo.iter().map(|l| (l.vigencia, texto(&l.valor, 0).unwrap_or_default())).collect();
        let efetivo = salario_efetivo(&excecoes, &cargos, |c, d| cat.salario_do_cargo(c, d), d).map(|s| {
            SalarioEfetivoVista { valor_centavos: s.valor.0, origem: s.origem, em: formatar_data(d) }
        });
        (linhas, efetivo)
    } else {
        (Vec::new(), None)
    };
    VinculoVista {
        id: v.id.clone(),
        tipo: v.tipo,
        numero,
        inicio: v.datas.inicio.map(formatar_data),
        encerramento: v.datas.encerramento.map(formatar_data),
        encerramento_desconhecido: v.datas.encerramento_desconhecido,
        ultima_informacao: v.datas.ultima_informacao.map(formatar_data),
        motivo_encerramento: v.motivo_encerramento.clone(),
        codigo_contabilidade: v.codigo_contabilidade.clone(),
        especialidade: v.especialidade.clone(),
        situacao: v.datas.situacao_em(hoje),
        cargo,
        escala,
        salario_excecao,
        salario_efetivo: salario_efetivo_v,
        versoes: VersoesSeries {
            cargo: vigencias::versao(&v.cargo),
            escala: vigencias::versao(&v.escala),
            salario: vigencias::versao(&v.salario),
        },
    }
}

/// Classe de sensibilidade de cada campo da pessoa.
fn classe_do_campo(campo: &str) -> ClasseSensibilidade {
    match campo {
        "nome" | "nome_social" | "apelido" | "telefone" | "cadastro" => ClasseSensibilidade::Geral,
        "banco" | "agencia" | "conta" | "pix_chave" | "conta_situacao" => ClasseSensibilidade::Bancario,
        "salario_individual" | "salario_do_cargo" => ClasseSensibilidade::Remuneracao,
        "cargo" | "escala" | "vinculo" => ClasseSensibilidade::Geral,
        _ => ClasseSensibilidade::Pessoal,
    }
}

fn ve(vis: Visibilidade, classe: ClasseSensibilidade) -> bool {
    match classe {
        ClasseSensibilidade::Geral => true,
        ClasseSensibilidade::Pessoal => vis.pessoal,
        ClasseSensibilidade::Remuneracao => vis.remuneracao,
        ClasseSensibilidade::Bancario => vis.bancario,
        _ => false,
    }
}

/// Valor de um campo da pessoa para mostrar no histórico ou no conflito (CPF e bancário mascarados).
fn mostrar_campo(campo: &str, valor: Option<&str>) -> Option<String> {
    let v = valor?;
    Some(match campo {
        "cpf" => mascarar(v),
        "agencia" | "conta" | "pix_chave" => mascarar_texto(v),
        "nascimento" => ler_data(v).map(br).unwrap_or_else(|_| v.to_string()),
        _ => v.to_string(),
    })
}

/// Valor de uma série (linhas da auditoria, em JSON) vigente em `d`, como texto.
fn valor_em_json(serie: Serie, linhas: &Value, d: Date, cat: &Catalogo) -> Option<String> {
    let alvo = formatar_data(d);
    let linha = linhas.as_array()?.iter().find(|l| {
        let inicio = l["inicio"].as_str().unwrap_or("");
        let fim = l["fim"].as_str();
        inicio <= alvo.as_str() && fim.is_none_or(|f| alvo.as_str() < f)
    })?;
    let valor: Valor = serie
        .colunas()
        .iter()
        .map(|c| match &linha[*c] {
            Value::String(s) => Sql::Text(s.clone()),
            Value::Number(n) => n.as_i64().map_or(Sql::Null, Sql::Integer),
            _ => Sql::Null,
        })
        .collect();
    Some(cat.texto_valor(serie, &valor))
}

fn serie_do_campo(campo: &str) -> Option<Serie> {
    match campo {
        "cargo" => Some(Serie::VinculoCargo),
        "escala" => Some(Serie::VinculoEscala),
        "salario_individual" => Some(Serie::VinculoSalarioExcecao),
        _ => None,
    }
}

fn rotulo_tipo(t: &str) -> String {
    match t {
        "clt" => "CLT",
        "informal" => "Informal",
        "contrato" => "Contrato",
        "externo_extra" => "Externo",
        outro => outro,
    }
    .to_string()
}

fn historico(
    conn: &Connection,
    pessoa_id: &str,
    cat: &Catalogo,
    vis: Visibilidade,
    hoje: Date,
) -> Result<Vec<EventoHistorico>, Erro> {
    let mut stmt = conn.prepare_cached(
        "SELECT a.seq, a.ocorrido_em, a.acao, a.entidade, a.antes, a.depois, a.motivo, u.nome
         FROM auditoria a LEFT JOIN usuario u ON u.id = a.usuario_id
         WHERE (a.entidade = 'pessoa' AND a.entidade_id = ?1)
            OR (a.entidade = 'vinculo' AND a.entidade_id IN (SELECT id FROM vinculo WHERE pessoa_id = ?1))
         ORDER BY a.seq",
    )?;
    type Bruto =
        (i64, String, String, String, Option<String>, Option<String>, Option<String>, Option<String>);
    let brutos: Vec<Bruto> = stmt
        .query_map([pessoa_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?))
        })?
        .collect::<Result<_, _>>()?;
    let json_de = |s: &Option<String>| {
        s.as_deref().and_then(|t| serde_json::from_str::<Value>(t).ok()).unwrap_or(Value::Null)
    };

    let mut eventos = Vec::new();
    for (seq, ocorrido_em, acao, entidade, antes, depois, motivo, usuario) in brutos {
        let (antes, depois) = (json_de(&antes), json_de(&depois));
        let data_registro = relogio::data_local(&ocorrido_em).unwrap_or(hoje);
        let mut ev = EventoHistorico {
            id: seq.to_string(),
            data: formatar_data(data_registro),
            registrado_em: ocorrido_em,
            acao: AcaoHistorico::Mudanca,
            campo: String::new(),
            antes: None,
            depois: None,
            usuario,
            motivo,
        };
        match (entidade.as_str(), acao.as_str()) {
            ("pessoa", "criacao") => {
                ev.acao = AcaoHistorico::Criacao;
                ev.campo = "cadastro".into();
                ev.depois = depois["nome"].as_str().map(str::to_string);
            }
            ("pessoa", _) => {
                let campo = depois["campo"].as_str().unwrap_or("").to_string();
                if !ve(vis, classe_do_campo(&campo)) {
                    continue;
                }
                ev.acao = if acao == "correcao" { AcaoHistorico::Correcao } else { AcaoHistorico::Mudanca };
                ev.antes = mostrar_campo(&campo, antes["valor"].as_str());
                ev.depois = mostrar_campo(&campo, depois["valor"].as_str());
                ev.campo = campo;
            }
            ("vinculo", "criacao") => {
                ev.acao = if depois["evento"] == "readmissao" {
                    AcaoHistorico::Readmissao
                } else {
                    AcaoHistorico::Criacao
                };
                ev.campo = "vinculo".into();
                if let Some(i) = depois["inicio"].as_str() {
                    ev.data = i.to_string();
                }
                ev.depois = depois["tipo"].as_str().map(rotulo_tipo);
            }
            ("vinculo", _) if depois["evento"] == "desligamento" => {
                ev.acao = AcaoHistorico::Desligamento;
                ev.campo = "vinculo".into();
                let desconhecido = depois["encerramento_desconhecido"].as_bool().unwrap_or(false);
                let data = if desconhecido { &depois["ultima_informacao"] } else { &depois["encerramento"] };
                if let Some(d) = data.as_str() {
                    ev.data = d.to_string();
                }
                ev.depois = Some(if desconhecido {
                    "Encerramento em data desconhecida".into()
                } else {
                    format!(
                        "Desligado (último dia {})",
                        data.as_str().and_then(|d| ler_data(d).ok()).map(br).unwrap_or_default()
                    )
                });
            }
            ("vinculo", _) => {
                let campo = depois["campo"].as_str().unwrap_or("").to_string();
                let Some(serie) = serie_do_campo(&campo) else { continue };
                if !ve(vis, classe_do_campo(&campo)) {
                    continue;
                }
                let op = &depois["operacao"];
                let tipo = op["tipo"].as_str().unwrap_or("");
                let data_op = op["a_partir_de"]
                    .as_str()
                    .or_else(|| op["inicio"].as_str())
                    .and_then(|d| ler_data(d).ok());
                ev.campo = campo;
                match (tipo, data_op) {
                    ("mudanca", Some(d)) => {
                        ev.acao = if d > hoje { AcaoHistorico::Agendada } else { AcaoHistorico::Mudanca };
                        ev.data = formatar_data(d);
                        ev.antes =
                            d.previous_day().and_then(|v| valor_em_json(serie, &antes["linhas"], v, cat));
                        ev.depois = valor_em_json(serie, &depois["linhas"], d, cat);
                    }
                    ("correcao", Some(d)) => {
                        ev.acao = AcaoHistorico::Correcao;
                        ev.data = formatar_data(d);
                        ev.antes = valor_em_json(serie, &antes["linhas"], d, cat);
                        ev.depois = valor_em_json(serie, &depois["linhas"], d, cat);
                    }
                    ("mover_inicio", Some(d)) => {
                        ev.acao = AcaoHistorico::Correcao;
                        ev.data = formatar_data(d);
                        let id = op["linha_id"].as_str().unwrap_or("");
                        let antigo = antes["linhas"]
                            .as_array()
                            .and_then(|ls| ls.iter().find(|l| l["id"] == id))
                            .and_then(|l| l["inicio"].as_str())
                            .and_then(|s| ler_data(s).ok());
                        ev.antes = antigo.map(|a| format!("início em {}", br(a)));
                        ev.depois = Some(format!("início em {}", br(d)));
                    }
                    ("remover", _) => {
                        ev.acao = AcaoHistorico::Correcao;
                        let id = op["linha_id"].as_str().unwrap_or("");
                        let removida = antes["linhas"]
                            .as_array()
                            .and_then(|ls| ls.iter().find(|l| l["id"] == id))
                            .cloned();
                        if let Some(l) = removida
                            && let Some(d) = l["inicio"].as_str().and_then(|s| ler_data(s).ok())
                        {
                            ev.data = formatar_data(d);
                            ev.antes = valor_em_json(serie, &json!([l]), d, cat);
                            ev.depois = valor_em_json(serie, &depois["linhas"], d, cat);
                        }
                    }
                    _ => {}
                }
            }
            _ => continue,
        }
        eventos.push(ev);
    }
    eventos.sort_by(|a, b| {
        b.data
            .cmp(&a.data)
            .then_with(|| b.id.parse::<i64>().unwrap_or(0).cmp(&a.id.parse::<i64>().unwrap_or(0)))
    });
    Ok(eventos)
}

pub fn perfil(conn: &Connection, papel: Papel, pessoa_id: &str) -> Result<PessoaPerfil, Erro> {
    let vis = Visibilidade::de(papel);
    let hoje = relogio::hoje();
    let p = carregar_pessoa(conn, pessoa_id)?;
    let cat = carregar_catalogo(conn)?;
    let vinculos = carregar_vinculos(conn, Some(pessoa_id))?;
    let refs: Vec<&VinculoBd> = vinculos.iter().collect();
    let nums = numeros(&refs);
    let situacao = principal(&refs, hoje).and_then(|(_, s)| s);
    let mut vistas: Vec<VinculoVista> = vinculos
        .iter()
        .map(|v| vista_vinculo(v, nums.get(&v.id).copied().unwrap_or(1), &cat, vis, hoje))
        .collect();
    vistas.sort_by_key(|v| std::cmp::Reverse(v.numero));
    let tem_bancario =
        [&p.banco, &p.agencia, &p.conta, &p.pix_chave, &p.conta_situacao].iter().any(|c| c.is_some());
    let bancario = (vis.bancario && tem_bancario).then(|| BancarioMascarado {
        banco: p.banco.clone(),
        agencia: p.agencia.as_deref().map(mascarar_texto),
        conta: p.conta.as_deref().map(mascarar_texto),
        pix_chave: p.pix_chave.as_deref().map(mascarar_texto),
        conta_situacao: p.conta_situacao.clone(),
    });
    let pessoal = |v: &Option<String>| v.clone().filter(|_| vis.pessoal);
    Ok(PessoaPerfil {
        historico: historico(conn, pessoa_id, &cat, vis, hoje)?,
        id: p.id.clone(),
        matricula: p.matricula,
        versao: p.versao,
        nome: p.nome.clone(),
        nome_social: p.nome_social.clone(),
        apelido: p.apelido.clone(),
        telefone: p.telefone.clone(),
        nascimento: pessoal(&p.nascimento),
        cpf_mascarado: p.cpf.as_deref().filter(|_| vis.pessoal).map(mascarar),
        rg: pessoal(&p.rg),
        email: pessoal(&p.email),
        endereco: pessoal(&p.endereco),
        observacao: pessoal(&p.observacao),
        bancario,
        situacao,
        vinculos: vistas,
        visivel: vis,
    })
}

// =============================================================================================
// Escrita: criação, readmissão, desligamento
// =============================================================================================

/// Dados do vínculo novo (admissão ou readmissão).
#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct NovoVinculo {
    pub tipo: TipoVinculo,
    /// Admissão. Obrigatória, exceto no externo.
    #[serde(default)]
    pub inicio: Option<String>,
    /// Obrigatório em CLT e Informal; opcional no Contrato; não se aplica ao externo.
    #[serde(default)]
    pub cargo_id: Option<String>,
    /// Obrigatória em CLT; opcional em Informal e Contrato.
    #[serde(default)]
    pub tipo_escala: Option<TipoEscala>,
    /// Só no plantão 12x36.
    #[serde(default)]
    pub equipe_id: Option<String>,
    /// Fora do plantão (no plantão vale o turno da equipe).
    #[serde(default)]
    pub turno: Option<Turno>,
    /// Código do empregado na contabilidade (Onvio). Aceita o nome antigo `matricula`.
    #[serde(default, alias = "matricula")]
    pub codigo_contabilidade: Option<String>,
    /// Obrigatória no Contrato.
    #[serde(default)]
    pub especialidade: Option<String>,
    /// Salário individual (exceção, rara). Sem ele vale o salário do cargo.
    #[serde(default)]
    pub salario_individual_centavos: Option<i64>,
}

/// Pessoa nova com o primeiro vínculo.
#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct NovaPessoa {
    /// Matrícula `#N`. Sem ela, vale a sugerida (o próximo número nunca usado). Só na criação:
    /// depois, só a Direção corrige, com motivo.
    #[serde(default)]
    pub matricula: Option<i64>,
    pub nome: String,
    #[serde(default)]
    pub nome_social: Option<String>,
    #[serde(default)]
    pub apelido: Option<String>,
    /// Com ou sem pontuação; dígito verificador conferido.
    #[serde(default)]
    pub cpf: Option<String>,
    #[serde(default)]
    pub telefone: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub nascimento: Option<String>,
    /// Chave de pagamento; obrigatória no externo.
    #[serde(default)]
    pub pix_chave: Option<String>,
    #[serde(flatten)]
    pub vinculo: NovoVinculo,
}

/// Como encerrar um vínculo antigo ainda aberto (legado sem data) antes de readmitir.
#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct EncerrarAnterior {
    pub vinculo_id: String,
    /// Último dia do vínculo antigo. Sem data, marque `desconhecida`.
    #[serde(default)]
    pub data: Option<String>,
    #[serde(default)]
    pub desconhecida: bool,
    /// Obrigatório quando há data.
    #[serde(default)]
    pub motivo: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct Readmissao {
    #[serde(flatten)]
    pub vinculo: NovoVinculo,
    #[serde(default)]
    pub encerrar_anterior: Option<EncerrarAnterior>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Criado {
    /// Id da pessoa.
    pub id: String,
    pub vinculo_id: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct Desligamento {
    /// Último dia do vínculo (inclusive). Pode ser futuro (desligamento agendado).
    #[serde(default)]
    pub data: Option<String>,
    /// Encerramento em data desconhecida (legado). Dispensa `data`.
    #[serde(default)]
    pub desconhecida: bool,
    /// Obrigatório quando há data.
    #[serde(default)]
    pub motivo: Option<String>,
}

fn valor_escala(
    tx: &Connection,
    tipo: TipoEscala,
    equipe_id: Option<&str>,
    turno: Option<Turno>,
) -> Result<Valor, Erro> {
    match (tipo, equipe_id) {
        (TipoEscala::Plantao12x36, Some(eq)) => {
            let ativa: Option<bool> =
                tx.query_row("SELECT ativa FROM equipe WHERE id = ?1", [eq], |r| r.get(0)).optional()?;
            match ativa {
                None => Err(Erro::Invalido("equipe inexistente".into())),
                Some(false) => Err(Erro::Invalido("equipe desativada".into())),
                Some(true) => Ok(vec![Sql::Text(tipo.como_str().into()), Sql::Text(eq.into()), Sql::Null]),
            }
        }
        (TipoEscala::Plantao12x36, None) => Err(Erro::Invalido("o plantão 12x36 exige a equipe".into())),
        (_, Some(_)) => Err(Erro::Invalido("só o plantão 12x36 tem equipe".into())),
        (_, None) => Ok(vec![
            Sql::Text(tipo.como_str().into()),
            Sql::Null,
            turno.map_or(Sql::Null, |t| Sql::Text(t.como_str().into())),
        ]),
    }
}

fn valor_cargo(tx: &Connection, cargo_id: &str) -> Result<Valor, Erro> {
    let ativo: Option<bool> =
        tx.query_row("SELECT ativo FROM cargo WHERE id = ?1", [cargo_id], |r| r.get(0)).optional()?;
    match ativo {
        None => Err(Erro::Invalido("cargo inexistente".into())),
        Some(false) => Err(Erro::Invalido("cargo desativado".into())),
        Some(true) => Ok(vec![Sql::Text(cargo_id.into())]),
    }
}

fn valor_salario(centavos: i64) -> Result<Valor, Erro> {
    if centavos < 0 {
        return Err(Erro::Invalido("o salário não pode ser negativo".into()));
    }
    Ok(vec![Sql::Integer(centavos)])
}

/// Cria o vínculo e as primeiras linhas das séries. `evento`: `admissao` ou `readmissao`.
fn criar_vinculo(
    tx: &Transaction<'_>,
    usuario_id: &str,
    pessoa_id: &str,
    n: &NovoVinculo,
    evento: &str,
    origem: &str,
) -> Result<String, Erro> {
    let tipo = n.tipo;
    let inicio = data_opcional(n.inicio.as_deref(), "início")?;
    if tipo.exige_inicio() && inicio.is_none() {
        return Err(Erro::Invalido("informe a data de início (admissão)".into()));
    }
    let especialidade = opcional(n.especialidade.as_deref(), 120, "a especialidade")?;
    if tipo == TipoVinculo::Contrato && especialidade.is_none() {
        return Err(Erro::Invalido("o contrato exige a especialidade".into()));
    }
    let codigo_contabilidade = opcional(n.codigo_contabilidade.as_deref(), 40, "o código da contabilidade")?;
    let cargo_id = n.cargo_id.as_deref().map(str::trim).filter(|c| !c.is_empty());
    if !tipo.aceita_cargo_e_escala()
        && (cargo_id.is_some() || n.tipo_escala.is_some() || n.salario_individual_centavos.is_some())
    {
        return Err(Erro::Invalido("o vínculo externo não tem cargo, escala nem salário".into()));
    }
    if tipo.exige_cargo() && cargo_id.is_none() {
        return Err(Erro::Invalido("informe o cargo".into()));
    }
    if tipo.exige_escala() && n.tipo_escala.is_none() {
        return Err(Erro::Invalido("informe a escala".into()));
    }
    if tipo == TipoVinculo::ExternoExtra {
        let (telefone, pix): (Option<String>, Option<String>) =
            tx.query_row("SELECT telefone, pix_chave FROM pessoa WHERE id = ?1", [pessoa_id], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
        if telefone.is_none() || pix.is_none() {
            return Err(Erro::Invalido("o externo precisa de telefone e chave de pagamento (PIX)".into()));
        }
    }
    // Um vínculo aberto por tipo; o novo começa depois do fim do anterior do mesmo tipo.
    type Anterior = (Option<String>, Option<String>, bool, Option<String>);
    let anteriores: Vec<Anterior> = tx
        .prepare_cached(
            "SELECT inicio, encerramento, encerramento_desconhecido, ultima_informacao FROM vinculo
             WHERE pessoa_id = ?1 AND tipo = ?2",
        )?
        .query_map(params![pessoa_id, tipo.como_str()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<Result<_, _>>()?;
    for (_, enc, desconhecido, ultima) in &anteriores {
        if enc.is_none() && !desconhecido {
            return Err(Erro::ConflitoCodigo {
                codigo: "vinculo_aberto",
                mensagem: "esta pessoa já tem um vínculo aberto deste tipo; encerre-o antes".into(),
            });
        }
        let fim = if *desconhecido { ultima } else { enc };
        if let (Some(fim), Some(i)) = (fim.as_deref().and_then(|f| ler_data(f).ok()), inicio)
            && i <= fim
        {
            return Err(Erro::Invalido(format!(
                "o novo vínculo precisa começar depois do fim do anterior ({})",
                br(fim)
            )));
        }
    }
    let valor_cargo_v = cargo_id.map(|c| valor_cargo(tx, c)).transpose()?;
    let valor_escala_v =
        n.tipo_escala.map(|t| valor_escala(tx, t, n.equipe_id.as_deref(), n.turno)).transpose()?;
    if n.tipo_escala.is_none() && n.equipe_id.is_some() {
        return Err(Erro::Invalido("informe o tipo de escala da equipe".into()));
    }
    let valor_salario_v = n.salario_individual_centavos.map(valor_salario).transpose()?;

    let id = relogio::novo_id();
    let agora = relogio::agora();
    tx.execute(
        "INSERT INTO vinculo (id, pessoa_id, tipo, inicio, codigo_contabilidade, especialidade, criado_em, atualizado_em)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
        params![id, pessoa_id, tipo.como_str(), inicio.map(formatar_data), codigo_contabilidade, especialidade, agora],
    )?;
    if let Some(i) = inicio {
        if let Some(v) = valor_cargo_v {
            vigencias::abrir(tx, Serie::VinculoCargo, &id, i, v)?;
        }
        if let Some(v) = valor_escala_v {
            vigencias::abrir(tx, Serie::VinculoEscala, &id, i, v)?;
        }
        if let Some(v) = valor_salario_v {
            vigencias::abrir(tx, Serie::VinculoSalarioExcecao, &id, i, v)?;
        }
    }
    auditoria::registrar(
        tx,
        Registro {
            acao: "criacao",
            entidade: "vinculo",
            entidade_id: &id,
            usuario_id: Some(usuario_id),
            depois: Some(json!({
                "evento": evento,
                "pessoa_id": pessoa_id,
                "tipo": tipo.como_str(),
                "inicio": inicio.map(formatar_data),
                "cargo_id": cargo_id,
                "tipo_escala": n.tipo_escala.map(TipoEscala::como_str),
                "equipe_id": n.equipe_id,
                "codigo_contabilidade": codigo_contabilidade,
                "especialidade": especialidade,
                "salario_individual_centavos": n.salario_individual_centavos,
            })),
            origem,
            ..Default::default()
        },
    )?;
    Ok(id)
}

pub fn criar(tx: &Transaction<'_>, usuario_id: &str, n: &NovaPessoa, origem: &str) -> Result<Criado, Erro> {
    let nome = auth::validar_nome(&n.nome)?;
    let nome_social = opcional(n.nome_social.as_deref(), 120, "o nome social")?;
    let apelido = opcional(n.apelido.as_deref(), 60, "o apelido")?;
    let telefone = opcional(n.telefone.as_deref(), 40, "o telefone")?;
    let email = opcional(n.email.as_deref(), 120, "o e-mail")?;
    if email.as_deref().is_some_and(|e| !e.contains('@')) {
        return Err(Erro::Invalido("e-mail inválido".into()));
    }
    let nascimento = data_opcional(n.nascimento.as_deref(), "nascimento")?;
    let pix = opcional(n.pix_chave.as_deref(), 120, "a chave PIX")?;
    let cpf = cpf_opcional(n.cpf.as_deref())?;
    if let Some(c) = &cpf {
        conferir_cpf_livre(tx, c, None)?;
    }
    let matricula = match n.matricula {
        Some(m) => {
            conferir_matricula_livre(tx, m, None)?;
            m
        }
        None => matricula_sugerida(tx)?,
    };
    let id = relogio::novo_id();
    let agora = relogio::agora();
    tx.execute(
        "INSERT INTO pessoa (id, nome, nome_busca, nome_social, apelido, data_nascimento, cpf, telefone, email,
                             pix_chave, criado_em, atualizado_em, matricula)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?11, ?12)",
        params![
            id,
            nome,
            nome_busca(&nome, nome_social.as_deref(), apelido.as_deref()),
            nome_social,
            apelido,
            nascimento.map(formatar_data),
            cpf.as_ref().map(Cpf::digitos),
            telefone,
            email,
            pix,
            agora,
            matricula
        ],
    )?;
    tx.execute(
        "INSERT INTO matricula_usada (numero, pessoa_id, usada_em) VALUES (?1, ?2, ?3)",
        params![matricula, id, agora],
    )?;
    auditoria::registrar(
        tx,
        Registro {
            acao: "criacao",
            entidade: "pessoa",
            entidade_id: &id,
            usuario_id: Some(usuario_id),
            depois: Some(json!({
                "nome": nome, "nome_social": nome_social, "apelido": apelido, "telefone": telefone,
                "email": email, "nascimento": nascimento.map(formatar_data), "cpf": cpf.as_ref().map(Cpf::digitos),
                "pix_chave": pix, "versao": 1, "matricula": matricula,
            })),
            origem,
            ..Default::default()
        },
    )?;
    let vinculo_id = criar_vinculo(tx, usuario_id, &id, &n.vinculo, "admissao", origem)?;
    Ok(Criado { id, vinculo_id })
}

pub fn readmitir(
    tx: &Transaction<'_>,
    usuario_id: &str,
    pessoa_id: &str,
    r: &Readmissao,
    origem: &str,
) -> Result<Criado, Erro> {
    carregar_pessoa(tx, pessoa_id)?;
    if let Some(e) = &r.encerrar_anterior {
        let v = carregar_vinculo(tx, &e.vinculo_id)?;
        if v.pessoa_id != pessoa_id {
            return Err(Erro::NaoEncontrado);
        }
        let d = Desligamento { data: e.data.clone(), desconhecida: e.desconhecida, motivo: e.motivo.clone() };
        desligar(tx, usuario_id, &e.vinculo_id, &d, origem)?;
    }
    let vinculo_id = criar_vinculo(tx, usuario_id, pessoa_id, &r.vinculo, "readmissao", origem)?;
    Ok(Criado { id: pessoa_id.to_string(), vinculo_id })
}

/// Desliga um vínculo aberto e fecha as séries. Devolve o id da pessoa.
pub fn desligar(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vinculo_id: &str,
    d: &Desligamento,
    origem: &str,
) -> Result<String, Erro> {
    let v = carregar_vinculo(tx, vinculo_id)?;
    if !v.datas.aberto() {
        return Err(Erro::ConflitoCodigo {
            codigo: "vinculo_encerrado",
            mensagem: "este vínculo já foi encerrado".into(),
        });
    }
    let motivo = opcional(d.motivo.as_deref(), 500, "o motivo")?;
    let (encerramento, ultima, fim_exclusivo) = if d.desconhecida {
        let Some(inicio) = v.datas.inicio else {
            return Err(Erro::Invalido("informe a data do encerramento".into()));
        };
        // Última informação: o início mais recente conhecido (admissão ou linha de vigência).
        let ultima = [&v.cargo, &v.escala, &v.salario]
            .iter()
            .flat_map(|ls| ls.iter().map(|l| l.vigencia.inicio))
            .chain([inicio])
            .max()
            .unwrap_or(inicio);
        (None, Some(ultima), ultima.next_day())
    } else {
        let Some(data) = data_opcional(d.data.as_deref(), "data do desligamento")? else {
            return Err(Erro::Invalido("informe a data do desligamento ou marque como desconhecida".into()));
        };
        if motivo.is_none() {
            return Err(Erro::Invalido("o desligamento exige motivo".into()));
        }
        if v.datas.inicio.is_some_and(|i| data < i) {
            return Err(Erro::Invalido("o desligamento não pode ser antes da admissão".into()));
        }
        (Some(data), None, data.next_day())
    };
    let fim = fim_exclusivo.ok_or_else(|| Erro::Invalido("data fora do calendário".into()))?;
    for serie in [Serie::VinculoCargo, Serie::VinculoEscala, Serie::VinculoSalarioExcecao] {
        vigencias::fechar_tudo(tx, serie, vinculo_id, fim)?;
    }
    tx.execute(
        "UPDATE vinculo SET encerramento = ?2, encerramento_desconhecido = ?3, ultima_informacao = ?4,
                motivo_encerramento = ?5, versao = versao + 1, atualizado_em = ?6
         WHERE id = ?1",
        params![
            vinculo_id,
            encerramento.map(formatar_data),
            d.desconhecida,
            ultima.map(formatar_data),
            motivo,
            relogio::agora()
        ],
    )?;
    auditoria::registrar(
        tx,
        Registro {
            acao: "mudanca",
            entidade: "vinculo",
            entidade_id: vinculo_id,
            usuario_id: Some(usuario_id),
            antes: Some(json!({ "encerramento": null })),
            depois: Some(json!({
                "evento": "desligamento",
                "encerramento": encerramento.map(formatar_data),
                "encerramento_desconhecido": d.desconhecida,
                "ultima_informacao": ultima.map(formatar_data),
            })),
            motivo: motivo.as_deref(),
            origem,
            ..Default::default()
        },
    )?;
    Ok(v.pessoa_id)
}

// =============================================================================================
// Escrita: campos com vigência (classe B)
// =============================================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum TipoAlteracao {
    /// Fato novo: fecha a linha vigente na véspera e abre outra na data.
    Mudanca,
    /// Estava errado: altera no lugar ou move a fronteira.
    Correcao,
}

/// Data, tipo (mudança ou correção), motivo e versão vista de uma alteração de série.
#[derive(Debug, Clone, Copy)]
pub struct ComoAlterar<'a> {
    pub a_partir_de: &'a str,
    pub tipo: TipoAlteracao,
    pub motivo: Option<&'a str>,
    /// Versão da série que o cliente leu; se mudou, 409 `vigencia_alterada`.
    pub versao_vista: Option<&'a str>,
}

impl ComoAlterar<'_> {
    pub(crate) fn alteracao(&self, valor: Option<Valor>) -> Result<Alteracao<String, Valor>, Erro> {
        let data = data_obrigatoria(self.a_partir_de, "a partir de")?;
        Ok(match self.tipo {
            TipoAlteracao::Mudanca => Alteracao::Mudanca { data, valor },
            TipoAlteracao::Correcao => Alteracao::Correcao { data, valor },
        })
    }
}

/// Valor de uma série de vínculo, ainda não validado.
pub enum ValorVinculo {
    Cargo(Option<String>),
    Escala(Option<(TipoEscala, Option<String>, Option<Turno>)>),
    Salario(Option<i64>),
}

/// Altera cargo, escala ou salário individual de um vínculo. Devolve o id da pessoa.
pub fn alterar_serie_vinculo(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vinculo_id: &str,
    valor: ValorVinculo,
    como: ComoAlterar<'_>,
) -> Result<String, Erro> {
    let v = carregar_vinculo(tx, vinculo_id)?;
    let (serie, valor) = match valor {
        ValorVinculo::Cargo(c) => (Serie::VinculoCargo, c.map(|c| valor_cargo(tx, &c)).transpose()?),
        ValorVinculo::Escala(e) => {
            (Serie::VinculoEscala, e.map(|(t, eq, tu)| valor_escala(tx, t, eq.as_deref(), tu)).transpose()?)
        }
        ValorVinculo::Salario(s) => (Serie::VinculoSalarioExcecao, s.map(valor_salario).transpose()?),
    };
    let limite = v.limite(serie)?;
    vigencias::alterar(
        tx,
        Pedido {
            serie,
            dono_id: vinculo_id,
            alteracao: como.alteracao(valor)?,
            limite,
            motivo: como.motivo,
            versao_vista: como.versao_vista,
            usuario_id,
            origem: "ui",
        },
    )?;
    Ok(v.pessoa_id)
}

/// Ajuste de uma linha: mover o início ou remover (um dos dois).
#[derive(Debug, Clone, Copy, Default)]
pub struct Ajuste<'a> {
    pub inicio: Option<&'a str>,
    pub remover: bool,
    pub motivo: Option<&'a str>,
    pub versao_vista: Option<&'a str>,
}

/// Aplica um [`Ajuste`] a uma linha. Devolve o id do dono da série.
pub fn ajustar_linha(
    tx: &Transaction<'_>,
    usuario_id: &str,
    serie: Serie,
    linha_id: &str,
    a: Ajuste<'_>,
) -> Result<String, Erro> {
    let Ajuste { inicio, remover, motivo, versao_vista } = a;
    let dono: String = tx
        .query_row(
            &format!("SELECT {} FROM {} WHERE id = ?1", serie.dono(), serie.tabela()),
            [linha_id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or(Erro::NaoEncontrado)?;
    let alteracao = match (inicio, remover) {
        (Some(i), false) => {
            Alteracao::MoverInicio { id: linha_id.to_string(), inicio: data_obrigatoria(i, "início")? }
        }
        (None, true) => Alteracao::Remover { id: linha_id.to_string() },
        _ => return Err(Erro::Invalido("informe um novo início ou peça a remoção (um dos dois)".into())),
    };
    let limite = match serie {
        Serie::VinculoCargo | Serie::VinculoEscala | Serie::VinculoSalarioExcecao => {
            carregar_vinculo(tx, &dono)?.limite(serie)?
        }
        Serie::CargoSalario | Serie::EquipeAncora => Limite::Livre,
    };
    vigencias::alterar(
        tx,
        Pedido { serie, dono_id: &dono, alteracao, limite, motivo, versao_vista, usuario_id, origem: "ui" },
    )?;
    Ok(dono)
}

/// Pessoa dona de um vínculo.
pub fn pessoa_do_vinculo(conn: &Connection, vinculo_id: &str) -> Result<String, Erro> {
    conn.query_row("SELECT pessoa_id FROM vinculo WHERE id = ?1", [vinculo_id], |r| r.get(0))
        .optional()?
        .ok_or(Erro::NaoEncontrado)
}

// =============================================================================================
// Escrita: campos sem vigência (classe A), com conflito por campo
// =============================================================================================

/// Campos da pessoa editáveis um a um.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum CampoPessoa {
    Nome,
    NomeSocial,
    Apelido,
    Telefone,
    Email,
    Endereco,
    Rg,
    Nascimento,
    Observacao,
    Cpf,
    Banco,
    Agencia,
    Conta,
    PixChave,
    ContaSituacao,
}

impl CampoPessoa {
    pub fn como_str(self) -> &'static str {
        match self {
            CampoPessoa::Nome => "nome",
            CampoPessoa::NomeSocial => "nome_social",
            CampoPessoa::Apelido => "apelido",
            CampoPessoa::Telefone => "telefone",
            CampoPessoa::Email => "email",
            CampoPessoa::Endereco => "endereco",
            CampoPessoa::Rg => "rg",
            CampoPessoa::Nascimento => "nascimento",
            CampoPessoa::Observacao => "observacao",
            CampoPessoa::Cpf => "cpf",
            CampoPessoa::Banco => "banco",
            CampoPessoa::Agencia => "agencia",
            CampoPessoa::Conta => "conta",
            CampoPessoa::PixChave => "pix_chave",
            CampoPessoa::ContaSituacao => "conta_situacao",
        }
    }

    fn coluna(self) -> &'static str {
        match self {
            CampoPessoa::Nascimento => "data_nascimento",
            outro => outro.como_str(),
        }
    }

    fn atual(self, p: &PessoaBd) -> Option<String> {
        match self {
            CampoPessoa::Nome => Some(p.nome.clone()),
            CampoPessoa::NomeSocial => p.nome_social.clone(),
            CampoPessoa::Apelido => p.apelido.clone(),
            CampoPessoa::Telefone => p.telefone.clone(),
            CampoPessoa::Email => p.email.clone(),
            CampoPessoa::Endereco => p.endereco.clone(),
            CampoPessoa::Rg => p.rg.clone(),
            CampoPessoa::Nascimento => p.nascimento.clone(),
            CampoPessoa::Observacao => p.observacao.clone(),
            CampoPessoa::Cpf => p.cpf.clone(),
            CampoPessoa::Banco => p.banco.clone(),
            CampoPessoa::Agencia => p.agencia.clone(),
            CampoPessoa::Conta => p.conta.clone(),
            CampoPessoa::PixChave => p.pix_chave.clone(),
            CampoPessoa::ContaSituacao => p.conta_situacao.clone(),
        }
    }

    /// Valida e normaliza o valor novo.
    fn normalizar(self, valor: Option<&str>) -> Result<Option<String>, Erro> {
        match self {
            CampoPessoa::Nome => Ok(Some(auth::validar_nome(valor.unwrap_or(""))?)),
            CampoPessoa::Nascimento => Ok(data_opcional(valor, "nascimento")?.map(formatar_data)),
            CampoPessoa::Cpf => Ok(cpf_opcional(valor)?.map(|c| c.digitos().to_string())),
            CampoPessoa::Email => {
                let e = opcional(valor, 120, "o e-mail")?;
                if e.as_deref().is_some_and(|e| !e.contains('@')) {
                    return Err(Erro::Invalido("e-mail inválido".into()));
                }
                Ok(e)
            }
            CampoPessoa::Telefone => opcional(valor, 40, "o telefone"),
            CampoPessoa::Apelido => opcional(valor, 60, "o apelido"),
            CampoPessoa::NomeSocial => opcional(valor, 120, "o nome social"),
            CampoPessoa::Endereco => opcional(valor, 300, "o endereço"),
            CampoPessoa::Observacao => opcional(valor, 2000, "a observação"),
            _ => opcional(valor, 120, "o campo"),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct AlteracaoCampo {
    pub campo: CampoPessoa,
    /// `null` ou vazio apaga (exceto o nome).
    pub valor: Option<String>,
    /// Versão da pessoa que o cliente leu.
    pub versao: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct NovaVersao {
    pub versao: i64,
}

pub fn alterar_campo(
    tx: &Transaction<'_>,
    usuario_id: &str,
    pessoa_id: &str,
    a: &AlteracaoCampo,
) -> Result<NovaVersao, Erro> {
    let p = carregar_pessoa(tx, pessoa_id)?;
    let campo = a.campo;
    let novo = campo.normalizar(a.valor.as_deref())?;
    if a.versao > p.versao || a.versao < 1 {
        return Err(Erro::Invalido("versão inválida".into()));
    }
    if a.versao < p.versao {
        // Alguém gravou depois da versão lida. Conflito só se foi este mesmo campo.
        let ultima: Option<(String, Option<String>)> = tx
            .query_row(
                "SELECT a.ocorrido_em, u.nome FROM auditoria a LEFT JOIN usuario u ON u.id = a.usuario_id
                 WHERE a.entidade = 'pessoa' AND a.entidade_id = ?1
                   AND json_extract(a.depois, '$.campo') = ?2 AND json_extract(a.depois, '$.versao') > ?3
                 ORDER BY a.seq DESC LIMIT 1",
                params![pessoa_id, campo.como_str(), a.versao],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((alterado_em, alterado_por)) = ultima {
            return Err(Erro::ConflitoCampo(Box::new(ConflitoCampo {
                erro: "conflito_campo".into(),
                mensagem: format!(
                    "este campo foi alterado por {} enquanto você editava",
                    alterado_por.as_deref().unwrap_or("outra pessoa")
                ),
                campo: campo.como_str().into(),
                valor_atual: mostrar_campo(campo.como_str(), campo.atual(&p).as_deref()),
                alterado_por,
                alterado_em: Some(alterado_em),
                versao: p.versao,
            })));
        }
    }
    let atual = campo.atual(&p);
    if atual == novo {
        return Ok(NovaVersao { versao: p.versao });
    }
    if campo == CampoPessoa::Cpf
        && let Some(c) = &novo
    {
        conferir_cpf_livre(tx, &Cpf::ler(c).map_err(|e| Erro::Invalido(e.to_string()))?, Some(pessoa_id))?;
    }
    let versao = p.versao + 1;
    tx.execute(
        &format!("UPDATE pessoa SET {} = ?2, versao = ?3, atualizado_em = ?4 WHERE id = ?1", campo.coluna()),
        params![pessoa_id, novo, versao, relogio::agora()],
    )?;
    if matches!(campo, CampoPessoa::Nome | CampoPessoa::NomeSocial | CampoPessoa::Apelido) {
        let (nome, social, apelido): (String, Option<String>, Option<String>) =
            tx.query_row("SELECT nome, nome_social, apelido FROM pessoa WHERE id = ?1", [pessoa_id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })?;
        tx.execute(
            "UPDATE pessoa SET nome_busca = ?2 WHERE id = ?1",
            params![pessoa_id, nome_busca(&nome, social.as_deref(), apelido.as_deref())],
        )?;
    }
    auditoria::registrar(
        tx,
        Registro {
            acao: "mudanca",
            entidade: "pessoa",
            entidade_id: pessoa_id,
            usuario_id: Some(usuario_id),
            antes: Some(json!({ "campo": campo.como_str(), "valor": atual })),
            depois: Some(json!({ "campo": campo.como_str(), "valor": novo, "versao": versao })),
            origem: "ui",
            ..Default::default()
        },
    )?;
    Ok(NovaVersao { versao })
}

// =============================================================================================
// Revelar (acesso sensível) e busca de readmissão
// =============================================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum CampoRevelar {
    Cpf,
    Bancario,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct PedidoRevelar {
    pub campo: CampoRevelar,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct DadosBancarios {
    pub banco: Option<String>,
    pub agencia: Option<String>,
    pub conta: Option<String>,
    pub pix_chave: Option<String>,
    pub conta_situacao: Option<String>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct Revelado {
    /// 11 dígitos, sem pontuação (só quando `campo = cpf`).
    pub cpf: Option<String>,
    /// Só quando `campo = bancario`.
    pub bancario: Option<DadosBancarios>,
}

/// Mostra o valor completo e registra o acesso em `acesso_sensivel`, na mesma transação.
pub fn revelar(
    tx: &Transaction<'_>,
    usuario_id: &str,
    papel: Papel,
    pessoa_id: &str,
    campo: CampoRevelar,
) -> Result<Revelado, Erro> {
    let classe = match campo {
        CampoRevelar::Cpf => ClasseSensibilidade::Pessoal,
        CampoRevelar::Bancario => ClasseSensibilidade::Bancario,
    };
    if !papel.ve_classe(classe) {
        return Err(Erro::Proibido);
    }
    let p = carregar_pessoa(tx, pessoa_id)?;
    let (campos, revelado) = match campo {
        CampoRevelar::Cpf => (json!(["cpf"]), Revelado { cpf: p.cpf.clone(), bancario: None }),
        CampoRevelar::Bancario => (
            json!(["banco", "agencia", "conta", "pix_chave", "conta_situacao"]),
            Revelado {
                cpf: None,
                bancario: Some(DadosBancarios {
                    banco: p.banco.clone(),
                    agencia: p.agencia.clone(),
                    conta: p.conta.clone(),
                    pix_chave: p.pix_chave.clone(),
                    conta_situacao: p.conta_situacao.clone(),
                }),
            },
        ),
    };
    tx.execute(
        "INSERT INTO acesso_sensivel (ocorrido_em, usuario_id, classe, tipo, alvo) VALUES (?1, ?2, ?3, 'campo', ?4)",
        params![
            relogio::agora(),
            usuario_id,
            classe.como_str(),
            json!({ "pessoa_id": pessoa_id, "campos": campos }).to_string()
        ],
    )?;
    Ok(revelado)
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct BuscaReadmissao {
    /// Nome (parte dele) ou CPF.
    pub busca: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Coincidencia {
    Cpf,
    Nome,
}

/// Pré-preenchimento do vínculo novo, a partir do último (editável, nunca copiado sozinho).
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct Sugestao {
    pub tipo: TipoVinculo,
    pub cargo_id: Option<String>,
    pub tipo_escala: Option<TipoEscala>,
    pub equipe_id: Option<String>,
    pub turno: Option<Turno>,
    pub especialidade: Option<String>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct UltimoVinculo {
    pub id: String,
    pub tipo: TipoVinculo,
    pub inicio: Option<String>,
    pub encerramento: Option<String>,
    pub encerramento_desconhecido: bool,
    /// Ainda aberto: o fluxo precisa pedir a data de encerramento (ou "desconhecida") antes.
    pub aberto: bool,
    pub cargo: Option<RefCargo>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct Candidato {
    pub id: String,
    pub nome: String,
    pub apelido: Option<String>,
    pub situacao: Option<Situacao>,
    pub coincidencia: Coincidencia,
    pub telefone: Option<String>,
    pub ultimo_vinculo: Option<UltimoVinculo>,
    pub sugestao: Option<Sugestao>,
}

pub fn buscar_readmissao(conn: &Connection, busca: &str) -> Result<Vec<Candidato>, Erro> {
    let digitos: String = busca.chars().filter(char::is_ascii_digit).collect();
    let termo = normalizar_busca(busca);
    let por_cpf = digitos.len() == 11;
    if !por_cpf && termo.chars().count() < 2 {
        return Ok(Vec::new());
    }
    let hoje = relogio::hoje();
    let cat = carregar_catalogo(conn)?;
    let padrao = format!("%{}%", termo.replace(['%', '_'], ""));
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT {COLUNAS_PESSOA} FROM pessoa
         WHERE mesclada_em IS NULL AND (cpf = ?1 OR (?2 = 0 AND nome_busca LIKE ?3))
         ORDER BY (cpf = ?1) DESC, nome_busca LIMIT 10"
    ))?;
    let pessoas: Vec<PessoaBd> =
        stmt.query_map(params![digitos, por_cpf, padrao], pessoa_de)?.collect::<Result<_, _>>()?;
    let mut saida = Vec::with_capacity(pessoas.len());
    for p in pessoas {
        let vinculos = carregar_vinculos(conn, Some(&p.id))?;
        let refs: Vec<&VinculoBd> = vinculos.iter().collect();
        let situacao = principal(&refs, hoje).and_then(|(_, s)| s);
        let ultimo = refs.iter().max_by_key(|v| v.ordem());
        let (ultimo_vinculo, sugestao) = match ultimo {
            Some(v) => {
                let d = v.data_ref(hoje);
                let cargo_id = vigencias::vigente(&v.cargo, d).and_then(|l| texto(&l.valor, 0));
                let escala = vigencias::vigente(&v.escala, d).map(|l| cat.escala(&l.valor));
                (
                    Some(UltimoVinculo {
                        id: v.id.clone(),
                        tipo: v.tipo,
                        inicio: v.datas.inicio.map(formatar_data),
                        encerramento: v.datas.encerramento.map(formatar_data),
                        encerramento_desconhecido: v.datas.encerramento_desconhecido,
                        aberto: v.datas.aberto(),
                        cargo: cargo_id.as_deref().map(|c| cat.ref_cargo(c)),
                    }),
                    Some(Sugestao {
                        tipo: v.tipo,
                        cargo_id: cargo_id.filter(|c| cat.cargos.get(c).is_some_and(|x| x.ativo)),
                        tipo_escala: escala.as_ref().map(|e| e.tipo),
                        equipe_id: escala
                            .as_ref()
                            .and_then(|e| e.equipe.as_ref().map(|q| q.id.clone()))
                            .filter(|q| cat.equipes.get(q).is_some_and(|x| x.ativa)),
                        turno: escala.as_ref().and_then(|e| if e.equipe.is_none() { e.turno } else { None }),
                        especialidade: v.especialidade.clone(),
                    }),
                )
            }
            None => (None, None),
        };
        saida.push(Candidato {
            coincidencia: if por_cpf && p.cpf.as_deref() == Some(digitos.as_str()) {
                Coincidencia::Cpf
            } else {
                Coincidencia::Nome
            },
            id: p.id,
            nome: p.nome,
            apelido: p.apelido,
            situacao,
            telefone: p.telefone,
            ultimo_vinculo,
            sugestao,
        });
    }
    Ok(saida)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn busca_sem_acento_e_espacos() {
        assert_eq!(normalizar_busca("  João  da   Conceição "), "joao da conceicao");
        assert_eq!(nome_busca("Ana Exemplo", None, Some("Aninha")), "ana exemplo aninha");
    }

    #[test]
    fn query_string_com_listas() {
        let f = FiltroLista::da_query(Some(
            "visao=todos&vinculo=clt&vinculo=informal&busca=jo%C3%A3o+ex&em=2026-01-31",
        ))
        .unwrap();
        assert_eq!(f.visao, Visao::Todos);
        assert_eq!(f.tipos, [TipoVinculo::Clt, TipoVinculo::Informal]);
        assert_eq!(f.busca.as_deref(), Some("joão ex"));
        assert_eq!(f.em.map(formatar_data).as_deref(), Some("2026-01-31"));
        assert!(FiltroLista::da_query(Some("visao=outra")).is_err());
        assert_eq!(decodificar("100%"), "100%");
    }

    #[test]
    fn mascaras() {
        assert_eq!(mascarar_texto("12345-6"), "••••-6");
        assert_eq!(mostrar_campo("conta", Some("98")), Some("••••98".into()));
        assert_eq!(mostrar_campo("telefone", None), None);
    }
}
