//! Foto de perfil de ponta a ponta. Todas as imagens são geradas aqui: nunca fotos reais.

use std::io::Cursor;

use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Rgb, RgbImage, Rgba, RgbaImage};
use serde_json::{Value, json};
use tower::ServiceExt;
use zeris_dominio::Papel;
use zeris_servidor::blobs::ArmazemBlobs;
use zeris_servidor::config::Config;
use zeris_servidor::db::Banco;
use zeris_servidor::http::{Estado, rotas};
use zeris_servidor::{auth, foto, migracoes};

const ORIGEM: &str = "http://127.0.0.1:8480";
const SENHA: &str = "senha-sintetica-123";
const VERMELHO: Rgb<u8> = Rgb([220, 20, 20]);
const AZUL: Rgb<u8> = Rgb([20, 20, 220]);

struct Ambiente {
    _dir: tempfile::TempDir,
    estado: Estado,
}

fn ambiente() -> Ambiente {
    let dir = tempfile::tempdir().unwrap();
    let mut config = Config::para_dir(dir.path());
    config.cookie_seguro = false;
    let banco = Banco::abrir(&config.caminho_banco()).unwrap();
    banco.com_conexao_escrita(|c| migracoes::migrar(c, &config.dir_snapshots())).unwrap();
    banco
        .escrever_sync(|tx| {
            for (login, papel) in [("direcao", Papel::Direcao), ("consulta", Papel::Consulta)] {
                auth::criar_usuario(
                    tx,
                    auth::NovoUsuario {
                        login,
                        nome: "Pessoa Sintética",
                        papel,
                        senha: SENHA,
                        trocar_senha: false,
                    },
                    auth::Autor::Nenhum,
                    "teste",
                    None,
                )?;
            }
            Ok(())
        })
        .unwrap();
    let blobs =
        ArmazemBlobs::abrir(&config.dir_blobs(), &config.dir_tmp(), config.limite_upload_bytes).unwrap();
    Ambiente { _dir: dir, estado: Estado::novo(banco, blobs, config) }
}

async fn chamar(a: &Ambiente, req: Request<Body>) -> (StatusCode, HeaderMap, Vec<u8>) {
    let resp = rotas(a.estado.clone()).oneshot(req).await.unwrap();
    let (status, headers) = (resp.status(), resp.headers().clone());
    (status, headers, resp.into_body().collect().await.unwrap().to_bytes().to_vec())
}

fn json_de(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).unwrap_or(Value::Null)
}

fn pedido(metodo: Method, caminho: &str, cookie: &str, corpo: Vec<u8>) -> Request<Body> {
    Request::builder()
        .method(metodo)
        .uri(caminho)
        .header(header::ORIGIN, ORIGEM)
        .header(header::COOKIE, cookie)
        .body(Body::from(corpo))
        .unwrap()
}

/// `(cookie, id)`.
async fn entrar(a: &Ambiente, login: &str) -> (String, String) {
    let req = Request::post("/api/v1/sessao")
        .header(header::ORIGIN, ORIGEM)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(json!({ "login": login, "senha": SENHA }).to_string()))
        .unwrap();
    let (s, h, corpo) = chamar(a, req).await;
    assert_eq!(s, StatusCode::OK);
    let cookie = h[header::SET_COOKIE].to_str().unwrap().split(';').next().unwrap().to_string();
    (cookie, json_de(&corpo)["id"].as_str().unwrap().to_string())
}

async fn enviar(a: &Ambiente, cookie: &str, corpo: Vec<u8>) -> (StatusCode, Value) {
    let (s, _, b) = chamar(a, pedido(Method::PUT, "/api/v1/eu/foto", cookie, corpo)).await;
    (s, json_de(&b))
}

async fn ver(a: &Ambiente, cookie: &str, id: &str) -> (StatusCode, HeaderMap, Vec<u8>) {
    chamar(a, pedido(Method::GET, &format!("/api/v1/usuarios/{id}/foto"), cookie, Vec::new())).await
}

async fn foto_em_eu(a: &Ambiente, cookie: &str) -> Value {
    let (_, _, b) = chamar(a, pedido(Method::GET, "/api/v1/eu", cookie, Vec::new())).await;
    json_de(&b)["foto"].clone()
}

fn codificar(imagem: impl Into<DynamicImage>, formato: ImageFormat) -> Vec<u8> {
    let mut saida = Cursor::new(Vec::new());
    imagem.into().write_to(&mut saida, formato).unwrap();
    saida.into_inner()
}

/// Metade esquerda vermelha, metade direita azul.
fn bicolor(largura: u32, altura: u32) -> RgbImage {
    RgbImage::from_fn(largura, altura, |x, _| if x < largura / 2 { VERMELHO } else { AZUL })
}

fn segmento(marcador: u8, dados: &[u8]) -> Vec<u8> {
    let mut s = vec![0xFF, marcador];
    s.extend_from_slice(&u16::try_from(dados.len() + 2).unwrap().to_be_bytes());
    s.extend_from_slice(dados);
    s
}

/// Bloco EXIF sintético: fabricante, orientação e um IFD de GPS.
fn exif(orientacao: u16) -> Vec<u8> {
    fn entrada(t: &mut Vec<u8>, tag: u16, tipo: u16, n: u32, valor: [u8; 4]) {
        t.extend_from_slice(&tag.to_le_bytes());
        t.extend_from_slice(&tipo.to_le_bytes());
        t.extend_from_slice(&n.to_le_bytes());
        t.extend_from_slice(&valor);
    }
    let fabricante = b"CAMERA-SINTETICA\0";
    // Cabeçalho (8) + IFD0 com 3 entradas (2 + 36 + 4) = texto em 50.
    let pos_texto: u32 = 50;
    let pos_gps = pos_texto + fabricante.len() as u32;
    let mut t = b"II*\0\x08\0\0\0".to_vec();
    t.extend_from_slice(&3u16.to_le_bytes());
    entrada(&mut t, 0x010F, 2, fabricante.len() as u32, pos_texto.to_le_bytes());
    let [o0, o1] = orientacao.to_le_bytes();
    entrada(&mut t, 0x0112, 3, 1, [o0, o1, 0, 0]);
    entrada(&mut t, 0x8825, 4, 1, pos_gps.to_le_bytes());
    t.extend_from_slice(&[0; 4]);
    assert_eq!(t.len(), pos_texto as usize);
    t.extend_from_slice(fabricante);
    t.extend_from_slice(&1u16.to_le_bytes());
    entrada(&mut t, 0x0001, 2, 2, *b"S\0\0\0");
    t.extend_from_slice(&[0; 4]);
    [&b"Exif\0\0"[..], &t].concat()
}

/// JPEG com EXIF + GPS, XMP e comentário logo depois do início.
fn jpeg_com_metadados(imagem: RgbImage, orientacao: u16) -> Vec<u8> {
    let base = codificar(imagem, ImageFormat::Jpeg);
    let mut saida = base[..2].to_vec();
    saida.extend(segmento(0xE1, &exif(orientacao)));
    saida.extend(segmento(0xE1, b"http://ns.adobe.com/xap/1.0/\0<x:xmpmeta>XMP-SINTETICO</x:xmpmeta>"));
    saida.extend(segmento(0xFE, b"COMENTARIO-SINTETICO"));
    saida.extend_from_slice(&base[2..]);
    saida
}

/// Marcadores dos segmentos antes dos dados de imagem.
fn marcadores(jpeg: &[u8]) -> Vec<u8> {
    let mut i = 2;
    let mut achados = Vec::new();
    while i + 4 <= jpeg.len() && jpeg[i] == 0xFF && jpeg[i + 1] != 0xDA {
        achados.push(jpeg[i + 1]);
        i += 2 + usize::from(u16::from_be_bytes([jpeg[i + 2], jpeg[i + 3]]));
    }
    achados
}

fn contem(bytes: &[u8], trecho: &[u8]) -> bool {
    bytes.windows(trecho.len()).any(|j| j == trecho)
}

fn perto(p: &Rgb<u8>, esperado: Rgb<u8>) -> bool {
    p.0.iter().zip(esperado.0).all(|(a, b)| a.abs_diff(b) < 40)
}

fn abrir(jpeg: &[u8]) -> RgbImage {
    image::load_from_memory_with_format(jpeg, ImageFormat::Jpeg).unwrap().into_rgb8()
}

#[tokio::test]
async fn jpeg_com_exif_e_gps_sai_sem_metadados_e_na_orientacao_certa() {
    let a = ambiente();
    let (cookie, id) = entrar(&a, "direcao").await;
    // Orientação 6: girar 90° no sentido horário. A esquerda (vermelha) vai para cima.
    let entrada = jpeg_com_metadados(bicolor(900, 700), 6);
    assert!(contem(&entrada, b"CAMERA-SINTETICA"));
    let mut decodificador =
        ImageReader::with_format(Cursor::new(&entrada), ImageFormat::Jpeg).into_decoder().unwrap();
    assert!(decodificador.exif_metadata().unwrap().is_some(), "o EXIF de teste é legível");
    assert_eq!(decodificador.orientation().unwrap(), image::metadata::Orientation::Rotate90);
    drop(decodificador);

    let (s, corpo) = enviar(&a, &cookie, entrada).await;
    assert_eq!(s, StatusCode::OK, "{corpo}");
    let hash = corpo["foto"].as_str().unwrap().to_string();

    let (s, h, saida) = ver(&a, &cookie, &id).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(h[header::CONTENT_TYPE], "image/jpeg");
    for trecho in
        [&b"Exif"[..], b"CAMERA-SINTETICA", b"XMP-SINTETICO", b"ns.adobe.com", b"COMENTARIO", b"ICC_PROFILE"]
    {
        assert!(!contem(&saida, trecho), "{}", String::from_utf8_lossy(trecho));
    }
    // Nenhum APP1..APP15 nem comentário (só o APP0 do JFIF e as tabelas).
    assert!(marcadores(&saida).iter().all(|m| !(0xE1..=0xEF).contains(m) && *m != 0xFE));

    let img = abrir(&saida);
    assert_eq!(img.dimensions(), (512, 512));
    assert!(perto(img.get_pixel(256, 40), VERMELHO), "{:?}", img.get_pixel(256, 40));
    assert!(perto(img.get_pixel(256, 470), AZUL), "{:?}", img.get_pixel(256, 470));
    assert!(a.estado.blobs.verificar(&hash).unwrap());
    assert_eq!(a.estado.blobs.listar().unwrap(), vec![hash], "o original não é guardado");
}

#[tokio::test]
async fn aceita_png_e_webp_sem_ampliar_e_compondo_transparencia_sobre_branco() {
    let a = ambiente();
    let (cookie, id) = entrar(&a, "consulta").await;
    let transparente = RgbaImage::from_pixel(64, 40, Rgba([0, 0, 0, 0]));
    let (s, corpo) = enviar(&a, &cookie, codificar(transparente, ImageFormat::Png)).await;
    assert_eq!(s, StatusCode::OK, "{corpo}");
    let img = abrir(&ver(&a, &cookie, &id).await.2);
    assert_eq!(img.dimensions(), (40, 40));
    assert!(perto(img.get_pixel(20, 20), Rgb([255, 255, 255])));

    let (s, corpo) = enviar(&a, &cookie, codificar(bicolor(600, 800), ImageFormat::WebP)).await;
    assert_eq!(s, StatusCode::OK, "{corpo}");
    assert_eq!(abrir(&ver(&a, &cookie, &id).await.2).dimensions(), (512, 512));
}

#[tokio::test]
async fn recusa_pelo_conteudo_mesmo_com_nome_ou_tipo_de_imagem() {
    let a = ambiente();
    let (cookie, id) = entrar(&a, "direcao").await;
    let falsos: [(&[u8], &str); 4] = [
        (b"%PDF-1.7\nsintetico", "formato_nao_aceito"),
        (b"GIF89a\x01\0\x01\0", "formato_nao_aceito"),
        (b"", "formato_nao_aceito"),
        (b"\xFF\xD8\xFF isto nao e um jpeg", "imagem_invalida"),
    ];
    for (conteudo, codigo) in falsos {
        let req = Request::put("/api/v1/eu/foto")
            .header(header::ORIGIN, ORIGEM)
            .header(header::COOKIE, &cookie)
            .header(header::CONTENT_TYPE, "image/jpeg")
            .header(header::CONTENT_DISPOSITION, "attachment; filename=\"foto.jpg\"")
            .body(Body::from(conteudo.to_vec()))
            .unwrap();
        let (s, _, corpo) = chamar(&a, req).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(json_de(&corpo)["erro"], codigo);
    }
    assert_eq!(ver(&a, &cookie, &id).await.0, StatusCode::NOT_FOUND);
    assert!(a.estado.blobs.listar().unwrap().is_empty());
}

#[tokio::test]
async fn recusa_arquivo_e_dimensoes_grandes_demais() {
    let a = ambiente();
    let (cookie, _) = entrar(&a, "direcao").await;

    let mut pesado = vec![0u8; foto::LIMITE_ENTRADA_BYTES + 1];
    pesado[..3].copy_from_slice(&[0xFF, 0xD8, 0xFF]);
    let (s, corpo) = enviar(&a, &cookie, pesado).await;
    assert_eq!(s, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(corpo["erro"], "arquivo_grande_demais");
    assert_eq!(corpo["mensagem"], "A imagem pode ter no máximo 8 MB.");

    let lado = foto::LIMITE_LADO_PX + 1;
    for (l, h) in [(lado, 1), (1, lado)] {
        let (s, corpo) = enviar(&a, &cookie, codificar(RgbImage::new(l, h), ImageFormat::Png)).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{l}×{h}");
        assert_eq!(corpo["erro"], "imagem_dimensoes");
    }
    assert!(a.estado.blobs.listar().unwrap().is_empty());
}

#[tokio::test]
async fn anonimo_recebe_401() {
    let a = ambiente();
    let (cookie, id) = entrar(&a, "direcao").await;
    let png = codificar(bicolor(20, 20), ImageFormat::Png);
    assert_eq!(enviar(&a, &cookie, png.clone()).await.0, StatusCode::OK);

    for (metodo, caminho) in [
        (Method::PUT, "/api/v1/eu/foto".to_string()),
        (Method::DELETE, "/api/v1/eu/foto".to_string()),
        (Method::GET, format!("/api/v1/usuarios/{id}/foto")),
    ] {
        let (s, _, _) = chamar(&a, pedido(metodo.clone(), &caminho, "", png.clone())).await;
        assert_eq!(s, StatusCode::UNAUTHORIZED, "{metodo} {caminho}");
    }
}

#[tokio::test]
async fn etag_cache_privado_e_foto_visivel_a_outro_usuario() {
    let a = ambiente();
    let (direcao, id) = entrar(&a, "direcao").await;
    let (consulta, _) = entrar(&a, "consulta").await;
    let (_, corpo) = enviar(&a, &direcao, codificar(bicolor(30, 30), ImageFormat::Png)).await;
    let etag = format!("\"{}\"", corpo["foto"].as_str().unwrap());

    let (s, h, bytes) = ver(&a, &consulta, &id).await;
    assert_eq!(s, StatusCode::OK);
    assert!(!bytes.is_empty());
    assert_eq!(h[header::ETAG], etag.as_str());
    assert_eq!(h[header::CACHE_CONTROL], "private, no-cache");
    assert_eq!(h["x-content-type-options"], "nosniff");
    assert_eq!(h["content-security-policy"], "default-src 'none'; sandbox");

    let condicional = |valor: &str, cookie: &str| {
        Request::get(format!("/api/v1/usuarios/{id}/foto"))
            .header(header::COOKIE, cookie)
            .header(header::IF_NONE_MATCH, valor)
            .body(Body::empty())
            .unwrap()
    };
    let (s, h, bytes) = chamar(&a, condicional(&etag, &consulta)).await;
    assert_eq!(s, StatusCode::NOT_MODIFIED);
    assert!(bytes.is_empty());
    assert_eq!(h[header::CACHE_CONTROL], "private, no-cache");
    assert_eq!(chamar(&a, condicional("\"outro\"", &consulta)).await.0, StatusCode::OK);
    assert_eq!(chamar(&a, condicional(&etag, "")).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(ver(&a, &consulta, "inexistente").await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn troca_e_remocao_aparecem_em_eu_na_lista_e_na_auditoria() {
    let a = ambiente();
    let (cookie, id) = entrar(&a, "direcao").await;
    assert_eq!(foto_em_eu(&a, &cookie).await, Value::Null);

    let png = codificar(bicolor(30, 30), ImageFormat::Png);
    let primeira = enviar(&a, &cookie, png.clone()).await.1["foto"].clone();
    // Reenviar a mesma imagem não muda nada nem audita de novo.
    assert_eq!(enviar(&a, &cookie, png).await.1["foto"], primeira);
    let segunda = enviar(&a, &cookie, codificar(bicolor(50, 50), ImageFormat::Png)).await.1["foto"].clone();
    assert_ne!(primeira, segunda);
    assert_eq!(foto_em_eu(&a, &cookie).await, segunda);
    assert!(a.estado.blobs.existe(primeira.as_str().unwrap()), "o blob anterior fica");

    let (_, _, lista) = chamar(&a, pedido(Method::GET, "/api/v1/usuarios", &cookie, Vec::new())).await;
    for u in json_de(&lista).as_array().unwrap() {
        let esperada = if u["id"] == id.as_str() { segunda.clone() } else { Value::Null };
        assert_eq!(u["foto"], esperada);
    }

    for _ in 0..2 {
        let (s, _, _) = chamar(&a, pedido(Method::DELETE, "/api/v1/eu/foto", &cookie, Vec::new())).await;
        assert_eq!(s, StatusCode::NO_CONTENT);
    }
    assert_eq!(foto_em_eu(&a, &cookie).await, Value::Null);
    assert_eq!(ver(&a, &cookie, &id).await.0, StatusCode::NOT_FOUND);
    assert!(a.estado.blobs.existe(segunda.as_str().unwrap()), "remover não apaga o arquivo");

    let trilha: Vec<(Value, Value)> = a
        .estado
        .banco
        .ler_sync(|c| {
            let mut stmt = c.prepare(
                "SELECT antes, depois FROM auditoria
                  WHERE acao = 'mudanca' AND entidade = 'usuario' AND usuario_id = entidade_id
                  ORDER BY seq",
            )?;
            let v = stmt
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
                .map(|l| l.map(|(a, d)| (json_de(a.as_bytes()), json_de(d.as_bytes()))))
                .collect::<Result<_, _>>()?;
            Ok(v)
        })
        .unwrap();
    assert_eq!(
        trilha,
        vec![
            (json!({ "foto": null }), json!({ "foto": primeira })),
            (json!({ "foto": primeira }), json!({ "foto": segunda })),
            (json!({ "foto": segunda }), json!({ "foto": null })),
        ]
    );
}
