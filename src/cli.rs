//! Interfaz de línea de comandos (la usa el módulo de scripts Python).
//! Entrada: stdin (UTF-8). Salida: stdout (UTF-8). Errores: stderr + código 1.

use crate::b64::{self, Variant};
use crate::codec::Charset;
use crate::json_fmt::{self, Indent};
use crate::xml2json;
use crate::xml_fmt::{self, XmlIndent};
use crate::xslt;
use serde_json::Value;

pub const USAGE: &str = "Uso: proutils-cli <comando> [opciones]   (lee stdin, escribe stdout, UTF-8)
  json-format  [--indent N|tab|min]
  xml-format   [--indent N|tab|min]
  xslt                                  stdin = JSON {\"xml\": \"...\", \"xsl\": \"...\"}
  xml2json     [--indent N|tab|min]
  b64-encode   [--charset C] [--urlsafe] [--no-pad] [--wrap N]
  b64-decode   [--charset C] [--urlsafe]
  charsets                              lista las codificaciones";

fn opt<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).map(|s| s.as_str())
}

fn flag(args: &[String], name: &str) -> bool {
    args.iter().any(|a| a == name)
}

fn indent_arg(args: &[String]) -> Result<Option<u8>, String> {
    // None = tabulador, Some(0) = minificado
    match opt(args, "--indent") {
        None => Ok(Some(2)),
        Some("tab") => Ok(None),
        Some("min") => Ok(Some(0)),
        Some(n) => n.parse::<u8>().map(Some).map_err(|_| format!("--indent no válido: {n}")),
    }
}

fn json_indent(args: &[String]) -> Result<Indent, String> {
    Ok(match indent_arg(args)? {
        None => Indent::Tab,
        Some(0) => Indent::Minified,
        Some(n) => Indent::Spaces(n),
    })
}

fn xml_indent(args: &[String]) -> Result<XmlIndent, String> {
    Ok(match indent_arg(args)? {
        None => XmlIndent::Tab,
        Some(0) => XmlIndent::Minified,
        Some(n) => XmlIndent::Spaces(n),
    })
}

fn charset_arg(args: &[String]) -> Result<Charset, String> {
    match opt(args, "--charset") {
        None => Ok(Charset::Utf8),
        Some(l) => Charset::from_label(l).ok_or_else(|| format!("Codificación desconocida: {l}")),
    }
}

pub fn run(args: &[String], stdin: &str) -> Result<String, String> {
    let Some(cmd) = args.first() else { return Err(USAGE.into()) };
    let rest = &args[1..];
    match cmd.as_str() {
        "json-format" => json_fmt::format(stdin, json_indent(rest)?),
        "xml-format" => xml_fmt::format(stdin, xml_indent(rest)?),
        "xml2json" => xml2json::convert(stdin, json_indent(rest)?),
        "xslt" => {
            let v: Value = serde_json::from_str(stdin).map_err(|e| format!("stdin debe ser JSON con 'xml' y 'xsl': {e}"))?;
            let get = |k: &str| v.get(k).and_then(Value::as_str).ok_or_else(|| format!("falta la clave '{k}'"));
            xslt::transform(get("xml")?, get("xsl")?)
        }
        "b64-encode" => {
            let variant = if flag(rest, "--urlsafe") { Variant::UrlSafe } else { Variant::Standard };
            let wrap = opt(rest, "--wrap").map(|w| w.parse::<usize>().map_err(|_| format!("--wrap no válido: {w}"))).transpose()?;
            b64::encode(stdin, charset_arg(rest)?, variant, !flag(rest, "--no-pad"), wrap)
        }
        "b64-decode" => {
            let variant = if flag(rest, "--urlsafe") { Variant::UrlSafe } else { Variant::Standard };
            b64::decode(stdin, charset_arg(rest)?, variant)
        }
        "charsets" => Ok(Charset::ALL.iter().map(|c| c.label()).collect::<Vec<_>>().join("\n")),
        "--help" | "-h" | "help" => Ok(USAGE.into()),
        other => Err(format!("Comando desconocido: {other}\n{USAGE}")),
    }
}
