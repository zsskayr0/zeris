//! Armazém de conteúdo endereçado por SHA-256 (ADR 0003).
//!
//! Protocolo de escrita:
//! 1. grava num arquivo temporário (`tmp/`), calculando o hash e contando bytes;
//! 2. confere os bytes mágicos contra a lista de tipos permitidos;
//! 3. `fsync` do arquivo;
//! 4. `rename` para `sha256/ab/cd/<hash>` (no mesmo sistema de arquivos) e `fsync` do diretório;
//! 5. só então o chamador registra o blob no banco, na mesma transação que o referencia.
//!
//! Falha em qualquer passo antes do rename não deixa nada além de um `.parcial`
//! em `tmp/` (removido na hora ou por `limpar_tmp`). Falha entre o rename e o commit
//! deixa um blob órfão, que o GC remove depois da carência.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use sha2::{Digest, Sha256};

const TAM_CABECALHO: usize = 512;
const TAM_BUFFER: usize = 64 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum ErroBlob {
    #[error("arquivo vazio")]
    Vazio,
    #[error("arquivo maior que o limite de {limite} bytes")]
    GrandeDemais { limite: u64 },
    #[error("tipo de arquivo não permitido (aceitos: PDF, JPEG, PNG, WEBP, HEIC, DOCX)")]
    TipoNaoPermitido,
    #[error("hash inválido")]
    HashInvalido,
    #[error(transparent)]
    Io(#[from] io::Error),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlobGravado {
    pub sha256: String,
    pub tamanho: u64,
    pub mime: &'static str,
    /// `false` quando o conteúdo já existia (deduplicado).
    pub novo: bool,
}

#[derive(Debug, Clone)]
pub struct ArmazemBlobs {
    raiz: PathBuf,
    tmp: PathBuf,
    limite_bytes: u64,
}

/// Remove o arquivo temporário se o protocolo for interrompido antes do rename.
struct GuardaTmp {
    caminho: Option<PathBuf>,
}

impl Drop for GuardaTmp {
    fn drop(&mut self) {
        if let Some(c) = self.caminho.take() {
            let _ = fs::remove_file(c);
        }
    }
}

pub fn hash_valido(sha: &str) -> bool {
    sha.len() == 64 && sha.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Detecta o tipo pelo conteúdo, nunca pela extensão ou pelo que o cliente declarou.
pub fn detectar_mime(cab: &[u8]) -> Option<&'static str> {
    if cab.starts_with(b"%PDF-") {
        return Some("application/pdf");
    }
    if cab.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some("image/jpeg");
    }
    if cab.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Some("image/png");
    }
    if cab.len() >= 12 && &cab[0..4] == b"RIFF" && &cab[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    if cab.len() >= 12 && &cab[4..8] == b"ftyp" {
        let marca = &cab[8..12];
        if [b"heic", b"heix", b"mif1", b"msf1", b"hevc", b"heim", b"heis"].iter().any(|m| marca == *m) {
            return Some("image/heic");
        }
    }
    if cab.starts_with(b"PK\x03\x04") && cab.len() >= 30 {
        // Nome da primeira entrada do ZIP (cabeçalho local: tamanho do nome em 26..28).
        let n = u16::from_le_bytes([cab[26], cab[27]]) as usize;
        if let Some(nome) = cab.get(30..30 + n) {
            let ooxml = nome == b"[Content_Types].xml"
                || nome.starts_with(b"word/")
                || nome.starts_with(b"_rels/")
                || nome.starts_with(b"docProps/");
            if ooxml {
                return Some("application/vnd.openxmlformats-officedocument.wordprocessingml.document");
            }
        }
    }
    None
}

impl ArmazemBlobs {
    /// `raiz` guarda `sha256/…`; `tmp` precisa estar no mesmo sistema de arquivos.
    pub fn abrir(raiz: &Path, tmp: &Path, limite_bytes: u64) -> io::Result<Self> {
        fs::create_dir_all(raiz.join("sha256"))?;
        fs::create_dir_all(tmp)?;
        Ok(Self { raiz: raiz.to_path_buf(), tmp: tmp.to_path_buf(), limite_bytes })
    }

    pub fn limite_bytes(&self) -> u64 {
        self.limite_bytes
    }

    pub fn caminho(&self, sha: &str) -> Result<PathBuf, ErroBlob> {
        if !hash_valido(sha) {
            return Err(ErroBlob::HashInvalido);
        }
        Ok(self.raiz.join("sha256").join(&sha[0..2]).join(&sha[2..4]).join(sha))
    }

    /// O diretório de blobs está acessível (para `/health/ready`).
    pub fn existe_raiz(&self) -> bool {
        self.raiz.join("sha256").is_dir() && self.tmp.is_dir()
    }

    pub fn existe(&self, sha: &str) -> bool {
        self.caminho(sha).is_ok_and(|c| c.is_file())
    }

    pub fn abrir_leitura(&self, sha: &str) -> Result<File, ErroBlob> {
        Ok(File::open(self.caminho(sha)?)?)
    }

    pub fn gravar(&self, leitor: impl Read) -> Result<BlobGravado, ErroBlob> {
        self.gravar_como(leitor, None)
    }

    /// Guarda um arquivo que o chamador já leu e conferiu (ex.: a planilha ou o CSV de uma
    /// importação), com o tipo dado, sem a detecção por assinatura.
    pub fn gravar_conferido(&self, leitor: impl Read, mime: &'static str) -> Result<BlobGravado, ErroBlob> {
        self.gravar_como(leitor, Some(mime))
    }

    fn gravar_como(
        &self,
        mut leitor: impl Read,
        dado: Option<&'static str>,
    ) -> Result<BlobGravado, ErroBlob> {
        let caminho_tmp = self.tmp.join(format!("{}.parcial", crate::relogio::novo_id()));
        let mut guarda = GuardaTmp { caminho: Some(caminho_tmp.clone()) };
        let mut arquivo = File::create_new(&caminho_tmp)?;

        let mut hasher = Sha256::new();
        let mut cabecalho = Vec::with_capacity(TAM_CABECALHO);
        let mut buf = vec![0u8; TAM_BUFFER];
        let mut total: u64 = 0;
        loop {
            let n = match leitor.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e.into()),
            };
            total += n as u64;
            if total > self.limite_bytes {
                return Err(ErroBlob::GrandeDemais { limite: self.limite_bytes });
            }
            if cabecalho.len() < TAM_CABECALHO {
                let falta = TAM_CABECALHO - cabecalho.len();
                cabecalho.extend_from_slice(&buf[..n.min(falta)]);
            }
            hasher.update(&buf[..n]);
            arquivo.write_all(&buf[..n])?;
        }
        if total == 0 {
            return Err(ErroBlob::Vazio);
        }
        let mime = dado.or_else(|| detectar_mime(&cabecalho)).ok_or(ErroBlob::TipoNaoPermitido)?;
        arquivo.sync_all()?;
        drop(arquivo);

        let sha256 = hex::encode(hasher.finalize());
        let destino = self.caminho(&sha256)?;
        if destino.is_file() {
            // Conteúdo idêntico já guardado: o guarda apaga o temporário.
            return Ok(BlobGravado { sha256, tamanho: total, mime, novo: false });
        }
        let dir = destino.parent().expect("destino tem diretório");
        fs::create_dir_all(dir)?;
        fs::rename(&caminho_tmp, &destino)?;
        guarda.caminho = None;
        sincronizar_diretorio(dir)?;
        marcar_somente_leitura(&destino)?;
        Ok(BlobGravado { sha256, tamanho: total, mime, novo: true })
    }

    /// Recalcula o hash do arquivo guardado. `Ok(false)` = conteúdo corrompido.
    pub fn verificar(&self, sha: &str) -> Result<bool, ErroBlob> {
        let mut arquivo = self.abrir_leitura(sha)?;
        let mut hasher = Sha256::new();
        let mut buf = vec![0u8; TAM_BUFFER];
        loop {
            let n = arquivo.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
        Ok(hex::encode(hasher.finalize()) == sha)
    }

    /// Remove temporários abandonados mais velhos que `idade` (upload interrompido, queda do processo).
    pub fn limpar_tmp(&self, idade: Duration) -> io::Result<usize> {
        let limite = SystemTime::now() - idade;
        let mut removidos = 0;
        for entrada in fs::read_dir(&self.tmp)? {
            let entrada = entrada?;
            let caminho = entrada.path();
            if caminho.extension().is_some_and(|e| e == "parcial")
                && entrada.metadata()?.modified()? <= limite
            {
                fs::remove_file(&caminho)?;
                removidos += 1;
            }
        }
        Ok(removidos)
    }

    /// Todos os hashes presentes em disco (para verificação e GC).
    pub fn listar(&self) -> io::Result<Vec<String>> {
        let mut hashes = Vec::new();
        let base = self.raiz.join("sha256");
        for n1 in fs::read_dir(&base)? {
            let n1 = n1?.path();
            if !n1.is_dir() {
                continue;
            }
            for n2 in fs::read_dir(&n1)? {
                let n2 = n2?.path();
                if !n2.is_dir() {
                    continue;
                }
                for arq in fs::read_dir(&n2)? {
                    let nome = arq?.file_name();
                    if let Some(s) = nome.to_str()
                        && hash_valido(s)
                    {
                        hashes.push(s.to_string());
                    }
                }
            }
        }
        hashes.sort();
        Ok(hashes)
    }
}

#[cfg(unix)]
fn sincronizar_diretorio(dir: &Path) -> io::Result<()> {
    File::open(dir)?.sync_all()
}

#[cfg(not(unix))]
fn sincronizar_diretorio(_dir: &Path) -> io::Result<()> {
    // No Windows (só desenvolvimento), não há fsync de diretório; produção roda em Linux.
    Ok(())
}

fn marcar_somente_leitura(caminho: &Path) -> io::Result<()> {
    let mut perm = fs::metadata(caminho)?.permissions();
    perm.set_readonly(true);
    fs::set_permissions(caminho, perm)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn armazem(limite: u64) -> (tempfile::TempDir, ArmazemBlobs) {
        let dir = tempfile::tempdir().unwrap();
        let a = ArmazemBlobs::abrir(&dir.path().join("blobs"), &dir.path().join("tmp"), limite).unwrap();
        (dir, a)
    }

    fn pdf(conteudo: &str) -> Vec<u8> {
        format!("%PDF-1.7\n{conteudo}\n%%EOF").into_bytes()
    }

    fn tmp_vazio(dir: &tempfile::TempDir) -> bool {
        fs::read_dir(dir.path().join("tmp")).unwrap().next().is_none()
    }

    #[test]
    fn grava_endereca_por_hash_e_deduplica() {
        let (dir, a) = armazem(1 << 20);
        let dados = pdf("documento sintético");
        let g1 = a.gravar(dados.as_slice()).unwrap();
        assert!(g1.novo);
        assert_eq!(g1.mime, "application/pdf");
        assert_eq!(g1.tamanho, dados.len() as u64);
        assert_eq!(g1.sha256, hex::encode(Sha256::digest(&dados)));
        let caminho = a.caminho(&g1.sha256).unwrap();
        assert!(
            caminho.ends_with(
                Path::new("sha256").join(&g1.sha256[0..2]).join(&g1.sha256[2..4]).join(&g1.sha256)
            )
        );
        assert_eq!(fs::read(&caminho).unwrap(), dados);

        let g2 = a.gravar(dados.as_slice()).unwrap();
        assert!(!g2.novo);
        assert_eq!(g2.sha256, g1.sha256);
        assert!(tmp_vazio(&dir));
        assert_eq!(a.listar().unwrap(), vec![g1.sha256]);
    }

    #[test]
    fn recusa_tipo_desconhecido_sem_deixar_rastro() {
        let (dir, a) = armazem(1 << 20);
        let r = a.gravar(&b"MZ\x90\x00 executavel"[..]);
        assert!(matches!(r, Err(ErroBlob::TipoNaoPermitido)));
        assert!(tmp_vazio(&dir));
        assert!(a.listar().unwrap().is_empty());
    }

    #[test]
    fn recusa_vazio() {
        let (dir, a) = armazem(1 << 20);
        assert!(matches!(a.gravar(&b""[..]), Err(ErroBlob::Vazio)));
        assert!(tmp_vazio(&dir));
    }

    #[test]
    fn respeita_limite_de_tamanho() {
        let (dir, a) = armazem(100);
        let grande = pdf(&"x".repeat(200));
        assert!(matches!(a.gravar(grande.as_slice()), Err(ErroBlob::GrandeDemais { limite: 100 })));
        assert!(tmp_vazio(&dir));
    }

    #[test]
    fn falha_de_leitura_no_meio_nao_deixa_parcial() {
        struct LeitorQuebrado(usize);
        impl Read for LeitorQuebrado {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                if self.0 == 0 {
                    self.0 += 1;
                    let d = b"%PDF-1.7 inicio";
                    buf[..d.len()].copy_from_slice(d);
                    Ok(d.len())
                } else {
                    Err(io::Error::new(io::ErrorKind::ConnectionReset, "conexão caiu"))
                }
            }
        }
        let (dir, a) = armazem(1 << 20);
        assert!(matches!(a.gravar(LeitorQuebrado(0)), Err(ErroBlob::Io(_))));
        assert!(tmp_vazio(&dir));
        assert!(a.listar().unwrap().is_empty());
    }

    #[test]
    fn verificar_detecta_corrupcao() {
        let (_dir, a) = armazem(1 << 20);
        let g = a.gravar(pdf("original").as_slice()).unwrap();
        assert!(a.verificar(&g.sha256).unwrap());

        let caminho = a.caminho(&g.sha256).unwrap();
        let mut perm = fs::metadata(&caminho).unwrap().permissions();
        assert!(perm.readonly(), "blob deve ficar somente leitura");
        #[allow(clippy::permissions_set_readonly_false)]
        perm.set_readonly(false);
        fs::set_permissions(&caminho, perm).unwrap();
        fs::write(&caminho, pdf("adulterado")).unwrap();
        assert!(!a.verificar(&g.sha256).unwrap());
    }

    #[test]
    fn caminho_recusa_hash_invalido() {
        let (_dir, a) = armazem(1 << 20);
        for ruim in ["../../etc/passwd", "ABCDEF", &"g".repeat(64), &"A".repeat(64)] {
            assert!(matches!(a.caminho(ruim), Err(ErroBlob::HashInvalido)), "{ruim}");
        }
    }

    #[test]
    fn limpa_temporarios_abandonados() {
        let (dir, a) = armazem(1 << 20);
        fs::write(dir.path().join("tmp").join("abandonado.parcial"), b"x").unwrap();
        fs::write(dir.path().join("tmp").join("outro.txt"), b"x").unwrap();
        assert_eq!(a.limpar_tmp(Duration::ZERO).unwrap(), 1);
        assert!(dir.path().join("tmp").join("outro.txt").exists());
    }

    #[test]
    fn detecta_tipos_permitidos() {
        assert_eq!(detectar_mime(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("image/jpeg"));
        assert_eq!(detectar_mime(b"\x89PNG\r\n\x1a\n...."), Some("image/png"));
        assert_eq!(detectar_mime(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(detectar_mime(b"\0\0\0\x18ftypheic\0\0\0\0"), Some("image/heic"));

        let mut docx = b"PK\x03\x04".to_vec();
        docx.extend_from_slice(&[0u8; 22]);
        let nome = b"[Content_Types].xml";
        docx.extend_from_slice(&(nome.len() as u16).to_le_bytes());
        docx.extend_from_slice(&[0, 0]);
        docx.extend_from_slice(nome);
        assert_eq!(
            detectar_mime(&docx),
            Some("application/vnd.openxmlformats-officedocument.wordprocessingml.document")
        );

        let mut zip_qualquer = b"PK\x03\x04".to_vec();
        zip_qualquer.extend_from_slice(&[0u8; 22]);
        zip_qualquer.extend_from_slice(&5u16.to_le_bytes());
        zip_qualquer.extend_from_slice(&[0, 0]);
        zip_qualquer.extend_from_slice(b"a.exe");
        assert_eq!(detectar_mime(&zip_qualquer), None);
    }
}
