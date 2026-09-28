//! End-to-end: run the built binary against a throwaway vault.
use std::fs;
use std::process::Command;

fn vault() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("Alpha.md"),
        "---\ntags:\n  - magic\n---\nThe NFC tag.\n",
    )
    .unwrap();
    fs::write(
        dir.path().join("Beta.md"),
        "---\ntags:\n  - other\n---\nNothing here.\n",
    )
    .unwrap();
    dir
}

fn run(dir: &tempfile::TempDir, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_bases-query"))
        .arg("--vault")
        .arg(dir.path())
        .args(args)
        .env_remove("LOG_LEVEL")
        .env_remove("NO_COLOR")
        .output()
        .unwrap()
}

/// Logs go to stderr at any verbosity, so a pipe gets data only.
#[test]
fn stdout_holds_only_data_at_debug_verbosity() {
    let dir = vault();
    let out = run(
        &dir,
        &[
            "--where",
            r#"file.content.contains("NFC")"#,
            "-f",
            "list",
            "--verbose",
            "--verbose",
        ],
    );
    assert!(out.status.success());
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert_eq!(
        stdout.lines().count(),
        1,
        "one matching path, nothing else: {stdout}"
    );
    assert!(stdout.trim_end().ends_with("Alpha.md"));
    assert!(
        String::from_utf8(out.stderr).unwrap().contains("done"),
        "logs belong on stderr"
    );
}

#[test]
fn a_piped_table_is_tsv() {
    let dir = vault();
    let out = run(&dir, &["--where", r#"file.hasTag("magic")"#]);
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert_eq!(
        stdout.lines().next().unwrap(),
        "file.name\tfile.folder\ttags"
    );
    assert!(!stdout.contains(" | "));
}

#[test]
fn json_flag_emits_json() {
    let dir = vault();
    let out = run(&dir, &["--where", r#"file.hasTag("magic")"#, "--json"]);
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(rows.len(), 1);
}
