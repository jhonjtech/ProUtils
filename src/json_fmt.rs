//! Formateador JSON. Conserva el orden de las claves y la precisión de los números.

use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Indent {
    Spaces(u8),
    Tab,
    Minified,
}

pub fn format(text: &str, indent: Indent) -> Result<String, String> {
    let text = text.trim_start_matches('\u{FEFF}');
    if text.trim().is_empty() {
        return Ok(String::new());
    }
    let value: Value = serde_json::from_str(text)
        .map_err(|e| format!("JSON no válido (línea {}, columna {}): {}", e.line(), e.column(), e))?;
    to_string(&value, indent)
}

pub fn to_string(value: &Value, indent: Indent) -> Result<String, String> {
    match indent {
        Indent::Minified => serde_json::to_string(value).map_err(|e| e.to_string()),
        Indent::Spaces(_) | Indent::Tab => {
            let unit: Vec<u8> = match indent {
                Indent::Spaces(n) => vec![b' '; n as usize],
                _ => vec![b'\t'],
            };
            let mut buf = Vec::new();
            let fmt = serde_json::ser::PrettyFormatter::with_indent(&unit);
            let mut ser = serde_json::Serializer::with_formatter(&mut buf, fmt);
            serde::Serialize::serialize(value, &mut ser).map_err(|e| e.to_string())?;
            String::from_utf8(buf).map_err(|e| e.to_string())
        }
    }
}
