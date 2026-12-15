use crate::formula::Formulas;
use crate::models::{Note, PropertyValue, SortDirection, View};
use anyhow::Result;
use serde_json::json;

#[derive(Debug, Clone)]
pub enum OutputFormat {
    Table,
    Json,
    List,
    /// The table's rows as tab-separated values: what a pipe gets instead of table art.
    Tsv,
}

/// Render `notes` in `view`'s column order. `formulas` supplies the values of
/// `formula.<name>` columns, for sorting and display alike.
pub fn format_output(
    notes: &[Note],
    view: &View,
    formulas: &Formulas,
    format: OutputFormat,
) -> Result<String> {
    let mut sorted_notes = notes.to_vec();

    // Apply sorting
    for sort in view.sort.iter().rev() {
        let property = sort.property.clone();
        let direction = sort.direction.clone();

        sorted_notes.sort_by(|a, b| {
            let a_val = formulas.property(a, &property);
            let b_val = formulas.property(b, &property);

            let cmp = match (a_val, b_val) {
                (Some(av), Some(bv)) => {
                    let a_str = format!("{:?}", av);
                    let b_str = format!("{:?}", bv);
                    a_str.cmp(&b_str)
                }
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            };

            match direction {
                SortDirection::ASC => cmp,
                SortDirection::DESC => cmp.reverse(),
            }
        });
    }

    match format {
        OutputFormat::Table => format_table(&sorted_notes, view, formulas),
        OutputFormat::Json => format_json(&sorted_notes, view, formulas),
        OutputFormat::List => format_list(&sorted_notes),
        OutputFormat::Tsv => Ok(format_tsv(&sorted_notes, view, formulas)),
    }
}

fn format_table(notes: &[Note], view: &View, formulas: &Formulas) -> Result<String> {
    if notes.is_empty() {
        return Ok("No notes found.".to_string());
    }
    let rows = table_rows(notes, view, formulas);
    // Format as simple text table
    let mut output = String::new();

    // Calculate column widths
    let num_cols = rows[0].len();
    let mut col_widths = vec![0; num_cols];

    for row in &rows {
        for (i, cell) in row.iter().enumerate() {
            col_widths[i] = col_widths[i].max(cell.len());
        }
    }

    // Print header
    let header: Vec<String> = rows[0]
        .iter()
        .enumerate()
        .map(|(i, cell)| format!("{:width$}", cell, width = col_widths[i]))
        .collect();
    output.push_str(&header.join(" | "));
    output.push('\n');

    // Print separator
    let separator: Vec<String> = col_widths.iter().map(|&w| "-".repeat(w)).collect();
    output.push_str(&separator.join("-+-"));
    output.push('\n');

    // Print data rows
    for row in rows.iter().skip(1) {
        let formatted_row: Vec<String> = row
            .iter()
            .enumerate()
            .map(|(i, cell)| format!("{:width$}", cell, width = col_widths[i]))
            .collect();
        output.push_str(&formatted_row.join(" | "));
        output.push('\n');
    }

    Ok(output)
}

fn format_json(notes: &[Note], view: &View, formulas: &Formulas) -> Result<String> {
    let mut columns = if view.order.is_empty() {
        vec!["file.name".to_string(), "tags".to_string()]
    } else {
        view.order.clone()
    };

    // `file.path` is the only column a consumer can navigate by, and a view is
    // free never to declare it. Guarantee it rather than making every caller
    // pair this output against `-f list` and hope the row order matches.
    if !columns.iter().any(|c| c == "file.path") {
        columns.insert(0, "file.path".to_string());
    }

    let json_notes: Vec<serde_json::Value> = notes
        .iter()
        .map(|note| {
            let mut obj = serde_json::Map::new();
            for col in &columns {
                let value = match formulas.property(note, col) {
                    Some(prop) => match prop {
                        crate::models::PropertyValue::String(s) => json!(s),
                        crate::models::PropertyValue::Array(arr) => json!(arr),
                        crate::models::PropertyValue::Bool(b) => json!(b),
                        crate::models::PropertyValue::Time(_) => {
                            json!(prop.as_string().unwrap_or_default())
                        }
                    },
                    None => json!(null),
                };
                obj.insert(col.clone(), value);
            }
            json!(obj)
        })
        .collect();

    Ok(serde_json::to_string_pretty(&json_notes)?)
}

/// Header row, then one row of display strings per note, for the view's columns.
fn table_rows(notes: &[Note], view: &View, formulas: &Formulas) -> Vec<Vec<String>> {
    let columns = if view.order.is_empty() {
        vec!["file.name".to_string(), "tags".to_string()]
    } else {
        view.order.clone()
    };
    let mut rows = vec![columns.clone()];
    for note in notes {
        rows.push(
            columns
                .iter()
                .map(|col| cell(formulas.property(note, col)))
                .collect(),
        );
    }
    rows
}

fn cell(value: Option<PropertyValue>) -> String {
    match value {
        Some(PropertyValue::String(s)) => s,
        Some(PropertyValue::Array(arr)) => arr.join(", "),
        Some(PropertyValue::Bool(b)) => b.to_string(),
        Some(prop @ PropertyValue::Time(_)) => prop.as_string().unwrap_or_default(),
        None => String::new(),
    }
}

fn format_tsv(notes: &[Note], view: &View, formulas: &Formulas) -> String {
    let clean = |c: &String| c.replace(['\t', '\n', '\r'], " ");
    table_rows(notes, view, formulas)
        .iter()
        .map(|row| row.iter().map(clean).collect::<Vec<_>>().join("\t") + "\n")
        .collect()
}

fn format_list(notes: &[Note]) -> Result<String> {
    let mut output = String::new();
    for note in notes {
        output.push_str(&format!("{}\n", note.path.display()));
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{Note, View};
    use std::collections::HashMap;
    use std::path::PathBuf;

    fn note_at(path: &str, name: &str) -> Note {
        Note {
            path: PathBuf::from(path),
            name: name.to_string(),
            folder: "01-Projects".to_string(),
            ext: "md".to_string(),
            content: String::new(),
            metadata: HashMap::new(),
            tags: vec![],
            ctime: None,
            mtime: None,
        }
    }

    fn view_with(order: Vec<&str>) -> View {
        View {
            view_type: "table".to_string(),
            name: "Test".to_string(),
            order: order.into_iter().map(String::from).collect(),
            sort: vec![],
            filters: None,
        }
    }

    fn parse(json: &str) -> Vec<serde_json::Value> {
        serde_json::from_str(json).unwrap()
    }

    /// The plugin navigates by `file.path`, so it must be present even when the
    /// base's view never asked for it. Only 10 of the vault's first 50 bases do.
    #[test]
    fn tsv_is_a_tab_separated_header_then_one_row_per_note() {
        let notes = vec![note_at("a/One.md", "One"), note_at("b/Two.md", "Two")];
        let out = format_output(
            &notes,
            &view_with(vec!["file.name", "file.folder"]),
            &Formulas::default(),
            OutputFormat::Tsv,
        )
        .unwrap();
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines[0], "file.name\tfile.folder");
        assert_eq!(lines.len(), 3);
        assert!(
            !out.contains(" | ") && !out.contains("-+-"),
            "no table art in plain output: {out}"
        );
    }

    /// A tab or newline inside a value would split one note across columns or rows.
    #[test]
    fn tsv_cells_never_contain_a_tab_or_newline() {
        let mut note = note_at("a/One.md", "One\tTwo\nThree");
        note.folder = "x".into();
        let out = format_output(
            &[note],
            &view_with(vec!["file.name"]),
            &Formulas::default(),
            OutputFormat::Tsv,
        )
        .unwrap();
        assert_eq!(out.lines().nth(1).unwrap(), "One Two Three");
    }

    #[test]
    fn tsv_of_no_notes_is_just_the_header() {
        let out = format_output(
            &[],
            &view_with(vec!["file.name"]),
            &Formulas::default(),
            OutputFormat::Tsv,
        )
        .unwrap();
        assert_eq!(out, "file.name\n");
    }

    #[test]
    fn json_always_includes_file_path() {
        let notes = vec![note_at("/vault/01-Projects/a.md", "a")];
        let view = view_with(vec!["file.name", "status"]);

        let rows = parse(&format_json(&notes, &view, &Formulas::default()).unwrap());

        assert_eq!(rows[0]["file.path"], "/vault/01-Projects/a.md");
        assert_eq!(rows[0]["file.name"], "a");
    }

    #[test]
    fn json_does_not_duplicate_a_declared_file_path() {
        let notes = vec![note_at("/vault/01-Projects/a.md", "a")];
        let view = view_with(vec!["file.path", "file.name"]);

        let json = format_json(&notes, &view, &Formulas::default()).unwrap();
        let rows = parse(&json);

        assert_eq!(rows[0]["file.path"], "/vault/01-Projects/a.md");
        assert_eq!(rows[0].as_object().unwrap().len(), 2);
    }

    /// An empty `order` falls back to a default column set; the path guarantee
    /// has to survive that branch too.
    #[test]
    fn json_includes_file_path_when_view_declares_no_columns() {
        let notes = vec![note_at("/vault/01-Projects/a.md", "a")];
        let view = view_with(vec![]);

        let rows = parse(&format_json(&notes, &view, &Formulas::default()).unwrap());

        assert_eq!(rows[0]["file.path"], "/vault/01-Projects/a.md");
    }

    #[test]
    fn json_includes_file_path_for_every_row() {
        let notes = vec![
            note_at("/vault/a.md", "a"),
            note_at("/vault/Focus Sessions.md", "Focus Sessions"),
        ];
        let view = view_with(vec!["file.name"]);

        let rows = parse(&format_json(&notes, &view, &Formulas::default()).unwrap());

        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1]["file.path"], "/vault/Focus Sessions.md");
    }
}
