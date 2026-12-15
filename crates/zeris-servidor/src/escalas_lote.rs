//! `zeris escalas estender-inicio --desde AAAA-MM-DD [--equipe COD ...] [--simular] --usuario U`
//! (auditado com `origem = cli`).
//!
//! Corrige o começo do histórico quando a base nasceu depois da data em que o fechamento precisa
//! de escala e âncora (ex.: escalas a partir de 15/12 e âncoras a partir de 08/12, com dezembro
//! inteiro a apurar):
//!
//! 1. **Âncora**: se a primeira âncora da equipe começa depois de `desde`, o `inicio` vai para
//!    `desde`, mantendo `data_ancora` (o ciclo não muda de fase).
//! 2. **Escala do vínculo**: se a primeira linha de `vinculo_escala` de um vínculo aberto começa
//!    depois de `desde`, vai para `max(desde, admissão)`, com o mesmo valor (tipo, equipe, turno).
//!    Quem não tem nenhuma escala não é tocado: sai na lista como "sem escala, a definir".
//!
//! No modo `--desde-admissao` cada vínculo aberto e ativo (nem desligado, nem afastado hoje)
//! começa na própria admissão, e a âncora da equipe, na menor admissão entre eles; sem data de
//! admissão (D47) o vínculo não é mexido ("admissão a confirmar").
//!
//! Tudo numa transação; as correções são auditadas como `correcao` (operação `inicio`).

use rusqlite::{Connection, OptionalExtension, TransactionBehavior};
use time::Date;
use zeris_dominio::{formatar_data, ler_data};

use crate::auditoria::{ComOrigem, EmLote};
use crate::erro::Erro;
use crate::importacao_cargos::{autor_direcao, conferir_versao};
use crate::relogio;
use crate::vigencias::{self, Serie};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Acao {
    /// O início passa de `de` para `para`.
    Atualizar {
        de: String,
        para: String,
    },
    SemMudanca,
    /// Vínculo aberto sem nenhuma linha de escala: nada a estender.
    SemEscala,
    /// Equipe sem nenhuma âncora cadastrada.
    SemAncora,
    /// Modo admissão: o vínculo não tem data de admissão (D47); nada é mexido.
    AdmissaoAConfirmar,
    Erro(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    Ancora,
    Escala,
}

#[derive(Debug, Clone)]
pub struct Linha {
    pub item: Item,
    /// Código da equipe (âncora) ou nome da pessoa (escala).
    pub quem: String,
    /// Equipe da escala (só no item `Escala`).
    pub equipe: Option<String>,
    pub acao: Acao,
    /// Observação para quem confere (ex.: âncora que ficaria antes da criação da equipe).
    pub aviso: Option<String>,
}

/// Até onde estender.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Modo {
    /// Todos começam, no mínimo, em `desde` (a escala, em `max(desde, admissão)`).
    Desde(Date),
    /// Cada vínculo começa na própria admissão; a âncora, na menor admissão da equipe.
    Admissao,
}

#[derive(Debug, Clone)]
pub struct Relatorio {
    pub linhas: Vec<Linha>,
    pub aplicado: bool,
    pub lote_id: String,
}

impl Relatorio {
    pub fn erros(&self) -> usize {
        self.linhas.iter().filter(|l| matches!(l.acao, Acao::Erro(_))).count()
    }
}

fn data(texto: &str) -> Result<Date, Erro> {
    ler_data(texto).map_err(|e| Erro::interno(format!("data gravada inválida: {e}")))
}

/// Estende (ou simula) o começo das âncoras e das escalas conforme o `modo`.
pub fn estender_inicio(
    conn: &mut Connection,
    modo: Modo,
    equipes: &[String],
    login: &str,
    simular: bool,
) -> Result<Relatorio, Erro> {
    conferir_versao(conn)?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let autor = autor_direcao(&tx, login)?;
    let lote_id = relogio::novo_id();
    let mut erros = Vec::new();
    let mut linhas_ancora = Vec::new();
    let mut linhas_escala = Vec::new();
    let _origem = ComOrigem::iniciar("cli");
    let _lote = EmLote::iniciar(&lote_id);
    let hoje = formatar_data(relogio::hoje());
    let motivo = Some("estender início do histórico");

    // Equipes alvo: as indicadas (que precisam existir) ou todas.
    let mut alvo: Vec<(String, String)> = Vec::new(); // (id, código)
    if equipes.is_empty() {
        let mut st = tx.prepare("SELECT id, codigo FROM equipe ORDER BY codigo")?;
        alvo = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
    } else {
        for cod in equipes {
            let achada = tx
                .query_row("SELECT id, codigo FROM equipe WHERE codigo = ?1 COLLATE NOCASE", [cod], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })
                .optional()?;
            match achada {
                Some(e) if !alvo.contains(&e) => alvo.push(e),
                Some(_) => {}
                None => erros.push(Linha {
                    item: Item::Ancora,
                    quem: cod.clone(),
                    equipe: None,
                    acao: Acao::Erro("equipe não encontrada".into()),
                    aviso: None,
                }),
            }
        }
    }
    let filtrando = !equipes.is_empty();

    // Vínculos abertos. No modo admissão, só os ativos (sem encerramento, nem desconhecido) e
    // não afastados hoje; no modo `desde`, também os de encerramento desconhecido com
    // informação a partir de `desde`.
    let (filtro, parametro) = match modo {
        Modo::Desde(d) => {
            ("(v.encerramento_desconhecido = 0 OR v.ultima_informacao >= ?1)", formatar_data(d))
        }
        Modo::Admissao => (
            "v.encerramento_desconhecido = 0 AND NOT EXISTS (
                SELECT 1 FROM ocorrencia o JOIN ocorrencia_tipo t ON t.id = o.tipo_id
                WHERE o.vinculo_id = v.id AND o.excluida_em IS NULL AND t.efeito = 'afastamento'
                  AND o.inicio <= ?1 AND (o.fim IS NULL OR o.fim >= ?1))",
            hoje,
        ),
    };
    let vinculos: Vec<(String, String, Option<String>)> = {
        let mut st = tx.prepare(&format!(
            "SELECT v.id, p.nome, v.inicio FROM vinculo v JOIN pessoa p ON p.id = v.pessoa_id
             WHERE v.encerramento IS NULL AND {filtro}
             ORDER BY p.nome_busca, v.id"
        ))?;
        st.query_map([parametro], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?
    };
    let so_equipes: Vec<&String> =
        if filtrando { alvo.iter().map(|(id, _)| id).collect() } else { Vec::new() };
    // Menor início (admissão) entre os vínculos de cada equipe, no modo admissão.
    let mut menor: std::collections::HashMap<String, Date> = std::collections::HashMap::new();
    for (vinculo_id, nome, admissao) in vinculos {
        let escala = vigencias::carregar(&tx, Serie::VinculoEscala, &vinculo_id)?;
        let admissao = admissao.as_deref().map(data).transpose()?;
        let Some(primeira) = escala.first() else {
            if !filtrando {
                let acao = if modo == Modo::Admissao && admissao.is_none() {
                    Acao::AdmissaoAConfirmar
                } else {
                    Acao::SemEscala
                };
                linhas_escala.push(Linha { item: Item::Escala, quem: nome, equipe: None, acao, aviso: None });
            }
            continue;
        };
        let equipe_id = vigencias::texto(&primeira.valor, 1);
        if filtrando && !equipe_id.as_ref().is_some_and(|e| so_equipes.contains(&e)) {
            continue;
        }
        let equipe = match &equipe_id {
            Some(e) => tx.query_row("SELECT codigo FROM equipe WHERE id = ?1", [e], |r| r.get(0)).ok(),
            None => None,
        };
        let inicio = primeira.vigencia.inicio;
        let novo = match (modo, admissao) {
            (Modo::Desde(d), Some(a)) => Some(d.max(a)),
            (Modo::Desde(d), None) => Some(d),
            (Modo::Admissao, a) => a,
        };
        let Some(novo) = novo else {
            linhas_escala.push(Linha {
                item: Item::Escala,
                quem: nome,
                equipe,
                acao: Acao::AdmissaoAConfirmar,
                aviso: None,
            });
            continue;
        };
        let acao = if inicio > novo {
            vigencias::mover_inicio_como(
                &tx,
                Serie::VinculoEscala,
                &vinculo_id,
                inicio,
                novo,
                &autor,
                motivo,
                "inicio",
            )?;
            Acao::Atualizar { de: formatar_data(inicio), para: formatar_data(novo) }
        } else {
            Acao::SemMudanca
        };
        if modo == Modo::Admissao
            && let Some(e) = equipe_id
        {
            let m = menor.entry(e).or_insert(novo);
            *m = (*m).min(novo);
        }
        linhas_escala.push(Linha { item: Item::Escala, quem: nome, equipe, acao, aviso: None });
    }

    // Âncoras.
    for (id, codigo) in &alvo {
        let alvo_inicio = match modo {
            Modo::Desde(d) => Some(d),
            Modo::Admissao => menor.get(id).copied(),
        };
        let series = vigencias::carregar(&tx, Serie::EquipeAncora, id)?;
        let mut aviso = None;
        let acao = match (series.first(), alvo_inicio) {
            (None, _) => Acao::SemAncora,
            (Some(p), Some(novo)) if p.vigencia.inicio > novo => {
                let de = p.vigencia.inicio;
                vigencias::mover_inicio_como(
                    &tx,
                    Serie::EquipeAncora,
                    id,
                    de,
                    novo,
                    &autor,
                    motivo,
                    "inicio",
                )?;
                let criada: String =
                    tx.query_row("SELECT criado_em FROM equipe WHERE id = ?1", [id], |r| r.get(0))?;
                if relogio::data_local(&criada).is_some_and(|c| novo < c) {
                    aviso = Some(format!(
                        "fica antes da criação da equipe no sistema ({})",
                        formatar_data(relogio::data_local(&criada).unwrap_or(novo))
                    ));
                }
                Acao::Atualizar { de: formatar_data(de), para: formatar_data(novo) }
            }
            _ => Acao::SemMudanca,
        };
        linhas_ancora.push(Linha { item: Item::Ancora, quem: codigo.clone(), equipe: None, acao, aviso });
    }

    let mut linhas = erros;
    linhas.extend(linhas_ancora);
    linhas.extend(linhas_escala);
    let aplicado = !simular && !linhas.iter().any(|l| matches!(l.acao, Acao::Erro(_)));
    if aplicado {
        tx.commit()?;
    }
    Ok(Relatorio { linhas, aplicado, lote_id })
}
