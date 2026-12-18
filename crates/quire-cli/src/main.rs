//! `quire-cli`: a sheet in, its answers column out. The engine does
//! the work; this binary only routes a file (or stdin) and picks the
//! output shape.

use std::io::{self, ErrorKind, Read, Write};
use std::path::PathBuf;

const USAGE: &str = "usage: quire-cli [--json] [--stats] [--version] [file]\n \
reads a .quire sheet (or any text file; `-` or no file means stdin)\n \
and prints it with its answers column - plain text, or JSON with\n \
--json (`\"error\":true` marks failed lines). --stats reports the\n \
fixed-point pass count on stderr.\n";

fn main() {
    let mut json = false;
    let mut stats = false;
    let mut end_of_opts = false;
    let mut file: Option<String> = None;
    for arg in std::env::args().skip(1) {
        if end_of_opts {
            take_file(&mut file, arg);
            continue;
        }
        match arg.as_str() {
            "--json" => json = true,
            "--stats" => stats = true,
            "-h" | "--help" => {
                write_stdout(USAGE);
                return;
            }
            "-V" | "--version" => {
                write_stdout(&format!("quire-cli {}\n", env!("CARGO_PKG_VERSION")));
                return;
            }
            "--" => end_of_opts = true,
            _ if arg.starts_with('-') && arg != "-" => {
                eprintln!("quire-cli: unknown argument {arg}\n{USAGE}");
                std::process::exit(2);
            }
            _ => take_file(&mut file, arg),
        }
    }
    seed_rates_from_cache();
    let text = match file.as_deref() {
        None | Some("-") => {
            let mut buf = String::new();
            if let Err(e) = io::stdin().read_to_string(&mut buf) {
                if e.kind() == ErrorKind::InvalidData {
                    eprintln!("quire-cli: stdin is not valid UTF-8");
                } else {
                    eprintln!("quire-cli: stdin: {e}");
                }
                std::process::exit(2);
            }
            buf
        }
        Some(path) => std::fs::read_to_string(path).unwrap_or_else(|e| {
            eprintln!("quire-cli: {path}: {e}");
            std::process::exit(2);
        }),
    };
    let (out, stats) = if stats {
        let (out, stats) = quire_cli::render_with_stats(&text, json);
        (out, Some(stats))
    } else if json {
        (quire_cli::render_json(&text), None)
    } else {
        (quire_cli::render_column(&text), None)
    };
    if !write_stdout(&out) {
        return;
    }
    if let Some(s) = stats {
        eprintln!(
            "quire-cli: {} lines, {} passes{}",
            s.lines,
            s.passes,
            if s.capped { " (CAP HIT)" } else { "" }
        );
    }
}

fn take_file(file: &mut Option<String>, arg: String) {
    if file.is_none() {
        *file = Some(arg);
    } else {
        eprintln!("quire-cli: unexpected argument {arg}");
        std::process::exit(2);
    }
}

/// Offline currency parity with the GUI: seed the engine from the
/// same cache the app maintains, never the network (spec.md
/// "Currency"). The body passes the same shape checks the GUI's
/// fetch applies, so a poisoned cache seeds nothing.
fn seed_rates_from_cache() {
    let cache = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .map(|dir| dir.join("quire/ecb.xml"));
    if let Some(path) = cache
        && let Ok(xml) = std::fs::read_to_string(&path)
        && xml.contains("<gesmes:Envelope")
        && xml.contains("<Cube")
        && xml.contains("currency=")
        && xml.contains("rate=")
    {
        quire_eval::set_exchange_rates(&xml);
    }
}

/// Return false when a reader closed its pipe early.
fn write_stdout(text: &str) -> bool {
    let mut stdout = io::stdout().lock();
    match stdout
        .write_all(text.as_bytes())
        .and_then(|()| stdout.flush())
    {
        Ok(()) => true,
        Err(err) if err.kind() == ErrorKind::BrokenPipe => false,
        Err(err) => {
            eprintln!("quire-cli: stdout: {err}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::take_file;

    #[test]
    fn take_file_takes_the_first_and_rejects_the_rest() {
        let mut file = None;
        take_file(&mut file, "sheet.quire".to_string());
        assert_eq!(file.as_deref(), Some("sheet.quire"));
        // a second file exits: one sheet per run
        let result = std::panic::catch_unwind(|| {
            let mut file = Some("first".to_string());
            take_file(&mut file, "second".to_string());
        });
        assert!(result.is_err(), "a second file must exit the process");
    }
}
