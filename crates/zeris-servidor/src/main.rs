//! Binário `zeris`: servidor e comandos de operação.

use std::io::{BufRead, IsTerminal};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use anyhow::{Context, bail};
use clap::{Parser, Subcommand};
use zeris_dominio::Papel;
use zeris_servidor::blobs::ArmazemBlobs;
use zeris_servidor::config::{Config, origens_locais};
use zeris_servidor::db::Banco;
use zeris_servidor::http::{Estado, rotas};
use zeris_servidor::{auth, contas, migracoes, snapshot, verificacao};

#[derive(Parser)]
#[command(name = "zeris", version, about = "ZERIS — servidor e operação")]
struct Cli {
    /// Diretório de dados (banco, blobs, tmp, snapshots).
    #[arg(long, env = "ZERIS_DADOS", default_value = "dados-dev", global = true)]
    dados: PathBuf,

    #[command(subcommand)]
    comando: Comando,
}

#[derive(Subcommand)]
enum Comando {
    /// Sobe o servidor HTTP (aplica migrações pendentes com snapshot antes).
    Serve {
        #[arg(long, env = "ZERIS_ENDERECO", default_value = "127.0.0.1:8480")]
        endereco: std::net::SocketAddr,
        /// Origens aceitas para escrita, separadas por vírgula (ex.: https://zeris.<tailnet>.ts.net).
        #[arg(long, env = "ZERIS_ORIGENS", value_delimiter = ',')]
        origens: Vec<String>,
        /// Diretório com a interface compilada (`npm run build` em web/).
        #[arg(long, env = "ZERIS_WEB", default_value = "web/dist")]
        web: PathBuf,
    },
    /// Imprime o contrato OpenAPI da API (usado para gerar os tipos da interface).
    Openapi,
    /// Aplica migrações pendentes (com snapshot verificado antes, se o banco já existir).
    Migrate,
    /// Gera um snapshot verificado do banco em <dados>/snapshots.
    Snapshot {
        #[arg(long, default_value = "manual")]
        rotulo: String,
    },
    /// Confere integridade do banco e de todos os blobs registrados.
    Verificar,
    /// Cria um usuário com papel Direção. A senha é pedida sem eco.
    CriarAdmin {
        #[arg(long)]
        login: String,
        #[arg(long)]
        nome: String,
    },
    /// Define uma senha nova para o usuário e revoga as sessões dele.
    RedefinirSenha {
        #[arg(long)]
        login: String,
    },
    /// Emergência: gera um link de redefinição de senha (uso único) e o imprime no terminal.
    /// Revoga os links de redefinição anteriores desse usuário.
    GerarRedefinicao {
        #[arg(long)]
        login: String,
        /// Origem pública usada no link (a primeira vale), a mesma do `serve`.
        #[arg(long, env = "ZERIS_ORIGENS", value_delimiter = ',')]
        origens: Vec<String>,
    },
}

fn main() -> ExitCode {
    iniciar_logs();
    let cli = Cli::parse();
    match executar(cli) {
        Ok(codigo) => codigo,
        Err(e) => {
            eprintln!("erro: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn iniciar_logs() {
    use tracing_subscriber::EnvFilter;
    let filtro = EnvFilter::try_from_env("ZERIS_LOG").unwrap_or_else(|_| EnvFilter::new("info"));
    let json = std::env::var("ZERIS_LOG_FORMATO").is_ok_and(|v| v == "json");
    let base = tracing_subscriber::fmt().with_env_filter(filtro).with_writer(std::io::stderr);
    if json {
        base.json().init();
    } else {
        base.init();
    }
}

fn abrir(config: &Config) -> anyhow::Result<(Banco, ArmazemBlobs)> {
    let banco = Banco::abrir(&config.caminho_banco()).context("abrindo o banco")?;
    let blobs = ArmazemBlobs::abrir(&config.dir_blobs(), &config.dir_tmp(), config.limite_upload_bytes)
        .context("abrindo o armazém de blobs")?;
    Ok((banco, blobs))
}

fn migrar(banco: &Banco, config: &Config) -> anyhow::Result<()> {
    let r = banco.com_conexao_escrita(|c| migracoes::migrar(c, &config.dir_snapshots()))?;
    if let Some(s) = &r.snapshot {
        tracing::info!(snapshot = %s.display(), "snapshot antes da migração");
    }
    if r.aplicadas.is_empty() {
        tracing::info!(versao = r.versao_anterior, "banco já está atualizado");
    } else {
        tracing::info!(de = r.versao_anterior, aplicadas = ?r.aplicadas, "migrações aplicadas");
    }
    Ok(())
}

fn executar(cli: Cli) -> anyhow::Result<ExitCode> {
    let mut config = Config::para_dir(&cli.dados);
    match cli.comando {
        Comando::Serve { endereco, origens, web } => {
            config.endereco = endereco;
            if web.join("index.html").is_file() {
                config.dir_web = Some(web);
            } else {
                tracing::warn!(dir = %web.display(), "interface não encontrada; servindo só a API (rode `npm run build` em web/)");
            }
            config.origens = if origens.is_empty() { origens_locais(endereco) } else { origens };
            if !endereco.ip().is_loopback() {
                tracing::warn!(%endereco, "escutando fora do loopback: só faça isso dentro de contêiner com a porta publicada em 127.0.0.1");
            }
            let (banco, blobs) = abrir(&config)?;
            migrar(&banco, &config)?;
            let removidos = blobs.limpar_tmp(Duration::from_secs(3600))?;
            if removidos > 0 {
                tracing::info!(removidos, "temporários de upload abandonados removidos");
            }
            servir(Estado::novo(banco, blobs, config))?;
        }
        Comando::Openapi => {
            print!("{}", zeris_servidor::api::json());
        }
        Comando::Migrate => {
            let (banco, _) = abrir(&config)?;
            migrar(&banco, &config)?;
        }
        Comando::Snapshot { rotulo } => {
            if !rotulo.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
                bail!("rótulo só pode ter letras, números e hífen");
            }
            let (banco, _) = abrir(&config)?;
            let caminho =
                banco.com_conexao_escrita(|c| snapshot::criar(c, &config.dir_snapshots(), &rotulo))?;
            println!("{}", caminho.display());
        }
        Comando::Verificar => {
            let (banco, blobs) = abrir(&config)?;
            let rel = verificacao::verificar(&banco, &blobs)?;
            println!("{rel}");
            if !rel.ok() {
                return Ok(ExitCode::FAILURE);
            }
        }
        Comando::CriarAdmin { login, nome } => {
            let (banco, _) = abrir(&config)?;
            migrar(&banco, &config)?;
            let senha = pedir_senha_nova()?;
            banco.escrever_sync(|tx| {
                auth::criar_usuario(
                    tx,
                    auth::NovoUsuario {
                        login: &login,
                        nome: &nome,
                        papel: Papel::Direcao,
                        senha: &senha,
                        trocar_senha: true,
                    },
                    auth::Autor::Nenhum,
                    "cli",
                    None,
                )
            })?;
            println!(
                "Usuário {:?} criado (Direção). A troca de senha será exigida no primeiro acesso.",
                auth::normalizar_login(&login)
            );
        }
        Comando::RedefinirSenha { login } => {
            let (banco, _) = abrir(&config)?;
            let senha = pedir_senha_nova()?;
            banco.escrever_sync(|tx| auth::redefinir_senha(tx, &login, &senha, None, "cli"))?;
            println!("Senha redefinida e sessões de {login:?} revogadas.");
        }
        Comando::GerarRedefinicao { login, origens } => {
            if !origens.is_empty() {
                config.origens = origens;
            }
            let origem = config.origem_publica().context("nenhuma origem configurada")?.to_string();
            if origens_locais(config.endereco).contains(&origem) {
                tracing::warn!(%origem, "link com origem local; em produção passe --origens ou ZERIS_ORIGENS");
            }
            let (banco, _) = abrir(&config)?;
            migrar(&banco, &config)?;
            let link = banco
                .escrever_sync(|tx| {
                    let id = contas::usuario_por_login(tx, &login)?;
                    contas::gerar_redefinicao(tx, None, &id, "cli")
                })
                .map_err(|e| match e {
                    zeris_servidor::erro::Erro::NaoEncontrado => {
                        anyhow::anyhow!("usuário {login:?} não existe")
                    }
                    e => e.into(),
                })?;
            println!("{}", contas::montar_link(&origem, &link.token));
            eprintln!("Link de uso único para {login:?}, válido até {} (UTC).", link.expira_em);
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// Lê a senha sem eco no terminal; em entrada redirecionada, lê uma linha (para automação).
fn pedir_senha_nova() -> anyhow::Result<String> {
    if std::io::stdin().is_terminal() {
        let s1 = rpassword::prompt_password("Senha nova: ")?;
        let s2 = rpassword::prompt_password("Repita a senha: ")?;
        if s1 != s2 {
            bail!("as senhas não conferem");
        }
        Ok(s1)
    } else {
        let mut linha = String::new();
        std::io::stdin().lock().read_line(&mut linha)?;
        Ok(linha.trim_end_matches(['\r', '\n']).to_string())
    }
}

fn servir(estado: Estado) -> anyhow::Result<()> {
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    rt.block_on(async move {
        let endereco = estado.config.endereco;
        let ouvinte =
            tokio::net::TcpListener::bind(endereco).await.with_context(|| format!("abrindo {endereco}"))?;
        tracing::info!(%endereco, "ZERIS no ar");
        axum::serve(ouvinte, rotas(estado)).with_graceful_shutdown(sinal_de_parada()).await?;
        tracing::info!("encerrado");
        Ok(())
    })
}

async fn sinal_de_parada() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let termino = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let termino = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {},
        () = termino => {},
    }
}
