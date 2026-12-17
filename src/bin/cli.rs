use std::io::{Read, Write};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut raw = Vec::new();
    if !matches!(args.first().map(String::as_str), Some("charsets" | "help" | "--help" | "-h") | None) {
        let _ = std::io::stdin().read_to_end(&mut raw);
    }
    let input = String::from_utf8_lossy(&raw);
    let input = input.trim_start_matches('\u{FEFF}');
    match proutils::cli::run(&args, input) {
        Ok(out) => {
            let _ = std::io::stdout().write_all(out.as_bytes());
        }
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}
