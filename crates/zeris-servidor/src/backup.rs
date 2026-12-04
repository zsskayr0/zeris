//! Motor de backup (ADR 0012; `ZERIS-INFRASTRUCTURE.md` §5): snapshot consistente do banco e
//! cópia de banco + blobs com **restic** para cada destino configurado.
//!
//! Ordem que garante coerência sem parar o sistema: o snapshot do banco é feito **antes** da cópia
//! dos blobs; como todo blob é gravado antes de ser referenciado, todo blob citado no snapshot
//! está na cópia.
//!
//! Destinos por variável de ambiente (nada de segredo em argumento de linha de comando):
//! - `ZERIS_BACKUP_DESTINOS=pc,nuvem` — nomes, separados por vírgula;
//! - `ZERIS_BACKUP_<NOME>_REPOSITORIO` — repositório restic (`rest:https://…`, `s3:…`, `/caminho`);
//! - `ZERIS_BACKUP_<NOME>_SENHA_ARQUIVO` — arquivo com a senha do repositório;
//! - `ZERIS_RESTIC` — binário do restic (padrão: `restic` no PATH).
//!
//! Credenciais do provedor (ex.: `AWS_ACCESS_KEY_ID`, `B2_ACCOUNT_ID`) seguem o padrão do restic
//! e passam pelo ambiente do processo.
//!
//! Só destino **externo** (repositório remoto) conta para o selo "protegido às HH:MM": um
//! repositório num caminho local não protege contra a perda do host.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use rusqlite::Transaction;
use serde_json::Value;

use crate::blobs::ArmazemBlobs;
use crate::config::Config;
use crate::db::Banco;
use crate::erro::Erro;
use crate::{relogio, snapshot, verificacao};

/// [HIPÓTESE] Snapshots locais de backup mantidos em `<dados>/snapshots` (os de antes de
/// migração não entram na conta). O ADR 0012 fala em 48 horários; com ciclos mais frequentes,
/// isso cobre menos tempo, e os backups externos guardam o histórico longo.
pub const SNAPSHOTS_LOCAIS_MANTIDOS: usize = 48;

/// Rótulo dos snapshots do banco feitos pelo motor (`zeris-backup-<carimbo>.db`).
const ROTULO: &str = "backup";

/// Esquemas de repositório restic que ficam fora do host.
const ESQUEMAS_EXTERNOS: &[&str] = &["rest", "s3", "b2", "sftp", "azure", "gs", "swift", "rclone"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Destino {
    pub nome: String,
    pub repositorio: String,
    pub senha_arquivo: PathBuf,
    pub externo: bool,
}

/// `true` se o repositório fica fora do host (`rest:`, `s3:`, `b2:`…). Caminho local, inclusive
/// `local:` ou `C:\…`, não é externo.
pub fn repositorio_externo(repositorio: &str) -> bool {
    repositorio
        .split_once(':')
        .is_some_and(|(esquema, _)| ESQUEMAS_EXTERNOS.contains(&esquema.to_ascii_lowercase().as_str()))
}

/// Lê os destinos com `ler(variavel)`. Lista vazia = nenhum destino configurado.
pub fn destinos(ler: impl Fn(&str) -> Option<String>) -> Result<Vec<Destino>, Erro> {
    let Some(lista) = ler("ZERIS_BACKUP_DESTINOS") else {
        return Ok(Vec::new());
    };
    let mut destinos = Vec::new();
    for nome in lista.split(',').map(str::trim).filter(|n| !n.is_empty()) {
        let nome = nome.to_ascii_lowercase();
        if !nome.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()) || nome.len() > 20 {
            return Err(Erro::Invalido(format!(
                "nome de destino de backup inválido: {nome:?} (use a-z e 0-9)"
            )));
        }
        if destinos.iter().any(|d: &Destino| d.nome == nome) {
            return Err(Erro::Invalido(format!("destino de backup repetido: {nome:?}")));
        }
        let prefixo = format!("ZERIS_BACKUP_{}", nome.to_ascii_uppercase());
        let exigir = |sufixo: &str| {
            let var = format!("{prefixo}_{sufixo}");
            ler(&var)
                .filter(|v| !v.trim().is_empty())
                .ok_or_else(|| Erro::Invalido(format!("falta a variável {var} do destino {nome:?}")))
        };
        let repositorio = exigir("REPOSITORIO")?;
        let senha_arquivo = PathBuf::from(exigir("SENHA_ARQUIVO")?);
        destinos.push(Destino {
            externo: repositorio_externo(&repositorio),
            nome,
            repositorio,
            senha_arquivo,
        });
    }
    Ok(destinos)
}

pub fn destinos_do_ambiente() -> Result<Vec<Destino>, Erro> {
    destinos(|v| std::env::var(v).ok())
}

/// Chamadas ao binário do restic.
#[derive(Debug, Clone)]
pub struct Restic {
    pub binario: PathBuf,
}

impl Default for Restic {
    fn default() -> Self {
        Self {
            binario: std::env::var_os("ZERIS_RESTIC").map_or_else(|| PathBuf::from("restic"), PathBuf::from),
        }
    }
}

impl Restic {
    /// Versão do restic, ou `None` se o binário não roda.
    pub fn versao(&self) -> Option<String> {
        let saida = Command::new(&self.binario).arg("version").stdin(Stdio::null()).output().ok()?;
        saida.status.success().then(|| String::from_utf8_lossy(&saida.stdout).trim().to_string())
    }

    /// Roda `restic <args>` contra o destino e devolve o stdout. O erro já vem sem o endereço
    /// do repositório (pode conter credencial) e cabe numa linha de estado.
    fn rodar(&self, d: &Destino, args: &[&str], dir: Option<&Path>) -> Result<String, String> {
        let mut cmd = Command::new(&self.binario);
        cmd.args(args)
            .env("RESTIC_REPOSITORY", &d.repositorio)
            .env("RESTIC_PASSWORD_FILE", &d.senha_arquivo)
            .env_remove("RESTIC_PASSWORD")
            .env_remove("RESTIC_PASSWORD_COMMAND")
            .env_remove("RESTIC_REPOSITORY_FILE")
            .stdin(Stdio::null());
        if let Some(dir) = dir {
            cmd.current_dir(dir);
        }
        let saida = cmd.output().map_err(|e| format!("não foi possível executar o restic: {e}"))?;
        if saida.status.success() {
            return Ok(String::from_utf8_lossy(&saida.stdout).into_owned());
        }
        let stderr = String::from_utf8_lossy(&saida.stderr);
        let ultima = stderr.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("sem mensagem");
        let codigo = saida.status.code().map_or_else(|| "sinal".to_string(), |c| c.to_string());
        Err(mascarar(&format!("restic {} falhou ({codigo}): {}", args[0], ultima.trim()), &d.repositorio))
    }
}

/// Tira o endereço do repositório da mensagem e limita o tamanho.
fn mascarar(msg: &str, repositorio: &str) -> String {
    let mut m = msg.replace(repositorio, "<repositório>");
    if m.chars().count() > 300 {
        m = m.chars().take(300).collect::<String>() + "…";
    }
    m
}

/// Resultado de uma execução num destino.
#[derive(Debug, Clone)]
pub struct Execucao {
    pub destino: String,
    pub externo: bool,
    pub sucesso: bool,
    pub restic_snapshot: Option<String>,
    pub mensagem: String,
}

fn registrar(
    tx: &Transaction<'_>,
    tipo: &str,
    e: &Execucao,
    iniciado_em: &str,
    protegido_ate: Option<&str>,
    snapshot_banco: Option<&str>,
) -> Result<(), Erro> {
    let agora = relogio::agora();
    tx.execute(
        "INSERT INTO backup_execucao (id, tipo, destino, externo, iniciado_em, concluido_em, sucesso,
                                      protegido_ate, snapshot_banco, restic_snapshot, mensagem)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        rusqlite::params![
            relogio::novo_id(),
            tipo,
            e.destino,
            e.externo,
            iniciado_em,
            agora,
            e.sucesso,
            protegido_ate.filter(|_| e.sucesso),
            snapshot_banco,
            e.restic_snapshot,
            e.mensagem,
        ],
    )?;
    // O sucesso de backup move o "protegido até"; a verificação só registra falha.
    let sucesso_em = (tipo == "backup" && e.sucesso).then_some(protegido_ate).flatten();
    let falha_em = (!e.sucesso).then_some(agora.as_str());
    tx.execute(
        "INSERT INTO backup_estado (destino, ultimo_sucesso_em, ultima_falha_em, ultima_mensagem, externo)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (destino) DO UPDATE SET
            ultimo_sucesso_em = coalesce(excluded.ultimo_sucesso_em, ultimo_sucesso_em),
            ultima_falha_em = coalesce(excluded.ultima_falha_em, ultima_falha_em),
            ultima_mensagem = excluded.ultima_mensagem,
            externo = excluded.externo",
        rusqlite::params![e.destino, sucesso_em, falha_em, e.mensagem, e.externo],
    )?;
    Ok(())
}

fn id_do_resumo(saida_json: &str) -> Option<String> {
    saida_json
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .find(|v| v["message_type"] == "summary")
        .and_then(|v| v["snapshot_id"].as_str().map(str::to_string))
}

/// Relatório de um ciclo.
#[derive(Debug)]
pub struct Ciclo {
    /// Nome do arquivo do snapshot do banco que foi copiado.
    pub snapshot_banco: String,
    /// Momento do snapshot: o que fica protegido com o sucesso de cada destino.
    pub protegido_ate: String,
    pub execucoes: Vec<Execucao>,
}

impl Ciclo {
    pub fn ok(&self) -> bool {
        !self.execucoes.is_empty() && self.execucoes.iter().all(|e| e.sucesso)
    }
}

/// Um ciclo completo: snapshot verificado do banco, `restic backup` do snapshot + blobs em cada
/// destino, registro de cada resultado e poda dos snapshots locais antigos.
pub fn executar(
    banco: &Banco,
    config: &Config,
    destinos: &[Destino],
    restic: &Restic,
) -> Result<Ciclo, Erro> {
    if destinos.is_empty() {
        return Err(Erro::Invalido("nenhum destino de backup configurado (ZERIS_BACKUP_DESTINOS)".into()));
    }
    let protegido_ate = relogio::agora();
    let caminho = banco.com_conexao_escrita(|c| snapshot::criar(c, &config.dir_snapshots(), ROTULO))?;
    let nome_snapshot = caminho
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| Erro::interno("nome de snapshot inválido"))?
        .to_string();
    let caminho_txt = caminho.to_str().ok_or_else(|| Erro::interno("caminho de snapshot não é UTF-8"))?;
    let blobs = config.dir_blobs();
    let blobs_txt = blobs.to_str().ok_or_else(|| Erro::interno("caminho de blobs não é UTF-8"))?;
    let tag_banco = format!("banco={nome_snapshot}");

    let mut execucoes = Vec::new();
    for d in destinos {
        let iniciado_em = relogio::agora();
        let r = restic.rodar(
            d,
            &[
                "backup",
                "--json",
                "--host",
                "zeris",
                "--tag",
                "zeris",
                "--tag",
                &tag_banco,
                caminho_txt,
                blobs_txt,
            ],
            None,
        );
        let e = match r {
            Ok(saida) => {
                let id = id_do_resumo(&saida);
                Execucao {
                    destino: d.nome.clone(),
                    externo: d.externo,
                    sucesso: true,
                    mensagem: format!("backup concluído (snapshot {})", id.as_deref().unwrap_or("?")),
                    restic_snapshot: id,
                }
            }
            Err(m) => Execucao {
                destino: d.nome.clone(),
                externo: d.externo,
                sucesso: false,
                restic_snapshot: None,
                mensagem: m,
            },
        };
        let registro = e.clone();
        let (pa, sb) = (protegido_ate.clone(), nome_snapshot.clone());
        banco.escrever_sync(move |tx| {
            registrar(tx, "backup", &registro, &iniciado_em, Some(&pa), Some(&sb))
        })?;
        execucoes.push(e);
    }
    podar_snapshots_locais(&config.dir_snapshots(), SNAPSHOTS_LOCAIS_MANTIDOS)?;
    Ok(Ciclo { snapshot_banco: nome_snapshot, protegido_ate, execucoes })
}

/// Apaga os snapshots de backup mais antigos, mantendo os `manter` mais recentes. O carimbo no
/// nome tem largura fixa, então a ordem do nome é a ordem do tempo.
pub fn podar_snapshots_locais(dir: &Path, manter: usize) -> Result<usize, Erro> {
    let Ok(entradas) = std::fs::read_dir(dir) else {
        return Ok(0);
    };
    let prefixo = format!("zeris-{ROTULO}-");
    let mut nomes: Vec<String> = entradas
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.starts_with(&prefixo) && n.ends_with(".db"))
        .collect();
    nomes.sort();
    let excedentes = nomes.len().saturating_sub(manter);
    for nome in &nomes[..excedentes] {
        std::fs::remove_file(dir.join(nome))?;
    }
    Ok(excedentes)
}

/// `restic init` nos destinos que ainda não têm repositório. Devolve os nomes criados.
pub fn iniciar(destinos: &[Destino], restic: &Restic) -> Result<Vec<String>, Erro> {
    let mut criados = Vec::new();
    for d in destinos {
        if restic.rodar(d, &["cat", "config"], None).is_ok() {
            continue;
        }
        restic.rodar(d, &["init"], None).map_err(|m| Erro::interno(format!("destino {:?}: {m}", d.nome)))?;
        criados.push(d.nome.clone());
    }
    Ok(criados)
}

/// `restic check` em cada destino, com registro. Falha marca o destino em `backup_estado`.
pub fn verificar(banco: &Banco, destinos: &[Destino], restic: &Restic) -> Result<Vec<Execucao>, Erro> {
    let mut execucoes = Vec::new();
    for d in destinos {
        let iniciado_em = relogio::agora();
        let r = restic.rodar(d, &["check"], None);
        let e = Execucao {
            destino: d.nome.clone(),
            externo: d.externo,
            sucesso: r.is_ok(),
            restic_snapshot: None,
            mensagem: r.map_or_else(|m| m, |_| "verificação do repositório ok".into()),
        };
        let registro = e.clone();
        banco.escrever_sync(move |tx| registrar(tx, "verificacao", &registro, &iniciado_em, None, None))?;
        execucoes.push(e);
    }
    Ok(execucoes)
}

fn procurar_snapshot_banco(dir: &Path) -> Option<PathBuf> {
    let prefixo = format!("zeris-{ROTULO}-");
    let mut achados = Vec::new();
    let mut pilha = vec![dir.to_path_buf()];
    while let Some(atual) = pilha.pop() {
        for e in std::fs::read_dir(&atual).ok()?.filter_map(Result::ok) {
            let caminho = e.path();
            if caminho.is_dir() {
                pilha.push(caminho);
            } else if e.file_name().to_str().is_some_and(|n| n.starts_with(&prefixo) && n.ends_with(".db")) {
                achados.push(caminho);
            }
        }
    }
    achados.into_iter().max_by(|a, b| a.file_name().cmp(&b.file_name()))
}

/// Restaura um snapshot do restic (padrão: o último) em `alvo`, já no formato de diretório de
/// dados do ZERIS (`db/zeris.db` + `blobs/`), e confere banco e blobs. `alvo` precisa não
/// existir ou estar vazio.
pub fn restaurar(
    destino: &Destino,
    alvo: &Path,
    snapshot: Option<&str>,
    restic: &Restic,
) -> Result<verificacao::Relatorio, Erro> {
    if alvo.exists() && std::fs::read_dir(alvo)?.next().is_some() {
        return Err(Erro::Invalido(format!("o diretório {} não está vazio", alvo.display())));
    }
    std::fs::create_dir_all(alvo)?;
    let bruto = alvo.join(".restauracao-restic");
    let bruto_txt = bruto.to_str().ok_or_else(|| Erro::interno("caminho não é UTF-8"))?;
    let qual = snapshot.unwrap_or("latest");
    let mut args = vec!["restore", qual, "--target", bruto_txt];
    if snapshot.is_none() {
        args.extend(["--host", "zeris", "--tag", "zeris"]);
    }
    restic.rodar(destino, &args, None).map_err(Erro::Interno)?;

    let banco_restaurado = procurar_snapshot_banco(&bruto)
        .ok_or_else(|| Erro::interno("o snapshot restaurado não tem o arquivo do banco"))?;
    let blobs_restaurados = banco_restaurado
        .parent()
        .and_then(Path::parent)
        .map(|p| p.join("blobs"))
        .ok_or_else(|| Erro::interno("estrutura restaurada inesperada"))?;
    std::fs::create_dir_all(alvo.join("db"))?;
    std::fs::rename(&banco_restaurado, alvo.join("db").join("zeris.db"))?;
    if blobs_restaurados.is_dir() {
        std::fs::rename(&blobs_restaurados, alvo.join("blobs"))?;
    }
    std::fs::remove_dir_all(&bruto)?;

    let config = Config::para_dir(alvo);
    let banco = Banco::abrir(&config.caminho_banco())?;
    let blobs = ArmazemBlobs::abrir(&config.dir_blobs(), &config.dir_tmp(), config.limite_upload_bytes)?;
    verificacao::verificar(&banco, &blobs)
}

#[cfg(test)]
mod testes {
    use std::collections::HashMap;

    use super::*;

    fn ambiente(pares: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let mapa: HashMap<String, String> =
            pares.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        move |k| mapa.get(k).cloned()
    }

    #[test]
    fn externo_so_para_repositorio_remoto() {
        for r in [
            "rest:https://pc.exemplo.test:8000/zeris",
            "s3:s3.exemplo.test/balde",
            "b2:balde:zeris",
            "sftp:u@h:/r",
        ] {
            assert!(repositorio_externo(r), "{r}");
        }
        for r in ["/var/backup/zeris", "local:/var/backup", r"C:\backup\zeris", "relativo/repo"] {
            assert!(!repositorio_externo(r), "{r}");
        }
    }

    #[test]
    fn le_destinos_do_ambiente() {
        assert!(destinos(ambiente(&[])).unwrap().is_empty());
        let d = destinos(ambiente(&[
            ("ZERIS_BACKUP_DESTINOS", " pc , Nuvem"),
            ("ZERIS_BACKUP_PC_REPOSITORIO", "rest:https://pc.exemplo.test/zeris"),
            ("ZERIS_BACKUP_PC_SENHA_ARQUIVO", "/segredos/pc"),
            ("ZERIS_BACKUP_NUVEM_REPOSITORIO", "/var/backup/teste"),
            ("ZERIS_BACKUP_NUVEM_SENHA_ARQUIVO", "/segredos/nuvem"),
        ]))
        .unwrap();
        assert_eq!(d.len(), 2);
        assert_eq!((d[0].nome.as_str(), d[0].externo), ("pc", true));
        assert_eq!((d[1].nome.as_str(), d[1].externo), ("nuvem", false));

        let falta =
            destinos(ambiente(&[("ZERIS_BACKUP_DESTINOS", "pc"), ("ZERIS_BACKUP_PC_REPOSITORIO", "/r")]));
        assert!(falta.unwrap_err().to_string().contains("ZERIS_BACKUP_PC_SENHA_ARQUIVO"));
        assert!(destinos(ambiente(&[("ZERIS_BACKUP_DESTINOS", "p-c")])).is_err());
    }

    #[test]
    fn mensagem_nao_expoe_o_repositorio() {
        let m = mascarar("Fatal: unable to open rest:https://u:segredo@h/r", "rest:https://u:segredo@h/r");
        assert!(!m.contains("segredo"));
        assert!(m.contains("<repositório>"));
    }

    #[test]
    fn le_o_id_do_resumo_json() {
        let saida =
            "{\"message_type\":\"status\"}\n{\"message_type\":\"summary\",\"snapshot_id\":\"abc123\"}\n";
        assert_eq!(id_do_resumo(saida).as_deref(), Some("abc123"));
        assert_eq!(id_do_resumo("texto"), None);
    }

    #[test]
    fn poda_mantem_os_mais_recentes_e_ignora_outros_snapshots() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..5 {
            std::fs::write(dir.path().join(format!("zeris-backup-2026120{i}T000000000Z.db")), "x").unwrap();
        }
        std::fs::write(dir.path().join("zeris-pre-migracao-20261201T000000000Z.db"), "x").unwrap();
        assert_eq!(podar_snapshots_locais(dir.path(), 2).unwrap(), 3);
        let mut sobrou: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        sobrou.sort();
        assert_eq!(
            sobrou,
            [
                "zeris-backup-20261203T000000000Z.db",
                "zeris-backup-20261204T000000000Z.db",
                "zeris-pre-migracao-20261201T000000000Z.db"
            ]
        );
    }
}
