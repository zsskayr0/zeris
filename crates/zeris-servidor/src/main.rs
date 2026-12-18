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
use zeris_servidor::{
    auth, backup, contas, escalas_lote, feriados_lote, migracoes, sintetico, snapshot, verificacao,
    vinculos_lote,
};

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
    /// Cadastro de cargos em massa, sem a interface (auditado com origem `cli`).
    Cargos {
        #[command(subcommand)]
        acao: AcaoCargos,
    },
    /// Feriados em massa: gera os nacionais do ano e importa estaduais e municipais de um CSV
    /// (auditado com origem `cli`).
    Feriados {
        #[command(subcommand)]
        acao: AcaoFeriados,
    },
    /// Escalas e âncoras: correções em massa do histórico (auditadas com origem `cli`).
    Escalas {
        #[command(subcommand)]
        acao: AcaoEscalas,
    },
    /// Correções de um vínculo (auditadas com origem `cli`).
    Vinculos {
        #[command(subcommand)]
        acao: AcaoVinculos,
    },
    /// Pessoas e vínculos em massa, a partir de um CSV (auditado com origem `cli`).
    Pessoas {
        #[command(subcommand)]
        acao: AcaoPessoas,
    },
    /// Documentos em massa, a partir de uma pasta no disco (auditado com origem `cli`).
    Documentos {
        #[command(subcommand)]
        acao: AcaoDocumentos,
    },
    /// Define uma senha nova para o usuário e revoga as sessões dele.
    RedefinirSenha {
        #[arg(long)]
        login: String,
    },
    /// Ciclo de backup: snapshot verificado do banco e restic (banco + blobs) para cada destino
    /// de ZERIS_BACKUP_DESTINOS. Registra o resultado por destino (selo "protegido às HH:MM").
    Backup,
    /// Cria (`restic init`) os repositórios dos destinos que ainda não existem.
    BackupIniciar,
    /// `restic check` em cada destino, com registro do resultado.
    BackupVerificar,
    /// Restaura um backup num diretório novo (formato de diretório de dados do ZERIS) e confere
    /// banco e blobs. Não precisa do banco atual: serve para reconstruir em outro host.
    Restaurar {
        /// Nome do destino em ZERIS_BACKUP_DESTINOS.
        #[arg(long)]
        destino: String,
        /// Diretório de saída (inexistente ou vazio).
        #[arg(long)]
        para: PathBuf,
        /// Id do snapshot do restic (padrão: o último).
        #[arg(long)]
        snapshot: Option<String>,
    },
    /// Desenvolvimento: popula um banco SEM usuários com dados claramente fictícios (usuários,
    /// aparelhos, preferências e convites) e imprime logins, senha e links. Recusa banco com usuário.
    GerarSinteticos {
        /// Semente do sorteio (mesma semente, mesmos dados).
        #[arg(long, default_value_t = 2026)]
        semente: u64,
        /// Usuários além dos três fixos (direcao, administrativo, consulta).
        #[arg(long, default_value_t = 6)]
        usuarios: usize,
        /// Pessoas fictícias na ficha do funcionário (com cargos, equipes e histórico).
        #[arg(long, default_value_t = 30)]
        pessoas: usize,
        /// Origem usada nos links impressos (a primeira vale).
        #[arg(long, env = "ZERIS_ORIGENS", value_delimiter = ',')]
        origens: Vec<String>,
    },
    /// Desenvolvimento: grava um arquivo sintético no modelo de importação de ocorrências
    /// (`.xlsx` ou `.csv`, pela extensão), com nomes de pessoas do banco de desenvolvimento
    /// (até 6). Não grava nada no banco.
    GerarOcorrenciasSinteticas {
        #[arg(long)]
        saida: PathBuf,
        /// Primeira data das ocorrências (aaaa-mm-dd).
        #[arg(long, default_value = "2026-01-05")]
        inicio: String,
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

#[derive(Subcommand)]
enum AcaoDocumentos {
    /// Importa uma pasta (e subpastas) para a fila "A classificar". Só lê a origem; reimportar
    /// não duplica. Pessoa e categoria ficam como sugestão.
    Importar {
        pasta: PathBuf,
        /// Login do usuário Direção em nome de quem a importação fica na auditoria.
        #[arg(long)]
        usuario: String,
        /// Só mostra o que faria, sem gravar.
        #[arg(long)]
        simular: bool,
    },
}

#[derive(Subcommand)]
enum AcaoPessoas {
    /// Imprime o cabeçalho do CSV e uma linha fictícia de exemplo.
    Modelo,
    /// Importa um CSV (UTF-8, `;`, uma linha por vínculo). Tudo ou nada; só preenche o que está
    /// vazio. A saída não mostra nome nem CPF.
    Importar {
        arquivo: PathBuf,
        /// Login do usuário Direção em nome de quem a importação fica na auditoria.
        #[arg(long)]
        usuario: String,
        /// Só mostra o que faria, sem gravar.
        #[arg(long)]
        simular: bool,
    },
}

fn importar_pessoas(
    config: &Config,
    arquivo: &std::path::Path,
    usuario: &str,
    simular: bool,
) -> anyhow::Result<()> {
    use zeris_servidor::importacao_pessoas::{self, Situacao};
    // Sem o caminho na mensagem: o nome do arquivo pode identificar alguém.
    let texto = std::fs::read_to_string(arquivo).context("lendo o CSV (precisa ser UTF-8)")?;
    let (banco, _) = abrir(config)?;
    let r = banco.com_conexao_escrita(|c| importacao_pessoas::importar(c, &texto, usuario, simular))?;
    for l in &r.linhas {
        let o_que = match &l.situacao {
            Situacao::Criada => "criada".to_string(),
            Situacao::Completada => "completada".to_string(),
            Situacao::JaExiste => "já existe".to_string(),
            Situacao::Diverge(c) => format!("diverge ({})", c.join(", ")),
            Situacao::Erro(e) => format!("erro ({e})"),
        };
        let matricula = l.matricula.map_or_else(String::new, |m| format!("#{m}"));
        println!("linha {:>4}  {matricula:<8} {o_que}", l.numero);
    }
    let n = |f: fn(&Situacao) -> bool| r.linhas.iter().filter(|l| f(&l.situacao)).count();
    println!(
        "{} criadas, {} completadas, {} já existiam, {} divergem, {} com erro.",
        n(|s| *s == Situacao::Criada),
        n(|s| *s == Situacao::Completada),
        n(|s| *s == Situacao::JaExiste),
        n(|s| matches!(s, Situacao::Diverge(_))),
        r.erros()
    );
    if r.erros() > 0 {
        bail!("nada foi gravado: corrija as linhas com erro e rode de novo");
    }
    if r.aplicado {
        println!("Gravado (lote {}).", r.lote_id);
    } else {
        println!("Simulação: nada foi gravado.");
    }
    Ok(())
}

#[derive(Subcommand)]
enum AcaoCargos {
    /// Cria cargos e reajusta salários a partir de um CSV (colunas: nome; cbo; salario;
    /// a_partir_de). Tudo ou nada, numa transação; rodar de novo não muda nada. Não apaga cargo.
    Importar {
        arquivo: PathBuf,
        /// Login do usuário Direção em nome de quem a importação fica na auditoria.
        #[arg(long)]
        usuario: String,
        /// Só mostra o que faria, sem gravar.
        #[arg(long)]
        simular: bool,
    },
}

#[derive(Subcommand)]
enum AcaoVinculos {
    /// Troca para externo um vínculo CLT, informal ou contrato que ainda não tem uso: tira a
    /// matrícula, o cargo, a escala e o departamento.
    TornarExterno {
        #[arg(long)]
        matricula: i64,
        /// Login do usuário Direção em nome de quem a correção fica na auditoria.
        #[arg(long)]
        usuario: String,
        /// Só confere se pode, sem gravar.
        #[arg(long)]
        simular: bool,
    },
    /// Lista os pares de vínculos CLT, informal ou contrato de uma mesma pessoa que já se
    /// sobrepõem no tempo (a regra D53 só vale para gravações novas; estes ficam como estão).
    /// Mostra só matrícula, tipo e período, sem nomes. Só lê.
    Sobrepostos,
}

#[derive(Subcommand)]
enum AcaoEscalas {
    /// Estende o começo do histórico até `--desde`: a primeira âncora de cada equipe e a primeira
    /// escala de cada vínculo aberto passam a começar em `desde` (a escala, em
    /// `max(desde, admissão)`), sem mudar a fase do ciclo nem o valor. Quem não tem escala é só
    /// listado. Tudo numa transação.
    EstenderInicio {
        /// Primeiro dia que precisa ter âncora e escala (AAAA-MM-DD).
        #[arg(long, conflicts_with = "desde_admissao", required_unless_present = "desde_admissao")]
        desde: Option<String>,
        /// Cada vínculo aberto e ativo (nem desligado, nem afastado hoje) começa na própria
        /// admissão; a âncora da equipe, na menor admissão dela. Sem admissão: "a confirmar".
        #[arg(long)]
        desde_admissao: bool,
        /// Só estas equipes (repita a opção); sem ela, todas.
        #[arg(long = "equipe")]
        equipe: Vec<String>,
        /// Login do usuário Direção em nome de quem as correções ficam na auditoria.
        #[arg(long)]
        usuario: String,
        /// Só mostra o que faria, sem gravar.
        #[arg(long)]
        simular: bool,
    },
}

fn imprimir_escalas(r: &zeris_servidor::escalas_lote::Relatorio) -> anyhow::Result<()> {
    use zeris_servidor::escalas_lote::{Acao, Item};
    for l in &r.linhas {
        let o_que = match &l.acao {
            Acao::Atualizar { de, para } => format!("atualizar: início {de} -> {para}"),
            Acao::SemMudanca => "sem mudança".to_string(),
            Acao::SemEscala => "sem escala, a definir".to_string(),
            Acao::SemAncora => "sem âncora, a definir".to_string(),
            Acao::AdmissaoAConfirmar => "admissão a confirmar (não mexido)".to_string(),
            Acao::Erro(e) => format!("ERRO: {e}"),
        };
        let (o_item, equipe) = match l.item {
            Item::Ancora => ("âncora", String::new()),
            Item::Escala => ("escala", l.equipe.clone().unwrap_or_else(|| "-".into())),
        };
        let aviso = l.aviso.as_ref().map(|a| format!("  [AVISO: {a}]")).unwrap_or_default();
        println!("{o_item:<7} {:<8} {:<40} {o_que}{aviso}", equipe, l.quem);
    }
    let n = |f: fn(&Acao) -> bool| r.linhas.iter().filter(|l| f(&l.acao)).count();
    println!(
        "{} a atualizar, {} sem mudança, {} sem escala/âncora ou admissão (a definir), {} com erro.",
        n(|a| matches!(a, Acao::Atualizar { .. })),
        n(|a| *a == Acao::SemMudanca),
        n(|a| matches!(a, Acao::SemEscala | Acao::SemAncora | Acao::AdmissaoAConfirmar)),
        r.erros()
    );
    if r.erros() > 0 {
        anyhow::bail!("nada foi gravado: corrija os erros e rode de novo");
    }
    if r.aplicado {
        println!("Gravado (lote {}).", r.lote_id);
    } else {
        println!("Simulação: nada foi gravado.");
    }
    Ok(())
}

#[derive(Subcommand)]
enum AcaoFeriados {
    /// Cria os feriados nacionais fixos do ano, cada um com a lei, e as datas móveis pela Páscoa
    /// (Carnaval, Quarta-feira de Cinzas e Corpus Christi) como `facultativo`. Não duplica. A
    /// Sexta-feira Santa não entra: é feriado religioso definido pelo município (Lei 9.093/1995).
    Gerar {
        ano: i32,
        /// Login do usuário Direção em nome de quem os feriados ficam na auditoria.
        #[arg(long)]
        usuario: String,
        /// Só mostra o que faria, sem gravar.
        #[arg(long)]
        simular: bool,
    },
    /// Importa feriados de um CSV (colunas: data;nome;tipo;abrangencia;uf;municipio_ibge;fonte).
    /// Tudo ou nada, numa transação; rodar de novo não muda nada.
    Importar {
        arquivo: PathBuf,
        #[arg(long)]
        usuario: String,
        #[arg(long)]
        simular: bool,
    },
}

fn imprimir_feriados(r: &zeris_servidor::feriados_lote::Relatorio) -> anyhow::Result<()> {
    use zeris_servidor::feriados_lote::Acao;
    for l in &r.linhas {
        let o_que = match &l.acao {
            Acao::Criar => "criar".to_string(),
            Acao::Atualizar => "atualizar".to_string(),
            Acao::SemMudanca => "sem mudança".to_string(),
            Acao::Erro(e) => format!("ERRO: {e}"),
        };
        println!("linha {:>4}  {}  {:<12} {:<44} {o_que}", l.numero, l.data, l.tipo.codigo(), l.nome);
    }
    let n = |f: fn(&Acao) -> bool| r.linhas.iter().filter(|l| f(&l.acao)).count();
    println!(
        "{} a criar, {} a atualizar, {} sem mudança, {} com erro.",
        n(|a| *a == Acao::Criar),
        n(|a| *a == Acao::Atualizar),
        n(|a| *a == Acao::SemMudanca),
        r.erros()
    );
    if r.erros() > 0 {
        anyhow::bail!("nada foi gravado: corrija as linhas com erro e rode de novo");
    }
    if r.aplicado {
        println!("Gravado (lote {}).", r.lote_id);
    } else {
        println!("Simulação: nada foi gravado.");
    }
    Ok(())
}

fn importar_cargos(
    config: &Config,
    arquivo: &std::path::Path,
    usuario: &str,
    simular: bool,
) -> anyhow::Result<()> {
    use zeris_servidor::importacao_cargos::{self, Acao};
    let texto = std::fs::read_to_string(arquivo).with_context(|| format!("lendo {}", arquivo.display()))?;
    let (banco, _) = abrir(config)?;
    let r = banco.com_conexao_escrita(|c| importacao_cargos::importar(c, &texto, usuario, simular))?;
    let reais = |c: i64| format!("R$ {},{:02}", c / 100, c % 100);
    for l in &r.linhas {
        let o_que = match &l.acao {
            Acao::Criar => "criar".to_string(),
            Acao::Reajustar { de, para } => {
                format!(
                    "salário {} → {}",
                    de.map(reais).unwrap_or_else(|| "sem salário".into()),
                    reais(*para)
                )
            }
            Acao::SemMudanca => "sem mudança".to_string(),
            Acao::Erro(e) => format!("ERRO: {e}"),
        };
        println!("linha {:>4}  {:<40} {o_que}", l.numero, l.nome);
    }
    let n = |f: fn(&Acao) -> bool| r.linhas.iter().filter(|l| f(&l.acao)).count();
    println!(
        "{} a criar, {} a reajustar, {} sem mudança, {} com erro.",
        n(|a| *a == Acao::Criar),
        n(|a| matches!(a, Acao::Reajustar { .. })),
        n(|a| *a == Acao::SemMudanca),
        r.erros()
    );
    if r.erros() > 0 {
        anyhow::bail!("nada foi gravado: corrija as linhas com erro e rode de novo");
    }
    if r.aplicado {
        println!("Gravado (lote {}).", r.lote_id);
    } else {
        println!("Simulação: nada foi gravado.");
    }
    Ok(())
}

fn importar_documentos(
    config: &Config,
    pasta: &std::path::Path,
    usuario: &str,
    simular: bool,
) -> anyhow::Result<()> {
    let (banco, blobs) = abrir(config)?;
    let r = banco.com_conexao_escrita(|c| {
        zeris_servidor::importacao_documentos::importar(c, &blobs, pasta, usuario, simular)
    })?;
    for i in &r.ignorados {
        println!("ignorado  {}: {}", i.caminho, i.motivo);
    }
    println!("Sugestões de pessoa nos documentos novos:");
    for s in &r.por_pessoa {
        println!("  {:<40} {:>5}", s.pessoa.as_deref().unwrap_or("(sem sugestão)"), s.quantidade);
    }
    println!("{} novos, {} já existiam, {} ignorados.", r.novos, r.ja_existiam, r.ignorados.len());
    match &r.lote_id {
        Some(l) => println!("Gravado (lote {l}). Classifique em \"A classificar\"."),
        None if r.simulado => println!("Simulação: nada foi gravado."),
        None => println!("Nada novo: nada foi gravado."),
    }
    Ok(())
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
    banco.escrever_sync(zeris_servidor::sistema::registrar_arranque)?;
    // Ocorrências anteriores à 0011: os dias afetados vêm da escala, em Rust.
    let n = banco.escrever_sync(zeris_servidor::ocorrencias::derivar_faltantes)?;
    if n > 0 {
        tracing::info!(ocorrencias = n, "dias afetados derivados das ocorrências antigas");
    }
    // Cidade de nascimento em texto livre que bate com um município da UF.
    let n = banco.escrever_sync(zeris_servidor::municipios::ligar_texto_livre)?;
    if n > 0 {
        tracing::info!(pessoas = n, "cidade de nascimento ligada ao município");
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
        Comando::Cargos { acao: AcaoCargos::Importar { arquivo, usuario, simular } } => {
            importar_cargos(&config, &arquivo, &usuario, simular)?;
        }
        Comando::Escalas {
            acao: AcaoEscalas::EstenderInicio { desde, desde_admissao, equipe, usuario, simular },
        } => {
            let modo = match desde {
                Some(d) if !desde_admissao => escalas_lote::Modo::Desde(
                    zeris_dominio::ler_data(&d).map_err(|e| anyhow::anyhow!("--desde: {e}"))?,
                ),
                _ => escalas_lote::Modo::Admissao,
            };
            let (banco, _) = abrir(&config)?;
            let r = banco.com_conexao_escrita(|c| {
                escalas_lote::estender_inicio(c, modo, &equipe, &usuario, simular)
            })?;
            imprimir_escalas(&r)?;
        }
        Comando::Vinculos { acao: AcaoVinculos::TornarExterno { matricula, usuario, simular } } => {
            let (banco, _) = abrir(&config)?;
            let r = banco
                .com_conexao_escrita(|c| vinculos_lote::tornar_externo(c, matricula, &usuario, simular))?;
            println!(
                "Vínculo {}: {}.",
                r.matricula,
                if r.aplicado {
                    "agora é externo, sem matrícula"
                } else {
                    "pode virar externo (simulação)"
                }
            );
        }
        Comando::Vinculos { acao: AcaoVinculos::Sobrepostos } => {
            let (banco, _) = abrir(&config)?;
            let pares = banco.com_conexao_escrita(|c| zeris_servidor::pessoas::vinculos_sobrepostos(c))?;
            if pares.is_empty() {
                println!("Nenhum par de vínculos se sobrepõe.");
            } else {
                println!("{} par(es) de vínculos se sobrepõem:", pares.len());
                for p in pares {
                    println!("  {p}");
                }
            }
        }
        Comando::Feriados { acao: AcaoFeriados::Gerar { ano, usuario, simular } } => {
            let (banco, _) = abrir(&config)?;
            let r = banco.com_conexao_escrita(|c| feriados_lote::gerar(c, ano, &usuario, simular))?;
            imprimir_feriados(&r)?;
        }
        Comando::Feriados { acao: AcaoFeriados::Importar { arquivo, usuario, simular } } => {
            let texto =
                std::fs::read_to_string(&arquivo).with_context(|| format!("lendo {}", arquivo.display()))?;
            let (banco, _) = abrir(&config)?;
            let r = banco.com_conexao_escrita(|c| feriados_lote::importar(c, &texto, &usuario, simular))?;
            imprimir_feriados(&r)?;
        }
        Comando::Pessoas { acao: AcaoPessoas::Modelo } => {
            print!("{}", zeris_servidor::importacao_pessoas::modelo());
        }
        Comando::Pessoas { acao: AcaoPessoas::Importar { arquivo, usuario, simular } } => {
            importar_pessoas(&config, &arquivo, &usuario, simular)?;
        }
        Comando::Documentos { acao: AcaoDocumentos::Importar { pasta, usuario, simular } } => {
            importar_documentos(&config, &pasta, &usuario, simular)?;
        }
        Comando::RedefinirSenha { login } => {
            let (banco, _) = abrir(&config)?;
            let senha = pedir_senha_nova()?;
            banco.escrever_sync(|tx| auth::redefinir_senha(tx, &login, &senha, None, "cli"))?;
            println!("Senha redefinida e sessões de {login:?} revogadas.");
        }
        Comando::Backup => {
            let destinos = backup::destinos_do_ambiente()?;
            let (banco, _) = abrir(&config)?;
            migrar(&banco, &config)?;
            let ciclo = backup::executar(&banco, &config, &destinos, &backup::Restic::default())?;
            println!("snapshot do banco: {} (protegido até {})", ciclo.snapshot_banco, ciclo.protegido_ate);
            imprimir_execucoes(&ciclo.execucoes);
            if !ciclo.ok() {
                return Ok(ExitCode::FAILURE);
            }
        }
        Comando::BackupIniciar => {
            let destinos = backup::destinos_do_ambiente()?;
            if destinos.is_empty() {
                bail!("nenhum destino de backup configurado (ZERIS_BACKUP_DESTINOS)");
            }
            let criados = backup::iniciar(&destinos, &backup::Restic::default())?;
            for d in &destinos {
                let situacao = if criados.contains(&d.nome) { "criado" } else { "já existia" };
                println!("{}: repositório {situacao}", d.nome);
            }
        }
        Comando::BackupVerificar => {
            let destinos = backup::destinos_do_ambiente()?;
            if destinos.is_empty() {
                bail!("nenhum destino de backup configurado (ZERIS_BACKUP_DESTINOS)");
            }
            let (banco, _) = abrir(&config)?;
            migrar(&banco, &config)?;
            let execucoes = backup::verificar(&banco, &destinos, &backup::Restic::default())?;
            imprimir_execucoes(&execucoes);
            if execucoes.iter().any(|e| !e.sucesso) {
                return Ok(ExitCode::FAILURE);
            }
        }
        Comando::Restaurar { destino, para, snapshot } => {
            let destinos = backup::destinos_do_ambiente()?;
            let d = destinos
                .iter()
                .find(|d| d.nome == destino.to_ascii_lowercase())
                .with_context(|| format!("destino {destino:?} não está em ZERIS_BACKUP_DESTINOS"))?;
            let rel = backup::restaurar(d, &para, snapshot.as_deref(), &backup::Restic::default())?;
            println!("{rel}");
            println!("restaurado em {} (use --dados com este diretório)", para.display());
            if !rel.ok() {
                return Ok(ExitCode::FAILURE);
            }
        }
        Comando::GerarOcorrenciasSinteticas { saida, inicio } => {
            let inicio = zeris_dominio::ler_data(&inicio).map_err(|e| anyhow::anyhow!("--inicio: {e}"))?;
            let nomes: Vec<String> = if config.caminho_banco().exists() {
                let (banco, _) = abrir(&config)?;
                banco.ler_sync(|c| {
                    let mut st = c.prepare(
                        "SELECT p.nome FROM pessoa p WHERE p.mesclada_em IS NULL AND EXISTS
                           (SELECT 1 FROM vinculo v WHERE v.pessoa_id = p.id AND v.tipo <> 'externo_extra')
                         ORDER BY p.nome LIMIT 6",
                    )?;
                    let v = st.query_map([], |r| r.get(0))?.collect::<Result<Vec<String>, _>>()?;
                    Ok(v)
                })?
            } else {
                Vec::new()
            };
            let nomes: Vec<&str> = if nomes.is_empty() {
                vec!["Ana Exemplo", "Bruno de Teste"]
            } else {
                nomes.iter().map(String::as_str).collect()
            };
            let csv = saida.extension().is_some_and(|e| e.eq_ignore_ascii_case("csv"));
            let bytes = zeris_servidor::importacao_ocorrencias::arquivo_sintetico(&nomes, inicio, csv)?;
            std::fs::write(&saida, bytes).with_context(|| format!("gravando {}", saida.display()))?;
            println!("Arquivo sintético gravado em {} ({} nomes).", saida.display(), nomes.len());
        }
        Comando::GerarSinteticos { semente, usuarios, pessoas, origens } => {
            if !origens.is_empty() {
                config.origens = origens;
            }
            let origem = config.origem_publica().context("nenhuma origem configurada")?.to_string();
            let (banco, blobs) = abrir(&config)?;
            migrar(&banco, &config)?;
            let opcoes = sintetico::Opcoes {
                semente,
                usuarios_extras: usuarios,
                pessoas,
                blobs: Some(blobs),
                ..Default::default()
            };
            let senha = opcoes.senha.clone();
            let r = banco.escrever_sync(move |tx| sintetico::popular(tx, &opcoes))?;
            println!("Dados sintéticos em {} ({}).", config.dir_dados.display(), sintetico::NOME_INSTITUICAO);
            println!("Senha de todas as contas: {senha}");
            for u in &r.usuarios {
                let situacao = if u.ativo { "" } else { " (desativado)" };
                println!("  {:<18} {:<14} {}{situacao}", u.login, u.papel.como_str(), u.nome);
            }
            for (nome, l) in &r.convites_pendentes {
                println!("Convite para {nome}: {}", contas::montar_link(&origem, &l.token));
            }
            let (login, l) = &r.redefinicao;
            println!("Redefinição de {login}: {}", contas::montar_link(&origem, &l.token));
            println!(
                "Pessoas: {} ({} cargos, {} equipes, {} documentos fictícios).",
                r.pessoas, r.cargos, r.equipes, r.documentos
            );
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

fn imprimir_execucoes(execucoes: &[backup::Execucao]) {
    for e in execucoes {
        let marca = if e.sucesso { "OK   " } else { "FALHA" };
        let tipo = if e.externo { "externo" } else { "local, não conta no selo" };
        println!("{marca} {} ({tipo}): {}", e.destino, e.mensagem);
    }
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
