//! Helper de vigência contra o banco: triggers de não sobreposição, mudança, correção que move
//! fronteira, mudança agendada, remoção, limites do vínculo, auditoria e conflito de versão.
//! Só dados sintéticos.

use rusqlite::types::Value as Sql;
use time::Date;
use time::macros::date;
use zeris_dominio::Papel;
use zeris_dominio::vigencia::Alteracao;
use zeris_servidor::db::Banco;
use zeris_servidor::erro::Erro;
use zeris_servidor::vigencias::{self, Limite, Pedido, Serie};
use zeris_servidor::{auth, migracoes};

struct Ambiente {
    _dir: tempfile::TempDir,
    banco: Banco,
    usuario: String,
}

const VINCULO: &str = "vinculo-sintetico";
const CUIDADOR: &str = "cargo-cuidador";
const TECNICO: &str = "cargo-tecnico";
const JAN: Date = date!(2026 - 01 - 01);
const FEV: Date = date!(2026 - 02 - 01);
const MAR: Date = date!(2026 - 03 - 01);
const ABR: Date = date!(2026 - 04 - 01);

fn ambiente() -> Ambiente {
    let dir = tempfile::tempdir().unwrap();
    let banco = Banco::abrir(&dir.path().join("zeris.db")).unwrap();
    banco.com_conexao_escrita(|c| migracoes::migrar(c, &dir.path().join("snapshots"))).unwrap();
    let usuario = banco
        .escrever_sync(|tx| {
            let u = auth::criar_usuario(
                tx,
                auth::NovoUsuario {
                    login: "direcao",
                    nome: "Pessoa Sintética",
                    papel: Papel::Direcao,
                    senha: "senha-sintetica-123",
                    trocar_senha: false,
                },
                auth::Autor::Nenhum,
                "teste",
                None,
            )?;
            tx.execute_batch(&format!(
                "INSERT INTO pessoa (id, nome, nome_busca, criado_em, atualizado_em)
                     VALUES ('pessoa-1', 'Ana Exemplo', 'ana exemplo', 'x', 'x');
                 INSERT INTO vinculo (id, pessoa_id, tipo, inicio, criado_em, atualizado_em, matricula)
                     VALUES ('{VINCULO}', 'pessoa-1', 'clt', '2026-01-01', 'x', 'x', 1);
                 INSERT INTO cargo (id, nome, criado_em, atualizado_em) VALUES
                     ('{CUIDADOR}', 'Cuidador de Teste', 'x', 'x'),
                     ('{TECNICO}', 'Técnico de Teste', 'x', 'x');"
            ))?;
            vigencias::abrir(
                tx,
                Serie::VinculoCargo,
                VINCULO,
                JAN,
                vec![Sql::Text(CUIDADOR.into()), Sql::Integer(0)],
            )?;
            Ok(u)
        })
        .unwrap();
    Ambiente { _dir: dir, banco, usuario }
}

fn cargo(id: &str) -> Option<Vec<Sql>> {
    Some(vec![Sql::Text(id.into()), Sql::Integer(0)])
}

fn alterar(a: &Ambiente, alteracao: Alteracao<String, Vec<Sql>>) -> Result<(), Erro> {
    alterar_com(a, Serie::VinculoCargo, alteracao, Limite::Cobertura { inicio: JAN, fim: None }, None, None)
}

fn alterar_com(
    a: &Ambiente,
    serie: Serie,
    alteracao: Alteracao<String, Vec<Sql>>,
    limite: Limite,
    motivo: Option<&str>,
    versao_vista: Option<&str>,
) -> Result<(), Erro> {
    let usuario = a.usuario.clone();
    let motivo = motivo.map(str::to_string);
    let versao_vista = versao_vista.map(str::to_string);
    a.banco
        .escrever_sync(move |tx| {
            vigencias::alterar(
                tx,
                Pedido {
                    serie,
                    dono_id: VINCULO,
                    alteracao,
                    limite,
                    motivo: motivo.as_deref(),
                    versao_vista: versao_vista.as_deref(),
                    usuario_id: &usuario,
                    origem: "teste",
                },
            )
        })
        .map(|_| ())
}

/// `(inicio, fim, cargo)` das linhas gravadas.
fn linhas(a: &Ambiente) -> Vec<(Date, Option<Date>, String)> {
    a.banco
        .ler_sync(|c| vigencias::carregar(c, Serie::VinculoCargo, VINCULO))
        .unwrap()
        .into_iter()
        .map(|l| (l.vigencia.inicio, l.vigencia.fim, vigencias::texto(&l.valor, 0).unwrap()))
        .collect()
}

fn ids(a: &Ambiente) -> Vec<String> {
    a.banco
        .ler_sync(|c| vigencias::carregar(c, Serie::VinculoCargo, VINCULO))
        .unwrap()
        .into_iter()
        .map(|l| l.id.unwrap())
        .collect()
}

fn auditorias(a: &Ambiente, acao: &'static str) -> i64 {
    a.banco
        .ler_sync(move |c| {
            Ok(c.query_row(
                "SELECT count(*) FROM auditoria WHERE entidade = 'vinculo' AND acao = ?1",
                [acao],
                |r| r.get(0),
            )?)
        })
        .unwrap()
}

#[test]
fn trigger_recusa_sobreposicao_direta() {
    let a = ambiente();
    let r = a.banco.escrever_sync(|tx| {
        tx.execute(
            "INSERT INTO vinculo_cargo (id, vinculo_id, inicio, fim, cargo_id)
             VALUES ('outra', ?1, '2026-03-01', NULL, ?2)",
            [VINCULO, TECNICO],
        )?;
        Ok(())
    });
    assert!(format!("{:?}", r.unwrap_err()).contains("vigência sobreposta"));
    // Encostada não sobrepõe; e o UPDATE também é vigiado.
    let r = a.banco.escrever_sync(|tx| {
        tx.execute("UPDATE vinculo_cargo SET fim = '2026-03-01' WHERE vinculo_id = ?1", [VINCULO])?;
        tx.execute(
            "INSERT INTO vinculo_cargo (id, vinculo_id, inicio, fim, cargo_id)
             VALUES ('outra', ?1, '2026-03-01', NULL, ?2)",
            [VINCULO, TECNICO],
        )?;
        tx.execute("UPDATE vinculo_cargo SET inicio = '2026-02-01' WHERE id = 'outra'", [])?;
        Ok(())
    });
    assert!(format!("{:?}", r.unwrap_err()).contains("vigência sobreposta"));
}

#[test]
fn mudanca_agendada_correcao_que_move_fronteira_e_cancelamento() {
    let a = ambiente();
    // Mudança agendada para abril.
    alterar(&a, Alteracao::Mudanca { data: ABR, valor: cargo(TECNICO) }).unwrap();
    assert_eq!(linhas(&a), [(JAN, Some(ABR), CUIDADOR.into()), (ABR, None, TECNICO.into())]);
    assert_eq!(auditorias(&a, "mudanca"), 1);

    // Correção: o certo era março. A fronteira anda para trás e as linhas se juntam.
    alterar(&a, Alteracao::Correcao { data: MAR, valor: cargo(TECNICO) }).unwrap();
    assert_eq!(linhas(&a), [(JAN, Some(MAR), CUIDADOR.into()), (MAR, None, TECNICO.into())]);

    // Mover a fronteira explicitamente para fevereiro.
    let segunda = ids(&a)[1].clone();
    alterar(&a, Alteracao::MoverInicio { id: segunda.clone(), inicio: FEV }).unwrap();
    assert_eq!(linhas(&a), [(JAN, Some(FEV), CUIDADOR.into()), (FEV, None, TECNICO.into())]);

    // Cancelar (remover) a linha: a anterior volta a valer sem fim.
    alterar(&a, Alteracao::Remover { id: segunda }).unwrap();
    assert_eq!(linhas(&a), [(JAN, None, CUIDADOR.into())]);
    assert_eq!(auditorias(&a, "correcao"), 3);
}

#[test]
fn cobertura_do_vinculo_recusa_buraco_e_inicio_fora() {
    let a = ambiente();
    alterar(&a, Alteracao::Mudanca { data: MAR, valor: cargo(TECNICO) }).unwrap();
    let primeira = ids(&a)[0].clone();
    // Remover a primeira linha deixaria o vínculo sem cargo desde a admissão.
    let e = alterar(&a, Alteracao::Remover { id: primeira.clone() }).unwrap_err();
    assert!(
        matches!(e, Erro::ComOferta { codigo: "serie_com_buraco", ref mensagem, .. } if mensagem.contains("01/01/2026")),
        "{e:?}"
    );
    // Mover a primeira para antes da admissão sai do período.
    let e = alterar(&a, Alteracao::MoverInicio { id: primeira, inicio: date!(2025 - 12 - 01) }).unwrap_err();
    assert!(matches!(e, Erro::ComOferta { codigo: "antes_da_admissao", .. }), "{e:?}");
    // Mudança no mesmo dia da linha vigente: é correção.
    let e = alterar(&a, Alteracao::Mudanca { data: MAR, valor: cargo(CUIDADOR) }).unwrap_err();
    assert!(matches!(e, Erro::Invalido(ref m) if m.contains("use correção")), "{e:?}");
    // Nada foi gravado nas tentativas recusadas.
    assert_eq!(linhas(&a), [(JAN, Some(MAR), CUIDADOR.into()), (MAR, None, TECNICO.into())]);
    assert_eq!(auditorias(&a, "correcao"), 0);
}

#[test]
fn correcao_financeira_exige_motivo_e_versao_detecta_conflito() {
    let a = ambiente();
    let dentro = Limite::Dentro { inicio: JAN, fim: None };
    let valor = |c: i64| Some(vec![Sql::Integer(c)]);
    alterar_com(
        &a,
        Serie::VinculoSalarioExcecao,
        Alteracao::Mudanca { data: FEV, valor: valor(250_000) },
        dentro,
        None,
        None,
    )
    .unwrap();
    let e = alterar_com(
        &a,
        Serie::VinculoSalarioExcecao,
        Alteracao::Correcao { data: FEV, valor: valor(260_000) },
        dentro,
        None,
        None,
    )
    .unwrap_err();
    assert!(matches!(e, Erro::Invalido(ref m) if m.contains("motivo")), "{e:?}");
    alterar_com(
        &a,
        Serie::VinculoSalarioExcecao,
        Alteracao::Correcao { data: FEV, valor: valor(260_000) },
        dentro,
        Some("valor digitado errado"),
        None,
    )
    .unwrap();
    let motivo: String = a
        .banco
        .ler_sync(|c| {
            Ok(c.query_row(
                "SELECT motivo FROM auditoria WHERE acao = 'correcao' ORDER BY seq DESC LIMIT 1",
                [],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(motivo, "valor digitado errado");

    // Versão vista desatualizada → 409.
    let atual = a.banco.ler_sync(|c| vigencias::carregar(c, Serie::VinculoCargo, VINCULO)).unwrap();
    let versao = vigencias::versao(&atual);
    alterar(&a, Alteracao::Mudanca { data: MAR, valor: cargo(TECNICO) }).unwrap();
    let e = alterar_com(
        &a,
        Serie::VinculoCargo,
        Alteracao::Mudanca { data: ABR, valor: cargo(CUIDADOR) },
        Limite::Cobertura { inicio: JAN, fim: None },
        None,
        Some(&versao),
    )
    .unwrap_err();
    assert!(matches!(e, Erro::ConflitoCodigo { codigo: "vigencia_alterada", .. }), "{e:?}");
}

#[test]
fn fechar_tudo_no_desligamento() {
    let a = ambiente();
    alterar(&a, Alteracao::Mudanca { data: ABR, valor: cargo(TECNICO) }).unwrap();
    // Agendada depois do encerramento: recusa.
    let e = a
        .banco
        .escrever_sync(|tx| vigencias::fechar_tudo(tx, Serie::VinculoCargo, VINCULO, MAR))
        .unwrap_err();
    assert!(matches!(e, Erro::ConflitoCodigo { codigo: "mudanca_agendada_depois", .. }), "{e:?}");
    let maio = date!(2026 - 05 - 01);
    a.banco.escrever_sync(|tx| vigencias::fechar_tudo(tx, Serie::VinculoCargo, VINCULO, maio)).unwrap();
    assert_eq!(linhas(&a), [(JAN, Some(ABR), CUIDADOR.into()), (ABR, Some(maio), TECNICO.into())]);
}
