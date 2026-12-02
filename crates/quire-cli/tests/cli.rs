use std::io::Write;
use std::process::{Command, Output, Stdio};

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
