# Changelog

All notable changes to this project are documented here.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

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
