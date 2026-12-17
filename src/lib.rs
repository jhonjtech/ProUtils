//! ProUtils: núcleo de utilidades (sin dependencias de interfaz gráfica).

pub mod b64;
pub mod cli;
pub mod codec;
pub mod json_fmt;
pub mod pythons;
pub mod scripts;
pub mod xml2json;
pub mod xml_fmt;
pub mod xmltree;
pub mod xslt;

#[cfg(test)]
mod tests;
