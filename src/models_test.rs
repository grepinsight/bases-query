use crate::models::*;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[cfg(test)]
mod property_value_tests {
    use super::*;

    #[test]
    fn test_as_string_from_string() {
        let val = PropertyValue::String("test".to_string());
        assert_eq!(val.as_string(), Some("test".to_string()));
    }

    #[test]
    fn test_as_string_from_time() {
        // A fixed instant, not `SystemTime::now()`: the assertion is about the
        // `%Y-%m-%d %H:%M:%S` rendering, so the input must not drift with the
        // wall clock. (The previous version pinned the literal year 2025 against
        // `now()` and started failing on 2026-01-01.)
        let time = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let val = PropertyValue::Time(time);
        assert_eq!(val.as_string(), Some("2023-11-14 22:13:20".to_string()));
    }

    #[test]
    fn test_as_string_from_array() {
        let val = PropertyValue::Array(vec!["a".to_string(), "b".to_string()]);
        assert_eq!(val.as_string(), None);
    }

    #[test]
    fn test_as_array_from_array() {
        let val = PropertyValue::Array(vec!["a".to_string(), "b".to_string()]);
        assert_eq!(
            val.as_array(),
            Some(&["a".to_string(), "b".to_string()][..])
        );
    }

    #[test]
    fn test_as_array_from_string() {
        let val = PropertyValue::String("test".to_string());
        assert_eq!(val.as_array(), None);
    }

    #[test]
    fn test_as_time_from_time() {
        let time = SystemTime::now();
        let val = PropertyValue::Time(time);
        assert_eq!(val.as_time(), Some(time));
    }

    #[test]
    fn test_as_time_from_string() {
        let val = PropertyValue::String("test".to_string());
        assert_eq!(val.as_time(), None);
    }

    #[test]
    fn test_contains_string_present() {
        let val = PropertyValue::String("hello world".to_string());
        assert!(val.contains("world"));
    }

    #[test]
    fn test_contains_string_absent() {
        let val = PropertyValue::String("hello world".to_string());
        assert!(!val.contains("xyz"));
    }

    #[test]
    fn test_contains_array_exact_match() {
        let val = PropertyValue::Array(vec!["tag1".to_string(), "tag2".to_string()]);
        assert!(val.contains("tag1"));
    }

    #[test]
    fn test_contains_array_no_partial_match() {
        // Array contains should only do exact matching, not substring matching
        // This matches Obsidian's behavior
        let val = PropertyValue::Array(vec!["important-task".to_string()]);
        assert!(!val.contains("important")); // Substring doesn't match
        assert!(val.contains("important-task")); // Exact match works
    }

    #[test]
    fn test_contains_array_no_match() {
        let val = PropertyValue::Array(vec!["tag1".to_string(), "tag2".to_string()]);
        assert!(!val.contains("tag3"));
    }

    #[test]
    fn test_contains_array_project_substring_regression() {
        // Regression test: tags like "01-projects/titan" should NOT match "project"
        // This was causing bases-query to show more results than Obsidian
        let val = PropertyValue::Array(vec!["01-projects/titan/trainguard".to_string()]);
        assert!(!val.contains("project")); // Substring in path should not match

        let val2 = PropertyValue::Array(vec!["project".to_string()]);
        assert!(val2.contains("project")); // Exact match should work
    }

    #[test]
    fn test_starts_with_string_true() {
        let val = PropertyValue::String("hello world".to_string());
        assert!(val.starts_with("hello"));
    }

    #[test]
    fn test_starts_with_string_false() {
        let val = PropertyValue::String("hello world".to_string());
        assert!(!val.starts_with("world"));
    }

    #[test]
    fn test_starts_with_non_string() {
        let val = PropertyValue::Array(vec!["test".to_string()]);
        assert!(!val.starts_with("test"));
    }
}

#[cfg(test)]
mod note_tests {
    use super::*;

    fn create_test_note() -> Note {
        let mut metadata = HashMap::new();
        metadata.insert(
            "title".to_string(),
            serde_yaml::Value::String("Test Note".to_string()),
        );
        metadata.insert("priority".to_string(), serde_yaml::Value::Number(1.into()));

        Note {
            path: PathBuf::from("/vault/folder/test.md"),
            name: "test".to_string(),
            folder: "folder".to_string(),
            ext: "md".to_string(),
            content: "content".to_string(),
            metadata,
            tags: vec!["project".to_string(), "important".to_string()],
            ctime: Some(SystemTime::now()),
            mtime: Some(SystemTime::now()),
        }
    }

    #[test]
    fn test_get_property_file_name() {
        let note = create_test_note();
        let prop = note.get_property("file.name").unwrap();
        assert_eq!(prop.as_string(), Some("test".to_string()));
    }

    #[test]
    fn test_get_property_file_folder() {
        let note = create_test_note();
        let prop = note.get_property("file.folder").unwrap();
        assert_eq!(prop.as_string(), Some("folder".to_string()));
    }

    #[test]
    fn test_get_property_file_ext() {
        let note = create_test_note();
        let prop = note.get_property("file.ext").unwrap();
        assert_eq!(prop.as_string(), Some("md".to_string()));
    }

    #[test]
    fn test_get_property_file_path() {
        let note = create_test_note();
        let prop = note.get_property("file.path").unwrap();
        assert!(prop.as_string().unwrap().contains("test.md"));
    }

    #[test]
    fn test_get_property_file_ctime() {
        let note = create_test_note();
        let prop = note.get_property("file.ctime");
        assert!(prop.is_some());
        assert!(matches!(prop.unwrap(), PropertyValue::Time(_)));
    }

    #[test]
    fn test_get_property_file_mtime() {
        let note = create_test_note();
        let prop = note.get_property("file.mtime");
        assert!(prop.is_some());
        assert!(matches!(prop.unwrap(), PropertyValue::Time(_)));
    }

    #[test]
    fn test_get_property_tags() {
        let note = create_test_note();
        let prop = note.get_property("tags").unwrap();
        let tags = prop.as_array().unwrap();
        assert_eq!(tags.len(), 2);
        assert!(tags.contains(&"project".to_string()));
        assert!(tags.contains(&"important".to_string()));
    }

    #[test]
    fn test_get_property_frontmatter_string() {
        let note = create_test_note();
        let prop = note.get_property("title").unwrap();
        assert_eq!(prop.as_string(), Some("Test Note".to_string()));
    }

    #[test]
    fn test_get_property_frontmatter_number() {
        let note = create_test_note();
        let prop = note.get_property("priority").unwrap();
        assert!(prop.as_string().is_some()); // Numbers are converted to strings
    }

    #[test]
    fn test_get_property_nonexistent() {
        let note = create_test_note();
        let prop = note.get_property("nonexistent_field");
        assert!(prop.is_none());
    }

    #[test]
    fn test_get_property_file_content_is_the_body() {
        let mut note = create_test_note();
        note.content = "The NFC tag sits under the sharpie cap.".to_string();
        let prop = note.get_property("file.content").unwrap();
        assert_eq!(prop.as_string().unwrap(), note.content);
    }

    #[test]
    fn test_filter_reads_content_only_when_it_names_file_content() {
        let body = Filter::Contains {
            path: "file.content".into(),
            value: "NFC".into(),
        };
        let tag = Filter::Contains {
            path: "tags".into(),
            value: "magic".into(),
        };
        let nested = Filter::And(vec![tag.clone(), Filter::Not(Box::new(body.clone()))]);
        assert!(body.reads_content());
        assert!(nested.reads_content());
        assert!(!tag.reads_content());
    }

    #[test]
    fn test_get_property_invalid_file_property() {
        let note = create_test_note();
        let prop = note.get_property("file.invalid");
        assert!(prop.is_none());
    }
}

#[cfg(test)]
mod filter_expression_tests {
    use super::*;

    #[test]
    fn test_deserialize_simple_filter() {
        let yaml = r#"
filters:
  and:
    - file.ext == "md"
"#;
        let result: Result<Base, _> = serde_yaml::from_str(yaml);
        assert!(result.is_ok(), "Failed to deserialize: {:?}", result.err());
    }

    #[test]
    fn test_deserialize_array_comparison_filter() {
        let yaml = r#"
filters:
  and:
    - note["is-a"] == ["Project"]
"#;
        // First, check what the raw YAML looks like
        let raw_value: serde_yaml::Value = serde_yaml::from_str(yaml).unwrap();
        println!("Raw YAML value: {:#?}", raw_value);

        let result: Result<Base, _> = serde_yaml::from_str(yaml);
        match &result {
            Ok(base) => println!("Deserialized successfully: {:#?}", base.filters),
            Err(e) => println!("Failed to deserialize: {}", e),
        }
        assert!(
            result.is_ok(),
            "Failed to deserialize array comparison filter: {:?}",
            result.err()
        );
    }
}
