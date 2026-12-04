//! Configuração e layout do diretório de dados (`ZERIS-INFRASTRUCTURE.md` §3).

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct Config {
    pub dir_dados: PathBuf,
    pub endereco: SocketAddr,
    /// Origens aceitas no cabeçalho `Origin` de requisições que alteram dados.
    pub origens: Vec<String>,
    /// `false` só em testes automatizados; navegadores aceitam cookie `Secure` em localhost.
    pub cookie_seguro: bool,
    /// [HIPÓTESE] sessão longa por dispositivo, deslizante.
    pub duracao_sessao: Duration,
    pub limite_upload_bytes: u64,
    /// Arquivos da interface (`web/dist`). `None` = só a API.
    pub dir_web: Option<PathBuf>,
}

impl Config {
    pub fn para_dir(dir_dados: &Path) -> Self {
        let endereco: SocketAddr = "127.0.0.1:8480".parse().expect("endereço fixo");
        Self {
            dir_dados: dir_dados.to_path_buf(),
            origens: origens_locais(endereco),
            endereco,
            cookie_seguro: true,
            duracao_sessao: Duration::from_secs(90 * 24 * 3600),
            limite_upload_bytes: 50 * 1024 * 1024,
            dir_web: None,
        }
    }

    /// Origem dos links compartilhados (convite, redefinição): a primeira de `origens`.
    pub fn origem_publica(&self) -> Option<&str> {
        self.origens.first().map(String::as_str)
    }

    pub fn caminho_banco(&self) -> PathBuf {
        self.dir_dados.join("db").join("zeris.db")
    }

    pub fn dir_blobs(&self) -> PathBuf {
        self.dir_dados.join("blobs")
    }

    pub fn dir_tmp(&self) -> PathBuf {
        self.dir_dados.join("tmp")
    }

    pub fn dir_snapshots(&self) -> PathBuf {
        self.dir_dados.join("snapshots")
    }
}

pub fn origens_locais(endereco: SocketAddr) -> Vec<String> {
    let porta = endereco.port();
    vec![format!("http://127.0.0.1:{porta}"), format!("http://localhost:{porta}")]
}
