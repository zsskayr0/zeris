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

    // Vínculos (menos os externos eventuais, que não têm trajetória na casa).
    let mut stmt = conn.prepare_cached(
        "SELECT v.id, v.pessoa_id, p.nome, v.matricula, v.inicio, v.encerramento, v.encerramento_desconhecido
         FROM vinculo v JOIN pessoa p ON p.id = v.pessoa_id
         WHERE p.mesclada_em IS NULL AND v.tipo <> 'externo_extra'
           AND (?1 IS NULL OR v.pessoa_id = ?1)",
    )?;
    let vinculos: Vec<VinculoLinha> = stmt
        .query_map([f.pessoa.as_deref()], |r| {
            Ok(VinculoLinha {
                id: r.get(0)?,
                pessoa_id: r.get(1)?,
                nome: r.get(2)?,
                matricula: r.get(3)?,
                inicio: r.get(4)?,
                encerramento: r.get(5)?,
                encerramento_desconhecido: r.get::<_, i64>(6)? == 1,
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
        |r| Ok((nome_escala(&r.get::<_, String>(3)?, r.get::<_, Option<String>>(4)?.as_deref()), None)),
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
