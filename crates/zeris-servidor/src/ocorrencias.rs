//! Ocorrências (arquitetura §6). Fatia 1b: férias e afastamentos. F2, fatia 1: todos os efeitos
//! do enum fechado, os dias afetados por competência (`ocorrencia_dia`), os extras de D31 e o
//! conflito por campo da grade (ADR 0010). Período declarado `[inicio, fim]` (fim inclusive).
//! Nada é calculado com os dias (VA, VT e folha são da F3).
//!
//! Sensibilidade: a classe vem do tipo. Quem não vê a classe recebe só "Ausência" e o período,
//! sem o tipo, a observação nem os dados das férias.
//!
//! [PENDENTE, D29] Nenhum cálculo de férias (período aquisitivo, concessivo, saldo, vencimento):
//! os dados das férias são só registrados.

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::Date;
use zeris_dominio::ficha::{DiasAfetados, EfeitoOcorrencia, ModalidadeExtra};
use zeris_dominio::vigencia::br;
use zeris_dominio::{ClasseSensibilidade, formatar_data, ler_data};

use crate::concessoes::Concessao;
use crate::erro::Erro;
use crate::escala::{self, TipoDiaTrabalho};
use crate::ficha::{IdCriado, auditar, classe_bd, conferir_versao};
use crate::pessoas::{self, Turno, Visibilidade, data_obrigatoria, data_opcional, opcional};
use crate::triagem::{sem_vinculo, vinculo_na_data};
use crate::{documentos, parametros, relogio};

/// Efeitos aceitos: desde a F2, fatia 1, todos os do enum fechado. Nada é calculado com eles
/// aqui (F3, D30).
pub const EFEITOS_ACEITOS: &[EfeitoOcorrencia] = EfeitoOcorrencia::TODOS;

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
    /// Enum fechado; imutável depois do primeiro uso.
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
        Err(Erro::Invalido(format!("o efeito \"{}\" não é aceito", e.rotulo())))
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
// Ocorrências
// =============================================================================================

/// [HIPÓTESE] máximo de dias marcados à mão numa ocorrência.
const MAX_DIAS_MANUAIS: usize = 400;

/// Dados próprios das férias, só registrados.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize, utoipa::ToSchema)]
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

/// Situação do pagamento do extra (D31: sempre PIX). O lançamento financeiro é da F3.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SituacaoPagamento {
    APagar,
    Pago,
}

impl SituacaoPagamento {
    fn como_str(self) -> &'static str {
        match self {
            SituacaoPagamento::APagar => "a_pagar",
            SituacaoPagamento::Pago => "pago",
        }
    }
}

/// Dados do extra (D31).
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, utoipa::ToSchema)]
pub struct DadosExtra {
    pub modalidade: ModalidadeExtra,
    /// Centavos. Ausente = o padrão do parâmetro vigente no dia. Não se aplica ao interno no
    /// contracheque.
    #[serde(default)]
    pub valor_centavos: Option<i64>,
    /// Só no interno no contracheque: percentual acima do "dia comum", em 1/10000 (6067 =
    /// 60,67%). Ausente = o padrão. Só registrado: a base do "dia comum" está pendente (D31).
    #[serde(default)]
    pub percentual: Option<i64>,
    /// Obrigatório quando o valor (ou o percentual) difere do padrão.
    #[serde(default)]
    pub valor_motivo: Option<String>,
    /// Terceirizado: a empresa (obrigatória).
    #[serde(default)]
    pub fornecedor_id: Option<String>,
    /// Ausente = a pagar. Não se aplica ao interno no contracheque.
    #[serde(default)]
    pub pagamento: Option<SituacaoPagamento>,
    /// Dia do PIX (obrigatório quando pago).
    #[serde(default)]
    pub pago_em: Option<String>,
    /// Dia (`D`, 07h–19h) ou Noite (`N`, 19h–07h). Ausente conta como Dia. No interno no
    /// contracheque, a Noite soma o noturno no folha do mês (D40).
    #[serde(default)]
    pub turno: Option<Turno>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, utoipa::ToSchema)]
pub struct DadosOcorrencia {
    /// Pessoa (na grade). O vínculo é o ativo no início. Na ficha o vínculo vem da rota; no extra
    /// terceirizado sem pessoa, fica ausente.
    #[serde(default)]
    pub pessoa_id: Option<String>,
    pub tipo_id: String,
    pub inicio: String,
    /// Último dia (inclusive). Obrigatório nas férias.
    #[serde(default)]
    pub fim: Option<String>,
    /// Falta parcial: duração, em minutos.
    #[serde(default)]
    pub minutos: Option<i64>,
    #[serde(default)]
    pub observacao: Option<String>,
    /// Só com tipo de efeito `ferias`.
    #[serde(default)]
    pub ferias: Option<DadosFerias>,
    /// Dias marcados à mão (`YYYY-MM-DD`, dentro do período): pessoa sem escala, ou escala que
    /// não reflete a realidade. Ausente = derivados da escala.
    #[serde(default)]
    pub dias: Option<Vec<String>>,
    /// Extra: a ausência que ele cobre (opcional).
    #[serde(default)]
    pub cobre_ocorrencia_id: Option<String>,
    /// Obrigatório nos tipos de efeito extra.
    #[serde(default)]
    pub extra: Option<DadosExtra>,
    /// Versão lida (obrigatória na alteração).
    #[serde(default)]
    pub versao: Option<i64>,
    /// Na alteração: os `dados` da linha como foram lidos. Com eles, versão diferente não é
    /// conflito se os campos que você mudou não foram mudados por outra pessoa (ADR 0010).
    #[serde(default)]
    #[schema(value_type = Option<Object>)]
    pub anterior: Option<Value>,
}

/// De onde veio um dia afetado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum OrigemDia {
    /// Derivado da escala.
    Escala,
    /// Marcado à mão.
    Manual,
    /// Cada dia do período (extra e feriado trabalhado).
    Periodo,
}

impl OrigemDia {
    fn como_str(self) -> &'static str {
        match self {
            OrigemDia::Escala => "escala",
            OrigemDia::Manual => "manual",
            OrigemDia::Periodo => "periodo",
        }
    }
}

/// Um dia (ou plantão) afetado, na sua competência. O plantão noturno conta no dia em que
/// começa.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DiaAfetado {
    pub data: String,
    /// `YYYY-MM`.
    pub competencia: String,
    pub origem: OrigemDia,
    pub tipo: Option<TipoDiaTrabalho>,
    pub equipe_codigo: Option<String>,
    pub hora_inicio: Option<String>,
    pub hora_fim: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ImpactoCompetencia {
    /// `YYYY-MM`.
    pub competencia: String,
    /// Dias ou plantões nesta competência.
    pub n: i64,
}

/// Quais competências a ocorrência afeta e quantos dias ou plantões. Nunca valores (F3).
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Impacto {
    pub dias: Vec<DiaAfetado>,
    pub por_competencia: Vec<ImpactoCompetencia>,
    /// "3 plantões: 12, 14, 16/11"; "nov: 1 · dez: 2"; "sem dias".
    pub resumo: String,
    /// A pessoa não tem escala no período: os dias precisam ser marcados à mão.
    pub sem_escala: bool,
}

/// Aviso que não impede a gravação.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AvisoOcorrencia {
    /// Sem escala no período: marque os dias.
    SemEscala,
    /// O extra cobre uma ausência de outra data.
    CobreOutraData,
    /// Já existe ocorrência da mesma pessoa, com o mesmo efeito, na mesma data.
    DuplicataProvavel,
    /// Período sem fim: os dias só são contados quando o fim for informado.
    PeriodoAberto,
    /// A pessoa tem escala, mas não trabalha em nenhum dia do período (folga): a ausência não
    /// tira ninguém do plantão (F2, fatia 2).
    ForaDaEscala,
}

/// Referência curta a outra ocorrência.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct RefOcorrencia {
    pub id: String,
    pub tipo_nome: String,
    pub inicio: String,
    pub fim: Option<String>,
}

/// Resultado de criar ou alterar uma ocorrência.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct OcorrenciaGravada {
    pub id: String,
    pub pessoa_id: Option<String>,
    pub versao: i64,
    pub impacto: Impacto,
    pub avisos: Vec<AvisoOcorrencia>,
    /// Ocorrências que parecem a mesma (aviso, não bloqueio).
    pub duplicatas: Vec<RefOcorrencia>,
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
    /// Perdão vigente ("perdoado · Benefícios"), D46; só na vista completa.
    pub perdao: Option<Box<Concessao>>,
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
        let efeito = efeito_bd(&r.get::<_, String>(3)?)?;
        let completa = vis.ve(classe);
        let tem_ferias: bool = r.get(13)?;
        let id: String = r.get(0)?;
        let perdao = match completa {
            true => crate::concessoes::abono_de(conn, &id)?.map(Box::new),
            false => None,
        };
        saida.push(OcorrenciaVista {
            id,
            perdao,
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

pub(crate) fn efeito_bd(s: &str) -> Result<EfeitoOcorrencia, Erro> {
    EfeitoOcorrencia::de_codigo(s).ok_or_else(|| Erro::interno(format!("efeito desconhecido no banco: {s}")))
}

#[derive(Debug, Clone)]
pub(crate) struct ExtraValido {
    pub(crate) modalidade: ModalidadeExtra,
    pub(crate) valor_centavos: Option<i64>,
    pub(crate) percentual: Option<i64>,
    parametro_id: Option<String>,
    pub(crate) padrao: Option<i64>,
    pub(crate) valor_motivo: Option<String>,
    pub(crate) pagamento: Option<SituacaoPagamento>,
    pub(crate) pago_em: Option<String>,
    turno: Option<Turno>,
}

/// Ocorrência validada (ou lida do banco).
#[derive(Debug, Clone)]
pub(crate) struct OcorrenciaValida {
    tipo: OcorrenciaTipoVista,
    vinculo_id: Option<String>,
    pessoa_id: Option<String>,
    fornecedor_id: Option<String>,
    inicio: String,
    fim: Option<String>,
    minutos: Option<i64>,
    observacao: Option<String>,
    ferias: Option<DadosFerias>,
    dias_manuais: Option<Vec<String>>,
    cobre_ocorrencia_id: Option<String>,
    extra: Option<ExtraValido>,
}

impl OcorrenciaValida {
    /// Os dados editáveis, no formato do pedido (é o que a grade devolve em `dados`).
    pub(crate) fn dados(&self) -> DadosOcorrencia {
        DadosOcorrencia {
            pessoa_id: self.pessoa_id.clone(),
            tipo_id: self.tipo.id.clone(),
            inicio: self.inicio.clone(),
            fim: self.fim.clone(),
            minutos: self.minutos,
            observacao: self.observacao.clone(),
            ferias: self.ferias.clone(),
            dias: self.dias_manuais.clone(),
            cobre_ocorrencia_id: self.cobre_ocorrencia_id.clone(),
            extra: self.extra.as_ref().map(|e| DadosExtra {
                modalidade: e.modalidade,
                valor_centavos: e.valor_centavos,
                percentual: e.percentual,
                valor_motivo: e.valor_motivo.clone(),
                fornecedor_id: self.fornecedor_id.clone(),
                pagamento: e.pagamento,
                pago_em: e.pago_em.clone(),
                turno: e.turno,
            }),
            versao: None,
            anterior: None,
        }
    }

    pub(crate) fn efeito(&self) -> EfeitoOcorrencia {
        self.tipo.efeito
    }

    /// Último dia do período: o fim; sem fim, o próprio início, salvo o afastamento sem volta
    /// (`None`: período aberto). Mesma regra de [`FIM_EFETIVO_SQL`].
    pub(crate) fn fim_efetivo(&self) -> Option<&str> {
        match self.fim.as_deref() {
            Some(f) => Some(f),
            None if self.efeito().aceita_periodo_aberto() => None,
            None => Some(&self.inicio),
        }
    }

    pub(crate) fn pessoa_id(&self) -> Option<&str> {
        self.pessoa_id.as_deref()
    }

    pub(crate) fn extra(&self) -> Option<&ExtraValido> {
        self.extra.as_ref()
    }
}

fn erro_tipo(e: Erro) -> Erro {
    match e {
        Erro::NaoEncontrado => Erro::Invalido("tipo de ocorrência inexistente".into()),
        e => e,
    }
}

/// Vínculo da pessoa na data: o ativo (com admissão), senão o externo aberto.
pub(crate) fn vinculo_da_pessoa(conn: &Connection, pessoa_id: &str, dia: Date) -> Result<String, Erro> {
    if let Some(v) = vinculo_na_data(conn, pessoa_id, &formatar_data(dia))? {
        return Ok(v);
    }
    let externo: Option<String> = conn
        .query_row(
            "SELECT id FROM vinculo WHERE pessoa_id = ?1 AND tipo = 'externo_extra' AND encerramento IS NULL
               AND encerramento_desconhecido = 0 AND (inicio IS NULL OR inicio <= ?2)
             ORDER BY criado_em DESC LIMIT 1",
            params![pessoa_id, formatar_data(dia)],
            |r| r.get(0),
        )
        .optional()?;
    externo.ok_or_else(|| {
        if documentos::existe_pessoa(conn, pessoa_id).is_err() {
            Erro::Invalido("pessoa inexistente".into())
        } else {
            sem_vinculo(conn, pessoa_id, dia)
        }
    })
}

/// O extra que vem da importação: sem valor e, quando pago, possivelmente sem o dia.
#[derive(Debug, Clone)]
pub(crate) struct ExtraImportado {
    pub modalidade: ModalidadeExtra,
    pub pago: bool,
    pub pago_em: Option<String>,
    /// Só no terceirizado.
    pub fornecedor_id: Option<String>,
}

/// Passa `d` pelas regras do lançamento, sem gravar (prévia da importação).
pub(crate) fn conferir_dados(
    conn: &Connection,
    vis: Visibilidade,
    d: &DadosOcorrencia,
    extra: Option<&ExtraImportado>,
) -> Result<(), Erro> {
    validar(conn, None, d, vis, None, extra).map(|_| ())
}

fn validar(
    conn: &Connection,
    vinculo_rota: Option<&str>,
    d: &DadosOcorrencia,
    vis: Visibilidade,
    atual: Option<&OcorrenciaValida>,
    importado: Option<&ExtraImportado>,
) -> Result<OcorrenciaValida, Erro> {
    let tipo = tipo(conn, &d.tipo_id).map_err(erro_tipo)?;
    if !vis.ve(tipo.classe_sensibilidade) {
        return Err(Erro::Proibido);
    }
    if atual.is_none_or(|a| a.tipo.id != tipo.id) && !tipo.ativo {
        return Err(Erro::Invalido(format!("o tipo \"{}\" está inativo", tipo.nome)));
    }
    let efeito = tipo.efeito;
    let inicio = data_obrigatoria(&d.inicio, "início")?;
    let fim = data_opcional(d.fim.as_deref(), "fim")?;
    if fim.is_some_and(|f| f < inicio) {
        return Err(Erro::Invalido("o fim não pode ser antes do início".into()));
    }
    let ferias = efeito == EfeitoOcorrencia::Ferias;
    if ferias && fim.is_none() {
        return Err(Erro::Invalido("informe o último dia das férias".into()));
    }
    if !ferias && d.ferias.is_some() {
        return Err(Erro::Invalido("dados de férias só em ocorrência de férias".into()));
    }
    if efeito.e_extra() && fim.is_some_and(|f| (f - inicio).whole_days() > 31) {
        return Err(Erro::Invalido("um extra cobre no máximo 31 dias; lance um por período".into()));
    }

    // Vínculo: o da rota (ficha), senão o da pessoa no início.
    let vinculo_id = match (vinculo_rota, d.pessoa_id.as_deref()) {
        (Some(v), p) => {
            let dono = pessoas::pessoa_do_vinculo(conn, v)?;
            if p.is_some_and(|p| p != dono) {
                return Err(Erro::Invalido("a pessoa não é a do vínculo".into()));
            }
            Some(v.to_string())
        }
        (None, Some(p)) => Some(vinculo_da_pessoa(conn, p, inicio)?),
        (None, None) => None,
    };
    let pessoa_id = vinculo_id.as_deref().map(|v| pessoas::pessoa_do_vinculo(conn, v)).transpose()?;
    let tipo_vinculo: Option<String> = match &vinculo_id {
        Some(v) => {
            let (v_inicio, v_fim, tipo_v): (Option<String>, Option<String>, String) = conn
                .query_row("SELECT inicio, encerramento, tipo FROM vinculo WHERE id = ?1", [v], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?))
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
            Some(tipo_v)
        }
        None => None,
    };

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

    // Falta parcial: minutos.
    let minutos = match d.minutos {
        Some(_) if efeito != EfeitoOcorrencia::FaltaParcial => {
            return Err(Erro::Invalido("minutos só na falta parcial".into()));
        }
        Some(m) if !(1..=1440).contains(&m) => {
            return Err(Erro::Invalido("a falta parcial vai de 1 minuto a 24 horas".into()));
        }
        m => m,
    };

    // Extra (D31).
    let (extra, fornecedor_id) = match (&d.extra, efeito.e_extra()) {
        (None, true) if importado.is_some() => {
            let i = importado.ok_or_else(|| Erro::interno("extra importado"))?;
            conferir_modalidade(i.modalidade, efeito, tipo_vinculo.as_deref())?;
            let fornecedor_id = conferir_fornecedor(conn, i.modalidade, i.fornecedor_id.as_deref(), atual)?;
            let holerite = i.modalidade == ModalidadeExtra::InternoHolerite;
            let pagamento = match (i.pago, holerite) {
                (true, _) => Some(SituacaoPagamento::Pago),
                (false, false) => Some(SituacaoPagamento::APagar),
                (false, true) => None,
            };
            let e = ExtraValido {
                modalidade: i.modalidade,
                valor_centavos: None,
                percentual: None,
                parametro_id: None,
                padrao: None,
                valor_motivo: None,
                pagamento,
                pago_em: i.pago_em.clone().filter(|_| i.pago),
                turno: None,
            };
            (Some(e), fornecedor_id)
        }
        (None, true) => return Err(Erro::Invalido("informe o tipo de extra (modalidade)".into())),
        (Some(_), false) => return Err(Erro::Invalido("dados de extra só em ocorrência de extra".into())),
        (None, false) => (None, None),
        (Some(x), true) => {
            let (e, f) = validar_extra(conn, x, efeito, inicio, tipo_vinculo.as_deref(), vis, atual)?;
            (Some(e), f)
        }
    };
    if vinculo_id.is_none() && fornecedor_id.is_none() {
        return Err(Erro::Invalido("informe a pessoa".into()));
    }
    // Marcar como pago agora exige o contato do externo (D52). O importado é histórico.
    let paga_agora = importado.is_none()
        && extra.as_ref().is_some_and(|e| {
            e.pagamento == Some(SituacaoPagamento::Pago)
                && e.modalidade != ModalidadeExtra::Terceirizado
                && atual.and_then(|a| a.extra.as_ref()).and_then(|a| a.pagamento) != e.pagamento
        });
    if paga_agora
        && let Some(v) = &vinculo_id
        && let Some(falta) = pessoas::contato_faltando(conn, v)?
    {
        return Err(erro_contato(falta));
    }

    // Cobre: só no extra; a ausência coberta precisa existir.
    let cobre = match d.cobre_ocorrencia_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        None => None,
        Some(_) if !efeito.e_extra() => {
            return Err(Erro::Invalido("só o extra cobre outra ocorrência".into()));
        }
        Some(c) => {
            let ef: Option<String> = conn
                .query_row(
                    "SELECT t.efeito FROM ocorrencia o JOIN ocorrencia_tipo t ON t.id = o.tipo_id
                     WHERE o.id = ?1 AND o.excluida_em IS NULL",
                    [c],
                    |r| r.get(0),
                )
                .optional()?;
            match ef.as_deref().and_then(EfeitoOcorrencia::de_codigo) {
                Some(e) if e.e_ausencia() => Some(c.to_string()),
                Some(_) => {
                    return Err(Erro::Invalido("o extra só cobre falta, atestado ou afastamento".into()));
                }
                None => return Err(Erro::Invalido("a ocorrência coberta não existe".into())),
            }
        }
    };

    // Dias marcados à mão.
    let dias_manuais = match &d.dias {
        None => None,
        Some(_) if efeito.dias_afetados() == DiasAfetados::Nenhum => {
            return Err(Erro::Invalido(format!("\"{}\" não tem dias afetados", tipo.nome)));
        }
        Some(lista) => {
            if lista.len() > MAX_DIAS_MANUAIS {
                return Err(Erro::Invalido(format!("no máximo {MAX_DIAS_MANUAIS} dias")));
            }
            let ultimo = fim.unwrap_or(inicio);
            let mut dias = Vec::with_capacity(lista.len());
            for s in lista {
                let dia = data_obrigatoria(s, "dia marcado")?;
                if dia < inicio || dia > ultimo {
                    return Err(Erro::Invalido(format!("o dia {} está fora do período", data_br(s))));
                }
                dias.push(formatar_data(dia));
            }
            dias.sort();
            dias.dedup();
            Some(dias)
        }
    };

    Ok(OcorrenciaValida {
        tipo,
        vinculo_id,
        pessoa_id,
        fornecedor_id,
        inicio: formatar_data(inicio),
        fim: fim.map(formatar_data),
        minutos,
        observacao: opcional(d.observacao.as_deref(), 500, "observação")?,
        ferias: ferias_dados,
        dias_manuais,
        cobre_ocorrencia_id: cobre,
        extra,
    })
}

pub(crate) fn erro_contato(falta: &str) -> Erro {
    Erro::InvalidoCodigo {
        codigo: "contato_incompleto",
        mensagem: format!("pessoa externa {falta}: complete o cadastro antes de pagar"),
    }
}

/// A modalidade combina com o tipo e com o vínculo de quem fez?
pub(crate) fn conferir_modalidade(
    m: ModalidadeExtra,
    efeito: EfeitoOcorrencia,
    tipo_vinculo: Option<&str>,
) -> Result<(), Erro> {
    use ModalidadeExtra as M;
    if efeito == EfeitoOcorrencia::ExtraExterno && m.interno() {
        return Err(Erro::Invalido("este tipo é de extra externo".into()));
    }
    let externo = tipo_vinculo == Some("externo_extra");
    match (m, tipo_vinculo) {
        (M::Terceirizado, _) => {}
        (_, None) => return Err(Erro::Invalido("informe a pessoa que fez o extra".into())),
        (M::InternoHolerite | M::InternoPorFora, Some(_)) if externo => {
            return Err(Erro::Invalido(
                "extra interno é de funcionário da casa; esta pessoa é externa".into(),
            ));
        }
        (M::ExternoConhecido | M::ExternoEmergencia, Some(_)) if !externo => {
            return Err(Erro::Invalido("extra externo é de pessoa de fora (cadastro de externo)".into()));
        }
        _ => {}
    }
    Ok(())
}

/// Terceirizado pede a empresa (ativa, salvo a que já estava); os outros não a têm.
fn conferir_fornecedor(
    conn: &Connection,
    m: ModalidadeExtra,
    fornecedor_id: Option<&str>,
    atual: Option<&OcorrenciaValida>,
) -> Result<Option<String>, Erro> {
    use ModalidadeExtra as M;
    let id = match (m, fornecedor_id.map(str::trim).filter(|s| !s.is_empty())) {
        (M::Terceirizado, None) => return Err(Erro::Invalido("informe a empresa do terceirizado".into())),
        (M::Terceirizado, Some(f)) => {
            let ativo: Option<bool> =
                conn.query_row("SELECT ativo FROM fornecedor WHERE id = ?1", [f], |r| r.get(0)).optional()?;
            match ativo {
                None => return Err(Erro::Invalido("fornecedor inexistente".into())),
                Some(false) if atual.and_then(|a| a.fornecedor_id.as_deref()) != Some(f) => {
                    return Err(Erro::Invalido("este fornecedor está inativo".into()));
                }
                _ => Some(f.to_string()),
            }
        }
        (_, Some(_)) => return Err(Erro::Invalido("fornecedor só no extra terceirizado".into())),
        (_, None) => None,
    };
    Ok(id)
}

fn validar_extra(
    conn: &Connection,
    x: &DadosExtra,
    efeito: EfeitoOcorrencia,
    inicio: Date,
    tipo_vinculo: Option<&str>,
    vis: Visibilidade,
    atual: Option<&OcorrenciaValida>,
) -> Result<(ExtraValido, Option<String>), Erro> {
    use ModalidadeExtra as M;
    let m = x.modalidade;
    conferir_modalidade(m, efeito, tipo_vinculo)?;
    let fornecedor_id = conferir_fornecedor(conn, m, x.fornecedor_id.as_deref(), atual)?;
    let holerite = m == M::InternoHolerite;
    // Extra importado, editado sem mexer no dinheiro: continua sem valor (e sem o dia, se pago).
    if let Some(e) = atual.and_then(|a| a.extra.as_ref())
        && e.modalidade == m
        && e.valor_centavos.is_none()
        && e.percentual.is_none()
        && x.valor_centavos.is_none()
        && x.percentual.is_none()
        && (x.pagamento.is_none() || x.pagamento == e.pagamento)
        && x.pago_em.is_none()
        && (e.pago_em.is_none() && (e.pagamento == Some(SituacaoPagamento::Pago) || !holerite))
    {
        return Ok((ExtraValido { turno: x.turno, ..e.clone() }, fornecedor_id));
    }
    if holerite && x.valor_centavos.is_some() {
        return Err(Erro::Invalido(
            "o interno no contracheque guarda só o percentual; o valor depende da base do dia comum (pendente)".into(),
        ));
    }
    if !holerite && x.percentual.is_some() {
        return Err(Erro::Invalido("percentual só no interno no contracheque".into()));
    }
    let informado = if holerite { x.percentual } else { x.valor_centavos };
    if informado.is_some_and(|v| v < 0) {
        return Err(Erro::Invalido("valor negativo".into()));
    }
    let chave = parametros::Chave::da_modalidade(m);
    let padrao = parametros::vigente(conn, chave, inicio)?;
    let valor = match (informado, &padrao) {
        (Some(v), _) => v,
        (None, Some((_, p))) => *p,
        (None, None) => {
            return Err(Erro::Invalido(format!(
                "não há {} vigente em {}: informe o valor",
                chave.rotulo(),
                data_br(&formatar_data(inicio))
            )));
        }
    };
    // O valor que já estava gravado não pede motivo (nem permissão) de novo.
    let ja_gravado = atual.and_then(|a| a.extra.as_ref()).is_some_and(|e| {
        e.modalidade == m && (if holerite { e.percentual } else { e.valor_centavos }) == Some(valor)
    });
    // Valor diferente do padrão só para quem vê remuneração.
    if padrao.as_ref().is_none_or(|(_, p)| *p != valor) && !ja_gravado && !vis.remuneracao {
        return Err(Erro::Proibido);
    }
    let valor_motivo = opcional(x.valor_motivo.as_deref(), 300, "motivo do valor")?;
    if let Some((_, p)) = &padrao
        && *p != valor
        && valor_motivo.is_none()
        && !ja_gravado
    {
        return Err(Erro::InvalidoCodigo {
            codigo: "motivo_obrigatorio",
            mensagem: "o valor difere do padrão: informe o motivo".into(),
        });
    }
    let (pagamento, pago_em) = if holerite {
        if x.pagamento.is_some() || x.pago_em.is_some() {
            return Err(Erro::Invalido("o interno no contracheque é pago no holerite".into()));
        }
        (None, None)
    } else {
        let p = x.pagamento.unwrap_or(SituacaoPagamento::APagar);
        let em = data_opcional(x.pago_em.as_deref(), "dia do pagamento")?;
        match (p, em) {
            (SituacaoPagamento::Pago, None) => {
                return Err(Erro::Invalido("informe o dia do pagamento".into()));
            }
            (SituacaoPagamento::APagar, Some(_)) => {
                return Err(Erro::Invalido("dia do pagamento só quando pago".into()));
            }
            (p, em) => (Some(p), em.map(formatar_data)),
        }
    };
    Ok((
        ExtraValido {
            modalidade: m,
            valor_centavos: (!holerite).then_some(valor),
            percentual: holerite.then_some(valor),
            parametro_id: padrao.as_ref().map(|(id, _)| id.clone()),
            padrao: padrao.map(|(_, p)| p),
            valor_motivo,
            pagamento,
            pago_em,
            turno: x.turno,
        },
        fornecedor_id,
    ))
}

// ---------- dias afetados ----------

fn competencia_de(data: &str) -> String {
    data.get(..7).unwrap_or(data).to_string()
}

/// Dias afetados e se falta escala.
pub(crate) fn calcular_dias(
    conn: &Connection,
    o: &OcorrenciaValida,
) -> Result<(Vec<DiaAfetado>, bool), Erro> {
    let vazio = |data: String, origem| DiaAfetado {
        competencia: competencia_de(&data),
        data,
        origem,
        tipo: None,
        equipe_codigo: None,
        hora_inicio: None,
        hora_fim: None,
    };
    if let Some(m) = &o.dias_manuais {
        return Ok((m.iter().map(|d| vazio(d.clone(), OrigemDia::Manual)).collect(), false));
    }
    let inicio = ler_data(&o.inicio).map_err(|e| Erro::interno(e.to_string()))?;
    match o.efeito().dias_afetados() {
        DiasAfetados::Nenhum => Ok((Vec::new(), false)),
        DiasAfetados::CadaDia => {
            let fim = o.fim.as_deref().map(ler_data).transpose().map_err(|e| Erro::interno(e.to_string()))?;
            let mut dias = Vec::new();
            let mut d = inicio;
            while d <= fim.unwrap_or(inicio) {
                dias.push(vazio(formatar_data(d), OrigemDia::Periodo));
                d = d.next_day().ok_or_else(|| Erro::interno("data fora do calendário"))?;
            }
            Ok((dias, false))
        }
        DiasAfetados::PelaEscala => {
            let (Some(v), Some(fim)) = (o.vinculo_id.as_deref(), o.fim_efetivo()) else {
                return Ok((Vec::new(), o.vinculo_id.is_none()));
            };
            let fim = ler_data(fim).map_err(|e| Erro::interno(e.to_string()))?;
            let mut dias: Vec<DiaAfetado> = Vec::new();
            let mut ini = inicio;
            while ini <= fim {
                let ate = (ini + time::Duration::days(escala::MAX_DIAS_CONSULTA - 1)).min(fim);
                for d in escala::dias_do_vinculo(conn, v, ini, ate)? {
                    if dias.last().is_some_and(|u| u.data == d.data) {
                        continue;
                    }
                    dias.push(DiaAfetado {
                        competencia: competencia_de(&d.data),
                        data: d.data,
                        origem: OrigemDia::Escala,
                        tipo: Some(d.tipo),
                        equipe_codigo: d.equipe_codigo,
                        hora_inicio: d.hora_inicio,
                        hora_fim: d.hora_fim,
                    });
                }
                ini = ate.next_day().ok_or_else(|| Erro::interno("data fora do calendário"))?;
            }
            let com_escala: bool = conn.query_row(
                "SELECT EXISTS (SELECT 1 FROM vinculo_escala WHERE vinculo_id = ?1
                   AND tipo_escala IN ('expediente_5x2', 'plantao_12x36')
                   AND inicio <= ?3 AND (fim IS NULL OR fim > ?2))",
                params![v, o.inicio, formatar_data(fim)],
                |r| r.get(0),
            )?;
            Ok((dias, !com_escala))
        }
    }
}

const MESES: [&str; 12] =
    ["jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez"];

pub(crate) fn impacto(dias: Vec<DiaAfetado>, sem_escala: bool) -> Impacto {
    let mut por: Vec<ImpactoCompetencia> = Vec::new();
    for d in &dias {
        match por.last_mut() {
            Some(c) if c.competencia == d.competencia => c.n += 1,
            _ => por.push(ImpactoCompetencia { competencia: d.competencia.clone(), n: 1 }),
        }
    }
    let resumo = match por.as_slice() {
        [] if sem_escala => "sem escala: marque os dias".to_string(),
        [] => "sem dias".to_string(),
        [c] => {
            let plantoes = dias.iter().all(|d| d.tipo == Some(TipoDiaTrabalho::Plantao));
            let unidade = match (plantoes, c.n) {
                (true, 1) => "plantão",
                (true, _) => "plantões",
                (false, 1) => "dia",
                (false, _) => "dias",
            };
            let numeros: Vec<&str> = dias.iter().map(|d| d.data.get(8..10).unwrap_or("")).collect();
            let mes = c.competencia.get(5..7).unwrap_or("");
            format!("{} {unidade}: {}/{mes}", c.n, numeros.join(", "))
        }
        varias => varias
            .iter()
            .map(|c| {
                let m = c.competencia.get(5..7).and_then(|m| m.parse::<usize>().ok()).unwrap_or(1);
                format!("{}: {}", MESES[m.clamp(1, 12) - 1], c.n)
            })
            .collect::<Vec<_>>()
            .join(" · "),
    };
    Impacto { dias, por_competencia: por, resumo, sem_escala }
}

fn gravar_dias(tx: &Transaction<'_>, id: &str, o: &OcorrenciaValida) -> Result<Impacto, Erro> {
    let (dias, sem_escala) = calcular_dias(tx, o)?;
    tx.execute("DELETE FROM ocorrencia_dia WHERE ocorrencia_id = ?1", [id])?;
    let mut stmt = tx.prepare_cached(
        "INSERT INTO ocorrencia_dia (ocorrencia_id, data, competencia, origem, tipo, equipe_codigo, hora_inicio, hora_fim)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    )?;
    for d in &dias {
        let tipo = d.tipo.map(|t| match t {
            TipoDiaTrabalho::Plantao => "plantao",
            TipoDiaTrabalho::Expediente => "expediente",
        });
        stmt.execute(params![
            id,
            d.data,
            d.competencia,
            d.origem.como_str(),
            tipo,
            d.equipe_codigo,
            d.hora_inicio,
            d.hora_fim
        ])?;
    }
    tx.execute(
        "UPDATE ocorrencia SET dias_manuais = ?2, dias_derivados_em = ?3 WHERE id = ?1",
        params![id, o.dias_manuais.is_some(), relogio::agora()],
    )?;
    Ok(impacto(dias, sem_escala))
}

/// Dias gravados de uma ocorrência.
pub(crate) fn dias_gravados(conn: &Connection, id: &str) -> Result<Vec<DiaAfetado>, Erro> {
    let mut stmt = conn.prepare_cached(
        "SELECT data, competencia, origem, tipo, equipe_codigo, hora_inicio, hora_fim
         FROM ocorrencia_dia WHERE ocorrencia_id = ?1 ORDER BY data",
    )?;
    let linhas = stmt.query_map([id], |r| {
        let origem: String = r.get(2)?;
        let tipo: Option<String> = r.get(3)?;
        Ok(DiaAfetado {
            data: r.get(0)?,
            competencia: r.get(1)?,
            origem: match origem.as_str() {
                "manual" => OrigemDia::Manual,
                "periodo" => OrigemDia::Periodo,
                _ => OrigemDia::Escala,
            },
            tipo: tipo
                .map(|t| if t == "plantao" { TipoDiaTrabalho::Plantao } else { TipoDiaTrabalho::Expediente }),
            equipe_codigo: r.get(4)?,
            hora_inicio: r.get(5)?,
            hora_fim: r.get(6)?,
        })
    })?;
    Ok(linhas.collect::<Result<_, _>>()?)
}

/// Deriva os dias das ocorrências anteriores à migração 0011 (chamado na partida).
pub fn derivar_faltantes(tx: &Transaction<'_>) -> Result<usize, Erro> {
    let ids: Vec<String> = tx
        .prepare("SELECT id FROM ocorrencia WHERE dias_derivados_em IS NULL AND excluida_em IS NULL")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    for id in &ids {
        let (_, o) = atual(tx, id)?;
        gravar_dias(tx, id, &o)?;
    }
    Ok(ids.len())
}

// ---------- avisos ----------

/// Mesma pessoa (ou mesmo fornecedor), mesmo efeito e alguma data em comum.
pub(crate) fn duplicatas(
    conn: &Connection,
    o: &OcorrenciaValida,
    exceto: Option<&str>,
) -> Result<Vec<RefOcorrencia>, Erro> {
    let fim = o.fim_efetivo().unwrap_or("9999-12-31");
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT o.id, t.nome, o.inicio, o.fim FROM ocorrencia o
         JOIN ocorrencia_tipo t ON t.id = o.tipo_id
         LEFT JOIN vinculo v ON v.id = o.vinculo_id
         WHERE o.excluida_em IS NULL AND t.efeito = ?1 AND o.id <> ?2
           AND ((?3 IS NOT NULL AND v.pessoa_id = ?3) OR (?3 IS NULL AND o.vinculo_id IS NULL AND o.fornecedor_id = ?4))
           AND o.inicio <= ?6 AND {FIM_EFETIVO_SQL} >= ?5
         ORDER BY o.inicio LIMIT 5"
    ))?;
    let linhas = stmt.query_map(
        params![o.efeito().codigo(), exceto.unwrap_or(""), o.pessoa_id, o.fornecedor_id, o.inicio, fim],
        |r| Ok(RefOcorrencia { id: r.get(0)?, tipo_nome: r.get(1)?, inicio: r.get(2)?, fim: r.get(3)? }),
    )?;
    Ok(linhas.collect::<Result<_, _>>()?)
}

pub(crate) fn avisos(
    conn: &Connection,
    o: &OcorrenciaValida,
    impacto: &Impacto,
    duplicatas: &[RefOcorrencia],
) -> Result<Vec<AvisoOcorrencia>, Erro> {
    let mut a = Vec::new();
    if impacto.sem_escala && o.dias_manuais.is_none() {
        a.push(AvisoOcorrencia::SemEscala);
    }
    if o.fim_efetivo().is_none() && o.efeito().dias_afetados() == DiasAfetados::PelaEscala {
        a.push(AvisoOcorrencia::PeriodoAberto);
    }
    if o.efeito().dias_afetados() == DiasAfetados::PelaEscala
        && !impacto.sem_escala
        && o.dias_manuais.is_none()
        && o.fim_efetivo().is_some()
        && impacto.dias.is_empty()
    {
        a.push(AvisoOcorrencia::ForaDaEscala);
    }
    if !duplicatas.is_empty() {
        a.push(AvisoOcorrencia::DuplicataProvavel);
    }
    if let Some(c) = &o.cobre_ocorrencia_id {
        let (ci, cf): (String, String) = conn.query_row(
            &format!(
                "SELECT o.inicio, {FIM_EFETIVO_SQL} FROM ocorrencia o JOIN ocorrencia_tipo t ON t.id = o.tipo_id
                 WHERE o.id = ?1"
            ),
            [c],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if o.inicio < ci || o.inicio > cf {
            a.push(AvisoOcorrencia::CobreOutraData);
        }
    }
    Ok(a)
}

/// Prévia: valida e calcula os dias, sem gravar. `exceto`: a própria ocorrência, na edição.
pub fn previa(
    conn: &Connection,
    vis: Visibilidade,
    d: &DadosOcorrencia,
    exceto: Option<&str>,
) -> Result<(Impacto, Vec<AvisoOcorrencia>, Vec<RefOcorrencia>), Erro> {
    let atual_o = exceto.map(|id| atual(conn, id)).transpose()?.map(|(_, o)| o);
    let vinculo_rota = match (&atual_o, &d.pessoa_id) {
        (Some(a), None) => a.vinculo_id.clone(),
        _ => None,
    };
    let o = validar(conn, vinculo_rota.as_deref(), d, vis, atual_o.as_ref(), None)?;
    let (dias, sem_escala) = calcular_dias(conn, &o)?;
    let imp = impacto(dias, sem_escala);
    let dup = duplicatas(conn, &o, exceto)?;
    let av = avisos(conn, &o, &imp, &dup)?;
    Ok((imp, av, dup))
}

// ---------- gravação ----------

/// Último dia da ocorrência `o` (com `t` = o tipo) em SQL: sem fim, o próprio início, salvo o
/// afastamento sem volta, que fica aberto. Mesma regra de `OcorrenciaValida::fim_efetivo`.
pub(crate) const FIM_EFETIVO_SQL: &str =
    "coalesce(o.fim, CASE WHEN t.efeito = 'afastamento' THEN '9999-12-31' ELSE o.inicio END)";

/// Condição SQL: o vínculo `v` **não** está afastado em todo o período `[?inicio, ?fim]` (datas
/// `AAAA-MM-DD`). Afastado é tratado como desligado enquanto durar (D49).
pub(crate) fn nao_afastado_o_periodo(inicio: &str, fim: &str) -> String {
    format!(
        "NOT EXISTS (SELECT 1 FROM ocorrencia ao JOIN ocorrencia_tipo ta ON ta.id = ao.tipo_id
           WHERE ao.vinculo_id = v.id AND ao.excluida_em IS NULL AND ta.efeito = 'afastamento'
             AND ao.inicio <= {inicio} AND (ao.fim IS NULL OR ao.fim >= {fim}))"
    )
}

fn resumo(o: &OcorrenciaValida, impacto: &Impacto, versao: i64, operacao: Option<&str>) -> Value {
    let periodo = match o.fim_efetivo() {
        Some(f) if f == o.inicio => format!("em {}", data_br(&o.inicio)),
        Some(f) => format!("de {} a {}", data_br(&o.inicio), data_br(f)),
        None => format!("desde {}", data_br(&o.inicio)),
    };
    let mut v = json!({
        "pessoa_id": o.pessoa_id,
        "vinculo_id": o.vinculo_id,
        "fornecedor_id": o.fornecedor_id,
        "classe": o.tipo.classe_sensibilidade.como_str(),
        "resumo": format!("{} {periodo}", o.tipo.nome),
        "tipo_id": o.tipo.id, "inicio": o.inicio, "fim": o.fim, "observacao": o.observacao, "ferias": o.ferias,
        "minutos": o.minutos,
        "cobre_ocorrencia_id": o.cobre_ocorrencia_id,
        "extra": o.extra.as_ref().map(|e| json!({
            "modalidade": e.modalidade.codigo(), "valor_centavos": e.valor_centavos, "percentual": e.percentual,
            "padrao": e.padrao, "parametro_id": e.parametro_id, "valor_motivo": e.valor_motivo,
            "pagamento": e.pagamento.map(SituacaoPagamento::como_str), "pago_em": e.pago_em,
        })),
        "impacto": impacto.por_competencia,
        "dados": o.dados(),
        "versao": versao,
    });
    if let Some(op) = operacao {
        v["operacao"] = json!(op);
    }
    v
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

fn gravar_extra(tx: &Transaction<'_>, id: &str, e: Option<&ExtraValido>) -> Result<(), Erro> {
    tx.execute("DELETE FROM ocorrencia_extra WHERE ocorrencia_id = ?1", [id])?;
    if let Some(e) = e {
        tx.execute(
            "INSERT INTO ocorrencia_extra (ocorrencia_id, modalidade, valor_centavos, percentual, parametro_id, padrao,
                                           valor_motivo, pagamento, pago_em, turno)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                id,
                e.modalidade.codigo(),
                e.valor_centavos,
                e.percentual,
                e.parametro_id,
                e.padrao,
                e.valor_motivo,
                e.pagamento.map(SituacaoPagamento::como_str),
                e.pago_em,
                e.turno.map(Turno::como_str)
            ],
        )?;
    }
    Ok(())
}

/// Cria a ocorrência. `vinculo_rota`: o vínculo da ficha; na grade, ausente (vem da pessoa).
pub fn criar_ocorrencia(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vis: Visibilidade,
    vinculo_rota: Option<&str>,
    d: &DadosOcorrencia,
) -> Result<OcorrenciaGravada, Erro> {
    let o = validar(tx, vinculo_rota, d, vis, None, None)?;
    inserir(tx, usuario_id, o)
}

/// Como `criar_ocorrencia`, para uma linha importada (ver [`ExtraImportado`]).
pub(crate) fn criar_importada(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vis: Visibilidade,
    d: &DadosOcorrencia,
    extra: Option<&ExtraImportado>,
) -> Result<OcorrenciaGravada, Erro> {
    let o = validar(tx, None, d, vis, None, extra)?;
    inserir(tx, usuario_id, o)
}

fn inserir(tx: &Transaction<'_>, usuario_id: &str, o: OcorrenciaValida) -> Result<OcorrenciaGravada, Erro> {
    let id = relogio::novo_id();
    tx.execute(
        "INSERT INTO ocorrencia (id, vinculo_id, fornecedor_id, tipo_id, inicio, fim, minutos, cobre_ocorrencia_id,
                                 observacao, registrado_em, registrado_por)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            id,
            o.vinculo_id,
            o.fornecedor_id,
            o.tipo.id,
            o.inicio,
            o.fim,
            o.minutos,
            o.cobre_ocorrencia_id,
            o.observacao,
            relogio::agora(),
            usuario_id
        ],
    )?;
    gravar_ferias(tx, &id, o.ferias.as_ref())?;
    gravar_extra(tx, &id, o.extra.as_ref())?;
    let imp = gravar_dias(tx, &id, &o)?;
    auditar(tx, "criacao", "ocorrencia", &id, usuario_id, None, Some(resumo(&o, &imp, 1, None)))?;
    let dup = duplicatas(tx, &o, Some(&id))?;
    let av = avisos(tx, &o, &imp, &dup)?;
    Ok(OcorrenciaGravada { id, pessoa_id: o.pessoa_id, versao: 1, impacto: imp, avisos: av, duplicatas: dup })
}

/// Ficha: cria no vínculo da rota.
pub fn criar(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vis: Visibilidade,
    vinculo_id: &str,
    d: &DadosOcorrencia,
) -> Result<IdCriado, Erro> {
    Ok(IdCriado { id: criar_ocorrencia(tx, usuario_id, vis, Some(vinculo_id), d)?.id })
}

/// Versão e o registro atual (para a auditoria, a permissão e o conflito por campo).
pub(crate) fn atual(conn: &Connection, id: &str) -> Result<(i64, OcorrenciaValida), Erro> {
    type Bruto = (
        Option<String>,
        Option<String>,
        i64,
        String,
        String,
        Option<String>,
        Option<String>,
        Option<i64>,
        Option<String>,
        bool,
    );
    let b: Bruto = conn
        .query_row(
            "SELECT vinculo_id, fornecedor_id, versao, tipo_id, inicio, fim, observacao, minutos, cobre_ocorrencia_id,
                    dias_manuais
             FROM ocorrencia WHERE id = ?1 AND excluida_em IS NULL",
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
                ))
            },
        )
        .optional()?
        .ok_or(Erro::NaoEncontrado)?;
    let (vinculo_id, fornecedor_id, versao, tipo_id, inicio, fim, observacao, minutos, cobre, manuais) = b;
    let ferias = conn
        .query_row(
            "SELECT aquisitivo_inicio, aquisitivo_fim, dias, abono_pecuniario FROM ocorrencia_ferias WHERE ocorrencia_id = ?1",
            [id],
            |r| Ok(DadosFerias { aquisitivo_inicio: r.get(0)?, aquisitivo_fim: r.get(1)?, dias: r.get(2)?, abono_pecuniario: r.get(3)? }),
        )
        .optional()?;
    type BrutoExtra = (
        String,
        Option<i64>,
        Option<i64>,
        Option<String>,
        Option<i64>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    );
    let extra: Option<BrutoExtra> = conn
        .query_row(
            "SELECT modalidade, valor_centavos, percentual, parametro_id, padrao, valor_motivo, pagamento, pago_em, turno
             FROM ocorrencia_extra WHERE ocorrencia_id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?)),
        )
        .optional()?;
    let extra = extra
        .map(
            |(
                m,
                valor_centavos,
                percentual,
                parametro_id,
                padrao,
                valor_motivo,
                pagamento,
                pago_em,
                turno,
            )| {
                Ok::<_, Erro>(ExtraValido {
                    modalidade: ModalidadeExtra::de_codigo(&m)
                        .ok_or_else(|| Erro::interno(format!("modalidade desconhecida: {m}")))?,
                    valor_centavos,
                    percentual,
                    parametro_id,
                    padrao,
                    valor_motivo,
                    pagamento: pagamento.map(|p| {
                        if p == "pago" { SituacaoPagamento::Pago } else { SituacaoPagamento::APagar }
                    }),
                    pago_em,
                    turno: turno.map(|t| if t == "N" { Turno::N } else { Turno::D }),
                })
            },
        )
        .transpose()?;
    let dias_manuais =
        if manuais { Some(dias_gravados(conn, id)?.into_iter().map(|d| d.data).collect()) } else { None };
    let pessoa_id = vinculo_id.as_deref().map(|v| pessoas::pessoa_do_vinculo(conn, v)).transpose()?;
    Ok((
        versao,
        OcorrenciaValida {
            tipo: tipo(conn, &tipo_id)?,
            vinculo_id,
            pessoa_id,
            fornecedor_id,
            inicio,
            fim,
            minutos,
            observacao,
            ferias,
            dias_manuais,
            cobre_ocorrencia_id: cobre,
            extra,
        },
    ))
}

/// Conflito por campo (ADR 0010): com a versão diferente, aceita se os campos que o pedido muda
/// (em relação ao `anterior`) não foram mudados por outra pessoa; os demais ficam como estão.
fn resolver_conflito(
    atual: &DadosOcorrencia,
    versao: i64,
    d: &DadosOcorrencia,
) -> Result<DadosOcorrencia, Erro> {
    if d.versao == Some(versao) {
        return Ok(d.clone());
    }
    let Some(anterior) = &d.anterior else {
        conferir_versao(d.versao, versao)?;
        return Ok(d.clone());
    };
    let limpo = |x: &DadosOcorrencia| -> Result<serde_json::Map<String, Value>, Erro> {
        let mut x = x.clone();
        x.versao = None;
        x.anterior = None;
        match serde_json::to_value(x).map_err(|e| Erro::interno(e.to_string()))? {
            Value::Object(m) => Ok(m),
            _ => Err(Erro::interno("dados da ocorrência")),
        }
    };
    let ant: DadosOcorrencia = serde_json::from_value(anterior.clone())
        .map_err(|e| Erro::Invalido(format!("`anterior` inválido: {e}")))?;
    let (a, n, c) = (limpo(&ant)?, limpo(d)?, limpo(atual)?);
    let mut final_ = c.clone();
    let mut conflitos = Vec::new();
    for (k, novo) in &n {
        let antes = a.get(k).unwrap_or(&Value::Null);
        if novo != antes {
            if c.get(k).unwrap_or(&Value::Null) != antes {
                conflitos.push(k.clone());
            } else {
                final_.insert(k.clone(), novo.clone());
            }
        }
    }
    if !conflitos.is_empty() {
        return Err(Erro::ConflitoCodigo {
            codigo: "conflito_campo",
            mensagem: format!(
                "outra pessoa alterou {} desta linha depois da sua leitura; recarregue",
                conflitos.join(", ")
            ),
        });
    }
    let mut r: DadosOcorrencia =
        serde_json::from_value(Value::Object(final_)).map_err(|e| Erro::interno(e.to_string()))?;
    r.versao = Some(versao);
    Ok(r)
}

/// Altera a ocorrência. `operacao` marca a auditoria (ex.: `desfazer`).
pub(crate) fn alterar_em(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vis: Visibilidade,
    id: &str,
    d: &DadosOcorrencia,
    operacao: Option<&str>,
) -> Result<OcorrenciaGravada, Erro> {
    let (versao, antes) = atual(tx, id)?;
    if !vis.ve(antes.tipo.classe_sensibilidade) {
        return Err(Erro::Proibido);
    }
    let d = resolver_conflito(&antes.dados(), versao, d)?;
    // Sem pessoa no pedido (ficha), o vínculo fica o mesmo.
    let vinculo_rota = if d.pessoa_id.is_none() { antes.vinculo_id.clone() } else { None };
    let o = validar(tx, vinculo_rota.as_deref(), &d, vis, Some(&antes), None)?;
    tx.execute(
        "UPDATE ocorrencia SET vinculo_id = ?2, fornecedor_id = ?3, tipo_id = ?4, inicio = ?5, fim = ?6, minutos = ?7,
                cobre_ocorrencia_id = ?8, observacao = ?9, versao = versao + 1
         WHERE id = ?1",
        params![
            id,
            o.vinculo_id,
            o.fornecedor_id,
            o.tipo.id,
            o.inicio,
            o.fim,
            o.minutos,
            o.cobre_ocorrencia_id,
            o.observacao
        ],
    )?;
    gravar_ferias(tx, id, o.ferias.as_ref())?;
    gravar_extra(tx, id, o.extra.as_ref())?;
    let imp_antes = impacto(dias_gravados(tx, id)?, false);
    let imp = gravar_dias(tx, id, &o)?;
    auditar(
        tx,
        "correcao",
        "ocorrencia",
        id,
        usuario_id,
        Some(resumo(&antes, &imp_antes, versao, None)),
        Some(resumo(&o, &imp, versao + 1, operacao)),
    )?;
    let dup = duplicatas(tx, &o, Some(id))?;
    let av = avisos(tx, &o, &imp, &dup)?;
    Ok(OcorrenciaGravada {
        id: id.to_string(),
        pessoa_id: o.pessoa_id,
        versao: versao + 1,
        impacto: imp,
        avisos: av,
        duplicatas: dup,
    })
}

/// Ficha: corrige e devolve a pessoa.
pub fn alterar(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vis: Visibilidade,
    id: &str,
    d: &DadosOcorrencia,
) -> Result<String, Erro> {
    alterar_em(tx, usuario_id, vis, id, d, None)?
        .pessoa_id
        .ok_or_else(|| Erro::Invalido("ocorrência sem pessoa: edite pela grade".into()))
}

/// Exclusão lógica: a linha fica (com `excluida_em`) para a auditoria.
pub(crate) fn excluir_em(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vis: Visibilidade,
    id: &str,
    operacao: Option<&str>,
) -> Result<Option<String>, Erro> {
    let (versao, antes) = atual(tx, id)?;
    if !vis.ve(antes.tipo.classe_sensibilidade) {
        return Err(Erro::Proibido);
    }
    let cobrem: i64 = tx.query_row(
        "SELECT count(*) FROM ocorrencia WHERE cobre_ocorrencia_id = ?1 AND excluida_em IS NULL",
        [id],
        |r| r.get(0),
    )?;
    if cobrem > 0 {
        return Err(Erro::ConflitoCodigo {
            codigo: "ocorrencia_coberta",
            mensagem: "há extra que cobre esta ocorrência; tire a ligação no extra antes".into(),
        });
    }
    tx.execute(
        "UPDATE ocorrencia SET excluida_em = ?2, versao = versao + 1 WHERE id = ?1",
        params![id, relogio::agora()],
    )?;
    let imp = impacto(dias_gravados(tx, id)?, false);
    let depois =
        operacao.map(|op| json!({ "operacao": op, "versao": versao + 1, "pessoa_id": antes.pessoa_id }));
    auditar(
        tx,
        "exclusao_logica",
        "ocorrencia",
        id,
        usuario_id,
        Some(resumo(&antes, &imp, versao, None)),
        depois,
    )?;
    Ok(antes.pessoa_id)
}

pub fn excluir(tx: &Transaction<'_>, usuario_id: &str, vis: Visibilidade, id: &str) -> Result<String, Erro> {
    excluir_em(tx, usuario_id, vis, id, None)?
        .ok_or_else(|| Erro::Invalido("ocorrência sem pessoa: exclua pela grade".into()))
}

/// Desfaz uma exclusão lógica.
pub(crate) fn restaurar(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vis: Visibilidade,
    id: &str,
) -> Result<(), Erro> {
    let classe: Option<String> = tx
        .query_row(
            "SELECT t.classe_sensibilidade FROM ocorrencia o JOIN ocorrencia_tipo t ON t.id = o.tipo_id
             WHERE o.id = ?1 AND o.excluida_em IS NOT NULL",
            [id],
            |r| r.get(0),
        )
        .optional()?;
    let classe = classe.ok_or(Erro::NaoEncontrado)?;
    if !vis.ve(classe_bd(&classe)?) {
        return Err(Erro::Proibido);
    }
    tx.execute("UPDATE ocorrencia SET excluida_em = NULL, versao = versao + 1 WHERE id = ?1", [id])?;
    let (versao, o) = atual(tx, id)?;
    let imp = impacto(dias_gravados(tx, id)?, false);
    auditar(
        tx,
        "correcao",
        "ocorrencia",
        id,
        usuario_id,
        None,
        Some(resumo(&o, &imp, versao, Some("desfazer"))),
    )?;
    Ok(())
}
