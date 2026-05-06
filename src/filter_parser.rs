use crate::models::{Filter, FilterExpression, FilterGroup};
use anyhow::{anyhow, Result};
use chrono::{Local, TimeZone};
use regex::Regex;
use std::time::{Duration, SystemTime};

pub fn parse_filter_group(group: &FilterGroup) -> Result<Filter> {
    if let Some(and_filters) = &group.and {
        let filters: Result<Vec<Filter>> = and_filters.iter().map(parse_filter_expression).collect();
        Ok(Filter::And(filters?))
    } else if let Some(or_filters) = &group.or {
        let filters: Result<Vec<Filter>> = or_filters.iter().map(parse_filter_expression).collect();
        Ok(Filter::Or(filters?))
    } else if let Some(not_filters) = &group.not {
        // not: [expr1, expr2] means NOT (expr1 OR expr2) which is (NOT expr1) AND (NOT expr2)
        let filters: Result<Vec<Filter>> = not_filters
            .iter()
            .map(|expr| parse_filter_expression(expr).map(|f| Filter::Not(Box::new(f))))
            .collect();
        Ok(Filter::And(filters?))
    } else {
        // Empty filter group - match everything
        Ok(Filter::And(vec![]))
    }
}

pub fn parse_filter_expression(expr: &FilterExpression) -> Result<Filter> {
    match expr {
        FilterExpression::String(s) => parse_filter_string(s),
        FilterExpression::Not { not } => {
            let inner = parse_filter_expression(not)?;
            Ok(Filter::Not(Box::new(inner)))
        }
        FilterExpression::Group { and, or, not } => {
            if let Some(and_filters) = and {
                let filters: Result<Vec<Filter>> =
                    and_filters.iter().map(parse_filter_expression).collect();
                Ok(Filter::And(filters?))
            } else if let Some(or_filters) = or {
                let filters: Result<Vec<Filter>> =
                    or_filters.iter().map(parse_filter_expression).collect();
                Ok(Filter::Or(filters?))
            } else if let Some(not_filters) = not {
                // not: [expr1, expr2] means NOT (expr1 OR expr2) which is (NOT expr1) AND (NOT expr2)
                let filters: Result<Vec<Filter>> = not_filters
                    .iter()
                    .map(|expr| parse_filter_expression(expr).map(|f| Filter::Not(Box::new(f))))
                    .collect();
                Ok(Filter::And(filters?))
            } else {
                // Empty filter group - match everything
                Ok(Filter::And(vec![]))
            }
        }
    }
}

pub fn parse_filter_string(s: &str) -> Result<Filter> {
    let s = s.trim();

    // Strip "note." or "note[" prefix if present (Obsidian compatibility)
    let s = if s.starts_with("note[") {
        &s[4..]
    } else {
        s.strip_prefix("note.").unwrap_or(s)
    };

    // Handle negation with ! prefix
    if s.starts_with('!') {
        let inner = parse_filter_string(&s[1..])?;
        return Ok(Filter::Not(Box::new(inner)));
    }

    // Pattern for today() comparisons: property >= today()
    let today_cmp_re = Regex::new(r#"^([\w.]+)\s*([><]=?)\s*today\(\)\s*$"#)?;
    if let Some(caps) = today_cmp_re.captures(s) {
        let path = caps.get(1).unwrap().as_str().to_string();
        let op = caps.get(2).unwrap().as_str();

        // Get start of today (midnight) in local timezone
        let today = Local::now().date_naive();
        let start_of_today = Local
            .from_local_datetime(&today.and_hms_opt(0, 0, 0).unwrap())
            .unwrap();
        let time: SystemTime = start_of_today.into();

        return match op {
            ">" => Ok(Filter::GreaterThan { path, time }),
            "<" => Ok(Filter::LessThan { path, time }),
            ">=" => Ok(Filter::GreaterOrEqual { path, time }),
            "<=" => Ok(Filter::LessOrEqual { path, time }),
            _ => Err(anyhow!("Unknown comparison operator: {}", op)),
        };
    }

    // Pattern for time comparisons: property > now() - "2h"
    let time_cmp_re = Regex::new(r#"^([\w.]+)\s*([><]=?)\s*now\(\)\s*-\s*"(\d+)([hdwmy])"\s*$"#)?;
    if let Some(caps) = time_cmp_re.captures(s) {
        let path = caps.get(1).unwrap().as_str().to_string();
        let op = caps.get(2).unwrap().as_str();
        let amount: u64 = caps.get(3).unwrap().as_str().parse()?;
        let unit = caps.get(4).unwrap().as_str();

        let duration = match unit {
            "h" => Duration::from_secs(amount * 3600),
            "d" => Duration::from_secs(amount * 86400),
            "w" => Duration::from_secs(amount * 7 * 86400),
            "m" => Duration::from_secs(amount * 30 * 86400), // Approximate
            "y" => Duration::from_secs(amount * 365 * 86400), // Approximate
            _ => return Err(anyhow!("Unknown time unit: {}", unit)),
        };

        let time = SystemTime::now() - duration;

        return match op {
            ">" => Ok(Filter::GreaterThan { path, time }),
            "<" => Ok(Filter::LessThan { path, time }),
            ">=" => Ok(Filter::GreaterOrEqual { path, time }),
            "<=" => Ok(Filter::LessOrEqual { path, time }),
            _ => Err(anyhow!("Unknown comparison operator: {}", op)),
        };
    }

    // Pattern 1a: ["property"].method("value") - bracket notation with method
    let bracket_method_re = Regex::new(r#"^\["([^"]+)"\]\.(\w+)\(["']([^"']*)["']\)$"#)?;
    if let Some(caps) = bracket_method_re.captures(s) {
        let path = caps.get(1).unwrap().as_str().to_string();
        let method = caps.get(2).unwrap().as_str();
        let value = caps.get(3).unwrap().as_str().to_string();

        return match method {
            "contains" => Ok(Filter::Contains { path, value }),
            "startsWith" => Ok(Filter::StartsWith { path, value }),
            _ => Err(anyhow!("Unknown method: {}", method)),
        };
    }

    // Pattern 1b: property.method("value") or property.method('value')
    // Examples: tags.contains("project"), file.name.startsWith('Daily')
    let method_re = Regex::new(r#"^(\w+(?:\.\w+)*?)\.(\w+)\(["']([^"']*)["']\)$"#)?;
    if let Some(caps) = method_re.captures(s) {
        let path = caps.get(1).unwrap().as_str().to_string();
        let method = caps.get(2).unwrap().as_str();
        let value = caps.get(3).unwrap().as_str().to_string();

        return match method {
            "contains" => Ok(Filter::Contains { path, value }),
            "startsWith" => Ok(Filter::StartsWith { path, value }),
            _ => Err(anyhow!("Unknown method: {}", method)),
        };
    }

    // Pattern 2a-array: ["property"] == ["value"] - bracket notation with array comparison
    // Treat this as a contains check
    let bracket_array_eq_re = Regex::new(r#"^\["([^"]+)"\]\s*==\s*\["([^"]*)"\]\s*$"#)?;
    if let Some(caps) = bracket_array_eq_re.captures(s) {
        let path = caps.get(1).unwrap().as_str().to_string();
        let value = caps.get(2).unwrap().as_str().to_string();
        return Ok(Filter::Contains { path, value });
    }

    // Pattern 2a: ["property"] == "value" - bracket notation with comparison
    let bracket_eq_re = Regex::new(r#"^\["([^"]+)"\]\s*(==|!=)\s*["']([^"']*)["']\s*$"#)?;
    if let Some(caps) = bracket_eq_re.captures(s) {
        let path = caps.get(1).unwrap().as_str().to_string();
        let op = caps.get(2).unwrap().as_str();
        let value = caps.get(3).unwrap().as_str().to_string();

        return match op {
            "==" => Ok(Filter::Equals { path, value }),
            "!=" => Ok(Filter::NotEquals { path, value }),
            _ => unreachable!(),
        };
    }

    // Pattern 2b: property == "value" or property != 'value'
    let eq_re = Regex::new(r#"^(\w+(?:\.\w+)*?)\s*(==|!=)\s*["']([^"']*)["']\s*$"#)?;
    if let Some(caps) = eq_re.captures(s) {
        let path = caps.get(1).unwrap().as_str().to_string();
        let op = caps.get(2).unwrap().as_str();
        let value = caps.get(3).unwrap().as_str().to_string();

        return match op {
            "==" => Ok(Filter::Equals { path, value }),
            "!=" => Ok(Filter::NotEquals { path, value }),
            _ => unreachable!(),
        };
    }

    // Pattern 3: just a property name (existence check)
    let prop_re = Regex::new(r#"^(\w+(?:\.\w+)*)$"#)?;
    if let Some(caps) = prop_re.captures(s) {
        let path = caps.get(1).unwrap().as_str().to_string();
        return Ok(Filter::Exists { path });
    }

    Err(anyhow!("Could not parse filter: {}", s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_equals() {
        let filter = parse_filter_string(r#"file.ext == "md""#).unwrap();
        match filter {
            Filter::Equals { path, value } => {
                assert_eq!(path, "file.ext");
                assert_eq!(value, "md");
            }
            _ => panic!("Expected Equals filter"),
        }
    }

    #[test]
    fn test_parse_not_equals() {
        let filter = parse_filter_string(r#"file.name != "README""#).unwrap();
        match filter {
            Filter::NotEquals { path, value } => {
                assert_eq!(path, "file.name");
                assert_eq!(value, "README");
            }
            _ => panic!("Expected NotEquals filter"),
        }
    }

    #[test]
    fn test_parse_contains() {
        let filter = parse_filter_string(r#"tags.contains("project")"#).unwrap();
        match filter {
            Filter::Contains { path, value } => {
                assert_eq!(path, "tags");
                assert_eq!(value, "project");
            }
            _ => panic!("Expected Contains filter"),
        }
    }

    #[test]
    fn test_parse_starts_with() {
        let filter = parse_filter_string(r#"file.name.startsWith("Daily")"#).unwrap();
        match filter {
            Filter::StartsWith { path, value } => {
                assert_eq!(path, "file.name");
                assert_eq!(value, "Daily");
            }
            _ => panic!("Expected StartsWith filter"),
        }
    }

    #[test]
    fn test_parse_exists() {
        let filter = parse_filter_string("created_at").unwrap();
        match filter {
            Filter::Exists { path } => {
                assert_eq!(path, "created_at");
            }
            _ => panic!("Expected Exists filter"),
        }
    }

    #[test]
    fn test_parse_not() {
        let filter = parse_filter_string(r#"!tags.contains("draft")"#).unwrap();
        match filter {
            Filter::Not(inner) => match *inner {
                Filter::Contains { path, value } => {
                    assert_eq!(path, "tags");
                    assert_eq!(value, "draft");
                }
                _ => panic!("Expected Contains inside Not"),
            },
            _ => panic!("Expected Not filter"),
        }
    }

    #[test]
    fn test_parse_time_greater_than() {
        let filter = parse_filter_string(r#"file.ctime > now() - "2h""#).unwrap();
        match filter {
            Filter::GreaterThan { path, .. } => {
                assert_eq!(path, "file.ctime");
            }
            _ => panic!("Expected GreaterThan filter"),
        }
    }

    #[test]
    fn test_parse_time_less_than() {
        let filter = parse_filter_string(r#"file.mtime < now() - "7d""#).unwrap();
        match filter {
            Filter::LessThan { path, .. } => {
                assert_eq!(path, "file.mtime");
            }
            _ => panic!("Expected LessThan filter"),
        }
    }

    #[test]
    fn test_parse_time_units() {
        // Test hours
        let filter = parse_filter_string(r#"file.ctime > now() - "3h""#).unwrap();
        assert!(matches!(filter, Filter::GreaterThan { .. }));

        // Test days
        let filter = parse_filter_string(r#"file.ctime > now() - "7d""#).unwrap();
        assert!(matches!(filter, Filter::GreaterThan { .. }));

        // Test weeks
        let filter = parse_filter_string(r#"file.ctime > now() - "2w""#).unwrap();
        assert!(matches!(filter, Filter::GreaterThan { .. }));

        // Test months
        let filter = parse_filter_string(r#"file.ctime > now() - "1m""#).unwrap();
        assert!(matches!(filter, Filter::GreaterThan { .. }));

        // Test years
        let filter = parse_filter_string(r#"file.ctime > now() - "1y""#).unwrap();
        assert!(matches!(filter, Filter::GreaterThan { .. }));
    }

    #[test]
    fn test_parse_complex_property_path() {
        let filter = parse_filter_string(r#"file.folder.contains("Projects")"#).unwrap();
        match filter {
            Filter::Contains { path, value } => {
                assert_eq!(path, "file.folder");
                assert_eq!(value, "Projects");
            }
            _ => panic!("Expected Contains filter with complex path"),
        }
    }

    #[test]
    fn test_parse_filter_group_and() {
        let group = FilterGroup {
            and: Some(vec![
                FilterExpression::String(r#"file.ext == "md""#.to_string()),
                FilterExpression::String(r#"tags.contains("project")"#.to_string()),
            ]),
            or: None,
            not: None,
        };

        let filter = parse_filter_group(&group).unwrap();
        match filter {
            Filter::And(filters) => {
                assert_eq!(filters.len(), 2);
                assert!(matches!(filters[0], Filter::Equals { .. }));
                assert!(matches!(filters[1], Filter::Contains { .. }));
            }
            _ => panic!("Expected And filter"),
        }
    }

    #[test]
    fn test_parse_filter_group_or() {
        let group = FilterGroup {
            and: None,
            or: Some(vec![
                FilterExpression::String(r#"tags.contains("urgent")"#.to_string()),
                FilterExpression::String(r#"tags.contains("important")"#.to_string()),
            ]),
            not: None,
        };

        let filter = parse_filter_group(&group).unwrap();
        match filter {
            Filter::Or(filters) => {
                assert_eq!(filters.len(), 2);
            }
            _ => panic!("Expected Or filter"),
        }
    }

    #[test]
    fn test_parse_nested_not() {
        let expr = FilterExpression::Not {
            not: Box::new(FilterExpression::String(
                r#"tags.contains("draft")"#.to_string(),
            )),
        };

        let filter = parse_filter_expression(&expr).unwrap();
        match filter {
            Filter::Not(inner) => {
                assert!(matches!(*inner, Filter::Contains { .. }));
            }
            _ => panic!("Expected Not filter"),
        }
    }

    #[test]
    fn test_parse_empty_filter_group() {
        let group = FilterGroup {
            and: None,
            or: None,
            not: None,
        };

        let filter = parse_filter_group(&group).unwrap();
        match filter {
            Filter::And(filters) => {
                assert_eq!(filters.len(), 0);
            }
            _ => panic!("Expected empty And filter"),
        }
    }

    #[test]
    fn test_invalid_filter_string() {
        let result = parse_filter_string("invalid@#$%");
        assert!(result.is_err());
    }

    #[test]
    fn test_invalid_time_unit() {
        let result = parse_filter_string(r#"file.ctime > now() - "5x""#);
        assert!(result.is_err());
    }

    #[test]
    fn test_note_prefix_stripping() {
        // Test that "note.tags" is treated same as "tags"
        let filter1 = parse_filter_string(r#"note.tags.contains("seeking")"#).unwrap();
        let filter2 = parse_filter_string(r#"tags.contains("seeking")"#).unwrap();

        match (&filter1, &filter2) {
            (Filter::Contains { path: p1, value: v1 }, Filter::Contains { path: p2, value: v2 }) => {
                assert_eq!(p1, p2);
                assert_eq!(v1, v2);
            }
            _ => panic!("Both should be Contains filters with same properties"),
        }
    }

    #[test]
    fn test_note_prefix_various_properties() {
        // Test aliases
        let filter = parse_filter_string(r#"note.aliases.contains("test")"#).unwrap();
        assert!(matches!(filter, Filter::Contains { .. }));

        // Test created_at
        let filter = parse_filter_string("note.created_at").unwrap();
        assert!(matches!(filter, Filter::Exists { .. }));
    }

    #[test]
    fn test_parse_today_greater_or_equal() {
        let filter = parse_filter_string("file.ctime >= today()").unwrap();
        match filter {
            Filter::GreaterOrEqual { path, .. } => {
                assert_eq!(path, "file.ctime");
            }
            _ => panic!("Expected GreaterOrEqual filter"),
        }
    }

    #[test]
    fn test_parse_today_less_than() {
        let filter = parse_filter_string("file.mtime < today()").unwrap();
        match filter {
            Filter::LessThan { path, .. } => {
                assert_eq!(path, "file.mtime");
            }
            _ => panic!("Expected LessThan filter"),
        }
    }

    #[test]
    fn test_parse_today_greater_than() {
        let filter = parse_filter_string("file.ctime > today()").unwrap();
        match filter {
            Filter::GreaterThan { path, .. } => {
                assert_eq!(path, "file.ctime");
            }
            _ => panic!("Expected GreaterThan filter"),
        }
    }

    #[test]
    fn test_parse_today_less_or_equal() {
        let filter = parse_filter_string("file.mtime <= today()").unwrap();
        match filter {
            Filter::LessOrEqual { path, .. } => {
                assert_eq!(path, "file.mtime");
            }
            _ => panic!("Expected LessOrEqual filter"),
        }
    }

    #[test]
    fn test_parse_bracket_notation_contains() {
        let filter = parse_filter_string(r#"["is-a"].contains("Project")"#).unwrap();
        match filter {
            Filter::Contains { path, value } => {
                assert_eq!(path, "is-a");
                assert_eq!(value, "Project");
            }
            _ => panic!("Expected Contains filter"),
        }
    }

    #[test]
    fn test_parse_bracket_notation_equals() {
        let filter = parse_filter_string(r#"["is-a"] == "Project""#).unwrap();
        match filter {
            Filter::Equals { path, value } => {
                assert_eq!(path, "is-a");
                assert_eq!(value, "Project");
            }
            _ => panic!("Expected Equals filter"),
        }
    }

    #[test]
    fn test_parse_bracket_notation_with_note_prefix() {
        let filter = parse_filter_string(r#"note["is-a"].contains("Project")"#).unwrap();
        match filter {
            Filter::Contains { path, value } => {
                assert_eq!(path, "is-a");
                assert_eq!(value, "Project");
            }
            _ => panic!("Expected Contains filter"),
        }
    }

    #[test]
    fn test_parse_single_quotes() {
        let filter = parse_filter_string(r#"tags.contains('project')"#).unwrap();
        match filter {
            Filter::Contains { path, value } => {
                assert_eq!(path, "tags");
                assert_eq!(value, "project");
            }
            _ => panic!("Expected Contains filter"),
        }
    }

    #[test]
    fn test_parse_single_quotes_equals() {
        let filter = parse_filter_string(r#"file.ext == 'md'"#).unwrap();
        match filter {
            Filter::Equals { path, value } => {
                assert_eq!(path, "file.ext");
                assert_eq!(value, "md");
            }
            _ => panic!("Expected Equals filter"),
        }
    }

    #[test]
    fn test_parse_bracket_array_equals() {
        let filter = parse_filter_string(r#"["is-a"] == ["Project"]"#).unwrap();
        match filter {
            Filter::Contains { path, value } => {
                assert_eq!(path, "is-a");
                assert_eq!(value, "Project");
            }
            _ => panic!("Expected Contains filter"),
        }
    }

    #[test]
    fn test_parse_bracket_array_equals_with_note_prefix() {
        let filter = parse_filter_string(r#"note["is-a"] == ["Project"]"#).unwrap();
        match filter {
            Filter::Contains { path, value } => {
                assert_eq!(path, "is-a");
                assert_eq!(value, "Project");
            }
            _ => panic!("Expected Contains filter"),
        }
    }

    #[test]
    fn test_parse_filter_group_not() {
        let group = FilterGroup {
            and: None,
            or: None,
            not: Some(vec![
                FilterExpression::String(r#"tags.contains("done")"#.to_string()),
                FilterExpression::String(r#"file.path.contains("Archive")"#.to_string()),
            ]),
        };

        let filter = parse_filter_group(&group).unwrap();
        match filter {
            Filter::And(filters) => {
                assert_eq!(filters.len(), 2);
                assert!(matches!(filters[0], Filter::Not(_)));
                assert!(matches!(filters[1], Filter::Not(_)));
            }
            _ => panic!("Expected And filter with Not filters inside"),
        }
    }
}