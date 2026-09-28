//! Enumeration of every base/view pair in a vault.
//!
//! The Neovim picker offers views, not base files: 75 of the vault's 98 bases
//! declare more than one, and two views of the same base return different rows.
//! Reaching them from Lua would otherwise mean hand-parsing YAML.

use crate::parser;
use anyhow::Result;
use serde::Serialize;
use std::path::Path;
use walkdir::WalkDir;

#[derive(Debug, Serialize, PartialEq)]
pub struct ViewRef {
    /// Base file path, relative to the vault root, so callers can display it
    /// without stripping a prefix themselves.
    pub base: String,
    pub view: String,
    /// The view's declared column order. JSON objects are unordered, so a row
    /// alone cannot tell a consumer which columns the base author put first.
    pub columns: Vec<String>,
}

pub fn list_views(vault_path: &Path) -> Result<Vec<ViewRef>> {
    let mut refs = Vec::new();

    for entry in WalkDir::new(vault_path)
        .follow_links(true)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        let path = entry.path();

        if !path.is_file() || path.extension().and_then(|s| s.to_str()) != Some("base") {
            continue;
        }

        let relative = match path.strip_prefix(vault_path) {
            Ok(rel) => rel,
            Err(_) => continue,
        };

        // `.obsidian/` and friends hold machine-written bases that are not the
        // user's saved queries.
        if relative
            .components()
            .any(|c| c.as_os_str().to_str().is_some_and(|s| s.starts_with('.')))
        {
            continue;
        }

        // A single malformed base should cost its own entries, not the listing.
        let base = match parser::parse_base_file(path) {
            Ok(base) => base,
            Err(_) => continue,
        };

        let base_name = relative.to_string_lossy().to_string();
        for view in base.views {
            refs.push(ViewRef {
                base: base_name.clone(),
                view: view.name,
                columns: view.order,
            });
        }
    }

    // WalkDir yields in directory order, which varies by filesystem. Sort so the
    // picker lists the same thing twice in a row.
    refs.sort_by(|a, b| a.base.cmp(&b.base).then(a.view.cmp(&b.view)));

    Ok(refs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    const TWO_VIEWS: &str = r#"
filters:
  and:
    - file.ext == "md"
views:
  - type: table
    name: Next Actions
    order:
      - file.name
  - type: table
    name: Stalest First
    order:
      - file.name
"#;

    const ONE_VIEW: &str = r#"
views:
  - type: table
    name: All
"#;

    fn vault_with(files: &[(&str, &str)]) -> TempDir {
        let dir = TempDir::new().unwrap();
        for (rel, content) in files {
            let path = dir.path().join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, content).unwrap();
        }
        dir
    }

    #[test]
    fn lists_one_entry_per_view() {
        let vault = vault_with(&[("Projects.base", TWO_VIEWS)]);

        let views = list_views(vault.path()).unwrap();

        assert_eq!(views.len(), 2);
        assert_eq!(views[0].view, "Next Actions");
        assert_eq!(views[1].view, "Stalest First");
    }

    #[test]
    fn base_paths_are_relative_to_the_vault_root() {
        let vault = vault_with(&[("01-Atlas/Projects.base", ONE_VIEW)]);

        let views = list_views(vault.path()).unwrap();

        assert_eq!(views[0].base, "01-Atlas/Projects.base");
    }

    /// 20-odd of the real vault's bases have spaces in the filename. This is the
    /// case that silently corrupted a shell-based count of them.
    #[test]
    fn handles_filenames_containing_spaces() {
        let vault = vault_with(&[("01-Atlas/Focus Sessions.base", ONE_VIEW)]);

        let views = list_views(vault.path()).unwrap();

        assert_eq!(views.len(), 1);
        assert_eq!(views[0].base, "01-Atlas/Focus Sessions.base");
    }

    #[test]
    fn finds_bases_at_any_depth() {
        let vault = vault_with(&[
            ("top.base", ONE_VIEW),
            ("a/mid.base", ONE_VIEW),
            ("a/b/c/deep.base", ONE_VIEW),
        ]);

        let views = list_views(vault.path()).unwrap();

        assert_eq!(views.len(), 3);
    }

    /// One malformed base must not take the whole listing down: the picker is
    /// more useful with 97 bases than with an error.
    #[test]
    fn skips_unparseable_bases_without_failing() {
        let vault = vault_with(&[
            ("good.base", ONE_VIEW),
            ("broken.base", "views:\n  - this is not a view\n"),
        ]);

        let views = list_views(vault.path()).unwrap();

        assert_eq!(views.len(), 1);
        assert_eq!(views[0].base, "good.base");
    }

    #[test]
    fn ignores_non_base_files() {
        let vault = vault_with(&[("note.md", "# hello"), ("Projects.base", ONE_VIEW)]);

        let views = list_views(vault.path()).unwrap();

        assert_eq!(views.len(), 1);
    }

    #[test]
    fn skips_hidden_directories() {
        let vault = vault_with(&[
            (".obsidian/cache.base", ONE_VIEW),
            ("Projects.base", ONE_VIEW),
        ]);

        let views = list_views(vault.path()).unwrap();

        assert_eq!(views.len(), 1);
        assert_eq!(views[0].base, "Projects.base");
    }

    #[test]
    fn a_base_with_no_views_contributes_nothing() {
        let vault = vault_with(&[("empty.base", "filters:\n  and: []\n")]);

        let views = list_views(vault.path()).unwrap();

        assert!(views.is_empty());
    }

    /// A consumer rendering one line per row needs to know which columns the
    /// base author considered most important, and JSON key order cannot say.
    #[test]
    fn carries_the_views_declared_column_order() {
        let vault = vault_with(&[("Projects.base", TWO_VIEWS)]);

        let views = list_views(vault.path()).unwrap();

        assert_eq!(views[0].columns, vec!["file.name"]);
    }

    #[test]
    fn a_view_declaring_no_columns_reports_an_empty_list() {
        let vault = vault_with(&[("Projects.base", ONE_VIEW)]);

        let views = list_views(vault.path()).unwrap();

        assert!(views[0].columns.is_empty());
    }

    #[test]
    fn output_is_sorted_for_a_stable_picker_order() {
        let vault = vault_with(&[("z.base", ONE_VIEW), ("a.base", ONE_VIEW)]);

        let views = list_views(vault.path()).unwrap();

        assert_eq!(views[0].base, "a.base");
        assert_eq!(views[1].base, "z.base");
    }
}
