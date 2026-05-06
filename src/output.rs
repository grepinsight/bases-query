use crate::models::{Note, SortDirection, View};
use anyhow::Result;
use serde_json::json;

#[derive(Debug, Clone)]
pub enum OutputFormat {
    Table,
    Json,
    List,
}

pub fn format_output(notes: &[Note], view: &View, format: OutputFormat) -> Result<String> {
    let mut sorted_notes = notes.to_vec();

    // Apply sorting
    for sort in view.sort.iter().rev() {
        let property = sort.property.clone();
        let direction = sort.direction.clone();

        sorted_notes.sort_by(|a, b| {
            let a_val = a.get_property(&property);
            let b_val = b.get_property(&property);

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
        OutputFormat::Table => format_table(&sorted_notes, view),
        OutputFormat::Json => format_json(&sorted_notes, view),
        OutputFormat::List => format_list(&sorted_notes),
    }
}

fn format_table(notes: &[Note], view: &View) -> Result<String> {
    if notes.is_empty() {
        return Ok("No notes found.".to_string());
    }

    // Determine columns to show
    let columns = if view.order.is_empty() {
        vec!["file.name".to_string(), "tags".to_string()]
    } else {
        view.order.clone()
    };

    // Build table data
    let mut rows: Vec<Vec<String>> = Vec::new();

    // Header row
    rows.push(columns.iter().map(|c| c.to_string()).collect());

    // Data rows
    for note in notes {
        let mut row = Vec::new();
        for col in &columns {
            let value = match note.get_property(col) {
                Some(prop) => match prop {
                    crate::models::PropertyValue::String(s) => s,
                    crate::models::PropertyValue::Array(arr) => arr.join(", "),
                    crate::models::PropertyValue::Bool(b) => b.to_string(),
                    crate::models::PropertyValue::Time(_) => {
                        prop.as_string().unwrap_or_default()
                    }
                },
                None => String::new(),
            };
            row.push(value);
        }
        rows.push(row);
    }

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
    let separator: Vec<String> = col_widths
        .iter()
        .map(|&w| "-".repeat(w))
        .collect();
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

fn format_json(notes: &[Note], view: &View) -> Result<String> {
    let columns = if view.order.is_empty() {
        vec!["file.name".to_string(), "tags".to_string()]
    } else {
        view.order.clone()
    };

    let json_notes: Vec<serde_json::Value> = notes
        .iter()
        .map(|note| {
            let mut obj = serde_json::Map::new();
            for col in &columns {
                let value = match note.get_property(col) {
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

fn format_list(notes: &[Note]) -> Result<String> {
    let mut output = String::new();
    for note in notes {
        output.push_str(&format!("{}\n", note.path.display()));
    }
    Ok(output)
}