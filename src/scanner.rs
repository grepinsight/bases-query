use crate::models::Note;
use anyhow::Result;
use gray_matter::engine::YAML;
use gray_matter::Matter;
use gray_matter::Pod;
use rayon::prelude::*;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

/// Scan the vault for notes.
///
/// `include_content` reads each note's body as well as its frontmatter. Only
/// the interactive TUI needs bodies, for its preview pane; filtering and every
/// output format read frontmatter alone.
pub fn scan_vault_with(vault_path: &Path, include_content: bool) -> Result<Vec<Note>> {
    // Walking is cheap; opening and reading 30k files is not. Collect the
    // eligible paths first so the expensive half can run in parallel.
    let paths: Vec<PathBuf> = WalkDir::new(vault_path)
        .follow_links(true)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|entry| entry.file_type().is_file())
        .map(|entry| entry.into_path())
        .filter(|path| path.extension().and_then(|s| s.to_str()) == Some("md"))
        .filter(|path| !is_hidden(path, vault_path))
        .collect();

    // Each note costs an open, a read and a stat, and the process sits at a
    // quarter of one core waiting on them. The work is latency-bound rather
    // than CPU-bound, so spreading it across threads is most of the win: a
    // 30k-note vault went from about five seconds to well under one.
    let mut notes: Vec<Note> = paths
        .par_iter()
        .filter_map(|path| {
            let matter = Matter::<YAML>::new();
            parse_note(path, vault_path, &matter, include_content)
                .inspect_err(|_e| {
                    #[cfg(test)]
                    eprintln!("Warning: Failed to parse {:?}: {}", path, _e);
                })
                .ok()
        })
        .collect();

    // Threads finish out of order, and every downstream sort is stable, so an
    // unsorted scan would make identical queries disagree between runs.
    notes.sort_by(|a, b| a.path.cmp(&b.path));

    Ok(notes)
}

/// Hidden anywhere between the vault root and the file itself.
///
/// Checked relative to the vault so a vault living under a dotted directory
/// does not hide every note inside it.
fn is_hidden(path: &Path, vault_path: &Path) -> bool {
    match path.strip_prefix(vault_path) {
        Ok(relative) => relative.components().any(|c| {
            c.as_os_str()
                .to_str()
                .map(|s| s.starts_with('.'))
                .unwrap_or(false)
        }),
        Err(_) => false,
    }
}

fn pod_to_hashmap(pod: &Pod) -> HashMap<String, serde_yaml::Value> {
    match pod {
        Pod::Hash(map) => map
            .iter()
            .map(|(k, v)| (k.clone(), pod_to_yaml_value(v)))
            .collect(),
        _ => HashMap::new(),
    }
}

#[allow(dead_code)]
fn pod_to_string(pod: &Pod) -> Option<String> {
    match pod {
        Pod::String(s) => Some(s.clone()),
        Pod::Integer(i) => Some(i.to_string()),
        Pod::Float(f) => Some(f.to_string()),
        Pod::Boolean(b) => Some(b.to_string()),
        _ => None,
    }
}

fn pod_to_yaml_value(pod: &Pod) -> serde_yaml::Value {
    match pod {
        Pod::String(s) => serde_yaml::Value::String(s.clone()),
        Pod::Integer(i) => serde_yaml::Value::Number((*i).into()),
        Pod::Float(f) => {
            // serde_yaml doesn't have from_f64, so convert to string
            serde_yaml::Value::String(f.to_string())
        }
        Pod::Boolean(b) => serde_yaml::Value::Bool(*b),
        Pod::Array(arr) => {
            let values: Vec<serde_yaml::Value> = arr.iter().map(pod_to_yaml_value).collect();
            serde_yaml::Value::Sequence(values)
        }
        Pod::Hash(map) => {
            let mut yaml_map = serde_yaml::Mapping::new();
            for (k, v) in map.iter() {
                yaml_map.insert(serde_yaml::Value::String(k.clone()), pod_to_yaml_value(v));
            }
            serde_yaml::Value::Mapping(yaml_map)
        }
        Pod::Null => serde_yaml::Value::Null,
    }
}

/// Bytes read from a note when only its frontmatter is wanted.
///
/// Frontmatter sits at the top of the file, so filtering never needs the body.
/// The vault holds 163 MB of markdown across 30k notes, and reading all of it
/// to evaluate a filter on a handful of properties cost about five seconds a
/// query. 64 KB is far above any real frontmatter block and still bounds the
/// read on a transcript note that runs to megabytes.
const FRONTMATTER_BUDGET: usize = 64 * 1024;

/// Read a note's frontmatter without reading its body.
///
/// Returns the leading slice up to and including the closing `---`. A file that
/// does not open with a delimiter has no frontmatter, and an empty string parses
/// to no metadata, which is the correct answer for it.
fn read_frontmatter(path: &Path) -> Result<String> {
    use std::io::Read;

    let mut file = fs::File::open(path)?;
    let mut buffer = vec![0u8; FRONTMATTER_BUDGET];
    let read = file.read(&mut buffer)?;
    buffer.truncate(read);

    let head = String::from_utf8_lossy(&buffer);
    if !head.starts_with("---") {
        return Ok(String::new());
    }

    // Keep everything through the closing delimiter so gray_matter sees a
    // complete block; a truncated one parses as no metadata at all.
    match head.get(3..).and_then(|rest| rest.find("\n---")) {
        Some(end) => Ok(head[..3 + end + 4].to_string()),
        None => Ok(String::new()),
    }
}

fn parse_note(
    path: &Path,
    vault_root: &Path,
    matter: &Matter<YAML>,
    include_content: bool,
) -> Result<Note> {
    let content = if include_content {
        fs::read_to_string(path)?
    } else {
        read_frontmatter(path)?
    };

    // Parse frontmatter
    let parsed = matter.parse(&content);

    // Convert Pod to HashMap manually
    let metadata: HashMap<String, serde_yaml::Value> = if let Some(data) = parsed.data {
        pod_to_hashmap(&data)
    } else {
        HashMap::new()
    };

    // Extract tags from frontmatter
    let tags = metadata
        .get("tags")
        .and_then(|v| v.as_sequence())
        .map(|seq| {
            seq.iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();

    // Calculate relative folder path
    let folder = path
        .parent()
        .and_then(|p| p.strip_prefix(vault_root).ok())
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();

    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_string();

    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_string();

    // Get file metadata for timestamps
    let file_metadata = fs::metadata(path)?;
    let ctime = file_metadata.created().ok();
    let mtime = file_metadata.modified().ok();

    Ok(Note {
        path: path.to_path_buf(),
        name,
        folder,
        ext,
        content: parsed.content,
        metadata,
        tags,
        ctime,
        mtime,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    /// Filtering never needs a note's body, and reading 163 MB of markdown to
    /// evaluate a property filter cost about five seconds a query.
    #[test]
    fn reads_frontmatter_without_the_body() {
        let dir = TempDir::new().unwrap();
        let file = dir.path().join("note.md");
        fs::write(
            &file,
            "---\nstatus: active\n---\n\n# Heading\n\nbody text\n",
        )
        .unwrap();

        let head = read_frontmatter(&file).unwrap();

        assert!(head.contains("status: active"));
        assert!(!head.contains("body text"));
    }

    #[test]
    fn a_note_without_frontmatter_reads_as_empty() {
        let dir = TempDir::new().unwrap();
        let file = dir.path().join("note.md");
        fs::write(&file, "# Just a heading\n\nprose\n").unwrap();

        assert_eq!(read_frontmatter(&file).unwrap(), "");
    }

    /// An unterminated block is not frontmatter. Returning the partial text
    /// would hand gray_matter a truncated document to guess at.
    #[test]
    fn an_unclosed_frontmatter_block_reads_as_empty() {
        let dir = TempDir::new().unwrap();
        let file = dir.path().join("note.md");
        fs::write(&file, "---\nstatus: active\nno closing delimiter\n").unwrap();

        assert_eq!(read_frontmatter(&file).unwrap(), "");
    }

    #[test]
    fn frontmatter_read_matches_a_full_read_for_metadata() {
        let dir = TempDir::new().unwrap();
        let file = dir.path().join("note.md");
        let body = "x".repeat(200_000);
        fs::write(
            &file,
            format!("---\nstatus: active\ntags:\n  - a\n---\n{body}"),
        )
        .unwrap();

        let matter = Matter::<YAML>::new();
        let full = parse_note(&file, dir.path(), &matter, true).unwrap();
        let head = parse_note(&file, dir.path(), &matter, false).unwrap();

        assert_eq!(full.metadata, head.metadata);
        assert_eq!(full.tags, head.tags);
        assert!(head.content.is_empty());
    }

    /// The scan runs across threads, which finish out of order. Every sort
    /// downstream is stable, so without a deterministic scan order two
    /// identical queries could disagree on rows that tie.
    #[test]
    fn scan_order_is_deterministic() {
        let dir = TempDir::new().unwrap();
        for name in ["c.md", "a.md", "b.md"] {
            fs::write(dir.path().join(name), "---\nstatus: active\n---\n").unwrap();
        }

        let first = scan_vault_with(dir.path(), false).unwrap();
        let second = scan_vault_with(dir.path(), false).unwrap();

        let names: Vec<&str> = first.iter().map(|n| n.name.as_str()).collect();
        assert_eq!(names, vec!["a", "b", "c"]);
        assert_eq!(
            first.iter().map(|n| &n.path).collect::<Vec<_>>(),
            second.iter().map(|n| &n.path).collect::<Vec<_>>()
        );
    }

    #[test]
    fn test_parse_note_with_frontmatter() {
        let temp_dir = TempDir::new().unwrap();
        let test_file = temp_dir.path().join("test.md");

        let content = r#"---
title: Test Note
tags:
  - project
  - important
created_at: "2025-01-01"
---

# Test Note

This is test content."#;

        fs::write(&test_file, content).unwrap();

        let matter = Matter::<YAML>::new();
        let note = parse_note(&test_file, temp_dir.path(), &matter, true).unwrap();

        assert_eq!(note.name, "test");
        assert_eq!(note.ext, "md");
        assert_eq!(note.tags.len(), 2);
        assert!(note.tags.contains(&"project".to_string()));
        assert!(note.metadata.contains_key("title"));
        assert!(note.ctime.is_some());
        assert!(note.mtime.is_some());
    }

    #[test]
    fn test_parse_note_without_frontmatter() {
        let temp_dir = TempDir::new().unwrap();
        let test_file = temp_dir.path().join("plain.md");

        let content = "# Plain Note\n\nNo frontmatter here.";
        fs::write(&test_file, content).unwrap();

        let matter = Matter::<YAML>::new();
        let note = parse_note(&test_file, temp_dir.path(), &matter, true).unwrap();

        assert_eq!(note.name, "plain");
        assert_eq!(note.ext, "md");
        assert_eq!(note.tags.len(), 0);
        assert_eq!(note.metadata.len(), 0);
    }

    #[test]
    fn test_parse_note_nested_folder() {
        let temp_dir = TempDir::new().unwrap();
        let subfolder = temp_dir.path().join("sub/folder");
        fs::create_dir_all(&subfolder).unwrap();

        let test_file = subfolder.join("nested.md");
        let content = "---\ntitle: Nested\n---\n\nContent";
        fs::write(&test_file, content).unwrap();

        let matter = Matter::<YAML>::new();
        let note = parse_note(&test_file, temp_dir.path(), &matter, true).unwrap();

        assert_eq!(note.name, "nested");
        assert_eq!(note.folder, "sub/folder");
    }

    #[test]
    fn test_scan_vault_filters_hidden() {
        let temp_dir = TempDir::new().unwrap();

        // Create visible file with frontmatter
        let visible = temp_dir.path().join("visible.md");
        fs::write(&visible, "---\ntitle: Visible\n---\n\n# Visible").unwrap();

        // Create hidden file
        let hidden_dir = temp_dir.path().join(".hidden");
        fs::create_dir(&hidden_dir).unwrap();
        let hidden = hidden_dir.join("hidden.md");
        fs::write(&hidden, "---\ntitle: Hidden\n---\n\n# Hidden").unwrap();

        let notes = scan_vault_with(temp_dir.path(), true).unwrap();

        // Should only find the visible file, not the hidden one
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].name, "visible");
    }

    #[test]
    fn test_scan_vault_multiple_files() {
        let temp_dir = TempDir::new().unwrap();

        eprintln!("Temp dir: {:?}", temp_dir.path());

        for i in 1..=3 {
            let file = temp_dir.path().join(format!("note{}.md", i));
            eprintln!("Creating: {:?}", file);
            fs::write(
                &file,
                format!("---\ntitle: Note {}\n---\n\n# Note {}", i, i),
            )
            .unwrap();
            assert!(file.exists(), "File should exist: {:?}", file);
        }

        // Create non-markdown file (should be ignored)
        let txt_file = temp_dir.path().join("readme.txt");
        fs::write(&txt_file, "Not markdown").unwrap();

        //  List files to verify
        let entries: Vec<_> = fs::read_dir(temp_dir.path())
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        eprintln!("Files in temp dir: {:?}", entries);

        let notes = scan_vault_with(temp_dir.path(), true).unwrap();

        // Debug: print what we got
        eprintln!("Found {} notes:", notes.len());
        for note in &notes {
            eprintln!("  - {} ({})", note.name, note.path.display());
        }

        assert_eq!(notes.len(), 3, "Expected 3 markdown files");
        assert!(notes.iter().all(|n| n.ext == "md"));
        let names: Vec<String> = notes.iter().map(|n| n.name.clone()).collect();
        assert!(names.contains(&"note1".to_string()));
        assert!(names.contains(&"note2".to_string()));
        assert!(names.contains(&"note3".to_string()));
    }

    #[test]
    fn test_parse_note_with_array_tags() {
        let temp_dir = TempDir::new().unwrap();
        let test_file = temp_dir.path().join("arrays.md");

        let content = r#"---
tags:
  - tag1
  - tag2
  - tag3
authors:
  - Alice
  - Bob
---

Content"#;

        fs::write(&test_file, content).unwrap();

        let matter = Matter::<YAML>::new();
        let note = parse_note(&test_file, temp_dir.path(), &matter, true).unwrap();

        assert_eq!(note.tags.len(), 3);
        assert!(note.tags.contains(&"tag1".to_string()));
        assert!(note.tags.contains(&"tag3".to_string()));
    }

    #[test]
    fn test_parse_note_with_numbers() {
        let temp_dir = TempDir::new().unwrap();
        let test_file = temp_dir.path().join("numbers.md");

        let content = r#"---
priority: 1
score: 95.5
---

Content"#;

        fs::write(&test_file, content).unwrap();

        let matter = Matter::<YAML>::new();
        let note = parse_note(&test_file, temp_dir.path(), &matter, true).unwrap();

        assert!(note.metadata.contains_key("priority"));
        assert!(note.metadata.contains_key("score"));
    }

    #[test]
    fn test_scan_vault_empty_directory() {
        let temp_dir = TempDir::new().unwrap();
        let notes = scan_vault_with(temp_dir.path(), true).unwrap();
        assert_eq!(notes.len(), 0);
    }

    #[test]
    fn test_parse_note_empty_frontmatter() {
        let temp_dir = TempDir::new().unwrap();
        let test_file = temp_dir.path().join("empty.md");

        let content = "---\n---\n\nContent";
        fs::write(&test_file, content).unwrap();

        let matter = Matter::<YAML>::new();
        let note = parse_note(&test_file, temp_dir.path(), &matter, true).unwrap();

        assert_eq!(note.metadata.len(), 0);
        assert_eq!(note.tags.len(), 0);
    }
}
