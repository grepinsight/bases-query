mod evaluator;
mod filter_parser;
mod formula;
mod models;
mod output;
mod parser;
mod scanner;
mod tui;
mod views;

use anyhow::{Context, Result};
use clap::Parser as ClapParser;
use models::{Filter, Sort, SortDirection, View};
use output::OutputFormat;
use std::io::IsTerminal;
use std::path::PathBuf;
use std::time::Instant;
use tracing::{debug, info};

#[derive(ClapParser, Debug)]
#[command(author, version, about, long_about = None)]
struct Args {
    /// Path to the .base file (omit to filter the whole vault with --where/--any)
    base_file: Option<PathBuf>,

    /// View name to display (default: first view)
    #[arg(short, long)]
    view: Option<String>,

    /// Output format: table, json, list [default: table]
    #[arg(short, long)]
    format: Option<String>,

    /// Same as -f json
    #[arg(long)]
    json: bool,

    /// Plain tab-separated output instead of a table (default: when stdout is not a terminal, or NO_COLOR is set)
    #[arg(long, overrides_with = "no_plain")]
    plain: bool,

    /// Draw the table even when piped
    #[arg(long, overrides_with = "plain")]
    no_plain: bool,

    /// More diagnostics on stderr: --verbose for info, twice for debug. LOG_LEVEL overrides.
    #[arg(long, action = clap::ArgAction::Count)]
    verbose: u8,

    /// Errors only on stderr
    #[arg(short, long)]
    quiet: bool,

    /// Output file (default: stdout)
    #[arg(short, long)]
    output: Option<PathBuf>,

    /// Vault root path (default: $VAULT, then $OBSIDIAN_VAULT_PATH, then the current directory)
    #[arg(long, env)]
    vault: Option<PathBuf>,

    /// Interactive mode with vim keybindings
    #[arg(short, long)]
    interactive: bool,

    /// List every base/view pair in the vault as JSON, then exit
    #[arg(long)]
    list_views: bool,

    /// Bases filter expression every note must match; repeat to AND.
    /// file.content searches the note body.
    #[arg(long = "where", value_name = "EXPR")]
    where_exprs: Vec<String>,

    /// Bases filter expression; a note must match at least one --any
    #[arg(long = "any", value_name = "EXPR")]
    any_exprs: Vec<String>,
}

/// `--json` is shorthand for `-f json`; saying both with different formats is a
/// contradiction, not a preference, so it errors instead of picking one.
fn resolve_format(format: Option<&str>, json: bool) -> Result<OutputFormat> {
    let chosen = match (format.map(str::to_lowercase), json) {
        (Some(f), true) if f != "json" => {
            anyhow::bail!("--json and -f {f} ask for different formats. Drop one of them.")
        }
        (_, true) => "json".to_string(),
        (Some(f), false) => f,
        (None, false) => "table".to_string(),
    };
    Ok(match chosen.as_str() {
        "table" => OutputFormat::Table,
        "json" => OutputFormat::Json,
        "list" => OutputFormat::List,
        other => anyhow::bail!("Unknown format '{other}'. Use one of: table, json, list."),
    })
}

/// Whether the table should be plain TSV. An explicit --plain/--no-plain wins,
/// then NO_COLOR, then whether a human is reading the terminal.
fn use_plain(flag: Option<bool>, no_color: bool, stdout_is_tty: bool) -> bool {
    flag.unwrap_or(no_color || !stdout_is_tty)
}

/// WARN by default so an interactive run prints only what needs action.
/// A valid LOG_LEVEL beats the flags; an invalid one is ignored.
fn log_level(verbose: u8, quiet: bool, env: Option<&str>) -> tracing::Level {
    if let Some(level) = env.and_then(|e| e.parse().ok()) {
        return level;
    }
    match (quiet, verbose) {
        (true, _) => tracing::Level::ERROR,
        (false, 0) => tracing::Level::WARN,
        (false, 1) => tracing::Level::INFO,
        (false, _) => tracing::Level::DEBUG,
    }
}

/// What the invocation asked for. Resolved before any I/O so a contradictory
/// command line fails immediately rather than after a vault walk.
#[derive(Debug, PartialEq)]
enum Mode {
    ListViews,
    /// Query a base's view, narrowed further by any --where/--any.
    Query(PathBuf),
    /// Filter every note in the vault with --where/--any alone.
    Vault,
}

fn resolve_mode(list_views: bool, base_file: Option<PathBuf>, has_filters: bool) -> Result<Mode> {
    match (list_views, base_file, has_filters) {
        (true, Some(_), _) => anyhow::bail!(
            "--list-views enumerates the whole vault and takes no base file.\n\
             Drop the argument to list every view, or drop --list-views to query that base."
        ),
        (true, None, true) => anyhow::bail!(
            "--list-views lists views and ignores --where/--any.\n\
             Drop --list-views to filter notes, or drop the filters to list views."
        ),
        (true, None, false) => Ok(Mode::ListViews),
        (false, Some(path), _) => Ok(Mode::Query(path)),
        (false, None, true) => Ok(Mode::Vault),
        (false, None, false) => anyhow::bail!(
            "No base file given.\n\
             Pass a .base file to query one, --where EXPR to filter the whole vault, \
             or --list-views to list every view in the vault."
        ),
    }
}

/// The view used when no base file supplies one: name, folder and tags,
/// sorted by path so output is stable across runs.
fn vault_view() -> View {
    View {
        view_type: "table".to_string(),
        name: "--where".to_string(),
        order: vec!["file.name".into(), "file.folder".into(), "tags".into()],
        sort: vec![Sort {
            property: "file.path".into(),
            direction: SortDirection::ASC,
        }],
        filters: None,
    }
}

fn main() -> Result<()> {
    let args = Args::parse();
    let level = log_level(
        args.verbose,
        args.quiet,
        std::env::var("LOG_LEVEL").ok().as_deref(),
    );
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_max_level(level)
        .with_target(false)
        .init();
    let started = Instant::now();
    info!(version = env!("CARGO_PKG_VERSION"), base = ?args.base_file, filters = args.where_exprs.len() + args.any_exprs.len(), "start");

    let mut format = resolve_format(args.format.as_deref(), args.json)?;
    let plain_flag = match (args.plain, args.no_plain) {
        (true, _) => Some(true),
        (_, true) => Some(false),
        _ => None,
    };
    // A file written with -o is read by something other than this terminal.
    let stdout_is_tty = args.output.is_none() && std::io::stdout().is_terminal();
    if matches!(format, OutputFormat::Table)
        && use_plain(
            plain_flag,
            std::env::var_os("NO_COLOR").is_some(),
            stdout_is_tty,
        )
    {
        format = OutputFormat::Tsv;
    }

    // Parse the command-line filters before any I/O so a typo fails fast.
    let cli_filter = filter_parser::parse_cli_filters(&args.where_exprs, &args.any_exprs)?;
    let mode = resolve_mode(args.list_views, args.base_file, cli_filter.is_some())?;

    // Determine vault path: --vault flag, then $VAULT env var, then $OBSIDIAN_VAULT_PATH, then current dir
    let vault_path = args
        .vault
        .or_else(|| std::env::var("OBSIDIAN_VAULT_PATH").ok().map(PathBuf::from))
        .unwrap_or_else(|| std::env::current_dir().expect("Failed to get current directory"));

    let base = match &mode {
        Mode::ListViews => {
            let views = views::list_views(&vault_path).context("Failed to enumerate views")?;
            println!("{}", serde_json::to_string_pretty(&views)?);
            return Ok(());
        }
        Mode::Query(path) => {
            Some(parser::parse_base_file(path).context("Failed to parse base file")?)
        }
        Mode::Vault => None,
    };

    // Bodies are the slow part of a scan: read them only when something shows or filters on them.
    let read_bodies = args.interactive || cli_filter.as_ref().is_some_and(|f| f.reads_content());
    let all_notes =
        scanner::scan_vault_with(&vault_path, read_bodies).context("Failed to scan vault")?;
    debug!(
        notes = all_notes.len(),
        bodies = read_bodies,
        ms = started.elapsed().as_millis() as u64,
        "scanned"
    );

    let default_view = vault_view();
    let (view, mut filters) = match &base {
        Some(base) => {
            let view = match &args.view {
                Some(name) => base
                    .views
                    .iter()
                    .find(|v| &v.name == name)
                    .context(format!("View '{}' not found", name))?,
                None => base
                    .views
                    .first()
                    .context("No views defined in base file")?,
            };
            let mut filters = vec![filter_parser::parse_filter_group(&base.filters)
                .context("Failed to parse base filters")?];
            if let Some(group) = &view.filters {
                filters.push(
                    filter_parser::parse_filter_group(group)
                        .context("Failed to parse view filters")?,
                );
            }
            (view, filters)
        }
        None => {
            if let Some(name) = &args.view {
                anyhow::bail!("--view '{name}' needs a base file; without one there are no views.");
            }
            (&default_view, vec![])
        }
    };
    filters.extend(cli_filter);
    let filter = Filter::And(filters);

    let view_notes: Vec<_> = all_notes
        .into_iter()
        .filter(|note| evaluator::evaluate_filter(note, &filter))
        .collect();

    // Interactive mode
    if args.interactive {
        return tui::run_interactive(view_notes);
    }

    let formulas = base
        .as_ref()
        .map(|b| formula::Formulas::compile(&b.formulas))
        .unwrap_or_default();
    let output = output::format_output(&view_notes, view, &formulas, format)
        .context("Failed to format output")?;

    // Write output
    if let Some(output_path) = args.output {
        std::fs::write(&output_path, output)
            .context(format!("Failed to write to {}", output_path.display()))?;
        info!(path = %output_path.display(), "output written");
    } else {
        print!("{}", output);
    }
    info!(
        matched = view_notes.len(),
        ms = started.elapsed().as_millis() as u64,
        "done"
    );

    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_flag_selects_json() {
        assert!(matches!(
            resolve_format(None, true).unwrap(),
            OutputFormat::Json
        ));
    }

    #[test]
    fn json_flag_agrees_with_an_explicit_json_format() {
        assert!(matches!(
            resolve_format(Some("json"), true).unwrap(),
            OutputFormat::Json
        ));
    }

    #[test]
    fn json_flag_with_another_format_is_rejected() {
        let msg = resolve_format(Some("list"), true).unwrap_err().to_string();
        assert!(
            msg.contains("--json") && msg.contains("list"),
            "should name both: {msg}"
        );
    }

    #[test]
    fn no_format_means_table() {
        assert!(matches!(
            resolve_format(None, false).unwrap(),
            OutputFormat::Table
        ));
    }

    #[test]
    fn an_unknown_format_is_rejected() {
        let msg = resolve_format(Some("csv"), false).unwrap_err().to_string();
        assert!(
            msg.contains("csv") && msg.contains("table, json, list"),
            "{msg}"
        );
    }

    #[test]
    fn plain_follows_the_terminal_when_unset() {
        assert!(use_plain(None, false, false));
        assert!(!use_plain(None, false, true));
    }

    #[test]
    fn no_color_forces_plain_on_a_terminal() {
        assert!(use_plain(None, true, true));
    }

    #[test]
    fn an_explicit_plain_flag_wins_both_ways() {
        assert!(use_plain(Some(true), false, true));
        assert!(!use_plain(Some(false), true, false));
    }

    #[test]
    fn log_level_defaults_to_warn_and_steps_with_verbose() {
        use tracing::Level;
        assert_eq!(log_level(0, false, None), Level::WARN);
        assert_eq!(log_level(1, false, None), Level::INFO);
        assert_eq!(log_level(2, false, None), Level::DEBUG);
        assert_eq!(log_level(0, true, None), Level::ERROR);
    }

    #[test]
    fn log_level_env_overrides_the_flags() {
        use tracing::Level;
        assert_eq!(log_level(0, true, Some("debug")), Level::DEBUG);
        assert_eq!(
            log_level(2, false, Some("nonsense")),
            Level::DEBUG,
            "bad env falls back to flags"
        );
    }

    #[test]
    fn list_views_without_a_base_file_lists_views() {
        assert_eq!(resolve_mode(true, None, false).unwrap(), Mode::ListViews);
    }

    #[test]
    fn a_base_file_alone_queries_it() {
        let path = PathBuf::from("Projects.base");
        assert_eq!(
            resolve_mode(false, Some(path.clone()), false).unwrap(),
            Mode::Query(path)
        );
    }

    #[test]
    fn a_base_file_with_filters_still_queries_it() {
        let path = PathBuf::from("Projects.base");
        assert_eq!(
            resolve_mode(false, Some(path.clone()), true).unwrap(),
            Mode::Query(path)
        );
    }

    #[test]
    fn filters_without_a_base_file_query_the_whole_vault() {
        assert_eq!(resolve_mode(false, None, true).unwrap(), Mode::Vault);
    }

    /// Silently ignoring one of two contradictory arguments is how a caller ends
    /// up believing it queried a base when it listed the vault.
    #[test]
    fn list_views_with_a_base_file_is_rejected() {
        let err = resolve_mode(true, Some(PathBuf::from("Projects.base")), false).unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains("--list-views"),
            "message should name the flag: {msg}"
        );
        assert!(
            msg.contains("takes no base file"),
            "message should say why: {msg}"
        );
    }

    #[test]
    fn list_views_with_filters_is_rejected() {
        let msg = resolve_mode(true, None, true).unwrap_err().to_string();
        assert!(
            msg.contains("--list-views"),
            "message should name the flag: {msg}"
        );
        assert!(
            msg.contains("--where"),
            "message should name the conflicting flag: {msg}"
        );
    }

    #[test]
    fn nothing_given_explains_every_option() {
        let err = resolve_mode(false, None, false).unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains(".base file"),
            "message should name the argument: {msg}"
        );
        assert!(
            msg.contains("--where"),
            "message should offer ad-hoc filters: {msg}"
        );
        assert!(
            msg.contains("--list-views"),
            "message should offer the alternative: {msg}"
        );
    }
}
