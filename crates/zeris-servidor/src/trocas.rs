//! Troca de plantão (F2, fatia 2; arquitetura §6, efeito `troca`).
//!
//! A cede o plantão (ou expediente) do dia X para B; opcionalmente B cede o do dia Y para A.
//! Cada perna é uma ocorrência do tipo de efeito `troca` no vínculo de quem cede, com quem
//! assume em `ocorrencia_troca`. Uma requisição grava as duas pernas num lote (desfazer pelo
//! lote). A equipe e o horário saem da escala de quem cede, no dia.
//!
//! Avisos, nunca bloqueio: B já trabalha no mesmo horário, ou fica com dois plantões seguidos
//! (fim de um = início do outro). Não presume regra trabalhista de descanso.

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::Date;
use zeris_dominio::{formatar_data, ler_data};

use crate::auditoria::{self, EmLote, Registro};
use crate::erro::Erro;
use crate::escala::{PostoDoDia, Quadro, RefEquipeEscala, RefPessoaEscala, TipoDiaTrabalho};
use crate::ocorrencias::{self, DadosOcorrencia, FIM_EFETIVO_SQL};
use crate::pessoas::Visibilidade;
use crate::relogio;

/// Tipo "Troca de plantão" da migração 0014 (usado se não houver outro tipo ativo de efeito troca).
const TIPO_TROCA: &str = "01a25104-d19f-701f-801f-00000000001f";

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct PedidoTroca {
    /// Quem cede o dia X.
    pub pessoa_a: String,
    /// Dia de início do plantão cedido (o noturno pertence a ele).
    pub dia_x: String,
    /// Quem assume o dia X.
    pub pessoa_b: String,
    /// Opcional: dia em que B cede o plantão para A.
    #[serde(default)]
    pub dia_y: Option<String>,
    #[serde(default)]
    pub observacao: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct PernaTroca {
    pub cedente: RefPessoaEscala,
    pub substituto: RefPessoaEscala,
    pub dia: String,
    pub tipo: TipoDiaTrabalho,
    /// Equipe do plantão cedido (nula no expediente).
    pub equipe: Option<RefEquipeEscala>,
    /// Hora local `YYYY-MM-DDTHH:MM` (nula no expediente).
    pub inicio: Option<String>,
    pub fim: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum CodigoAvisoTroca {
    /// Quem assume já trabalha num plantão que se sobrepõe ao cedido (ou no expediente do dia).
    JaTrabalha,
    /// Quem assume fica com dois plantões seguidos (fim de um = início do outro).
    PlantoesSeguidos,
    /// Quem assume tem ausência registrada no dia.
    SubstitutoAusente,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AvisoTroca {
    pub codigo: CodigoAvisoTroca,
    pub mensagem: String,
    /// Índice da perna (0 = dia X, 1 = dia Y).
    pub perna: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct PreviaTroca {
    pub pernas: Vec<PernaTroca>,
    /// Só avisos: nada aqui impede gravar.
    pub avisos: Vec<AvisoTroca>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct TrocaGravada {
    /// Ocorrências criadas, na ordem das pernas.
    pub ids: Vec<String>,
    /// Desfazer as duas pernas: `POST /lotes/{lote_id}/desfazer`.
    pub lote_id: String,
    pub previa: PreviaTroca,
}

struct Perna {
    cedente: String,
    substituto: String,
    dia: Date,
    posto: PostoDoDia,
}

fn data(s: &str, campo: &str) -> Result<Date, Erro> {
    ler_data(s).map_err(|_| Erro::Invalido(format!("{campo} inválido (use AAAA-MM-DD)")))
}

fn data_br(d: Date) -> String {
    format!("{:02}/{:02}/{}", d.day(), u8::from(d.month()), d.year())
}

fn existe_pessoa(conn: &Connection, id: &str) -> Result<bool, Erro> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM pessoa WHERE id = ?1 AND mesclada_em IS NULL)",
        [id],
        |r| r.get(0),
    )?)
}

/// Confere o pedido e monta as pernas. Erros só de consistência (quem cede precisa estar
/// escalado; quem assume precisa ter vínculo de funcionário no dia), nunca de regra trabalhista.
fn pernas(conn: &Connection, q: &Quadro, vis: Visibilidade, p: &PedidoTroca) -> Result<Vec<Perna>, Erro> {
    if p.pessoa_a == p.pessoa_b {
        return Err(Erro::Invalido("a troca é entre duas pessoas diferentes".into()));
    }
    for id in [&p.pessoa_a, &p.pessoa_b] {
        if !existe_pessoa(conn, id)? {
            return Err(Erro::Invalido("pessoa inexistente".into()));
        }
    }
    let mut dias = vec![(p.pessoa_a.clone(), p.pessoa_b.clone(), data(&p.dia_x, "dia_x")?)];
    if let Some(y) = &p.dia_y {
        dias.push((p.pessoa_b.clone(), p.pessoa_a.clone(), data(y, "dia_y")?));
    }
    let mut saida = Vec::new();
    for (cedente, substituto, dia) in dias {
        let posto = q.posto(vis, &cedente, dia).ok_or_else(|| Erro::InvalidoCodigo {
            codigo: "fora_da_escala",
            mensagem: format!("{} não está escalada em {}", q.nome(&cedente), data_br(dia)),
        })?;
        let ja: bool = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM ocorrencia o JOIN ocorrencia_troca x ON x.ocorrencia_id = o.id
                             WHERE o.excluida_em IS NULL AND o.vinculo_id = ?1 AND o.inicio = ?2)",
            params![posto.vinculo_id, formatar_data(dia)],
            |r| r.get(0),
        )?;
        if ja {
            return Err(Erro::ConflitoCodigo {
                codigo: "troca_existente",
                mensagem: format!("{} já cedeu o dia {}", q.nome(&cedente), data_br(dia)),
            });
        }
        vinculo_do_substituto(conn, q, &substituto, dia)?;
        saida.push(Perna { cedente, substituto, dia, posto });
    }
    Ok(saida)
}

/// Vínculo de funcionário de quem assume, no dia. Externo entra como extra, não como troca.
fn vinculo_do_substituto(conn: &Connection, q: &Quadro, pessoa_id: &str, dia: Date) -> Result<String, Erro> {
    let sem = || Erro::InvalidoCodigo {
        codigo: "sem_vinculo",
        mensagem: format!("{} não tem vínculo de funcionário em {}", q.nome(pessoa_id), data_br(dia)),
    };
    let v = ocorrencias::vinculo_da_pessoa(conn, pessoa_id, dia).map_err(|_| sem())?;
    let tipo: Option<String> =
        conn.query_row("SELECT tipo FROM vinculo WHERE id = ?1", [&v], |r| r.get(0)).optional()?;
    if tipo.as_deref() == Some("externo_extra") {
        return Err(sem());
    }
    Ok(v)
}

fn avisos(q: &Quadro, vis: Visibilidade, pernas: &[Perna]) -> Vec<AvisoTroca> {
    let mut saida = Vec::new();
    for (i, p) in pernas.iter().enumerate() {
        let nome = q.nome(&p.substituto);
        if let Some(s) = q.saida(vis, &p.substituto, p.dia) {
            saida.push(AvisoTroca {
                codigo: CodigoAvisoTroca::SubstitutoAusente,
                mensagem: format!("{nome} tem {} registrado em {}", s.rotulo.to_lowercase(), data_br(p.dia)),
                perna: i,
            });
        }
        match &p.posto.plantao {
            Some(cedido) => {
                for outro in q.plantoes_da_pessoa(vis, &p.substituto, p.dia) {
                    let sobrepoe = outro.inicio < cedido.fim && cedido.inicio < outro.fim;
                    if sobrepoe {
                        saida.push(AvisoTroca {
                            codigo: CodigoAvisoTroca::JaTrabalha,
                            mensagem: format!(
                                "{nome} já trabalha no plantão {} de {}",
                                outro.equipe.codigo,
                                ler_data(&outro.dia).map_or(outro.dia.clone(), data_br)
                            ),
                            perna: i,
                        });
                    } else if outro.fim == cedido.inicio || outro.inicio == cedido.fim {
                        saida.push(AvisoTroca {
                            codigo: CodigoAvisoTroca::PlantoesSeguidos,
                            mensagem: format!(
                                "{nome} fica com dois plantões seguidos ({} e {})",
                                outro.equipe.codigo, cedido.equipe.codigo
                            ),
                            perna: i,
                        });
                    }
                }
            }
            None => {
                if q.no_expediente(vis, &p.substituto, p.dia) {
                    saida.push(AvisoTroca {
                        codigo: CodigoAvisoTroca::JaTrabalha,
                        mensagem: format!("{nome} já trabalha no expediente de {}", data_br(p.dia)),
                        perna: i,
                    });
                }
            }
        }
    }
    saida
}

fn vista(q: &Quadro, pernas: &[Perna], avisos: Vec<AvisoTroca>) -> PreviaTroca {
    PreviaTroca {
        pernas: pernas
            .iter()
            .map(|p| PernaTroca {
                cedente: RefPessoaEscala { pessoa_id: p.cedente.clone(), nome: q.nome(&p.cedente) },
                substituto: RefPessoaEscala { pessoa_id: p.substituto.clone(), nome: q.nome(&p.substituto) },
                dia: formatar_data(p.dia),
                tipo: if p.posto.plantao.is_some() {
                    TipoDiaTrabalho::Plantao
                } else {
                    TipoDiaTrabalho::Expediente
                },
                equipe: p.posto.plantao.as_ref().map(|x| x.equipe.clone()),
                inicio: p.posto.plantao.as_ref().map(|x| x.inicio.clone()),
                fim: p.posto.plantao.as_ref().map(|x| x.fim.clone()),
            })
            .collect(),
        avisos,
    }
}

pub fn previa(conn: &Connection, vis: Visibilidade, p: &PedidoTroca) -> Result<PreviaTroca, Erro> {
    let q = Quadro::ler(conn)?;
    let pernas = pernas(conn, &q, vis, p)?;
    let av = avisos(&q, vis, &pernas);
    Ok(vista(&q, &pernas, av))
}

fn tipo_troca(conn: &Connection) -> Result<String, Erro> {
    let t: Option<String> = conn
        .query_row(
            "SELECT id FROM ocorrencia_tipo WHERE efeito = 'troca' AND ativo = 1
             ORDER BY id = ?1 DESC, criado_em LIMIT 1",
            [TIPO_TROCA],
            |r| r.get(0),
        )
        .optional()?;
    t.ok_or_else(|| Erro::Invalido("nenhum tipo de ocorrência ativo com efeito \"troca\"".into()))
}

/// Grava as pernas num lote e refaz os dias afetados das ocorrências das duas pessoas nos dias.
pub fn gravar(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vis: Visibilidade,
    p: &PedidoTroca,
) -> Result<TrocaGravada, Erro> {
    let q = Quadro::ler(tx)?;
    let pernas = pernas(tx, &q, vis, p)?;
    let av = avisos(&q, vis, &pernas);
    let tipo_id = tipo_troca(tx)?;
    let lote_id = relogio::novo_id();
    let _lote = EmLote::iniciar(&lote_id);
    let mut ids = Vec::new();
    let mut vinculos = Vec::new();
    for perna in &pernas {
        let dia = formatar_data(perna.dia);
        // A perna vale para o vínculo da escala de quem cede.
        let dados: DadosOcorrencia = serde_json::from_value(json!({
            "tipo_id": tipo_id, "inicio": dia, "fim": dia, "observacao": p.observacao,
        }))
        .map_err(|e| Erro::interno(e.to_string()))?;
        let g = ocorrencias::criar_ocorrencia(tx, usuario_id, vis, Some(&perna.posto.vinculo_id), &dados)?;
        let substituto = vinculo_do_substituto(tx, &q, &perna.substituto, perna.dia)?;
        tx.execute(
            "INSERT INTO ocorrencia_troca (ocorrencia_id, substituto_vinculo_id) VALUES (?1, ?2)",
            params![g.id, substituto],
        )?;
        auditoria::registrar(
            tx,
            Registro {
                acao: "criacao",
                entidade: "ocorrencia_troca",
                entidade_id: &g.id,
                usuario_id: Some(usuario_id),
                depois: Some(json!({
                    "pessoa_id": perna.cedente, "substituto_pessoa_id": perna.substituto,
                    "substituto_vinculo_id": substituto, "dia": dia,
                })),
                origem: "ui",
                ..Default::default()
            },
        )?;
        vinculos.push((perna.posto.vinculo_id.clone(), dia.clone()));
        vinculos.push((substituto, dia));
        ids.push(g.id);
    }
    if let [a, b] = ids.as_slice() {
        tx.execute("UPDATE ocorrencia_troca SET par_ocorrencia_id = ?2 WHERE ocorrencia_id = ?1", [a, b])?;
        tx.execute("UPDATE ocorrencia_troca SET par_ocorrencia_id = ?2 WHERE ocorrencia_id = ?1", [b, a])?;
    }
    // Falta, atestado etc. já lançados nesses dias: os dias afetados mudam com a troca.
    let sql = format!(
        "UPDATE ocorrencia SET dias_derivados_em = NULL
         WHERE id IN (SELECT o.id FROM ocorrencia o JOIN ocorrencia_tipo t ON t.id = o.tipo_id
                      WHERE o.excluida_em IS NULL AND o.dias_manuais = 0 AND o.vinculo_id = ?1
                        AND o.inicio <= ?2 AND {FIM_EFETIVO_SQL} >= ?2)"
    );
    for (v, dia) in &vinculos {
        tx.execute(&sql, params![v, dia])?;
    }
    ocorrencias::derivar_faltantes(tx)?;
    Ok(TrocaGravada { ids, lote_id, previa: vista(&q, &pernas, av) })
}
