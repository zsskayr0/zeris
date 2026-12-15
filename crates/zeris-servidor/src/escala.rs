//! Escala-base e "Agora" (F1, fatia 2; arquitetura §5): feriados mantidos pela Direção e
//! "quem trabalha no dia D / na hora H".
//!
//! - 12x36: membros com `vinculo_escala` vigente na equipe no **dia de início** do plantão, se a
//!   paridade da âncora vigente nesse dia casa (`(D − âncora) mod 2 = 0`). O noturno que começou
//!   às 19:00 da véspera é o plantão em curso às 02:00.
//! - 5x2: dias úteis menos os feriados cadastrados.
//! - Fuso fixo da instituição (America/Sao_Paulo, [`relogio`]).
//!
//! Só a escala-base: trocas, faltas e extras entram na F2. Férias e afastamentos já registrados
//! aparecem como ausência do membro (a classe Consulta vê só "Ausência" quando não vê a classe do
//! tipo). Nenhum cálculo de adicional ou de horas aqui.

use std::collections::{HashMap, HashSet};

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::{Date, Duration, PrimitiveDateTime};
use zeris_dominio::escala::{self, Horario, ParidadeDia};
use zeris_dominio::ficha::{AbrangenciaFeriado, EfeitoOcorrencia, TipoFeriado};
use zeris_dominio::{ClasseSensibilidade, formatar_data, ler_data};

use crate::auditoria::{self, Registro};
use crate::erro::Erro;
use crate::ficha::{classe_bd, conferir_versao};
use crate::pessoas::{Turno, Visibilidade, turno_de};
use crate::relogio;
use crate::vigencias::{self, LinhaSerie, Serie, texto};

pub const FUSO: &str = "America/Sao_Paulo";

// =============================================================================================
// Feriados
// =============================================================================================

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct FeriadoVista {
    pub id: String,
    pub data: String,
    pub nome: String,
    pub abrangencia: AbrangenciaFeriado,
    /// `feriado` tem efeito; `facultativo` é só registro (selo), sem efeito.
    pub tipo: TipoFeriado,
    /// UF (sigla), nos estaduais e municipais.
    pub uf: Option<String>,
    /// Código IBGE (7 dígitos), nos municipais.
    pub municipio_ibge: Option<String>,
    /// Lei ou ato que institui.
    pub fonte: Option<String>,
    pub versao: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct NovoFeriado {
    pub data: String,
    pub nome: String,
    pub abrangencia: AbrangenciaFeriado,
    /// Sem o campo: `feriado`.
    #[serde(default)]
    pub tipo: Option<TipoFeriado>,
    #[serde(default)]
    pub uf: Option<String>,
    #[serde(default)]
    pub municipio_ibge: Option<String>,
    #[serde(default)]
    pub fonte: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct AlteracaoFeriado {
    #[serde(default)]
    pub data: Option<String>,
    #[serde(default)]
    pub nome: Option<String>,
    #[serde(default)]
    pub abrangencia: Option<AbrangenciaFeriado>,
    /// Muda o efeito a partir daí (fechamentos já aprovados não mudam).
    #[serde(default)]
    pub tipo: Option<TipoFeriado>,
    /// Texto vazio apaga.
    #[serde(default)]
    pub uf: Option<String>,
    /// Texto vazio apaga.
    #[serde(default)]
    pub municipio_ibge: Option<String>,
    /// Texto vazio apaga.
    #[serde(default)]
    pub fonte: Option<String>,
    /// Versão lida.
    pub versao: i64,
}

/// Feriado nacional de data fixa, sugerido com a lei que o institui. Só entra no calendário
/// quando a Direção confirma (`POST /feriados`).
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct SugestaoFeriado {
    pub data: String,
    pub nome: String,
    pub abrangencia: AbrangenciaFeriado,
    /// Norma que institui o feriado.
    pub fonte: String,
    /// Já há feriado cadastrado nesta data.
    pub cadastrado: bool,
}

/// `(mês, dia, nome, fonte, desde o ano)`. Só feriados nacionais de data fixa, com a lei citada.
/// Os móveis (Carnaval, Sexta-feira Santa, Corpus Christi) e os estaduais e municipais ficam com a
/// Direção.
pub(crate) const NACIONAIS_FIXOS: &[(u8, u8, &str, &str, i32)] = &[
    (1, 1, "Confraternização Universal", LEI_662, 1949),
    (4, 21, "Tiradentes", LEI_662, 2002),
    (5, 1, "Dia do Trabalho", LEI_662, 1949),
    (9, 7, "Independência do Brasil", LEI_662, 1949),
    (10, 12, "Nossa Senhora Aparecida", "Lei nº 6.802/1980", 1980),
    (11, 2, "Finados", LEI_662, 2002),
    (11, 15, "Proclamação da República", LEI_662, 1949),
    (11, 20, "Dia Nacional de Zumbi e da Consciência Negra", "Lei nº 14.759/2023", 2024),
    (12, 25, "Natal", LEI_662, 1949),
];
const LEI_662: &str = "Lei nº 662/1949, art. 1º (redação da Lei nº 10.607/2002)";

fn abrangencia_bd(s: &str) -> Result<AbrangenciaFeriado, Erro> {
    AbrangenciaFeriado::de_codigo(s).ok_or_else(|| Erro::interno(format!("abrangência desconhecida: {s}")))
}

fn tipo_bd(s: &str) -> Result<TipoFeriado, Erro> {
    TipoFeriado::de_codigo(s).ok_or_else(|| Erro::interno(format!("tipo de feriado desconhecido: {s}")))
}

type FeriadoBruto =
    (String, String, String, String, i64, String, Option<String>, Option<String>, Option<String>);

const COLUNAS_FERIADO: &str = "id, data, nome, abrangencia, versao, tipo, uf, municipio_ibge, fonte";

fn feriado_de(r: &rusqlite::Row<'_>) -> rusqlite::Result<FeriadoBruto> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?))
}

fn vista_feriado(
    (id, data, nome, abrangencia, versao, tipo, uf, municipio_ibge, fonte): FeriadoBruto,
) -> Result<FeriadoVista, Erro> {
    Ok(FeriadoVista {
        id,
        data,
        nome,
        abrangencia: abrangencia_bd(&abrangencia)?,
        tipo: tipo_bd(&tipo)?,
        uf,
        municipio_ibge,
        fonte,
        versao,
    })
}

/// Feriados em ordem de data; com `ano`, só os desse ano.
pub fn listar_feriados(conn: &Connection, ano: Option<i32>) -> Result<Vec<FeriadoVista>, Erro> {
    let (de, ate) = match ano {
        Some(a) => (format!("{a:04}-01-01"), format!("{a:04}-12-31")),
        None => ("0000-01-01".into(), "9999-12-31".into()),
    };
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT {COLUNAS_FERIADO} FROM feriado WHERE data BETWEEN ?1 AND ?2 ORDER BY data, nome"
    ))?;
    let brutos: Vec<_> = stmt.query_map([de, ate], feriado_de)?.collect::<Result<_, _>>()?;
    brutos.into_iter().map(vista_feriado).collect()
}

pub fn feriado(conn: &Connection, id: &str) -> Result<FeriadoVista, Erro> {
    let bruto = conn
        .query_row(&format!("SELECT {COLUNAS_FERIADO} FROM feriado WHERE id = ?1"), [id], feriado_de)
        .optional()?
        .ok_or(Erro::NaoEncontrado)?;
    vista_feriado(bruto)
}

/// Os dados de um feriado, já conferidos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DadosFeriado {
    pub data: String,
    pub nome: String,
    pub abrangencia: AbrangenciaFeriado,
    pub tipo: TipoFeriado,
    pub uf: Option<String>,
    pub municipio_ibge: Option<String>,
    pub fonte: Option<String>,
}

impl DadosFeriado {
    fn de_vista(f: &FeriadoVista) -> Self {
        Self {
            data: f.data.clone(),
            nome: f.nome.clone(),
            abrangencia: f.abrangencia,
            tipo: f.tipo,
            uf: f.uf.clone(),
            municipio_ibge: f.municipio_ibge.clone(),
            fonte: f.fonte.clone(),
        }
    }
}

fn texto_opcional(t: Option<&str>) -> Option<String> {
    t.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

/// Confere data, nome, UF, município e fonte. O município precisa existir e ser da UF; sem UF,
/// a UF vem do município. Nacional não leva UF nem município.
pub fn validar_dados_feriado(conn: &Connection, d: DadosFeriado) -> Result<DadosFeriado, Erro> {
    let data = ler_data(&d.data).map_err(|_| Erro::Invalido("data inválida (use AAAA-MM-DD)".into()))?;
    let nome = d.nome.trim();
    if nome.is_empty() || nome.chars().count() > 120 {
        return Err(Erro::Invalido("informe o nome do feriado (até 120 caracteres)".into()));
    }
    let fonte = texto_opcional(d.fonte.as_deref());
    if fonte.as_ref().is_some_and(|f| f.chars().count() > 300) {
        return Err(Erro::Invalido("a fonte pode ter até 300 caracteres".into()));
    }
    let mut uf = match texto_opcional(d.uf.as_deref()) {
        Some(u) => Some(crate::municipios::uf_valida(&u)?.codigo().to_string()),
        None => None,
    };
    let municipio = texto_opcional(d.municipio_ibge.as_deref());
    if let Some(m) = &municipio {
        crate::municipios::conferir(conn, m, uf.as_deref())?;
        if uf.is_none() {
            uf = crate::municipios::vista(conn, m)?.map(|v| v.uf.codigo().to_string());
        }
    }
    if d.abrangencia == AbrangenciaFeriado::Nacional && (uf.is_some() || municipio.is_some()) {
        return Err(Erro::Invalido("feriado nacional não leva UF nem município".into()));
    }
    Ok(DadosFeriado {
        data: formatar_data(data),
        nome: nome.to_string(),
        abrangencia: d.abrangencia,
        tipo: d.tipo,
        uf,
        municipio_ibge: municipio,
        fonte,
    })
}

fn conferir_livre(conn: &Connection, data: &str, nome: &str, exceto: Option<&str>) -> Result<(), Erro> {
    let dono: Option<String> = conn
        .query_row("SELECT id FROM feriado WHERE data = ?1 AND nome = ?2", [data, nome], |r| r.get(0))
        .optional()?;
    match dono {
        Some(d) if Some(d.as_str()) != exceto => Err(Erro::ConflitoCodigo {
            codigo: "feriado_existente",
            mensagem: "este feriado já está cadastrado nesta data".into(),
        }),
        _ => Ok(()),
    }
}

fn json_feriado(d: &DadosFeriado) -> serde_json::Value {
    json!({
        "data": d.data, "nome": d.nome, "abrangencia": d.abrangencia.codigo(), "tipo": d.tipo.codigo(),
        "uf": d.uf, "municipio_ibge": d.municipio_ibge, "fonte": d.fonte,
    })
}

fn auditar_feriado(
    tx: &Transaction<'_>,
    acao: &str,
    id: &str,
    usuario_id: &str,
    antes: Option<serde_json::Value>,
    depois: Option<serde_json::Value>,
) -> Result<(), Erro> {
    auditoria::registrar(
        tx,
        Registro {
            acao,
            entidade: "feriado",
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

pub fn criar_feriado(tx: &Transaction<'_>, usuario_id: &str, n: &NovoFeriado) -> Result<String, Erro> {
    inserir_feriado(
        tx,
        usuario_id,
        DadosFeriado {
            data: n.data.clone(),
            nome: n.nome.clone(),
            abrangencia: n.abrangencia,
            tipo: n.tipo.unwrap_or(TipoFeriado::Feriado),
            uf: n.uf.clone(),
            municipio_ibge: n.municipio_ibge.clone(),
            fonte: n.fonte.clone(),
        },
    )
}

/// Confere e grava um feriado novo, com auditoria. Usado pela API e pelos comandos.
pub fn inserir_feriado(tx: &Transaction<'_>, usuario_id: &str, d: DadosFeriado) -> Result<String, Erro> {
    let d = validar_dados_feriado(tx, d)?;
    conferir_livre(tx, &d.data, &d.nome, None)?;
    let id = relogio::novo_id();
    tx.execute(
        "INSERT INTO feriado (id, data, nome, abrangencia, tipo, uf, municipio_ibge, fonte, criado_em, atualizado_em)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
        params![
            id,
            d.data,
            d.nome,
            d.abrangencia.codigo(),
            d.tipo.codigo(),
            d.uf,
            d.municipio_ibge,
            d.fonte,
            relogio::agora()
        ],
    )?;
    auditar_feriado(tx, "criacao", &id, usuario_id, None, Some(json_feriado(&d)))?;
    Ok(id)
}

/// Texto vazio apaga; ausente mantém.
fn campo_opcional(novo: &Option<String>, atual: &Option<String>) -> Option<String> {
    match novo {
        Some(t) => texto_opcional(Some(t)),
        None => atual.clone(),
    }
}

pub fn alterar_feriado(
    tx: &Transaction<'_>,
    usuario_id: &str,
    id: &str,
    a: &AlteracaoFeriado,
) -> Result<(), Erro> {
    let atual = feriado(tx, id)?;
    conferir_versao(Some(a.versao), atual.versao)?;
    let antes = DadosFeriado::de_vista(&atual);
    let abrangencia = a.abrangencia.unwrap_or(atual.abrangencia);
    let depois = validar_dados_feriado(
        tx,
        DadosFeriado {
            data: a.data.clone().unwrap_or_else(|| atual.data.clone()),
            nome: a.nome.clone().unwrap_or_else(|| atual.nome.clone()),
            abrangencia,
            tipo: a.tipo.unwrap_or(atual.tipo),
            uf: campo_opcional(&a.uf, &atual.uf),
            municipio_ibge: campo_opcional(&a.municipio_ibge, &atual.municipio_ibge),
            fonte: campo_opcional(&a.fonte, &atual.fonte),
        },
    )?;
    if depois == antes {
        return Ok(());
    }
    conferir_livre(tx, &depois.data, &depois.nome, Some(id))?;
    tx.execute(
        "UPDATE feriado SET data = ?2, nome = ?3, abrangencia = ?4, tipo = ?5, uf = ?6, municipio_ibge = ?7,
                fonte = ?8, versao = versao + 1, atualizado_em = ?9 WHERE id = ?1",
        params![
            id,
            depois.data,
            depois.nome,
            depois.abrangencia.codigo(),
            depois.tipo.codigo(),
            depois.uf,
            depois.municipio_ibge,
            depois.fonte,
            relogio::agora()
        ],
    )?;
    auditar_feriado(tx, "correcao", id, usuario_id, Some(json_feriado(&antes)), Some(json_feriado(&depois)))
}

/// Exclusão física; a auditoria guarda o que era.
pub fn excluir_feriado(tx: &Transaction<'_>, usuario_id: &str, id: &str) -> Result<(), Erro> {
    let atual = feriado(tx, id)?;
    tx.execute("DELETE FROM feriado WHERE id = ?1", [id])?;
    auditar_feriado(
        tx,
        "exclusao_logica",
        id,
        usuario_id,
        Some(json_feriado(&DadosFeriado::de_vista(&atual))),
        None,
    )
}

pub fn sugestoes(conn: &Connection, ano: i32) -> Result<Vec<SugestaoFeriado>, Erro> {
    if !(2000..=2999).contains(&ano) {
        return Err(Erro::Invalido("ano fora da faixa".into()));
    }
    let cadastradas: Vec<String> = listar_feriados(conn, Some(ano))?.into_iter().map(|f| f.data).collect();
    Ok(NACIONAIS_FIXOS
        .iter()
        .filter(|(.., desde)| ano >= *desde)
        .filter_map(|(mes, dia, nome, fonte, _)| {
            let mes = time::Month::try_from(*mes).ok()?;
            let data = formatar_data(Date::from_calendar_date(ano, mes, *dia).ok()?);
            Some(SugestaoFeriado {
                cadastrado: cadastradas.contains(&data),
                data,
                nome: (*nome).to_string(),
                abrangencia: AbrangenciaFeriado::Nacional,
                fonte: (*fonte).to_string(),
            })
        })
        .collect())
}

// =============================================================================================
// Quem trabalha
// =============================================================================================

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct RefEquipeEscala {
    pub id: String,
    pub codigo: String,
    pub nome: Option<String>,
    pub turno: Turno,
}

/// Uma pessoa na escala, com o que é preciso para ligar.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct PessoaNaEscala {
    pub pessoa_id: String,
    /// Vínculo pelo qual está na escala (`null` para a líder que não é da equipe).
    pub vinculo_id: Option<String>,
    pub nome: String,
    pub apelido: Option<String>,
    /// Matrícula `#N` do vínculo.
    pub matricula: Option<i64>,
    /// Nome do cargo vigente no dia (`null` se não houver).
    pub cargo: Option<String>,
    /// Visível a todos os papéis (arquitetura §10).
    pub telefone: Option<String>,
    /// O telefone, se a ficha marca "WhatsApp no mesmo número"; senão o número de WhatsApp
    /// cadastrado, que é da classe `pessoal` (`null` para a Consulta).
    pub whatsapp: Option<String>,
    /// Rótulo da saída do dia (férias, afastamento, falta, atestado, suspensão, troca).
    /// "Ausência" para quem não vê a classe do tipo. Igual a `saida.rotulo`.
    pub ausencia: Option<String>,
    /// Por que não trabalha neste plantão (ou expediente), apesar de escalada.
    pub saida: Option<SaidaPlantao>,
    /// Tem "feriado trabalhado" lançado no dia.
    pub feriado_trabalhado: bool,
}

/// Motivo de quem está escalado e não trabalha.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum MotivoSaida {
    Falta,
    Atestado,
    Afastamento,
    Ferias,
    Suspensao,
    Troca,
    /// O papel não vê a classe do tipo (ex.: atestado para a Consulta).
    Ausencia,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct SaidaPlantao {
    pub motivo: MotivoSaida,
    /// Nome do tipo ("Atestado", "Falta"…), "Troca com <nome>" ou "Ausência".
    pub rotulo: String,
    /// Ocorrência que tira a pessoa (nula para quem não vê a classe).
    pub ocorrencia_id: Option<String>,
    /// Último dia da ausência (inclusive); nulo no afastamento sem volta e na troca.
    pub ate: Option<String>,
}

/// Motivo de quem entra num plantão em que não estava escalado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum MotivoEntrada {
    Extra,
    Troca,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct RefPessoaEscala {
    pub pessoa_id: String,
    pub nome: String,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct EntradaPlantao {
    pub motivo: MotivoEntrada,
    pub ocorrencia_id: String,
    /// Quem entra (nulo no extra terceirizado sem pessoa).
    pub pessoa: Option<PessoaNaEscala>,
    /// Extra terceirizado: o fornecedor.
    pub fornecedor: Option<String>,
    /// No lugar de quem (o "cobre" do extra; quem cedeu, na troca).
    pub no_lugar_de: Option<RefPessoaEscala>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct Plantao {
    pub equipe: RefEquipeEscala,
    /// Dia de início (o noturno pertence a ele).
    pub dia: String,
    /// Hora local `YYYY-MM-DDTHH:MM`.
    pub inicio: String,
    /// Hora local `YYYY-MM-DDTHH:MM` (no noturno, no dia seguinte).
    pub fim: String,
    pub hora_inicio: String,
    pub hora_fim: String,
    /// Paridade do dia de início no calendário (dia do mês), como a casa chama o plantão.
    /// Quem trabalha sai da âncora, não disto.
    pub paridade: ParidadeDia,
    /// Âncora vigente no dia de início.
    pub ancora: String,
    /// Nome do feriado no dia de início, se houver (só `tipo = feriado`, o que tem efeito).
    pub feriado: Option<String>,
    /// Nome do ponto facultativo no dia de início, se houver (só registro, sem efeito).
    pub facultativo: Option<String>,
    /// Líder vigente no dia de início (`null` = equipe sem líder). Sai da lista de membros.
    pub lider: Option<PessoaNaEscala>,
    /// Membros em ordem de nome, sem a líder. Quem saiu continua aqui, com `saida`.
    pub membros: Vec<PessoaNaEscala>,
    /// Quem entrou: extra que cobre alguém do plantão, ou troca.
    pub entradas: Vec<EntradaPlantao>,
    /// Quem trabalha de fato: escalados sem saída mais quem entrou (e não saiu).
    pub efetivo: usize,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct ExpedienteDia {
    pub dia: String,
    /// Segunda a sexta, fora dos feriados de `tipo = feriado` (o facultativo não tira o dia útil).
    pub dia_util: bool,
    pub feriados: Vec<FeriadoVista>,
    /// Quem tem expediente 5x2 vigente no dia (vazio se não é dia útil).
    pub membros: Vec<PessoaNaEscala>,
    /// Quem entrou no expediente (extra ou troca).
    pub entradas: Vec<EntradaPlantao>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct Agora {
    /// Instante consultado, hora local `YYYY-MM-DDTHH:MM`.
    pub em: String,
    pub fuso: String,
    /// Plantões em curso no instante (às 02:00, o noturno da véspera).
    pub em_curso: Vec<Plantao>,
    /// Próximo(s) plantão(ões) a começar depois do instante.
    pub a_seguir: Vec<Plantao>,
    /// Expediente do dia do instante.
    pub expediente: ExpedienteDia,
    /// Extras do dia sem plantão definido (sem "cobre" de alguém escalado).
    pub extras_sem_plantao: Vec<EntradaPlantao>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct EscalaDia {
    pub dia: String,
    /// Plantões que começam no dia, em ordem de início.
    pub plantoes: Vec<Plantao>,
    pub expediente: ExpedienteDia,
    /// Extras do dia sem plantão definido (sem "cobre" de alguém escalado).
    pub extras_sem_plantao: Vec<EntradaPlantao>,
}

struct EquipeBd {
    referencia: RefEquipeEscala,
    hora_inicio: String,
    hora_fim: String,
    horario: Horario,
    ancoras: Vec<LinhaSerie>,
    lideres: Vec<LinhaSerie>,
}

struct EscalaBd {
    vinculo_id: String,
    pessoa_id: String,
    matricula: Option<i64>,
    inicio: Date,
    fim: Option<Date>,
    tipo_escala: String,
    equipe_id: Option<String>,
    vinculo_inicio: Option<Date>,
    /// Último dia do vínculo (inclusive), se conhecido.
    vinculo_encerramento: Option<Date>,
}

struct PessoaBd {
    nome: String,
    apelido: Option<String>,
    telefone: Option<String>,
    whatsapp: Option<String>,
    whatsapp_mesmo: bool,
}

/// Ocorrência que muda quem trabalha (ausência, extra, troca, feriado trabalhado).
struct ExcecaoBd {
    id: String,
    pessoa_id: Option<String>,
    vinculo_id: Option<String>,
    fornecedor: Option<String>,
    efeito: EfeitoOcorrencia,
    nome: String,
    classe: ClasseSensibilidade,
    inicio: Date,
    /// Inclusive; `None` = sem data de volta (afastamento).
    fim: Option<Date>,
    cobre: Option<String>,
    /// Troca: `(vínculo, pessoa)` de quem assume.
    substituto: Option<(String, String)>,
}

impl ExcecaoBd {
    fn cobre_dia(&self, dia: Date) -> bool {
        self.inicio <= dia && self.fim.is_none_or(|f| dia <= f)
    }
}

/// [HIPÓTESE] Efeitos que tiram a pessoa do plantão. A falta parcial não tira.
fn motivo_saida(e: EfeitoOcorrencia) -> Option<MotivoSaida> {
    match e {
        EfeitoOcorrencia::Falta => Some(MotivoSaida::Falta),
        EfeitoOcorrencia::Atestado => Some(MotivoSaida::Atestado),
        EfeitoOcorrencia::Afastamento => Some(MotivoSaida::Afastamento),
        EfeitoOcorrencia::Ferias => Some(MotivoSaida::Ferias),
        EfeitoOcorrencia::Suspensao => Some(MotivoSaida::Suspensao),
        _ => None,
    }
}

/// Tudo o que a escala precisa, lido uma vez (a casa tem dezenas de pessoas, não milhares).
struct Carga {
    /// Afastamentos por vínculo `[início, fim]` (fim inclusive; `None` = sem volta). Quem está
    /// afastado sai da escala como se estivesse desligado (D49).
    afastamentos: HashMap<String, Vec<(Date, Option<Date>)>>,
    /// Cargos por pessoa `[início, fim)` com o nome (fim exclusivo; `None` = aberto).
    cargos: HashMap<String, Vec<(Date, Option<Date>, String)>>,
    equipes: Vec<EquipeBd>,
    escalas: Vec<EscalaBd>,
    pessoas: HashMap<String, PessoaBd>,
    excecoes: Vec<ExcecaoBd>,
    feriados: Vec<FeriadoVista>,
}

fn data_bd(s: &str) -> Result<Date, Erro> {
    ler_data(s).map_err(|e| Erro::interno(format!("data gravada inválida: {e}")))
}

fn data_bd_opcional(s: Option<String>) -> Result<Option<Date>, Erro> {
    s.as_deref().map(data_bd).transpose()
}

impl Carga {
    fn ler(conn: &Connection) -> Result<Self, Erro> {
        let mut stmt = conn.prepare_cached(
            "SELECT id, codigo, nome, turno, hora_inicio, hora_fim FROM equipe WHERE ativa = 1 ORDER BY hora_inicio, codigo",
        )?;
        type BrutoEquipe = (String, String, Option<String>, String, String, String);
        let brutas: Vec<BrutoEquipe> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))?
            .collect::<Result<_, _>>()?;
        let mut equipes = Vec::new();
        for (id, codigo, nome, turno, hora_inicio, hora_fim) in brutas {
            let horario = Horario::ler(&hora_inicio, &hora_fim)
                .ok_or_else(|| Erro::interno(format!("horário gravado inválido no plantão {codigo}")))?;
            equipes.push(EquipeBd {
                ancoras: vigencias::carregar(conn, Serie::EquipeAncora, &id)?,
                lideres: vigencias::carregar(conn, Serie::EquipeLider, &id)?,
                referencia: RefEquipeEscala { id, codigo, nome, turno: turno_de(&turno) },
                hora_inicio,
                hora_fim,
                horario,
            });
        }

        let mut stmt = conn.prepare_cached(
            "SELECT e.vinculo_id, v.pessoa_id, v.matricula, e.inicio, e.fim, e.tipo_escala, e.equipe_id,
                    v.inicio, v.encerramento, v.encerramento_desconhecido, v.ultima_informacao
             FROM vinculo_escala e JOIN vinculo v ON v.id = e.vinculo_id
             JOIN pessoa p ON p.id = v.pessoa_id AND p.mesclada_em IS NULL",
        )?;
        type BrutoEscala = (
            String,
            String,
            Option<i64>,
            String,
            Option<String>,
            String,
            Option<String>,
            Option<String>,
            Option<String>,
            bool,
            Option<String>,
        );
        let brutas: Vec<BrutoEscala> = stmt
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
                    r.get(9)?,
                    r.get(10)?,
                ))
            })?
            .collect::<Result<_, _>>()?;
        let mut escalas = Vec::with_capacity(brutas.len());
        for (
            vinculo_id,
            pessoa_id,
            matricula,
            inicio,
            fim,
            tipo_escala,
            equipe_id,
            vi,
            enc,
            desconhecido,
            ultima,
        ) in brutas
        {
            // Desligado sem data nenhuma (D47): não aparece em escala.
            if desconhecido && ultima.is_none() {
                continue;
            }
            // Encerramento desconhecido: vale a última informação como último dia conhecido.
            let encerramento = if desconhecido { data_bd_opcional(ultima)? } else { data_bd_opcional(enc)? };
            escalas.push(EscalaBd {
                vinculo_id,
                pessoa_id,
                matricula,
                inicio: data_bd(&inicio)?,
                fim: data_bd_opcional(fim)?,
                tipo_escala,
                equipe_id,
                vinculo_inicio: data_bd_opcional(vi)?,
                vinculo_encerramento: encerramento,
            });
        }

        let mut stmt = conn.prepare_cached(
            "SELECT id, nome, apelido, telefone, whatsapp, coalesce(whatsapp_mesmo_telefone, 0)
             FROM pessoa WHERE mesclada_em IS NULL",
        )?;
        let pessoas: HashMap<String, PessoaBd> = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    PessoaBd {
                        nome: r.get(1)?,
                        apelido: r.get(2)?,
                        telefone: r.get(3)?,
                        whatsapp: r.get(4)?,
                        whatsapp_mesmo: r.get::<_, i64>(5)? != 0,
                    },
                ))
            })?
            .collect::<Result<_, _>>()?;

        let mut stmt = conn.prepare_cached(
            "SELECT o.id, v.pessoa_id, o.vinculo_id, f.nome, t.efeito, t.nome, t.classe_sensibilidade, o.inicio, o.fim,
                    o.cobre_ocorrencia_id, x.substituto_vinculo_id, vs.pessoa_id
             FROM ocorrencia o JOIN ocorrencia_tipo t ON t.id = o.tipo_id
             LEFT JOIN vinculo v ON v.id = o.vinculo_id
             LEFT JOIN fornecedor f ON f.id = o.fornecedor_id
             LEFT JOIN ocorrencia_troca x ON x.ocorrencia_id = o.id
             LEFT JOIN vinculo vs ON vs.id = x.substituto_vinculo_id
             WHERE o.excluida_em IS NULL
               AND t.efeito IN ('ferias', 'afastamento', 'falta', 'atestado', 'suspensao', 'extra', 'extra_externo',
                                'feriado_trabalhado', 'troca')
             ORDER BY o.inicio, o.registrado_em",
        )?;
        let mut excecoes = Vec::new();
        let mut linhas = stmt.query([])?;
        while let Some(r) = linhas.next()? {
            let efeito: String = r.get(4)?;
            let Some(efeito) = EfeitoOcorrencia::de_codigo(&efeito) else { continue };
            let inicio = data_bd(&r.get::<_, String>(7)?)?;
            // Fim vazio: o próprio dia, salvo o afastamento sem volta (mesma regra da grade).
            let fim = match data_bd_opcional(r.get(8)?)? {
                Some(f) => Some(f),
                None if efeito.aceita_periodo_aberto() => None,
                None => Some(inicio),
            };
            let substituto = match (r.get::<_, Option<String>>(10)?, r.get::<_, Option<String>>(11)?) {
                (Some(v), Some(p)) => Some((v, p)),
                _ => None,
            };
            excecoes.push(ExcecaoBd {
                id: r.get(0)?,
                pessoa_id: r.get(1)?,
                vinculo_id: r.get(2)?,
                fornecedor: r.get(3)?,
                efeito,
                nome: r.get(5)?,
                classe: classe_bd(&r.get::<_, String>(6)?)?,
                inicio,
                fim,
                cobre: r.get(9)?,
                substituto,
            });
        }
        drop(linhas);

        let mut stmt = conn.prepare_cached(
            "SELECT v.pessoa_id, x.inicio, x.fim, c.nome
             FROM vinculo_cargo x JOIN cargo c ON c.id = x.cargo_id JOIN vinculo v ON v.id = x.vinculo_id
             ORDER BY x.inicio",
        )?;
        let mut cargos: HashMap<String, Vec<(Date, Option<Date>, String)>> = HashMap::new();
        let mut linhas = stmt.query([])?;
        while let Some(r) = linhas.next()? {
            cargos.entry(r.get(0)?).or_default().push((
                data_bd(&r.get::<_, String>(1)?)?,
                data_bd_opcional(r.get(2)?)?,
                r.get(3)?,
            ));
        }
        drop(linhas);

        let mut afastamentos: HashMap<String, Vec<(Date, Option<Date>)>> = HashMap::new();
        for x in excecoes.iter().filter(|x| x.efeito == EfeitoOcorrencia::Afastamento) {
            if let Some(v) = &x.vinculo_id {
                afastamentos.entry(v.clone()).or_default().push((x.inicio, x.fim));
            }
        }
        Ok(Carga {
            afastamentos,
            cargos,
            equipes,
            escalas,
            pessoas,
            excecoes,
            feriados: listar_feriados(conn, None)?,
        })
    }

    /// Tudo o que está cadastrado no dia (para mostrar, com o tipo).
    fn feriados_em(&self, dia: Date) -> Vec<FeriadoVista> {
        let d = formatar_data(dia);
        self.feriados.iter().filter(|f| f.data == d).cloned().collect()
    }

    /// Só os de `tipo = feriado`: os que têm efeito (D50).
    fn feriados_com_efeito_em(&self, dia: Date) -> Vec<FeriadoVista> {
        let mut v = self.feriados_em(dia);
        v.retain(|f| f.tipo == TipoFeriado::Feriado);
        v
    }

    fn pessoa(
        &self,
        vis: Visibilidade,
        pessoa_id: &str,
        escala: Option<&EscalaBd>,
        dia: Date,
    ) -> PessoaNaEscala {
        let p = self.pessoas.get(pessoa_id);
        let telefone = p.and_then(|p| p.telefone.clone());
        let whatsapp = match p {
            Some(p) if p.whatsapp_mesmo => telefone.clone(),
            Some(p) => p.whatsapp.clone().filter(|_| vis.pessoal),
            None => None,
        };
        let saida = self
            .excecoes
            .iter()
            .filter(|a| a.pessoa_id.as_deref() == Some(pessoa_id) && a.cobre_dia(dia))
            .find_map(|a| {
                let motivo = motivo_saida(a.efeito)?;
                Some(if vis.ve(a.classe) {
                    SaidaPlantao {
                        motivo,
                        rotulo: a.nome.clone(),
                        ocorrencia_id: Some(a.id.clone()),
                        ate: a.fim.map(formatar_data),
                    }
                } else {
                    SaidaPlantao {
                        motivo: MotivoSaida::Ausencia,
                        rotulo: "Ausência".into(),
                        ocorrencia_id: None,
                        ate: a.fim.map(formatar_data),
                    }
                })
            });
        let feriado_trabalhado = self.excecoes.iter().any(|a| {
            a.efeito == EfeitoOcorrencia::FeriadoTrabalhado
                && a.pessoa_id.as_deref() == Some(pessoa_id)
                && a.cobre_dia(dia)
        });
        PessoaNaEscala {
            pessoa_id: pessoa_id.to_string(),
            vinculo_id: escala.map(|e| e.vinculo_id.clone()),
            nome: p.map(|p| p.nome.clone()).unwrap_or_default(),
            apelido: p.and_then(|p| p.apelido.clone()),
            matricula: escala.and_then(|e| e.matricula),
            cargo: self
                .cargos
                .get(pessoa_id)
                .and_then(|v| v.iter().find(|(i, f, _)| *i <= dia && f.is_none_or(|f| dia < f)))
                .map(|(_, _, n)| n.clone()),
            telefone,
            whatsapp,
            ausencia: saida.as_ref().map(|s| s.rotulo.clone()),
            saida,
            feriado_trabalhado,
        }
    }

    fn nome(&self, pessoa_id: &str) -> String {
        self.pessoas.get(pessoa_id).map(|p| p.nome.clone()).unwrap_or_default()
    }

    /// Pessoa que entra no dia, com o vínculo da escala dela (se tiver).
    fn pessoa_que_entra(&self, vis: Visibilidade, pessoa_id: &str, dia: Date) -> PessoaNaEscala {
        let escala = self.escalas_em(dia).find(|e| e.pessoa_id == pessoa_id);
        self.pessoa(vis, pessoa_id, escala, dia)
    }

    /// As exceções do dia num grupo de escalados (um plantão ou o expediente): marca a saída
    /// por troca e devolve quem entra (troca e extra que cobre alguém do grupo).
    fn excecoes_do_grupo(
        &self,
        vis: Visibilidade,
        dia: Date,
        grupo: &mut [&mut PessoaNaEscala],
    ) -> Vec<EntradaPlantao> {
        let mut entradas = Vec::new();
        for t in self.excecoes.iter().filter(|e| e.efeito == EfeitoOcorrencia::Troca && e.cobre_dia(dia)) {
            let (Some(cedente), Some((_, substituto))) = (&t.pessoa_id, &t.substituto) else { continue };
            let Some(p) = grupo.iter_mut().find(|p| &p.pessoa_id == cedente) else { continue };
            let nome_sub = self.nome(substituto);
            if p.saida.is_none() {
                let s = SaidaPlantao {
                    motivo: MotivoSaida::Troca,
                    rotulo: format!("Troca com {nome_sub}"),
                    ocorrencia_id: Some(t.id.clone()),
                    ate: None,
                };
                p.ausencia = Some(s.rotulo.clone());
                p.saida = Some(s);
            }
            entradas.push(EntradaPlantao {
                motivo: MotivoEntrada::Troca,
                ocorrencia_id: t.id.clone(),
                pessoa: Some(self.pessoa_que_entra(vis, substituto, dia)),
                fornecedor: None,
                no_lugar_de: Some(RefPessoaEscala { pessoa_id: cedente.clone(), nome: p.nome.clone() }),
            });
        }
        for x in self.excecoes.iter().filter(|e| e.efeito.e_extra() && e.cobre_dia(dia)) {
            let Some(coberta) = x.cobre.as_deref().and_then(|c| self.excecoes.iter().find(|e| e.id == c))
            else {
                continue;
            };
            let Some(ausente) = &coberta.pessoa_id else { continue };
            let Some(p) = grupo.iter().find(|p| &p.pessoa_id == ausente) else { continue };
            entradas.push(EntradaPlantao {
                motivo: MotivoEntrada::Extra,
                ocorrencia_id: x.id.clone(),
                pessoa: x.pessoa_id.as_deref().map(|id| self.pessoa_que_entra(vis, id, dia)),
                fornecedor: x.fornecedor.clone(),
                no_lugar_de: Some(RefPessoaEscala { pessoa_id: ausente.clone(), nome: p.nome.clone() }),
            });
        }
        entradas
    }

    /// Extras do dia que não entraram em nenhum plantão nem no expediente.
    fn extras_sem_plantao(
        &self,
        vis: Visibilidade,
        dia: Date,
        plantoes: &[Plantao],
        expediente: &ExpedienteDia,
    ) -> Vec<EntradaPlantao> {
        let postos: Vec<&str> = plantoes
            .iter()
            .flat_map(|p| p.entradas.iter())
            .chain(expediente.entradas.iter())
            .map(|e| e.ocorrencia_id.as_str())
            .collect();
        self.excecoes
            .iter()
            .filter(|e| e.efeito.e_extra() && e.cobre_dia(dia) && !postos.contains(&e.id.as_str()))
            .map(|x| EntradaPlantao {
                motivo: MotivoEntrada::Extra,
                ocorrencia_id: x.id.clone(),
                pessoa: x.pessoa_id.as_deref().map(|id| self.pessoa_que_entra(vis, id, dia)),
                fornecedor: x.fornecedor.clone(),
                no_lugar_de: x
                    .cobre
                    .as_deref()
                    .and_then(|c| self.excecoes.iter().find(|e| e.id == c))
                    .and_then(|c| c.pessoa_id.clone())
                    .map(|id| RefPessoaEscala { nome: self.nome(&id), pessoa_id: id }),
            })
            .collect()
    }

    /// Linhas de escala vigentes no dia, de vínculo em curso nesse dia, **sem** os afastados:
    /// quem está afastado não entra no plantão nem no expediente (D49).
    fn escalas_em(&self, dia: Date) -> impl Iterator<Item = &EscalaBd> {
        self.escalas_previstas_em(dia).filter(move |e| !self.afastado_em(&e.vinculo_id, dia))
    }

    /// As linhas de escala do dia, mesmo de quem está afastado: serve para dizer que dias um
    /// afastamento atinge.
    fn escalas_previstas_em(&self, dia: Date) -> impl Iterator<Item = &EscalaBd> {
        self.escalas.iter().filter(move |e| {
            e.inicio <= dia
                && e.fim.is_none_or(|f| dia < f)
                && e.vinculo_inicio.is_some_and(|i| i <= dia)
                && e.vinculo_encerramento.is_none_or(|f| dia <= f)
        })
    }

    fn afastado_em(&self, vinculo_id: &str, dia: Date) -> bool {
        self.afastamentos
            .get(vinculo_id)
            .is_some_and(|a| a.iter().any(|(i, f)| *i <= dia && f.is_none_or(|f| dia <= f)))
    }

    /// O plantão da equipe que começa no dia, se a paridade da âncora vigente casa.
    fn plantao(&self, vis: Visibilidade, equipe: &EquipeBd, dia: Date) -> Option<Plantao> {
        let ancora = vigencias::vigente(&equipe.ancoras, dia)
            .and_then(|l| texto(&l.valor, 0))
            .and_then(|a| ler_data(&a).ok())?;
        if !escala::trabalha_no_dia(dia, ancora) {
            return None;
        }
        let lider_id = vigencias::vigente(&equipe.lideres, dia).and_then(|l| texto(&l.valor, 0));
        let mut lider = None;
        let mut membros = Vec::new();
        for e in
            self.escalas_em(dia).filter(|e| e.equipe_id.as_deref() == Some(equipe.referencia.id.as_str()))
        {
            let p = self.pessoa(vis, &e.pessoa_id, Some(e), dia);
            if lider_id.as_deref() == Some(e.pessoa_id.as_str()) {
                lider = Some(p);
            } else {
                membros.push(p);
            }
        }
        if lider.is_none()
            && let Some(id) = &lider_id
        {
            lider = Some(self.pessoa(vis, id, None, dia));
        }
        membros.sort_by(|a, b| a.nome.cmp(&b.nome).then_with(|| a.pessoa_id.cmp(&b.pessoa_id)));
        let entradas = {
            let mut grupo: Vec<&mut PessoaNaEscala> = lider.iter_mut().chain(membros.iter_mut()).collect();
            self.excecoes_do_grupo(vis, dia, &mut grupo)
        };
        let efetivo = efetivo(lider.iter().chain(membros.iter()), &entradas);
        let (inicio, fim) = equipe.horario.intervalo(dia);
        Some(Plantao {
            equipe: equipe.referencia.clone(),
            dia: formatar_data(dia),
            inicio: escala::formatar_instante(inicio),
            fim: escala::formatar_instante(fim),
            hora_inicio: equipe.hora_inicio.clone(),
            hora_fim: equipe.hora_fim.clone(),
            paridade: ParidadeDia::do_dia(dia),
            ancora: formatar_data(ancora),
            feriado: self.feriados_com_efeito_em(dia).into_iter().map(|f| f.nome).next(),
            facultativo: self
                .feriados_em(dia)
                .into_iter()
                .find(|f| f.tipo == TipoFeriado::Facultativo)
                .map(|f| f.nome),
            lider,
            membros,
            entradas,
            efetivo,
        })
    }

    fn plantoes_do_dia(&self, vis: Visibilidade, dia: Date) -> Vec<(PrimitiveDateTime, Plantao)> {
        let mut saida: Vec<(PrimitiveDateTime, Plantao)> = self
            .equipes
            .iter()
            .filter_map(|e| Some((e.horario.intervalo(dia).0, self.plantao(vis, e, dia)?)))
            .collect();
        saida.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.equipe.codigo.cmp(&b.1.equipe.codigo)));
        saida
    }

    fn expediente(&self, vis: Visibilidade, dia: Date) -> ExpedienteDia {
        let feriados = self.feriados_em(dia);
        let datas: Vec<Date> = feriados
            .iter()
            .filter(|f| f.tipo == TipoFeriado::Feriado)
            .filter_map(|f| ler_data(&f.data).ok())
            .collect();
        let dia_util = escala::dia_util(dia, &datas);
        let mut membros: Vec<PessoaNaEscala> = if dia_util {
            self.escalas_em(dia)
                .filter(|e| e.tipo_escala == "expediente_5x2")
                .map(|e| self.pessoa(vis, &e.pessoa_id, Some(e), dia))
                .collect()
        } else {
            Vec::new()
        };
        membros.sort_by(|a, b| a.nome.cmp(&b.nome).then_with(|| a.pessoa_id.cmp(&b.pessoa_id)));
        let entradas = {
            let mut grupo: Vec<&mut PessoaNaEscala> = membros.iter_mut().collect();
            self.excecoes_do_grupo(vis, dia, &mut grupo)
        };
        ExpedienteDia { dia: formatar_data(dia), dia_util, feriados, membros, entradas }
    }
}

/// Quem trabalha de fato num grupo: escalados sem saída mais quem entrou e não saiu.
fn efetivo<'a>(escalados: impl Iterator<Item = &'a PessoaNaEscala>, entradas: &[EntradaPlantao]) -> usize {
    escalados.filter(|p| p.saida.is_none()).count()
        + entradas.iter().filter(|e| e.pessoa.as_ref().is_none_or(|p| p.saida.is_none())).count()
}

/// A pessoa trabalha no plantão (regra única: escala + exceções).
pub fn trabalha_no_plantao(p: &Plantao, pessoa_id: &str) -> bool {
    p.lider.iter().chain(p.membros.iter()).any(|m| m.pessoa_id == pessoa_id && m.saida.is_none())
        || p.entradas
            .iter()
            .filter_map(|e| e.pessoa.as_ref())
            .any(|m| m.pessoa_id == pessoa_id && m.saida.is_none())
}

fn dia_mais(d: Date, n: i64) -> Date {
    d.checked_add(Duration::days(n)).unwrap_or(d)
}

/// Quem trabalha no instante (hora local) e o que vem a seguir.
pub fn agora(conn: &Connection, vis: Visibilidade, em: PrimitiveDateTime) -> Result<Agora, Erro> {
    let carga = Carga::ler(conn)?;
    let dia = em.date();
    let mut em_curso = Vec::new();
    let mut futuros: Vec<(PrimitiveDateTime, Plantao)> = Vec::new();
    for n in -1..=2 {
        for (inicio, p) in carga.plantoes_do_dia(vis, dia_mais(dia, n)) {
            let fim = escala::ler_instante(&p.fim).unwrap_or(inicio);
            if inicio <= em && em < fim {
                em_curso.push(p);
            } else if inicio > em {
                futuros.push((inicio, p));
            }
        }
    }
    let primeiro = futuros.iter().map(|(i, _)| *i).min();
    let a_seguir = futuros.into_iter().filter(|(i, _)| Some(*i) == primeiro).map(|(_, p)| p).collect();
    let expediente = carga.expediente(vis, dia);
    let do_dia: Vec<Plantao> = carga.plantoes_do_dia(vis, dia).into_iter().map(|(_, p)| p).collect();
    let extras_sem_plantao = carga.extras_sem_plantao(vis, dia, &do_dia, &expediente);
    Ok(Agora {
        em: escala::formatar_instante(em),
        fuso: FUSO.into(),
        em_curso,
        a_seguir,
        expediente,
        extras_sem_plantao,
    })
}

/// Plantões que começam no dia e o expediente do dia.
pub fn escala_do_dia(conn: &Connection, vis: Visibilidade, dia: Date) -> Result<EscalaDia, Erro> {
    let carga = Carga::ler(conn)?;
    Ok(carga.escala_do_dia(vis, dia))
}

/// Tipo de dia de trabalho afetado por uma ausência.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum TipoDiaTrabalho {
    Plantao,
    Expediente,
}

/// Um dia em que o vínculo trabalharia pela escala.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DiaDeTrabalho {
    pub data: String,
    pub tipo: TipoDiaTrabalho,
    pub equipe_codigo: Option<String>,
    pub hora_inicio: Option<String>,
    pub hora_fim: Option<String>,
}

/// [HIPÓTESE] período máximo consultado de uma vez (um ano).
pub const MAX_DIAS_CONSULTA: i64 = 366;

/// Dias de `inicio` a `fim` (inclusive) em que o vínculo trabalharia: plantões que **começam**
/// no dia (o noturno da véspera não conta) e expediente em dia útil. Jornada programada não
/// tem dias definidos pela escala e fica de fora.
pub fn dias_do_vinculo(
    conn: &Connection,
    vinculo_id: &str,
    inicio: Date,
    fim: Date,
) -> Result<Vec<DiaDeTrabalho>, Erro> {
    if (fim - inicio).whole_days() >= MAX_DIAS_CONSULTA {
        return Err(Erro::Invalido(format!("período longo demais: no máximo {MAX_DIAS_CONSULTA} dias")));
    }
    let carga = Carga::ler(conn)?;
    Ok(carga.dias_do_vinculo(vinculo_id, inicio, fim))
}

/// Dos vínculos dados, os que trabalhariam no dia pela escala (com as trocas). Lê a escala uma
/// vez só, para listas grandes.
pub fn vinculos_com_dia_de_trabalho(
    conn: &Connection,
    vinculos: &[&str],
    dia: Date,
) -> Result<HashSet<String>, Erro> {
    let carga = Carga::ler(conn)?;
    Ok(vinculos
        .iter()
        .filter(|v| !carga.dias_do_vinculo(v, dia, dia).is_empty())
        .map(|v| (*v).to_string())
        .collect())
}

impl Carga {
    fn dias_do_vinculo(&self, vinculo_id: &str, inicio: Date, fim: Date) -> Vec<DiaDeTrabalho> {
        let carga = self;
        let mut saida = Vec::new();
        let mut dia = inicio;
        while dia <= fim {
            // Troca: o dia cedido sai; o dia assumido entra, no plantão de quem cedeu.
            let trocas_do_dia: Vec<&ExcecaoBd> = carga
                .excecoes
                .iter()
                .filter(|t| t.efeito == EfeitoOcorrencia::Troca && t.cobre_dia(dia))
                .collect();
            if !trocas_do_dia
                .iter()
                .any(|t| t.vinculo_id.as_deref() == Some(vinculo_id) && t.substituto.is_some())
            {
                saida.extend(carga.dias_da_escala(vinculo_id, dia));
            }
            for t in
                trocas_do_dia.iter().filter(|t| t.substituto.as_ref().is_some_and(|(v, _)| v == vinculo_id))
            {
                if let Some(cedente) = t.vinculo_id.as_deref() {
                    saida.extend(carga.dias_da_escala(cedente, dia));
                }
            }
            dia = dia_mais(dia, 1);
        }
        saida
    }

    fn escala_do_dia(&self, vis: Visibilidade, dia: Date) -> EscalaDia {
        let plantoes: Vec<Plantao> = self.plantoes_do_dia(vis, dia).into_iter().map(|(_, p)| p).collect();
        let expediente = self.expediente(vis, dia);
        let extras_sem_plantao = self.extras_sem_plantao(vis, dia, &plantoes, &expediente);
        EscalaDia { dia: formatar_data(dia), plantoes, expediente, extras_sem_plantao }
    }

    /// O dia de trabalho do vínculo pela escala-base (sem exceções), se trabalha no dia.
    fn dias_da_escala(&self, vinculo_id: &str, dia: Date) -> Vec<DiaDeTrabalho> {
        let mut saida = Vec::new();
        for e in self.escalas_previstas_em(dia).filter(|e| e.vinculo_id == vinculo_id) {
            match e.tipo_escala.as_str() {
                "expediente_5x2" => {
                    let feriados: Vec<Date> = self
                        .feriados_com_efeito_em(dia)
                        .iter()
                        .filter_map(|f| ler_data(&f.data).ok())
                        .collect();
                    if escala::dia_util(dia, &feriados) {
                        saida.push(DiaDeTrabalho {
                            data: formatar_data(dia),
                            tipo: TipoDiaTrabalho::Expediente,
                            equipe_codigo: None,
                            hora_inicio: None,
                            hora_fim: None,
                        });
                    }
                }
                "plantao_12x36" => {
                    let Some(eq) = self
                        .equipes
                        .iter()
                        .find(|q| Some(q.referencia.id.as_str()) == e.equipe_id.as_deref())
                    else {
                        continue;
                    };
                    let trabalha = vigencias::vigente(&eq.ancoras, dia)
                        .and_then(|l| texto(&l.valor, 0))
                        .and_then(|a| ler_data(&a).ok())
                        .is_some_and(|a| escala::trabalha_no_dia(dia, a));
                    if trabalha {
                        saida.push(DiaDeTrabalho {
                            data: formatar_data(dia),
                            tipo: TipoDiaTrabalho::Plantao,
                            equipe_codigo: Some(eq.referencia.codigo.clone()),
                            hora_inicio: Some(eq.hora_inicio.clone()),
                            hora_fim: Some(eq.hora_fim.clone()),
                        });
                    }
                }
                _ => {}
            }
        }
        saida
    }
}

/// Pessoas escaladas (plantão que começa no dia ou expediente) em algum destes dias.
pub fn pessoas_escaladas(conn: &Connection, vis: Visibilidade, dias: &[Date]) -> Result<Vec<String>, Erro> {
    let carga = Carga::ler(conn)?;
    let mut ids = Vec::new();
    for &dia in dias {
        for (_, p) in carga.plantoes_do_dia(vis, dia) {
            ids.extend(p.lider.into_iter().chain(p.membros).map(|m| m.pessoa_id));
        }
        ids.extend(carga.expediente(vis, dia).membros.into_iter().map(|m| m.pessoa_id));
    }
    ids.sort();
    ids.dedup();
    Ok(ids)
}

// =============================================================================================
// Calendário do mês (F2, fatia 2)
// =============================================================================================

/// Como a pessoa filtrada está no dia.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct DiaDaPessoa {
    /// Escalada pela escala-base (plantão que começa no dia ou expediente).
    pub escalada: bool,
    /// Trabalha de fato (escala + exceções).
    pub trabalha: bool,
    /// Equipe do plantão em que trabalha ou estava escalada.
    pub equipe_codigo: Option<String>,
    pub saida: Option<SaidaPlantao>,
    pub entrada: Option<MotivoEntrada>,
    pub feriado_trabalhado: bool,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct DiaCalendario {
    pub dia: String,
    pub feriados: Vec<FeriadoVista>,
    /// Plantões que começam no dia (só os da equipe, ou só os da pessoa, se filtrado).
    pub plantoes: Vec<Plantao>,
    /// Expediente do dia (nulo com filtro de equipe, ou se a pessoa não está nele).
    pub expediente: Option<ExpedienteDia>,
    /// Extras do dia sem plantão definido (sem filtro de equipe; com filtro de pessoa, só os dela).
    pub extras_sem_plantao: Vec<EntradaPlantao>,
    /// Só com filtro de pessoa.
    pub pessoa: Option<DiaDaPessoa>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct CalendarioMes {
    /// `AAAA-MM`.
    pub competencia: String,
    pub dias: Vec<DiaCalendario>,
}

fn esta_no_grupo<'a>(
    escalados: impl Iterator<Item = &'a PessoaNaEscala>,
    entradas: &'a [EntradaPlantao],
    pessoa_id: &str,
) -> Option<(&'a PessoaNaEscala, Option<MotivoEntrada>)> {
    escalados.into_iter().find(|p| p.pessoa_id == pessoa_id).map(|p| (p, None)).or_else(|| {
        entradas
            .iter()
            .find_map(|e| e.pessoa.as_ref().filter(|p| p.pessoa_id == pessoa_id).map(|p| (p, Some(e.motivo))))
    })
}

/// Mês inteiro, dia a dia. Filtros: uma equipe, ou uma pessoa (mini-calendário do perfil).
pub fn calendario(
    conn: &Connection,
    vis: Visibilidade,
    competencia: &str,
    equipe_id: Option<&str>,
    pessoa_id: Option<&str>,
) -> Result<CalendarioMes, Erro> {
    let invalida = || Erro::Invalido("competência inválida (use AAAA-MM)".into());
    let primeiro = ler_data(&format!("{competencia}-01")).map_err(|_| invalida())?;
    if competencia.len() != 7 {
        return Err(invalida());
    }
    let carga = Carga::ler(conn)?;
    let mut dias = Vec::new();
    let mut dia = primeiro;
    while dia.month() == primeiro.month() {
        let EscalaDia { plantoes, expediente, extras_sem_plantao, .. } = carga.escala_do_dia(vis, dia);
        let feriados = expediente.feriados.clone();
        let mut plantoes: Vec<Plantao> =
            plantoes.into_iter().filter(|p| equipe_id.is_none_or(|e| p.equipe.id == e)).collect();
        let mut expediente = equipe_id.is_none().then_some(expediente);
        let mut extras = if equipe_id.is_none() { extras_sem_plantao } else { Vec::new() };
        let mut da_pessoa = None;
        if let Some(pid) = pessoa_id {
            let mut achado: Option<DiaDaPessoa> = None;
            plantoes.retain(|p| {
                let Some((m, entrada)) =
                    esta_no_grupo(p.lider.iter().chain(p.membros.iter()), &p.entradas, pid)
                else {
                    return false;
                };
                if achado.as_ref().is_none_or(|a| !a.trabalha) {
                    achado = Some(DiaDaPessoa {
                        escalada: entrada.is_none(),
                        trabalha: trabalha_no_plantao(p, pid),
                        equipe_codigo: Some(p.equipe.codigo.clone()),
                        saida: m.saida.clone(),
                        entrada,
                        feriado_trabalhado: m.feriado_trabalhado,
                    });
                }
                true
            });
            expediente = expediente.filter(|e| {
                let Some((m, entrada)) = esta_no_grupo(e.membros.iter(), &e.entradas, pid) else {
                    return false;
                };
                if achado.as_ref().is_none_or(|a| !a.trabalha) {
                    achado = Some(DiaDaPessoa {
                        escalada: entrada.is_none(),
                        trabalha: m.saida.is_none(),
                        equipe_codigo: None,
                        saida: m.saida.clone(),
                        entrada,
                        feriado_trabalhado: m.feriado_trabalhado,
                    });
                }
                true
            });
            extras.retain(|x| x.pessoa.as_ref().is_some_and(|p| p.pessoa_id == pid));
            if achado.is_none()
                && let Some(x) = extras.first().and_then(|x| x.pessoa.as_ref())
            {
                achado = Some(DiaDaPessoa {
                    escalada: false,
                    trabalha: x.saida.is_none(),
                    equipe_codigo: None,
                    saida: x.saida.clone(),
                    entrada: Some(MotivoEntrada::Extra),
                    feriado_trabalhado: x.feriado_trabalhado,
                });
            }
            // Folga, mas com ocorrência (atestado em dia de folga, feriado trabalhado…).
            da_pessoa = Some(achado.unwrap_or_else(|| {
                let p = carga.pessoa(vis, pid, None, dia);
                DiaDaPessoa {
                    escalada: false,
                    trabalha: false,
                    equipe_codigo: None,
                    saida: p.saida,
                    entrada: None,
                    feriado_trabalhado: p.feriado_trabalhado,
                }
            }));
        }
        dias.push(DiaCalendario {
            dia: formatar_data(dia),
            feriados,
            plantoes,
            expediente,
            extras_sem_plantao: extras,
            pessoa: da_pessoa,
        });
        dia = dia_mais(dia, 1);
    }
    Ok(CalendarioMes { competencia: competencia.to_string(), dias })
}

// =============================================================================================
// Para a troca (F2, fatia 2)
// =============================================================================================

/// Onde a pessoa trabalharia no dia pela escala-base: o plantão (que começa no dia) ou o expediente.
pub(crate) struct PostoDoDia {
    pub vinculo_id: String,
    pub plantao: Option<Plantao>,
}

/// Escala + exceções carregadas uma vez, para a prévia da troca.
pub(crate) struct Quadro(Carga);

impl Quadro {
    pub(crate) fn ler(conn: &Connection) -> Result<Self, Erro> {
        Ok(Quadro(Carga::ler(conn)?))
    }

    pub(crate) fn nome(&self, pessoa_id: &str) -> String {
        self.0.nome(pessoa_id)
    }

    /// Plantões que começam no dia, com as exceções.
    pub(crate) fn plantoes_do_dia(&self, vis: Visibilidade, dia: Date) -> Vec<Plantao> {
        self.0.plantoes_do_dia(vis, dia).into_iter().map(|(_, p)| p).collect()
    }

    /// Posto da pessoa no dia pela escala-base; `None` se não trabalha no dia.
    pub(crate) fn posto(&self, vis: Visibilidade, pessoa_id: &str, dia: Date) -> Option<PostoDoDia> {
        for (_, p) in self.0.plantoes_do_dia(vis, dia) {
            if let Some(m) = p.lider.iter().chain(p.membros.iter()).find(|m| m.pessoa_id == pessoa_id) {
                let vinculo_id = m.vinculo_id.clone()?;
                return Some(PostoDoDia { vinculo_id, plantao: Some(p) });
            }
        }
        let e = self.0.expediente(vis, dia);
        e.membros
            .iter()
            .find(|m| m.pessoa_id == pessoa_id)
            .and_then(|m| m.vinculo_id.clone())
            .map(|vinculo_id| PostoDoDia { vinculo_id, plantao: None })
    }

    /// Plantões que começam de `dia - 1` a `dia + 1` e em que a pessoa trabalha de fato.
    pub(crate) fn plantoes_da_pessoa(&self, vis: Visibilidade, pessoa_id: &str, dia: Date) -> Vec<Plantao> {
        (-1..=1)
            .flat_map(|n| self.0.plantoes_do_dia(vis, dia_mais(dia, n)))
            .map(|(_, p)| p)
            .filter(|p| trabalha_no_plantao(p, pessoa_id))
            .collect()
    }

    /// A pessoa trabalha no expediente do dia (escala + exceções).
    pub(crate) fn no_expediente(&self, vis: Visibilidade, pessoa_id: &str, dia: Date) -> bool {
        let e = self.0.expediente(vis, dia);
        e.membros.iter().any(|m| m.pessoa_id == pessoa_id && m.saida.is_none())
            || e.entradas.iter().filter_map(|x| x.pessoa.as_ref()).any(|m| m.pessoa_id == pessoa_id)
    }

    /// Saída registrada da pessoa no dia (falta, atestado…), vista pelo papel.
    pub(crate) fn saida(&self, vis: Visibilidade, pessoa_id: &str, dia: Date) -> Option<SaidaPlantao> {
        self.0.pessoa(vis, pessoa_id, None, dia).saida
    }
}
