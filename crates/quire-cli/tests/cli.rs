use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

struct ScratchDir(PathBuf);

impl ScratchDir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("quire-cli-{name}-{}", std::process::id()));
        fs::create_dir(&dir).expect("create scratch directory");
        Self(dir)
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run(args: &[&str], input: &str, stdout: Stdio) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_quire-cli"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(stdout)
        .stderr(Stdio::piped())
        .spawn()
        .expect("start quire-cli");
    if !input.is_empty() {
        child
            .stdin
            .take()
            .expect("child stdin")
            .write_all(input.as_bytes())
            .expect("write the sheet");
    }
    child.wait_with_output().expect("read quire-cli output")
}

#[test]
fn stats_preserve_stdout_and_report_forward_reference_passes() {
    let sheet = "&2 + 1\n5\n";
    let json = concat!(
        "{\"lines\":[{\"n\":1,\"raw\":\"&2 + 1\",\"answer\":\"6\"},",
        "{\"n\":2,\"raw\":\"5\",\"answer\":\"5\"}]}\n"
    );
    for (args, expected) in [(&[][..], "&2 + 1  6\n5       5\n"), (&["--json"][..], json)] {
        let plain = run(args, sheet, Stdio::piped());
        assert!(plain.status.success());
        assert_eq!(plain.stdout, expected.as_bytes());
        assert!(plain.stderr.is_empty());

        let mut stats_args = args.to_vec();
        stats_args.push("--stats");
        let with_stats = run(&stats_args, sheet, Stdio::piped());
        assert!(with_stats.status.success());
        assert_eq!(with_stats.stdout, plain.stdout);
        assert_eq!(with_stats.stderr, b"quire-cli: 2 lines, 3 passes\n");
    }
}

#[test]
fn explicit_currency_requires_rates_even_when_prose_can_answer() {
    let cache = ScratchDir::new("ecb");
    let sheet = cache.0.join("currency.quire");
    fs::write(
        &sheet,
        concat!(
            "50 USD + 50 GBP\nprice = 50 USD\nprice\n50 USD -> EUR\n",
            "50 apples\n50 ABC\nthe cover costs 50 USD\n",
            "# Totals\n3\n89 USD @cash\nanswer\n6 @cash\ntotal @cash\ntotal\n",
        ),
    )
    .unwrap();
    let evaluate = || {
        let output = Command::new(env!("CARGO_BIN_EXE_quire-cli"))
            .arg("--json")
            .arg(&sheet)
            .env("XDG_CACHE_HOME", &cache.0)
            .output()
            .unwrap();
        assert!(output.status.success());
        assert!(output.stderr.is_empty());
        String::from_utf8(output.stdout).unwrap()
    };
    let offline = evaluate();
    for line in [
        r#""raw":"50 USD + 50 GBP""#,
        r#""raw":"price = 50 USD""#,
        r#""raw":"50 USD -> EUR""#,
    ] {
        assert!(
            offline.contains(&format!(
                r#"{line},"answer":"Could not load exchange rates from European Central Bank.","error":true"#
            )),
            "{offline}"
        );
    }
    assert!(offline.contains(r#""raw":"price"}"#), "{offline}");
    assert!(
        offline.contains(r#""raw":"50 apples","answer":"50"}"#),
        "{offline}"
    );
    assert!(
        offline.contains(r#""raw":"50 ABC","answer":"50"}"#),
        "{offline}"
    );
    assert!(
        offline.contains(r#""raw":"the cover costs 50 USD"}"#),
        "{offline}"
    );
    for line in [
        r#""raw":"answer","answer":"3"}"#,
        r#""raw":"total @cash","answer":"6"}"#,
        r#""raw":"total","answer":"12"}"#,
    ] {
        assert!(offline.contains(line), "{offline}");
    }

    let rate_dir = cache.0.join("quire");
    fs::create_dir(&rate_dir).unwrap();
    fs::write(
        rate_dir.join("ecb.xml"),
        r#"<gesmes:Envelope xmlns:gesmes="http://www.gesmes.org/xml/2002-08-01">
        <Cube><Cube time="2026-12-28">
        <Cube currency="USD" rate="1.25"/><Cube currency="GBP" rate="0.80"/>
        </Cube></Cube>
        </gesmes:Envelope>"#,
    )
    .unwrap();
    let seeded = evaluate();
    assert!(
        seeded.contains(r#""raw":"50 USD + 50 GBP","answer":"128.125 $"}"#),
        "{seeded}"
    );
    assert!(
        seeded.contains(r#""raw":"price","answer":"50 $"}"#),
        "{seeded}"
    );
    assert!(
        seeded.contains(r#""raw":"50 USD -> EUR","answer":"40 €"}"#),
        "{seeded}"
    );
}

#[cfg(unix)]
#[test]
fn accepts_non_utf8_filenames() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let scratch = ScratchDir::new("filename");
    for (name, end_of_options) in [
        (&b"sheet-\xff.quire"[..], false),
        (&b"-sheet-\xff.quire"[..], true),
    ] {
        let name = OsStr::from_bytes(name);
        fs::write(scratch.0.join(name), "2 + 2\n").expect("write sheet");
        let mut cli = Command::new(env!("CARGO_BIN_EXE_quire-cli"));
        cli.current_dir(&scratch.0)
            .env("XDG_CACHE_HOME", &scratch.0)
            .arg("--json");
        if end_of_options {
            cli.arg("--");
        }
        let output = cli.arg(name).output().expect("run quire-cli");
        assert!(output.status.success(), "{output:?}");
        assert_eq!(
            output.stdout,
            b"{\"lines\":[{\"n\":1,\"raw\":\"2 + 2\",\"answer\":\"4\"}]}\n"
        );
        assert!(output.stderr.is_empty(), "{output:?}");
    }
}

#[cfg(unix)]
#[test]
fn closed_stdout_is_a_quiet_success() {
    for args in [&[][..], &["--json", "--stats"][..], &["--help"][..]] {
        let (reader, writer) = std::io::pipe().expect("stdout pipe");
        drop(reader);
        let input = if args == ["--help"] { "" } else { "1 + 1\n" };
        let out = run(args, input, Stdio::from(writer));
        assert_eq!(out.status.code(), Some(0), "{args:?}: {out:?}");
        assert!(out.stderr.is_empty(), "{args:?}: {out:?}");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn other_stdout_errors_exit_with_a_diagnostic() {
    let full = std::fs::File::options()
        .write(true)
        .open("/dev/full")
        .expect("open a sink that refuses writes");
    let out = run(&["--help"], "", Stdio::from(full));
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(out.stderr.starts_with(b"quire-cli: stdout: "), "{out:?}");
}
