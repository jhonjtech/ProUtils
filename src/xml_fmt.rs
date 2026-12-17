//! Formateador XML (pretty-print / minificado) sobre el parser sin pérdida.
//!
//! Reglas: los elementos con solo hijos-elemento se indentan; los que solo tienen
//! texto se dejan en una línea (recortando espacios de los extremos); el contenido
//! mixto (texto + elementos) se conserva sin tocar para no alterar el significado.

use crate::xmltree::{self, Attr, Element, Node};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum XmlIndent {
    Spaces(u8),
    Tab,
    Minified,
}

pub fn format(text: &str, indent: XmlIndent) -> Result<String, String> {
    if text.trim().is_empty() {
        return Ok(String::new());
    }
    let doc = xmltree::parse(text)?;
    let unit = match indent {
        XmlIndent::Spaces(n) => " ".repeat(n as usize),
        XmlIndent::Tab => "\t".to_string(),
        XmlIndent::Minified => String::new(),
    };
    let minify = indent == XmlIndent::Minified;
    let nl = if minify { "" } else { "\n" };
    let mut out = String::new();
    for n in &doc.prolog {
        write_raw(&mut out, n);
        out.push_str(nl);
    }
    if minify {
        write_minified(&mut out, &doc.root);
    } else {
        write_pretty(&mut out, &doc.root, 0, &unit);
    }
    for n in &doc.epilog {
        out.push_str(nl);
        write_raw(&mut out, n);
    }
    Ok(out)
}

fn open_tag(out: &mut String, el: &Element, self_close: bool) {
    out.push('<');
    out.push_str(&el.name);
    for Attr { name, value, quote } in &el.attrs {
        out.push(' ');
        out.push_str(name);
        out.push('=');
        out.push(*quote);
        out.push_str(value);
        out.push(*quote);
    }
    out.push_str(if self_close { "/>" } else { ">" });
}

fn write_raw(out: &mut String, n: &Node) {
    match n {
        Node::Text(t) => out.push_str(t),
        Node::CData(t) => {
            out.push_str("<![CDATA[");
            out.push_str(t);
            out.push_str("]]>");
        }
        Node::Comment(t) => {
            out.push_str("<!--");
            out.push_str(t);
            out.push_str("-->");
        }
        Node::Pi(t) => {
            out.push_str("<?");
            out.push_str(t);
            out.push_str("?>");
        }
        Node::Doctype(t) => {
            out.push_str("<!");
            out.push_str(t.trim_start_matches('!'));
            out.push('>');
        }
        Node::Element(el) => {
            if el.self_closing {
                open_tag(out, el, true);
            } else {
                open_tag(out, el, false);
                for c in &el.children {
                    write_raw(out, c);
                }
                out.push_str("</");
                out.push_str(&el.name);
                out.push('>');
            }
        }
    }
}

fn is_blank(n: &Node) -> bool {
    matches!(n, Node::Text(t) if t.trim().is_empty())
}

fn write_minified(out: &mut String, el: &Element) {
    if el.self_closing {
        open_tag(out, el, true);
        return;
    }
    open_tag(out, el, false);
    let mixed = el.children.iter().any(|c| matches!(c, Node::Text(t) if !t.trim().is_empty()));
    for c in &el.children {
        match c {
            Node::Element(e) => write_minified(out, e),
            n if !mixed && is_blank(n) => {}
            n => write_raw(out, n),
        }
    }
    out.push_str("</");
    out.push_str(&el.name);
    out.push('>');
}

fn write_pretty(out: &mut String, el: &Element, depth: usize, unit: &str) {
    let pad = unit.repeat(depth);
    out.push_str(&pad);
    if el.self_closing {
        open_tag(out, el, true);
        return;
    }
    let has_text = el.children.iter().any(|c| matches!(c, Node::Text(t) if !t.trim().is_empty()) || matches!(c, Node::CData(_)));
    let has_markup = el
        .children
        .iter()
        .any(|c| matches!(c, Node::Element(_) | Node::Comment(_) | Node::Pi(_)));

    if el.children.iter().all(is_blank) {
        open_tag(out, el, false);
        out.push_str("</");
        out.push_str(&el.name);
        out.push('>');
    } else if has_text && has_markup {
        // Contenido mixto: se conserva literal.
        write_raw(out, &Node::Element(el.clone()));
    } else if has_text {
        // Solo texto/CDATA: una línea, recortando los extremos.
        open_tag(out, el, false);
        let mut inner = String::new();
        for c in &el.children {
            write_raw(&mut inner, c);
        }
        out.push_str(inner.trim());
        out.push_str("</");
        out.push_str(&el.name);
        out.push('>');
    } else {
        open_tag(out, el, false);
        out.push('\n');
        for c in el.children.iter().filter(|c| !is_blank(c)) {
            match c {
                Node::Element(e) => write_pretty(out, e, depth + 1, unit),
                other => {
                    out.push_str(&unit.repeat(depth + 1));
                    write_raw(out, other);
                }
            }
            out.push('\n');
        }
        out.push_str(&pad);
        out.push_str("</");
        out.push_str(&el.name);
        out.push('>');
    }
}
