# Changelog

All notable changes to this project are documented here.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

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
