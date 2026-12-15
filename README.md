# bases-query

A standalone Rust tool that replicates Obsidian Bases functionality for querying and filtering markdown notes in a vault.

## Overview

`bases-query` allows you to query markdown notes using `.base` files (YAML configuration) from the command line. It supports filtering, sorting, and multiple output formats, making it perfect for scripting and automation tasks with your Obsidian vault.

## Features

- **Filter Support**: Parse and evaluate complex filter expressions
  - Property equality: `file.ext == "md"`
  - String operations: `tags.contains("project")`, `file.name.startsWith("Daily")`
  - Time comparisons: `file.ctime > now() - "2h"`
  - Logical operators: `and`, `or`, `not`
  - Property existence checks
- **Interactive Mode**: TUI with vim keybindings
  - Navigate with `j`/`k`, `gg`/`G`
  - Fuzzy search with `/`
  - Preview notes with `Space`
  - Edit notes with `e`
- **Multiple Output Formats**: table, JSON, list
  - JSON always carries `file.path`, so consumers can open the note a row came from
- **View Selection**: Select specific views from multi-view base files
- **View Discovery**: `--list-views` enumerates every base/view pair in the vault as
  JSON, each with its declared column order
- **Fast**: scans in parallel and reads only frontmatter, so a 30k-note vault
  queries in under a second
- **Standalone**: No Obsidian required

## Installation

### From Source

```bash
cd bases-query
cargo install --path .
```

This puts `bases-query` in `~/.cargo/bin`, which is already on `PATH` for a
standard rustup install. To build without installing, `cargo build --release`
leaves the binary at `target/release/bases-query`.

### Setup (Recommended)

Set a default vault so `--vault` can be omitted, in `~/.zshrc` or `~/.bashrc`:

```bash
export VAULT="/path/to/your/vault"
```

After adding, reload your shell: `source ~/.zshrc`

## Usage

### Basic Usage

```bash
bases-query path/to/file.base
```

This will:
1. Parse the .base file
2. Scan the current directory for markdown notes
3. Apply filters
4. Display results using the first view in table format

### Filtering without a base file

`--where` and `--any` take the same filter expressions a `.base` file does, straight from the command line.

```bash
# every --where must hold (AND)
bases-query --where 'file.hasTag("magic")' --where 'status == "draft"'

# at least one --any must hold (OR), ANDed with the --where filters
bases-query --where 'file.folder.startsWith("03-Resources")' \
  --any 'file.name.contains("WikiTest")' --any 'file.name.contains("Thumper")'

# search note bodies; one path per line for piping
bases-query --where 'file.content.contains("NFC")' -f list

# narrow an existing base's view further
bases-query Projects.base -v Active --where 'priority >= 2'
```

- `file.content` is the note body without frontmatter. It isn't a Bases field, so a `.base` file that uses it won't work in Obsidian. Bodies are read only when a filter mentions `file.content`.
- `contains` is case-sensitive, as it is in Bases.
- An unknown `file.*` field (`file.contnet`) is an error, not a silent empty result.
- Without a base file, the table shows `file.name`, `file.folder`, `tags`, sorted by path. `--view` needs a base file.
- For anything more complex than AND-of-ORs, write a `.base` file.

### Piping and logs

- When stdout is not a terminal (or `NO_COLOR` is set, or `-o` is given), the table becomes tab-separated rows with a header, ready for `cut` and `awk`. `--no-plain` keeps the table.
- Diagnostics go to stderr only, so stdout is always just data. `LOG_LEVEL=debug` overrides `--verbose` and `-q`.

### Options

```
bases-query [OPTIONS] <BASE_FILE>
bases-query --where <EXPR> [--any <EXPR>]... [OPTIONS]
bases-query --list-views [OPTIONS]

Arguments:
  <BASE_FILE>  Path to the .base file (omit with --where/--any or --list-views)

Options:
  -i, --interactive      Interactive mode with vim keybindings
  -v, --view <NAME>      View name to display (default: first view)
  -f, --format <FORMAT>  Output format: table, json, list [default: table]
  -o, --output <FILE>    Output file (default: stdout)
      --vault <PATH>     Vault root path [default: $VAULT or current directory]
      --list-views       List every base/view pair in the vault as JSON, then exit
      --where <EXPR>     Filter every note must match; repeat to AND
      --any <EXPR>       Filter; a note must match at least one --any
      --json             Same as -f json
      --plain            Tab-separated rows instead of a table
      --no-plain         Draw the table even when piped
      --verbose          Info logs on stderr; twice for debug
  -q, --quiet            Errors only on stderr
  -h, --help             Print help
  -V, --version          Print version
```

### Interactive Mode

Launch interactive mode with the `-i` or `--interactive` flag:

```bash
bases-query -i path/to/file.base
```

**Keybindings:**
- `j` / `k` - Navigate down/up
- `gg` - Go to top
- `G` - Go to bottom
- `/` - Enter search mode (fuzzy search)
  - Type to filter notes in real-time
  - `Enter` - Exit search mode (keep filter)
  - `Esc` - Cancel and clear filter
- `Space` - Preview selected note
  - `j`/`k` or arrow keys - Scroll preview
  - `Ctrl-d` / `Ctrl-u` - Scroll half page down/up
  - `Esc`, `q`, or `Space` - Exit preview
- `e` - Edit selected note (uses $EDITOR, defaults to vim)
- `q` - Quit interactive mode

```

### Environment Variables

The tool checks for vault path in this order:
1. `--vault` command-line flag
2. `$VAULT` environment variable
3. `$OBSIDIAN_VAULT_PATH` environment variable
4. Current directory

**Example setup:**
```bash
export VAULT="/path/to/your/vault"
# or
export OBSIDIAN_VAULT_PATH="/path/to/your/vault"

# Now you can run without --vault:
bases-query file.base
```

### Examples

**Query with specific vault path:**
```bash
bases-query --vault ~/Documents/MyVault projects.base
```

**Output as JSON:**
```bash
bases-query -f json projects.base
```

List every view in the vault (what a picker or script enumerates):

```bash
bases-query --list-views --vault ~/path/to/vault
```

```json
[
  {
    "base": "01-Atlas/Projects.base",
    "view": "Next Actions",
    "columns": ["file.name", "next_action", "status", "area"]
  }
]
```

**Select specific view:**
```bash
bases-query -v "Active Projects" projects.base
```

**Save output to file:**
```bash
bases-query -o results.txt projects.base
```

**List file paths only:**
```bash
bases-query -f list projects.base
```

## Base File Format

Base files are YAML configuration files that define filters and views. See the [Obsidian Bases documentation](https://help.obsidian.md/bases) for full syntax.

### Minimal Example

```yaml
filters:
  and:
    - file.ext == "md"
    - tags.contains('project')
views:
  - type: table
    name: Projects
    order:
      - file.name
      - tags
      - created_at
```

### Supported Filters

**Equality:**
```yaml
- file.ext == "md"
- file.name != "README"
```

**Contains:**
```yaml
- tags.contains("important")
- file.folder.contains("Projects")
```

**Starts With:**
```yaml
- file.name.startsWith("Daily")
- file.folder.startsWith("03-Resources")
```

**Time Comparisons:**
```yaml
- file.ctime > now() - "2h"    # Created in last 2 hours
- file.mtime > now() - "7d"    # Modified in last 7 days
- file.ctime < now() - "30d"   # Older than 30 days
- file.ctime >= today()        # Since midnight
- file.ctime >= today() - "1d" # Since midnight yesterday
```

Supported time units: `h` (hours), `d` (days), `w` (weeks), `m` (months), `y` (years)

**Booleans, numbers and null** (unquoted, as Obsidian writes them):
```yaml
- owned == true
- reflection_complete != false
- be_recurrence >= 3
- p_survives >= 0.6
- deadline != null             # the property is set
- reviewed_on == null          # the property is absent or empty
```

Quoting changes the meaning: `year == 2025` compares numerically, `year == "2025"`
compares strings.

**Tag and list helpers:**
```yaml
- file.hasTag("project")                 # same as tags.contains("project")
- tags.containsAny("korean", "english")  # true if any argument matches
- list(tags).contains("habit")           # the list() cast is a no-op here
- file.tags contains "data-artifact"     # infix form
```

**Existence:**
```yaml
- created_at
- priority
```

**Logical Operators:**
```yaml
filters:
  and:
    - condition1
    - condition2
  or:
    - condition3
    - not:
        - condition4
```

### View Configuration

```yaml
views:
  - type: table
    name: My View
    order:              # Columns to display
      - file.name
      - tags
      - created_at
    sort:               # Sorting
      - property: created_at
        direction: DESC
    filters:            # View-specific filters (optional)
      - tags.contains("active")
```

## Architecture

The tool is organized into focused modules:

- `models.rs` - Core data structures (Base, Filter, Note, View)
- `parser.rs` - Parse `.base` YAML files
- `filter_parser.rs` - Parse filter expressions from strings
- `evaluator.rs` - Evaluate filters against notes
- `scanner.rs` - Scan vault and parse markdown frontmatter
- `output.rs` - Format output (table, JSON, list)
- `main.rs` - CLI interface

### Not yet supported

Filters that need arithmetic on dates. 14 of the 362 views in a representative
vault use one of these shapes, and they fail to parse rather than returning
nothing:

```yaml
- (today() - date(last_reviewed)).days > 30   # date difference
- created_at >= startOfMonth(today())         # date-window functions
- tracking_month.contains(string(today().year))  # a call as an argument
```

These want a small expression evaluator rather than another pattern; the parser
matches one regex per filter shape, and these are the point where that stops
scaling.

## Limitations

Current version supports a subset of Obsidian Bases features:

**Supported:**
- Basic filter operations (==, !=, contains, startsWith)
- Time comparisons with `now() - "Xh/d/w/m/y"` syntax
- Property access (file.*, frontmatter properties, tags)
- File timestamps (file.ctime, file.mtime)
- Logical operators (and, or, not)
- Table and JSON output
- Multiple views
- Formula columns (`formula.<name>` from the base's `formulas:` block), with
  `if()`, comparisons, arithmetic, and string, list, number and date methods

**Formula syntax not yet supported** (the formula is reported on stderr and its
column stays blank):
- Regex literals (`/pattern/`) and `matches()`
- `this` (the note embedding the base)
- Date arithmetic (`today() - "1d"`, `date()`, `.format()`, durations)
- Formulas inside `filters:` (filters still use the pattern parser)
- `properties:` display names: headers show the column id, e.g. `formula.workFolder`

**Not Yet Implemented:**
- Regex filtering
- Card view
- File size property

## Testing

Run unit tests:
```bash
cargo test
```

Run with example base file:
```bash
# From vault root
bases-query Notes/Quotes.base
```

## Development

### Project Structure

```
bases-query/
├── Cargo.toml
├── README.md
├── src/
│   ├── main.rs           # CLI entry point
│   ├── models.rs         # Data structures
│   ├── parser.rs         # Base file parsing
│   ├── filter_parser.rs  # Filter expression parsing
│   ├── evaluator.rs      # Filter evaluation
│   ├── scanner.rs        # Vault scanning
│   └── output.rs         # Output formatting
└── target/
    └── release/
        └── bases-query   # Binary
```

### Adding New Filters

1. Add variant to `Filter` enum in `models.rs`
2. Add parsing logic in `filter_parser.rs`
3. Add evaluation logic in `evaluator.rs`
4. Add tests

## Contributing

This is a personal tool, but contributions are welcome:

1. Ensure code compiles and passes tests
2. Follow existing code style
3. Add tests for new features
4. Update README for user-facing changes

## License

MIT, see [LICENSE](LICENSE).

## See Also

- [Obsidian Bases Documentation](https://help.obsidian.md/bases)
- [Obsidian](https://obsidian.md/)