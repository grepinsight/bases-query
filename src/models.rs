use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::SystemTime;

#[cfg(test)]
#[path = "models_test.rs"]
mod models_test;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CompareOp {
    GreaterThan,
    LessThan,
    GreaterOrEqual,
    LessOrEqual,
}

impl CompareOp {
    pub fn parse(op: &str) -> Option<Self> {
        match op {
            ">" => Some(Self::GreaterThan),
            "<" => Some(Self::LessThan),
            ">=" => Some(Self::GreaterOrEqual),
            "<=" => Some(Self::LessOrEqual),
            _ => None,
        }
    }

    pub fn test(&self, left: f64, right: f64) -> bool {
        match self {
            Self::GreaterThan => left > right,
            Self::LessThan => left < right,
            Self::GreaterOrEqual => left >= right,
            Self::LessOrEqual => left <= right,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Base {
    #[serde(default)]
    pub filters: FilterGroup,
    #[serde(default)]
    pub views: Vec<View>,
    #[serde(default)]
    pub order: Vec<String>,
    /// `formulas:` block: name to expression, shown by `formula.<name>`
    /// columns. Kept as raw YAML so a malformed entry costs its own column,
    /// not the whole base.
    #[serde(default)]
    pub formulas: HashMap<String, serde_yaml::Value>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct FilterGroup {
    #[serde(default)]
    pub and: Option<Vec<FilterExpression>>,
    #[serde(default)]
    pub or: Option<Vec<FilterExpression>>,
    #[serde(default)]
    pub not: Option<Vec<FilterExpression>>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(untagged)]
pub enum FilterExpression {
    String(String),
    Not {
        not: Box<FilterExpression>,
    },
    Group {
        and: Option<Vec<FilterExpression>>,
        or: Option<Vec<FilterExpression>>,
        not: Option<Vec<FilterExpression>>,
    },
}

#[derive(Debug, Clone)]
pub enum Filter {
    Equals {
        path: String,
        value: String,
    },
    NotEquals {
        path: String,
        value: String,
    },
    Contains {
        path: String,
        value: String,
    },
    StartsWith {
        path: String,
        value: String,
    },
    Exists {
        path: String,
    },
    /// Numeric comparison against a frontmatter property.
    NumberCompare {
        path: String,
        op: CompareOp,
        value: f64,
    },
    GreaterThan {
        path: String,
        time: SystemTime,
    },
    LessThan {
        path: String,
        time: SystemTime,
    },
    GreaterOrEqual {
        path: String,
        time: SystemTime,
    },
    LessOrEqual {
        path: String,
        time: SystemTime,
    },
    Not(Box<Filter>),
    And(Vec<Filter>),
    Or(Vec<Filter>),
}

/// Every `file.*` field `Note::get_property` answers. A typo'd field parses and
/// then matches nothing, so ad-hoc filters are checked against this list.
pub const FILE_FIELDS: &[&str] = &["name", "folder", "ext", "path", "ctime", "mtime", "content"];

impl Filter {
    /// Every property path the filter reads, including inside groups.
    pub fn paths(&self) -> Vec<&str> {
        match self {
            Filter::Equals { path, .. }
            | Filter::NotEquals { path, .. }
            | Filter::Contains { path, .. }
            | Filter::StartsWith { path, .. }
            | Filter::Exists { path }
            | Filter::NumberCompare { path, .. }
            | Filter::GreaterThan { path, .. }
            | Filter::LessThan { path, .. }
            | Filter::GreaterOrEqual { path, .. }
            | Filter::LessOrEqual { path, .. } => vec![path.as_str()],
            Filter::Not(inner) => inner.paths(),
            Filter::And(parts) | Filter::Or(parts) => {
                parts.iter().flat_map(Filter::paths).collect()
            }
        }
    }

    /// Whether evaluating this filter needs note bodies, which are the
    /// expensive part of a vault scan.
    pub fn reads_content(&self) -> bool {
        self.paths().contains(&"file.content")
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct View {
    #[serde(rename = "type")]
    pub view_type: String,
    pub name: String,
    #[serde(default)]
    pub order: Vec<String>,
    #[serde(default)]
    pub sort: Vec<Sort>,
    #[serde(default)]
    pub filters: Option<FilterGroup>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Sort {
    pub property: String,
    #[serde(default)]
    pub direction: SortDirection,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(rename_all = "UPPERCASE")]
pub enum SortDirection {
    #[default]
    ASC,
    DESC,
}

#[derive(Debug, Clone)]
pub struct Note {
    pub path: PathBuf,
    pub name: String,
    pub folder: String,
    pub ext: String,
    pub content: String,
    pub metadata: HashMap<String, serde_yaml::Value>,
    pub tags: Vec<String>,
    pub ctime: Option<SystemTime>,
    pub mtime: Option<SystemTime>,
}

impl Note {
    pub fn get_property(&self, path: &str) -> Option<PropertyValue> {
        // Handle file.* properties
        if path.starts_with("file.") {
            let prop = &path[5..];
            return match prop {
                "name" => Some(PropertyValue::String(self.name.clone())),
                "folder" => Some(PropertyValue::String(self.folder.clone())),
                "ext" => Some(PropertyValue::String(self.ext.clone())),
                "path" => Some(PropertyValue::String(
                    self.path.to_string_lossy().to_string(),
                )),
                "ctime" => self.ctime.map(PropertyValue::Time),
                "mtime" => self.mtime.map(PropertyValue::Time),
                // Not a Bases field: our addition for body search. Empty unless
                // the scan was asked to read bodies (see `Filter::reads_content`).
                "content" => Some(PropertyValue::String(self.content.clone())),
                _ => None,
            };
        }

        // Handle tags
        if path == "tags" {
            return Some(PropertyValue::Array(self.tags.clone()));
        }

        // Handle frontmatter properties
        self.metadata.get(path).and_then(|v| match v {
            // An explicitly empty field is not a set field. Without this arm a
            // null falls through to the debug-format catch-all below and
            // becomes the string "Null", which then satisfies an existence
            // check and compares unequal to everything.
            serde_yaml::Value::Null => None,
            serde_yaml::Value::String(s) => {
                // Try to parse as a date/time if it looks like a date
                // Support formats: YYYY-MM-DD, YYYY-MM-DDTHH:MM:SS, ISO 8601 with timezone
                if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(s) {
                    // ISO 8601 with timezone (e.g., "2025-09-29T22:13:56+09:00")
                    Some(PropertyValue::Time(dt.into()))
                } else if let Ok(dt) = chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d") {
                    // Date only (e.g., "2025-09-30")
                    let datetime = dt.and_hms_opt(0, 0, 0)?;
                    let utc_datetime = chrono::DateTime::<chrono::Utc>::from_naive_utc_and_offset(
                        datetime,
                        chrono::Utc,
                    );
                    Some(PropertyValue::Time(utc_datetime.into()))
                } else if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S")
                {
                    // DateTime without timezone (e.g., "2025-09-29T22:13:56")
                    let utc_datetime =
                        chrono::DateTime::<chrono::Utc>::from_naive_utc_and_offset(dt, chrono::Utc);
                    Some(PropertyValue::Time(utc_datetime.into()))
                } else if let Ok(num) = s.parse::<i64>() {
                    // Unix timestamp
                    let dt = chrono::DateTime::from_timestamp(num, 0)?;
                    Some(PropertyValue::Time(dt.into()))
                } else {
                    // Regular string
                    Some(PropertyValue::String(s.clone()))
                }
            }
            serde_yaml::Value::Sequence(seq) => {
                let strings: Vec<String> = seq
                    .iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect();
                Some(PropertyValue::Array(strings))
            }
            serde_yaml::Value::Bool(b) => Some(PropertyValue::Bool(*b)),
            serde_yaml::Value::Number(n) => {
                // Try to parse as timestamp if it's a large number
                if let Some(i) = n.as_i64() {
                    if i > 1000000000 && i < 10000000000 {
                        // Looks like a Unix timestamp (between 2001 and 2286)
                        if let Some(dt) = chrono::DateTime::from_timestamp(i, 0) {
                            return Some(PropertyValue::Time(dt.into()));
                        }
                    }
                }
                Some(PropertyValue::String(n.to_string()))
            }
            _ => Some(PropertyValue::String(format!("{:?}", v))),
        })
    }
}

#[derive(Debug, Clone)]
pub enum PropertyValue {
    String(String),
    Array(Vec<String>),
    Bool(bool),
    Time(SystemTime),
}

impl PropertyValue {
    pub fn as_string(&self) -> Option<String> {
        match self {
            PropertyValue::String(s) => Some(s.clone()),
            PropertyValue::Time(t) => {
                use chrono::{DateTime, Utc};
                let dt: DateTime<Utc> = (*t).into();
                Some(dt.format("%Y-%m-%d %H:%M:%S").to_string())
            }
            _ => None,
        }
    }

    #[allow(dead_code)]
    pub fn as_array(&self) -> Option<&[String]> {
        match self {
            PropertyValue::Array(a) => Some(a),
            _ => None,
        }
    }

    /// The property as a number, if it reads as one.
    ///
    /// Numbers arrive from frontmatter as strings (serde_yaml numbers are
    /// stringified upstream), so this parses rather than pattern-matching.
    pub fn as_number(&self) -> Option<f64> {
        match self {
            PropertyValue::String(s) => s.trim().parse().ok(),
            PropertyValue::Bool(_) | PropertyValue::Array(_) | PropertyValue::Time(_) => None,
        }
    }

    pub fn as_time(&self) -> Option<SystemTime> {
        match self {
            PropertyValue::Time(t) => Some(*t),
            _ => None,
        }
    }

    pub fn contains(&self, value: &str) -> bool {
        match self {
            PropertyValue::String(s) => s.contains(value),
            PropertyValue::Array(arr) => arr.iter().any(|s| s == value),
            PropertyValue::Bool(_) => false,
            PropertyValue::Time(_) => false,
        }
    }

    pub fn starts_with(&self, value: &str) -> bool {
        match self {
            PropertyValue::String(s) => s.starts_with(value),
            _ => false,
        }
    }
}
