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
use zeris_dominio::ficha::{
    CategoriaCnh, CorRaca, Escolaridade, EstadoCivil, Genero, SituacaoContribuicao, TipoChavePix, TipoConta,
    Uf,
};
use zeris_dominio::vigencia::{Alteracao, Vigencia, br};
use zeris_dominio::vinculo::{DatasVinculo, OrigemSalario, salario_efetivo};
use zeris_dominio::{
    Centavos, ClasseSensibilidade, Cpf, Papel, Pis, Situacao, TipoVinculo, formatar_data, ler_data,
};

#[path = "vinculos_edicao.rs"]
mod edicao;
pub use edicao::{
    DatasEditadas, EdicaoLinha, LinhaFinal, SubstituicaoSerie, ValorLinha, vinculos_sobrepostos,
};
pub use zeris_dominio::vigencia::Lacuna;

use crate::auditoria::{self, Registro};
use crate::auth;
use crate::erro::{ConflitoCampo, Erro};
use crate::ficha::{
    self as filhas, AdicionalVista, BeneficioVista, ContatoEmergencia, Dependente, ExperienciaVista,
};
use crate::municipios::{self, MunicipioVista};
use crate::ocorrencias::{self, OcorrenciaVista};
use crate::relogio;
use crate::vigencias::{self, Limite, LinhaSerie, Pedido, Serie, Valor, inteiro, texto};

// =============================================================================================
// Tipos do contrato
// =============================================================================================

/// Tipo de escala. Só a escala 12x36 tem plantão (`equipe_id`).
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
    /// CLT, Informal e Contrato ativos na data (sem os afastados).
    #[default]
    EquipeAtual,
    /// Externos ativos na data (sem os afastados).
    Externos,
    /// Com afastamento aberto na data (D49), de qualquer tipo de vínculo.
    Afastados,
    /// Sem vínculo ativo na data (desligados ou situação desconhecida).
    Desligados,
    Todos,
}

impl Visao {
    pub(crate) fn de_str(s: &str) -> Option<Self> {
        match s {
            "equipe_atual" => Some(Visao::EquipeAtual),
            "externos" => Some(Visao::Externos),
            "afastados" => Some(Visao::Afastados),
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
    /// Nascimento, CPF, RG, e-mail, endereço, observação, documentos de trabalho, dependentes.
    pub pessoal: bool,
    /// Salário (do cargo e individual).
    pub remuneracao: bool,
    /// Banco, agência, conta, PIX.
    pub bancario: bool,
    /// Benefícios (VA, VT…).
    pub beneficios: bool,
    /// Atestados, ASO e afastamentos médicos.
    pub saude: bool,
    /// Cor/raça e deficiência: só pelo "revelar", que registra o acesso.
    pub sensivel: bool,
    /// Listar e abrir documentos (D13: a Consulta só envia, para "a classificar").
    pub documentos: bool,
}

impl Visibilidade {
    pub fn de(papel: Papel) -> Self {
        Self {
            pessoal: papel.ve_classe(ClasseSensibilidade::Pessoal),
            remuneracao: papel.ve_classe(ClasseSensibilidade::Remuneracao),
            bancario: papel.ve_classe(ClasseSensibilidade::Bancario),
            beneficios: papel.ve_classe(ClasseSensibilidade::Beneficios),
            saude: papel.ve_classe(ClasseSensibilidade::Saude),
            sensivel: papel.ve_classe(ClasseSensibilidade::Sensivel),
            documentos: papel.edita_dados(),
        }
    }

    pub fn ve(self, classe: ClasseSensibilidade) -> bool {
        match classe {
            ClasseSensibilidade::Geral => true,
            ClasseSensibilidade::Pessoal => self.pessoal,
            ClasseSensibilidade::Remuneracao => self.remuneracao,
            ClasseSensibilidade::Bancario => self.bancario,
            ClasseSensibilidade::Beneficios => self.beneficios,
            ClasseSensibilidade::Saude => self.saude,
            ClasseSensibilidade::Sensivel => self.sensivel,
            ClasseSensibilidade::Disciplinar => self.pessoal,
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
pub struct RefDepartamento {
    pub id: String,
    pub nome: String,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct RefSindicato {
    pub id: String,
    pub nome: String,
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
    /// Matrícula `#N` deste vínculo (D29). `null` só no externo sem matrícula.
    pub matricula: Option<i64>,
}

/// Mudança agendada (data futura), mostrada como chip na célula.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct Agendada {
    /// `cargo`, `escala`, `salario_individual` ou `departamento`.
    pub campo: String,
    /// Texto pronto para mostrar (nome do cargo, escala e equipe, valor).
    pub valor: String,
    pub a_partir_de: String,
}

/// Uma linha da lista de Pessoas (uma por pessoa).
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct PessoaLinha {
    pub id: String,
    /// Matrícula `#N` (D29) do vínculo principal na data: o atual; sem vínculo aberto, o último.
    /// `null` se esse vínculo é um externo sem matrícula.
    pub matricula: Option<i64>,
    pub nome: String,
    pub apelido: Option<String>,
    /// Situação na data consultada. `null` = ainda não tinha vínculo começado nessa data.
    pub situacao: Option<Situacao>,
    /// Vínculo principal na data (o ativo; senão o mais recente).
    pub vinculo: Option<VinculoResumo>,
    pub cargo: Option<RefCargo>,
    pub departamento: Option<RefDepartamento>,
    pub equipe: Option<RefEquipe>,
    pub telefone: Option<String>,
    /// `null` para quem não vê a classe `pessoal`.
    pub nascimento: Option<String>,
    /// `•••.•••.•••-NN`; `null` se não há CPF ou para quem não vê a classe `pessoal`.
    pub cpf_mascarado: Option<String>,
    pub agendadas: Vec<Agendada>,
    /// O que falta completar: `admissao`, `desligamento` (D47), `cargo`, `escala` e `contato`
    /// (externo sem telefone ou chave PIX).
    pub a_confirmar: Vec<String>,
    /// Só quando `situacao = afastado`: o afastamento aberto na data.
    pub afastamento: Option<AfastamentoResumo>,
}

/// O afastamento de quem está afastado na data consultada.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct AfastamentoResumo {
    /// Nome do tipo (ex.: "Afastamento por doença"); "Afastamento" para quem não vê a classe dele.
    pub tipo: String,
    pub inicio: String,
    /// Último dia; `null` = sem data de volta.
    pub fim: Option<String>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct LinhaCargo {
    pub id: String,
    /// Nulo: desde a admissão, que ainda não foi informada.
    pub inicio: Option<String>,
    /// Exclusivo (`null` = vigente). O último dia é a véspera.
    pub fim: Option<String>,
    pub valor: RefCargo,
    /// Cargo de confiança nesta linha.
    pub cargo_confianca: bool,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct LinhaDepartamento {
    pub id: String,
    /// Nulo: desde a admissão, que ainda não foi informada.
    pub inicio: Option<String>,
    pub fim: Option<String>,
    pub valor: RefDepartamento,
}

/// Contribuição sindical: só o que a casa informa [PENDENTE: regra, D29].
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct Contribuicao {
    pub situacao: SituacaoContribuicao,
    pub valor_centavos: Option<i64>,
    /// Base 1/10000 (100,00% = 10000).
    pub percentual: Option<i64>,
    pub observacao: Option<String>,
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
    /// Nulo: desde a admissão, que ainda não foi informada.
    pub inicio: Option<String>,
    pub fim: Option<String>,
    pub valor: Escala,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct LinhaSalario {
    pub id: String,
    /// Nulo: desde a admissão, que ainda não foi informada.
    pub inicio: Option<String>,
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
    pub departamento: String,
    pub elegibilidade: String,
}

/// O que o vínculo recebe a partir de uma data (F3). Os valores vêm dos parâmetros.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Elegibilidade {
    pub va: bool,
    pub vt: bool,
    /// Passagens de VT por dia (1 a 20). Com VT e ausente = 2; sem VT, sempre nulo.
    #[serde(default)]
    pub vt_passagens_dia: Option<i64>,
    pub adiantamento: bool,
}

impl Elegibilidade {
    pub const PASSAGENS_PADRAO: i64 = 2;

    pub(crate) fn de_valor(v: &Valor) -> Elegibilidade {
        Elegibilidade {
            va: inteiro(v, 0).unwrap_or(0) != 0,
            vt: inteiro(v, 1).unwrap_or(0) != 0,
            vt_passagens_dia: inteiro(v, 2),
            adiantamento: inteiro(v, 3).unwrap_or(0) != 0,
        }
    }

    fn texto(self) -> String {
        let mut partes = Vec::new();
        if self.va {
            partes.push("VA".to_string());
        }
        if self.vt {
            partes.push(format!("VT ({} por dia)", self.vt_passagens_dia.unwrap_or(Self::PASSAGENS_PADRAO)));
        }
        if self.adiantamento {
            partes.push("adiantamento".to_string());
        }
        if partes.is_empty() { "nenhum benefício".to_string() } else { partes.join(" · ") }
    }
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct LinhaElegibilidade {
    pub id: String,
    /// Nulo: desde a admissão, que ainda não foi informada.
    pub inicio: Option<String>,
    pub fim: Option<String>,
    pub valor: Elegibilidade,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct VinculoVista {
    pub id: String,
    /// Mandar de volta no PATCH de campo do vínculo.
    pub versao: i64,
    pub tipo: TipoVinculo,
    pub numero: u32,
    /// Matrícula `#N` deste vínculo (D29). `null` só no externo sem matrícula. Corrigir:
    /// `PATCH /vinculos/{id}/matricula` (Direção, com motivo).
    pub matricula: Option<i64>,
    /// Admissão.
    pub inicio: Option<String>,
    /// Início das atividades (pode diferir da admissão).
    pub inicio_atividades: Option<String>,
    pub primeiro_emprego: Option<bool>,
    /// Data do exame admissional (ASO); o documento vem ligado ao vínculo.
    pub aso_data: Option<String>,
    /// `null` para quem não vê a classe `pessoal`.
    pub sindicato: Option<RefSindicato>,
    /// `null` para quem não vê a classe `pessoal`.
    pub contribuicao: Option<Contribuicao>,
    pub encerramento: Option<String>,
    pub encerramento_desconhecido: bool,
    pub ultima_informacao: Option<String>,
    pub motivo_encerramento: Option<String>,
    /// Código do empregado no sistema de folha. Era `matricula` na fatia 1.
    pub codigo_contabilidade: Option<String>,
    pub especialidade: Option<String>,
    /// Situação hoje (`null` = admissão futura).
    pub situacao: Option<Situacao>,
    /// Todas as linhas, inclusive as agendadas (início depois de hoje).
    pub cargo: Vec<LinhaCargo>,
    pub escala: Vec<LinhaEscala>,
    pub departamento: Vec<LinhaDepartamento>,
    /// O que recebe (VA, VT, adiantamento), com vigência. Vazio para quem não vê `beneficios`.
    pub elegibilidade: Vec<LinhaElegibilidade>,
    /// Vazio para quem não vê remuneração.
    pub salario_excecao: Vec<LinhaSalario>,
    /// Exceção individual vigente, senão o salário do cargo. `null` sem permissão ou sem tabela.
    pub salario_efetivo: Option<SalarioEfetivoVista>,
    pub versoes: VersoesSeries,
    pub experiencia: Option<ExperienciaVista>,
    /// Vazio para quem não vê a classe `beneficios`.
    pub beneficios: Vec<BeneficioVista>,
    /// Insalubridade, quinquênio, salário-família e adiantamento, com vigência por tipo.
    /// Só registro (cálculo na F3). Vazio para quem não vê a classe `remuneracao`.
    pub adicionais: Vec<AdicionalVista>,
    /// Férias e afastamentos, do mais recente para o mais antigo.
    pub ocorrencias: Vec<OcorrenciaVista>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct BancarioMascarado {
    pub banco: Option<String>,
    pub agencia: Option<String>,
    pub conta: Option<String>,
    pub tipo_conta: Option<TipoConta>,
    pub pix_tipo: Option<TipoChavePix>,
    pub pix_chave: Option<String>,
    pub conta_situacao: Option<String>,
}

/// Identificação além do nome (classe `pessoal`, exceto a nacionalidade).
#[derive(Debug, Clone, Default, Serialize, utoipa::ToSchema)]
pub struct Identificacao {
    pub rg_orgao: Option<String>,
    pub rg_uf: Option<Uf>,
    pub genero: Option<Genero>,
    pub estado_civil: Option<EstadoCivil>,
    pub cnh_numero: Option<String>,
    pub cnh_categoria: Option<CategoriaCnh>,
    pub nacionalidade: Option<String>,
    pub nome_mae: Option<String>,
    pub nome_pai: Option<String>,
    pub nascimento_pais: Option<String>,
    pub nascimento_uf: Option<Uf>,
    /// Texto livre antigo; fica para revisão quando não há município ligado.
    pub nascimento_cidade: Option<String>,
    /// Município de nascimento (campo `nascimento_municipio_ibge`).
    pub nascimento_municipio: Option<MunicipioVista>,
}

#[derive(Debug, Clone, Default, Serialize, utoipa::ToSchema)]
pub struct Formacao {
    pub escolaridade: Option<Escolaridade>,
    pub formacao_conclusao: Option<String>,
    pub formacao_areas: Vec<String>,
}

/// Documentos de trabalho (classe `pessoal`).
#[derive(Debug, Clone, Default, Serialize, utoipa::ToSchema)]
pub struct DocumentosTrabalho {
    /// `••••NN`; o número completo só pelo "revelar".
    pub pis_mascarado: Option<String>,
    pub ctps_numero: Option<String>,
    pub ctps_serie: Option<String>,
    pub ctps_uf: Option<Uf>,
    pub registro_numero: Option<String>,
    /// Ex.: COREN.
    pub registro_conselho: Option<String>,
    pub registro_uf: Option<Uf>,
    pub aposentado: Option<bool>,
    pub seguro_desemprego: Option<bool>,
}

/// Endereço estruturado (classe `pessoal`).
#[derive(Debug, Clone, Default, Serialize, utoipa::ToSchema)]
pub struct EnderecoEstruturado {
    /// 8 dígitos.
    pub cep: Option<String>,
    pub logradouro: Option<String>,
    pub endereco_numero: Option<String>,
    pub complemento: Option<String>,
    pub bairro: Option<String>,
    pub cidade: Option<String>,
    pub uf: Option<Uf>,
}

/// Contatos além do telefone principal (classe `pessoal`).
#[derive(Debug, Clone, Default, Serialize, utoipa::ToSchema)]
pub struct ContatoExtra {
    pub whatsapp: Option<String>,
    /// O WhatsApp é o próprio telefone principal.
    pub whatsapp_mesmo_telefone: Option<bool>,
    pub telefone_alternativo: Option<String>,
}

/// Só diz **se** há dado sensível; o valor sai pelo "revelar" (`campo = sensivel`).
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct SensivelInformado {
    pub cor_raca: bool,
    pub deficiencia: bool,
}

/// Aviso na visão geral do perfil.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct Pendencia {
    /// `experiencia_vencendo`, `experiencia_vencida` ou `documento_vencido`.
    pub tipo: String,
    pub texto: String,
    pub data: String,
    /// Id da experiência ou do documento.
    pub alvo_id: String,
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
    /// Exclusão (dependente, contato, ocorrência…) ou documento na lixeira.
    Exclusao,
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

/// Uma matrícula da pessoa e o período do vínculo a que pertence.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct MatriculaVinculo {
    pub matricula: i64,
    pub vinculo_id: String,
    /// Número do vínculo na pessoa (1 = primeiro, 2 = readmissão…).
    pub numero: u32,
    pub tipo: TipoVinculo,
    pub inicio: Option<String>,
    /// Último dia do vínculo (inclusive); `null` = aberto ou data desconhecida.
    pub encerramento: Option<String>,
    pub encerramento_desconhecido: bool,
    /// É a matrícula mostrada como atual (a do vínculo principal).
    pub atual: bool,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct PessoaPerfil {
    pub id: String,
    /// Matrícula `#N` (D29) do vínculo principal: o atual; sem vínculo aberto, o último.
    pub matricula: Option<i64>,
    /// Todas as matrículas da pessoa, uma por vínculo que tenha número, da mais recente para a
    /// mais antiga, com o período de cada uma (a readmitida tem duas).
    pub matriculas: Vec<MatriculaVinculo>,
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
    /// Endereço livre da fatia 1 (o estruturado está em `endereco_estruturado`).
    pub endereco: Option<String>,
    pub observacao: Option<String>,
    pub identificacao: Identificacao,
    pub formacao: Formacao,
    pub documentos_trabalho: DocumentosTrabalho,
    pub endereco_estruturado: EnderecoEstruturado,
    pub contato: ContatoExtra,
    /// `null` para quem não vê a classe `sensivel`.
    pub sensivel: Option<SensivelInformado>,
    /// Vazio para quem não vê a classe `pessoal`.
    pub contatos_emergencia: Vec<ContatoEmergencia>,
    /// Vazio para quem não vê a classe `pessoal`.
    pub dependentes: Vec<Dependente>,
    /// Experiência vencendo, documento vencido.
    pub pendencias: Vec<Pendencia>,
    /// Mascarado; `null` se nada cadastrado ou sem permissão.
    pub bancario: Option<BancarioMascarado>,
    /// Situação hoje pelo vínculo principal.
    pub situacao: Option<Situacao>,
    /// Do mais recente para o mais antigo.
    pub vinculos: Vec<VinculoVista>,
    /// Do fato mais recente para o mais antigo.
    pub historico: Vec<EventoHistorico>,
    pub visivel: Visibilidade,
    /// Usuário do ZERIS vinculado a esta pessoa ("Usuário: fulano"); a foto dele serve de foto
    /// da pessoa.
    pub usuario: Option<crate::contas::UsuarioDaPessoa>,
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

pub(crate) fn nome_busca(nome: &str, nome_social: Option<&str>, apelido: Option<&str>) -> String {
    let partes: Vec<&str> = [Some(nome), nome_social, apelido].into_iter().flatten().collect();
    normalizar_busca(&partes.join(" "))
}

/// Texto opcional: vazio vira `None`; recusa acima de `max` caracteres.
pub(crate) fn opcional(valor: Option<&str>, max: usize, rotulo: &str) -> Result<Option<String>, Erro> {
    let Some(v) = valor.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    if v.chars().count() > max {
        return Err(Erro::Invalido(format!("{rotulo} pode ter no máximo {max} caracteres")));
    }
    Ok(Some(v.to_string()))
}

pub(crate) fn data_obrigatoria(texto: &str, rotulo: &str) -> Result<Date, Erro> {
    ler_data(texto).map_err(|_| Erro::Invalido(format!("{rotulo}: data inválida (use AAAA-MM-DD)")))
}

pub(crate) fn data_opcional(texto: Option<&str>, rotulo: &str) -> Result<Option<Date>, Erro> {
    texto.map(str::trim).filter(|t| !t.is_empty()).map(|t| data_obrigatoria(t, rotulo)).transpose()
}

pub(crate) fn cpf_opcional(texto: Option<&str>) -> Result<Option<Cpf>, Erro> {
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

/// Próximo número de matrícula: um depois do maior em uso. Desligamento, mescla e readmissão
/// não liberam número; só a correção libera ([`corrigir_matricula`]).
pub fn matricula_sugerida(conn: &Connection) -> Result<i64, Erro> {
    Ok(conn.query_row("SELECT coalesce(max(numero), 0) + 1 FROM matricula_em_uso", [], |r| r.get(0))?)
}

/// Recusa número inválido ou em uso (por qualquer vínculo, inclusive encerrado). Número liberado
/// por correção volta a valer.
fn conferir_matricula_livre(conn: &Connection, numero: i64) -> Result<(), Erro> {
    // 0 só por escolha manual (a fundadora); a sugestão começa em 1.
    if !(0..=9_999_999).contains(&numero) {
        return Err(Erro::Invalido("a matrícula precisa ser um número de 0 a 9999999".into()));
    }
    let em_uso: bool =
        conn.query_row("SELECT EXISTS (SELECT 1 FROM matricula_em_uso WHERE numero = ?1)", [numero], |r| {
            r.get(0)
        })?;
    if em_uso {
        return Err(Erro::ConflitoCodigo {
            codigo: "matricula_em_uso",
            mensagem: format!("a matrícula #{numero} já é de outro vínculo; sugestão: a próxima livre"),
        });
    }
    Ok(())
}

fn atribuir_matricula(tx: &Transaction<'_>, numero: i64, vinculo_id: &str, agora: &str) -> Result<(), Erro> {
    tx.execute(
        "INSERT INTO matricula_atribuicao (numero, vinculo_id, usada_em) VALUES (?1, ?2, ?3)",
        params![numero, vinculo_id, agora],
    )?;
    Ok(())
}

pub(crate) fn mascarar_texto(s: &str) -> String {
    let n = s.chars().count();
    let fim: String = s.chars().skip(n.saturating_sub(2)).collect();
    format!("••••{fim}")
}

// =============================================================================================
// Carga do banco
// =============================================================================================

struct PessoaBd {
    id: String,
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
    /// Todos os campos de [`CampoPessoa`], como gravados.
    valores: HashMap<CampoPessoa, Sql>,
}

impl PessoaBd {
    fn texto(&self, c: CampoPessoa) -> Option<String> {
        match self.valores.get(&c) {
            Some(Sql::Text(t)) => Some(t.clone()),
            _ => None,
        }
    }

    fn logico(&self, c: CampoPessoa) -> Option<bool> {
        match self.valores.get(&c) {
            Some(Sql::Integer(i)) => Some(*i != 0),
            _ => None,
        }
    }

    fn lista<T>(&self, c: CampoPessoa, de: fn(&str) -> Option<T>) -> Option<T> {
        self.texto(c).as_deref().and_then(de)
    }

    fn atual_nao_nulo(&self, c: CampoPessoa) -> bool {
        !matches!(self.valores.get(&c), None | Some(Sql::Null))
    }

    fn areas(&self) -> Vec<String> {
        self.texto(CampoPessoa::FormacaoAreas)
            .and_then(|t| serde_json::from_str::<Vec<String>>(&t).ok())
            .unwrap_or_default()
    }
}

/// As colunas fixas e, depois, uma por [`CampoPessoa`].
static COLUNAS_PESSOA: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    let mut s = String::from(
        "id, nome, nome_social, apelido, data_nascimento, cpf, rg, telefone, email, endereco, banco, agencia, \
         conta, pix_chave, conta_situacao, observacao, versao, nome_busca",
    );
    for c in CampoPessoa::TODOS {
        s.push_str(", ");
        s.push_str(c.coluna());
    }
    s
});
const FIXAS_PESSOA: usize = 18;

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
        valores: CampoPessoa::TODOS
            .iter()
            .enumerate()
            .map(|(i, c)| Ok((*c, r.get::<_, Sql>(FIXAS_PESSOA + i)?)))
            .collect::<rusqlite::Result<_>>()?,
    })
}

fn carregar_pessoa(conn: &Connection, id: &str) -> Result<PessoaBd, Erro> {
    conn.query_row(
        &format!("SELECT {} FROM pessoa WHERE id = ?1 AND mesclada_em IS NULL", *COLUNAS_PESSOA),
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
    versao: i64,
    motivo_encerramento: Option<String>,
    codigo_contabilidade: Option<String>,
    especialidade: Option<String>,
    inicio_atividades: Option<String>,
    primeiro_emprego: Option<bool>,
    aso_data: Option<String>,
    sindicato_id: Option<String>,
    contribuicao: (String, Option<i64>, Option<i64>, Option<String>),
    matricula: Option<i64>,
    criado_em: String,
    cargo: Vec<LinhaSerie>,
    escala: Vec<LinhaSerie>,
    salario: Vec<LinhaSerie>,
    departamento: Vec<LinhaSerie>,
    elegibilidade: Vec<LinhaSerie>,
    /// Afastamentos `[inicio, fim]` (fim inclusive; `None` = sem data de volta).
    afastamentos: Vec<AfastamentoBd>,
}

/// Afastamento do vínculo (ocorrência de efeito `afastamento`).
struct AfastamentoBd {
    inicio: Date,
    fim: Option<Date>,
    /// Nome do tipo e classe de sensibilidade, para dizer qual é o afastamento a quem pode ver.
    tipo: String,
    classe: String,
}

/// Começo das vigências de um vínculo sem admissão conhecida (D47): vale "desde sempre" até a
/// admissão ser informada, e sai da API como nulo. Não é uma data: nada é inventado.
pub(crate) fn inicio_a_confirmar() -> Date {
    Date::from_calendar_date(1, time::Month::January, 1).expect("data fixa")
}

fn inicio_vista(d: Date) -> Option<String> {
    (d != inicio_a_confirmar()).then(|| formatar_data(d))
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

    /// Situação em `d`: a das datas do vínculo, trocando `ativo` por `afastado` quando há
    /// afastamento vigente.
    fn situacao(&self, d: Date) -> Option<Situacao> {
        match self.datas.situacao_em(d) {
            Some(Situacao::Ativo) if self.afastamento_em(d).is_some() => Some(Situacao::Afastado),
            s => s,
        }
    }

    /// O afastamento aberto em `d` (o que começou por último, se houver mais de um).
    fn afastamento_em(&self, d: Date) -> Option<&AfastamentoBd> {
        self.afastamentos
            .iter()
            .filter(|a| a.inicio <= d && a.fim.is_none_or(|f| d <= f))
            .max_by_key(|a| a.inicio)
    }

    /// Chave para ordenar vínculos de uma pessoa (o externo sem início usa a data do cadastro).
    /// Só a data manda; sem data (externo, admissão a confirmar) vai por último.
    fn ordem(&self) -> (bool, String, String) {
        (
            self.datas.inicio.is_none(),
            self.datas.inicio.map(formatar_data).unwrap_or_else(|| self.criado_em.clone()),
            self.id.clone(),
        )
    }

    fn limite(&self, serie: Serie) -> Result<Limite, Erro> {
        if !self.tipo.aceita_cargo_e_escala() {
            return Err(Erro::Invalido(
                "o vínculo externo não tem cargo, escala, salário nem departamento".into(),
            ));
        }
        let inicio = self.datas.inicio.unwrap_or_else(inicio_a_confirmar);
        let fim = self.datas.fim_exclusivo();
        // Sem cargo ou escala desde o começo (D48), a primeira linha pode começar quando for
        // definida; só a série que começa junto com o vínculo precisa cobri-lo inteiro.
        let desde_o_comeco = |ls: &[LinhaSerie]| ls.iter().any(|l| l.vigencia.inicio <= inicio);
        let cobre = match serie {
            Serie::VinculoCargo => self.tipo.exige_cargo() && desde_o_comeco(&self.cargo),
            Serie::VinculoEscala => self.tipo.exige_escala() && desde_o_comeco(&self.escala),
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
               motivo_encerramento, codigo_contabilidade, especialidade, criado_em, versao, inicio_atividades, \
               primeiro_emprego, aso_data, sindicato_id, contribuicao_situacao, contribuicao_valor_centavos, \
               contribuicao_percentual, contribuicao_observacao, matricula FROM vinculo \
               WHERE ?1 IS NULL OR pessoa_id = ?1";
    let mut stmt = conn.prepare_cached(sql)?;
    let mut saida = Vec::new();
    let mut linhas = stmt.query([pessoa_id])?;
    let mut brutos = Vec::new();
    while let Some(r) = linhas.next()? {
        let tipo: String = r.get(2)?;
        let tipo: TipoVinculo =
            tipo.parse().map_err(|_| Erro::interno("tipo de vínculo gravado inválido"))?;
        let inicio: Option<String> = r.get(3)?;
        let enc: Option<String> = r.get(4)?;
        let ultima: Option<String> = r.get(6)?;
        brutos.push(VinculoBd {
            id: r.get(0)?,
            pessoa_id: r.get(1)?,
            tipo,
            datas: DatasVinculo {
                inicio: data_bd(inicio)?,
                encerramento: data_bd(enc)?,
                encerramento_desconhecido: r.get(5)?,
                ultima_informacao: data_bd(ultima)?,
            },
            motivo_encerramento: r.get(7)?,
            codigo_contabilidade: r.get(8)?,
            especialidade: r.get(9)?,
            criado_em: r.get(10)?,
            versao: r.get(11)?,
            inicio_atividades: r.get(12)?,
            primeiro_emprego: r.get(13)?,
            aso_data: r.get(14)?,
            sindicato_id: r.get(15)?,
            contribuicao: (r.get(16)?, r.get(17)?, r.get(18)?, r.get(19)?),
            matricula: r.get(20)?,
            cargo: Vec::new(),
            escala: Vec::new(),
            salario: Vec::new(),
            departamento: Vec::new(),
            elegibilidade: Vec::new(),
            afastamentos: Vec::new(),
        });
    }
    drop(linhas);
    // Uma consulta por tabela, e não seis por vínculo: a lista cresce com o quadro.
    let mut cargo = vigencias::carregar_por_vinculo(conn, Serie::VinculoCargo, pessoa_id)?;
    let mut escala = vigencias::carregar_por_vinculo(conn, Serie::VinculoEscala, pessoa_id)?;
    let mut salario = vigencias::carregar_por_vinculo(conn, Serie::VinculoSalarioExcecao, pessoa_id)?;
    let mut departamento = vigencias::carregar_por_vinculo(conn, Serie::VinculoDepartamento, pessoa_id)?;
    let mut elegibilidade = vigencias::carregar_por_vinculo(conn, Serie::VinculoElegibilidade, pessoa_id)?;
    type Bruto = (String, Option<String>, String, String);
    let mut afastamentos: HashMap<String, Vec<Bruto>> = HashMap::new();
    let mut stmt = conn.prepare_cached(
        "SELECT o.vinculo_id, o.inicio, o.fim, t.nome, t.classe_sensibilidade
         FROM ocorrencia o JOIN ocorrencia_tipo t ON t.id = o.tipo_id
         WHERE o.excluida_em IS NULL AND t.efeito = 'afastamento' AND o.vinculo_id IS NOT NULL
           AND (?1 IS NULL OR o.vinculo_id IN (SELECT id FROM vinculo WHERE pessoa_id = ?1))",
    )?;
    let mut linhas = stmt.query([pessoa_id])?;
    while let Some(r) = linhas.next()? {
        afastamentos.entry(r.get(0)?).or_default().push((r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?));
    }
    for mut v in brutos {
        v.cargo = cargo.remove(&v.id).unwrap_or_default();
        v.escala = escala.remove(&v.id).unwrap_or_default();
        v.salario = salario.remove(&v.id).unwrap_or_default();
        v.departamento = departamento.remove(&v.id).unwrap_or_default();
        v.elegibilidade = elegibilidade.remove(&v.id).unwrap_or_default();
        for (i, f, tipo, classe) in afastamentos.remove(&v.id).unwrap_or_default() {
            if let Some(inicio) = data_bd(Some(i))? {
                v.afastamentos.push(AfastamentoBd { inicio, fim: data_bd(f)?, tipo, classe });
            }
        }
        saida.push(v);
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
    /// Nome de cada departamento.
    pub departamentos: HashMap<String, String>,
    /// Nome de cada sindicato.
    pub sindicatos: HashMap<String, String>,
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
    let nomes = |sql: &str| -> Result<HashMap<String, String>, Erro> {
        let mut stmt = conn.prepare_cached(sql)?;
        Ok(stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?)
    };
    let departamentos = nomes("SELECT id, nome FROM departamento")?;
    let sindicatos = nomes("SELECT id, nome FROM sindicato")?;
    Ok(Catalogo { cargos, equipes, salarios, departamentos, sindicatos })
}

impl Catalogo {
    fn ref_cargo(&self, id: &str) -> RefCargo {
        RefCargo {
            id: id.to_string(),
            nome: self.cargos.get(id).map_or_else(|| "(cargo inexistente)".into(), |c| c.nome.clone()),
        }
    }

    fn ref_departamento(&self, id: &str) -> RefDepartamento {
        RefDepartamento {
            id: id.to_string(),
            nome: self.departamentos.get(id).cloned().unwrap_or_else(|| "(departamento inexistente)".into()),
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
            Serie::VinculoCargo => {
                let nome = self.ref_cargo(&texto(v, 0).unwrap_or_default()).nome;
                if inteiro(v, 1).unwrap_or(0) != 0 { format!("{nome} (cargo de confiança)") } else { nome }
            }
            Serie::VinculoDepartamento => self.ref_departamento(&texto(v, 0).unwrap_or_default()).nome,
            Serie::VinculoElegibilidade => Elegibilidade::de_valor(v).texto(),
            Serie::VinculoEscala => self.texto_escala(v),
            Serie::VinculoSalarioExcecao | Serie::CargoSalario => {
                Centavos(inteiro(v, 0).unwrap_or(0)).to_string()
            }
            Serie::EquipeAncora => texto(v, 0).and_then(|d| ler_data(&d).ok()).map(br).unwrap_or_default(),
            // Líder de equipe não entra no histórico da pessoa; o id basta.
            Serie::EquipeLider => texto(v, 0).unwrap_or_default(),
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
        vinculos.iter().map(|v| (*v, v.situacao(d))).collect();
    if let Some(a) = com_situacao
        .iter()
        .filter(|(_, s)| matches!(s, Some(Situacao::Ativo | Situacao::Afastado)))
        .min_by_key(|(v, _)| (v.tipo.prioridade(), std::cmp::Reverse(v.ordem())))
    {
        return Some(*a);
    }
    if let Some(e) = com_situacao.iter().filter(|(_, s)| s.is_some()).max_by_key(|(v, _)| v.ordem()) {
        return Some(*e);
    }
    com_situacao.iter().min_by_key(|(v, _)| v.ordem()).copied()
}

fn na_casa(v: &VinculoBd, d: Date) -> bool {
    // Desligado e afastado não cobram cargo nem escala a definir (D49).
    !matches!(v.situacao(d), Some(Situacao::Desligado | Situacao::Desconhecida | Situacao::Afastado))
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
        matricula: v.matricula,
    }
}

fn agendadas(v: &VinculoBd, depois_de: Date, cat: &Catalogo, vis: Visibilidade) -> Vec<Agendada> {
    let mut saida = Vec::new();
    let series: [(Serie, &Vec<LinhaSerie>); 5] = [
        (Serie::VinculoCargo, &v.cargo),
        (Serie::VinculoEscala, &v.escala),
        (Serie::VinculoSalarioExcecao, &v.salario),
        (Serie::VinculoDepartamento, &v.departamento),
        (Serie::VinculoElegibilidade, &v.elegibilidade),
    ];
    for (serie, linhas) in series {
        if (serie.financeira() && !vis.remuneracao)
            || (serie == Serie::VinculoElegibilidade && !vis.beneficios)
        {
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
pub(crate) fn decodificar(s: &str) -> String {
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
                    "afastado" => Situacao::Afastado,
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

/// Termo de busca que é uma matrícula: só dígitos, com ou sem `#` na frente (`#12`, `12`).
/// Qualquer matrícula da pessoa, atual ou antiga, encontra.
fn matricula_da_busca(b: &str) -> Option<i64> {
    let t = b.trim();
    let t = t.strip_prefix('#').unwrap_or(t).trim();
    (!t.is_empty() && t.len() <= 7 && t.chars().all(|c| c.is_ascii_digit())).then(|| t.parse().ok()).flatten()
}

pub fn listar(conn: &Connection, papel: Papel, f: &FiltroLista) -> Result<Vec<PessoaLinha>, Erro> {
    let vis = Visibilidade::de(papel);
    let em = f.em.unwrap_or_else(relogio::hoje);
    let cat = carregar_catalogo(conn)?;
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT {} FROM pessoa WHERE mesclada_em IS NULL ORDER BY nome_busca, id",
        *COLUNAS_PESSOA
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
    let busca_matricula = f.busca.as_deref().and_then(matricula_da_busca);

    let mut saida = Vec::new();
    for p in &pessoas {
        if let Some(b) = &busca {
            let por_nome = p.nome_busca.contains(b.as_str());
            let por_cpf = busca_cpf.as_deref().is_some_and(|c| p.cpf.as_deref() == Some(c));
            let por_matricula = busca_matricula.is_some_and(|m| {
                por_pessoa.get(p.id.as_str()).is_some_and(|vs| vs.iter().any(|v| v.matricula == Some(m)))
            });
            if !por_nome && !por_cpf && !por_matricula {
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
            Visao::Afastados => situacao == Some(Situacao::Afastado),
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
        let (cargo, departamento, equipe, vinculo, agend) = match princ {
            Some((v, _)) => {
                let d = v.data_ref(em);
                let cargo = vigencias::vigente(&v.cargo, d)
                    .and_then(|l| texto(&l.valor, 0))
                    .map(|id| cat.ref_cargo(&id));
                let departamento = vigencias::vigente(&v.departamento, d)
                    .and_then(|l| texto(&l.valor, 0))
                    .map(|id| cat.ref_departamento(&id));
                let equipe = vigencias::vigente(&v.escala, d)
                    .and_then(|l| texto(&l.valor, 1))
                    .and_then(|id| cat.ref_equipe(&id));
                let numero = numeros(&vinculos).get(&v.id).copied().unwrap_or(1);
                (cargo, departamento, equipe, Some(resumo(v, numero)), agendadas(v, em, &cat, vis))
            }
            None => (None, None, None, None, Vec::new()),
        };
        if !f.equipes.is_empty() && !equipe.as_ref().is_some_and(|e| f.equipes.contains(&e.id)) {
            continue;
        }
        let afastamento = princ
            .filter(|_| situacao == Some(Situacao::Afastado))
            .and_then(|(v, _)| v.afastamento_em(em))
            .map(|a| AfastamentoResumo {
                tipo: if a.classe.parse::<ClasseSensibilidade>().ok().is_some_and(|c| vis.ve(c)) {
                    a.tipo.clone()
                } else {
                    "Afastamento".into()
                },
                inicio: formatar_data(a.inicio),
                fim: a.fim.map(formatar_data),
            });
        saida.push(PessoaLinha {
            afastamento,
            id: p.id.clone(),
            matricula: princ.and_then(|(v, _)| v.matricula),
            nome: p.nome.clone(),
            apelido: p.apelido.clone(),
            situacao,
            vinculo,
            cargo,
            departamento,
            equipe,
            telefone: p.telefone.clone(),
            nascimento: p.nascimento.clone().filter(|_| vis.pessoal),
            cpf_mascarado: p.cpf.as_deref().filter(|_| vis.pessoal).map(mascarar),
            agendadas: agend,
            a_confirmar: [
                (
                    "admissao",
                    vinculos.iter().any(|v| v.tipo != TipoVinculo::ExternoExtra && v.datas.inicio.is_none()),
                ),
                ("desligamento", vinculos.iter().any(|v| v.datas.encerramento_desconhecido)),
                (
                    "contato",
                    (p.telefone.is_none() || p.texto(CampoPessoa::PixChave).is_none())
                        && vinculos.iter().any(|v| {
                            v.tipo == TipoVinculo::ExternoExtra
                                && v.datas.encerramento.is_none()
                                && !v.datas.encerramento_desconhecido
                        }),
                ),
                (
                    "cargo",
                    vinculos.iter().any(|v| na_casa(v, em) && v.tipo.exige_cargo() && v.cargo.is_empty()),
                ),
                (
                    "escala",
                    vinculos.iter().any(|v| na_casa(v, em) && v.tipo.exige_escala() && v.escala.is_empty()),
                ),
            ]
            .into_iter()
            .filter(|(_, falta)| *falta)
            .map(|(o_que, _)| o_que.to_string())
            .collect(),
        });
    }
    Ok(saida)
}

// =============================================================================================
// Perfil e histórico
// =============================================================================================

fn vista_vinculo(
    conn: &Connection,
    v: &VinculoBd,
    numero: u32,
    cat: &Catalogo,
    vis: Visibilidade,
    hoje: Date,
) -> Result<VinculoVista, Erro> {
    let fmt = |vg: &Vigencia| (inicio_vista(vg.inicio), vg.fim.map(formatar_data));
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
                cargo_confianca: inteiro(&l.valor, 1).unwrap_or(0) != 0,
            }
        })
        .collect();
    let departamento = v
        .departamento
        .iter()
        .map(|l| {
            let (inicio, fim) = fmt(&l.vigencia);
            LinhaDepartamento {
                id: l.id.clone().unwrap_or_default(),
                inicio,
                fim,
                valor: cat.ref_departamento(&texto(&l.valor, 0).unwrap_or_default()),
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
    let (situacao_c, valor_c, percentual_c, obs_c) = &v.contribuicao;
    Ok(VinculoVista {
        id: v.id.clone(),
        versao: v.versao,
        tipo: v.tipo,
        numero,
        matricula: v.matricula,
        inicio: v.datas.inicio.map(formatar_data),
        inicio_atividades: v.inicio_atividades.clone(),
        primeiro_emprego: v.primeiro_emprego,
        aso_data: v.aso_data.clone(),
        sindicato: v.sindicato_id.as_ref().filter(|_| vis.pessoal).map(|id| RefSindicato {
            id: id.clone(),
            nome: cat.sindicatos.get(id).cloned().unwrap_or_default(),
        }),
        contribuicao: vis.pessoal.then(|| Contribuicao {
            situacao: SituacaoContribuicao::de_codigo(situacao_c)
                .unwrap_or(SituacaoContribuicao::NaoInformado),
            valor_centavos: *valor_c,
            percentual: *percentual_c,
            observacao: obs_c.clone(),
        }),
        encerramento: v.datas.encerramento.map(formatar_data),
        encerramento_desconhecido: v.datas.encerramento_desconhecido,
        ultima_informacao: v.datas.ultima_informacao.map(formatar_data),
        motivo_encerramento: v.motivo_encerramento.clone(),
        codigo_contabilidade: v.codigo_contabilidade.clone(),
        especialidade: v.especialidade.clone(),
        situacao: v.situacao(hoje),
        cargo,
        escala,
        departamento,
        elegibilidade: if vis.beneficios {
            v.elegibilidade
                .iter()
                .map(|l| LinhaElegibilidade {
                    id: l.id.clone().unwrap_or_default(),
                    inicio: inicio_vista(l.vigencia.inicio),
                    fim: l.vigencia.fim.map(formatar_data),
                    valor: Elegibilidade::de_valor(&l.valor),
                })
                .collect()
        } else {
            Vec::new()
        },
        salario_excecao,
        salario_efetivo: salario_efetivo_v,
        versoes: VersoesSeries {
            cargo: vigencias::versao(&v.cargo),
            escala: vigencias::versao(&v.escala),
            salario: vigencias::versao(&v.salario),
            departamento: vigencias::versao(&v.departamento),
            elegibilidade: vigencias::versao(&v.elegibilidade),
        },
        experiencia: filhas::experiencia(conn, &v.id)?,
        beneficios: if vis.beneficios { filhas::beneficios(conn, &v.id)? } else { Vec::new() },
        adicionais: if vis.remuneracao { filhas::adicionais(conn, &v.id)? } else { Vec::new() },
        ocorrencias: ocorrencias::do_vinculo(conn, &v.id, vis)?,
    })
}

/// Classe de sensibilidade de um campo (pessoa, vínculo ou série).
fn classe_do_campo(campo: &str) -> ClasseSensibilidade {
    if let Some(c) = CampoPessoa::de_str(campo) {
        return c.classe();
    }
    if let Some(c) = CampoVinculo::de_str(campo) {
        return c.classe();
    }
    match campo {
        "salario_individual" | "salario_do_cargo" => ClasseSensibilidade::Remuneracao,
        "elegibilidade" => ClasseSensibilidade::Beneficios,
        _ => ClasseSensibilidade::Geral,
    }
}

/// Valor de uma série (linhas da auditoria, em JSON) vigente em `d`, como texto.
pub(crate) fn valor_em_json(serie: Serie, linhas: &Value, d: Date, cat: &Catalogo) -> Option<String> {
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

/// "Auxiliar, início em 15/01/2024"; o começo "desde a admissão" ainda sem data vira
/// "admissão a confirmar".
fn com_inicio(nome: Option<&str>, inicio: Date) -> String {
    let desde = if inicio == inicio_a_confirmar() {
        "admissão a confirmar".to_string()
    } else {
        format!("início em {}", br(inicio))
    };
    match nome {
        Some(n) => format!("{n}, {desde}"),
        None => desde,
    }
}

pub(crate) fn serie_do_campo(campo: &str) -> Option<Serie> {
    match campo {
        "cargo" => Some(Serie::VinculoCargo),
        "escala" => Some(Serie::VinculoEscala),
        "salario_individual" => Some(Serie::VinculoSalarioExcecao),
        "departamento" => Some(Serie::VinculoDepartamento),
        "elegibilidade" => Some(Serie::VinculoElegibilidade),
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

fn rotulo_serie_historico(s: Serie) -> &'static str {
    match s {
        Serie::VinculoCargo => "cargo",
        Serie::VinculoEscala => "escala",
        Serie::VinculoSalarioExcecao => "salário individual",
        Serie::VinculoDepartamento => "departamento",
        Serie::VinculoElegibilidade => "benefícios",
        _ => "série",
    }
}

fn periodo_historico(inicio: Date, fim_exclusivo: Option<Date>) -> String {
    let de = if inicio == inicio_a_confirmar() { "admissão a confirmar".to_string() } else { br(inicio) };
    match fim_exclusivo.and_then(Date::previous_day) {
        Some(f) => format!("{de}–{}", br(f)),
        None => format!("{de} em diante"),
    }
}

/// "CLT, 07/03/2019–17/08/2019" a partir do JSON de datas gravado na auditoria.
fn resumo_json_vinculo(j: &Value) -> String {
    let datas = if j["datas"].is_object() { &j["datas"] } else { j };
    let tipo = j["tipo"].as_str().map(rotulo_tipo).unwrap_or_default();
    let dia = |k: &str| datas[k].as_str().and_then(|d| ler_data(d).ok()).map(br);
    let de = dia("inicio").unwrap_or_else(|| "admissão a confirmar".into());
    let periodo = if let Some(e) = dia("encerramento") {
        format!("{de}–{e}")
    } else if datas["encerramento_desconhecido"].as_bool().unwrap_or(false) {
        match dia("ultima_informacao") {
            Some(u) => format!("{de}, desligado sem data (última informação {u})"),
            None => format!("{de}, desligado sem data"),
        }
    } else {
        format!("{de} em diante")
    };
    if tipo.is_empty() { periodo } else { format!("{tipo}, {periodo}") }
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
            OR (a.entidade IN ('pessoa_dependente', 'pessoa_contato_emergencia', 'vinculo_experiencia',
                               'vinculo_beneficio', 'vinculo_adicional', 'ocorrencia', 'documento')
                AND json_extract(coalesce(a.depois, a.antes), '$.pessoa_id') = ?1)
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
            ("pessoa", "mesclagem") => {
                // Na sobrevivente: o cadastro absorvido, pelo nome (a lápide guarda o nome).
                ev.campo = "mescla".into();
                ev.depois = match depois["absorveu"].as_str() {
                    Some(id) => conn
                        .query_row("SELECT nome FROM pessoa WHERE id = ?1", [id], |r| r.get::<_, String>(0))
                        .ok(),
                    None => None,
                };
            }
            ("pessoa", _) if depois["evento"] == "vinculo_excluido" => {
                ev.acao = AcaoHistorico::Exclusao;
                ev.campo = "vinculo".into();
                ev.antes = Some(resumo_json_vinculo(&antes));
                ev.depois = Some("Vínculo excluído".into());
            }
            ("pessoa", _) => {
                let campo = depois["campo"].as_str().unwrap_or("").to_string();
                if !vis.ve(classe_do_campo(&campo)) {
                    continue;
                }
                ev.acao = if acao == "correcao" { AcaoHistorico::Correcao } else { AcaoHistorico::Mudanca };
                ev.antes = mostrar_campo(&campo, &antes["valor"]);
                ev.depois = mostrar_campo(&campo, &depois["valor"]);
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
            ("vinculo", _) if depois["evento"] == "edicao" => {
                ev.acao = AcaoHistorico::Correcao;
                ev.campo = "vinculo".into();
                ev.antes = Some(resumo_json_vinculo(&antes));
                ev.depois = Some(resumo_json_vinculo(&depois));
                if let Some(i) = depois["inicio"].as_str() {
                    ev.data = i.to_string();
                }
            }
            ("vinculo", _) if depois["evento"] == "campo" => {
                let campo = depois["campo"].as_str().unwrap_or("").to_string();
                if !vis.ve(classe_do_campo(&campo)) {
                    continue;
                }
                ev.acao = if acao == "correcao" { AcaoHistorico::Correcao } else { AcaoHistorico::Mudanca };
                ev.antes = if campo == "sindicato_id" {
                    antes["valor"].as_str().and_then(|id| cat.sindicatos.get(id).cloned())
                } else {
                    mostrar_campo(&campo, &antes["valor"])
                };
                ev.depois = if campo == "sindicato_id" {
                    depois["valor"].as_str().and_then(|id| cat.sindicatos.get(id).cloned())
                } else {
                    mostrar_campo(&campo, &depois["valor"])
                };
                ev.campo = campo;
            }
            ("vinculo", _) => {
                let campo = depois["campo"].as_str().unwrap_or("").to_string();
                let Some(serie) = serie_do_campo(&campo) else { continue };
                if !vis.ve(classe_do_campo(&campo)) {
                    continue;
                }
                let op = &depois["operacao"];
                let tipo = op["tipo"].as_str().unwrap_or("");
                let data_op = op["a_partir_de"]
                    .as_str()
                    .or_else(|| op["inicio"].as_str())
                    .and_then(|d| ler_data(d).ok());
                ev.campo = campo;
                // "Desde a admissão a confirmar" não é uma data: fica a do registro.
                let data_op = data_op.map(|d| (d, d != inicio_a_confirmar()));
                let data_mostrada = ev.data.clone();
                let (data_op, real) = (data_op.map(|x| x.0), data_op.is_none_or(|x| x.1));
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
                        let nome_antes = antes["linhas"]
                            .as_array()
                            .and_then(|ls| ls.iter().find(|l| l["id"] == id))
                            .and_then(|l| antigo.and_then(|a| valor_em_json(serie, &json!([l]), a, cat)));
                        let nome_depois = valor_em_json(serie, &depois["linhas"], d, cat);
                        ev.antes = antigo.map(|a| com_inicio(nome_antes.as_deref(), a));
                        ev.depois = Some(com_inicio(nome_depois.as_deref(), d));
                    }
                    ("excluir_linha" | "substituir" | "editar_linha", _) => {
                        ev.acao = AcaoHistorico::Correcao;
                        let linhas_texto = |lista: &Value| -> Vec<(Date, String)> {
                            lista
                                .as_array()
                                .map(|ls| {
                                    ls.iter()
                                        .filter_map(|l| {
                                            let ini = l["inicio"].as_str().and_then(|s| ler_data(s).ok())?;
                                            let fim = l["fim"].as_str().and_then(|s| ler_data(s).ok());
                                            let nome = valor_em_json(serie, &json!([l]), ini, cat)?;
                                            Some((
                                                ini,
                                                format!(
                                                    "linha de {} {nome} ({})",
                                                    rotulo_serie_historico(serie),
                                                    periodo_historico(ini, fim)
                                                ),
                                            ))
                                        })
                                        .collect()
                                })
                                .unwrap_or_default()
                        };
                        let excluidas = linhas_texto(&depois["excluidas"]);
                        if tipo == "editar_linha" {
                            let id = op["linha_id"].as_str().unwrap_or("");
                            let achar = |lista: &Value| {
                                lista.as_array().and_then(|ls| ls.iter().find(|l| l["id"] == id)).cloned()
                            };
                            if let (Some(a), Some(d)) = (achar(&antes["linhas"]), achar(&depois["linhas"])) {
                                ev.antes = linhas_texto(&json!([a])).into_iter().next().map(|x| x.1);
                                ev.depois = linhas_texto(&json!([d])).into_iter().next().map(|x| {
                                    ev.data = formatar_data(x.0);
                                    x.1
                                });
                            }
                        } else if let Some((d, _)) = excluidas.first() {
                            ev.data = formatar_data(*d);
                            ev.depois = Some(
                                excluidas
                                    .iter()
                                    .map(|x| format!("{} excluída", x.1))
                                    .collect::<Vec<_>>()
                                    .join("; "),
                            );
                            if tipo == "excluir_linha" {
                                ev.antes = valor_em_json(serie, &antes["linhas"], *d, cat);
                            }
                        } else {
                            ev.antes = valor_em_json(serie, &antes["linhas"], hoje, cat);
                            ev.depois = valor_em_json(serie, &depois["linhas"], hoje, cat);
                        }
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
                    ("admissao", _) => {
                        // A admissão foi corrigida e a primeira linha da série andou junto: o valor
                        // (cargo, escala...) e a data de início, antes e depois.
                        ev.acao = AcaoHistorico::Correcao;
                        let lido = |k: &str| op[k].as_str().and_then(|d| ler_data(d).ok());
                        if let (Some(de), Some(para)) = (lido("de"), lido("para")) {
                            ev.antes = Some(com_inicio(
                                valor_em_json(serie, &antes["linhas"], de, cat).as_deref(),
                                de,
                            ));
                            ev.depois = Some(com_inicio(
                                valor_em_json(serie, &depois["linhas"], para, cat).as_deref(),
                                para,
                            ));
                            if para != inicio_a_confirmar() {
                                ev.data = formatar_data(para);
                            }
                        }
                    }
                    ("periodo", Some(d)) => {
                        // Período retroativo: o valor no primeiro dia do período, antes e depois.
                        ev.acao = AcaoHistorico::Correcao;
                        ev.data = formatar_data(d);
                        ev.antes = valor_em_json(serie, &antes["linhas"], d, cat);
                        ev.depois = valor_em_json(serie, &depois["linhas"], d, cat);
                    }
                    _ => {
                        // Desfazer lote e o que vier: o valor de hoje, antes e depois.
                        ev.acao = AcaoHistorico::Correcao;
                        ev.antes = valor_em_json(serie, &antes["linhas"], hoje, cat);
                        ev.depois = valor_em_json(serie, &depois["linhas"], hoje, cat);
                    }
                }
                if !real {
                    ev.data = data_mostrada;
                }
            }
            (entidade, _) => {
                // Filhas da pessoa: o registro traz a classe e um resumo já pronto para mostrar.
                let registro = if depois.is_null() { &antes } else { &depois };
                let classe: ClasseSensibilidade = registro["classe"]
                    .as_str()
                    .and_then(|c| c.parse().ok())
                    .unwrap_or(ClasseSensibilidade::Pessoal);
                if !vis.ve(classe) {
                    continue;
                }
                ev.acao = match acao.as_str() {
                    "criacao" => AcaoHistorico::Criacao,
                    "correcao" => AcaoHistorico::Correcao,
                    "exclusao_logica" => AcaoHistorico::Exclusao,
                    _ => AcaoHistorico::Mudanca,
                };
                ev.campo = entidade.trim_start_matches("pessoa_").trim_start_matches("vinculo_").to_string();
                ev.antes = antes["resumo"].as_str().map(str::to_string);
                ev.depois = depois["resumo"].as_str().map(str::to_string);
            }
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

/// Vínculo externo sem telefone ou chave PIX: o que falta. `None` nos demais e quando há os dois.
/// Sem eles o extra do externo não se paga (D52).
pub(crate) fn contato_faltando(conn: &Connection, vinculo_id: &str) -> Result<Option<&'static str>, Erro> {
    let achado: Option<(bool, bool)> = conn
        .query_row(
            "SELECT trim(coalesce(p.telefone, '')) = '', trim(coalesce(p.pix_chave, '')) = ''
             FROM vinculo v JOIN pessoa p ON p.id = v.pessoa_id
             WHERE v.id = ?1 AND v.tipo = 'externo_extra'",
            [vinculo_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(match achado {
        Some((true, true)) => Some("sem telefone e chave PIX"),
        Some((true, false)) => Some("sem telefone"),
        Some((false, true)) => Some("sem chave PIX"),
        _ => None,
    })
}

/// [HIPÓTESE] Com quantos dias de antecedência o término da experiência vira pendência.
pub const DIAS_AVISO_EXPERIENCIA: i64 = 15;

fn pendencias(
    conn: &Connection,
    pessoa_id: &str,
    vistas: &[VinculoVista],
    vis: Visibilidade,
    hoje: Date,
) -> Result<Vec<Pendencia>, Erro> {
    let mut saida = Vec::new();
    for v in vistas {
        let mut falta = |tipo: &str, texto: &str| {
            saida.push(Pendencia {
                tipo: tipo.into(),
                texto: texto.into(),
                data: String::new(),
                alvo_id: v.id.clone(),
            });
        };
        // Desligado e afastado não cobram cargo nem escala a definir (D49).
        let na_casa =
            !matches!(v.situacao, Some(Situacao::Desligado | Situacao::Desconhecida | Situacao::Afastado));
        if na_casa && v.tipo.exige_cargo() && v.cargo.is_empty() {
            falta("cargo_a_definir", "Cargo a definir");
        }
        if na_casa && v.tipo.exige_escala() && v.escala.is_empty() {
            falta("escala_a_definir", "Escala a definir");
        }
        if v.tipo != TipoVinculo::ExternoExtra && v.inicio.is_none() {
            falta("admissao_a_confirmar", "Admissão a confirmar");
        }
        if v.encerramento_desconhecido {
            falta("desligamento_a_confirmar", "Desligamento a confirmar");
        }
        let fora = matches!(v.situacao, Some(Situacao::Desligado | Situacao::Desconhecida));
        if !fora && contato_faltando(conn, &v.id)?.is_some() {
            falta("contato_a_completar", "Contato a completar");
        }
    }
    for v in vistas.iter().filter(|v| matches!(v.situacao, Some(Situacao::Ativo | Situacao::Afastado))) {
        let Some(e) = &v.experiencia else { continue };
        let Ok(termino) = ler_data(&e.termino_atual) else { continue };
        let dias = (termino - hoje).whole_days();
        if dias < 0 {
            saida.push(Pendencia {
                tipo: "experiencia_vencida".into(),
                texto: format!("Experiência terminou em {}", br(termino)),
                data: e.termino_atual.clone(),
                alvo_id: e.id.clone(),
            });
        } else if dias <= DIAS_AVISO_EXPERIENCIA {
            saida.push(Pendencia {
                tipo: "experiencia_vencendo".into(),
                texto: format!("Experiência termina em {}", br(termino)),
                data: e.termino_atual.clone(),
                alvo_id: e.id.clone(),
            });
        }
    }
    for (id, titulo, valido_ate) in crate::documentos::vencidos(conn, pessoa_id, vis, hoje)? {
        let d = ler_data(&valido_ate).map(br).unwrap_or_else(|_| valido_ate.clone());
        saida.push(Pendencia {
            tipo: "documento_vencido".into(),
            texto: format!("{titulo}: validade até {d}"),
            data: valido_ate,
            alvo_id: id,
        });
    }
    saida.sort_by(|a, b| a.data.cmp(&b.data));
    Ok(saida)
}

pub fn perfil(conn: &Connection, papel: Papel, pessoa_id: &str) -> Result<PessoaPerfil, Erro> {
    let vis = Visibilidade::de(papel);
    let hoje = relogio::hoje();
    let p = carregar_pessoa(conn, pessoa_id)?;
    let cat = carregar_catalogo(conn)?;
    let vinculos = carregar_vinculos(conn, Some(pessoa_id))?;
    let refs: Vec<&VinculoBd> = vinculos.iter().collect();
    let nums = numeros(&refs);
    let princ = principal(&refs, hoje);
    let situacao = princ.and_then(|(_, s)| s);
    let matricula = princ.and_then(|(v, _)| v.matricula);
    let mut matriculas: Vec<MatriculaVinculo> = vinculos
        .iter()
        .filter_map(|v| {
            Some(MatriculaVinculo {
                matricula: v.matricula?,
                vinculo_id: v.id.clone(),
                numero: nums.get(&v.id).copied().unwrap_or(1),
                tipo: v.tipo,
                inicio: v.datas.inicio.map(formatar_data),
                encerramento: v.datas.encerramento.map(formatar_data),
                encerramento_desconhecido: v.datas.encerramento_desconhecido,
                atual: princ.is_some_and(|(p, _)| p.id == v.id),
            })
        })
        .collect();
    matriculas.sort_by_key(|m| std::cmp::Reverse(m.numero));
    let mut vistas: Vec<VinculoVista> = vinculos
        .iter()
        .map(|v| vista_vinculo(conn, v, nums.get(&v.id).copied().unwrap_or(1), &cat, vis, hoje))
        .collect::<Result<_, _>>()?;
    vistas.sort_by_key(|v| std::cmp::Reverse(v.numero));
    use CampoPessoa as C;
    let tem_bancario =
        [C::Banco, C::Agencia, C::Conta, C::PixChave, C::ContaSituacao, C::TipoConta, C::PixTipo]
            .iter()
            .any(|c| p.texto(*c).is_some());
    let bancario = (vis.bancario && tem_bancario).then(|| BancarioMascarado {
        banco: p.banco.clone(),
        agencia: p.agencia.as_deref().map(mascarar_texto),
        conta: p.conta.as_deref().map(mascarar_texto),
        tipo_conta: p.lista(C::TipoConta, TipoConta::de_codigo),
        pix_tipo: p.lista(C::PixTipo, TipoChavePix::de_codigo),
        pix_chave: p.pix_chave.as_deref().map(mascarar_texto),
        conta_situacao: p.conta_situacao.clone(),
    });
    let pessoal = |v: &Option<String>| v.clone().filter(|_| vis.pessoal);
    let tp = |c: CampoPessoa| p.texto(c).filter(|_| vis.pessoal);
    let uf = |c: CampoPessoa| p.lista(c, Uf::de_codigo).filter(|_| vis.pessoal);
    let lg = |c: CampoPessoa| p.logico(c).filter(|_| vis.pessoal);
    let identificacao = Identificacao {
        rg_orgao: tp(C::RgOrgao),
        rg_uf: uf(C::RgUf),
        genero: p.lista(C::Genero, Genero::de_codigo).filter(|_| vis.pessoal),
        estado_civil: p.lista(C::EstadoCivil, EstadoCivil::de_codigo).filter(|_| vis.pessoal),
        cnh_numero: tp(C::CnhNumero),
        cnh_categoria: p.lista(C::CnhCategoria, CategoriaCnh::de_codigo).filter(|_| vis.pessoal),
        nacionalidade: p.texto(C::Nacionalidade),
        nome_mae: tp(C::NomeMae),
        nome_pai: tp(C::NomePai),
        nascimento_pais: tp(C::NascimentoPais),
        nascimento_uf: uf(C::NascimentoUf),
        nascimento_cidade: tp(C::NascimentoCidade),
        nascimento_municipio: match tp(C::NascimentoMunicipio) {
            Some(c) => municipios::vista(conn, &c)?,
            None => None,
        },
    };
    let formacao = Formacao {
        escolaridade: p.lista(C::Escolaridade, Escolaridade::de_codigo),
        formacao_conclusao: p.texto(C::FormacaoConclusao),
        formacao_areas: p.areas(),
    };
    let documentos_trabalho = DocumentosTrabalho {
        pis_mascarado: tp(C::Pis).as_deref().map(mascarar_texto),
        ctps_numero: tp(C::CtpsNumero),
        ctps_serie: tp(C::CtpsSerie),
        ctps_uf: uf(C::CtpsUf),
        registro_numero: tp(C::RegistroNumero),
        registro_conselho: tp(C::RegistroConselho),
        registro_uf: uf(C::RegistroUf),
        aposentado: lg(C::Aposentado),
        seguro_desemprego: lg(C::SeguroDesemprego),
    };
    let endereco_estruturado = EnderecoEstruturado {
        cep: tp(C::Cep),
        logradouro: tp(C::Logradouro),
        endereco_numero: tp(C::EnderecoNumero),
        complemento: tp(C::Complemento),
        bairro: tp(C::Bairro),
        cidade: tp(C::Cidade),
        uf: uf(C::Uf),
    };
    let contato = ContatoExtra {
        whatsapp: tp(C::Whatsapp),
        whatsapp_mesmo_telefone: lg(C::WhatsappMesmoTelefone),
        telefone_alternativo: tp(C::TelefoneAlternativo),
    };
    let sensivel = vis.sensivel.then(|| SensivelInformado {
        cor_raca: p.texto(C::CorRaca).is_some(),
        deficiencia: [C::Pcd, C::PcdTipo, C::PcdObservacao].iter().any(|c| p.atual_nao_nulo(*c)),
    });
    let (contatos_emergencia, dependentes) = if vis.pessoal {
        (filhas::contatos(conn, pessoa_id)?, filhas::dependentes(conn, pessoa_id, hoje)?)
    } else {
        (Vec::new(), Vec::new())
    };
    Ok(PessoaPerfil {
        historico: historico(conn, pessoa_id, &cat, vis, hoje)?,
        pendencias: pendencias(conn, pessoa_id, &vistas, vis, hoje)?,
        id: p.id.clone(),
        matricula,
        matriculas,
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
        identificacao,
        formacao,
        documentos_trabalho,
        endereco_estruturado,
        contato,
        sensivel,
        contatos_emergencia,
        dependentes,
        bancario,
        situacao,
        vinculos: vistas,
        visivel: vis,
        usuario: crate::contas::usuario_da_pessoa(conn, pessoa_id)?,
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
    /// Cargo de confiança (vale para a primeira linha do cargo).
    #[serde(default)]
    pub cargo_confianca: bool,
    /// Departamento desde a admissão (opcional).
    #[serde(default)]
    pub departamento_id: Option<String>,
    /// Início das atividades, se diferente da admissão.
    #[serde(default)]
    pub inicio_atividades: Option<String>,
    #[serde(default)]
    pub primeiro_emprego: Option<bool>,
    /// Data do exame admissional (ASO).
    #[serde(default)]
    pub aso_data: Option<String>,
    #[serde(default)]
    pub sindicato_id: Option<String>,
    /// Obrigatória em CLT; opcional em Informal e Contrato.
    #[serde(default)]
    pub tipo_escala: Option<TipoEscala>,
    /// Só no plantão 12x36.
    #[serde(default)]
    pub equipe_id: Option<String>,
    /// Fora do plantão (no plantão vale o turno da equipe).
    #[serde(default)]
    pub turno: Option<Turno>,
    /// Código do empregado no sistema de folha. Era o texto `matricula` na fatia 1.
    #[serde(default)]
    pub codigo_contabilidade: Option<String>,
    /// Matrícula `#N` do vínculo (D29). Sem ela, vale a sugerida (o próximo número nunca usado),
    /// exceto no externo, em que é opcional. Só na criação; depois, só a Direção corrige.
    #[serde(default)]
    pub matricula: Option<i64>,
    /// Obrigatória no Contrato.
    #[serde(default)]
    pub especialidade: Option<String>,
    /// Salário individual (exceção, rara). Sem ele vale o salário do cargo.
    #[serde(default)]
    pub salario_individual_centavos: Option<i64>,
    /// Só o importador: vínculo de quem já saiu aceita cargo e plantão desativados (D48).
    #[serde(skip)]
    pub historico: bool,
    /// Só o importador: 12x36 sem plantão no arquivo fica "a definir" (D48).
    #[serde(skip)]
    pub plantao_a_definir: bool,
}

/// Pessoa nova com o primeiro vínculo.
#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct NovaPessoa {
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
    /// Opcional.
    #[serde(default)]
    pub motivo: Option<String>,
    /// Com `desconhecida`: último dia em que se sabe que a pessoa estava ativa (só o informado).
    #[serde(default)]
    pub ultima_informacao: Option<String>,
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
    /// Opcional (D53).
    #[serde(default)]
    pub motivo: Option<String>,
    /// Com `desconhecida`: último dia em que se sabe que a pessoa estava ativa. Só vale o que
    /// for informado; nada é deduzido das datas de início (D53).
    #[serde(default)]
    pub ultima_informacao: Option<String>,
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
                None => Err(Erro::Invalido("plantão inexistente".into())),
                Some(false) => Err(Erro::Invalido("plantão desativado".into())),
                Some(true) => Ok(cru_escala(tipo, Some(eq), None)),
            }
        }
        (TipoEscala::Plantao12x36, None) => Err(Erro::Invalido("a escala 12x36 exige o plantão".into())),
        (_, Some(_)) => Err(Erro::Invalido("só a escala 12x36 tem plantão".into())),
        (_, None) => Ok(cru_escala(tipo, None, turno)),
    }
}

/// Colunas da linha de escala, sem conferir o plantão.
fn cru_escala(tipo: TipoEscala, equipe_id: Option<&str>, turno: Option<Turno>) -> Valor {
    vec![
        Sql::Text(tipo.como_str().into()),
        equipe_id.map_or(Sql::Null, |e| Sql::Text(e.into())),
        turno.filter(|_| equipe_id.is_none()).map_or(Sql::Null, |t| Sql::Text(t.como_str().into())),
    ]
}

/// Colunas da linha de cargo, sem conferir o cargo.
fn cru_cargo(cargo_id: &str, confianca: bool) -> Valor {
    vec![Sql::Text(cargo_id.into()), Sql::Integer(i64::from(confianca))]
}

fn valor_cargo(tx: &Connection, cargo_id: &str, confianca: bool) -> Result<Valor, Erro> {
    let ativo: Option<bool> =
        tx.query_row("SELECT ativo FROM cargo WHERE id = ?1", [cargo_id], |r| r.get(0)).optional()?;
    match ativo {
        None => Err(Erro::Invalido("cargo inexistente".into())),
        Some(false) => Err(Erro::Invalido("cargo desativado".into())),
        Some(true) => Ok(cru_cargo(cargo_id, confianca)),
    }
}

fn valor_departamento(tx: &Connection, id: &str) -> Result<Valor, Erro> {
    let ativo: Option<bool> =
        tx.query_row("SELECT ativo FROM departamento WHERE id = ?1", [id], |r| r.get(0)).optional()?;
    match ativo {
        None => Err(Erro::Invalido("departamento inexistente".into())),
        Some(false) => Err(Erro::Invalido("departamento desativado".into())),
        Some(true) => Ok(vec![Sql::Text(id.into())]),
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
    let especialidade = opcional(n.especialidade.as_deref(), 120, "a especialidade")?;
    if tipo == TipoVinculo::Contrato && especialidade.is_none() {
        return Err(Erro::Invalido("o contrato exige a especialidade".into()));
    }
    let codigo_contabilidade = opcional(n.codigo_contabilidade.as_deref(), 40, "o código da contabilidade")?;
    let matricula = match n.matricula {
        Some(m) => {
            conferir_matricula_livre(tx, m)?;
            Some(m)
        }
        None if tipo == TipoVinculo::ExternoExtra => None,
        None => Some(matricula_sugerida(tx)?),
    };
    let cargo_id = n.cargo_id.as_deref().map(str::trim).filter(|c| !c.is_empty());
    if !tipo.aceita_cargo_e_escala()
        && (cargo_id.is_some() || n.tipo_escala.is_some() || n.salario_individual_centavos.is_some())
    {
        return Err(Erro::Invalido("o vínculo externo não tem cargo, escala nem salário".into()));
    }
    // Padrão do cargo: sem escala informada, o vínculo herda o regime do cargo (só na criação).
    let regime_cargo: Option<TipoEscala> = match cargo_id {
        Some(c) if tipo.aceita_cargo_e_escala() => tx
            .query_row("SELECT regime FROM cargo WHERE id = ?1", [c], |r| r.get::<_, Option<String>>(0))
            .optional()?
            .flatten()
            .and_then(|s| serde_json::from_value(serde_json::Value::String(s)).ok())
            // Plantão herdado sem equipe não trava o cadastro: fica sem escala, como antes.
            .filter(|t| *t != TipoEscala::Plantao12x36 || n.equipe_id.is_some()),
        _ => None,
    };
    // Com o plantão a definir, nem o regime do cargo entra no lugar do que o arquivo disse.
    let tipo_escala = n.tipo_escala.or(regime_cargo).filter(|_| !n.plantao_a_definir);
    // CLT, informal e contrato da mesma pessoa não coincidem no tempo (D53).
    edicao::conferir_sem_sobreposicao(
        tx,
        pessoa_id,
        None,
        tipo,
        &DatasVinculo { inicio, ..Default::default() },
    )?;
    let valor_cargo_v = cargo_id
        .map(|c| match n.historico {
            true => Ok(cru_cargo(c, n.cargo_confianca)),
            false => valor_cargo(tx, c, n.cargo_confianca),
        })
        .transpose()?;
    let departamento_informado = n.departamento_id.as_deref().map(str::trim).filter(|c| !c.is_empty());
    if departamento_informado.is_some() && !tipo.aceita_cargo_e_escala() {
        return Err(Erro::Invalido("o vínculo externo não tem departamento".into()));
    }
    // D35: sem departamento informado, o vínculo herda o departamento padrão do cargo (se ativo).
    let departamento_id: Option<String> = match (departamento_informado, cargo_id) {
        (Some(d), _) => Some(d.to_string()),
        (None, Some(c)) if tipo.aceita_cargo_e_escala() => tx
            .query_row(
                "SELECT d.id FROM cargo c JOIN departamento d ON d.id = c.departamento_padrao_id
                 WHERE c.id = ?1 AND d.ativo = 1",
                [c],
                |r| r.get(0),
            )
            .optional()?,
        _ => None,
    };
    let valor_departamento_v = departamento_id.as_deref().map(|d| valor_departamento(tx, d)).transpose()?;
    let inicio_atividades = data_opcional(n.inicio_atividades.as_deref(), "início das atividades")?;
    let aso_data = data_opcional(n.aso_data.as_deref(), "data do ASO")?;
    let sindicato_id = n.sindicato_id.as_deref().map(str::trim).filter(|c| !c.is_empty());
    if let Some(s) = sindicato_id {
        CampoVinculo::SindicatoId.normalizar(tx, Some(&ValorCampo::Texto(s.to_string())))?;
    }
    let valor_escala_v = tipo_escala
        .map(|t| match n.historico && (t == TipoEscala::Plantao12x36) == n.equipe_id.is_some() {
            true => Ok(cru_escala(t, n.equipe_id.as_deref(), n.turno)),
            false => valor_escala(tx, t, n.equipe_id.as_deref(), n.turno),
        })
        .transpose()?;
    if tipo_escala.is_none() && n.equipe_id.is_some() {
        return Err(Erro::Invalido("informe o tipo de escala do plantão".into()));
    }
    let valor_salario_v = n.salario_individual_centavos.map(valor_salario).transpose()?;

    let id = relogio::novo_id();
    let agora = relogio::agora();
    tx.execute(
        "INSERT INTO vinculo (id, pessoa_id, tipo, inicio, codigo_contabilidade, especialidade, criado_em, atualizado_em,
                              inicio_atividades, primeiro_emprego, aso_data, sindicato_id, matricula)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7, ?8, ?9, ?10, ?11, ?12)",
        params![
            id,
            pessoa_id,
            tipo.como_str(),
            inicio.map(formatar_data),
            codigo_contabilidade,
            especialidade,
            agora,
            inicio_atividades.map(formatar_data),
            n.primeiro_emprego,
            aso_data.map(formatar_data),
            sindicato_id,
            matricula
        ],
    )?;
    if let Some(m) = matricula {
        atribuir_matricula(tx, m, &id, &agora)?;
    }
    // Sem admissão (D47), as vigências começam "a confirmar"; o externo não tem nenhuma.
    if tipo.aceita_cargo_e_escala() {
        let i = inicio.unwrap_or_else(inicio_a_confirmar);
        if let Some(v) = valor_cargo_v {
            vigencias::abrir(tx, Serie::VinculoCargo, &id, i, v)?;
        }
        if let Some(v) = valor_escala_v {
            vigencias::abrir(tx, Serie::VinculoEscala, &id, i, v)?;
        }
        if let Some(v) = valor_salario_v {
            vigencias::abrir(tx, Serie::VinculoSalarioExcecao, &id, i, v)?;
        }
        if let Some(v) = valor_departamento_v {
            vigencias::abrir(tx, Serie::VinculoDepartamento, &id, i, v)?;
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
                "matricula": matricula,
                "inicio": inicio.map(formatar_data),
                "cargo_id": cargo_id,
                "cargo_confianca": n.cargo_confianca,
                "departamento_id": departamento_id,
                "inicio_atividades": inicio_atividades.map(formatar_data),
                "primeiro_emprego": n.primeiro_emprego,
                "aso_data": aso_data.map(formatar_data),
                "sindicato_id": sindicato_id,
                "tipo_escala": tipo_escala.map(TipoEscala::como_str),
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
    let id = relogio::novo_id();
    let agora = relogio::agora();
    tx.execute(
        "INSERT INTO pessoa (id, nome, nome_busca, nome_social, apelido, data_nascimento, cpf, telefone, email,
                             pix_chave, criado_em, atualizado_em)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?11)",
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
            agora
        ],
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
                "pix_chave": pix, "versao": 1,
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
        let d = Desligamento {
            data: e.data.clone(),
            desconhecida: e.desconhecida,
            motivo: e.motivo.clone(),
            ultima_informacao: e.ultima_informacao.clone(),
        };
        desligar(tx, usuario_id, &e.vinculo_id, &d, origem)?;
    }
    let vinculo_id = criar_vinculo(tx, usuario_id, pessoa_id, &r.vinculo, "readmissao", origem)?;
    Ok(Criado { id: pessoa_id.to_string(), vinculo_id })
}

/// Desliga um vínculo aberto e fecha as séries. Num vínculo desligado sem data, informar a
/// data a confirma. Devolve o id da pessoa.
pub fn desligar(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vinculo_id: &str,
    d: &Desligamento,
    origem: &str,
) -> Result<String, Erro> {
    desligar_como(tx, usuario_id, vinculo_id, d, origem)
}

fn desligar_como(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vinculo_id: &str,
    d: &Desligamento,
    origem: &str,
) -> Result<String, Erro> {
    let v = carregar_vinculo(tx, vinculo_id)?;
    let confirmando = v.datas.encerramento_desconhecido && !d.desconhecida;
    if !v.datas.aberto() && !confirmando {
        return Err(Erro::ConflitoCodigo {
            codigo: "vinculo_encerrado",
            mensagem: "este vínculo já foi encerrado".into(),
        });
    }
    let motivo = opcional(d.motivo.as_deref(), 500, "o motivo")?;
    let (encerramento, ultima, fim_exclusivo) = if d.desconhecida {
        // Última informação: só a que foi informada. Sem ela, fica sem data e as séries não têm
        // onde fechar.
        let ultima = data_opcional(d.ultima_informacao.as_deref(), "última informação")?;
        if let (Some(u), Some(i)) = (ultima, v.datas.inicio)
            && u < i
        {
            return Err(Erro::Invalido("a última informação não pode ser antes da admissão".into()));
        }
        (None, ultima, ultima.and_then(Date::next_day))
    } else {
        let Some(data) = data_opcional(d.data.as_deref(), "data do desligamento")? else {
            return Err(Erro::Invalido("informe a data do desligamento ou marque como desconhecida".into()));
        };
        if v.datas.inicio.is_some_and(|i| data < i) {
            return Err(Erro::Invalido("o desligamento não pode ser antes da admissão".into()));
        }
        (Some(data), None, data.next_day())
    };
    if fim_exclusivo.is_none() && !d.desconhecida {
        return Err(Erro::Invalido("data fora do calendário".into()));
    }
    if let Some(fim) = fim_exclusivo {
        // As linhas que tinham fechado na última informação seguem até a data confirmada.
        let fechadas_em = v.datas.ultima_informacao.filter(|_| confirmando).and_then(Date::next_day);
        for serie in [
            Serie::VinculoCargo,
            Serie::VinculoEscala,
            Serie::VinculoSalarioExcecao,
            Serie::VinculoDepartamento,
            Serie::VinculoElegibilidade,
        ] {
            if let Some(antes) = fechadas_em.filter(|a| *a < fim) {
                vigencias::estender_fim(tx, serie, vinculo_id, antes, fim)?;
            }
            vigencias::fechar_tudo(tx, serie, vinculo_id, fim)?;
        }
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
            antes: Some(json!({ "encerramento": null, "encerramento_desconhecido": confirmando })),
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

/// Registra ou avança a última data em que se sabe que um desligado sem data estava ativo
/// (`zeris pessoas importar`). Uma data mais antiga que a gravada diverge e não muda nada.
pub(crate) fn registrar_ultima_informacao(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vinculo_id: &str,
    data: Date,
    origem: &str,
) -> Result<Efeito, Erro> {
    let v = carregar_vinculo(tx, vinculo_id)?;
    if !v.datas.encerramento_desconhecido {
        return Err(Erro::Invalido(
            "ultima_informacao: só vale para desligado sem data de desligamento".into(),
        ));
    }
    if v.datas.inicio.is_some_and(|i| data < i) {
        return Err(Erro::Invalido("ultima_informacao: não pode ser antes da admissão".into()));
    }
    let antes = v.datas.ultima_informacao;
    match antes {
        Some(a) if a == data => return Ok(Efeito::Igual),
        Some(a) if a > data => return Ok(Efeito::Diverge),
        _ => {}
    }
    if data > relogio::hoje() {
        return Err(Erro::Invalido("ultima_informacao: a data não pode ser no futuro".into()));
    }
    let outro_depois: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM vinculo a JOIN vinculo b
                          ON b.pessoa_id = a.pessoa_id AND b.tipo = a.tipo AND b.id <> a.id
                         WHERE a.id = ?1 AND b.inicio > coalesce(a.inicio, '') AND b.inicio <= ?2)",
        params![vinculo_id, formatar_data(data)],
        |r| r.get(0),
    )?;
    if outro_depois {
        return Err(Erro::Invalido(
            "ultima_informacao: a pessoa tem outro vínculo deste regime começando antes desta data".into(),
        ));
    }
    let Some(fim) = data.next_day() else {
        return Err(Erro::Invalido("data fora do calendário".into()));
    };
    let fechadas_em = antes.and_then(Date::next_day);
    for serie in [
        Serie::VinculoCargo,
        Serie::VinculoEscala,
        Serie::VinculoSalarioExcecao,
        Serie::VinculoDepartamento,
        Serie::VinculoElegibilidade,
    ] {
        if let Some(de) = fechadas_em {
            vigencias::estender_fim(tx, serie, vinculo_id, de, fim)?;
        }
        vigencias::fechar_tudo(tx, serie, vinculo_id, fim)?;
    }
    tx.execute(
        "UPDATE vinculo SET ultima_informacao = ?2, versao = versao + 1, atualizado_em = ?3 WHERE id = ?1",
        params![vinculo_id, formatar_data(data), relogio::agora()],
    )?;
    auditoria::registrar(
        tx,
        Registro {
            acao: "mudanca",
            entidade: "vinculo",
            entidade_id: vinculo_id,
            usuario_id: Some(usuario_id),
            antes: Some(json!({ "ultima_informacao": antes.map(formatar_data) })),
            depois: Some(json!({ "ultima_informacao": formatar_data(data) })),
            origem,
            ..Default::default()
        },
    )?;
    Ok(Efeito::Completado)
}

/// Correção da data de admissão (ex.: cadastro rápido com a data de hoje, ajustada depois).
#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct CorrecaoAdmissao {
    /// Nova data de admissão (`AAAA-MM-DD`).
    pub inicio: String,
    pub motivo: Option<String>,
    /// Versão do vínculo que o cliente leu.
    pub versao: i64,
}

/// Corrige a admissão numa transação: as primeiras linhas de cargo, escala, salário e
/// departamento acompanham ([`vigencias::mover_inicio`]); a experiência que começava na admissão
/// antiga anda junto, com a mesma duração; os dias afetados das ocorrências são refeitos.
/// Para depois, recusa se engolir uma linha inteira ou deixar ocorrência antes da admissão.
/// Devolve o id da pessoa.
pub fn corrigir_admissao(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vinculo_id: &str,
    c: &CorrecaoAdmissao,
) -> Result<String, Erro> {
    let v = carregar_vinculo(tx, vinculo_id)?;
    if !v.tipo.aceita_cargo_e_escala() {
        return Err(Erro::Invalido("o vínculo externo não tem data de admissão".into()));
    }
    let informada = v.datas.inicio;
    let antigo = informada.unwrap_or_else(inicio_a_confirmar);
    let novo = data_obrigatoria(&c.inicio, "data de admissão")?;
    let motivo = opcional(c.motivo.as_deref(), 500, "o motivo")?;
    conferir_conflito(
        tx,
        "vinculo",
        vinculo_id,
        "inicio",
        c.versao,
        v.versao,
        &json!(informada.map(formatar_data)),
    )?;
    if novo == antigo {
        return Ok(v.pessoa_id);
    }
    let ultimo_dia = v.datas.encerramento.or(v.datas.ultima_informacao);
    if let Some(u) = ultimo_dia.filter(|u| novo > *u) {
        return Err(Erro::Invalido(format!("a admissão não pode ser depois do encerramento ({})", br(u))));
    }
    // Vínculo anterior do mesmo tipo: o novo início continua depois do fim dele.
    let anteriores: Vec<(Option<String>, Option<String>)> = tx
        .prepare_cached(
            "SELECT encerramento, ultima_informacao FROM vinculo
             WHERE pessoa_id = ?1 AND tipo = ?2 AND id <> ?3 AND (inicio IS NULL OR inicio < ?4)",
        )?
        .query_map(
            params![v.pessoa_id, v.tipo.como_str(), vinculo_id, formatar_data(informada.unwrap_or(novo))],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?
        .collect::<Result<_, _>>()?;
    for (enc, ultima) in anteriores {
        if let Some(fim) = enc.or(ultima).as_deref().and_then(|f| ler_data(f).ok())
            && novo <= fim
        {
            return Err(Erro::Invalido(format!(
                "o vínculo anterior deste tipo vai até {}; a admissão precisa ser depois",
                br(fim)
            )));
        }
    }
    if informada.is_none_or(|a| novo > a) {
        conferir_sem_ocorrencias_antes(tx, vinculo_id, novo)?;
    }
    for serie in [
        Serie::VinculoCargo,
        Serie::VinculoEscala,
        Serie::VinculoSalarioExcecao,
        Serie::VinculoDepartamento,
        Serie::VinculoElegibilidade,
    ] {
        vigencias::mover_inicio(tx, serie, vinculo_id, antigo, novo, usuario_id, motivo.as_deref())?;
    }
    mover_experiencia(tx, usuario_id, vinculo_id, informada, antigo, novo, motivo.as_deref())?;
    let versao = v.versao + 1;
    tx.execute(
        "UPDATE vinculo SET inicio = ?2, versao = ?3, atualizado_em = ?4 WHERE id = ?1",
        params![vinculo_id, formatar_data(novo), versao, relogio::agora()],
    )?;
    auditoria::registrar(
        tx,
        Registro {
            acao: "correcao",
            entidade: "vinculo",
            entidade_id: vinculo_id,
            usuario_id: Some(usuario_id),
            antes: Some(json!({ "campo": "inicio", "valor": informada.map(formatar_data) })),
            depois: Some(json!({ "campo": "inicio", "valor": formatar_data(novo), "versao": versao })),
            motivo: motivo.as_deref(),
            origem: "ui",
            ..Default::default()
        },
    )?;
    refazer_dias_derivados(tx, vinculo_id)?;
    Ok(v.pessoa_id)
}

/// A escala mudou no começo do vínculo: os dias afetados das ocorrências são refeitos.
fn refazer_dias_derivados(tx: &Transaction<'_>, vinculo_id: &str) -> Result<(), Erro> {
    tx.execute(
        "UPDATE ocorrencia SET dias_derivados_em = NULL
         WHERE vinculo_id = ?1 AND excluida_em IS NULL AND dias_manuais = 0",
        [vinculo_id],
    )?;
    ocorrencias::derivar_faltantes(tx)?;
    Ok(())
}

/// Ocorrências antes da nova admissão impedem a mudança.
fn conferir_sem_ocorrencias_antes(tx: &Transaction<'_>, vinculo_id: &str, novo: Date) -> Result<(), Erro> {
    let antes_da_admissao: Vec<(String, String)> = tx
        .prepare_cached(
            "SELECT t.nome, o.inicio FROM ocorrencia o JOIN ocorrencia_tipo t ON t.id = o.tipo_id
             WHERE o.vinculo_id = ?1 AND o.excluida_em IS NULL AND o.inicio < ?2
             ORDER BY o.inicio, o.id",
        )?
        .query_map(params![vinculo_id, formatar_data(novo)], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    if !antes_da_admissao.is_empty() {
        let mut itens: Vec<String> = antes_da_admissao
            .iter()
            .take(10)
            .map(|(t, d)| format!("{t} em {}", ler_data(d).map(br).unwrap_or_else(|_| d.clone())))
            .collect();
        if antes_da_admissao.len() > 10 {
            itens.push(format!("e mais {}", antes_da_admissao.len() - 10));
        }
        return Err(Erro::ConflitoCodigo {
            codigo: "ocorrencia_antes_da_admissao",
            mensagem: format!(
                "há ocorrências antes da nova admissão ({}); corrija ou exclua essas ocorrências antes",
                itens.join(", ")
            ),
        });
    }
    Ok(())
}

/// [HIPÓTESE] A experiência que começava na admissão antiga anda junto, com a mesma duração.
fn mover_experiencia(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vinculo_id: &str,
    informada: Option<Date>,
    antigo: Date,
    novo: Date,
    motivo: Option<&str>,
) -> Result<(), Erro> {
    let dias = (novo - antigo).whole_days();
    let desloca = format!("{dias:+} days");
    let experiencia: Option<(String, String)> = tx
        .query_row(
            "SELECT id, termino FROM vinculo_experiencia WHERE vinculo_id = ?1 AND inicio = ?2",
            params![vinculo_id, formatar_data(antigo)],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    if let Some((id, termino)) = experiencia {
        tx.execute(
            "UPDATE vinculo_experiencia SET inicio = ?2, termino = date(termino, ?3), versao = versao + 1,
                    atualizado_em = ?4 WHERE id = ?1",
            params![id, formatar_data(novo), desloca, relogio::agora()],
        )?;
        tx.execute(
            "UPDATE vinculo_experiencia_prorrogacao SET novo_termino = date(novo_termino, ?2) WHERE experiencia_id = ?1",
            params![id, desloca],
        )?;
        let novo_termino: String =
            tx.query_row("SELECT termino FROM vinculo_experiencia WHERE id = ?1", [&id], |r| r.get(0))?;
        auditoria::registrar(
            tx,
            Registro {
                acao: "correcao",
                entidade: "vinculo_experiencia",
                entidade_id: &id,
                usuario_id: Some(usuario_id),
                antes: Some(json!({ "inicio": formatar_data(antigo), "termino": termino })),
                depois: Some(
                    json!({ "inicio": formatar_data(novo), "termino": novo_termino, "evento": "admissao_corrigida" }),
                ),
                motivo,
                origem: "ui",
                ..Default::default()
            },
        )?;
    } else if informada.is_none_or(|a| novo > a) {
        let exp: Option<String> = tx
            .query_row(
                "SELECT inicio FROM vinculo_experiencia WHERE vinculo_id = ?1 AND inicio < ?2",
                params![vinculo_id, formatar_data(novo)],
                |r| r.get(0),
            )
            .optional()?;
        if exp.is_some() {
            return Err(Erro::ConflitoCodigo {
                codigo: "experiencia_antes_da_admissao",
                mensagem: "a experiência começaria antes da nova admissão; corrija a experiência antes"
                    .into(),
            });
        }
    }
    Ok(())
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
    /// Cargo e se é de confiança.
    Cargo(Option<(String, bool)>),
    Escala(Option<(TipoEscala, Option<String>, Option<Turno>)>),
    Salario(Option<i64>),
    Departamento(Option<String>),
    Elegibilidade(Option<Elegibilidade>),
}

fn valor_elegibilidade(e: Elegibilidade) -> Result<Valor, Erro> {
    let passagens = match (e.vt, e.vt_passagens_dia) {
        (false, Some(_)) => return Err(Erro::Invalido("passagens por dia só com VT".into())),
        (false, None) => None,
        (true, None) => Some(Elegibilidade::PASSAGENS_PADRAO),
        (true, Some(p)) if (1..=20).contains(&p) => Some(p),
        (true, Some(_)) => return Err(Erro::Invalido("passagens por dia: de 1 a 20".into())),
    };
    Ok(vec![
        Sql::Integer(e.va.into()),
        Sql::Integer(e.vt.into()),
        passagens.map(Sql::Integer).unwrap_or(Sql::Null),
        Sql::Integer(e.adiantamento.into()),
    ])
}

/// A série e o valor já validado de um [`ValorVinculo`].
fn serie_e_valor(tx: &Transaction<'_>, valor: ValorVinculo) -> Result<(Serie, Option<Valor>), Erro> {
    Ok(match valor {
        ValorVinculo::Cargo(c) => {
            (Serie::VinculoCargo, c.map(|(c, conf)| valor_cargo(tx, &c, conf)).transpose()?)
        }
        ValorVinculo::Departamento(d) => {
            (Serie::VinculoDepartamento, d.map(|d| valor_departamento(tx, &d)).transpose()?)
        }
        ValorVinculo::Escala(e) => {
            (Serie::VinculoEscala, e.map(|(t, eq, tu)| valor_escala(tx, t, eq.as_deref(), tu)).transpose()?)
        }
        ValorVinculo::Salario(s) => (Serie::VinculoSalarioExcecao, s.map(valor_salario).transpose()?),
        ValorVinculo::Elegibilidade(e) => {
            (Serie::VinculoElegibilidade, e.map(valor_elegibilidade).transpose()?)
        }
    })
}

/// Altera cargo, escala, salário individual ou departamento de um vínculo. Devolve o id da pessoa.
pub fn alterar_serie_vinculo(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vinculo_id: &str,
    valor: ValorVinculo,
    como: ComoAlterar<'_>,
) -> Result<String, Erro> {
    let v = carregar_vinculo(tx, vinculo_id)?;
    let (serie, valor) = serie_e_valor(tx, valor)?;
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

/// Período retroativo: de `inicio` a `fim` (último dia, inclusive; ausente = até hoje).
#[derive(Debug, Clone, Copy)]
pub struct ComoPeriodo<'a> {
    pub inicio: &'a str,
    pub fim: Option<&'a str>,
    pub motivo: Option<&'a str>,
    pub versao_vista: Option<&'a str>,
}

/// "Pinta" um período da série de um vínculo com um valor (correção de um fato antigo): corta o
/// que se sobrepõe, mantém o que valia depois do fim e funde com vizinhos iguais. Devolve o id
/// da pessoa.
pub fn alterar_periodo_vinculo(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vinculo_id: &str,
    valor: ValorVinculo,
    como: ComoPeriodo<'_>,
) -> Result<String, Erro> {
    let v = carregar_vinculo(tx, vinculo_id)?;
    let (serie, valor) = serie_e_valor(tx, valor)?;
    let inicio = data_obrigatoria(como.inicio, "início")?;
    // O corpo traz o último dia; a vigência é meio-aberta.
    let fim = como
        .fim
        .map(|f| {
            let ultimo = data_obrigatoria(f, "fim")?;
            if ultimo < inicio {
                return Err(Erro::Invalido("o fim do período não pode ser antes do início".into()));
            }
            ultimo.next_day().ok_or_else(|| Erro::Invalido("fim fora do calendário".into()))
        })
        .transpose()?;
    let limite = v.limite(serie)?;
    vigencias::alterar(
        tx,
        Pedido {
            serie,
            dono_id: vinculo_id,
            alteracao: Alteracao::Periodo { inicio, fim, valor },
            limite,
            motivo: como.motivo,
            versao_vista: como.versao_vista,
            usuario_id,
            origem: "ui",
        },
    )?;
    // A escala mudou no passado: os dias afetados das ocorrências são refeitos.
    if serie == Serie::VinculoEscala {
        tx.execute(
            "UPDATE ocorrencia SET dias_derivados_em = NULL
             WHERE vinculo_id = ?1 AND excluida_em IS NULL AND dias_manuais = 0",
            [vinculo_id],
        )?;
        ocorrencias::derivar_faltantes(tx)?;
    }
    Ok(v.pessoa_id)
}

/// Ajuste de uma linha: mover o início ou remover (um dos dois).
#[derive(Debug, Clone, Copy, Default)]
pub struct Ajuste<'a> {
    pub inicio: Option<&'a str>,
    /// Novo fim (exclusivo) da linha.
    pub fim: Option<&'a str>,
    /// Deixar a linha em aberto.
    pub aberta: bool,
    /// Novo valor da linha (séries do vínculo).
    pub valor: Option<&'a ValorLinha>,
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
    let Ajuste { inicio, fim, aberta, valor, remover, motivo, versao_vista } = a;
    if fim.is_some() || aberta || valor.is_some() {
        if remover {
            return Err(Erro::Invalido("editar a linha e removê-la são pedidos diferentes".into()));
        }
        return edicao::editar_linha(
            tx,
            usuario_id,
            serie,
            linha_id,
            EdicaoLinha { inicio, fim, aberta, valor, motivo, versao_vista },
        );
    }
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
        Serie::VinculoCargo
        | Serie::VinculoEscala
        | Serie::VinculoSalarioExcecao
        | Serie::VinculoDepartamento
        | Serie::VinculoElegibilidade => carregar_vinculo(tx, &dono)?.limite(serie)?,
        Serie::CargoSalario | Serie::EquipeAncora | Serie::EquipeLider => Limite::Livre,
    };
    vigencias::alterar(
        tx,
        Pedido { serie, dono_id: &dono, alteracao, limite, motivo, versao_vista, usuario_id, origem: "ui" },
    )?;
    Ok(dono)
}

/// Exclui uma linha da série; `lacuna` diz o que fazer com o espaço. Devolve o dono da série.
pub fn excluir_linha_serie(
    tx: &Transaction<'_>,
    usuario_id: &str,
    serie: Serie,
    linha_id: &str,
    lacuna: Lacuna,
    motivo: Option<&str>,
    versao_vista: Option<&str>,
) -> Result<String, Erro> {
    edicao::excluir_linha(tx, usuario_id, serie, linha_id, lacuna, motivo, versao_vista)
}

/// Troca a lista de linhas de uma série do vínculo (só o resultado é validado).
pub fn substituir_serie_vinculo(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vinculo_id: &str,
    serie: Serie,
    s: &SubstituicaoSerie,
) -> Result<String, Erro> {
    edicao::substituir_serie(tx, usuario_id, vinculo_id, serie, s)
}

/// Exclui um vínculo sem uso. Devolve a pessoa.
pub fn excluir_vinculo(tx: &Transaction<'_>, usuario_id: &str, vinculo_id: &str) -> Result<String, Erro> {
    edicao::excluir_vinculo(tx, usuario_id, vinculo_id)
}

/// Pessoa dona de um vínculo.
/// Admissão e fim exclusivo do vínculo (dia seguinte ao último dia), se houver.
pub(crate) fn periodo_do_vinculo(
    conn: &Connection,
    vinculo_id: &str,
) -> Result<(Option<Date>, Option<Date>), Erro> {
    let v = carregar_vinculo(conn, vinculo_id)?;
    Ok((v.datas.inicio, v.datas.fim_exclusivo()))
}

pub fn pessoa_do_vinculo(conn: &Connection, vinculo_id: &str) -> Result<String, Erro> {
    conn.query_row("SELECT pessoa_id FROM vinculo WHERE id = ?1", [vinculo_id], |r| r.get(0))
        .optional()?
        .ok_or(Erro::NaoEncontrado)
}

// =============================================================================================
// Escrita: campos sem vigência (classe A), com conflito por campo
// =============================================================================================

/// Valor de um campo numa alteração: texto, sim/não, número ou lista de textos. `null` apaga.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, utoipa::ToSchema)]
#[serde(untagged)]
pub enum ValorCampo {
    Logico(bool),
    Inteiro(i64),
    Texto(String),
    Lista(Vec<String>),
}

/// Rótulo de um código de lista (`None` = fora da lista).
type RotuloDe = fn(&str) -> Option<&'static str>;

/// Como validar e mostrar um campo.
#[derive(Clone, Copy)]
enum TipoCampo {
    Texto(usize),
    Nome,
    Data,
    Logico,
    Cpf,
    Pis,
    /// Só dígitos, até N.
    Digitos(usize),
    Cep,
    Email,
    Uf,
    Lista(RotuloDe),
    /// Lista de textos livres (áreas de formação), guardada em JSON.
    Areas,
}

macro_rules! campos_pessoa {
    ($($var:ident = $nome:tt, $col:literal, $classe:ident, $tipo:expr;)+) => {
        /// Campos da pessoa editáveis um a um (classe A: sem vigência, conflito por campo).
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, utoipa::ToSchema)]
        pub enum CampoPessoa {
            $(#[serde(rename = $nome)] $var),+
        }

        impl CampoPessoa {
            pub const TODOS: &'static [CampoPessoa] = &[$(CampoPessoa::$var),+];

            pub fn como_str(self) -> &'static str {
                match self { $(CampoPessoa::$var => $nome),+ }
            }

            fn coluna(self) -> &'static str {
                match self { $(CampoPessoa::$var => $col),+ }
            }

            pub fn classe(self) -> ClasseSensibilidade {
                match self { $(CampoPessoa::$var => ClasseSensibilidade::$classe),+ }
            }

            fn tipo(self) -> TipoCampo {
                match self { $(CampoPessoa::$var => $tipo),+ }
            }
        }
    };
}

campos_pessoa! {
    Nome = "nome", "nome", Geral, TipoCampo::Nome;
    NomeSocial = "nome_social", "nome_social", Geral, TipoCampo::Texto(120);
    Apelido = "apelido", "apelido", Geral, TipoCampo::Texto(60);
    Telefone = "telefone", "telefone", Geral, TipoCampo::Texto(40);
    Email = "email", "email", Pessoal, TipoCampo::Email;
    Endereco = "endereco", "endereco", Pessoal, TipoCampo::Texto(300);
    Rg = "rg", "rg", Pessoal, TipoCampo::Texto(30);
    Nascimento = "nascimento", "data_nascimento", Pessoal, TipoCampo::Data;
    Observacao = "observacao", "observacao", Pessoal, TipoCampo::Texto(2000);
    Cpf = "cpf", "cpf", Pessoal, TipoCampo::Cpf;
    Banco = "banco", "banco", Bancario, TipoCampo::Texto(120);
    Agencia = "agencia", "agencia", Bancario, TipoCampo::Texto(20);
    Conta = "conta", "conta", Bancario, TipoCampo::Texto(30);
    PixChave = "pix_chave", "pix_chave", Bancario, TipoCampo::Texto(120);
    ContaSituacao = "conta_situacao", "conta_situacao", Bancario, TipoCampo::Texto(120);
    RgOrgao = "rg_orgao", "rg_orgao", Pessoal, TipoCampo::Texto(30);
    RgUf = "rg_uf", "rg_uf", Pessoal, TipoCampo::Uf;
    Genero = "genero", "genero", Pessoal, TipoCampo::Lista(|s| Genero::de_codigo(s).map(Genero::rotulo));
    EstadoCivil = "estado_civil", "estado_civil", Pessoal,
        TipoCampo::Lista(|s| EstadoCivil::de_codigo(s).map(EstadoCivil::rotulo));
    CnhNumero = "cnh_numero", "cnh_numero", Pessoal, TipoCampo::Digitos(11);
    CnhCategoria = "cnh_categoria", "cnh_categoria", Pessoal,
        TipoCampo::Lista(|s| CategoriaCnh::de_codigo(s).map(CategoriaCnh::rotulo));
    Nacionalidade = "nacionalidade", "nacionalidade", Geral, TipoCampo::Texto(60);
    CorRaca = "cor_raca", "cor_raca", Sensivel, TipoCampo::Lista(|s| CorRaca::de_codigo(s).map(CorRaca::rotulo));
    NomeMae = "nome_mae", "nome_mae", Pessoal, TipoCampo::Texto(120);
    NomePai = "nome_pai", "nome_pai", Pessoal, TipoCampo::Texto(120);
    NascimentoPais = "nascimento_pais", "nascimento_pais", Pessoal, TipoCampo::Texto(60);
    NascimentoUf = "nascimento_uf", "nascimento_uf", Pessoal, TipoCampo::Uf;
    NascimentoCidade = "nascimento_cidade", "nascimento_cidade", Pessoal, TipoCampo::Texto(80);
    NascimentoMunicipio = "nascimento_municipio_ibge", "municipio_nascimento_ibge", Pessoal, TipoCampo::Digitos(7);
    Escolaridade = "escolaridade", "escolaridade", Geral,
        TipoCampo::Lista(|s| Escolaridade::de_codigo(s).map(Escolaridade::rotulo));
    FormacaoConclusao = "formacao_conclusao", "formacao_conclusao", Geral, TipoCampo::Data;
    FormacaoAreas = "formacao_areas", "formacao_areas", Geral, TipoCampo::Areas;
    Pcd = "pcd", "pcd", Sensivel, TipoCampo::Logico;
    PcdTipo = "pcd_tipo", "pcd_tipo", Sensivel, TipoCampo::Texto(120);
    PcdObservacao = "pcd_observacao", "pcd_observacao", Sensivel, TipoCampo::Texto(500);
    Pis = "pis", "pis", Pessoal, TipoCampo::Pis;
    CtpsNumero = "ctps_numero", "ctps_numero", Pessoal, TipoCampo::Texto(20);
    CtpsSerie = "ctps_serie", "ctps_serie", Pessoal, TipoCampo::Texto(10);
    CtpsUf = "ctps_uf", "ctps_uf", Pessoal, TipoCampo::Uf;
    RegistroNumero = "registro_numero", "registro_numero", Pessoal, TipoCampo::Texto(30);
    RegistroConselho = "registro_conselho", "registro_conselho", Pessoal, TipoCampo::Texto(30);
    RegistroUf = "registro_uf", "registro_uf", Pessoal, TipoCampo::Uf;
    Aposentado = "aposentado", "aposentado", Pessoal, TipoCampo::Logico;
    SeguroDesemprego = "seguro_desemprego", "seguro_desemprego", Pessoal, TipoCampo::Logico;
    Cep = "cep", "cep", Pessoal, TipoCampo::Cep;
    Logradouro = "logradouro", "logradouro", Pessoal, TipoCampo::Texto(120);
    EnderecoNumero = "endereco_numero", "endereco_numero", Pessoal, TipoCampo::Texto(20);
    Complemento = "complemento", "complemento", Pessoal, TipoCampo::Texto(80);
    Bairro = "bairro", "bairro", Pessoal, TipoCampo::Texto(80);
    Cidade = "cidade", "cidade", Pessoal, TipoCampo::Texto(80);
    Uf = "uf", "uf", Pessoal, TipoCampo::Uf;
    Whatsapp = "whatsapp", "whatsapp", Pessoal, TipoCampo::Texto(40);
    WhatsappMesmoTelefone = "whatsapp_mesmo_telefone", "whatsapp_mesmo_telefone", Pessoal, TipoCampo::Logico;
    TelefoneAlternativo = "telefone_alternativo", "telefone_alternativo", Pessoal, TipoCampo::Texto(40);
    TipoConta = "tipo_conta", "tipo_conta", Bancario,
        TipoCampo::Lista(|s| TipoConta::de_codigo(s).map(TipoConta::rotulo));
    PixTipo = "pix_tipo", "pix_tipo", Bancario,
        TipoCampo::Lista(|s| TipoChavePix::de_codigo(s).map(TipoChavePix::rotulo));
}

impl CampoPessoa {
    pub fn de_str(s: &str) -> Option<Self> {
        Self::TODOS.iter().copied().find(|c| c.como_str() == s)
    }

    fn atual(self, p: &PessoaBd) -> Sql {
        p.valores.get(&self).cloned().unwrap_or(Sql::Null)
    }

    /// Valida e normaliza o valor novo para gravar.
    fn normalizar(self, valor: Option<&ValorCampo>) -> Result<Sql, Erro> {
        normalizar_valor(self.como_str(), self.tipo(), valor)
    }
}

fn texto_ou_nada(v: Option<Sql>) -> Sql {
    v.unwrap_or(Sql::Null)
}

fn sql_texto(v: Option<String>) -> Sql {
    v.map_or(Sql::Null, Sql::Text)
}

/// Validação comum a campos de pessoa e de vínculo.
fn normalizar_valor(nome: &str, tipo: TipoCampo, valor: Option<&ValorCampo>) -> Result<Sql, Erro> {
    let rotulo = nome.replace('_', " ");
    let texto: Option<&str> = match (valor, tipo) {
        (None, _) => None,
        (Some(ValorCampo::Texto(t)), _) => Some(t.as_str()),
        (Some(_), TipoCampo::Logico | TipoCampo::Areas) => None,
        (Some(_), _) => return Err(Erro::Invalido(format!("{rotulo}: envie um texto"))),
    };
    let limpo = texto.map(str::trim).filter(|t| !t.is_empty());
    Ok(match tipo {
        TipoCampo::Texto(max) => sql_texto(opcional(texto, max, &format!("o campo {rotulo}"))?),
        TipoCampo::Nome => Sql::Text(auth::validar_nome(texto.unwrap_or(""))?),
        TipoCampo::Data => sql_texto(data_opcional(texto, &rotulo)?.map(formatar_data)),
        TipoCampo::Logico => match valor {
            None => Sql::Null,
            Some(ValorCampo::Logico(b)) => Sql::Integer(i64::from(*b)),
            Some(_) => return Err(Erro::Invalido(format!("{rotulo}: envie sim ou não (true/false)"))),
        },
        TipoCampo::Cpf => sql_texto(cpf_opcional(texto)?.map(|c| c.digitos().to_string())),
        TipoCampo::Pis => texto_ou_nada(
            limpo
                .map(|t| Pis::ler(t).map(|p| Sql::Text(p.digitos().to_string())))
                .transpose()
                .map_err(|e| Erro::Invalido(e.to_string()))?,
        ),
        TipoCampo::Digitos(max) => match limpo {
            None => Sql::Null,
            Some(t) if t.len() <= max && t.bytes().all(|b| b.is_ascii_digit()) => Sql::Text(t.to_string()),
            Some(_) => return Err(Erro::Invalido(format!("{rotulo}: só dígitos, até {max}"))),
        },
        TipoCampo::Cep => match limpo {
            None => Sql::Null,
            Some(t) => {
                let d: String = t.chars().filter(|c| !matches!(c, '-' | '.' | ' ')).collect();
                if d.len() != 8 || !d.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(Erro::Invalido("CEP inválido (8 dígitos)".into()));
                }
                Sql::Text(d)
            }
        },
        TipoCampo::Email => {
            let e = opcional(texto, 120, "o e-mail")?;
            if e.as_deref().is_some_and(|e| !e.contains('@')) {
                return Err(Erro::Invalido("e-mail inválido".into()));
            }
            sql_texto(e)
        }
        TipoCampo::Uf => match limpo {
            None => Sql::Null,
            Some(t) => {
                let u = t.to_uppercase();
                if Uf::de_codigo(&u).is_none() {
                    return Err(Erro::Invalido(format!("{rotulo}: UF desconhecida")));
                }
                Sql::Text(u)
            }
        },
        TipoCampo::Lista(rotulo_de) => match limpo {
            None => Sql::Null,
            Some(t) if rotulo_de(t).is_some() => Sql::Text(t.to_string()),
            Some(_) => return Err(Erro::Invalido(format!("{rotulo}: valor fora da lista"))),
        },
        TipoCampo::Areas => match valor {
            None => Sql::Null,
            Some(ValorCampo::Lista(xs)) => {
                let itens: Vec<String> =
                    xs.iter().map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
                if itens.len() > 20 || itens.iter().any(|x| x.chars().count() > 80) {
                    return Err(Erro::Invalido("até 20 áreas, de até 80 caracteres cada".into()));
                }
                if itens.is_empty() { Sql::Null } else { Sql::Text(json!(itens).to_string()) }
            }
            Some(ValorCampo::Texto(t)) if t.trim().is_empty() => Sql::Null,
            Some(_) => return Err(Erro::Invalido(format!("{rotulo}: envie uma lista de textos"))),
        },
    })
}

/// Valor gravado em JSON para a auditoria (sim/não como booleano, lista como array).
fn json_valor(tipo: TipoCampo, v: &Sql) -> Value {
    match (tipo, v) {
        (_, Sql::Null) => Value::Null,
        (TipoCampo::Logico, Sql::Integer(i)) => json!(*i != 0),
        (_, Sql::Integer(i)) => json!(i),
        (TipoCampo::Areas, Sql::Text(t)) => serde_json::from_str(t).unwrap_or(Value::Null),
        (_, Sql::Text(t)) => json!(t),
        _ => Value::Null,
    }
}

fn tipo_do_campo(campo: &str) -> Option<TipoCampo> {
    CampoPessoa::de_str(campo)
        .map(CampoPessoa::tipo)
        .or_else(|| CampoVinculo::de_str(campo).map(CampoVinculo::tipo))
}

/// Valor de um campo para mostrar no histórico ou no conflito: CPF, PIS e bancário
/// mascarados, dado sensível nunca aparece.
pub(crate) fn mostrar_campo(campo: &str, valor: &Value) -> Option<String> {
    if valor.is_null() {
        return None;
    }
    if classe_do_campo(campo) == ClasseSensibilidade::Sensivel {
        return Some("(dado sensível)".into());
    }
    let tipo = tipo_do_campo(campo);
    Some(match valor {
        Value::Bool(b) => (if *b { "Sim" } else { "Não" }).to_string(),
        Value::Array(xs) => xs.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "),
        Value::Number(n) => match campo {
            "matricula" => format!("#{n}"),
            "contribuicao_valor_centavos" => Centavos(n.as_i64().unwrap_or(0)).to_string(),
            "contribuicao_percentual" => {
                let p = n.as_i64().unwrap_or(0);
                format!("{},{:02}%", p / 100, p % 100)
            }
            _ => n.to_string(),
        },
        Value::String(v) => match (campo, tipo) {
            ("cpf", _) => mascarar(v),
            ("pis" | "agencia" | "conta" | "pix_chave", _) => mascarar_texto(v),
            (_, Some(TipoCampo::Data)) => ler_data(v).map(br).unwrap_or_else(|_| v.clone()),
            (_, Some(TipoCampo::Lista(rotulo_de))) => rotulo_de(v).unwrap_or(v).to_string(),
            _ => v.clone(),
        },
        Value::Object(_) => return None,
        Value::Null => return None,
    })
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct AlteracaoCampo {
    pub campo: CampoPessoa,
    /// `null` ou vazio apaga (exceto o nome). Sim/não: `true`/`false`; áreas de formação: lista.
    #[serde(default)]
    pub valor: Option<ValorCampo>,
    /// Versão da pessoa que o cliente leu.
    pub versao: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct NovaVersao {
    pub versao: i64,
}

/// Recusa a gravação se outra pessoa alterou **este** campo depois da versão lida.
fn conferir_conflito(
    tx: &Transaction<'_>,
    entidade: &str,
    id: &str,
    campo: &str,
    versao_vista: i64,
    versao_atual: i64,
    valor_atual: &Value,
) -> Result<(), Erro> {
    if versao_vista > versao_atual || versao_vista < 1 {
        return Err(Erro::Invalido("versão inválida".into()));
    }
    if versao_vista == versao_atual {
        return Ok(());
    }
    let ultima: Option<(String, Option<String>)> = tx
        .query_row(
            "SELECT a.ocorrido_em, u.nome FROM auditoria a LEFT JOIN usuario u ON u.id = a.usuario_id
             WHERE a.entidade = ?1 AND a.entidade_id = ?2
               AND json_extract(a.depois, '$.campo') = ?3 AND json_extract(a.depois, '$.versao') > ?4
             ORDER BY a.seq DESC LIMIT 1",
            params![entidade, id, campo, versao_vista],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    match ultima {
        None => Ok(()),
        Some((alterado_em, alterado_por)) => Err(Erro::ConflitoCampo(Box::new(ConflitoCampo {
            erro: "conflito_campo".into(),
            mensagem: format!(
                "este campo foi alterado por {} enquanto você editava",
                alterado_por.as_deref().unwrap_or("outra pessoa")
            ),
            campo: campo.into(),
            valor_atual: mostrar_campo(campo, valor_atual),
            alterado_por,
            alterado_em: Some(alterado_em),
            versao: versao_atual,
        }))),
    }
}

fn conferir_pis_livre(conn: &Connection, pis: &str, exceto: &str) -> Result<(), Erro> {
    let dono: Option<String> =
        conn.query_row("SELECT id FROM pessoa WHERE pis = ?1", [pis], |r| r.get(0)).optional()?;
    match dono {
        Some(id) if id != exceto => Err(Erro::ConflitoCodigo {
            codigo: "pis_em_uso",
            mensagem: "já existe uma pessoa com este PIS/PASEP".into(),
        }),
        _ => Ok(()),
    }
}

pub fn alterar_campo(
    tx: &Transaction<'_>,
    usuario_id: &str,
    pessoa_id: &str,
    a: &AlteracaoCampo,
) -> Result<NovaVersao, Erro> {
    let p = carregar_pessoa(tx, pessoa_id)?;
    let campo = a.campo;
    let novo = campo.normalizar(a.valor.as_ref())?;
    let atual = campo.atual(&p);
    let atual_json = json_valor(campo.tipo(), &atual);
    conferir_conflito(tx, "pessoa", pessoa_id, campo.como_str(), a.versao, p.versao, &atual_json)?;
    if atual == novo {
        return Ok(NovaVersao { versao: p.versao });
    }
    match (campo, &novo) {
        (CampoPessoa::Cpf, Sql::Text(c)) => {
            conferir_cpf_livre(tx, &Cpf::ler(c).map_err(|e| Erro::Invalido(e.to_string()))?, Some(pessoa_id))?
        }
        (CampoPessoa::Pis, Sql::Text(c)) => conferir_pis_livre(tx, c, pessoa_id)?,
        (CampoPessoa::NascimentoMunicipio, Sql::Text(c)) => {
            municipios::conferir(tx, c, p.texto(CampoPessoa::NascimentoUf).as_deref())?
        }
        _ => {}
    }
    let versao = p.versao + 1;
    tx.execute(
        &format!("UPDATE pessoa SET {} = ?2, versao = ?3, atualizado_em = ?4 WHERE id = ?1", campo.coluna()),
        params![pessoa_id, novo, versao, relogio::agora()],
    )?;
    // Trocou a UF de nascimento: o município de outra UF deixa de valer (o texto livre fica).
    if let (CampoPessoa::NascimentoUf, Some(m)) = (campo, p.texto(CampoPessoa::NascimentoMunicipio)) {
        let outra_uf = match &novo {
            Sql::Text(uf) => municipios::vista(tx, &m)?.is_none_or(|v| v.uf.codigo() != uf),
            _ => false,
        };
        if outra_uf {
            tx.execute("UPDATE pessoa SET municipio_nascimento_ibge = NULL WHERE id = ?1", [pessoa_id])?;
            auditoria::registrar(
                tx,
                Registro {
                    acao: "mudanca",
                    entidade: "pessoa",
                    entidade_id: pessoa_id,
                    usuario_id: Some(usuario_id),
                    antes: Some(json!({ "campo": "nascimento_municipio_ibge", "valor": m })),
                    depois: Some(
                        json!({ "campo": "nascimento_municipio_ibge", "valor": null, "versao": versao }),
                    ),
                    motivo: Some("a UF de nascimento mudou"),
                    origem: "ui",
                    ..Default::default()
                },
            )?;
        }
    }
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
            antes: Some(json!({ "campo": campo.como_str(), "valor": atual_json })),
            depois: Some(
                json!({ "campo": campo.como_str(), "valor": json_valor(campo.tipo(), &novo), "versao": versao }),
            ),
            origem: "ui",
            ..Default::default()
        },
    )?;
    Ok(NovaVersao { versao })
}

/// Correção da matrícula do vínculo pela Direção, com motivo (D29). O número antigo não volta
/// a ser usado.
#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct CorrecaoMatricula {
    pub matricula: i64,
    pub motivo: String,
    /// Versão do vínculo que o cliente leu.
    pub versao: i64,
}

/// Devolve o id da pessoa.
pub fn corrigir_matricula(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vinculo_id: &str,
    c: &CorrecaoMatricula,
) -> Result<String, Erro> {
    let v = carregar_vinculo(tx, vinculo_id)?;
    let motivo = opcional(Some(&c.motivo), 500, "o motivo")?
        .ok_or_else(|| Erro::Invalido("a correção da matrícula exige motivo".into()))?;
    conferir_conflito(tx, "vinculo", vinculo_id, "matricula", c.versao, v.versao, &json!(v.matricula))?;
    if Some(c.matricula) == v.matricula {
        return Ok(v.pessoa_id);
    }
    conferir_matricula_livre(tx, c.matricula)?;
    let agora = relogio::agora();
    // Correção: o número anterior nunca foi válido e fica livre para outro vínculo.
    tx.execute(
        "INSERT INTO matricula_liberacao (atribuicao_seq, liberada_em)
         SELECT seq, ?2 FROM matricula_em_uso WHERE vinculo_id = ?1",
        params![vinculo_id, agora],
    )?;
    atribuir_matricula(tx, c.matricula, vinculo_id, &agora)?;
    let versao = v.versao + 1;
    tx.execute(
        "UPDATE vinculo SET matricula = ?2, versao = ?3, atualizado_em = ?4 WHERE id = ?1",
        params![vinculo_id, c.matricula, versao, agora],
    )?;
    auditoria::registrar(
        tx,
        Registro {
            acao: "correcao",
            entidade: "vinculo",
            entidade_id: vinculo_id,
            usuario_id: Some(usuario_id),
            antes: Some(json!({ "campo": "matricula", "valor": v.matricula })),
            depois: Some(
                json!({ "evento": "campo", "campo": "matricula", "valor": c.matricula, "versao": versao }),
            ),
            motivo: Some(&motivo),
            origem: "ui",
            ..Default::default()
        },
    )?;
    Ok(v.pessoa_id)
}

// =============================================================================================
// Escrita: campos do vínculo sem vigência, com conflito por campo
// =============================================================================================

macro_rules! campos_vinculo {
    ($($var:ident = $nome:tt, $classe:ident, $tipo:expr;)+) => {
        /// Campos do vínculo editáveis um a um (sem vigência).
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, utoipa::ToSchema)]
        pub enum CampoVinculo {
            $(#[serde(rename = $nome)] $var),+
        }

        impl CampoVinculo {
            pub const TODOS: &'static [CampoVinculo] = &[$(CampoVinculo::$var),+];

            pub fn como_str(self) -> &'static str {
                match self { $(CampoVinculo::$var => $nome),+ }
            }

            pub fn classe(self) -> ClasseSensibilidade {
                match self { $(CampoVinculo::$var => ClasseSensibilidade::$classe),+ }
            }

            fn tipo(self) -> TipoCampo {
                match self { $(CampoVinculo::$var => $tipo),+ }
            }
        }
    };
}

campos_vinculo! {
    CodigoContabilidade = "codigo_contabilidade", Geral, TipoCampo::Texto(40);
    Especialidade = "especialidade", Geral, TipoCampo::Texto(120);
    InicioAtividades = "inicio_atividades", Geral, TipoCampo::Data;
    PrimeiroEmprego = "primeiro_emprego", Geral, TipoCampo::Logico;
    AsoData = "aso_data", Geral, TipoCampo::Data;
    SindicatoId = "sindicato_id", Pessoal, TipoCampo::Texto(64);
    ContribuicaoSituacao = "contribuicao_situacao", Pessoal,
        TipoCampo::Lista(|s| SituacaoContribuicao::de_codigo(s).map(SituacaoContribuicao::rotulo));
    ContribuicaoValorCentavos = "contribuicao_valor_centavos", Pessoal, TipoCampo::Texto(0);
    ContribuicaoPercentual = "contribuicao_percentual", Pessoal, TipoCampo::Texto(0);
    ContribuicaoObservacao = "contribuicao_observacao", Pessoal, TipoCampo::Texto(500);
}

impl CampoVinculo {
    pub fn de_str(s: &str) -> Option<Self> {
        Self::TODOS.iter().copied().find(|c| c.como_str() == s)
    }

    fn normalizar(self, tx: &Connection, valor: Option<&ValorCampo>) -> Result<Sql, Erro> {
        match self {
            CampoVinculo::ContribuicaoValorCentavos | CampoVinculo::ContribuicaoPercentual => {
                let max = if self == CampoVinculo::ContribuicaoPercentual { 10_000 } else { i64::MAX };
                match valor {
                    None => Ok(Sql::Null),
                    Some(ValorCampo::Inteiro(n)) if (0..=max).contains(n) => Ok(Sql::Integer(*n)),
                    Some(_) => Err(Erro::Invalido(format!(
                        "{}: envie um número inteiro de 0 a {max}",
                        self.como_str().replace('_', " ")
                    ))),
                }
            }
            CampoVinculo::SindicatoId => {
                let v = normalizar_valor(self.como_str(), self.tipo(), valor)?;
                if let Sql::Text(id) = &v {
                    let ativo: Option<bool> = tx
                        .query_row("SELECT ativo FROM sindicato WHERE id = ?1", [id], |r| r.get(0))
                        .optional()?;
                    match ativo {
                        None => return Err(Erro::Invalido("sindicato inexistente".into())),
                        Some(false) => return Err(Erro::Invalido("sindicato desativado".into())),
                        Some(true) => {}
                    }
                }
                Ok(v)
            }
            CampoVinculo::ContribuicaoSituacao => {
                match normalizar_valor(self.como_str(), self.tipo(), valor)? {
                    Sql::Null => Ok(Sql::Text("nao_informado".into())),
                    v => Ok(v),
                }
            }
            _ => normalizar_valor(self.como_str(), self.tipo(), valor),
        }
    }

    fn tipo_json(self) -> TipoCampo {
        match self {
            CampoVinculo::ContribuicaoValorCentavos | CampoVinculo::ContribuicaoPercentual => {
                TipoCampo::Texto(0)
            }
            outro => outro.tipo(),
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, utoipa::ToSchema)]
pub struct AlteracaoCampoVinculo {
    /// Um campo da ficha do vínculo (com `valor`). Sem `campo`, vale a edição de tipo e datas.
    #[serde(default)]
    pub campo: Option<CampoVinculo>,
    /// `null` apaga. Sim/não: `true`/`false`; valor e percentual: inteiros.
    #[serde(default)]
    pub valor: Option<ValorCampo>,
    /// `versao` do vínculo lida no perfil.
    pub versao: i64,
    /// Novo tipo do vínculo (D53). Para externo, apaga as linhas de cargo, escala etc.
    #[serde(default)]
    pub tipo: Option<TipoVinculo>,
    /// Novas datas (bloco inteiro: admissão, encerramento, desconhecido, última informação, motivo).
    #[serde(default)]
    pub datas: Option<DatasEditadas>,
    /// Ao deixar de ser externo: a matrícula (senão, a próxima livre).
    #[serde(default)]
    pub matricula: Option<i64>,
    /// Motivo da correção, para a auditoria.
    #[serde(default)]
    pub motivo: Option<String>,
    /// Aceita apagar o que a mudança apaga (a resposta 409 `confirmar_apagar` lista o que é).
    #[serde(default)]
    pub confirmar: bool,
}

/// Altera um campo do vínculo. Devolve o id da pessoa.
pub fn alterar_campo_vinculo(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vinculo_id: &str,
    a: &AlteracaoCampoVinculo,
) -> Result<String, Erro> {
    let Some(campo) = a.campo else {
        return edicao::editar_vinculo(tx, usuario_id, vinculo_id, a);
    };
    if a.tipo.is_some() || a.datas.is_some() || a.matricula.is_some() {
        return Err(Erro::Invalido("informe um campo ou o tipo e as datas, não os dois".into()));
    }
    let v = carregar_vinculo(tx, vinculo_id)?;
    let novo = campo.normalizar(tx, a.valor.as_ref())?;
    if campo == CampoVinculo::Especialidade && v.tipo == TipoVinculo::Contrato && novo == Sql::Null {
        return Err(Erro::Invalido("o contrato exige a especialidade".into()));
    }
    let atual: Sql = tx.query_row(
        &format!("SELECT {} FROM vinculo WHERE id = ?1", campo.como_str()),
        [vinculo_id],
        |r| r.get(0),
    )?;
    let atual_json = json_valor(campo.tipo_json(), &atual);
    conferir_conflito(tx, "vinculo", vinculo_id, campo.como_str(), a.versao, v.versao, &atual_json)?;
    if atual == novo {
        return Ok(v.pessoa_id);
    }
    let versao = v.versao + 1;
    tx.execute(
        &format!(
            "UPDATE vinculo SET {} = ?2, versao = ?3, atualizado_em = ?4 WHERE id = ?1",
            campo.como_str()
        ),
        params![vinculo_id, novo, versao, relogio::agora()],
    )?;
    auditoria::registrar(
        tx,
        Registro {
            acao: "mudanca",
            entidade: "vinculo",
            entidade_id: vinculo_id,
            usuario_id: Some(usuario_id),
            antes: Some(json!({ "campo": campo.como_str(), "valor": atual_json })),
            depois: Some(json!({
                "evento": "campo",
                "campo": campo.como_str(),
                "valor": json_valor(campo.tipo_json(), &novo),
                "versao": versao,
            })),
            origem: "ui",
            ..Default::default()
        },
    )?;
    Ok(v.pessoa_id)
}

// =============================================================================================
// Revelar (acesso sensível) e busca de readmissão
// =============================================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum CampoRevelar {
    Cpf,
    Pis,
    Bancario,
    /// Cor/raça e deficiência (classe `sensivel`).
    Sensivel,
    /// CPF de um dependente (informe `dependente_id`).
    DependenteCpf,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct PedidoRevelar {
    pub campo: CampoRevelar,
    /// Só com `campo = dependente_cpf`.
    #[serde(default)]
    pub dependente_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct DadosBancarios {
    pub banco: Option<String>,
    pub agencia: Option<String>,
    pub conta: Option<String>,
    pub tipo_conta: Option<TipoConta>,
    pub pix_tipo: Option<TipoChavePix>,
    pub pix_chave: Option<String>,
    pub conta_situacao: Option<String>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct DadosSensiveis {
    pub cor_raca: Option<CorRaca>,
    /// Pessoa com deficiência.
    pub pcd: Option<bool>,
    pub pcd_tipo: Option<String>,
    pub pcd_observacao: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, utoipa::ToSchema)]
pub struct Revelado {
    /// 11 dígitos, sem pontuação (só quando `campo = cpf` ou `dependente_cpf`).
    pub cpf: Option<String>,
    /// 11 dígitos (só quando `campo = pis`).
    pub pis: Option<String>,
    /// Só quando `campo = bancario`.
    pub bancario: Option<DadosBancarios>,
    /// Só quando `campo = sensivel`.
    pub sensivel: Option<DadosSensiveis>,
}

/// Mostra o valor completo e registra o acesso em `acesso_sensivel`, na mesma transação.
pub fn revelar(
    tx: &Transaction<'_>,
    usuario_id: &str,
    papel: Papel,
    pessoa_id: &str,
    pedido: &PedidoRevelar,
) -> Result<Revelado, Erro> {
    let classe = match pedido.campo {
        CampoRevelar::Cpf | CampoRevelar::Pis | CampoRevelar::DependenteCpf => ClasseSensibilidade::Pessoal,
        CampoRevelar::Bancario => ClasseSensibilidade::Bancario,
        CampoRevelar::Sensivel => ClasseSensibilidade::Sensivel,
    };
    if !papel.ve_classe(classe) {
        return Err(Erro::Proibido);
    }
    let p = carregar_pessoa(tx, pessoa_id)?;
    use CampoPessoa as C;
    let (alvo, revelado) = match pedido.campo {
        CampoRevelar::Cpf => {
            (json!({ "campos": ["cpf"] }), Revelado { cpf: p.cpf.clone(), ..Default::default() })
        }
        CampoRevelar::Pis => {
            (json!({ "campos": ["pis"] }), Revelado { pis: p.texto(C::Pis), ..Default::default() })
        }
        CampoRevelar::Bancario => (
            json!({ "campos": ["banco", "agencia", "conta", "tipo_conta", "pix_tipo", "pix_chave", "conta_situacao"] }),
            Revelado {
                bancario: Some(DadosBancarios {
                    banco: p.banco.clone(),
                    agencia: p.agencia.clone(),
                    conta: p.conta.clone(),
                    tipo_conta: p.lista(C::TipoConta, TipoConta::de_codigo),
                    pix_tipo: p.lista(C::PixTipo, TipoChavePix::de_codigo),
                    pix_chave: p.pix_chave.clone(),
                    conta_situacao: p.conta_situacao.clone(),
                }),
                ..Default::default()
            },
        ),
        CampoRevelar::Sensivel => (
            json!({ "campos": ["cor_raca", "pcd", "pcd_tipo", "pcd_observacao"] }),
            Revelado {
                sensivel: Some(DadosSensiveis {
                    cor_raca: p.lista(C::CorRaca, CorRaca::de_codigo),
                    pcd: p.logico(C::Pcd),
                    pcd_tipo: p.texto(C::PcdTipo),
                    pcd_observacao: p.texto(C::PcdObservacao),
                }),
                ..Default::default()
            },
        ),
        CampoRevelar::DependenteCpf => {
            let id = pedido
                .dependente_id
                .as_deref()
                .ok_or_else(|| Erro::Invalido("informe o dependente".into()))?;
            let cpf = filhas::cpf_do_dependente(tx, pessoa_id, id)?;
            (json!({ "campos": ["cpf"], "dependente_id": id }), Revelado { cpf, ..Default::default() })
        }
    };
    let mut alvo = alvo;
    alvo["pessoa_id"] = json!(pessoa_id);
    tx.execute(
        "INSERT INTO acesso_sensivel (ocorrido_em, usuario_id, classe, tipo, alvo) VALUES (?1, ?2, ?3, 'campo', ?4)",
        params![relogio::agora(), usuario_id, classe.como_str(), alvo.to_string()],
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
        "SELECT {} FROM pessoa
         WHERE mesclada_em IS NULL AND (cpf = ?1 OR (?2 = 0 AND nome_busca LIKE ?3))
         ORDER BY (cpf = ?1) DESC, nome_busca LIMIT 10",
        *COLUNAS_PESSOA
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

/// Situação do vínculo numa data (lote e mescla).
pub(crate) fn situacao_do_vinculo(conn: &Connection, id: &str, d: Date) -> Result<Option<Situacao>, Erro> {
    Ok(carregar_vinculo(conn, id)?.situacao(d))
}

/// Situação da pessoa numa data: a do vínculo principal.
pub(crate) fn situacao_da_pessoa(conn: &Connection, id: &str, d: Date) -> Result<Option<Situacao>, Erro> {
    let vs = carregar_vinculos(conn, Some(id))?;
    let refs: Vec<&VinculoBd> = vs.iter().collect();
    Ok(principal(&refs, d).and_then(|(_, s)| s))
}

/// Valores dos campos da pessoa por extenso, sem máscara (exportação, com o acesso registrado).
pub(crate) fn valores_exportacao(
    conn: &Connection,
    pessoa_id: &str,
    campos: &[CampoPessoa],
) -> Result<Vec<Option<String>>, Erro> {
    let p = carregar_pessoa(conn, pessoa_id)?;
    Ok(campos
        .iter()
        .map(|c| {
            let v = json_valor(c.tipo(), &c.atual(&p));
            match (&v, c.tipo()) {
                (Value::Null, _) => None,
                (Value::Bool(b), _) => Some((if *b { "Sim" } else { "Não" }).to_string()),
                (Value::Array(xs), _) => {
                    Some(xs.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))
                }
                (Value::String(s), TipoCampo::Data) => {
                    Some(ler_data(s).map(br).unwrap_or_else(|_| s.clone()))
                }
                (Value::String(s), TipoCampo::Lista(rotulo_de)) => {
                    Some(rotulo_de(s).unwrap_or(s).to_string())
                }
                (Value::String(s), _) => Some(s.clone()),
                (outro, _) => Some(outro.to_string()),
            }
        })
        .collect())
}

/// Todos os campos da pessoa em JSON, como a auditoria guarda (mescla).
pub(crate) fn valores_json(conn: &Connection, pessoa_id: &str) -> Result<Vec<(CampoPessoa, Value)>, Erro> {
    let p = carregar_pessoa(conn, pessoa_id)?;
    Ok(CampoPessoa::TODOS.iter().map(|c| (*c, json_valor(c.tipo(), &c.atual(&p)))).collect())
}

/// Copia campos de uma pessoa para outra no banco (mescla) e refaz o nome de busca.
pub(crate) fn copiar_campos(
    tx: &Transaction<'_>,
    de: &str,
    para: &str,
    campos: &[CampoPessoa],
) -> Result<(), Erro> {
    for c in campos {
        tx.execute(
            &format!(
                "UPDATE pessoa SET {0} = (SELECT {0} FROM pessoa WHERE id = ?1) WHERE id = ?2",
                c.coluna()
            ),
            params![de, para],
        )?;
    }
    let (nome, social, apelido): (String, Option<String>, Option<String>) =
        tx.query_row("SELECT nome, nome_social, apelido FROM pessoa WHERE id = ?1", [para], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?;
    tx.execute(
        "UPDATE pessoa SET nome_busca = ?2, versao = versao + 1, atualizado_em = ?3 WHERE id = ?1",
        params![para, nome_busca(&nome, social.as_deref(), apelido.as_deref()), relogio::agora()],
    )?;
    Ok(())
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
        assert_eq!(mostrar_campo("conta", &json!("98")), Some("••••98".into()));
        assert_eq!(mostrar_campo("telefone", &Value::Null), None);
        assert_eq!(mostrar_campo("cor_raca", &json!("parda")), Some("(dado sensível)".into()));
        assert_eq!(mostrar_campo("aposentado", &json!(true)), Some("Sim".into()));
        assert_eq!(mostrar_campo("escolaridade", &json!("07")), Some("Ensino médio completo".into()));
    }

    #[test]
    fn nomes_dos_campos_batem_com_o_json() {
        for c in CampoPessoa::TODOS {
            assert_eq!(serde_json::to_value(c).unwrap(), json!(c.como_str()));
        }
        for c in CampoVinculo::TODOS {
            assert_eq!(serde_json::to_value(c).unwrap(), json!(c.como_str()));
        }
    }
}

// =============================================================================================
// Importação (`zeris pessoas importar`): só preenche o que está vazio
// =============================================================================================

/// O que a importação fez com um campo que já podia existir.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Efeito {
    Igual,
    Completado,
    /// O cadastro tem outro valor; não é sobrescrito.
    Diverge,
}

/// Texto do CSV no tipo do campo. Datas já em `AAAA-MM-DD`; áreas separadas por `|`.
fn valor_de_texto(tipo: TipoCampo, nome: &str, t: &str) -> Result<ValorCampo, Erro> {
    Ok(match tipo {
        TipoCampo::Logico => ValorCampo::Logico(sim_ou_nao(t, nome)?),
        TipoCampo::Areas => ValorCampo::Lista(t.split('|').map(|s| s.trim().to_string()).collect()),
        _ => ValorCampo::Texto(t.to_string()),
    })
}

pub(crate) fn sim_ou_nao(t: &str, nome: &str) -> Result<bool, Erro> {
    match normalizar_busca(t.trim()).as_str() {
        "sim" | "s" | "true" | "1" => Ok(true),
        "nao" | "n" | "false" | "0" => Ok(false),
        _ => Err(Erro::Invalido(format!("{}: use sim ou não", nome.replace('_', " ")))),
    }
}

impl CampoPessoa {
    pub(crate) fn e_data(self) -> bool {
        matches!(self.tipo(), TipoCampo::Data)
    }
}

impl CampoVinculo {
    pub(crate) fn e_data(self) -> bool {
        matches!(self.tipo(), TipoCampo::Data)
    }
}

pub(crate) fn completar_campo_pessoa(
    tx: &Transaction<'_>,
    usuario_id: &str,
    pessoa_id: &str,
    campo: CampoPessoa,
    texto: &str,
) -> Result<Efeito, Erro> {
    let p = carregar_pessoa(tx, pessoa_id)?;
    let valor = valor_de_texto(campo.tipo(), campo.como_str(), texto)?;
    let novo = campo.normalizar(Some(&valor))?;
    let atual = campo.atual(&p);
    let igual = atual == novo
        || matches!((campo, &atual, &novo), (CampoPessoa::Nome, Sql::Text(a), Sql::Text(b))
            if normalizar_busca(a) == normalizar_busca(b));
    if igual {
        return Ok(Efeito::Igual);
    }
    if atual != Sql::Null {
        return Ok(Efeito::Diverge);
    }
    let pedido = AlteracaoCampo { campo, valor: Some(valor), versao: p.versao };
    alterar_campo(tx, usuario_id, pessoa_id, &pedido)?;
    Ok(Efeito::Completado)
}

pub(crate) fn completar_campo_vinculo(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vinculo_id: &str,
    campo: CampoVinculo,
    texto: &str,
) -> Result<Efeito, Erro> {
    let v = carregar_vinculo(tx, vinculo_id)?;
    let valor = valor_de_texto(campo.tipo(), campo.como_str(), texto)?;
    let novo = campo.normalizar(tx, Some(&valor))?;
    let atual: Sql = tx.query_row(
        &format!("SELECT {} FROM vinculo WHERE id = ?1", campo.como_str()),
        [vinculo_id],
        |r| r.get(0),
    )?;
    if atual == novo {
        return Ok(Efeito::Igual);
    }
    let vazio = atual == Sql::Null
        || (campo == CampoVinculo::ContribuicaoSituacao && atual == Sql::Text("nao_informado".into()));
    if !vazio {
        return Ok(Efeito::Diverge);
    }
    let pedido = AlteracaoCampoVinculo {
        campo: Some(campo),
        valor: Some(valor),
        versao: v.versao,
        ..Default::default()
    };
    alterar_campo_vinculo(tx, usuario_id, vinculo_id, &pedido)?;
    Ok(Efeito::Completado)
}

/// A série vazia ganha o valor desde a admissão; com valor, o último é comparado.
pub(crate) fn completar_serie_vinculo(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vinculo_id: &str,
    valor: ValorVinculo,
    admissao: &str,
) -> Result<Efeito, Erro> {
    // Já gravado e igual: nem confere se o cargo ou o plantão continuam ativos.
    let gravado = match &valor {
        ValorVinculo::Cargo(Some((c, conf))) => Some((Serie::VinculoCargo, cru_cargo(c, *conf))),
        ValorVinculo::Escala(Some((t, eq, turno))) => {
            Some((Serie::VinculoEscala, cru_escala(*t, eq.as_deref(), *turno)))
        }
        _ => None,
    };
    if let Some((serie, igual)) = gravado
        && vigencias::carregar(tx, serie, vinculo_id)?.last().is_some_and(|a| a.valor == igual)
    {
        return Ok(Efeito::Igual);
    }
    let (serie, novo) = match &valor {
        ValorVinculo::Cargo(Some((c, conf))) => (Serie::VinculoCargo, valor_cargo(tx, c, *conf)?),
        ValorVinculo::Departamento(Some(d)) => (Serie::VinculoDepartamento, valor_departamento(tx, d)?),
        ValorVinculo::Escala(Some((t, eq, turno))) => {
            (Serie::VinculoEscala, valor_escala(tx, *t, eq.as_deref(), *turno)?)
        }
        ValorVinculo::Salario(Some(c)) => (Serie::VinculoSalarioExcecao, valor_salario(*c)?),
        ValorVinculo::Elegibilidade(Some(e)) => (Serie::VinculoElegibilidade, valor_elegibilidade(*e)?),
        _ => return Ok(Efeito::Igual),
    };
    if let Some(atual) = vigencias::carregar(tx, serie, vinculo_id)?.last() {
        return Ok(if atual.valor == novo { Efeito::Igual } else { Efeito::Diverge });
    }
    let como =
        ComoAlterar { a_partir_de: admissao, tipo: TipoAlteracao::Mudanca, motivo: None, versao_vista: None };
    alterar_serie_vinculo(tx, usuario_id, vinculo_id, valor, como)?;
    Ok(Efeito::Completado)
}
