mod evaluator;
mod filter_parser;
mod models;
mod output;
mod parser;
mod scanner;
mod tui;
mod views;

use anyhow::{Context, Result};
use clap::Parser as ClapParser;
use output::OutputFormat;
use std::path::PathBuf;

#[derive(ClapParser, Debug)]
#[command(author, version, about, long_about = None)]
struct Args {
    /// Path to the .base file (omit when using --list-views)
    base_file: Option<PathBuf>,

    /// View name to display (default: first view)
    #[arg(short, long)]
    view: Option<String>,

    /// Output format: table, json, list
    #[arg(short, long, default_value = "table")]
    format: String,

    /// Output file (default: stdout)
    #[arg(short, long)]
    output: Option<PathBuf>,

    /// Vault root path (default: $OBSIDIAN_VAULT or current directory)
    #[arg(long, env)]
    vault: Option<PathBuf>,

    /// Interactive mode with vim keybindings
    #[arg(short, long)]
    interactive: bool,

    /// List every base/view pair in the vault as JSON, then exit
    #[arg(long)]
    list_views: bool,
}

/// What the invocation asked for. Resolved before any I/O so a contradictory
/// command line fails immediately rather than after a vault walk.
#[derive(Debug, PartialEq)]
enum Mode {
    ListViews,
    Query(PathBuf),
}

fn resolve_mode(list_views: bool, base_file: Option<PathBuf>) -> Result<Mode> {
    match (list_views, base_file) {
        (true, Some(_)) => anyhow::bail!(
            "--list-views enumerates the whole vault and takes no base file.\n\
             Drop the argument to list every view, or drop --list-views to query that base."
        ),
        (true, None) => Ok(Mode::ListViews),
        (false, Some(path)) => Ok(Mode::Query(path)),
        (false, None) => anyhow::bail!(
            "No base file given.\n\
             Pass a .base file to query one, or --list-views to list every view in the vault."
        ),
    }
}

fn main() -> Result<()> {
    let args = Args::parse();

    let mode = resolve_mode(args.list_views, args.base_file)?;

    // Determine vault path: --vault flag, then $VAULT env var, then $OBSIDIAN_VAULT_PATH, then current dir
    let vault_path = args.vault.or_else(|| {
        std::env::var("OBSIDIAN_VAULT_PATH")
            .ok()
            .map(PathBuf::from)
    }).unwrap_or_else(|| std::env::current_dir().expect("Failed to get current directory"));

    let base_file = match mode {
        Mode::ListViews => {
            let views = views::list_views(&vault_path)
                .context("Failed to enumerate views")?;
            println!("{}", serde_json::to_string_pretty(&views)?);
            return Ok(());
        }
        Mode::Query(path) => path,
    };

    // Parse the base file
    let base = parser::parse_base_file(&base_file)
        .context("Failed to parse base file")?;

    // Scan the vault for notes
    let all_notes = scanner::scan_vault_with(&vault_path, args.interactive)
        .context("Failed to scan vault")?;

    // Apply base-level filters
    let base_filter = filter_parser::parse_filter_group(&base.filters)
        .context("Failed to parse base filters")?;

    let filtered_notes: Vec<_> = all_notes
        .iter()
        .filter(|note| evaluator::evaluate_filter(note, &base_filter))
        .cloned()
        .collect();

    // Select the view
    let view = if let Some(view_name) = &args.view {
        base.views
            .iter()
            .find(|v| &v.name == view_name)
            .context(format!("View '{}' not found", view_name))?
    } else {
        base.views
            .first()
            .context("No views defined in base file")?
    };

    // Apply view-specific filters
    let view_notes = if let Some(view_filters) = &view.filters {
        let view_filter = filter_parser::parse_filter_group(view_filters)
            .context("Failed to parse view filters")?;

        filtered_notes
            .iter()
            .filter(|note| evaluator::evaluate_filter(note, &view_filter))
            .cloned()
            .collect()
    } else {
        filtered_notes
    };

    // Interactive mode
    if args.interactive {
        return tui::run_interactive(view_notes);
    }

    // Format output
    let format = match args.format.to_lowercase().as_str() {
        "table" => OutputFormat::Table,
        "json" => OutputFormat::Json,
        "list" => OutputFormat::List,
        _ => {
            eprintln!("Unknown format '{}', using table", args.format);
            OutputFormat::Table
        }
    };

    let output = output::format_output(&view_notes, view, format)
        .context("Failed to format output")?;

    // Write output
    if let Some(output_path) = args.output {
        std::fs::write(&output_path, output)
            .context(format!("Failed to write to {}", output_path.display()))?;
        println!("Output written to {}", output_path.display());
    } else {
        print!("{}", output);
    }

    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_views_without_a_base_file_lists_views() {
        assert_eq!(resolve_mode(true, None).unwrap(), Mode::ListViews);
    }

    #[test]
    fn a_base_file_alone_queries_it() {
        let path = PathBuf::from("Projects.base");
        assert_eq!(resolve_mode(false, Some(path.clone())).unwrap(), Mode::Query(path));
    }

    /// Silently ignoring one of two contradictory arguments is how a caller ends
    /// up believing it queried a base when it listed the vault.
    #[test]
    fn list_views_with_a_base_file_is_rejected() {
        let err = resolve_mode(true, Some(PathBuf::from("Projects.base"))).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("--list-views"), "message should name the flag: {msg}");
        assert!(msg.contains("takes no base file"), "message should say why: {msg}");
    }

    #[test]
    fn neither_argument_explains_both_options() {
        let err = resolve_mode(false, None).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains(".base file"), "message should name the argument: {msg}");
        assert!(msg.contains("--list-views"), "message should offer the alternative: {msg}");
    }
}
