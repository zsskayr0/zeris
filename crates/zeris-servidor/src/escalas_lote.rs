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
//! Tudo numa transação; as correções são auditadas como `correcao` (operação `inicio`).

use rusqlite::{Connection, TransactionBehavior};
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

/// Estende (ou simula) o começo das âncoras e das escalas até `desde`.
pub fn estender_inicio(
    conn: &mut Connection,
    desde: Date,
    equipes: &[String],
    login: &str,
    simular: bool,
) -> Result<Relatorio, Erro> {
    conferir_versao(conn)?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let autor = autor_direcao(&tx, login)?;
    let lote_id = relogio::novo_id();
    let mut linhas = Vec::new();
    let _origem = ComOrigem::iniciar("cli");
    let _lote = EmLote::iniciar(&lote_id);

    // Equipes alvo: as indicadas (que precisam existir) ou todas.
    let mut alvo: Vec<(String, String)> = Vec::new(); // (id, código)
    if equipes.is_empty() {
        let mut st = tx.prepare("SELECT id, codigo FROM equipe ORDER BY codigo")?;
        alvo = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
    } else {
        for cod in equipes {
            let achada: Option<(String, String)> = tx
                .query_row("SELECT id, codigo FROM equipe WHERE codigo = ?1 COLLATE NOCASE", [cod], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })
                .map(Some)
                .or_else(|e| match e {
                    rusqlite::Error::QueryReturnedNoRows => Ok(None),
                    e => Err(e),
                })?;
            match achada {
                Some(e) if !alvo.contains(&e) => alvo.push(e),
                Some(_) => {}
                None => linhas.push(Linha {
                    item: Item::Ancora,
                    quem: cod.clone(),
                    equipe: None,
                    acao: Acao::Erro("equipe não encontrada".into()),
                }),
            }
        }
    }

    // 1. Âncoras.
    for (id, codigo) in &alvo {
        let series = vigencias::carregar(&tx, Serie::EquipeAncora, id)?;
        let acao = match series.first() {
            None => Acao::SemAncora,
            Some(p) if p.vigencia.inicio > desde => {
                let de = p.vigencia.inicio;
                vigencias::mover_inicio_como(
                    &tx,
                    Serie::EquipeAncora,
                    id,
                    de,
                    desde,
                    &autor,
                    Some("estender início do histórico"),
                    "inicio",
                )?;
                Acao::Atualizar { de: formatar_data(de), para: formatar_data(desde) }
            }
            Some(_) => Acao::SemMudanca,
        };
        linhas.push(Linha { item: Item::Ancora, quem: codigo.clone(), equipe: None, acao });
    }

    // 2. Escala de cada vínculo aberto (com as equipes indicadas, se houver filtro, a escala
    // precisa ser de uma delas; sem filtro, todas, inclusive 5x2 sem equipe).
    let vinculos: Vec<(String, String, Option<String>)> = {
        let mut st = tx.prepare(
            "SELECT v.id, p.nome, v.inicio FROM vinculo v JOIN pessoa p ON p.id = v.pessoa_id
             WHERE v.encerramento IS NULL
               AND (v.encerramento_desconhecido = 0 OR v.ultima_informacao >= ?1)
             ORDER BY p.nome_busca, v.id",
        )?;
        st.query_map([formatar_data(desde)], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<_, _>>()?
    };
    let so_equipes: Vec<&String> =
        if equipes.is_empty() { Vec::new() } else { alvo.iter().map(|(id, _)| id).collect() };
    for (vinculo_id, nome, admissao) in vinculos {
        let escala = vigencias::carregar(&tx, Serie::VinculoEscala, &vinculo_id)?;
        let Some(primeira) = escala.first() else {
            if equipes.is_empty() {
                linhas.push(Linha { item: Item::Escala, quem: nome, equipe: None, acao: Acao::SemEscala });
            }
            continue;
        };
        // Equipe da primeira linha (coluna `equipe_id`, a 2ª do valor).
        let equipe_id = vigencias::texto(&primeira.valor, 1);
        if !so_equipes.is_empty() && !equipe_id.as_ref().is_some_and(|e| so_equipes.contains(&e)) {
            continue;
        }
        let equipe = match &equipe_id {
            Some(e) => {
                tx.query_row("SELECT codigo FROM equipe WHERE id = ?1", [e], |r| r.get::<_, String>(0)).ok()
            }
            None => None,
        };
        let inicio = primeira.vigencia.inicio;
        let novo = match admissao.as_deref().map(data).transpose()? {
            Some(a) => desde.max(a),
            None => desde,
        };
        let acao = if inicio > novo {
            vigencias::mover_inicio_como(
                &tx,
                Serie::VinculoEscala,
                &vinculo_id,
                inicio,
                novo,
                &autor,
                Some("estender início do histórico"),
                "inicio",
            )?;
            Acao::Atualizar { de: formatar_data(inicio), para: formatar_data(novo) }
        } else {
            Acao::SemMudanca
        };
        linhas.push(Linha { item: Item::Escala, quem: nome, equipe, acao });
    }

    let erros = linhas.iter().any(|l| matches!(l.acao, Acao::Erro(_)));
    let aplicado = !simular && !erros;
    if aplicado {
        tx.commit()?;
    }
    Ok(Relatorio { linhas, aplicado, lote_id })
}
