//! Interfaz gráfica (egui): pestañas Formater, XSL, XML -> JSON, Base64 y Scripts.

use eframe::egui::{self, Color32, RichText, TextStyle};
use proutils::b64::{self, Variant};
use proutils::codec::{self, Charset};
use proutils::json_fmt::{self, Indent};
use proutils::pythons::{self, PythonInfo};
use proutils::scripts::{self, RunEvent, RunRequest};
use proutils::xml2json;
use proutils::xml_fmt::{self, XmlIndent};
use proutils::xslt;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::Duration;

// ───────────────────────── tipos auxiliares ─────────────────────────

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Formater,
    Xsl,
    XmlJson,
    Base64,
    Scripts,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FmtKind {
    Json,
    Xml,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum IndentChoice {
    Two,
    Four,
    Tab,
    Min,
}

impl IndentChoice {
    const ALL: [IndentChoice; 4] = [IndentChoice::Two, IndentChoice::Four, IndentChoice::Tab, IndentChoice::Min];
    fn label(self) -> &'static str {
        match self {
            IndentChoice::Two => "2 espacios",
            IndentChoice::Four => "4 espacios",
            IndentChoice::Tab => "Tabulador",
            IndentChoice::Min => "Minificado",
        }
    }
    fn json(self) -> Indent {
        match self {
            IndentChoice::Two => Indent::Spaces(2),
            IndentChoice::Four => Indent::Spaces(4),
            IndentChoice::Tab => Indent::Tab,
            IndentChoice::Min => Indent::Minified,
        }
    }
    fn xml(self) -> XmlIndent {
        match self {
            IndentChoice::Two => XmlIndent::Spaces(2),
            IndentChoice::Four => XmlIndent::Spaces(4),
            IndentChoice::Tab => XmlIndent::Tab,
            IndentChoice::Min => XmlIndent::Minified,
        }
    }
}

/// Destinos de "Enviar a": cada uno es una entrada de otro módulo.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    FmtJson,
    FmtXml,
    XslXml,
    XslXsl,
    XmlJson,
    Base64,
}

impl Target {
    fn label(self) -> &'static str {
        match self {
            Target::FmtJson => "Formater JSON (entrada)",
            Target::FmtXml => "Formater XML (entrada)",
            Target::XslXml => "XSL: XML (entrada)",
            Target::XslXsl => "XSL: hoja XSL (entrada)",
            Target::XmlJson => "XML -> JSON (entrada)",
            Target::Base64 => "Base64 (entrada)",
        }
    }
}

#[derive(Default)]
struct Status {
    ok: bool,
    msg: String,
}

impl Status {
    fn ok(&mut self, m: impl Into<String>) {
        self.ok = true;
        self.msg = m.into();
    }
    fn err(&mut self, m: impl Into<String>) {
        self.ok = false;
        self.msg = m.into();
    }
    fn show(&self, ui: &mut egui::Ui) {
        if !self.msg.is_empty() {
            let color = if self.ok { Color32::from_rgb(80, 170, 100) } else { Color32::from_rgb(230, 90, 80) };
            ui.add(egui::Label::new(RichText::new(&self.msg).color(color)).wrap());
        }
    }
}

#[derive(Default)]
struct Io {
    input: String,
    output: String,
    status: Status,
}

// ───────────────────────── utilidades de interfaz ─────────────────────────

fn text_pane(ui: &mut egui::Ui, id: &str, text: &mut String, editable: bool) -> bool {
    let row_h = ui.text_style_height(&TextStyle::Monospace);
    let rows = ((ui.available_height() / row_h) as usize).saturating_sub(1).max(4);
    let mut changed = false;
    egui::ScrollArea::both().id_salt(id).auto_shrink([false, false]).show(ui, |ui| {
        if editable {
            let r = ui.add(
                egui::TextEdit::multiline(text)
                    .code_editor()
                    .desired_width(f32::INFINITY)
                    .desired_rows(rows),
            );
            changed = r.changed();
        } else {
            let mut s: &str = text.as_str();
            ui.add(egui::TextEdit::multiline(&mut s).code_editor().desired_width(f32::INFINITY).desired_rows(rows));
        }
    });
    changed
}

fn enc_combo(ui: &mut egui::Ui, id: &str, label: &str, auto_label: &str, value: &mut Option<Charset>) {
    ui.label(label);
    egui::ComboBox::from_id_salt(id)
        .selected_text(value.map_or(auto_label, |c| c.label()))
        .show_ui(ui, |ui| {
            ui.selectable_value(value, None, auto_label);
            for c in Charset::ALL {
                ui.selectable_value(value, Some(c), c.label());
            }
        });
}

fn indent_combo(ui: &mut egui::Ui, id: &str, value: &mut IndentChoice) {
    egui::ComboBox::from_id_salt(id).selected_text(value.label()).show_ui(ui, |ui| {
        for c in IndentChoice::ALL {
            ui.selectable_value(value, c, c.label());
        }
    });
}

fn open_text(enc: Option<Charset>, filters: &[(&str, &[&str])]) -> Option<(String, String, Charset, bool)> {
    let mut dlg = rfd::FileDialog::new();
    for (name, exts) in filters {
        dlg = dlg.add_filter(*name, exts);
    }
    dlg = dlg.add_filter("Todos", &["*"]);
    let path = dlg.pick_file()?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    match std::fs::read(&path) {
        Ok(bytes) => {
            let (text, cs, lossy) = codec::decode_file(&bytes, enc);
            Some((name, text, cs, lossy))
        }
        Err(e) => Some((name, String::new(), Charset::Utf8, {
            eprintln!("{e}");
            true
        })),
    }
}

/// Barra de una entrada: abrir archivo (con codificación) y limpiar.
fn input_bar(ui: &mut egui::Ui, id: &str, text: &mut String, status: &mut Status, enc: Option<&mut Option<Charset>>, filters: &[(&str, &[&str])]) {
    ui.horizontal_wrapped(|ui| {
        let forced = enc.as_ref().and_then(|e| **e);
        if let Some(e) = enc {
            enc_combo(ui, &format!("{id}_enc"), "Codificación:", "Auto", e);
        }
        if ui.button("Abrir...").clicked() {
            if let Some((name, content, cs, lossy)) = open_text(forced, filters) {
                *text = content;
                if lossy {
                    status.err(format!("{name}: se leyó como {} pero había bytes no válidos (sustituidos); pruebe otra codificación", cs.label()));
                } else {
                    status.ok(format!("{name} cargado ({})", cs.label()));
                }
            }
        }
        if ui.button("Limpiar").clicked() {
            text.clear();
        }
    });
}

/// Barra de una salida: copiar, guardar (con codificación) y enviar a otro módulo.
#[allow(clippy::too_many_arguments)]
fn output_bar(
    ui: &mut egui::Ui,
    id: &str,
    text: &str,
    status: &mut Status,
    save_enc: Option<&mut Option<Charset>>,
    default_name: &str,
    sends: &[Target],
    send: &mut Option<(Target, String)>,
) {
    ui.horizontal_wrapped(|ui| {
        let enc_now = save_enc.as_ref().and_then(|e| **e);
        if let Some(e) = save_enc {
            enc_combo(ui, &format!("{id}_save_enc"), "Guardar como:", "Auto", e);
        }
        if ui.button("Copiar").clicked() {
            ui.ctx().copy_text(text.to_string());
            status.ok("Copiado al portapapeles");
        }
        if ui.button("Guardar...").clicked() {
            if let Some(path) = rfd::FileDialog::new().set_file_name(default_name).save_file() {
                match save_text(&path, text, enc_now) {
                    Ok(cs) => status.ok(format!("Guardado en {} ({})", path.display(), cs.label())),
                    Err(e) => status.err(e),
                }
            }
        }
        if !sends.is_empty() {
            ui.menu_button("Enviar a  v", |ui| {
                for t in sends {
                    if ui.button(t.label()).clicked() {
                        *send = Some((*t, text.to_string()));
                        ui.close();
                    }
                }
            });
        }
    });
}

fn save_text(path: &PathBuf, text: &str, enc: Option<Charset>) -> Result<Charset, String> {
    let cs = enc.or_else(|| codec::declared_encoding(text)).unwrap_or(Charset::Utf8);
    let body = if enc.is_some() { codec::set_declared_encoding(text, cs) } else { text.to_string() };
    let mut bytes = Vec::new();
    match cs {
        Charset::Utf16Le => bytes.extend([0xFF, 0xFE]),
        Charset::Utf16Be => bytes.extend([0xFE, 0xFF]),
        _ => {}
    }
    bytes.extend(cs.encode(&body)?);
    std::fs::write(path, bytes).map_err(|e| format!("No se pudo guardar: {e}"))?;
    Ok(cs)
}

// ───────────────────────── estado de la aplicación ─────────────────────────

#[derive(Clone, Copy, PartialEq, Eq)]
enum B64Mode {
    Encode,
    Decode,
}

enum Line {
    Out(String),
    Err(String),
    Info(String),
}

pub struct App {
    tab: Tab,
    // Formater
    fmt_kind: FmtKind,
    fmt_auto: bool,
    json: Io,
    json_indent: IndentChoice,
    xml: Io,
    xml_indent: IndentChoice,
    // XSL
    xsl_xml: String,
    xsl_xsl: String,
    xsl_out: String,
    xsl_xml_enc: Option<Charset>,
    xsl_xsl_enc: Option<Charset>,
    xsl_out_enc: Option<Charset>,
    xsl_status: Status,
    // XML -> JSON
    x2j: Io,
    x2j_indent: IndentChoice,
    // Base64
    b64: Io,
    b64_mode: B64Mode,
    b64_charset: Charset,
    b64_variant: Variant,
    b64_pad: bool,
    b64_wrap: bool,
    // Scripts
    pythons: Vec<PythonInfo>,
    py_sel: Option<usize>,
    py_rx: Option<Receiver<Vec<PythonInfo>>>,
    py_status: Status,
    script: String,
    console: Vec<Line>,
    run_rx: Option<Receiver<RunEvent>>,
    run_cancel: Arc<AtomicBool>,
    timeout_secs: u32,
}

impl App {
    pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(pythons::discover());
        });
        App {
            tab: Tab::Formater,
            fmt_kind: FmtKind::Json,
            fmt_auto: false,
            json: Io::default(),
            json_indent: IndentChoice::Two,
            xml: Io::default(),
            xml_indent: IndentChoice::Two,
            xsl_xml: String::new(),
            xsl_xsl: String::new(),
            xsl_out: String::new(),
            xsl_xml_enc: None,
            xsl_xsl_enc: None,
            xsl_out_enc: None,
            xsl_status: Status::default(),
            x2j: Io::default(),
            x2j_indent: IndentChoice::Two,
            b64: Io::default(),
            b64_mode: B64Mode::Encode,
            b64_charset: Charset::Utf8,
            b64_variant: Variant::Standard,
            b64_pad: true,
            b64_wrap: false,
            pythons: Vec::new(),
            py_sel: None,
            py_rx: Some(rx),
            py_status: Status::default(),
            script: scripts::EXAMPLE_SCRIPT.to_string(),
            console: Vec::new(),
            run_rx: None,
            run_cancel: Arc::new(AtomicBool::new(false)),
            timeout_secs: 60,
        }
    }

    // ── enlaces entre módulos ──

    fn send(&mut self, target: Target, text: String) {
        match target {
            Target::FmtJson => {
                self.json.input = text;
                self.fmt_kind = FmtKind::Json;
                self.tab = Tab::Formater;
            }
            Target::FmtXml => {
                self.xml.input = text;
                self.fmt_kind = FmtKind::Xml;
                self.tab = Tab::Formater;
            }
            Target::XslXml => {
                self.xsl_xml = text;
                self.tab = Tab::Xsl;
            }
            Target::XslXsl => {
                self.xsl_xsl = text;
                self.tab = Tab::Xsl;
            }
            Target::XmlJson => {
                self.x2j.input = text;
                self.tab = Tab::XmlJson;
            }
            Target::Base64 => {
                self.b64.input = text;
                self.tab = Tab::Base64;
            }
        }
    }

    fn field_mut(&mut self, name: &str) -> Option<&mut String> {
        Some(match name {
            "formater_json_in" => &mut self.json.input,
            "formater_json_out" => &mut self.json.output,
            "formater_xml_in" => &mut self.xml.input,
            "formater_xml_out" => &mut self.xml.output,
            "xsl_xml_in" => &mut self.xsl_xml,
            "xsl_xsl_in" => &mut self.xsl_xsl,
            "xsl_out" => &mut self.xsl_out,
            "xml2json_in" => &mut self.x2j.input,
            "xml2json_out" => &mut self.x2j.output,
            "base64_in" => &mut self.b64.input,
            "base64_out" => &mut self.b64.output,
            _ => return None,
        })
    }

    // ── operaciones ──

    fn run_formater(&mut self) {
        match self.fmt_kind {
            FmtKind::Json => match json_fmt::format(&self.json.input, self.json_indent.json()) {
                Ok(o) => {
                    self.json.output = o;
                    self.json.status.ok("JSON válido");
                }
                Err(e) => self.json.status.err(e),
            },
            FmtKind::Xml => match xml_fmt::format(&self.xml.input, self.xml_indent.xml()) {
                Ok(o) => {
                    self.xml.output = o;
                    self.xml.status.ok("XML bien formado");
                }
                Err(e) => self.xml.status.err(e),
            },
        }
    }

    fn run_xslt(&mut self) {
        match xslt::transform(&self.xsl_xml, &self.xsl_xsl) {
            Ok(o) => {
                self.xsl_out = o;
                self.xsl_status.ok("Transformación completada");
            }
            Err(e) => self.xsl_status.err(e),
        }
    }

    fn run_x2j(&mut self) {
        match xml2json::convert(&self.x2j.input, self.x2j_indent.json()) {
            Ok(o) => {
                self.x2j.output = o;
                self.x2j.status.ok("Conversión completada");
            }
            Err(e) => self.x2j.status.err(e),
        }
    }

    fn run_b64(&mut self) {
        let r = match self.b64_mode {
            B64Mode::Encode => b64::encode(
                &self.b64.input,
                self.b64_charset,
                self.b64_variant,
                self.b64_pad,
                self.b64_wrap.then_some(76),
            ),
            B64Mode::Decode => b64::decode(&self.b64.input, self.b64_charset, self.b64_variant),
        };
        match r {
            Ok(o) => {
                self.b64.output = o;
                self.b64.status.ok(match self.b64_mode {
                    B64Mode::Encode => "Codificado",
                    B64Mode::Decode => "Decodificado",
                });
            }
            Err(e) => self.b64.status.err(e),
        }
    }

    fn selected_python(&self) -> Option<&PythonInfo> {
        self.py_sel.and_then(|i| self.pythons.get(i))
    }

    fn start_script(&mut self) {
        let Some(py) = self.selected_python().cloned() else {
            self.py_status.err("Seleccione un intérprete de Python");
            return;
        };
        let cli = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join(if cfg!(windows) { "proutils-cli.exe" } else { "proutils-cli" })))
            .unwrap_or_default();
        if !cli.is_file() {
            self.py_status.err(format!("No se encontró {} (debe estar junto a proutils)", cli.display()));
            return;
        }
        let mut state = BTreeMap::new();
        for name in scripts::FIELDS {
            if let Some(v) = self.field_mut(name) {
                state.insert(name.to_string(), v.clone());
            }
        }
        let (tx, rx) = channel();
        self.run_cancel.store(false, Ordering::Relaxed);
        scripts::spawn(
            RunRequest {
                python: py.path.clone(),
                code: self.script.clone(),
                state,
                cli_exe: cli,
                timeout: Duration::from_secs(self.timeout_secs as u64),
            },
            self.run_cancel.clone(),
            tx,
        );
        self.console.push(Line::Info(format!("> Ejecutando con {}", py.label)));
        self.run_rx = Some(rx);
        self.py_status = Status::default();
    }

    fn poll_background(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.py_rx {
            if let Ok(found) = rx.try_recv() {
                self.pythons = found;
                self.py_sel = if self.pythons.is_empty() { None } else { Some(0) };
                if self.pythons.is_empty() {
                    self.py_status.err("No se encontró Python en el equipo. Use \"Examinar...\" para indicar un intérprete.");
                }
                self.py_rx = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(150));
            }
        }
        let mut done = None;
        if let Some(rx) = &self.run_rx {
            while let Ok(ev) = rx.try_recv() {
                match ev {
                    RunEvent::Stdout(l) => self.console.push(Line::Out(l)),
                    RunEvent::Stderr(l) => self.console.push(Line::Err(l)),
                    RunEvent::Done { exit_code, timed_out, cancelled, changes } => done = Some((exit_code, timed_out, cancelled, changes)),
                }
            }
            ctx.request_repaint_after(Duration::from_millis(60));
        }
        if let Some((code, timed_out, cancelled, changes)) = done {
            self.run_rx = None;
            if timed_out {
                self.console.push(Line::Err(format!("> Tiempo agotado ({} s): proceso detenido", self.timeout_secs)));
            } else if cancelled {
                self.console.push(Line::Err("> Ejecución cancelada".into()));
            } else if code == Some(0) {
                let n = changes.len();
                for (k, v) in changes {
                    if let Some(f) = self.field_mut(&k) {
                        *f = v;
                    }
                }
                self.console.push(Line::Info(format!("> Terminó correctamente ({n} campo(s) actualizado(s))")));
            } else {
                self.console.push(Line::Err(format!("> Terminó con error (código {:?}); no se aplicaron cambios", code)));
            }
        }
    }
}

// ───────────────────────── dibujo ─────────────────────────

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_background(&ctx);

        egui::Panel::top("tabs").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(4.0);
                for (tab, name) in [
                    (Tab::Formater, "Formater"),
                    (Tab::Xsl, "XSL"),
                    (Tab::XmlJson, "XML -> JSON"),
                    (Tab::Base64, "Base64"),
                    (Tab::Scripts, "Scripts"),
                ] {
                    ui.selectable_value(&mut self.tab, tab, RichText::new(name).size(15.0));
                }
            });
        });

        egui::CentralPanel::default().show(ui, |ui| match self.tab {
            Tab::Formater => self.tab_formater(ui),
            Tab::Xsl => self.tab_xsl(ui),
            Tab::XmlJson => self.tab_xml_json(ui),
            Tab::Base64 => self.tab_base64(ui),
            Tab::Scripts => self.tab_scripts(ui),
        });
    }
}

const XML_FILES: &[(&str, &[&str])] = &[("XML", &["xml", "xsl", "xslt", "xsd", "svg", "html"])];
const XSL_FILES: &[(&str, &[&str])] = &[("XSL", &["xsl", "xslt", "xml"])];
const JSON_FILES: &[(&str, &[&str])] = &[("JSON", &["json"])];
const TEXT_FILES: &[(&str, &[&str])] = &[("Texto", &["txt", "b64", "base64"])];

impl App {
    fn tab_formater(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.label("Tipo:");
            ui.selectable_value(&mut self.fmt_kind, FmtKind::Json, "JSON");
            ui.selectable_value(&mut self.fmt_kind, FmtKind::Xml, "XML");
            ui.separator();
            match self.fmt_kind {
                FmtKind::Json => indent_combo(ui, "json_indent", &mut self.json_indent),
                FmtKind::Xml => indent_combo(ui, "xml_indent", &mut self.xml_indent),
            }
            ui.checkbox(&mut self.fmt_auto, "Formatear al escribir");
            if ui.button(RichText::new("Formatear").strong()).clicked() {
                self.run_formater();
            }
        });
        ui.separator();

        let kind = self.fmt_kind;
        let mut send: Option<(Target, String)> = None;
        let (io, filters, name, sends): (&mut Io, _, _, &[Target]) = match kind {
            FmtKind::Json => (&mut self.json, JSON_FILES, "salida.json", &[Target::FmtXml, Target::XmlJson, Target::Base64]),
            FmtKind::Xml => (&mut self.xml, XML_FILES, "salida.xml", &[Target::XslXml, Target::XslXsl, Target::XmlJson, Target::Base64]),
        };
        let b64_out = self.b64.output.clone();
        let mut from_b64 = false;
        let id = if kind == FmtKind::Json { "fj" } else { "fx" };
        ui.columns(2, |cols| {
            cols[0].label(RichText::new("Entrada").strong());
            input_bar(&mut cols[0], &format!("{id}_in"), &mut io.input, &mut io.status, None, filters);
            if kind == FmtKind::Xml {
                cols[0].horizontal(|ui| {
                    if ui.button("<- Usar salida de Base64").clicked() {
                        from_b64 = true;
                    }
                });
            }
            changed |= text_pane(&mut cols[0], &format!("{id}_in_p"), &mut io.input, true);

            cols[1].label(RichText::new("Salida").strong());
            output_bar(&mut cols[1], &format!("{id}_out"), &io.output.clone(), &mut io.status, None, name, sends, &mut send);
            io.status.show(&mut cols[1]);
            text_pane(&mut cols[1], &format!("{id}_out_p"), &mut io.output, false);
        });
        if from_b64 {
            io.input = b64_out;
            io.status.ok("Entrada tomada de la salida de Base64");
            changed = true;
        }
        if let Some((t, text)) = send {
            self.send(t, text);
        } else if changed && self.fmt_auto {
            self.run_formater();
        }
    }

    fn tab_xsl(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui.button(RichText::new("Transformar").strong()).clicked() {
                self.run_xslt();
            }
            ui.label("Motor XSLT integrado (Rust). La codificación elegida se usa al abrir y guardar archivos.");
        });
        self.xsl_status.show(ui);
        ui.separator();
        let mut send: Option<(Target, String)> = None;
        let out_copy = self.xsl_out.clone();
        ui.columns(3, |cols| {
            cols[0].label(RichText::new("XML de entrada").strong());
            input_bar(&mut cols[0], "xsl_xml", &mut self.xsl_xml, &mut self.xsl_status, Some(&mut self.xsl_xml_enc), XML_FILES);
            text_pane(&mut cols[0], "xsl_xml_p", &mut self.xsl_xml, true);

            cols[1].label(RichText::new("Hoja XSL").strong());
            input_bar(&mut cols[1], "xsl_xsl", &mut self.xsl_xsl, &mut self.xsl_status, Some(&mut self.xsl_xsl_enc), XSL_FILES);
            text_pane(&mut cols[1], "xsl_xsl_p", &mut self.xsl_xsl, true);

            cols[2].label(RichText::new("Resultado").strong());
            output_bar(
                &mut cols[2],
                "xsl_out",
                &out_copy,
                &mut self.xsl_status,
                Some(&mut self.xsl_out_enc),
                "resultado.xml",
                &[Target::XmlJson, Target::FmtXml, Target::Base64],
                &mut send,
            );
            text_pane(&mut cols[2], "xsl_out_p", &mut self.xsl_out, false);
        });
        if let Some((t, text)) = send {
            self.send(t, text);
        }
    }

    fn tab_xml_json(&mut self, ui: &mut egui::Ui) {
        let xsl_out = self.xsl_out.clone();
        let mut take_xsl = false;
        ui.horizontal(|ui| {
            indent_combo(ui, "x2j_indent", &mut self.x2j_indent);
            if ui.button(RichText::new("Convertir").strong()).clicked() {
                self.run_x2j();
            }
            if ui.button("<- Usar salida del XSL como entrada").clicked() {
                take_xsl = true;
            }
        });
        ui.label(RichText::new(format!("Convención: {}", xml2json::CONVENTION)).weak().small());
        ui.separator();
        if take_xsl {
            self.x2j.input = xsl_out;
            self.x2j.status.ok("Entrada tomada de la salida del módulo XSL");
            self.run_x2j();
        }
        let mut send: Option<(Target, String)> = None;
        let io = &mut self.x2j;
        ui.columns(2, |cols| {
            cols[0].label(RichText::new("XML de entrada").strong());
            input_bar(&mut cols[0], "x2j_in", &mut io.input, &mut io.status, None, XML_FILES);
            text_pane(&mut cols[0], "x2j_in_p", &mut io.input, true);

            cols[1].label(RichText::new("JSON de salida").strong());
            output_bar(&mut cols[1], "x2j_out", &io.output.clone(), &mut io.status, None, "salida.json", &[Target::FmtJson, Target::Base64], &mut send);
            io.status.show(&mut cols[1]);
            text_pane(&mut cols[1], "x2j_out_p", &mut io.output, false);
        });
        if let Some((t, text)) = send {
            self.send(t, text);
        }
    }

    fn tab_base64(&mut self, ui: &mut egui::Ui) {
        let xml_out = self.xml.output.clone();
        let mut from_xml = false;
        let mut swap = false;
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.b64_mode, B64Mode::Encode, "Codificar");
            ui.selectable_value(&mut self.b64_mode, B64Mode::Decode, "Decodificar");
            ui.separator();
            ui.label("Codificación del texto:");
            egui::ComboBox::from_id_salt("b64_cs").selected_text(self.b64_charset.label()).show_ui(ui, |ui| {
                for c in Charset::ALL {
                    ui.selectable_value(&mut self.b64_charset, c, c.label());
                }
            });
            egui::ComboBox::from_id_salt("b64_var")
                .selected_text(if self.b64_variant == Variant::Standard { "Estándar" } else { "URL-safe" })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.b64_variant, Variant::Standard, "Estándar (+ /)");
                    ui.selectable_value(&mut self.b64_variant, Variant::UrlSafe, "URL-safe (- _)");
                });
            if self.b64_mode == B64Mode::Encode {
                ui.checkbox(&mut self.b64_pad, "Relleno '='");
                ui.checkbox(&mut self.b64_wrap, "Líneas de 76");
            }
            if ui.button(RichText::new("Ejecutar").strong()).clicked() {
                self.run_b64();
            }
            if ui.button("Salida -> entrada (invertir modo)").clicked() {
                swap = true;
            }
        });
        ui.separator();
        if swap {
            self.b64.input = std::mem::take(&mut self.b64.output);
            self.b64_mode = if self.b64_mode == B64Mode::Encode { B64Mode::Decode } else { B64Mode::Encode };
        }
        let mut send: Option<(Target, String)> = None;
        let io = &mut self.b64;
        ui.columns(2, |cols| {
            cols[0].label(RichText::new("Entrada").strong());
            input_bar(&mut cols[0], "b64_in", &mut io.input, &mut io.status, None, TEXT_FILES);
            cols[0].horizontal(|ui| {
                if ui.button("<- Usar salida del Formater XML").clicked() {
                    from_xml = true;
                }
            });
            text_pane(&mut cols[0], "b64_in_p", &mut io.input, true);

            cols[1].label(RichText::new("Salida").strong());
            output_bar(
                &mut cols[1],
                "b64_out",
                &io.output.clone(),
                &mut io.status,
                None,
                "salida.txt",
                &[Target::FmtXml, Target::FmtJson, Target::XslXml, Target::XmlJson],
                &mut send,
            );
            io.status.show(&mut cols[1]);
            text_pane(&mut cols[1], "b64_out_p", &mut io.output, false);
        });
        if from_xml {
            io.input = xml_out;
            io.status.ok("Entrada tomada de la salida del Formater XML");
        }
        if let Some((t, text)) = send {
            self.send(t, text);
        }
    }

    fn tab_scripts(&mut self, ui: &mut egui::Ui) {
        let running = self.run_rx.is_some();
        ui.horizontal_wrapped(|ui| {
            ui.label("Python:");
            let sel = self.selected_python().map_or_else(
                || if self.py_rx.is_some() { "Buscando...".to_string() } else { "(ninguno)".to_string() },
                |p| p.label.clone(),
            );
            egui::ComboBox::from_id_salt("py_sel").width(430.0).selected_text(sel).show_ui(ui, |ui| {
                for (i, p) in self.pythons.iter().enumerate() {
                    ui.selectable_value(&mut self.py_sel, Some(i), &p.label);
                }
            });
            if ui.button("Buscar de nuevo").clicked() && self.py_rx.is_none() {
                let (tx, rx) = channel();
                std::thread::spawn(move || {
                    let _ = tx.send(pythons::discover());
                });
                self.py_rx = Some(rx);
                self.py_status = Status::default();
            }
            if ui.button("Examinar...").clicked() {
                if let Some(p) = rfd::FileDialog::new().add_filter("Python", &["exe"]).pick_file() {
                    match pythons::inspect(&p) {
                        Ok(info) => {
                            let idx = self.pythons.iter().position(|x| x.path == info.path).unwrap_or_else(|| {
                                self.pythons.push(info);
                                self.pythons.len() - 1
                            });
                            self.py_sel = Some(idx);
                            self.py_status = Status::default();
                        }
                        Err(e) => self.py_status.err(e),
                    }
                }
            }
            ui.label("Tiempo máx. (s):");
            ui.add(egui::DragValue::new(&mut self.timeout_secs).range(1..=3600));
        });
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(!running, egui::Button::new(RichText::new("Ejecutar").strong())).clicked() {
                self.start_script();
            }
            if ui.add_enabled(running, egui::Button::new("Detener")).clicked() {
                self.run_cancel.store(true, Ordering::Relaxed);
            }
            if ui.button("Abrir script...").clicked() {
                if let Some((name, text, _, _)) = open_text(Some(Charset::Utf8), &[("Python", &["py"])]) {
                    self.script = text;
                    self.console.push(Line::Info(format!("> Script cargado: {name}")));
                }
            }
            if ui.button("Guardar script...").clicked() {
                if let Some(path) = rfd::FileDialog::new().add_filter("Python", &["py"]).set_file_name("script.py").save_file() {
                    if let Err(e) = std::fs::write(&path, self.script.as_bytes()) {
                        self.py_status.err(format!("No se pudo guardar: {e}"));
                    }
                }
            }
            if ui.button("Ejemplo").clicked() {
                self.script = scripts::EXAMPLE_SCRIPT.to_string();
            }
            if ui.button("Limpiar consola").clicked() {
                self.console.clear();
            }
            if running {
                ui.spinner();
            }
        });
        self.py_status.show(ui);
        ui.separator();

        egui::Panel::right("script_help").default_size(300.0).show(ui, |ui| {
            ui.label(RichText::new("API (import proutils as pu)").strong());
            ui.label(
                RichText::new(
                    "get_field(nombre) / set_field(nombre, texto)\n\
                     format_json(t, indent=2)\n\
                     format_xml(t, indent=2)\n\
                     xslt(xml, xsl)\n\
                     xml_to_json(xml)\n\
                     b64_encode(t, charset=\"utf-8\", urlsafe=False)\n\
                     b64_decode(t, charset=\"utf-8\", urlsafe=False)\n\n\
                     indent: n.º de espacios, \"tab\" o \"min\".\n\
                     Los cambios con set_field se aplican\n\
                     al terminar sin errores.",
                )
                .monospace()
                .small(),
            );
            ui.separator();
            ui.label(RichText::new("Campos").strong());
            ui.label(RichText::new(scripts::FIELDS.join("\n")).monospace().small());
        });

        egui::Panel::bottom("console").resizable(true).default_size(190.0).show(ui, |ui| {
            ui.label(RichText::new("Consola").strong());
            egui::ScrollArea::vertical().id_salt("console_sa").auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
                for l in &self.console {
                    match l {
                        Line::Out(s) => ui.label(RichText::new(s).monospace()),
                        Line::Err(s) => ui.label(RichText::new(s).monospace().color(Color32::from_rgb(230, 90, 80))),
                        Line::Info(s) => ui.label(RichText::new(s).monospace().color(Color32::from_rgb(120, 160, 220))),
                    };
                }
            });
        });

        ui.label(RichText::new("Script Python").strong());
        text_pane(ui, "script_p", &mut self.script, true);
    }
}
