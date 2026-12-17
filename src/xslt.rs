//! Transformación XSLT (motor en Rust puro: `weft`, XSLT 1.0/2.0/3.0 parcial).

use std::panic::{catch_unwind, AssertUnwindSafe};
use xpath_ir::xslt::transform::transform_text;

pub fn transform(xml: &str, xsl: &str) -> Result<String, String> {
    if xml.trim().is_empty() {
        return Err("Falta el XML de entrada".into());
    }
    if xsl.trim().is_empty() {
        return Err("Falta la hoja de estilos XSL".into());
    }
    let xml = xml.trim_start_matches('\u{FEFF}');
    let xsl = xsl.trim_start_matches('\u{FEFF}');
    match catch_unwind(AssertUnwindSafe(|| transform_text(xsl, Some(xml), None))) {
        Ok(Ok(out)) => Ok(out),
        Ok(Err(code)) => Err(format!("Error XSLT: {code}")),
        Err(_) => Err("El motor XSLT falló internamente con este documento".into()),
    }
}
