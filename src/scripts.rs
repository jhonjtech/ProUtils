//! Ejecución de scripts Python con acceso a los campos de la aplicación.

use crate::pythons::command;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const HELPER_PY: &str = include_str!("proutils.py");

/// Campos expuestos a Python (deben coincidir con `FIELDS` en proutils.py).
pub const FIELDS: [&str; 11] = [
    "formater_json_in",
    "formater_json_out",
    "formater_xml_in",
    "formater_xml_out",
    "xsl_xml_in",
    "xsl_xsl_in",
    "xsl_out",
    "xml2json_in",
    "xml2json_out",
    "base64_in",
    "base64_out",
];

pub const EXAMPLE_SCRIPT: &str = r#"# Ejemplo: XSLT -> XML a JSON -> Base64
# Campos disponibles: ver pu.FIELDS
import proutils as pu

xml = pu.get_field("xsl_xml_in")
xsl = pu.get_field("xsl_xsl_in")

resultado = pu.xslt(xml, xsl)                 # módulo XSL
pu.set_field("xsl_out", resultado)

js = pu.xml_to_json(resultado)                # módulo XML -> JSON
pu.set_field("xml2json_in", resultado)
pu.set_field("xml2json_out", js)

pu.set_field("base64_in", js)                 # módulo Base64
pu.set_field("base64_out", pu.b64_encode(js, charset="utf-8"))
print("Listo: %d caracteres de JSON" % len(js))
"#;

pub struct RunRequest {
    pub python: PathBuf,
    pub code: String,
    pub state: BTreeMap<String, String>,
    pub cli_exe: PathBuf,
    pub timeout: Duration,
}

pub enum RunEvent {
    Stdout(String),
    Stderr(String),
    Done {
        exit_code: Option<i32>,
        timed_out: bool,
        cancelled: bool,
        /// Campos modificados con `set_field` (vacío si el script falló).
        changes: BTreeMap<String, String>,
    },
}

fn temp_dir() -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!("proutils-{}-{}", std::process::id(), nanos))
}

fn pump<R: std::io::Read + Send + 'static>(r: R, tx: Sender<RunEvent>, err: bool) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut rd = BufReader::new(r);
        let mut buf = Vec::new();
        while let Ok(n) = rd.read_until(b'\n', &mut buf) {
            if n == 0 {
                break;
            }
            let line = String::from_utf8_lossy(&buf).trim_end_matches(['\r', '\n']).to_string();
            buf.clear();
            let _ = tx.send(if err { RunEvent::Stderr(line) } else { RunEvent::Stdout(line) });
        }
    })
}

fn run_inner(req: &RunRequest, dir: &Path, cancel: &AtomicBool, tx: &Sender<RunEvent>) -> Result<RunEvent, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("No se pudo crear la carpeta temporal: {e}"))?;
    let w = |name: &str, content: &str| std::fs::write(dir.join(name), content).map_err(|e| format!("{name}: {e}"));
    w("proutils.py", HELPER_PY)?;
    w("script.py", &req.code)?;
    let state: serde_json::Map<String, serde_json::Value> =
        req.state.iter().map(|(k, v)| (k.clone(), serde_json::Value::String(v.clone()))).collect();
    w("state.json", &serde_json::Value::Object(state).to_string())?;
    let out_path = dir.join("out.json");

    let mut child = command(&req.python)
        .args(["-X", "utf8", "-u", "script.py"])
        .current_dir(dir)
        .env("PROUTILS_CLI", &req.cli_exe)
        .env("PROUTILS_STATE", dir.join("state.json"))
        .env("PROUTILS_OUT", &out_path)
        .env("PYTHONIOENCODING", "utf-8")
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("No se pudo iniciar Python ({}): {e}", req.python.display()))?;

    let t1 = pump(child.stdout.take().unwrap(), tx.clone(), false);
    let t2 = pump(child.stderr.take().unwrap(), tx.clone(), true);

    let start = Instant::now();
    let (mut timed_out, mut cancelled) = (false, false);
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) => {}
            Err(e) => return Err(e.to_string()),
        }
        if cancel.load(Ordering::Relaxed) {
            cancelled = true;
        } else if start.elapsed() > req.timeout {
            timed_out = true;
        }
        if cancelled || timed_out {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(30));
    };
    let _ = t1.join();
    let _ = t2.join();

    let exit_code = status.and_then(|s| s.code());
    let mut changes = BTreeMap::new();
    if exit_code == Some(0) {
        if let Ok(text) = std::fs::read_to_string(&out_path) {
            if let Ok(serde_json::Value::Object(m)) = serde_json::from_str(&text) {
                for (k, v) in m {
                    if let (true, Some(s)) = (FIELDS.contains(&k.as_str()), v.as_str()) {
                        changes.insert(k, s.to_string());
                    }
                }
            }
        }
    }
    Ok(RunEvent::Done { exit_code, timed_out, cancelled, changes })
}

/// Ejecuta el script en un hilo; los eventos llegan por `tx` (el último es `Done`).
pub fn spawn(req: RunRequest, cancel: Arc<AtomicBool>, tx: Sender<RunEvent>) {
    std::thread::spawn(move || {
        let dir = temp_dir();
        let result = run_inner(&req, &dir, &cancel, &tx);
        let _ = std::fs::remove_dir_all(&dir);
        match result {
            Ok(done) => {
                let _ = tx.send(done);
            }
            Err(msg) => {
                let _ = tx.send(RunEvent::Stderr(msg));
                let _ = tx.send(RunEvent::Done {
                    exit_code: None,
                    timed_out: false,
                    cancelled: false,
                    changes: BTreeMap::new(),
                });
            }
        }
    });
}
