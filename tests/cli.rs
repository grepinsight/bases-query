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

/// Notes at the work vault's root, one and two folders down, plus two the
/// base's filters exclude, for `fixtures/work-folder.base`.
fn work_vault() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for (rel, body) in [
        ("work-vault/Board.md", "# Board\n"),
        ("work-vault/Workspace Logs/Log - alpha.md", "# alpha\n"),
        ("work-vault/03-Resources/People/Dana.md", "# Dana\n"),
        ("work-vault/TODO.md", "# excluded by name\n"),
        ("Personal/Diary.md", "# excluded by folder\n"),
    ] {
        let path = dir.path().join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    }
    dir
}

fn work_folder_base() -> String {
    concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/work-folder.base"
    )
    .to_string()
}

/// The formula column used to render blank: no formula was ever evaluated.
#[test]
fn a_formula_column_renders_in_the_table() {
    let dir = work_vault();
    let out = run(&dir, &[&work_folder_base(), "--no-plain"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8(out.stdout).unwrap();
    let rows: Vec<Vec<&str>> = stdout
        .lines()
        .skip(2) // header and separator
        .map(|line| line.split(" | ").map(str::trim).collect())
        .collect();
    assert_eq!(
        rows,
        vec![
            vec!["Board", "/"],
            vec!["Dana", "03-Resources/People"],
            vec!["Log - alpha", "Workspace Logs"],
        ],
        "sorted by the formula column, then name:\n{stdout}"
    );
}

#[test]
fn a_formula_column_renders_in_json() {
    let dir = work_vault();
    let out = run(&dir, &[&work_folder_base(), "--json"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).unwrap();
    let pairs: Vec<(&str, &str)> = rows
        .iter()
        .map(|r| {
            (
                r["file.name"].as_str().unwrap(),
                r["formula.workFolder"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        pairs,
        vec![
            ("Board", "/"),
            ("Dana", "03-Resources/People"),
            ("Log - alpha", "Workspace Logs"),
        ]
    );
    assert!(
        rows.iter().all(|r| r["file.path"].is_string()),
        "file.path is still guaranteed"
    );
}
