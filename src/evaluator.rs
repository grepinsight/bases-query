use crate::models::{Filter, Note, PropertyValue};

/// Compare a property against a filter's literal.
///
/// Returns None when the property is absent, so callers can choose what that
/// means: `==` treats it as no match, `!=` as a match.
///
/// Booleans need their own arm because `as_string` returns None for them, so
/// `owned == true` compared against nothing and matched nothing.
fn property_equals(note: &Note, path: &str, value: &str) -> Option<bool> {
    match note.get_property(path)? {
        PropertyValue::Bool(b) => Some(value.eq_ignore_ascii_case(if b { "true" } else { "false" })),
        prop => prop.as_string().map(|s| s == value),
    }
}

pub fn evaluate_filter(note: &Note, filter: &Filter) -> bool {
    match filter {
        Filter::Equals { path, value } => property_equals(note, path, value).unwrap_or(false),

        // A property that is absent is unequal to any value, which is why the
        // default here is true rather than false.
        Filter::NotEquals { path, value } => !property_equals(note, path, value).unwrap_or(false),

        Filter::Contains { path, value } => note
            .get_property(path)
            .map(|prop| prop.contains(value))
            .unwrap_or(false),

        Filter::StartsWith { path, value } => note
            .get_property(path)
            .map(|prop| prop.starts_with(value))
            .unwrap_or(false),

        Filter::Exists { path } => note.get_property(path).is_some(),

        // A property that is absent or non-numeric fails the comparison rather
        // than erroring: a filter is a question about notes that have the
        // property, not an assertion that every note does.
        Filter::NumberCompare { path, op, value } => note
            .get_property(path)
            .and_then(|prop| prop.as_number())
            .map(|n| op.test(n, *value))
            .unwrap_or(false),

        Filter::GreaterThan { path, time } => note
            .get_property(path)
            .and_then(|prop| prop.as_time())
            .map(|t| t > *time)
            .unwrap_or(false),

        Filter::LessThan { path, time } => note
            .get_property(path)
            .and_then(|prop| prop.as_time())
            .map(|t| t < *time)
            .unwrap_or(false),

        Filter::GreaterOrEqual { path, time } => note
            .get_property(path)
            .and_then(|prop| prop.as_time())
            .map(|t| t >= *time)
            .unwrap_or(false),

        Filter::LessOrEqual { path, time } => note
            .get_property(path)
            .and_then(|prop| prop.as_time())
            .map(|t| t <= *time)
            .unwrap_or(false),

        Filter::Not(inner) => !evaluate_filter(note, inner),

        Filter::And(filters) => filters.iter().all(|f| evaluate_filter(note, f)),

        Filter::Or(filters) => filters.iter().any(|f| evaluate_filter(note, f)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note_with(key: &str, value: serde_yaml::Value) -> Note {
        let mut metadata: HashMap<String, serde_yaml::Value> = HashMap::new();
        metadata.insert(key.to_string(), value);
        Note {
            path: PathBuf::from("/v/n.md"),
            name: "n".to_string(),
            folder: String::new(),
            ext: "md".to_string(),
            content: String::new(),
            metadata,
            tags: vec![],
            ctime: None,
            mtime: None,
        }
    }

    /// `PropertyValue::as_string` returns None for a boolean, so a parsed
    /// `owned == true` still matched nothing until equality learned about bools.
    #[test]
    fn a_boolean_property_compares_equal_to_true() {
        let note = note_with("owned", serde_yaml::Value::Bool(true));
        let filter = Filter::Equals {
            path: "owned".to_string(),
            value: "true".to_string(),
        };
        assert!(evaluate_filter(&note, &filter));
    }

    #[test]
    fn a_false_property_does_not_compare_equal_to_true() {
        let note = note_with("owned", serde_yaml::Value::Bool(false));
        let filter = Filter::Equals {
            path: "owned".to_string(),
            value: "true".to_string(),
        };
        assert!(!evaluate_filter(&note, &filter));
    }

    #[test]
    fn a_false_property_compares_equal_to_false() {
        let note = note_with("owned", serde_yaml::Value::Bool(false));
        let filter = Filter::Equals {
            path: "owned".to_string(),
            value: "false".to_string(),
        };
        assert!(evaluate_filter(&note, &filter));
    }

    #[test]
    fn a_boolean_property_compares_unequal_correctly() {
        let note = note_with("owned", serde_yaml::Value::Bool(true));
        let filter = Filter::NotEquals {
            path: "owned".to_string(),
            value: "false".to_string(),
        };
        assert!(evaluate_filter(&note, &filter));
    }

    /// An explicitly empty field is not a set field. Without this, a YAML null
    /// fell through to the debug-format catch-all and became the string "Null",
    /// so `deadline != null` matched every note that declared an empty deadline.
    #[test]
    fn an_explicit_yaml_null_does_not_exist() {
        let note = note_with("deadline", serde_yaml::Value::Null);
        let filter = Filter::Exists {
            path: "deadline".to_string(),
        };
        assert!(!evaluate_filter(&note, &filter));
    }

    #[test]
    fn a_set_property_does_exist() {
        let note = note_with("deadline", serde_yaml::Value::String("2026-01-01".into()));
        let filter = Filter::Exists {
            path: "deadline".to_string(),
        };
        assert!(evaluate_filter(&note, &filter));
    }
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::time::{Duration, SystemTime};

    fn create_test_note() -> Note {
        let mut metadata = HashMap::new();
        metadata.insert(
            "created_at".to_string(),
            serde_yaml::Value::String("2025-01-01".to_string()),
        );
        metadata.insert(
            "priority".to_string(),
            serde_yaml::Value::Number(1.into()),
        );

        Note {
            path: PathBuf::from("test.md"),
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
    fn test_equals_true() {
        let note = create_test_note();
        let filter = Filter::Equals {
            path: "file.ext".to_string(),
            value: "md".to_string(),
        };
        assert!(evaluate_filter(&note, &filter));
    }

    #[test]
    fn test_equals_false() {
        let note = create_test_note();
        let filter = Filter::Equals {
            path: "file.ext".to_string(),
            value: "txt".to_string(),
        };
        assert!(!evaluate_filter(&note, &filter));
    }

    #[test]
    fn test_not_equals() {
        let note = create_test_note();
        let filter = Filter::NotEquals {
            path: "file.name".to_string(),
            value: "README".to_string(),
        };
        assert!(evaluate_filter(&note, &filter));
    }

    #[test]
    fn test_contains_tag_present() {
        let note = create_test_note();
        let filter = Filter::Contains {
            path: "tags".to_string(),
            value: "project".to_string(),
        };
        assert!(evaluate_filter(&note, &filter));
    }

    #[test]
    fn test_contains_tag_absent() {
        let note = create_test_note();
        let filter = Filter::Contains {
            path: "tags".to_string(),
            value: "nonexistent".to_string(),
        };
        assert!(!evaluate_filter(&note, &filter));
    }

    #[test]
    fn test_starts_with_true() {
        let note = create_test_note();
        let filter = Filter::StartsWith {
            path: "file.name".to_string(),
            value: "te".to_string(),
        };
        assert!(evaluate_filter(&note, &filter));
    }

    #[test]
    fn test_starts_with_false() {
        let note = create_test_note();
        let filter = Filter::StartsWith {
            path: "file.name".to_string(),
            value: "xy".to_string(),
        };
        assert!(!evaluate_filter(&note, &filter));
    }

    #[test]
    fn test_exists_present() {
        let note = create_test_note();
        let filter = Filter::Exists {
            path: "created_at".to_string(),
        };
        assert!(evaluate_filter(&note, &filter));
    }

    #[test]
    fn test_exists_absent() {
        let note = create_test_note();
        let filter = Filter::Exists {
            path: "nonexistent_field".to_string(),
        };
        assert!(!evaluate_filter(&note, &filter));
    }

    #[test]
    fn test_time_greater_than_recent() {
        let note = create_test_note();
        let one_hour_ago = SystemTime::now() - Duration::from_secs(3600);
        let filter = Filter::GreaterThan {
            path: "file.ctime".to_string(),
            time: one_hour_ago,
        };
        assert!(evaluate_filter(&note, &filter));
    }

    #[test]
    fn test_time_greater_than_old() {
        let note = create_test_note();
        let future = SystemTime::now() + Duration::from_secs(3600);
        let filter = Filter::GreaterThan {
            path: "file.ctime".to_string(),
            time: future,
        };
        assert!(!evaluate_filter(&note, &filter));
    }

    #[test]
    fn test_time_less_than() {
        let note = create_test_note();
        let future = SystemTime::now() + Duration::from_secs(3600);
        let filter = Filter::LessThan {
            path: "file.ctime".to_string(),
            time: future,
        };
        assert!(evaluate_filter(&note, &filter));
    }

    #[test]
    fn test_not_filter() {
        let note = create_test_note();
        let filter = Filter::Not(Box::new(Filter::Contains {
            path: "tags".to_string(),
            value: "draft".to_string(),
        }));
        assert!(evaluate_filter(&note, &filter));
    }

    #[test]
    fn test_and_all_true() {
        let note = create_test_note();
        let filter = Filter::And(vec![
            Filter::Equals {
                path: "file.ext".to_string(),
                value: "md".to_string(),
            },
            Filter::Contains {
                path: "tags".to_string(),
                value: "project".to_string(),
            },
        ]);
        assert!(evaluate_filter(&note, &filter));
    }

    #[test]
    fn test_and_one_false() {
        let note = create_test_note();
        let filter = Filter::And(vec![
            Filter::Equals {
                path: "file.ext".to_string(),
                value: "md".to_string(),
            },
            Filter::Contains {
                path: "tags".to_string(),
                value: "nonexistent".to_string(),
            },
        ]);
        assert!(!evaluate_filter(&note, &filter));
    }

    #[test]
    fn test_or_one_true() {
        let note = create_test_note();
        let filter = Filter::Or(vec![
            Filter::Contains {
                path: "tags".to_string(),
                value: "nonexistent".to_string(),
            },
            Filter::Contains {
                path: "tags".to_string(),
                value: "project".to_string(),
            },
        ]);
        assert!(evaluate_filter(&note, &filter));
    }

    #[test]
    fn test_or_all_false() {
        let note = create_test_note();
        let filter = Filter::Or(vec![
            Filter::Contains {
                path: "tags".to_string(),
                value: "nonexistent1".to_string(),
            },
            Filter::Contains {
                path: "tags".to_string(),
                value: "nonexistent2".to_string(),
            },
        ]);
        assert!(!evaluate_filter(&note, &filter));
    }

    #[test]
    fn test_empty_and_filter() {
        let note = create_test_note();
        let filter = Filter::And(vec![]);
        assert!(evaluate_filter(&note, &filter));
    }

    #[test]
    fn test_empty_or_filter() {
        let note = create_test_note();
        let filter = Filter::Or(vec![]);
        assert!(!evaluate_filter(&note, &filter));
    }

    #[test]
    fn test_nested_filters() {
        let note = create_test_note();
        let filter = Filter::And(vec![
            Filter::Equals {
                path: "file.ext".to_string(),
                value: "md".to_string(),
            },
            Filter::Or(vec![
                Filter::Contains {
                    path: "tags".to_string(),
                    value: "urgent".to_string(),
                },
                Filter::Contains {
                    path: "tags".to_string(),
                    value: "important".to_string(),
                },
            ]),
        ]);
        assert!(evaluate_filter(&note, &filter));
    }

    #[test]
    fn test_archive_tag_exclusion() {
        // Regression test for "Project - Lab Rinse" appearing when it shouldn't
        let mut metadata = HashMap::new();
        let note = Note {
            path: PathBuf::from("Project - Lab Rinse.md"),
            name: "Project - Lab Rinse".to_string(),
            folder: "folder".to_string(),
            ext: "md".to_string(),
            content: "content".to_string(),
            metadata,
            tags: vec!["archive".to_string()],
            ctime: Some(SystemTime::now()),
            mtime: Some(SystemTime::now()),
        };

        // The filter structure from Projects.base:
        // AND[
        //   file.ext == "md",
        //   AND[
        //     OR[startsWith("Project -")],
        //     NOT[tags.contains('archive')]
        //   ]
        // ]
        let filter = Filter::And(vec![
            Filter::Equals {
                path: "file.ext".to_string(),
                value: "md".to_string(),
            },
            Filter::And(vec![
                Filter::Or(vec![
                    Filter::StartsWith {
                        path: "file.name".to_string(),
                        value: "Project -".to_string(),
                    },
                ]),
                Filter::Not(Box::new(Filter::Contains {
                    path: "tags".to_string(),
                    value: "archive".to_string(),
                })),
            ]),
        ]);

        // Should be false because archive tag is present
        assert!(!evaluate_filter(&note, &filter));
    }
}