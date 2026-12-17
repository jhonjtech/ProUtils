//! Codificador/decodificador Base64 con selección de codificación de texto.

use crate::codec::Charset;
use base64::alphabet;
use base64::engine::general_purpose::{GeneralPurpose, GeneralPurposeConfig};
use base64::engine::DecodePaddingMode;
use base64::Engine;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Variant {
    Standard,
    UrlSafe,
}

fn engine(variant: Variant, pad: bool) -> GeneralPurpose {
    let alpha = match variant {
        Variant::Standard => alphabet::STANDARD,
        Variant::UrlSafe => alphabet::URL_SAFE,
    };
    let cfg = GeneralPurposeConfig::new()
        .with_encode_padding(pad)
        .with_decode_padding_mode(DecodePaddingMode::Indifferent);
    GeneralPurpose::new(&alpha, cfg)
}

/// `wrap`: si es `Some(n)`, inserta salto de línea cada `n` caracteres (MIME usa 76).
pub fn encode(text: &str, cs: Charset, variant: Variant, pad: bool, wrap: Option<usize>) -> Result<String, String> {
    let bytes = cs.encode(text)?;
    let s = engine(variant, pad).encode(bytes);
    Ok(match wrap {
        Some(n) if n > 0 => s
            .as_bytes()
            .chunks(n)
            .map(|c| String::from_utf8_lossy(c).into_owned())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => s,
    })
}

pub fn decode(text: &str, cs: Charset, variant: Variant) -> Result<String, String> {
    let clean: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    if clean.is_empty() {
        return Ok(String::new());
    }
    let bytes = engine(variant, true)
        .decode(clean.as_bytes())
        .map_err(|e| format!("Base64 no válido: {e}"))?;
    cs.decode(&bytes)
        .map_err(|e| format!("{e}. Pruebe con otra codificación de texto."))
}
