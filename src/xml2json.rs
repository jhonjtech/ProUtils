//! Conversión XML -> JSON.
//!
//! Convención (la misma que muestra la interfaz):
//! - El documento se convierte en `{ "raiz": ... }`.
//! - Los atributos pasan a claves `@nombre`.
//! - El texto de un elemento con atributos o hijos pasa a la clave `#text`.
//! - Un elemento solo con texto se convierte en una cadena; uno vacío, en `null`.
//! - Los hermanos con el mismo nombre se agrupan en un array.
//! - Los comentarios e instrucciones de proceso se descartan; CDATA cuenta como texto.
//! - Todos los valores son cadenas (no se infieren números ni booleanos).

use crate::json_fmt::{self, Indent};
use crate::xmltree::{self, Element, Node};
use serde_json::{Map, Value};

pub const CONVENTION: &str = "Atributos -> \"@nombre\"; texto mixto -> \"#text\"; hermanos repetidos -> array; \
elemento solo con texto -> cadena; elemento vacío -> null; valores siempre como cadena.";

pub fn convert(xml: &str, indent: Indent) -> Result<String, String> {
    if xml.trim().is_empty() {
        return Ok(String::new());
    }
    let doc = xmltree::parse(xml)?;
    let mut root = Map::new();
    root.insert(doc.root.name.clone(), element_value(&doc.root));
    json_fmt::to_string(&Value::Object(root), indent)
}

fn element_value(el: &Element) -> Value {
    let mut obj = Map::new();
    for a in &el.attrs {
        obj.insert(format!("@{}", a.name), Value::String(xmltree::unescape(&a.value)));
    }
    let mut text = String::new();
    for c in &el.children {
        match c {
            Node::Text(t) => text.push_str(&xmltree::unescape(t)),
            Node::CData(t) => text.push_str(t),
            Node::Element(child) => {
                let v = element_value(child);
                match obj.get_mut(&child.name) {
                    Some(Value::Array(list)) => list.push(v),
                    Some(existing) => {
                        let first = existing.take();
                        *existing = Value::Array(vec![first, v]);
                    }
                    None => {
                        obj.insert(child.name.clone(), v);
                    }
                }
            }
            _ => {}
        }
    }
    let text = text.trim();
    if obj.is_empty() {
        return if text.is_empty() { Value::Null } else { Value::String(text.to_string()) };
    }
    if !text.is_empty() {
        obj.insert("#text".to_string(), Value::String(text.to_string()));
    }
    Value::Object(obj)
}
