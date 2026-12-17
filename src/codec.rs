//! Codificaciones de texto soportadas (selección en menús) y utilidades de
//! detección/lectura de archivos.

use encoding_rs::{ISO_8859_15, WINDOWS_1252};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Charset {
    Utf8,
    Utf16Le,
    Utf16Be,
    /// ISO-8859-1 estricto (cada byte = un punto de código U+0000..U+00FF).
    Latin1,
    Windows1252,
    Iso8859_15,
    Ascii,
}

impl Charset {
    pub const ALL: [Charset; 7] = [
        Charset::Utf8,
        Charset::Utf16Le,
        Charset::Utf16Be,
        Charset::Latin1,
        Charset::Windows1252,
        Charset::Iso8859_15,
        Charset::Ascii,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Charset::Utf8 => "UTF-8",
            Charset::Utf16Le => "UTF-16LE",
            Charset::Utf16Be => "UTF-16BE",
            Charset::Latin1 => "ISO-8859-1",
            Charset::Windows1252 => "Windows-1252",
            Charset::Iso8859_15 => "ISO-8859-15",
            Charset::Ascii => "US-ASCII",
        }
    }

    pub fn from_label(label: &str) -> Option<Charset> {
        match label.trim().to_ascii_lowercase().replace('_', "-").as_str() {
            "utf-8" | "utf8" => Some(Charset::Utf8),
            "utf-16le" | "utf16le" | "utf-16" | "utf16" => Some(Charset::Utf16Le),
            "utf-16be" | "utf16be" => Some(Charset::Utf16Be),
            "iso-8859-1" | "iso8859-1" | "latin1" | "latin-1" | "l1" => Some(Charset::Latin1),
            "windows-1252" | "cp1252" | "win1252" => Some(Charset::Windows1252),
            "iso-8859-15" | "iso8859-15" | "latin9" | "latin-9" => Some(Charset::Iso8859_15),
            "us-ascii" | "ascii" => Some(Charset::Ascii),
            _ => None,
        }
    }

    /// Codifica estrictamente: error si algún carácter no existe en la codificación.
    pub fn encode(self, s: &str) -> Result<Vec<u8>, String> {
        match self {
            Charset::Utf8 => Ok(s.as_bytes().to_vec()),
            Charset::Utf16Le => Ok(s.encode_utf16().flat_map(|u| u.to_le_bytes()).collect()),
            Charset::Utf16Be => Ok(s.encode_utf16().flat_map(|u| u.to_be_bytes()).collect()),
            Charset::Latin1 => s
                .chars()
                .map(|c| u8::try_from(c as u32).map_err(|_| unmappable(c, self)))
                .collect(),
            Charset::Ascii => s
                .chars()
                .map(|c| if c.is_ascii() { Ok(c as u8) } else { Err(unmappable(c, self)) })
                .collect(),
            Charset::Windows1252 | Charset::Iso8859_15 => {
                let enc = if self == Charset::Windows1252 { WINDOWS_1252 } else { ISO_8859_15 };
                let (bytes, _, had_errors) = enc.encode(s);
                if had_errors {
                    let bad = s
                        .chars()
                        .find(|c| enc.encode(&c.to_string()).2)
                        .unwrap_or('?');
                    Err(unmappable(bad, self))
                } else {
                    Ok(bytes.into_owned())
                }
            }
        }
    }

    /// Decodifica estrictamente (sin BOM inicial): error si hay bytes inválidos.
    pub fn decode(self, bytes: &[u8]) -> Result<String, String> {
        let bytes = strip_bom(self, bytes);
        match self {
            Charset::Utf8 => String::from_utf8(bytes.to_vec())
                .map_err(|e| format!("Bytes no válidos en UTF-8 (posición {})", e.utf8_error().valid_up_to())),
            Charset::Utf16Le | Charset::Utf16Be => {
                if bytes.len() % 2 != 0 {
                    return Err("Longitud impar: no es UTF-16 válido".into());
                }
                let units: Vec<u16> = bytes
                    .chunks_exact(2)
                    .map(|p| {
                        if self == Charset::Utf16Le {
                            u16::from_le_bytes([p[0], p[1]])
                        } else {
                            u16::from_be_bytes([p[0], p[1]])
                        }
                    })
                    .collect();
                String::from_utf16(&units).map_err(|_| "Bytes no válidos en UTF-16".to_string())
            }
            Charset::Latin1 => Ok(bytes.iter().map(|&b| b as char).collect()),
            Charset::Ascii => {
                if let Some(p) = bytes.iter().position(|b| !b.is_ascii()) {
                    Err(format!("Byte no ASCII en la posición {p}"))
                } else {
                    Ok(bytes.iter().map(|&b| b as char).collect())
                }
            }
            Charset::Windows1252 | Charset::Iso8859_15 => {
                let enc = if self == Charset::Windows1252 { WINDOWS_1252 } else { ISO_8859_15 };
                enc.decode_without_bom_handling_and_without_replacement(bytes)
                    .map(|c| c.into_owned())
                    .ok_or_else(|| format!("Bytes no válidos en {}", self.label()))
            }
        }
    }

    /// Decodifica sustituyendo los bytes inválidos por U+FFFD.
    pub fn decode_lossy(self, bytes: &[u8]) -> String {
        match self.decode(bytes) {
            Ok(s) => s,
            Err(_) => {
                let bytes = strip_bom(self, bytes);
                match self {
                    Charset::Utf8 => String::from_utf8_lossy(bytes).into_owned(),
                    Charset::Utf16Le | Charset::Utf16Be => {
                        let units: Vec<u16> = bytes
                            .chunks_exact(2)
                            .map(|p| {
                                if self == Charset::Utf16Le {
                                    u16::from_le_bytes([p[0], p[1]])
                                } else {
                                    u16::from_be_bytes([p[0], p[1]])
                                }
                            })
                            .collect();
                        String::from_utf16_lossy(&units)
                    }
                    Charset::Ascii => bytes
                        .iter()
                        .map(|&b| if b.is_ascii() { b as char } else { '\u{FFFD}' })
                        .collect(),
                    _ => String::from_utf8_lossy(bytes).into_owned(),
                }
            }
        }
    }
}

fn unmappable(c: char, cs: Charset) -> String {
    format!("El carácter '{}' (U+{:04X}) no existe en {}", c, c as u32, cs.label())
}

fn strip_bom(cs: Charset, bytes: &[u8]) -> &[u8] {
    match cs {
        Charset::Utf8 if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) => &bytes[3..],
        Charset::Utf16Le if bytes.starts_with(&[0xFF, 0xFE]) => &bytes[2..],
        Charset::Utf16Be if bytes.starts_with(&[0xFE, 0xFF]) => &bytes[2..],
        _ => bytes,
    }
}

/// Codificación declarada en `<?xml ... encoding="..."?>` (si existe y es conocida).
pub fn declared_encoding(text: &str) -> Option<Charset> {
    let t = text.trim_start_matches('\u{FEFF}').trim_start();
    if !t.starts_with("<?xml") {
        return None;
    }
    let end = t.find("?>")?;
    let decl = &t[..end];
    let i = decl.find("encoding")?;
    let rest = decl[i + 8..].trim_start().strip_prefix('=')?.trim_start();
    let quote = rest.chars().next().filter(|c| *c == '"' || *c == '\'')?;
    let rest = &rest[1..];
    let value = &rest[..rest.find(quote)?];
    Charset::from_label(value)
}

/// Detecta la codificación de unos bytes: BOM, declaración XML, UTF-8 válido o Windows-1252.
pub fn detect(bytes: &[u8]) -> Charset {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return Charset::Utf8;
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        return Charset::Utf16Le;
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        return Charset::Utf16Be;
    }
    if bytes.starts_with(&[b'<', 0]) {
        return Charset::Utf16Le;
    }
    if bytes.starts_with(&[0, b'<']) {
        return Charset::Utf16Be;
    }
    let head = &bytes[..bytes.len().min(256)];
    let head_txt: String = head.iter().map(|&b| if b.is_ascii() { b as char } else { ' ' }).collect();
    if let Some(cs) = declared_encoding(&head_txt) {
        if !matches!(cs, Charset::Utf16Le | Charset::Utf16Be) {
            return cs;
        }
    }
    if std::str::from_utf8(bytes).is_ok() {
        Charset::Utf8
    } else {
        Charset::Windows1252
    }
}

/// Lee bytes de archivo: con `forced` usa esa codificación; si no, la detecta.
/// Devuelve el texto, la codificación usada y si hubo bytes no válidos sustituidos.
pub fn decode_file(bytes: &[u8], forced: Option<Charset>) -> (String, Charset, bool) {
    let cs = forced.unwrap_or_else(|| detect(bytes));
    match cs.decode(bytes) {
        Ok(s) => (s, cs, false),
        Err(_) => (cs.decode_lossy(bytes), cs, true),
    }
}

/// Reescribe (o inserta si hay declaración sin encoding) el atributo `encoding`
/// de la declaración XML para que coincida con la codificación de guardado.
pub fn set_declared_encoding(text: &str, cs: Charset) -> String {
    let (bom, body) = match text.strip_prefix('\u{FEFF}') {
        Some(rest) => ("\u{FEFF}", rest),
        None => ("", text),
    };
    let lead = body.len() - body.trim_start().len();
    let t = &body[lead..];
    if !t.starts_with("<?xml") {
        return text.to_string();
    }
    let Some(end) = t.find("?>") else { return text.to_string() };
    let decl = &t[..end];
    let new_decl = if let Some(i) = decl.find("encoding") {
        let after = &decl[i + 8..];
        let eq = after.find('=');
        let q = eq.and_then(|e| after[e + 1..].find(['"', '\'']).map(|q| e + 1 + q));
        match q {
            Some(q) => {
                let quote = after.as_bytes()[q] as char;
                let close = after[q + 1..].find(quote).map(|c| q + 1 + c);
                match close {
                    Some(c) => format!("{}encoding={q}{}{q}{}", &decl[..i], cs.label(), &after[c + 1..], q = quote),
                    None => decl.to_string(),
                }
            }
            None => decl.to_string(),
        }
    } else {
        let version_end = decl.find("version").and_then(|v| {
            let after = &decl[v..];
            let q = after.find(['"', '\''])?;
            let quote = after.as_bytes()[q] as char;
            let close = after[q + 1..].find(quote)?;
            Some(v + q + 1 + close + 1)
        });
        match version_end {
            Some(p) => format!("{} encoding=\"{}\"{}", &decl[..p], cs.label(), &decl[p..]),
            None => decl.to_string(),
        }
    };
    format!("{bom}{}{new_decl}{}", &body[..lead], &t[end..])
}
