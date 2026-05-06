mod evaluator;
mod filter_parser;
mod models;
mod output;
mod parser;
mod scanner;
mod tui;

use anyhow::{Context, Result};
use clap::Parser as ClapParser;
use output::OutputFormat;
use std::path::PathBuf;

#[derive(ClapParser, Debug)]
#[command(author, version, about, long_about = None)]
struct Args {
    /// Path to the .base file
    base_file: PathBuf,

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
}

fn main() -> Result<()> {
    let args = Args::parse();

    // Determine vault path: --vault flag, then $VAULT env var, then $OBSIDIAN_VAULT_PATH, then current dir
    let vault_path = args.vault.or_else(|| {
        std::env::var("OBSIDIAN_VAULT_PATH")
            .ok()
            .map(PathBuf::from)
    }).unwrap_or_else(|| std::env::current_dir().expect("Failed to get current directory"));

    // Parse the base file
    let base = parser::parse_base_file(&args.base_file)
        .context("Failed to parse base file")?;

    // Scan the vault for notes
    let all_notes = scanner::scan_vault(&vault_path)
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