//! Motor de backup contra um repositório restic **local** temporário (ADR 0012).
//!
//! O teste de ponta a ponta precisa do binário `restic` (PATH ou `ZERIS_RESTIC`). Sem ele, o
//! teste avisa e passa; com `ZERIS_EXIGIR_RESTIC=1` (o CI), a ausência é falha. Só dados
//! sintéticos.

use zeris_dominio::Papel;
use zeris_servidor::backup::{self, Destino, Restic};
use zeris_servidor::blobs::ArmazemBlobs;
use zeris_servidor::config::Config;
use zeris_servidor::db::Banco;
use zeris_servidor::{auth, migracoes, sistema};

struct Ambiente {
    dir: tempfile::TempDir,
    config: Config,
    banco: Banco,
    blobs: ArmazemBlobs,
}

fn ambiente() -> Ambiente {
    let dir = tempfile::tempdir().unwrap();
    let config = Config::para_dir(&dir.path().join("dados"));
    let banco = Banco::abrir(&config.caminho_banco()).unwrap();
    banco.com_conexao_escrita(|c| migracoes::migrar(c, &config.dir_snapshots())).unwrap();
    banco
        .escrever_sync(|tx| {
            auth::criar_usuario(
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
            )
        })
        .unwrap();
    let blobs =
        ArmazemBlobs::abrir(&config.dir_blobs(), &config.dir_tmp(), config.limite_upload_bytes).unwrap();
    // Um documento sintético registrado, como faria o upload.
    let gravado = blobs.gravar(&b"%PDF-1.4\n% documento sintetico de teste\n"[..]).unwrap();
    let (sha, tamanho, mime) = (gravado.sha256.clone(), gravado.tamanho as i64, gravado.mime);
    banco
        .escrever_sync(move |tx| {
            tx.execute(
                "INSERT INTO blob (sha256, tamanho, mime, criado_em) VALUES (?1, ?2, ?3, '2026-12-04T00:00:00.000Z')",
                rusqlite::params![sha, tamanho, mime],
            )?;
            Ok(())
        })
        .unwrap();
    Ambiente { dir, config, banco, blobs }
}

fn destino_local(a: &Ambiente, nome: &str) -> Destino {
    let senha = a.dir.path().join(format!("senha-{nome}"));
    std::fs::write(&senha, "senha-sintetica-do-repositorio").unwrap();
    let repositorio = a.dir.path().join(format!("repo-{nome}")).to_str().unwrap().to_string();
    Destino {
        nome: nome.into(),
        externo: backup::repositorio_externo(&repositorio),
        repositorio,
        senha_arquivo: senha,
    }
}

fn contar(banco: &Banco, sql: &'static str) -> i64 {
    banco.ler_sync(move |c| Ok(c.query_row(sql, [], |r| r.get(0))?)).unwrap()
}

#[test]
fn sem_restic_a_falha_fica_registrada_e_o_selo_nao_acende() {
    let a = ambiente();
    let restic = Restic { binario: a.dir.path().join("restic-inexistente") };
    let destinos = [destino_local(&a, "teste")];
    let ciclo = backup::executar(&a.banco, &a.config, &destinos, &restic).unwrap();
    assert!(!ciclo.ok());
    assert!(ciclo.execucoes[0].mensagem.contains("não foi possível executar o restic"));
    assert!(a.config.dir_snapshots().join(&ciclo.snapshot_banco).is_file(), "o snapshot local foi feito");

    assert_eq!(
        contar(&a.banco, "SELECT count(*) FROM backup_execucao WHERE sucesso = 0 AND tipo = 'backup'"),
        1
    );
    assert_eq!(
        contar(
            &a.banco,
            "SELECT count(*) FROM backup_estado WHERE ultimo_sucesso_em IS NULL AND ultima_falha_em IS NOT NULL"
        ),
        1
    );
    let p = a.banco.ler_sync(sistema::protecao).unwrap();
    assert_eq!(p.situacao, sistema::SituacaoProtecao::SemBackup);

    let sem_destino = backup::executar(&a.banco, &a.config, &[], &restic);
    assert!(sem_destino.is_err(), "sem destino configurado, o ciclo recusa");
}

fn restic_disponivel() -> Option<Restic> {
    let restic = Restic::default();
    match restic.versao() {
        Some(v) => {
            eprintln!("usando {v}");
            Some(restic)
        }
        None if std::env::var("ZERIS_EXIGIR_RESTIC").is_ok_and(|v| v == "1") => {
            panic!("ZERIS_EXIGIR_RESTIC=1, mas o restic não está disponível")
        }
        None => {
            eprintln!("AVISO: restic ausente; teste de backup de ponta a ponta não executado");
            None
        }
    }
}

#[test]
fn backup_verificacao_e_restauracao_com_restic_local() {
    let Some(restic) = restic_disponivel() else {
        return;
    };
    let a = ambiente();
    let destinos = [destino_local(&a, "teste")];
    assert_eq!(backup::iniciar(&destinos, &restic).unwrap(), ["teste"]);
    assert!(backup::iniciar(&destinos, &restic).unwrap().is_empty(), "iniciar de novo não recria");

    let ciclo = backup::executar(&a.banco, &a.config, &destinos, &restic).unwrap();
    assert!(ciclo.ok(), "{:?}", ciclo.execucoes);
    assert!(ciclo.execucoes[0].restic_snapshot.is_some());
    // Repositório local não é destino externo: o selo continua sem backup.
    let p = a.banco.ler_sync(sistema::protecao).unwrap();
    assert_eq!(p.situacao, sistema::SituacaoProtecao::SemBackup);
    assert_eq!(
        contar(
            &a.banco,
            "SELECT count(*) FROM backup_estado WHERE ultimo_sucesso_em IS NOT NULL AND externo = 0"
        ),
        1
    );

    // Dado novo depois do backup não deve aparecer na restauração.
    a.banco
        .escrever_sync(|tx| {
            tx.execute("UPDATE usuario SET nome = 'Depois do Backup'", [])?;
            Ok(())
        })
        .unwrap();

    let verificacoes = backup::verificar(&a.banco, &destinos, &restic).unwrap();
    assert!(verificacoes.iter().all(|e| e.sucesso), "{verificacoes:?}");

    let alvo = a.dir.path().join("restaurado");
    let rel = backup::restaurar(&destinos[0], &alvo, None, &restic).unwrap();
    assert!(rel.ok(), "{rel}");
    assert_eq!(rel.blobs_registrados, 1);
    let restaurado = Banco::abrir(&alvo.join("db").join("zeris.db")).unwrap();
    let nome: String =
        restaurado.ler_sync(|c| Ok(c.query_row("SELECT nome FROM usuario", [], |r| r.get(0))?)).unwrap();
    assert_eq!(nome, "Pessoa Sintética", "a restauração traz o estado do momento do snapshot");
    assert!(
        a.blobs.listar().unwrap().iter().all(|h| alvo
            .join("blobs")
            .join("sha256")
            .join(&h[0..2])
            .join(&h[2..4])
            .join(h)
            .is_file())
    );

    let de_novo = backup::restaurar(&destinos[0], &alvo, None, &restic);
    assert!(de_novo.is_err(), "não restaura por cima de diretório com conteúdo");
}
