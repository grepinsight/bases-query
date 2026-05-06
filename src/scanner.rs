use crate::models::Note;
use anyhow::Result;
use gray_matter::Matter;
use gray_matter::engine::YAML;
use gray_matter::Pod;
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use walkdir::WalkDir;

pub fn scan_vault(vault_path: &Path) -> Result<Vec<Note>> {
    let mut notes = Vec::new();
    let matter = Matter::<YAML>::new();

    for entry in WalkDir::new(vault_path)
        .follow_links(true)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        let path = entry.path();

        // Skip directories and non-markdown files
        if !path.is_file() {
            continue;
        }

        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("");

        if ext != "md" {
            continue;
        }

        // Skip hidden files and directories (only check relative to vault_path)
        if let Ok(relative) = path.strip_prefix(vault_path) {
            if relative.components().any(|c| {
                c.as_os_str()
                    .to_str()
                    .map(|s| s.starts_with('.'))
                    .unwrap_or(false)
            }) {
                continue;
            }
        }

        match parse_note(path, vault_path, &matter) {
            Ok(note) => notes.push(note),
            Err(_e) => {
                #[cfg(test)]
                eprintln!("Warning: Failed to parse {:?}: {}", path, _e);
            }
        }
    }

    Ok(notes)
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
            let values: Vec<serde_yaml::Value> =
                arr.iter().map(pod_to_yaml_value).collect();
            serde_yaml::Value::Sequence(values)
        }
        Pod::Hash(map) => {
            let mut yaml_map = serde_yaml::Mapping::new();
            for (k, v) in map.iter() {
                yaml_map.insert(
                    serde_yaml::Value::String(k.clone()),
                    pod_to_yaml_value(v),
                );
            }
            serde_yaml::Value::Mapping(yaml_map)
        }
        Pod::Null => serde_yaml::Value::Null,
    }
}

fn parse_note(path: &Path, vault_root: &Path, matter: &Matter<YAML>) -> Result<Note> {
    let content = fs::read_to_string(path)?;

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
        let note = parse_note(&test_file, temp_dir.path(), &matter).unwrap();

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
        let note = parse_note(&test_file, temp_dir.path(), &matter).unwrap();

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
        let note = parse_note(&test_file, temp_dir.path(), &matter).unwrap();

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

        let notes = scan_vault(temp_dir.path()).unwrap();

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
            fs::write(&file, format!("---\ntitle: Note {}\n---\n\n# Note {}", i, i)).unwrap();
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

        let notes = scan_vault(temp_dir.path()).unwrap();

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
        let note = parse_note(&test_file, temp_dir.path(), &matter).unwrap();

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
        let note = parse_note(&test_file, temp_dir.path(), &matter).unwrap();

        assert!(note.metadata.contains_key("priority"));
        assert!(note.metadata.contains_key("score"));
    }

    #[test]
    fn test_scan_vault_empty_directory() {
        let temp_dir = TempDir::new().unwrap();
        let notes = scan_vault(temp_dir.path()).unwrap();
        assert_eq!(notes.len(), 0);
    }

    #[test]
    fn test_parse_note_empty_frontmatter() {
        let temp_dir = TempDir::new().unwrap();
        let test_file = temp_dir.path().join("empty.md");

        let content = "---\n---\n\nContent";
        fs::write(&test_file, content).unwrap();

        let matter = Matter::<YAML>::new();
        let note = parse_note(&test_file, temp_dir.path(), &matter).unwrap();

        assert_eq!(note.metadata.len(), 0);
        assert_eq!(note.tags.len(), 0);
    }
}