//! Validação e redimensionamento de imagens.
//!
//! Regras:
//! * a variante "padrão" nunca passa de 2 MB; se a imagem enviada passar, ela é
//!   recomprimida (qualidade e dimensões diminuem até caber);
//! * a variante "miniatura" é sempre um JPEG de no máximo 120 KB;
//! * se o cliente pediu uma largura (`/cover/1920`), a variante padrão é salva
//!   nessa largura (imagens menores que isso não são ampliadas).

use std::io::Cursor;

use image::{
    DynamicImage, ExtendedColorType, ImageDecoder, ImageEncoder, ImageFormat, ImageReader, Limits,
    Rgb, RgbImage,
    codecs::jpeg::JpegEncoder,
    imageops::{self, FilterType},
    metadata::Orientation,
};

pub const MAX_PADRAO_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_MINIATURA_BYTES: usize = 120 * 1024;
const MINIATURA_LADO_INICIAL: u32 = 640;
const LADO_MINIMO: u32 = 64;
const LIMITE_DIMENSAO: u32 = 16_000;

pub struct Variante {
    pub dados: Vec<u8>,
    pub content_type: &'static str,
    pub largura: u32,
    pub altura: u32,
}

pub struct Resultado {
    pub padrao: Variante,
    pub miniatura: Variante,
    /// `true` quando o arquivo enviado precisou ser recomprimido/redimensionado.
    pub reduzida: bool,
}

#[derive(Debug)]
pub enum ErroImagem {
    /// Não é uma imagem suportada (JPEG, PNG, GIF ou WebP) ou está corrompida.
    Invalida(String),
    /// Mesmo no menor tamanho aceitável a imagem não coube no limite.
    ImpossivelReduzir,
}

fn mime(format: ImageFormat) -> &'static str {
    match format {
        ImageFormat::Png => "image/png",
        ImageFormat::Gif => "image/gif",
        ImageFormat::WebP => "image/webp",
        _ => "image/jpeg",
    }
}

pub fn processar(entrada: &[u8], largura_pedida: Option<u32>) -> Result<Resultado, ErroImagem> {
    let reader = ImageReader::new(Cursor::new(entrada))
        .with_guessed_format()
        .map_err(|e| ErroImagem::Invalida(e.to_string()))?;

    let formato = match reader.format() {
        Some(f @ (ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::Gif | ImageFormat::WebP)) => f,
        _ => {
            return Err(ErroImagem::Invalida(
                "formato não suportado (use JPEG, PNG, GIF ou WebP)".into(),
            ));
        }
    };

    let mut decoder = reader
        .into_decoder()
        .map_err(|e| ErroImagem::Invalida(e.to_string()))?;

    // Proteção contra "decompression bombs".
    let mut limites = Limits::default();
    limites.max_image_width = Some(LIMITE_DIMENSAO);
    limites.max_image_height = Some(LIMITE_DIMENSAO);
    limites.max_alloc = Some(768 * 1024 * 1024);
    decoder
        .set_limits(limites)
        .map_err(|e| ErroImagem::Invalida(e.to_string()))?;

    let orientacao = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut img = DynamicImage::from_decoder(decoder)
        .map_err(|e| ErroImagem::Invalida(e.to_string()))?;
    img.apply_orientation(orientacao);

    let (w, h) = (img.width(), img.height());
    let rgb = para_rgb(&img);

    let redimensionar = largura_pedida.filter(|&t| t < w);

    // --- variante padrão ---------------------------------------------------
    let (padrao, reduzida) = if redimensionar.is_none() && entrada.len() <= MAX_PADRAO_BYTES {
        // Cabe como está: guarda o arquivo original sem perder qualidade.
        (
            Variante {
                dados: entrada.to_vec(),
                content_type: mime(formato),
                largura: w,
                altura: h,
            },
            false,
        )
    } else {
        let base = match redimensionar {
            Some(t) => {
                let nh = ((h as f64) * (t as f64) / (w as f64)).round().max(1.0) as u32;
                imageops::resize(&rgb, t, nh, FilterType::Lanczos3)
            }
            None => rgb.clone(),
        };
        (comprimir_ate(&base, MAX_PADRAO_BYTES, 88)?, true)
    };

    // --- miniatura -----------------------------------------------------------
    let maior = w.max(h);
    let fonte_miniatura = if maior > MINIATURA_LADO_INICIAL {
        let f = MINIATURA_LADO_INICIAL as f64 / maior as f64;
        let nw = ((w as f64) * f).round().max(1.0) as u32;
        let nh = ((h as f64) * f).round().max(1.0) as u32;
        imageops::resize(&rgb, nw, nh, FilterType::Lanczos3)
    } else {
        rgb
    };
    let miniatura = comprimir_ate(&fonte_miniatura, MAX_MINIATURA_BYTES, 80)?;

    Ok(Resultado { padrao, miniatura, reduzida })
}

/// Achata transparência sobre fundo branco (JPEG não tem canal alfa).
fn para_rgb(img: &DynamicImage) -> RgbImage {
    if !img.color().has_alpha() {
        return img.to_rgb8();
    }
    let rgba = img.to_rgba8();
    let mut out = RgbImage::new(rgba.width(), rgba.height());
    for (x, y, p) in rgba.enumerate_pixels() {
        let a = p[3] as u32;
        let misturar = |c: u8| ((c as u32 * a + 255 * (255 - a)) / 255) as u8;
        out.put_pixel(x, y, Rgb([misturar(p[0]), misturar(p[1]), misturar(p[2])]));
    }
    out
}

fn jpeg(img: &RgbImage, qualidade: u8) -> Result<Vec<u8>, ErroImagem> {
    let mut buf = Vec::with_capacity(128 * 1024);
    JpegEncoder::new_with_quality(&mut buf, qualidade)
        .write_image(img.as_raw(), img.width(), img.height(), ExtendedColorType::Rgb8)
        .map_err(|e| ErroImagem::Invalida(e.to_string()))?;
    Ok(buf)
}

/// Codifica em JPEG até caber em `max_bytes`: primeiro baixa a qualidade e, se
/// ainda não bastar, reduz as dimensões em 15% por rodada.
fn comprimir_ate(origem: &RgbImage, max_bytes: usize, q_inicial: u8) -> Result<Variante, ErroImagem> {
    const QUALIDADES: [u8; 6] = [90, 80, 70, 60, 50, 40];
    let mut fator = 1.0_f64;

    for _ in 0..16 {
        let atual = if fator < 1.0 {
            let nw = (origem.width() as f64 * fator).round() as u32;
            let nh = (origem.height() as f64 * fator).round() as u32;
            if nw < LADO_MINIMO || nh < LADO_MINIMO {
                break;
            }
            imageops::resize(origem, nw, nh, FilterType::Triangle)
        } else {
            origem.clone()
        };

        for q in QUALIDADES.iter().copied().filter(|&q| q <= q_inicial) {
            let dados = jpeg(&atual, q)?;
            if dados.len() <= max_bytes {
                return Ok(Variante {
                    dados,
                    content_type: "image/jpeg",
                    largura: atual.width(),
                    altura: atual.height(),
                });
            }
        }
        fator *= 0.85;
    }
    Err(ErroImagem::ImpossivelReduzir)
}
