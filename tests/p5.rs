use serde_json::Value;
use std::{fs, process::Command};

fn cli(args: &[&str], expected: i32) -> String {
    let config = tempfile::tempdir().unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_toolbench"))
        .args(args)
        .env("XDG_CONFIG_HOME", config.path())
        .env("AppData", config.path())
        .env("HOME", config.path())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(expected), "{args:?}: {out:?}");
    if expected != 0 {
        assert!(out.stdout.is_empty() && !out.stderr.is_empty());
    }
    String::from_utf8(out.stdout).unwrap()
}
fn report(args: &[&str]) -> Value {
    let mut args = args.to_vec();
    args.push("--json");
    let raw = cli(&args, 0);
    assert_eq!(raw.lines().count(), 1);
    serde_json::from_str(&raw).unwrap()
}
#[test]
fn commands_and_diagnostics() {
    assert_eq!(
        cli(&["--version"], 0).trim(),
        format!("toolbench {}", env!("CARGO_PKG_VERSION"))
    );
    let help = cli(&["--help"], 0);
    for flag in [
        "--port",
        "--inspect-pdf",
        "--json",
        "--clean-link",
        "--dry-run",
        "2 usage error",
    ] {
        assert!(help.contains(flag));
    }
    let spaces = report(&["--list-tools"]);
    assert!(spaces.as_array().unwrap().iter().any(|w| w["tools"]
        .as_array()
        .unwrap()
        .iter()
        .any(|t| t["id"] == "json-schema")));
    let diag = report(&["--doctor"]);
    assert_eq!(diag["os"], toolbench::platform::OS);
    assert!(diag["memory"]["total_bytes"].is_number());
    assert!(diag["tkinter"].is_boolean());
    let clean = report(&["--clean-now", "--dry-run"]);
    assert_eq!(clean["dry_run"], true);
    assert_eq!(clean["reclaimed_bytes"], 0);
    assert_eq!(clean["actions"][0], "runtime_gc (preview)");
}
#[test]
fn offline_links_and_bounded_pdf() {
    let args = [
        "--clean-link",
        "https://example.com/doc?utm_source=test&x=1#part",
    ];
    assert_eq!(cli(&args, 0).trim(), "https://example.com/doc?x=1#part");
    assert_eq!(report(&args)["removed_params"][0], "utm_source");
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("sample file.pdf");
    let args = ["--inspect-pdf", file.to_str().unwrap()];
    cli(&args, 1);
    fs::write(
        &file,
        b"%PDF-1.7\n% /Type /Page\n1 0 obj << /Type /Page >> endobj\n%%EOF",
    )
    .unwrap();
    assert_eq!(report(&args)["pages"], 1);
    assert!(cli(&args, 0).contains("PDF 1.7"));
    fs::write(&file, b"not a PDF").unwrap();
    cli(&args, 1);
    fs::File::create(&file)
        .unwrap()
        .set_len(toolbench::pdf::MAX_INSPECT as u64 + 1)
        .unwrap();
    cli(&args, 1);
    cli(&["--clean-link", "invalid"], 1);
}
#[test]
fn usage_errors() {
    cli(&["--json", "--list-tools", "--doctor"], 2);
    for flag in [
        "--invalid",
        "--clean-link",
        "--inspect-pdf",
        "--port=65536",
        "--json",
        "--mem-threshold=0",
        "--mem-interval=0",
    ] {
        cli(&[flag], 2);
    }
}
