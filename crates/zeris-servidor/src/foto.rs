//! Foto de perfil: reprocessamento no servidor e registro do hash no usuário.
//!
//! O arquivo recebido **nunca** é guardado. Ele é decodificado e recodificado como JPEG
//! quadrado, o que descarta EXIF (inclusive GPS), XMP, IPTC, perfil ICC e qualquer byte
//! estranho anexado. O resultado segue o protocolo de blobs (ADR 0003).

use std::io::Cursor;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageDecoder, ImageError, ImageFormat, ImageReader, Limits, Rgb, RgbImage};
use rusqlite::{Connection, OptionalExtension, Transaction};
use serde::Serialize;
use serde_json::json;

use crate::auditoria::{self, Registro};
use crate::blobs::{self, BlobGravado};
use crate::erro::Erro;
use crate::relogio;

/// [HIPÓTESE] tamanho máximo do arquivo enviado.
pub const LIMITE_ENTRADA_BYTES: usize = 8 * 1024 * 1024;
/// [HIPÓTESE] largura e altura máximas, contra bomba de descompressão.
pub const LIMITE_LADO_PX: u32 = 8000;
/// [HIPÓTESE] memória máxima da imagem decodificada (cabe 8000×8000 com 4 bytes por pixel).
const LIMITE_DECODIFICADA_BYTES: u64 = 256 * 1024 * 1024;
/// [HIPÓTESE] lado da foto guardada; imagens menores não são ampliadas.
pub const LADO_FINAL_PX: u32 = 512;
/// [HIPÓTESE] qualidade do JPEG guardado.
const QUALIDADE_JPEG: u8 = 85;

pub const MIME_FOTO: &str = "image/jpeg";

/// Foto atual do próprio usuário, devolvida depois do envio.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct FotoPerfil {
    /// SHA-256 da imagem guardada; muda quando a foto muda.
    pub foto: String,
}

fn recusada(codigo: &'static str, mensagem: &str) -> Erro {
    Erro::ImagemRecusada { codigo, mensagem: mensagem.into() }
}

fn dimensoes_grandes_demais() -> Erro {
    recusada(
        "imagem_dimensoes",
        &format!("a imagem é grande demais: o máximo é {LIMITE_LADO_PX}×{LIMITE_LADO_PX} pixels"),
    )
}

fn erro_de_imagem(e: ImageError) -> Erro {
    match e {
        ImageError::Limits(_) => dimensoes_grandes_demais(),
        _ => recusada("imagem_invalida", "não foi possível ler a imagem; o arquivo pode estar corrompido"),
    }
}

/// Tipo pelo conteúdo (bytes mágicos), nunca pela extensão ou pelo `Content-Type`.
fn formato(entrada: &[u8]) -> Result<ImageFormat, Erro> {
    match blobs::detectar_mime(entrada) {
        Some("image/jpeg") => Ok(ImageFormat::Jpeg),
        Some("image/png") => Ok(ImageFormat::Png),
        Some("image/webp") => Ok(ImageFormat::WebP),
        _ => Err(recusada("formato_nao_aceito", "envie uma imagem JPEG, PNG ou WebP")),
    }
}

/// Decodifica com limites de tamanho e de memória; devolve a imagem e a orientação do EXIF
/// (ainda não aplicada).
fn decodificar_limitada(entrada: &[u8]) -> Result<(DynamicImage, image::metadata::Orientation), Erro> {
    let mut leitor = ImageReader::with_format(Cursor::new(entrada), formato(entrada)?);
    let mut limites = Limits::default();
    limites.max_image_width = Some(LIMITE_LADO_PX);
    limites.max_image_height = Some(LIMITE_LADO_PX);
    limites.max_alloc = Some(LIMITE_DECODIFICADA_BYTES);
    leitor.limits(limites);

    // As dimensões são conferidas pelo cabeçalho, antes de decodificar os pixels.
    let mut decodificador = leitor.into_decoder().map_err(erro_de_imagem)?;
    if decodificador.total_bytes() > LIMITE_DECODIFICADA_BYTES {
        return Err(dimensoes_grandes_demais());
    }
    // EXIF ilegível não impede o envio: a imagem fica como está.
    let orientacao = decodificador.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let imagem = DynamicImage::from_decoder(decodificador).map_err(erro_de_imagem)?;
    Ok((imagem, orientacao))
}

/// Decodifica (JPEG, PNG ou WebP, com os limites da foto de perfil) e aplica a orientação.
/// Consome CPU e memória: chame fora das threads assíncronas.
pub(crate) fn decodificar(entrada: &[u8]) -> Result<DynamicImage, Erro> {
    let (mut imagem, orientacao) = decodificar_limitada(entrada)?;
    imagem.apply_orientation(orientacao);
    Ok(imagem)
}

/// JPEG não tem transparência: compõe sobre branco.
pub(crate) fn sobre_branco(imagem: DynamicImage) -> RgbImage {
    let rgba = imagem.into_rgba8();
    let mut rgb = RgbImage::new(rgba.width(), rgba.height());
    for (destino, origem) in rgb.pixels_mut().zip(rgba.pixels()) {
        let [r, g, b, a] = origem.0;
        let sobre_branco =
            |c: u8| ((u16::from(c) * u16::from(a) + 255 * (255 - u16::from(a)) + 127) / 255) as u8;
        *destino = Rgb([sobre_branco(r), sobre_branco(g), sobre_branco(b)]);
    }
    rgb
}

/// JPEG na qualidade de sempre.
pub(crate) fn codificar_jpeg(rgb: &RgbImage) -> Result<Vec<u8>, Erro> {
    let mut saida = Vec::new();
    JpegEncoder::new_with_quality(&mut saida, QUALIDADE_JPEG)
        .encode_image(rgb)
        .map_err(|e| Erro::interno(format!("falha ao codificar a imagem: {e}")))?;
    Ok(saida)
}

/// Decodifica, corta o quadrado central, reduz, aplica a orientação do EXIF e recodifica.
/// Consome CPU e memória: chame fora das threads assíncronas.
pub fn processar(entrada: &[u8]) -> Result<Vec<u8>, Erro> {
    let (imagem, orientacao) = decodificar_limitada(entrada)?;
    let (largura, altura) = (imagem.width(), imagem.height());
    let lado = largura.min(altura);
    let quadrada = imagem.crop_imm((largura - lado) / 2, (altura - lado) / 2, lado, lado);
    drop(imagem);
    let final_px = lado.min(LADO_FINAL_PX);
    let mut reduzida = if final_px == lado {
        quadrada
    } else {
        quadrada.resize_exact(final_px, final_px, FilterType::Lanczos3)
    };
    // Girar depois de reduzir dá o mesmo recorte central e gasta menos memória.
    reduzida.apply_orientation(orientacao);

    codificar_jpeg(&sobre_branco(reduzida))
}

/// Hash da foto atual. `NaoEncontrado` se o usuário não existe.
pub fn hash_atual(conn: &Connection, usuario_id: &str) -> Result<Option<String>, Erro> {
    conn.query_row("SELECT foto_sha256 FROM usuario WHERE id = ?1", [usuario_id], |r| r.get(0))
        .optional()?
        .ok_or(Erro::NaoEncontrado)
}

/// Aponta o usuário para um blob **já gravado** no armazém, registrando blob e auditoria na
/// mesma transação. Reenviar a mesma foto não muda nada.
pub fn definir(tx: &Transaction<'_>, usuario_id: &str, blob: &BlobGravado) -> Result<(), Erro> {
    tx.execute(
        "INSERT OR IGNORE INTO blob (sha256, tamanho, mime, criado_em) VALUES (?1, ?2, ?3, ?4)",
        rusqlite::params![blob.sha256, blob.tamanho as i64, blob.mime, relogio::agora()],
    )?;
    trocar(tx, usuario_id, Some(&blob.sha256))
}

/// Volta para as iniciais. Sem foto, não faz nada.
pub fn remover(tx: &Transaction<'_>, usuario_id: &str) -> Result<(), Erro> {
    trocar(tx, usuario_id, None)
}

fn trocar(tx: &Transaction<'_>, usuario_id: &str, nova: Option<&str>) -> Result<(), Erro> {
    let anterior = hash_atual(tx, usuario_id)?;
    if anterior.as_deref() == nova {
        return Ok(());
    }
    tx.execute(
        "UPDATE usuario SET foto_sha256 = ?1, atualizado_em = ?2 WHERE id = ?3",
        rusqlite::params![nova, relogio::agora(), usuario_id],
    )?;
    // Só os hashes: o conteúdo da imagem nunca vai para a auditoria.
    auditoria::registrar(
        tx,
        Registro {
            acao: "mudanca",
            entidade: "usuario",
            entidade_id: usuario_id,
            usuario_id: Some(usuario_id),
            antes: Some(json!({ "foto": anterior })),
            depois: Some(json!({ "foto": nova })),
            origem: "ui",
            ..Default::default()
        },
    )?;
    Ok(())
}
