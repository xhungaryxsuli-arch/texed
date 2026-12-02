//! WGSL linter az engine saját WGSL-jéhez (include, struct a structban, group/binding szabályok).
//! Ugyanazt az elemzőt használja, mint az engine, így a szerkesztő pontosan azokat a hibákat mutatja,
//! amelyeket futásidőben is kapnál.
//!
//! ```text
//! wgslint [--format json|text] [--stdin-filename ÚTVONAL] [FÁJL...]
//! ```
//!
//! `--stdin-filename`: a forrást az stdin-ről olvassa (mentetlen szerkesztő-pufferhez), az include-ok
//! az itt megadott útvonalhoz képest oldódnak fel. Kilépési kód: 0 hibátlan, 1 hiba van, 2 használati hiba.

use f::engine::wgsl::analyze::{Diagnostic, Require, analyze};
use std::io::Read;
use std::process::ExitCode;

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn print_json(d: &Diagnostic) {
    let (col, len) = match d.column {
        Some((c, l)) => (c.to_string(), l.to_string()),
        None => ("null".to_owned(), "null".to_owned()),
    };
    println!(
        "{{\"file\":\"{}\",\"line\":{},\"col\":{},\"length\":{},\"severity\":\"{}\",\"message\":\"{}\"}}",
        json_escape(&d.file),
        d.line,
        col,
        len,
        d.severity.as_str(),
        json_escape(&d.message),
    );
}

fn print_text(d: &Diagnostic) {
    let col = d.column.map_or(1, |c| c.0);
    println!("{}:{}:{}: {}: {}", d.file, d.line, col, d.severity.as_str(), d.message);
}

fn main() -> ExitCode {
    let mut json = false;
    let mut stdin_name: Option<String> = None;
    let mut files = Vec::new();

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--format=json" => json = true,
            "--format=text" => json = false,
            "--format" => match args.next().as_deref() {
                Some("json") => json = true,
                Some("text") => json = false,
                _ => return usage(),
            },
            "--stdin-filename" => match args.next() {
                Some(name) => stdin_name = Some(name),
                None => return usage(),
            },
            "-h" | "--help" => return usage(),
            _ if arg.starts_with('-') => return usage(),
            _ => files.push(arg),
        }
    }

    let mut inputs: Vec<(String, String)> = Vec::new();
    if let Some(name) = stdin_name {
        let mut text = String::new();
        if let Err(e) = std::io::stdin().read_to_string(&mut text) {
            eprintln!("wgslint: stdin: {e}");
            return ExitCode::from(2);
        }
        inputs.push((name, text));
    }
    for path in files {
        match std::fs::read_to_string(&path) {
            Ok(text) => inputs.push((path, text)),
            Err(e) => {
                eprintln!("wgslint: {path}: {e}");
                return ExitCode::from(2);
            }
        }
    }
    if inputs.is_empty() {
        return usage();
    }

    let mut failed = false;
    for (name, text) in inputs {
        // Könyvtár-fájlok (pl. közös típusok) entry point nélkül is érvényesek.
        if let Err(diagnostics) = analyze(&name, &text, &mut |p| std::fs::read_to_string(p), Require::Nothing) {
            for d in &diagnostics.0 {
                failed |= d.severity == f::engine::wgsl::analyze::Severity::Error;
                if json {
                    print_json(d);
                } else {
                    print_text(d);
                }
            }
        }
    }
    if failed { ExitCode::from(1) } else { ExitCode::SUCCESS }
}

fn usage() -> ExitCode {
    eprintln!("használat: wgslint [--format json|text] [--stdin-filename ÚTVONAL] [FÁJL...]");
    ExitCode::from(2)
}
