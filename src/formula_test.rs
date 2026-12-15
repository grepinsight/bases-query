use super::*;
use std::path::PathBuf;

fn note_in(folder: &str) -> Note {
    let mut metadata = HashMap::new();
    metadata.insert("status".to_string(), serde_yaml::Value::from("draft"));
    metadata.insert("priority".to_string(), serde_yaml::Value::from(3));
    metadata.insert("due date".to_string(), serde_yaml::Value::from("soon"));
    Note {
        path: PathBuf::from(format!("{folder}/Note.md")),
        name: "Note".to_string(),
        folder: folder.to_string(),
        ext: "md".to_string(),
        content: String::new(),
        metadata,
        tags: vec!["project".to_string(), "work/infra".to_string()],
        ctime: None,
        mtime: None,
    }
}

/// Evaluate one expression as the formula `f` and render it as a cell would.
fn eval(note: &Note, expr: &str) -> Option<String> {
    let mut sources = HashMap::new();
    sources.insert("f".to_string(), serde_yaml::Value::from(expr));
    let formulas = Formulas::compile(&sources);
    assert!(formulas.compiled.contains_key("f"), "did not parse: {expr}");
    formulas.property(note, "formula.f").map(|v| match v {
        PropertyValue::Bool(b) => b.to_string(),
        PropertyValue::Array(a) => a.join("|"),
        other => other.as_string().unwrap_or_default(),
    })
}

const WORK_FOLDER: &str =
    r#"if(file.folder == "work-vault", "/", file.folder.replace("work-vault/", ""))"#;

#[test]
fn the_work_folder_formula_shows_a_slash_for_the_vault_root() {
    assert_eq!(
        eval(&note_in("work-vault"), WORK_FOLDER).as_deref(),
        Some("/")
    );
}

#[test]
fn the_work_folder_formula_strips_the_vault_prefix_from_a_nested_folder() {
    assert_eq!(
        eval(&note_in("work-vault/Workspace Logs"), WORK_FOLDER).as_deref(),
        Some("Workspace Logs")
    );
    assert_eq!(
        eval(&note_in("work-vault/03-Resources/People"), WORK_FOLDER).as_deref(),
        Some("03-Resources/People")
    );
}

#[test]
fn if_without_an_else_is_blank_when_false() {
    assert_eq!(
        eval(&note_in("a"), r#"if(file.folder == "b", "yes")"#),
        None
    );
}

#[test]
fn only_the_branch_taken_is_evaluated() {
    // The else branch would fail (a list has no replace), but is never reached.
    assert_eq!(
        eval(&note_in("a"), r#"if(true, "ok", tags.replace("x", "y"))"#).as_deref(),
        Some("ok")
    );
}

#[test]
fn string_replace_replaces_every_occurrence() {
    assert_eq!(
        eval(&note_in("a/b/a"), r#"file.folder.replace("a", "z")"#).as_deref(),
        Some("z/b/z")
    );
}

#[test]
fn frontmatter_properties_resolve_bare_dotted_and_bracketed() {
    let note = note_in("a");
    assert_eq!(eval(&note, "status.upper()").as_deref(), Some("DRAFT"));
    assert_eq!(eval(&note, "note.status").as_deref(), Some("draft"));
    assert_eq!(eval(&note, r#"note["due date"]"#).as_deref(), Some("soon"));
}

#[test]
fn a_missing_property_stays_blank_through_method_chains() {
    assert_eq!(
        eval(&note_in("a"), r#"missing.replace("a", "b").upper()"#),
        None
    );
    assert_eq!(
        eval(&note_in("a"), "missing.isEmpty()").as_deref(),
        Some("true")
    );
}

#[test]
fn frontmatter_numbers_do_arithmetic_and_compare_numerically() {
    let note = note_in("a");
    assert_eq!(eval(&note, "priority * 2 + 1").as_deref(), Some("7"));
    assert_eq!(
        eval(&note, "priority > 2 && priority <= 3").as_deref(),
        Some("true")
    );
    assert_eq!(
        eval(&note, "(priority / 2).toFixed(1)").as_deref(),
        Some("1.5")
    );
}

#[test]
fn precedence_binds_multiplication_tighter_than_addition() {
    assert_eq!(eval(&note_in("a"), "1 + 2 * 3").as_deref(), Some("7"));
    assert_eq!(eval(&note_in("a"), "(1 + 2) * 3").as_deref(), Some("9"));
}

#[test]
fn plus_concatenates_when_either_side_is_a_string() {
    assert_eq!(
        eval(&note_in("a"), r#"file.name + " (" + priority + ")""#).as_deref(),
        Some("Note (3)")
    );
}

#[test]
fn file_methods_check_tags_and_folders() {
    let note = note_in("work-vault/Logs");
    assert_eq!(
        eval(&note, r##"file.hasTag("#project")"##).as_deref(),
        Some("true")
    );
    assert_eq!(
        eval(&note, r#"file.inFolder("work-vault")"#).as_deref(),
        Some("true")
    );
    assert_eq!(
        eval(&note, r#"file.inFolder("work")"#).as_deref(),
        Some("false")
    );
}

#[test]
fn lists_have_length_join_and_contains() {
    let note = note_in("a");
    assert_eq!(eval(&note, "tags.length").as_deref(), Some("2"));
    assert_eq!(
        eval(&note, r#"tags.join(" + ")"#).as_deref(),
        Some("project + work/infra")
    );
    assert_eq!(
        eval(&note, r#"tags.contains("project")"#).as_deref(),
        Some("true")
    );
    assert_eq!(eval(&note, "tags[1]").as_deref(), Some("work/infra"));
}

#[test]
fn split_returns_a_list() {
    assert_eq!(
        eval(&note_in("a/b"), r#"file.folder.split("/")"#).as_deref(),
        Some("a|b")
    );
}

#[test]
fn a_formula_can_use_another_formula() {
    let mut sources = HashMap::new();
    sources.insert(
        "base".to_string(),
        serde_yaml::Value::from("file.folder.upper()"),
    );
    sources.insert(
        "wrapped".to_string(),
        serde_yaml::Value::from(r#""[" + formula.base + "]""#),
    );
    let formulas = Formulas::compile(&sources);
    let value = formulas.property(&note_in("logs"), "formula.wrapped");
    assert_eq!(value.and_then(|v| v.as_string()).as_deref(), Some("[LOGS]"));
}

#[test]
fn a_formula_that_refers_to_itself_is_blank_rather_than_a_stack_overflow() {
    let mut sources = HashMap::new();
    sources.insert(
        "loop".to_string(),
        serde_yaml::Value::from("formula.loop + 1"),
    );
    let formulas = Formulas::compile(&sources);
    assert!(formulas.property(&note_in("a"), "formula.loop").is_none());
}

/// A typo must be reported when the base is read, not discovered as a column
/// that is mysteriously blank on every row.
#[test]
fn unknown_functions_methods_and_syntax_fail_to_parse() {
    for bad in [
        "nope(1)",
        "file.folder.shout()",
        "/regex/.matches(file.name)",
        "this.file.name",
        r#"file.folder == "#,
        "(1 + 2",
    ] {
        assert!(parse(bad).is_err(), "should not parse: {bad}");
    }
}

#[test]
fn a_broken_formula_leaves_only_its_own_column_blank() {
    let mut sources = HashMap::new();
    sources.insert("good".to_string(), serde_yaml::Value::from("file.name"));
    sources.insert(
        "bad".to_string(),
        serde_yaml::Value::from("file.name.shout()"),
    );
    let formulas = Formulas::compile(&sources);
    let note = note_in("a");
    assert!(formulas.property(&note, "formula.bad").is_none());
    assert_eq!(
        formulas
            .property(&note, "formula.good")
            .and_then(|v| v.as_string())
            .as_deref(),
        Some("Note")
    );
}

#[test]
fn non_formula_columns_still_read_the_note() {
    let formulas = Formulas::default();
    let value = formulas.property(&note_in("x"), "file.folder");
    assert_eq!(value.and_then(|v| v.as_string()).as_deref(), Some("x"));
}

#[test]
fn today_is_a_date_with_calendar_fields() {
    let year = Local::now().year().to_string();
    assert_eq!(
        eval(&note_in("a"), "today().year").as_deref(),
        Some(year.as_str())
    );
    assert_eq!(
        eval(&note_in("a"), "now() >= today()").as_deref(),
        Some("true")
    );
}
