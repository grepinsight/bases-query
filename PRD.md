# bases-query: design notes

## Why it exists

Obsidian Bases filter and sort notes, but only inside a running Obsidian. bases-query runs
the same `.base` files from a shell, a script or CI, with no Obsidian.

## Scope

- In: `.base` filters, views, sorting, formula columns; ad-hoc `--where`/`--any` filters;
  table, plain, JSON and list output; a read-only TUI browser.
- Out: writing to the vault, card and other non-table views, watch mode. Bases syntax the
  tool cannot read yet is listed under Limitations in the README.

## Trade-offs

### Command-line filters: repeated flags, not an infix parser (v0.5.0)
- **Chose:** `--where` (repeatable, AND) and `--any` (repeatable, OR), each taking one existing Bases filter expression.
- **Gave up:** arbitrary nesting like `(a || b) && !(c || d)` in one string.
- **Why:** the atom parser already exists and is tested; an infix grammar would be a second parser to keep consistent with the YAML groups. AND-of-ORs covers ad-hoc searches, and anything deeper already has a home in a `.base` file.

### `file.content` is our field, not Bases'
- **Chose:** expose the note body as `file.content` so one tool filters on body, properties, tags and title.
- **Gave up:** strict Bases compatibility: a `.base` using it won't work in Obsidian.
- **Why:** body search was the gap no headless tool filled together with property filters. Bodies are read only when a filter names the field, so property-only queries keep their speed.

### Formulas get an expression evaluator; filters keep the pattern parser (v0.7.0)
- **Chose:** a small parser and evaluator (`formula.rs`) for `formulas:` columns, leaving `filters:` on the existing one-pattern-per-shape parser.
- **Gave up:** formulas inside filters, and date arithmetic in filters, for now.
- **Why:** formula columns rendered blank, which was the visible bug. Moving filters onto the evaluator changes how every existing base is read, so it waits for its own release with the filter tests as the safety net.

### No semantic search in the binary
- **Chose:** `-f list` output that pipes into a separate semantic search tool.
- **Gave up:** a single command for "filter, then rank by meaning".
- **Why:** embeddings bring model downloads, an index to keep fresh, and heavy dependencies. A pipe keeps this binary small and deterministic.
