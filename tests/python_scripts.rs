use proutils::pythons;
use proutils::scripts::{self, RunEvent, RunRequest};
use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;
use std::sync::{mpsc::channel, Arc};
use std::time::Duration;

fn run(code: &str, state: BTreeMap<String, String>, timeout: u64) -> (Vec<String>, Vec<String>, Option<i32>, bool, BTreeMap<String, String>) {
    let py = pythons::discover().into_iter().next().expect("no hay Python instalado");
    let (tx, rx) = channel();
    scripts::spawn(
        RunRequest {
            python: py.path,
            code: code.into(),
            state,
            cli_exe: env!("CARGO_BIN_EXE_proutils-cli").into(),
            timeout: Duration::from_secs(timeout),
        },
        Arc::new(AtomicBool::new(false)),
        tx,
    );
    let (mut out, mut err) = (vec![], vec![]);
    loop {
        match rx.recv().unwrap() {
            RunEvent::Stdout(l) => out.push(l),
            RunEvent::Stderr(l) => err.push(l),
            RunEvent::Done { exit_code, timed_out, changes, .. } => return (out, err, exit_code, timed_out, changes),
        }
    }
}

#[test]
fn discovers_python() {
    let found = pythons::discover();
    assert!(!found.is_empty());
    println!("{:#?}", found.iter().map(|p| &p.label).collect::<Vec<_>>());
}

#[test]
fn script_chains_xslt_xml2json_base64() {
    let mut st = BTreeMap::new();
    st.insert("xsl_xml_in".into(), "<r><item id=\"1\">ñandú</item><item id=\"2\">á é</item></r>".to_string());
    st.insert(
        "xsl_xsl_in".into(),
        r#"<xsl:stylesheet xmlns:xsl="http://www.w3.org/1999/XSL/Transform" version="1.0"><xsl:output method="xml" encoding="ISO-8859-1"/><xsl:template match="/"><lista><xsl:for-each select="//item"><fila id="{@id}"><xsl:value-of select="."/></fila></xsl:for-each></lista></xsl:template></xsl:stylesheet>"#.to_string(),
    );
    let (out, err, code, _, changes) = run(scripts::EXAMPLE_SCRIPT, st, 60);
    assert_eq!(code, Some(0), "stderr: {err:?}");
    assert!(out.iter().any(|l| l.starts_with("Listo")), "{out:?}");
    assert!(changes["xsl_out"].contains("ñandú"));
    assert!(changes["xml2json_out"].contains("\"fila\""), "{}", changes["xml2json_out"]);
    let dec = proutils::b64::decode(&changes["base64_out"], proutils::codec::Charset::Utf8, proutils::b64::Variant::Standard).unwrap();
    assert_eq!(dec, changes["xml2json_out"]);
}

#[test]
fn script_error_applies_no_changes_and_timeout_kills() {
    let (_, err, code, _, changes) = run("import proutils as pu\npu.set_field('base64_out','x')\nraise SystemExit(3)", BTreeMap::new(), 20);
    assert_eq!(code, Some(3), "{err:?}");
    assert!(changes.is_empty());
    let (_, err, code, _, _) = run("import proutils as pu\npu.xml_to_json('<a>')", BTreeMap::new(), 20);
    assert_ne!(code, Some(0));
    assert!(err.join("\n").contains("XML no válido"), "{err:?}");
    let (_, _, _, timed_out, _) = run("import time\ntime.sleep(30)", BTreeMap::new(), 1);
    assert!(timed_out);
}
