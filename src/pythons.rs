//! Búsqueda de intérpretes de Python instalados en el equipo.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PythonInfo {
    pub path: PathBuf,
    /// Texto legible, p. ej. "Python 3.14.7 (64-bit) — C:\...\python.exe".
    pub label: String,
}

pub fn command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut c = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

fn run_text(mut cmd: Command) -> Option<String> {
    let out = cmd.stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// El "python.exe" de WindowsApps suele ser un alias que abre la Microsoft Store.
fn is_store_stub(p: &Path) -> bool {
    let s = p.to_string_lossy().to_ascii_lowercase();
    s.contains("\\microsoft\\windowsapps\\")
}

fn candidates() -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = Vec::new();

    // 1. Python Launcher de Windows: `py -0p` (líneas "-V:3.14 * C:\...\python.exe").
    if let Some(t) = run_text({
        let mut c = command("py");
        c.arg("-0p");
        c
    }) {
        for line in t.lines() {
            let lower = line.to_ascii_lowercase();
            if let (Some(d), Some(e)) = (line.find(":\\"), lower.find(".exe")) {
                if d >= 1 && e + 4 > d {
                    found.push(PathBuf::from(&line[d - 1..e + 4]));
                }
            }
        }
    }

    // 2. Registro (PEP 514), usuario y máquina.
    for root in ["HKCU", "HKLM"] {
        for view in ["/reg:64", "/reg:32"] {
            let mut c = command("reg");
            c.args(["query", &format!("{root}\\Software\\Python\\PythonCore"), "/s", "/v", "ExecutablePath", view]);
            if let Some(t) = run_text(c) {
                for line in t.lines() {
                    if let Some(i) = line.find("REG_SZ") {
                        found.push(PathBuf::from(line[i + 6..].trim()));
                    }
                }
            }
        }
    }

    // 3. PATH.
    for name in ["python", "python3"] {
        let mut c = command("where");
        c.arg(name);
        if let Some(t) = run_text(c) {
            found.extend(t.lines().map(|l| PathBuf::from(l.trim())).filter(|p| !p.as_os_str().is_empty()));
        }
    }
    found
}

fn describe(path: &Path) -> Option<String> {
    let mut c = command(path);
    c.args(["-c", "import sys,platform;print(sys.version.split()[0], platform.machine())"]);
    let t = run_text(c)?;
    let mut it = t.split_whitespace();
    let ver = it.next()?;
    let arch = it.next().unwrap_or("");
    Some(format!("Python {ver} ({arch}) — {}", path.display()))
}

/// Descubre intérpretes válidos (sin duplicados ni alias de la Store).
pub fn discover() -> Vec<PythonInfo> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for p in candidates() {
        if !p.is_file() || is_store_stub(&p) {
            continue;
        }
        let key = p.to_string_lossy().to_ascii_lowercase();
        if !seen.insert(key) {
            continue;
        }
        if let Some(label) = describe(&p) {
            out.push(PythonInfo { path: p, label });
        }
    }
    out
}

/// Valida un intérprete elegido manualmente.
pub fn inspect(path: &Path) -> Result<PythonInfo, String> {
    describe(path)
        .map(|label| PythonInfo { path: path.to_path_buf(), label })
        .ok_or_else(|| format!("{} no es un intérprete de Python válido", path.display()))
}
