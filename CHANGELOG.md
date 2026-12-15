# Changelog

All notable changes to this project are documented here.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.7.4] - 2026-12-15

### Added

- README opens with a logo (`assets/logo.svg`) and a diagram of one run:
  notes, the `.base` file, and the table and JSON it produces (`assets/hero.webp`).

## [0.7.3] - 2026-12-15

### Changed

- PRD.md is now a short design note: why the tool exists, its scope, and its
  trade-offs (one added for formulas). The version-0.1 plan, week-1 timeline,
  unchecked success metrics and stale module tree are gone.
- README drops the Overview and Setup sections, which repeated the intro and
  Environment Variables, folds Testing and Development into Contributing, and
  lists formula columns under Features.

## [0.7.2] - 2026-12-15

### Fixed

- README: a stray code fence after the keybindings turned the Environment
  Variables section into one code block on GitHub.

## [0.7.1] - 2026-12-15

### Fixed

- `--help` named `$OBSIDIAN_VAULT` as the default vault; the variables read are
  `$VAULT`, then `$OBSIDIAN_VAULT_PATH`.

### Changed

- README installs from GitHub (`cargo install --git`), lists the current
  modules, and keeps every unsupported filter and formula shape under
  Limitations. The stale project-structure tree is gone.
- PRD drops a reference link that pointed at a page that does not exist.

## [0.7.0] - 2026-12-15

### Added

- Formula columns. A view column `formula.<name>` shows the value of the
  expression in the base's `formulas:` block, in table, plain and JSON output,
  and sorts by it. These columns used to render blank.
- The formula language: `if()`, `today()`, `now()`, `number()`, `min()`,
  `max()`; `==`, `!=`, `<`, `<=`, `>`, `>=`, `&&`, `||`, `!`, `+`, `-`, `*`, `/`,
  `%`; string methods (`replace`, `contains`, `startsWith`, `endsWith`, `lower`,
  `upper`, `title`, `trim`, `split`, `slice`, `repeat`), list methods
  (`contains`, `containsAny`, `containsAll`, `join`, `slice`, indexing), number
  methods (`toFixed`, `round`, `abs`, `floor`, `ceil`), `length`, date fields
  (`year` through `second`), `file.hasTag()`, `file.inFolder()`,
  `file.hasProperty()`, `note["key with spaces"]` and `formula.<other>`.
- A formula that does not parse is reported once on stderr and only its own
  column is blank.

## [0.6.2] - 2026-10-26

### Added

- MIT `LICENSE`, declared in `Cargo.toml`.
- GitHub Actions CI: fmt, clippy and tests on Ubuntu and macOS.

## [0.6.1] - 2026-10-25

### Changed

- README and PRD use placeholder vault paths instead of a personal home
  directory, ahead of a public release.

## [0.6.0] - 2026-09-28

### Added

- `--json`, shorthand for `-f json`. Combining it with a different `-f` is an
  error.
- `--plain` / `--no-plain`. The table becomes tab-separated rows when stdout is
  not a terminal, when `NO_COLOR` is set, or when writing with `-o`.
- Diagnostics on stderr through `tracing`: warnings by default, `--verbose`
  (twice for debug), `-q` for errors only, and `LOG_LEVEL` to override.
- A Justfile with `build`, `test`, `lint`, `install` and `tag`.

### Changed

- **Piped table output is now TSV instead of `|`-drawn columns.** Pass
  `--no-plain` to keep the old table in a pipe.
- An unknown `-f` value is an error instead of a warning plus table output.
- `-o FILE` no longer prints "Output written to" on stdout (it is an info log).

## [0.5.0] - 2026-09-28

### Added

- `--where EXPR` (repeatable, AND) and `--any EXPR` (repeatable, OR) filter
  the vault from the command line with Bases filter syntax, no `.base` file
  needed. On top of a base file they narrow its view further.
- `file.content` searches the note body. Bodies are read only when a filter
  uses it.

### Changed

- An unknown `file.*` field in `--where`/`--any` is an error that lists the
  valid fields, instead of silently matching nothing.

## [0.4.0] - 2026-09-13

### Added

- Unquoted literals in filters, which is how Obsidian writes them:
  `owned == true`, `be_recurrence >= 3`, `p_survives >= 0.6`,
  `deadline != null`. Previously these did not fail to match, they failed to
  *parse*, which aborts the whole query with an error.
- Numeric comparison (`>`, `<`, `>=`, `<=`) against frontmatter properties.
  Only time comparisons were supported before.
- `today()` with an offset: `file.ctime >= today() - "1d"`.
- `file.hasTag("x")`, `tags.containsAny("a", "b")`, the no-op `list(x)` cast,
  and the infix form `file.tags contains "x"`.

### Fixed

- A quoted value containing the other kind of quote parsed as truncated or not
  at all, so `file.name == "Don't Sit Too Much"` failed. The closing quote now
  has to match the opening one.
- An explicit YAML null (`deadline:` with no value) became the string `"Null"`,
  so it satisfied an existence check and compared unequal to everything. It is
  now absent, which is what it means.

Across a 98-base vault this takes parseable views from 318 of 362 to 348.
The remaining 14 need arithmetic on dates; see README, Not yet supported.

## [0.3.0] - 2026-09-12

### Changed

- Queries are roughly 5x faster: about 5.5s to under 1s on a 30k-note vault.
  Two causes. The scan read all 163 MB of markdown to evaluate filters that only
  ever touch frontmatter, so it now reads just the frontmatter block unless the
  interactive TUI asks for bodies. And the scan sat at a quarter of one core
  waiting on 30k opens and reads, so it now runs across threads.
- Scan order is now sorted by path rather than left in filesystem order. Every
  sort downstream is stable, so rows that tie on the view's sort key used to
  come back in whatever order the directory walk produced, and threads would
  have made that vary between runs. Views without a total ordering will report
  the same rows in a different order than 0.2.0 did. Verified across all 98
  bases in the vault: 57 byte-identical, 39 differing only in tie order, and 2
  that filter on `now()` and are unstable between any two runs by nature.

## [0.2.0] - 2026-09-10

### Added

- `--list-views` enumerates every base/view pair in the vault as JSON, each with
  the view's declared column order. Written for editor integrations, which
  otherwise have to hand-parse 98 YAML files to learn that `Projects.base`
  declares seven views. Unparseable bases are skipped rather than failing the
  listing.

### Changed

- `-f json` now always emits `file.path`, whatever columns the view declares.
  Previously a row's path appeared only if the base asked for it, which most do
  not, leaving consumers to pair `-f json` against `-f list` by row index and
  trust an ordering nothing guaranteed.

## [0.1.1] - 2026-09-06

### Fixed

- `test_as_string_from_time` no longer fails after New Year. It compared
  `SystemTime::now()` against the hard-coded string `2025`, so the suite went
  red on 2026-01-01; it now formats a fixed instant and asserts the exact
  `%Y-%m-%d %H:%M:%S` rendering.

### Changed

- README install instructions point at the cloned repository, the
  location the tool moved to when the tool tree was split out of the vault.

## [0.1.0] - 2025-09-30

### Added

- Initial release: query Obsidian `.base` files from the command line, with a
  filter-expression evaluator, vault scanner, multiple output formatters, and an
  interactive TUI with real-time fuzzy search.
