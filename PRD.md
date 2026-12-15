# Product Requirements Document: bases-query

## Overview

**Product Name:** bases-query
**Version:** 0.1.0
**Type:** Command-line tool
**Language:** Rust
**Purpose:** Standalone CLI tool that replicates Obsidian Bases functionality for querying markdown notes

## Problem Statement

Obsidian Bases provides powerful filtering and querying capabilities for markdown notes within Obsidian. However:
- Users cannot query their vault programmatically from scripts or CI/CD pipelines
- Automation and integration with other tools require Obsidian to be running
- No way to batch process or export filtered note lists
- Server environments and headless systems cannot use Obsidian

## Solution

A standalone Rust CLI tool that:
1. Parses `.base` files (YAML configuration)
2. Scans markdown notes in a vault
3. Applies filters and sorting
4. Outputs results in multiple formats (table, JSON, list)

## Target Users

- **Knowledge workers** who want to automate vault queries
- **Developers** integrating Obsidian vaults into workflows
- **Data analysts** extracting structured data from notes
- **DevOps engineers** running vault queries in CI/CD
- **Power users** who need programmatic access to vault data

## Goals

### Primary Goals
1. Parse and execute `.base` files compatible with Obsidian Bases syntax
2. Filter markdown notes based on frontmatter and file properties
3. Output results in table, JSON, and list formats
4. Provide fast, reliable command-line interface

### Secondary Goals
1. Support common filter operations (equality, contains, startsWith)
2. Handle complex filter logic (and, or, not)
3. Enable vault-independent operation (no Obsidian required)
4. Maintain code clarity and testability
5. Provide interactive TUI mode for browsing and previewing notes

### Non-Goals (v0.1)
- Full parity with Obsidian Bases features
- Date arithmetic and complex formulas
- Regex filtering
- File watching and live updates

## Features

### Core Features (MVP)

#### 1. Base File Parsing
- **Description:** Parse YAML `.base` files into structured data
- **Requirements:**
  - Support `filters` section (and/or/not logic)
  - Support `views` section with multiple views
  - Support `order` (columns to display)
  - Support `sort` (sorting configuration)
- **Success Criteria:** Can parse all `.base` files in user's vault

#### 2. Filter Expression Evaluation
- **Description:** Evaluate filter expressions against notes
- **Requirements:**
  - Property equality: `file.ext == "md"`
  - Property inequality: `file.name != "README"`
  - Contains operation: `tags.contains("value")`
  - StartsWith operation: `file.name.startsWith("prefix")`
  - Property existence: `property_name`
  - Logical operators: and, or, not
- **Success Criteria:** Correctly filters notes matching Obsidian's behavior

#### 3. Vault Scanning
- **Description:** Walk directory tree and parse markdown files
- **Requirements:**
  - Recursively find all `.md` files
  - Parse YAML frontmatter
  - Extract file metadata (name, folder, ext)
  - Skip hidden files/folders
- **Success Criteria:** Finds and parses all notes in vault

#### 4. Multiple Output Formats
- **Description:** Format filtered results for different use cases
- **Requirements:**
  - **Table:** Human-readable aligned columns
  - **JSON:** Machine-parseable structured data
  - **List:** Simple file paths (for piping)
- **Success Criteria:** Each format produces valid, usable output

#### 5. CLI Interface
- **Description:** User-friendly command-line interface
- **Requirements:**
  - Positional argument for base file path
  - `--view` flag to select specific view
  - `--format` flag for output format
  - `--output` flag to write to file
  - `--vault` flag to specify vault root
  - `--interactive` flag for TUI mode
  - `--help` for documentation
- **Success Criteria:** Intuitive, follows CLI best practices

#### 6. Interactive TUI Mode
- **Description:** Terminal user interface for browsing and previewing notes
- **Requirements:**
  - Vim-style keybindings: j/k navigation, gg/G jumps
  - Real-time fuzzy search with / key
  - Note preview with Space key
  - Note editing with e key (opens in $EDITOR)
  - Clean, responsive interface with status bar
  - Support for scrolling in preview mode (j/k, Ctrl-d/u)
- **Success Criteria:**
  - Smooth navigation through filtered notes
  - Instant fuzzy search feedback
  - Preview shows full note content
  - Can edit notes and return to TUI

### Future Features (Post-MVP)

#### Phase 2
- Regex filtering: `/pattern/.matches(field)`
- Numeric comparisons: `value > 10`
- Advanced TUI features (bulk actions, tagging)

#### Phase 3
- Formulas and computed properties (view columns done in 0.7.0; formulas in filters remain)
- Incremental scanning (watch mode)
- Custom output templates
- Plugin system

## Technical Requirements

### Performance
- Scan 10,000 notes in < 5 seconds
- Parse and evaluate filters in < 100ms
- Minimal memory footprint (< 100MB for large vaults)

### Reliability
- Gracefully handle malformed YAML
- Report clear error messages
- Never corrupt or modify vault files
- Handle large notes (> 1MB) without crashing

### Compatibility
- macOS, Linux, Windows
- YAML frontmatter (standard format)
- Compatible with Obsidian v1.5+ base syntax

### Maintainability
- Modular architecture (separate concerns)
- Unit tests for each module
- Clear error types with context
- Documentation for public APIs

## Architecture

### Module Structure

```
src/
├── main.rs           - CLI entry point
├── models.rs         - Core data structures
├── parser.rs         - Base file parsing
├── filter_parser.rs  - Filter expression parsing
├── evaluator.rs      - Filter evaluation logic
├── scanner.rs        - Vault scanning & frontmatter parsing
└── output.rs         - Output formatting
```

### Data Flow

```
1. Parse .base file → Base struct
2. Scan vault → Vec<Note>
3. Parse filters → Filter enum
4. Evaluate filters → Filtered notes
5. Apply view filters → View-specific notes
6. Sort notes → Ordered notes
7. Format output → String (table/JSON/list)
```

### Key Data Structures

```rust
Base {
    filters: FilterGroup,
    views: Vec<View>,
}

Note {
    path: PathBuf,
    name: String,
    folder: String,
    metadata: HashMap<String, Value>,
    tags: Vec<String>,
}

Filter {
    Equals { path, value },
    Contains { path, value },
    And(Vec<Filter>),
    ...
}
```

## Success Metrics

### Functionality
- [ ] Can parse 100% of existing `.base` files in vault
- [ ] Filter results match Obsidian's output
- [ ] Zero crashes or data corruption

### Performance
- [ ] Scans 1000 notes in < 1 second
- [ ] Total execution time < 3 seconds for typical queries

### Usability
- [ ] User can run tool without reading documentation
- [ ] Error messages are clear and actionable
- [ ] Help text covers all use cases

## Testing Strategy

### Unit Tests
- Parse filter expressions (20+ test cases)
- Evaluate filters against mock notes
- Format output in each mode
- Handle edge cases (empty vault, no matches, etc.)

### Integration Tests
- End-to-end queries with real vault
- Compare output with Obsidian Bases
- Test all `.base` files in vault

### Manual Testing
- Run on personal vault (1000+ notes)
- Test with various filter combinations
- Verify output formats are correct

## Dependencies

### Core Dependencies
- `clap` - CLI argument parsing
- `serde` / `serde_yaml` - YAML parsing
- `walkdir` - Directory traversal
- `gray_matter` - Frontmatter parsing
- `anyhow` - Error handling
- `regex` - Filter parsing

### Dev Dependencies
- `tempfile` - Test fixtures

## Trade-offs

### Command-line filters: repeated flags, not an infix parser (v0.5.0)
- **Chose:** `--where` (repeatable, AND) and `--any` (repeatable, OR), each taking one existing Bases filter expression.
- **Gave up:** arbitrary nesting like `(a || b) && !(c || d)` in one string.
- **Why:** the atom parser already exists and is tested; an infix grammar would be a second parser to keep consistent with the YAML groups. AND-of-ORs covers ad-hoc searches, and anything deeper already has a home in a `.base` file.

### `file.content` is our field, not Bases'
- **Chose:** expose the note body as `file.content` so one tool filters on body, properties, tags and title.
- **Gave up:** strict Bases compatibility: a `.base` using it won't work in Obsidian.
- **Why:** body search was the gap no headless tool filled together with property filters. Bodies are read only when a filter names the field, so property-only queries keep their speed.

### No semantic search in the binary
- **Chose:** `-f list` output that pipes into a separate semantic tool (e.g. qmd).
- **Gave up:** a single command for "filter, then rank by meaning".
- **Why:** embeddings bring model downloads, an index to keep fresh, and heavy dependencies. A pipe keeps this binary small and deterministic.

## Risks and Mitigations

### Risk: Obsidian changes `.base` syntax
**Mitigation:** Document supported version, add tests for breaking changes

### Risk: Performance degrades on large vaults
**Mitigation:** Profile and optimize hot paths, consider parallel scanning

### Risk: Filter parsing becomes complex
**Mitigation:** Keep simple regex-based approach for MVP, defer complex parsing

### Risk: Frontmatter parsing inconsistencies
**Mitigation:** Use battle-tested `gray_matter` library, add extensive tests

## Timeline

### Phase 1: MVP (Complete)
- Week 1: Core architecture and models ✓
- Week 1: Parsing and evaluation ✓
- Week 1: CLI and output formatting ✓
- Week 1: Testing and documentation ✓

### Phase 2: Enhancement (Future)
- Add date arithmetic
- Add regex support
- Optimize performance

### Phase 3: Polish (Future)
- Watch mode
- Custom templates
- Plugin system

## Open Questions

1. **Date handling:** Use chrono or custom parser?
   - **Decision:** Defer to Phase 2, use chrono when needed

2. **Parallel scanning:** Worth the complexity?
   - **Decision:** Measure performance first, optimize if needed

3. **Cache parsed notes:** Would it help?
   - **Decision:** Not for MVP, single-shot execution is fine

## References

- [Obsidian Bases Documentation](https://help.obsidian.md/bases)
- [Obsidian Bases Syntax Guide](https://docs.claude.com/obsidian-bases)
- Example base: any `*.base` file in your vault, e.g. `<vault>/Notes/Quotes.base`