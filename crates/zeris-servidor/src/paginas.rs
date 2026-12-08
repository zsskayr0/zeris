//! PDF derivado das páginas (fotos) de um documento (F1, fatia 3).
//!
//! As fotos originais ficam guardadas como estão (`documento_pagina`); o PDF é um blob a mais,
//! marcado `derivado` na versão, que pode ser gerado de novo a partir delas. Escrito com
//! `pdf-writer` (MIT OR Apache-2.0); as imagens são decodificadas com `image`, com os mesmos
//! limites da foto de perfil, e embutidas como JPEG (DCTDecode). A saída é determinística: as
//! mesmas páginas dão o mesmo PDF (e o mesmo SHA-256).

use image::imageops::FilterType;
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref};

use crate::blobs;
use crate::documentos::MIMES_PAGINA_DECODIFICAVEL;
use crate::erro::Erro;
use crate::foto;

/// [HIPÓTESE] lado maior da imagem no PDF (≈ 300 dpi numa folha A4).
pub const LADO_MAXIMO_PX: u32 = 3508;
/// Lado maior da página, em pontos (o da folha A4).
const LADO_PAGINA_PT: f32 = 842.0;

/// Resultado da tentativa de gerar o PDF.
pub enum Derivacao {
    Gerado(Vec<u8>),
    /// Alguma página não tem decodificador no servidor (HEIC): o documento fica sem PDF.
    SemDecodificador,
}

/// Toda página precisa ser imagem: PDF ou DOCX não viram "página" de outro documento.
pub fn conferir_paginas(mimes: &[&str]) -> Result<(), Erro> {
    if mimes.len() > 1 && mimes.iter().any(|m| !m.starts_with("image/")) {
        return Err(Erro::InvalidoCodigo {
            codigo: "pagina_nao_imagem",
            mensagem: "só fotos (JPEG, PNG, WebP ou HEIC) podem ser páginas de um mesmo documento".into(),
        });
    }
    Ok(())
}

/// Gera o PDF com uma página por imagem, na ordem. CPU e memória: chame fora das threads
/// assíncronas.
pub fn gerar_pdf(paginas: &[Vec<u8>]) -> Result<Derivacao, Erro> {
    let mut jpegs = Vec::with_capacity(paginas.len());
    for bytes in paginas {
        match blobs::detectar_mime(bytes) {
            Some(m) if MIMES_PAGINA_DECODIFICAVEL.contains(&m) => {}
            _ => return Ok(Derivacao::SemDecodificador),
        }
        let imagem = foto::decodificar(bytes)?;
        let imagem = if imagem.width().max(imagem.height()) > LADO_MAXIMO_PX {
            imagem.resize(LADO_MAXIMO_PX, LADO_MAXIMO_PX, FilterType::Lanczos3)
        } else {
            imagem
        };
        let rgb = foto::sobre_branco(imagem);
        let (l, a) = (rgb.width(), rgb.height());
        jpegs.push((foto::codificar_jpeg(&rgb)?, l, a));
    }
    Ok(Derivacao::Gerado(escrever(&jpegs)))
}

fn escrever(jpegs: &[(Vec<u8>, u32, u32)]) -> Vec<u8> {
    let mut pdf = Pdf::new();
    let catalogo = Ref::new(1);
    let arvore = Ref::new(2);
    let mut proximo = 3;
    let mut novo = || {
        let r = Ref::new(proximo);
        proximo += 1;
        r
    };
    let refs: Vec<(Ref, Ref, Ref)> = jpegs.iter().map(|_| (novo(), novo(), novo())).collect();
    pdf.catalog(catalogo).pages(arvore);
    pdf.pages(arvore).kids(refs.iter().map(|r| r.0)).count(i32::try_from(refs.len()).unwrap_or(i32::MAX));
    let nome = Name(b"Im1");
    for ((jpeg, largura, altura), (pagina, imagem, conteudo)) in jpegs.iter().zip(&refs) {
        let escala = LADO_PAGINA_PT / (*largura).max(*altura) as f32;
        let (w, h) = (*largura as f32 * escala, *altura as f32 * escala);
        let mut p = pdf.page(*pagina);
        p.media_box(Rect::new(0.0, 0.0, w, h));
        p.parent(arvore);
        p.contents(*conteudo);
        p.resources().x_objects().pair(nome, *imagem);
        p.finish();

        let mut x = pdf.image_xobject(*imagem, jpeg);
        x.filter(Filter::DctDecode);
        x.width(i32::try_from(*largura).unwrap_or(i32::MAX));
        x.height(i32::try_from(*altura).unwrap_or(i32::MAX));
        x.color_space().device_rgb();
        x.bits_per_component(8);
        x.finish();

        let mut c = Content::new();
        c.save_state();
        c.transform([w, 0.0, 0.0, h, 0.0, 0.0]);
        c.x_object(nome);
        c.restore_state();
        pdf.stream(*conteudo, &c.finish());
    }
    pdf.finish()
}

#[cfg(test)]
mod testes {
    use super::*;
    use image::{ImageFormat, Rgb, RgbImage};
    use std::io::Cursor;

    fn png(l: u32, a: u32) -> Vec<u8> {
        let img = RgbImage::from_pixel(l, a, Rgb([200, 30, 30]));
        let mut saida = Cursor::new(Vec::new());
        img.write_to(&mut saida, ImageFormat::Png).unwrap();
        saida.into_inner()
    }

    #[test]
    fn duas_fotos_viram_um_pdf_de_duas_paginas_deterministico() {
        let paginas = vec![png(40, 60), png(60, 40)];
        let Derivacao::Gerado(a) = gerar_pdf(&paginas).unwrap() else { panic!("sem PDF") };
        let Derivacao::Gerado(b) = gerar_pdf(&paginas).unwrap() else { panic!("sem PDF") };
        assert_eq!(a, b, "mesmas páginas, mesmo PDF");
        assert_eq!(blobs::detectar_mime(&a), Some("application/pdf"));
        let texto = String::from_utf8_lossy(&a);
        assert!(texto.contains("/Count 2"), "{texto}");
        assert_eq!(texto.matches("/DCTDecode").count(), 2);
    }

    #[test]
    fn heic_fica_sem_pdf() {
        // Cabeçalho mínimo de HEIC (ftyp heic): o servidor não decodifica.
        let mut heic = vec![0, 0, 0, 24];
        heic.extend_from_slice(b"ftypheic\0\0\0\0mif1heic");
        assert_eq!(blobs::detectar_mime(&heic), Some("image/heic"));
        assert!(matches!(gerar_pdf(&[png(10, 10), heic]).unwrap(), Derivacao::SemDecodificador));
    }

    #[test]
    fn pdf_nao_e_pagina() {
        assert!(conferir_paginas(&["application/pdf"]).is_ok(), "um arquivo só pode ser PDF");
        assert!(conferir_paginas(&["image/jpeg", "image/heic"]).is_ok());
        assert!(conferir_paginas(&["image/jpeg", "application/pdf"]).is_err());
    }
}
