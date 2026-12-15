//! Linha do tempo geral: a trajetória de todo mundo numa lista só, do evento mais recente para o
//! mais antigo.
//!
//! A fonte são as vigências (cargo, escala, departamento, salário individual), as datas do vínculo
//! e as ocorrências de férias e afastamento. **Não** usa a auditoria: o evento é o fato, com a data
//! em que aconteceu, e a correção de um cadastro não é evento.
//!
//! Tudo é lido em consultas por tabela (nunca uma por pessoa) e montado em memória.

use std::collections::HashMap;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use zeris_dominio::{ClasseSensibilidade, formatar_data, ler_data};

use crate::apuracao::rs;
use crate::erro::Erro;
use crate::pessoas::{Visibilidade, data_opcional, inicio_a_confirmar};
use crate::relogio;

pub const POR_PAGINA_PADRAO: u32 = 50;
pub const POR_PAGINA_MAXIMO: u32 = 200;

/// O que aconteceu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum TipoEvento {
    Admissao,
    Readmissao,
    Desligamento,
    Cargo,
    Escala,
    Departamento,
    Salario,
    FeriasInicio,
    FeriasFim,
    AfastamentoInicio,
    AfastamentoFim,
}

impl TipoEvento {
    fn de_str(s: &str) -> Option<Vec<Self>> {
        use TipoEvento::*;
        Some(match s {
            "admissao" => vec![Admissao],
            "readmissao" => vec![Readmissao],
            "desligamento" => vec![Desligamento],
            "cargo" => vec![Cargo],
            "escala" => vec![Escala],
            "departamento" => vec![Departamento],
            "salario" => vec![Salario],
            "ferias_inicio" => vec![FeriasInicio],
            "ferias_fim" => vec![FeriasFim],
            "afastamento_inicio" => vec![AfastamentoInicio],
            "afastamento_fim" => vec![AfastamentoFim],
            // Grupos, para o filtro da tela.
            "ferias" => vec![FeriasInicio, FeriasFim],
            "afastamento" => vec![AfastamentoInicio, AfastamentoFim],
            _ => return None,
        })
    }

    fn codigo(self) -> &'static str {
        use TipoEvento::*;
        match self {
            Admissao => "admissao",
            Readmissao => "readmissao",
            Desligamento => "desligamento",
            Cargo => "cargo",
            Escala => "escala",
            Departamento => "departamento",
            Salario => "salario",
            FeriasInicio => "ferias_inicio",
            FeriasFim => "ferias_fim",
            AfastamentoInicio => "afastamento_inicio",
            AfastamentoFim => "afastamento_fim",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct PessoaDoEvento {
    pub id: String,
    pub nome: String,
    pub matricula: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct EventoLinhaDoTempo {
    /// Estável entre chamadas; serve de chave na tela.
    pub id: String,
    /// `AAAA-MM-DD`: o dia em que o fato aconteceu.
    pub data: String,
    pub tipo: TipoEvento,
    pub pessoa: PessoaDoEvento,
    pub vinculo_id: String,
    /// Texto curto, pronto para mostrar.
    pub texto: String,
    /// Valor anterior (mudança de cargo, escala, departamento ou salário). Nulo na primeira
    /// definição.
    pub antes: Option<String>,
    /// Valor novo. Nulo quando o valor deixa de existir (ex.: fim do salário individual).
    pub depois: Option<String>,
    /// Data depois de hoje: mudança agendada ou fim de férias futuro.
    pub futuro: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct PaginaLinhaDoTempo {
    pub itens: Vec<EventoLinhaDoTempo>,
    pub total: i64,
    pub pagina: u32,
    pub por_pagina: u32,
}

#[derive(Debug, Clone, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct FiltroLinhaDoTempo {
    /// Primeiro dia (inclusive), `AAAA-MM-DD`.
    #[serde(default)]
    pub de: Option<String>,
    /// Último dia (inclusive), `AAAA-MM-DD`.
    #[serde(default)]
    pub ate: Option<String>,
    /// Tipos separados por vírgula: `admissao`, `readmissao`, `desligamento`, `cargo`, `escala`,
    /// `departamento`, `salario`, `ferias_inicio`, `ferias_fim`, `afastamento_inicio`,
    /// `afastamento_fim`, ou os grupos `ferias` e `afastamento`.
    #[serde(default)]
    pub tipos: Option<String>,
    /// Id do departamento: o vínculo estava nele na data, ou o evento é a entrada ou a saída dele.
    #[serde(default)]
    pub departamento: Option<String>,
    /// Id da pessoa.
    #[serde(default)]
    pub pessoa: Option<String>,
    #[serde(default)]
    pub pagina: Option<u32>,
    #[serde(default)]
    pub por_pagina: Option<u32>,
}

struct VinculoLinha {
    id: String,
    pessoa_id: String,
    nome: String,
    matricula: Option<i64>,
    inicio: Option<String>,
    encerramento: Option<String>,
    encerramento_desconhecido: bool,
    ultima_informacao: Option<String>,
    tipo: String,
}

/// Linha de uma série: valor em texto e, no departamento, o id.
struct Trecho {
    inicio: String,
    fim: Option<String>,
    texto: String,
    id: Option<String>,
}

type Series = HashMap<String, Vec<Trecho>>;

fn trechos(
    conn: &Connection,
    sql: &str,
    valor: impl Fn(&rusqlite::Row<'_>) -> rusqlite::Result<(String, Option<String>)>,
) -> Result<Series, Erro> {
    let mut stmt = conn.prepare_cached(sql)?;
    let mut saida: Series = HashMap::new();
    let mut linhas = stmt.query([])?;
    while let Some(r) = linhas.next()? {
        let (texto, id) = valor(r)?;
        saida.entry(r.get(0)?).or_default().push(Trecho { inicio: r.get(1)?, fim: r.get(2)?, texto, id });
    }
    Ok(saida)
}

fn nome_escala(tipo: &str, equipe: Option<&str>) -> String {
    match (tipo, equipe) {
        ("plantao_12x36", Some(e)) => format!("Plantão 12x36 {e}"),
        ("plantao_12x36", None) => "Plantão 12x36".into(),
        ("expediente_5x2", _) => "Expediente 5x2".into(),
        ("jornada_programada", _) => "Jornada programada".into(),
        (outro, _) => outro.to_string(),
    }
}

fn parse_tipos(s: Option<&str>) -> Result<Option<Vec<TipoEvento>>, Erro> {
    let Some(s) = s.map(str::trim).filter(|s| !s.is_empty()) else { return Ok(None) };
    let mut tipos = Vec::new();
    for parte in s.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        tipos.extend(
            TipoEvento::de_str(parte).ok_or_else(|| Erro::Invalido(format!("tipo desconhecido: {parte}")))?,
        );
    }
    Ok(Some(tipos))
}

struct Evento {
    e: EventoLinhaDoTempo,
    /// Departamentos que o evento toca (a entrada ou a saída), para o filtro.
    departamentos: Vec<String>,
}

/// Eventos da série de um vínculo. A primeira linha que começa junto com o vínculo é o valor
/// inicial e não é evento; as outras são mudanças.
fn eventos_da_serie(
    v: &VinculoLinha,
    tipo: TipoEvento,
    rotulo: &str,
    linhas: &[Trecho],
    saida: &mut Vec<Evento>,
    hoje: &str,
    n: &mut usize,
) {
    let marca = formatar_data(inicio_a_confirmar());
    // O fim do vínculo, exclusivo: o último dia mais um. Linha que acaba aí não é evento.
    let fim_vinculo = v
        .encerramento
        .as_deref()
        .and_then(|e| ler_data(e).ok())
        .and_then(|d| d.next_day())
        .map(formatar_data);
    let abre_com_o_vinculo =
        |l: &Trecho| l.inicio == marca || v.inicio.as_deref().is_none_or(|i| l.inicio.as_str() <= i);
    let mut emitir = |data: &str, antes: Option<&Trecho>, depois: Option<&Trecho>| {
        let texto = match (antes, depois) {
            (Some(a), Some(d)) => format!("{rotulo}: {} → {}", a.texto, d.texto),
            (None, Some(d)) => format!("{rotulo} definido: {}", d.texto),
            (Some(a), None) => format!("{rotulo} encerrado: {}", a.texto),
            (None, None) => return,
        };
        *n += 1;
        saida.push(Evento {
            departamentos: [antes, depois].into_iter().flatten().filter_map(|t| t.id.clone()).collect(),
            e: EventoLinhaDoTempo {
                id: format!("{}:{}:{}:{}", v.id, tipo.codigo(), data, n),
                data: data.to_string(),
                tipo,
                pessoa: PessoaDoEvento {
                    id: v.pessoa_id.clone(),
                    nome: v.nome.clone(),
                    matricula: v.matricula,
                },
                vinculo_id: v.id.clone(),
                texto,
                antes: antes.map(|a| a.texto.clone()),
                depois: depois.map(|d| d.texto.clone()),
                futuro: data > hoje,
            },
        });
    };
    for (i, l) in linhas.iter().enumerate() {
        let anterior =
            i.checked_sub(1).map(|j| &linhas[j]).filter(|a| a.fim.as_deref() == Some(l.inicio.as_str()));
        let inicial = i == 0 && tipo != TipoEvento::Salario && abre_com_o_vinculo(l);
        if !inicial && l.inicio != marca {
            emitir(&l.inicio, anterior, Some(l));
        }
        if let Some(fim) = l.fim.as_deref() {
            let segue = linhas.get(i + 1).is_some_and(|p| p.inicio == fim);
            if !segue && fim_vinculo.as_deref() != Some(fim) {
                emitir(fim, Some(l), None);
            }
        }
    }
}

struct Dados {
    vinculos: Vec<VinculoLinha>,
    cargo: Series,
    escala: Series,
    departamento: Series,
    salario: Series,
}

/// Vínculos e séries de todos, uma consulta por tabela. Salário individual só para quem vê
/// remuneração.
fn carregar(conn: &Connection, vis: Visibilidade, pessoa: Option<&str>) -> Result<Dados, Erro> {
    // Vínculos (menos os externos eventuais, que não têm trajetória na casa).
    let mut stmt = conn.prepare_cached(
        "SELECT v.id, v.pessoa_id, p.nome, v.matricula, v.inicio, v.encerramento, v.encerramento_desconhecido,
                v.ultima_informacao, v.tipo
         FROM vinculo v JOIN pessoa p ON p.id = v.pessoa_id
         WHERE p.mesclada_em IS NULL AND v.tipo <> 'externo_extra'
           AND (?1 IS NULL OR v.pessoa_id = ?1)",
    )?;
    let vinculos: Vec<VinculoLinha> = stmt
        .query_map([pessoa], |r| {
            Ok(VinculoLinha {
                id: r.get(0)?,
                pessoa_id: r.get(1)?,
                nome: r.get(2)?,
                matricula: r.get(3)?,
                inicio: r.get(4)?,
                encerramento: r.get(5)?,
                encerramento_desconhecido: r.get::<_, i64>(6)? == 1,
                ultima_informacao: r.get(7)?,
                tipo: r.get(8)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    drop(stmt);

    let cargo = trechos(
        conn,
        "SELECT x.vinculo_id, x.inicio, x.fim, c.nome FROM vinculo_cargo x JOIN cargo c ON c.id = x.cargo_id
         ORDER BY x.vinculo_id, x.inicio",
        |r| Ok((r.get(3)?, None)),
    )?;
    let escala = trechos(
        conn,
        "SELECT x.vinculo_id, x.inicio, x.fim, x.tipo_escala, q.codigo FROM vinculo_escala x
         LEFT JOIN equipe q ON q.id = x.equipe_id ORDER BY x.vinculo_id, x.inicio",
        |r| {
            let codigo: Option<String> = r.get(4)?;
            Ok((nome_escala(&r.get::<_, String>(3)?, codigo.as_deref()), codigo))
        },
    )?;
    let departamento = trechos(
        conn,
        "SELECT x.vinculo_id, x.inicio, x.fim, d.nome, d.id FROM vinculo_departamento x
         JOIN departamento d ON d.id = x.departamento_id ORDER BY x.vinculo_id, x.inicio",
        |r| Ok((r.get(3)?, Some(r.get(4)?))),
    )?;
    let salario = if vis.remuneracao {
        trechos(
            conn,
            "SELECT vinculo_id, inicio, fim, valor_centavos FROM vinculo_salario_excecao ORDER BY vinculo_id, inicio",
            |r| Ok((rs(r.get(3)?), None)),
        )?
    } else {
        Series::new()
    };
    Ok(Dados { vinculos, cargo, escala, departamento, salario })
}

/// Linha do tempo de todos, filtrada e paginada.
pub fn listar(
    conn: &Connection,
    vis: Visibilidade,
    f: &FiltroLinhaDoTempo,
) -> Result<PaginaLinhaDoTempo, Erro> {
    let hoje = formatar_data(relogio::hoje());
    let de = data_opcional(f.de.as_deref(), "de")?.map(formatar_data);
    let ate = data_opcional(f.ate.as_deref(), "até")?.map(formatar_data);
    let tipos = parse_tipos(f.tipos.as_deref())?;
    let pagina = f.pagina.unwrap_or(1).max(1);
    let por_pagina = f.por_pagina.unwrap_or(POR_PAGINA_PADRAO).clamp(1, POR_PAGINA_MAXIMO);

    let Dados { vinculos, cargo, escala, departamento, salario } = carregar(conn, vis, f.pessoa.as_deref())?;

    // Admissão ou readmissão: readmissão quando a pessoa já tinha outro vínculo encerrado antes.
    let mut por_pessoa: HashMap<&str, Vec<&VinculoLinha>> = HashMap::new();
    for v in &vinculos {
        por_pessoa.entry(v.pessoa_id.as_str()).or_default().push(v);
    }
    // Quando o filtro é por pessoa já vieram só os vínculos dela; para readmissão basta isso.
    let mut eventos: Vec<Evento> = Vec::new();
    let mut n = 0usize;
    let mut novo =
        |v: &VinculoLinha, tipo: TipoEvento, data: &str, texto: &str, eventos: &mut Vec<Evento>| {
            n += 1;
            eventos.push(Evento {
                departamentos: Vec::new(),
                e: EventoLinhaDoTempo {
                    id: format!("{}:{}:{}:{}", v.id, tipo.codigo(), data, n),
                    data: data.to_string(),
                    tipo,
                    pessoa: PessoaDoEvento {
                        id: v.pessoa_id.clone(),
                        nome: v.nome.clone(),
                        matricula: v.matricula,
                    },
                    vinculo_id: v.id.clone(),
                    texto: texto.to_string(),
                    antes: None,
                    depois: None,
                    futuro: data > hoje.as_str(),
                },
            });
        };
    for v in &vinculos {
        if let Some(inicio) = v.inicio.as_deref() {
            let readmitido = por_pessoa[v.pessoa_id.as_str()]
                .iter()
                .any(|o| o.id != v.id && o.encerramento.as_deref().is_some_and(|e| e < inicio));
            if readmitido {
                novo(v, TipoEvento::Readmissao, inicio, "Readmissão", &mut eventos);
            } else {
                novo(v, TipoEvento::Admissao, inicio, "Admissão", &mut eventos);
            }
        }
        if let Some(fim) = v.encerramento.as_deref().filter(|_| !v.encerramento_desconhecido) {
            novo(v, TipoEvento::Desligamento, fim, "Desligamento", &mut eventos);
        }
    }
    let mut n_serie = 0usize;
    for v in &vinculos {
        for (tipo, rotulo, serie) in [
            (TipoEvento::Cargo, "Cargo", &cargo),
            (TipoEvento::Escala, "Escala", &escala),
            (TipoEvento::Departamento, "Departamento", &departamento),
            (TipoEvento::Salario, "Salário individual", &salario),
        ] {
            if let Some(linhas) = serie.get(&v.id) {
                eventos_da_serie(v, tipo, rotulo, linhas, &mut eventos, &hoje, &mut n_serie);
            }
        }
    }

    // Férias e afastamentos: o tipo (nome) só aparece para quem vê a classe dele.
    let por_id: HashMap<&str, &VinculoLinha> = vinculos.iter().map(|v| (v.id.as_str(), v)).collect();
    let mut stmt = conn.prepare_cached(
        "SELECT o.id, o.vinculo_id, t.nome, t.classe_sensibilidade, t.efeito, o.inicio, o.fim
         FROM ocorrencia o JOIN ocorrencia_tipo t ON t.id = o.tipo_id
         WHERE o.excluida_em IS NULL AND t.efeito IN ('ferias', 'afastamento')",
    )?;
    let mut linhas = stmt.query([])?;
    while let Some(r) = linhas.next()? {
        let vinculo_id: String = r.get(1)?;
        let Some(v) = por_id.get(vinculo_id.as_str()) else { continue };
        let (nome_tipo, classe, efeito): (String, String, String) = (r.get(2)?, r.get(3)?, r.get(4)?);
        let (inicio, fim): (String, Option<String>) = (r.get(5)?, r.get(6)?);
        let visivel = classe.parse::<ClasseSensibilidade>().ok().is_some_and(|c| vis.ve(c));
        let (ini_tipo, fim_tipo, base) = if efeito == "ferias" {
            (TipoEvento::FeriasInicio, TipoEvento::FeriasFim, "férias")
        } else {
            (TipoEvento::AfastamentoInicio, TipoEvento::AfastamentoFim, "afastamento")
        };
        let texto = |prefixo: &str| {
            let t = format!("{prefixo} {base}");
            let t = t[..1].to_uppercase() + &t[1..];
            if visivel && nome_tipo.to_lowercase() != base { format!("{t}: {nome_tipo}") } else { t }
        };
        let (a, b) = if efeito == "ferias" { ("início das", "fim das") } else { ("início do", "fim do") };
        novo(v, ini_tipo, &inicio, &texto(a), &mut eventos);
        if let Some(fim) = fim {
            novo(v, fim_tipo, &fim, &texto(b), &mut eventos);
        }
    }

    // Filtros, ordem e página.
    let dept_em = |v_id: &str, data: &str| -> Option<&str> {
        departamento
            .get(v_id)?
            .iter()
            .find(|t| t.inicio.as_str() <= data && t.fim.as_deref().is_none_or(|f| data < f))
            .and_then(|t| t.id.as_deref())
    };
    eventos.retain(|ev| {
        let e = &ev.e;
        de.as_deref().is_none_or(|d| e.data.as_str() >= d)
            && ate.as_deref().is_none_or(|a| e.data.as_str() <= a)
            && tipos.as_ref().is_none_or(|t| t.contains(&e.tipo))
            && f.departamento.as_deref().is_none_or(|d| {
                dept_em(&e.vinculo_id, &e.data) == Some(d) || ev.departamentos.iter().any(|x| x == d)
            })
    });
    eventos.sort_by(|a, b| {
        b.e.data
            .cmp(&a.e.data)
            .then_with(|| a.e.pessoa.nome.cmp(&b.e.pessoa.nome))
            .then_with(|| a.e.id.cmp(&b.e.id))
    });
    let total = eventos.len() as i64;
    let itens = eventos
        .into_iter()
        .skip(((pagina - 1) * por_pagina) as usize)
        .take(por_pagina as usize)
        .map(|e| e.e)
        .collect();
    Ok(PaginaLinhaDoTempo { itens, total, pagina, por_pagina })
}

// =============================================================================================
// Faixas (Gantt)
// =============================================================================================

/// O que a faixa mostra.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum TipoFaixa {
    Vinculo,
    Cargo,
    Escala,
    Departamento,
    Salario,
    Ferias,
    Afastamento,
}

impl TipoFaixa {
    fn de_str(s: &str) -> Option<Self> {
        Some(match s {
            "vinculo" => Self::Vinculo,
            "cargo" => Self::Cargo,
            "escala" => Self::Escala,
            "departamento" => Self::Departamento,
            "salario" => Self::Salario,
            "ferias" => Self::Ferias,
            "afastamento" => Self::Afastamento,
            _ => return None,
        })
    }
}

/// Um intervalo na vida da pessoa na casa.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Faixa {
    pub tipo: TipoFaixa,
    /// Texto pronto para mostrar: tipo de vínculo, nome do cargo, escala, departamento, salário,
    /// "Férias"; no afastamento, o nome do tipo ("Afastamento" para quem não vê a classe dele).
    pub valor: String,
    pub vinculo_id: String,
    /// Primeiro dia (`AAAA-MM-DD`). Nulo: desde a admissão, que ainda não foi informada (D47).
    pub inicio: Option<String>,
    /// Último dia, inclusive. Nulo: aberto (vigente, ou afastamento sem volta).
    pub fim: Option<String>,
    /// Código da equipe (`PL1D`…) nas faixas de escala de plantão; nulo nas demais.
    pub equipe: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct PessoaFaixas {
    pub pessoa: PessoaDoEvento,
    /// Primeira admissão da pessoa, se alguma foi informada.
    pub admissao: Option<String>,
    /// Último dia, se a pessoa não tem nenhum vínculo aberto.
    pub desligamento: Option<String>,
    /// Departamento hoje (para ordenar).
    pub departamento: Option<String>,
    /// Código do plantão vigente hoje, ou o último que a pessoa teve (para agrupar).
    pub equipe: Option<String>,
    pub faixas: Vec<Faixa>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ListaFaixas {
    /// Por nome.
    pub pessoas: Vec<PessoaFaixas>,
}

#[derive(Debug, Clone, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct FiltroFaixas {
    /// Primeiro dia da janela (inclusive); só entram as faixas que a tocam.
    #[serde(default)]
    pub de: Option<String>,
    /// Último dia da janela (inclusive).
    #[serde(default)]
    pub ate: Option<String>,
    /// Tipos de faixa separados por vírgula: `vinculo`, `cargo`, `escala`, `departamento`,
    /// `salario`, `ferias`, `afastamento`. Sem o filtro, todos.
    #[serde(default)]
    pub tipos: Option<String>,
    /// Id do departamento: só quem esteve nele na janela (mostra todas as faixas dessa pessoa).
    #[serde(default)]
    pub departamento: Option<String>,
    /// Id da pessoa.
    #[serde(default)]
    pub pessoa: Option<String>,
}

fn rotulo_vinculo(tipo: &str) -> String {
    match tipo {
        "clt" => "CLT",
        "informal" => "Informal",
        "contrato" => "Contrato",
        outro => outro,
    }
    .to_string()
}

/// A faixa `[inicio, fim]` (inclusive; nulo = sem limite) toca a janela `[de, ate]`?
fn toca(inicio: Option<&str>, fim: Option<&str>, de: Option<&str>, ate: Option<&str>) -> bool {
    fim.zip(de).is_none_or(|(f, d)| f >= d) && inicio.zip(ate).is_none_or(|(i, a)| i <= a)
}

/// Último dia (inclusive) de uma linha de série, que guarda o fim exclusivo.
fn ultimo_dia(fim_exclusivo: Option<&str>) -> Option<String> {
    fim_exclusivo.and_then(|f| ler_data(f).ok()).and_then(|d| d.previous_day()).map(formatar_data)
}

/// Faixas de todos, por pessoa, em ordem de nome. As mesmas regras de visibilidade da lista de
/// eventos: salário só para quem vê remuneração; o tipo do afastamento só para quem vê a classe.
pub fn faixas(conn: &Connection, vis: Visibilidade, f: &FiltroFaixas) -> Result<ListaFaixas, Erro> {
    let hoje = formatar_data(relogio::hoje());
    let marca = formatar_data(inicio_a_confirmar());
    let de = data_opcional(f.de.as_deref(), "de")?.map(formatar_data);
    let ate = data_opcional(f.ate.as_deref(), "até")?.map(formatar_data);
    let tipos: Option<Vec<TipoFaixa>> = match f.tipos.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        None => None,
        Some(s) => Some(
            s.split(',')
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .map(|p| {
                    TipoFaixa::de_str(p).ok_or_else(|| Erro::Invalido(format!("tipo desconhecido: {p}")))
                })
                .collect::<Result<_, _>>()?,
        ),
    };
    let Dados { vinculos, cargo, escala, departamento, salario } = carregar(conn, vis, f.pessoa.as_deref())?;
    let (de_s, ate_s) = (de.as_deref(), ate.as_deref());

    let mut por_vinculo: HashMap<String, Vec<Faixa>> = HashMap::new();
    let mut empilhar = |v: &VinculoLinha,
                        tipo: TipoFaixa,
                        valor: String,
                        inicio: Option<String>,
                        fim: Option<String>,
                        equipe: Option<String>| {
        por_vinculo.entry(v.id.clone()).or_default().push(Faixa {
            tipo,
            valor,
            vinculo_id: v.id.clone(),
            inicio,
            fim,
            equipe,
        });
    };
    for v in &vinculos {
        let fim =
            if v.encerramento_desconhecido { v.ultima_informacao.clone() } else { v.encerramento.clone() };
        empilhar(v, TipoFaixa::Vinculo, rotulo_vinculo(&v.tipo), v.inicio.clone(), fim, None);
        for (tipo, serie) in [
            (TipoFaixa::Cargo, &cargo),
            (TipoFaixa::Escala, &escala),
            (TipoFaixa::Departamento, &departamento),
            (TipoFaixa::Salario, &salario),
        ] {
            for l in serie.get(&v.id).into_iter().flatten() {
                let inicio = (l.inicio != marca).then(|| l.inicio.clone());
                let equipe = if tipo == TipoFaixa::Escala { l.id.clone() } else { None };
                empilhar(v, tipo, l.texto.clone(), inicio, ultimo_dia(l.fim.as_deref()), equipe);
            }
        }
    }

    // Férias e afastamentos.
    let por_id: HashMap<&str, &VinculoLinha> = vinculos.iter().map(|v| (v.id.as_str(), v)).collect();
    let mut stmt = conn.prepare_cached(
        "SELECT o.vinculo_id, t.nome, t.classe_sensibilidade, t.efeito, o.inicio, o.fim
         FROM ocorrencia o JOIN ocorrencia_tipo t ON t.id = o.tipo_id
         WHERE o.excluida_em IS NULL AND t.efeito IN ('ferias', 'afastamento')",
    )?;
    let mut linhas = stmt.query([])?;
    while let Some(r) = linhas.next()? {
        let vinculo_id: String = r.get(0)?;
        let Some(v) = por_id.get(vinculo_id.as_str()) else { continue };
        let (nome_tipo, classe, efeito): (String, String, String) = (r.get(1)?, r.get(2)?, r.get(3)?);
        let (inicio, fim): (String, Option<String>) = (r.get(4)?, r.get(5)?);
        if efeito == "ferias" {
            empilhar(v, TipoFaixa::Ferias, "Férias".into(), Some(inicio), fim, None);
        } else {
            let visivel = classe.parse::<ClasseSensibilidade>().ok().is_some_and(|c| vis.ve(c));
            let valor = if visivel { nome_tipo } else { "Afastamento".into() };
            empilhar(v, TipoFaixa::Afastamento, valor, Some(inicio), fim, None);
        }
    }
    drop(linhas);
    drop(stmt);

    // Por pessoa.
    let mut por_pessoa: HashMap<&str, Vec<&VinculoLinha>> = HashMap::new();
    for v in &vinculos {
        por_pessoa.entry(v.pessoa_id.as_str()).or_default().push(v);
    }
    let mut pessoas = Vec::new();
    for (pid, vs) in por_pessoa {
        let mut todas: Vec<Faixa> =
            vs.iter().flat_map(|v| por_vinculo.remove(v.id.as_str()).unwrap_or_default()).collect();
        if let Some(d) = f.departamento.as_deref() {
            let esteve = vs.iter().any(|v| {
                departamento.get(&v.id).into_iter().flatten().any(|l| {
                    l.id.as_deref() == Some(d)
                        && toca(
                            (l.inicio != marca).then_some(l.inicio.as_str()),
                            ultimo_dia(l.fim.as_deref()).as_deref(),
                            de_s,
                            ate_s,
                        )
                })
            });
            if !esteve {
                continue;
            }
        }
        todas.retain(|x| {
            tipos.as_ref().is_none_or(|t| t.contains(&x.tipo))
                && toca(x.inicio.as_deref(), x.fim.as_deref(), de_s, ate_s)
        });
        if todas.is_empty() {
            continue;
        }
        todas.sort_by(|a, b| {
            (a.inicio.as_deref().unwrap_or(""), (a.tipo as u8), &a.vinculo_id).cmp(&(
                b.inicio.as_deref().unwrap_or(""),
                (b.tipo as u8),
                &b.vinculo_id,
            ))
        });
        let principal = vs
            .iter()
            .max_by_key(|v| (v.encerramento.is_none(), v.inicio.clone().unwrap_or_default()))
            .unwrap();
        let aberto = vs.iter().any(|v| v.encerramento.is_none() && !v.encerramento_desconhecido);
        let depto_hoje = vs.iter().find_map(|v| {
            departamento.get(&v.id)?.iter().find_map(|l| {
                (l.inicio.as_str() <= hoje.as_str() && l.fim.as_deref().is_none_or(|x| hoje.as_str() < x))
                    .then(|| l.texto.clone())
            })
        });
        // Plantão de hoje; sem ele, o último que teve.
        let equipe = {
            let todos: Vec<&Trecho> = vs
                .iter()
                .flat_map(|v| escala.get(&v.id).into_iter().flatten())
                .filter(|l| l.id.is_some())
                .collect();
            todos
                .iter()
                .find(|l| {
                    l.inicio.as_str() <= hoje.as_str() && l.fim.as_deref().is_none_or(|x| hoje.as_str() < x)
                })
                .or_else(|| todos.iter().max_by_key(|l| l.inicio.as_str()))
                .and_then(|l| l.id.clone())
        };
        pessoas.push(PessoaFaixas {
            pessoa: PessoaDoEvento {
                id: pid.to_string(),
                nome: principal.nome.clone(),
                matricula: principal.matricula,
            },
            admissao: vs.iter().filter_map(|v| v.inicio.clone()).min(),
            desligamento: if aberto {
                None
            } else {
                vs.iter()
                    .filter_map(|v| {
                        if v.encerramento_desconhecido {
                            v.ultima_informacao.clone()
                        } else {
                            v.encerramento.clone()
                        }
                    })
                    .max()
            },
            departamento: depto_hoje,
            equipe,
            faixas: todas,
        });
    }
    pessoas.sort_by(|a, b| {
        a.pessoa
            .nome
            .to_lowercase()
            .cmp(&b.pessoa.nome.to_lowercase())
            .then_with(|| a.pessoa.id.cmp(&b.pessoa.id))
    });
    Ok(ListaFaixas { pessoas })
}
