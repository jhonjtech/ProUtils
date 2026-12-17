//! Parser XML propio, sin pérdida: conserva texto, atributos y comentarios tal cual
//! (sin des-escapar) para poder reformatear sin alterar el contenido.

#[derive(Debug, Clone)]
pub struct Attr {
    pub name: String,
    /// Valor crudo (con entidades sin resolver).
    pub value: String,
    pub quote: char,
}

#[derive(Debug, Clone)]
pub struct Element {
    pub name: String,
    pub attrs: Vec<Attr>,
    pub children: Vec<Node>,
    pub self_closing: bool,
}

#[derive(Debug, Clone)]
pub enum Node {
    Element(Element),
    /// Texto crudo (con entidades sin resolver).
    Text(String),
    CData(String),
    Comment(String),
    /// Contenido entre `<?` y `?>`.
    Pi(String),
    /// Contenido entre `<!DOCTYPE` y `>` (incluye el subconjunto interno).
    Doctype(String),
}

#[derive(Debug, Clone)]
pub struct Document {
    pub prolog: Vec<Node>,
    pub root: Element,
    pub epilog: Vec<Node>,
}

struct Parser<'a> {
    s: &'a str,
    pos: usize,
}

fn line_col(s: &str, pos: usize) -> (usize, usize) {
    let before = &s[..pos.min(s.len())];
    let line = before.matches('\n').count() + 1;
    let col = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
    (line, col)
}

impl<'a> Parser<'a> {
    fn err<T>(&self, pos: usize, msg: &str) -> Result<T, String> {
        let (l, c) = line_col(self.s, pos);
        Err(format!("XML no válido (línea {l}, columna {c}): {msg}"))
    }

    fn rest(&self) -> &'a str {
        &self.s[self.pos..]
    }

    fn skip_ws(&mut self) {
        let r = self.rest();
        self.pos += r.len() - r.trim_start().len();
    }

    fn take_until(&mut self, end: &str, what: &str) -> Result<&'a str, String> {
        let start = self.pos;
        match self.rest().find(end) {
            Some(i) => {
                let out = &self.s[start..start + i];
                self.pos = start + i + end.len();
                Ok(out)
            }
            None => self.err(start, &format!("{what} sin cerrar")),
        }
    }

    fn is_name_end(c: char) -> bool {
        c.is_whitespace() || c == '/' || c == '>' || c == '='
    }

    fn name(&mut self) -> Result<String, String> {
        let r = self.rest();
        let end = r.find(Self::is_name_end).unwrap_or(r.len());
        if end == 0 {
            return self.err(self.pos, "se esperaba un nombre");
        }
        let n = r[..end].to_string();
        self.pos += end;
        Ok(n)
    }

    /// Lee `<!DOCTYPE ...>` con posible subconjunto interno entre corchetes.
    fn doctype(&mut self) -> Result<String, String> {
        let start = self.pos;
        let mut depth = 0i32;
        let mut quote: Option<char> = None;
        for (i, c) in self.rest().char_indices() {
            match (quote, c) {
                (Some(q), c) if c == q => quote = None,
                (Some(_), _) => {}
                (None, '"') | (None, '\'') => quote = Some(c),
                (None, '[') => depth += 1,
                (None, ']') => depth -= 1,
                (None, '>') if depth <= 0 => {
                    let out = self.s[start..start + i].to_string();
                    self.pos = start + i + 1;
                    return Ok(out);
                }
                _ => {}
            }
        }
        self.err(start, "DOCTYPE sin cerrar")
    }

    /// Parsea un nodo que empieza en `<` (distinto de cierre). Devuelve el nodo y,
    /// si es una etiqueta de apertura que no se autocierra, indica que abre contenido.
    fn markup(&mut self) -> Result<Node, String> {
        let r = self.rest();
        if r.starts_with("<!--") {
            self.pos += 4;
            Ok(Node::Comment(self.take_until("-->", "comentario")?.to_string()))
        } else if r.starts_with("<![CDATA[") {
            self.pos += 9;
            Ok(Node::CData(self.take_until("]]>", "sección CDATA")?.to_string()))
        } else if r.starts_with("<?") {
            self.pos += 2;
            Ok(Node::Pi(self.take_until("?>", "instrucción de proceso")?.to_string()))
        } else if r.starts_with("<!DOCTYPE") || r.starts_with("<!doctype") {
            self.pos += 2;
            Ok(Node::Doctype(self.doctype()?))
        } else {
            self.start_tag()
        }
    }

    fn start_tag(&mut self) -> Result<Node, String> {
        let tag_start = self.pos;
        self.pos += 1; // '<'
        let name = self.name()?;
        let mut attrs: Vec<Attr> = Vec::new();
        loop {
            self.skip_ws();
            let r = self.rest();
            if r.starts_with("/>") {
                self.pos += 2;
                return Ok(Node::Element(Element { name, attrs, children: vec![], self_closing: true }));
            }
            if r.starts_with('>') {
                self.pos += 1;
                return Ok(Node::Element(Element { name, attrs, children: vec![], self_closing: false }));
            }
            if r.is_empty() {
                return self.err(tag_start, &format!("la etiqueta <{name}> no está cerrada"));
            }
            let attr_pos = self.pos;
            let aname = self.name()?;
            self.skip_ws();
            if !self.rest().starts_with('=') {
                return self.err(attr_pos, &format!("el atributo '{aname}' no tiene valor"));
            }
            self.pos += 1;
            self.skip_ws();
            let quote = match self.rest().chars().next() {
                Some(q @ ('"' | '\'')) => q,
                _ => return self.err(self.pos, &format!("el valor del atributo '{aname}' debe ir entre comillas")),
            };
            self.pos += 1;
            let value = match self.rest().find(quote) {
                Some(i) => {
                    let v = self.rest()[..i].to_string();
                    self.pos += i + 1;
                    v
                }
                None => return self.err(attr_pos, &format!("valor del atributo '{aname}' sin cerrar")),
            };
            if attrs.iter().any(|a| a.name == aname) {
                return self.err(attr_pos, &format!("atributo duplicado '{aname}'"));
            }
            attrs.push(Attr { name: aname, value, quote });
        }
    }
}

pub fn parse(text: &str) -> Result<Document, String> {
    let text = text.trim_start_matches('\u{FEFF}');
    let mut p = Parser { s: text, pos: 0 };
    let mut prolog: Vec<Node> = Vec::new();
    let mut epilog: Vec<Node> = Vec::new();
    let mut stack: Vec<Element> = Vec::new();
    let mut root: Option<Element> = None;

    while p.pos < text.len() {
        let r = p.rest();
        if r.starts_with("</") {
            let at = p.pos;
            p.pos += 2;
            let name = p.take_until(">", "etiqueta de cierre")?.trim().to_string();
            match stack.pop() {
                Some(el) if el.name == name => {
                    if let Some(parent) = stack.last_mut() {
                        parent.children.push(Node::Element(el));
                    } else {
                        root = Some(el);
                    }
                }
                Some(el) => {
                    return p.err(at, &format!("se esperaba </{}> pero se encontró </{}>", el.name, name))
                }
                None => return p.err(at, &format!("etiqueta de cierre </{name}> sin apertura")),
            }
        } else if r.starts_with('<') {
            let at = p.pos;
            let node = p.markup()?;
            match (stack.last_mut(), node) {
                (Some(parent), Node::Element(el)) => {
                    if el.self_closing {
                        parent.children.push(Node::Element(el));
                    } else {
                        stack.push(el);
                    }
                }
                (Some(parent), other) => parent.children.push(other),
                (None, Node::Element(el)) => {
                    if root.is_some() {
                        return p.err(at, "hay más de un elemento raíz");
                    }
                    if el.self_closing {
                        root = Some(el);
                    } else {
                        stack.push(el);
                    }
                }
                (None, other) => {
                    if root.is_some() { epilog.push(other) } else { prolog.push(other) }
                }
            }
        } else {
            let end = r.find('<').unwrap_or(r.len());
            let chunk = &r[..end];
            match stack.last_mut() {
                Some(parent) => parent.children.push(Node::Text(chunk.to_string())),
                None => {
                    if !chunk.trim().is_empty() {
                        return p.err(p.pos, "texto fuera del elemento raíz");
                    }
                }
            }
            p.pos += end;
        }
    }
    if let Some(el) = stack.last() {
        return Err(format!("XML no válido: falta la etiqueta de cierre </{}>", el.name));
    }
    match root {
        Some(root) => Ok(Document { prolog, root, epilog }),
        None => Err("XML no válido: no hay elemento raíz".into()),
    }
}

/// Resuelve las entidades predefinidas y las referencias numéricas.
pub fn unescape(raw: &str) -> String {
    if !raw.contains('&') {
        return raw.to_string();
    }
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(semi) = rest.find(';').filter(|&s| s <= 12) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let ent = &rest[1..semi];
        let rep = match ent {
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => ent
                .strip_prefix("#x")
                .or_else(|| ent.strip_prefix("#X"))
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| ent.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match rep {
            Some(c) => {
                out.push(c);
                rest = &rest[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}
