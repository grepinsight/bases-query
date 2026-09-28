# bases-query: query Obsidian Bases and filter the vault from the command line

default:
    @just --list

build:
    cargo build --release

test:
    cargo test

lint:
    cargo fmt --check
    cargo clippy --all-targets

# Put this checkout's binary on PATH (~/.cargo/bin)
install:
    cargo install --path . --force

tag:
    git tag -a "v$(cargo pkgid | cut -d'#' -f2 | cut -d@ -f2)" -m "v$(cargo pkgid | cut -d'#' -f2 | cut -d@ -f2)"
