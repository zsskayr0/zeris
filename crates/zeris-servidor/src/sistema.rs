//! Estado do sistema e selo de proteção (`ZERIS-INFRASTRUCTURE.md` §5.4; ADR 0012).
//!
//! Mostra só o que o sistema de fato registra. Verificações agendadas e restauração de teste
//! ainda não existem; a interface diz isso em vez de inventar um estado.

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, Transaction};
use serde::Serialize;
use time::OffsetDateTime;

use crate::erro::Erro;
use crate::{migracoes, relogio};

/// [HIPÓTESE] Acima deste atraso o selo deixa de dizer "em dia". O ADR 0012 mira RPO de 5–10 min;
/// a folga cobre o ciclo de hora em hora quando não há escrita.
pub const ATRASO_TOLERADO_MIN: i64 = 90;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SituacaoProtecao {
    /// Nenhum destino **externo** com sucesso ainda (repositório local não conta), ou algum
    /// destino externo que nunca concluiu.
    SemBackup,
    /// Todos os destinos com sucesso recente.
    EmDia,
    /// Algum destino está sem sucesso há mais de `ATRASO_TOLERADO_MIN` minutos.
    Atrasado,
}

/// Selo "protegido às HH:MM", visível para qualquer usuário autenticado.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct Protecao {
    pub situacao: SituacaoProtecao,
    /// Horário até o qual **todos** os destinos têm cópia (o menor dos últimos sucessos), em UTC.
    pub protegido_ate: Option<String>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct DestinoBackup {
    pub destino: String,
    /// Fora do host (repositório remoto). Só destino externo conta para o selo.
    pub externo: bool,
    pub ultimo_sucesso_em: Option<String>,
    pub ultima_falha_em: Option<String>,
    pub ultima_mensagem: Option<String>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct Snapshot {
    /// Só o nome do arquivo, sem o caminho no servidor.
    pub arquivo: String,
    pub criado_em: String,
    pub tamanho_bytes: u64,
}

/// Ajustes › Estado do sistema (só Direção).
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct EstadoSistema {
    pub versao_app: String,
    /// Commit curto do build (`ZERIS_COMMIT`); "dev" quando não informado.
    pub commit: String,
    /// `0.1.0 · abc1234`, pronto para mostrar.
    pub versao_completa: String,
    /// Quando esta versão foi construída (`ZERIS_PUBLICADO_EM`); sem isso, o primeiro arranque
    /// desta versão (ver `publicado_em_fonte`).
    pub publicado_em: Option<String>,
    /// `build` ou `primeiro_arranque`.
    pub publicado_em_fonte: String,
    /// Quando o servidor foi instalado: o registro mais antigo do banco, gravado uma vez.
    pub instalado_em: Option<String>,
    pub versao_banco: i64,
    pub versao_banco_suportada: i64,
    /// Resultado de `PRAGMA quick_check` agora.
    pub banco_integro: bool,
    /// Início do processo atual ("no ar desde").
    pub iniciado_em: String,
    pub usuarios_ativos: i64,
    pub sessoes_ativas: i64,
    pub documentos_registrados: i64,
    pub documentos_bytes: i64,
    pub disco_livre_bytes: Option<u64>,
    pub ultimo_snapshot: Option<Snapshot>,
    pub protecao: Protecao,
    pub backups: Vec<DestinoBackup>,
}

const CHAVE_INSTALADO_EM: &str = "instalado_em";
const CHAVE_COMMIT: &str = "versao_commit";
const CHAVE_PRIMEIRO_ARRANQUE: &str = "versao_primeiro_arranque";

/// Commit curto (até 7 caracteres) embutido na compilação (`ZERIS_COMMIT`); "dev" por padrão.
pub fn commit() -> String {
    let c = option_env!("ZERIS_COMMIT").map(str::trim).filter(|c| !c.is_empty()).unwrap_or("dev");
    c.chars().take(7).collect()
}

fn chave(conn: &Connection, chave: &str) -> Result<Option<String>, Erro> {
    Ok(conn.query_row("SELECT valor FROM configuracao WHERE chave = ?1", [chave], |r| r.get(0)).optional()?)
}

fn gravar_chave(tx: &Transaction<'_>, chave: &str, valor: &str) -> Result<(), Erro> {
    tx.execute(
        "INSERT INTO configuracao (chave, valor, atualizado_em) VALUES (?1, ?2, ?3)
         ON CONFLICT (chave) DO UPDATE SET valor = excluded.valor, atualizado_em = excluded.atualizado_em",
        rusqlite::params![chave, valor, relogio::agora()],
    )?;
    Ok(())
}

/// Chamado a cada arranque: grava `instalado_em` se ainda não existe (nunca sobrescreve) e, se o
/// commit do build mudou, guarda `(commit, primeiro arranque)`.
pub fn registrar_arranque(tx: &Transaction<'_>) -> Result<(), Erro> {
    let agora = relogio::agora();
    if chave(tx, CHAVE_INSTALADO_EM)?.is_none() {
        gravar_chave(tx, CHAVE_INSTALADO_EM, &agora)?;
    }
    if chave(tx, CHAVE_COMMIT)?.as_deref() != Some(commit().as_str()) {
        gravar_chave(tx, CHAVE_COMMIT, &commit())?;
        gravar_chave(tx, CHAVE_PRIMEIRO_ARRANQUE, &agora)?;
    }
    Ok(())
}

/// Data do build, se foi embutida (`ZERIS_PUBLICADO_EM`); senão o primeiro arranque do commit.
fn publicado_em(conn: &Connection) -> Result<(Option<String>, &'static str), Erro> {
    match option_env!("ZERIS_PUBLICADO_EM").map(str::trim).filter(|c| !c.is_empty()) {
        Some(d) => Ok((Some(d.to_string()), "build")),
        None => Ok((chave(conn, CHAVE_PRIMEIRO_ARRANQUE)?, "primeiro_arranque")),
    }
}

fn destinos(conn: &Connection) -> Result<Vec<DestinoBackup>, Erro> {
    let mut st = conn.prepare(
        "SELECT destino, externo, ultimo_sucesso_em, ultima_falha_em, ultima_mensagem FROM backup_estado ORDER BY destino",
    )?;
    let linhas = st.query_map([], |r| {
        Ok(DestinoBackup {
            destino: r.get(0)?,
            externo: r.get(1)?,
            ultimo_sucesso_em: r.get(2)?,
            ultima_falha_em: r.get(3)?,
            ultima_mensagem: r.get(4)?,
        })
    })?;
    Ok(linhas.collect::<Result<_, _>>()?)
}

/// Regra pura do selo, separada para teste. Só destinos externos contam.
pub fn avaliar_protecao(destinos: &[DestinoBackup], agora: OffsetDateTime) -> Protecao {
    let sucessos: Vec<Option<OffsetDateTime>> = destinos
        .iter()
        .filter(|d| d.externo)
        .map(|d| d.ultimo_sucesso_em.as_deref().and_then(relogio::ler))
        .collect();
    if sucessos.is_empty() || sucessos.iter().any(Option::is_none) {
        // Um destino que nunca concluiu deixa o sistema sem a garantia dos dois destinos.
        return Protecao { situacao: SituacaoProtecao::SemBackup, protegido_ate: None };
    }
    let menor = sucessos.into_iter().flatten().min().expect("lista não vazia");
    let atrasado = agora - menor > time::Duration::minutes(ATRASO_TOLERADO_MIN);
    Protecao {
        situacao: if atrasado { SituacaoProtecao::Atrasado } else { SituacaoProtecao::EmDia },
        protegido_ate: Some(relogio::formatar(menor)),
    }
}

pub fn protecao(conn: &Connection) -> Result<Protecao, Erro> {
    Ok(avaliar_protecao(&destinos(conn)?, OffsetDateTime::now_utc()))
}

fn ultimo_snapshot(dir: &Path) -> Option<Snapshot> {
    let entradas = std::fs::read_dir(dir).ok()?;
    entradas
        .filter_map(Result::ok)
        .filter_map(|e| {
            let nome = e.file_name().into_string().ok()?;
            if !(nome.starts_with("zeris-") && nome.ends_with(".db")) {
                return None;
            }
            let meta = e.metadata().ok()?;
            let criado = OffsetDateTime::from(meta.modified().ok()?);
            Some((criado, nome, meta.len()))
        })
        .max_by_key(|(criado, _, _)| *criado)
        .map(|(criado, arquivo, tamanho_bytes)| Snapshot {
            arquivo,
            criado_em: relogio::formatar(criado),
            tamanho_bytes,
        })
}

/// A verificação completa dos blobs (re-hash) é cara e fica no comando `zeris verificar`.
pub fn estado(
    conn: &Connection,
    dir_snapshots: &Path,
    dir_dados: &Path,
    iniciado_em: &str,
) -> Result<EstadoSistema, Erro> {
    let integro: String = conn.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
    let contar = |sql: &str| -> Result<i64, Erro> { Ok(conn.query_row(sql, [], |r| r.get(0))?) };
    let agora = relogio::agora();
    let sessoes_ativas: i64 = conn.query_row(
        "SELECT count(*) FROM sessao WHERE revogada_em IS NULL AND expira_em > ?1",
        [&agora],
        |r| r.get(0),
    )?;
    let publicado = publicado_em(conn)?;
    let backups = destinos(conn)?;
    let protecao = avaliar_protecao(&backups, OffsetDateTime::now_utc());
    Ok(EstadoSistema {
        versao_app: env!("CARGO_PKG_VERSION").to_string(),
        commit: commit(),
        versao_completa: format!("{} · {}", env!("CARGO_PKG_VERSION"), commit()),
        publicado_em: publicado.0,
        publicado_em_fonte: publicado.1.to_string(),
        instalado_em: chave(conn, CHAVE_INSTALADO_EM)?,
        versao_banco: migracoes::versao_atual(conn)?,
        versao_banco_suportada: migracoes::versao_suportada(),
        banco_integro: integro == "ok",
        iniciado_em: iniciado_em.to_string(),
        usuarios_ativos: contar("SELECT count(*) FROM usuario WHERE ativo = 1")?,
        sessoes_ativas,
        documentos_registrados: contar("SELECT count(*) FROM blob")?,
        documentos_bytes: contar("SELECT coalesce(sum(tamanho), 0) FROM blob")?,
        disco_livre_bytes: fs4::available_space(dir_dados).ok(),
        ultimo_snapshot: ultimo_snapshot(dir_snapshots),
        protecao,
        backups,
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    fn destino(nome: &str, sucesso: Option<&str>) -> DestinoBackup {
        DestinoBackup {
            destino: nome.into(),
            externo: true,
            ultimo_sucesso_em: sucesso.map(Into::into),
            ultima_falha_em: None,
            ultima_mensagem: None,
        }
    }

    fn hora(s: &str) -> OffsetDateTime {
        relogio::ler(s).unwrap()
    }

    #[test]
    fn sem_destinos_e_sem_backup() {
        let p = avaliar_protecao(&[], hora("2026-12-04T15:00:00.000Z"));
        assert_eq!(p.situacao, SituacaoProtecao::SemBackup);
        assert_eq!(p.protegido_ate, None);
    }

    #[test]
    fn destino_que_nunca_concluiu_deixa_sem_backup() {
        let d = [destino("b2", Some("2026-12-04T14:55:00.000Z")), destino("pc", None)];
        let p = avaliar_protecao(&d, hora("2026-12-04T15:00:00.000Z"));
        assert_eq!(p.situacao, SituacaoProtecao::SemBackup);
        assert_eq!(p.protegido_ate, None);
    }

    #[test]
    fn protegido_ate_e_o_menor_sucesso() {
        let d = [
            destino("b2", Some("2026-12-04T14:50:00.000Z")),
            destino("pc", Some("2026-12-04T14:58:00.000Z")),
        ];
        let p = avaliar_protecao(&d, hora("2026-12-04T15:00:00.000Z"));
        assert_eq!(p.situacao, SituacaoProtecao::EmDia);
        assert_eq!(p.protegido_ate.as_deref(), Some("2026-12-04T14:50:00.000Z"));
    }

    #[test]
    fn repositorio_local_nao_conta_para_o_selo() {
        let local = DestinoBackup { externo: false, ..destino("teste", Some("2026-12-04T14:59:00.000Z")) };
        let p = avaliar_protecao(&[local], hora("2026-12-04T15:00:00.000Z"));
        assert_eq!(p.situacao, SituacaoProtecao::SemBackup);
        let externo = destino("pc", Some("2026-12-04T14:50:00.000Z"));
        let local = DestinoBackup { externo: false, ..destino("teste", None) };
        let p = avaliar_protecao(&[externo, local], hora("2026-12-04T15:00:00.000Z"));
        assert_eq!(p.situacao, SituacaoProtecao::EmDia, "o local sem sucesso também não atrapalha");
    }

    #[test]
    fn atrasa_depois_da_tolerancia() {
        let d = [destino("pc", Some("2026-12-04T12:00:00.000Z"))];
        let p = avaliar_protecao(&d, hora("2026-12-04T15:00:00.000Z"));
        assert_eq!(p.situacao, SituacaoProtecao::Atrasado);
    }
}
