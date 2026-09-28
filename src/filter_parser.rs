use crate::models::{CompareOp, Filter, FilterExpression, FilterGroup, FILE_FIELDS};
use anyhow::{anyhow, Result};
use chrono::{Local, TimeZone};
use regex::Regex;
use std::time::{Duration, SystemTime};

pub fn parse_filter_group(group: &FilterGroup) -> Result<Filter> {
    if let Some(and_filters) = &group.and {
        let filters: Result<Vec<Filter>> =
            and_filters.iter().map(parse_filter_expression).collect();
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

/// Build the filter given on the command line: every `--where` must hold, and
/// at least one `--any` must hold when any are given. `None` means no filter.
pub fn parse_cli_filters(where_exprs: &[String], any_exprs: &[String]) -> Result<Option<Filter>> {
    let parse_all = |flag: &str, exprs: &[String]| -> Result<Vec<Filter>> {
        exprs
            .iter()
            .map(|e| parse_cli_expression(flag, e))
            .collect()
    };
    let mut parts = parse_all("--where", where_exprs)?;
    if !any_exprs.is_empty() {
        parts.push(Filter::Or(parse_all("--any", any_exprs)?));
    }
    Ok((!parts.is_empty()).then_some(Filter::And(parts)))
}

fn parse_cli_expression(flag: &str, expr: &str) -> Result<Filter> {
    let filter = parse_filter_string(expr)
        .map_err(|e| anyhow!("{flag} '{expr}': {e}. Use Bases syntax, e.g. status == \"draft\" or tags.contains(\"x\")"))?;
    if let Some(bad) = filter.paths().into_iter().find(|p| {
        p.strip_prefix("file.")
            .is_some_and(|f| !FILE_FIELDS.contains(&f))
    }) {
        let valid: Vec<String> = FILE_FIELDS.iter().map(|f| format!("file.{f}")).collect();
        return Err(anyhow!(
            "{flag} '{expr}': unknown field {bad}. Valid file fields: {}",
            valid.join(", ")
        ));
    }
    Ok(filter)
}

/// The value from a quoted-string capture.
///
/// Every quoted pattern offers two alternatives, `"..."` and `'...'`, so the
/// closing quote has to match the opening one. A single `["']` class matches
/// them crosswise and truncates any value containing the other quote, which is
/// how `file.name == "Don't Sit Too Much"` failed to parse at all.
fn quoted_value(caps: &regex::Captures) -> String {
    let n = caps.len();
    caps.get(n - 2)
        .or_else(|| caps.get(n - 1))
        .map(|m| m.as_str().to_string())
        .unwrap_or_default()
}

/// Obsidian's duration suffixes. Months and years are nominal.
fn duration_for(amount: u64, unit: &str) -> Result<Duration> {
    Ok(match unit {
        "h" => Duration::from_secs(amount * 3600),
        "d" => Duration::from_secs(amount * 86400),
        "w" => Duration::from_secs(amount * 7 * 86400),
        "m" => Duration::from_secs(amount * 30 * 86400),
        "y" => Duration::from_secs(amount * 365 * 86400),
        _ => return Err(anyhow!("Unknown time unit: {}", unit)),
    })
}

pub fn parse_filter_string(s: &str) -> Result<Filter> {
    let s = s.trim();

    // Strip "note." or "note[" prefix if present (Obsidian compatibility)
    let s = if s.starts_with("note[") {
        &s[4..]
    } else {
        s.strip_prefix("note.").unwrap_or(s)
    };

    // `list(x)` casts a property to a list. Tags already are one, so for
    // filtering the cast is a no-op and the inner property is what matters.
    let list_cast_re = Regex::new(r#"^list\(([\w.]+)\)(.*)$"#)?;
    let unwrapped;
    let s = if let Some(caps) = list_cast_re.captures(s) {
        unwrapped = format!(
            "{}{}",
            caps.get(1).unwrap().as_str(),
            caps.get(2).unwrap().as_str()
        );
        unwrapped.as_str()
    } else {
        s
    };

    // Handle negation with ! prefix
    if s.starts_with('!') {
        let inner = parse_filter_string(&s[1..])?;
        return Ok(Filter::Not(Box::new(inner)));
    }

    // Pattern for today() comparisons, with an optional offset:
    //   property >= today()
    //   property >= today() - "1d"
    let today_cmp_re =
        Regex::new(r#"^([\w.]+)\s*([><]=?)\s*today\(\)(?:\s*-\s*"(\d+)([hdwmy])")?\s*$"#)?;
    if let Some(caps) = today_cmp_re.captures(s) {
        let path = caps.get(1).unwrap().as_str().to_string();
        let op = caps.get(2).unwrap().as_str();

        // Get start of today (midnight) in local timezone
        let today = Local::now().date_naive();
        let start_of_today = Local
            .from_local_datetime(&today.and_hms_opt(0, 0, 0).unwrap())
            .unwrap();
        let mut time: SystemTime = start_of_today.into();

        // `today() - "1d"` means midnight yesterday, so the offset shifts the
        // boundary rather than the current instant.
        if let (Some(amount), Some(unit)) = (caps.get(3), caps.get(4)) {
            let amount: u64 = amount.as_str().parse()?;
            time -= duration_for(amount, unit.as_str())?;
        }

        return match op {
            ">" => Ok(Filter::GreaterThan { path, time }),
            "<" => Ok(Filter::LessThan { path, time }),
            ">=" => Ok(Filter::GreaterOrEqual { path, time }),
            "<=" => Ok(Filter::LessOrEqual { path, time }),
            _ => Err(anyhow!("Unknown comparison operator: {}", op)),
        };
    }

    // Pattern for numeric comparisons: property >= 3, property < 0.6
    //
    // Placed after the time patterns so `today()` and `now()` still win, and
    // before the quoted patterns so a quoted number stays a string.
    let num_cmp_re = Regex::new(r#"^(\w+(?:\.\w+)*?)\s*([><]=?)\s*(-?\d+(?:\.\d+)?)\s*$"#)?;
    if let Some(caps) = num_cmp_re.captures(s) {
        let path = caps.get(1).unwrap().as_str().to_string();
        let op = CompareOp::parse(caps.get(2).unwrap().as_str())
            .ok_or_else(|| anyhow!("Unknown comparison operator"))?;
        let value: f64 = caps.get(3).unwrap().as_str().parse()?;
        return Ok(Filter::NumberCompare { path, op, value });
    }

    // Pattern for infix contains: file.tags contains "data-artifact"
    let infix_contains_re =
        Regex::new(r#"^(\w+(?:\.\w+)*)\s+contains\s+(?:"([^"]*)"|'([^']*)')\s*$"#)?;
    if let Some(caps) = infix_contains_re.captures(s) {
        return Ok(Filter::Contains {
            path: caps.get(1).unwrap().as_str().to_string(),
            value: quoted_value(&caps),
        });
    }

    // Pattern for time comparisons: property > now() - "2h"
    let time_cmp_re = Regex::new(r#"^([\w.]+)\s*([><]=?)\s*now\(\)\s*-\s*"(\d+)([hdwmy])"\s*$"#)?;
    if let Some(caps) = time_cmp_re.captures(s) {
        let path = caps.get(1).unwrap().as_str().to_string();
        let op = caps.get(2).unwrap().as_str();
        let amount: u64 = caps.get(3).unwrap().as_str().parse()?;
        let unit = caps.get(4).unwrap().as_str();

        let time = SystemTime::now() - duration_for(amount, unit)?;

        return match op {
            ">" => Ok(Filter::GreaterThan { path, time }),
            "<" => Ok(Filter::LessThan { path, time }),
            ">=" => Ok(Filter::GreaterOrEqual { path, time }),
            "<=" => Ok(Filter::LessOrEqual { path, time }),
            _ => Err(anyhow!("Unknown comparison operator: {}", op)),
        };
    }

    // Pattern 1a: ["property"].method("value") - bracket notation with method
    let bracket_method_re = Regex::new(r#"^\["([^"]+)"\]\.(\w+)\((?:"([^"]*)"|'([^']*)')\)$"#)?;
    if let Some(caps) = bracket_method_re.captures(s) {
        let path = caps.get(1).unwrap().as_str().to_string();
        let method = caps.get(2).unwrap().as_str();
        let value = quoted_value(&caps);

        return match method {
            "contains" => Ok(Filter::Contains { path, value }),
            "startsWith" => Ok(Filter::StartsWith { path, value }),
            _ => Err(anyhow!("Unknown method: {}", method)),
        };
    }

    // Pattern 1c: property.containsAny("a", "b") - any argument matching is a match
    let contains_any_re = Regex::new(r#"^(\w+(?:\.\w+)*?)\.containsAny\((.*)\)$"#)?;
    if let Some(caps) = contains_any_re.captures(s) {
        let path = caps.get(1).unwrap().as_str().to_string();
        let arg_re = Regex::new(r#""([^"]*)"|'([^']*)'"#)?;
        let filters: Vec<Filter> = arg_re
            .captures_iter(caps.get(2).unwrap().as_str())
            .map(|arg| Filter::Contains {
                path: path.clone(),
                value: quoted_value(&arg),
            })
            .collect();
        if filters.is_empty() {
            return Err(anyhow!("containsAny needs at least one argument: {}", s));
        }
        return Ok(Filter::Or(filters));
    }

    // Pattern 1b: property.method("value") or property.method('value')
    // Examples: tags.contains("project"), file.name.startsWith('Daily')
    let method_re = Regex::new(r#"^(\w+(?:\.\w+)*?)\.(\w+)\((?:"([^"]*)"|'([^']*)')\)$"#)?;
    if let Some(caps) = method_re.captures(s) {
        let path = caps.get(1).unwrap().as_str().to_string();
        let method = caps.get(2).unwrap().as_str();
        let value = quoted_value(&caps);

        return match method {
            "contains" => Ok(Filter::Contains { path, value }),
            "startsWith" => Ok(Filter::StartsWith { path, value }),
            // `x.hasTag("t")` is Obsidian's spelling of a tag containment
            // check, and tags is where tags live whatever the receiver was.
            "hasTag" => Ok(Filter::Contains {
                path: "tags".to_string(),
                value,
            }),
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
    let bracket_eq_re = Regex::new(r#"^\["([^"]+)"\]\s*(==|!=)\s*(?:"([^"]*)"|'([^']*)')\s*$"#)?;
    if let Some(caps) = bracket_eq_re.captures(s) {
        let path = caps.get(1).unwrap().as_str().to_string();
        let op = caps.get(2).unwrap().as_str();
        let value = quoted_value(&caps);

        return match op {
            "==" => Ok(Filter::Equals { path, value }),
            "!=" => Ok(Filter::NotEquals { path, value }),
            _ => unreachable!(),
        };
    }

    // Pattern 2b: property == "value" or property != 'value'
    let eq_re = Regex::new(r#"^(\w+(?:\.\w+)*?)\s*(==|!=)\s*(?:"([^"]*)"|'([^']*)')\s*$"#)?;
    if let Some(caps) = eq_re.captures(s) {
        let path = caps.get(1).unwrap().as_str().to_string();
        let op = caps.get(2).unwrap().as_str();
        let value = quoted_value(&caps);

        return match op {
            "==" => Ok(Filter::Equals { path, value }),
            "!=" => Ok(Filter::NotEquals { path, value }),
            _ => unreachable!(),
        };
    }

    // Pattern 2c: property == true | false | null | 2025
    //
    // Obsidian writes booleans, numbers and null unquoted, and every pattern
    // above requires quotes. Without this, `owned == true` does not merely fail
    // to match, it fails to parse, which aborts the entire query.
    let literal_eq_re =
        Regex::new(r#"^(\w+(?:\.\w+)*?)\s*(==|!=)\s*(true|false|null|-?\d+(?:\.\d+)?)\s*$"#)?;
    if let Some(caps) = literal_eq_re.captures(s) {
        let path = caps.get(1).unwrap().as_str().to_string();
        let op = caps.get(2).unwrap().as_str();
        let literal = caps.get(3).unwrap().as_str();

        // `x != null` asks whether the property is set, which is exactly what
        // an existence check means, so it reuses one rather than inventing a
        // second way to express the same question.
        if literal == "null" {
            return match op {
                "==" => Ok(Filter::Not(Box::new(Filter::Exists { path }))),
                "!=" => Ok(Filter::Exists { path }),
                _ => unreachable!(),
            };
        }

        let value = literal.to_string();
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

    fn exprs(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn repeated_where_expressions_are_anded() {
        let f = parse_cli_filters(
            &exprs(&[r#"tags.contains("magic")"#, r#"status == "draft""#]),
            &[],
        )
        .unwrap()
        .unwrap();
        match f {
            Filter::And(parts) => assert_eq!(parts.len(), 2),
            other => panic!("expected And, got {other:?}"),
        }
    }

    #[test]
    fn any_expressions_form_one_or_group_anded_with_the_rest() {
        let f = parse_cli_filters(
            &exprs(&[r#"file.folder.startsWith("03-Resources")"#]),
            &exprs(&[r#"tags.contains("a")"#, r#"tags.contains("b")"#]),
        )
        .unwrap()
        .unwrap();
        match f {
            Filter::And(parts) => {
                assert_eq!(parts.len(), 2);
                assert!(matches!(&parts[1], Filter::Or(or) if or.len() == 2));
            }
            other => panic!("expected And, got {other:?}"),
        }
    }

    #[test]
    fn no_cli_expressions_means_no_cli_filter() {
        assert!(parse_cli_filters(&[], &[]).unwrap().is_none());
    }

    #[test]
    fn an_unparseable_expression_is_named_with_its_flag() {
        let msg = parse_cli_filters(&exprs(&["status = draft"]), &[])
            .unwrap_err()
            .to_string();
        assert!(msg.contains("--where"), "should name the flag: {msg}");
        assert!(
            msg.contains("status = draft"),
            "should quote the expression: {msg}"
        );
    }

    /// `file.contnet` parses fine and then matches nothing, which reads as "no
    /// notes mention it" rather than as a typo.
    #[test]
    fn an_unknown_file_field_is_rejected_with_the_valid_ones() {
        let msg = parse_cli_filters(&exprs(&[r#"file.contnet.contains("NFC")"#]), &[])
            .unwrap_err()
            .to_string();
        assert!(
            msg.contains("file.contnet"),
            "should name the bad field: {msg}"
        );
        assert!(
            msg.contains("file.content"),
            "should list the valid fields: {msg}"
        );
    }

    /// `["']([^"']*)["']` stops at the first quote of either kind, so a value
    /// containing an apostrophe was truncated and the filter failed to parse.
    /// Any note title with a possessive hits this.
    #[test]
    fn parses_a_double_quoted_value_containing_an_apostrophe() {
        match parse_filter_string("file.name == \"Don't Sit Too Much\"").unwrap() {
            Filter::Equals { path, value } => {
                assert_eq!(path, "file.name");
                assert_eq!(value, "Don't Sit Too Much");
            }
            other => panic!("expected Equals, got {other:?}"),
        }
    }

    #[test]
    fn parses_a_single_quoted_value_containing_a_double_quote() {
        match parse_filter_string("file.name == 'He said \"no\"'").unwrap() {
            Filter::Equals { value, .. } => assert_eq!(value, "He said \"no\""),
            other => panic!("expected Equals, got {other:?}"),
        }
    }

    #[test]
    fn parses_a_method_argument_containing_an_apostrophe() {
        match parse_filter_string("tags.contains(\"don't\")").unwrap() {
            Filter::Contains { value, .. } => assert_eq!(value, "don't"),
            other => panic!("expected Contains, got {other:?}"),
        }
    }

    /// `list(x)` casts a property to a list, which is what tags already is, so
    /// it is a no-op for filtering purposes.
    #[test]
    fn unwraps_a_list_cast() {
        match parse_filter_string(r#"list(tags).contains("habit")"#).unwrap() {
            Filter::Contains { path, value } => {
                assert_eq!(path, "tags");
                assert_eq!(value, "habit");
            }
            other => panic!("expected Contains, got {other:?}"),
        }
    }

    #[test]
    fn has_tag_is_a_tag_containment_check() {
        match parse_filter_string(r#"file.hasTag("financial-scam")"#).unwrap() {
            Filter::Contains { path, value } => {
                assert_eq!(path, "tags");
                assert_eq!(value, "financial-scam");
            }
            other => panic!("expected Contains, got {other:?}"),
        }
    }

    #[test]
    fn contains_any_matches_if_any_argument_matches() {
        match parse_filter_string(r#"tags.containsAny("korean", "english")"#).unwrap() {
            Filter::Or(filters) => {
                assert_eq!(filters.len(), 2);
                match &filters[0] {
                    Filter::Contains { path, value } => {
                        assert_eq!(path, "tags");
                        assert_eq!(value, "korean");
                    }
                    other => panic!("expected Contains, got {other:?}"),
                }
            }
            other => panic!("expected Or, got {other:?}"),
        }
    }

    #[test]
    fn contains_any_with_one_argument_is_a_plain_contains() {
        match parse_filter_string(r#"tags.containsAny("korean")"#).unwrap() {
            Filter::Or(filters) => assert_eq!(filters.len(), 1),
            other => panic!("expected Or, got {other:?}"),
        }
    }

    /// 15 views in the vault compare a number. Only time comparisons were
    /// supported, so every one of them aborted its query.
    #[test]
    fn parses_a_numeric_comparison() {
        match parse_filter_string("be_recurrence >= 3").unwrap() {
            Filter::NumberCompare { path, op, value } => {
                assert_eq!(path, "be_recurrence");
                assert_eq!(op, CompareOp::GreaterOrEqual);
                assert_eq!(value, 3.0);
            }
            other => panic!("expected NumberCompare, got {other:?}"),
        }
    }

    #[test]
    fn parses_a_fractional_comparison() {
        match parse_filter_string("p_survives >= 0.6").unwrap() {
            Filter::NumberCompare { value, .. } => assert_eq!(value, 0.6),
            other => panic!("expected NumberCompare, got {other:?}"),
        }
    }

    #[test]
    fn parses_a_negative_threshold() {
        match parse_filter_string("trend_pp < 0").unwrap() {
            Filter::NumberCompare { op, value, .. } => {
                assert_eq!(op, CompareOp::LessThan);
                assert_eq!(value, 0.0);
            }
            other => panic!("expected NumberCompare, got {other:?}"),
        }
    }

    /// today() alone already worked; today() minus an offset did not.
    #[test]
    fn parses_today_minus_an_offset() {
        let filter = parse_filter_string(r#"file.ctime >= today() - "1d""#).unwrap();
        match filter {
            Filter::GreaterOrEqual { path, .. } => assert_eq!(path, "file.ctime"),
            other => panic!("expected GreaterOrEqual, got {other:?}"),
        }
    }

    #[test]
    fn today_minus_an_offset_is_earlier_than_today() {
        let today = parse_filter_string("file.ctime >= today()").unwrap();
        let yesterday = parse_filter_string(r#"file.ctime >= today() - "1d""#).unwrap();
        match (today, yesterday) {
            (Filter::GreaterOrEqual { time: t, .. }, Filter::GreaterOrEqual { time: y, .. }) => {
                assert!(y < t, "yesterday's threshold must be earlier than today's");
            }
            _ => panic!("expected two GreaterOrEqual filters"),
        }
    }

    /// Obsidian also writes `contains` infix, without a dot or parentheses.
    #[test]
    fn parses_an_infix_contains() {
        match parse_filter_string(r#"file.tags contains "data-artifact""#).unwrap() {
            Filter::Contains { path, value } => {
                assert_eq!(path, "file.tags");
                assert_eq!(value, "data-artifact");
            }
            other => panic!("expected Contains, got {other:?}"),
        }
    }

    /// A quoted number is a string comparison, not a numeric one.
    #[test]
    fn a_quoted_number_stays_a_string_comparison() {
        match parse_filter_string(r#"year == "2025""#).unwrap() {
            Filter::Equals { value, .. } => assert_eq!(value, "2025"),
            other => panic!("expected Equals, got {other:?}"),
        }
    }

    /// Obsidian writes booleans, numbers and null unquoted. Every equality
    /// pattern required quotes, so `owned == true` did not fail to match: it
    /// failed to parse, which aborts the whole query with an error.
    #[test]
    fn parses_an_unquoted_true() {
        match parse_filter_string("owned == true").unwrap() {
            Filter::Equals { path, value } => {
                assert_eq!(path, "owned");
                assert_eq!(value, "true");
            }
            other => panic!("expected Equals, got {other:?}"),
        }
    }

    #[test]
    fn parses_an_unquoted_false() {
        match parse_filter_string("note.owned == false").unwrap() {
            Filter::Equals { path, value } => {
                assert_eq!(path, "owned");
                assert_eq!(value, "false");
            }
            other => panic!("expected Equals, got {other:?}"),
        }
    }

    #[test]
    fn parses_an_unquoted_number() {
        match parse_filter_string("goal_year == 2025").unwrap() {
            Filter::Equals { path, value } => {
                assert_eq!(path, "goal_year");
                assert_eq!(value, "2025");
            }
            other => panic!("expected Equals, got {other:?}"),
        }
    }

    #[test]
    fn parses_a_negated_unquoted_literal() {
        match parse_filter_string("owned != true").unwrap() {
            Filter::NotEquals { path, value } => {
                assert_eq!(path, "owned");
                assert_eq!(value, "true");
            }
            other => panic!("expected NotEquals, got {other:?}"),
        }
    }

    /// `x != null` asks whether the property is set, which is what Exists means.
    #[test]
    fn a_not_null_test_becomes_an_existence_check() {
        match parse_filter_string("deadline != null").unwrap() {
            Filter::Exists { path } => assert_eq!(path, "deadline"),
            other => panic!("expected Exists, got {other:?}"),
        }
    }

    #[test]
    fn a_null_test_becomes_a_negated_existence_check() {
        match parse_filter_string("reviewed_on == null").unwrap() {
            Filter::Not(inner) => match *inner {
                Filter::Exists { path } => assert_eq!(path, "reviewed_on"),
                other => panic!("expected Exists inside Not, got {other:?}"),
            },
            other => panic!("expected Not, got {other:?}"),
        }
    }

    /// A quoted "true" is the string, not the boolean, and must stay one.
    #[test]
    fn a_quoted_true_is_still_a_string_comparison() {
        match parse_filter_string(r#"status == "true""#).unwrap() {
            Filter::Equals { path, value } => {
                assert_eq!(path, "status");
                assert_eq!(value, "true");
            }
            other => panic!("expected Equals, got {other:?}"),
        }
    }

    /// A bare property name is an existence check and must not be swallowed by
    /// the new literal pattern.
    #[test]
    fn a_bare_property_is_still_an_existence_check() {
        match parse_filter_string("owned").unwrap() {
            Filter::Exists { path } => assert_eq!(path, "owned"),
            other => panic!("expected Exists, got {other:?}"),
        }
    }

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
            (
                Filter::Contains {
                    path: p1,
                    value: v1,
                },
                Filter::Contains {
                    path: p2,
                    value: v2,
                },
            ) => {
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
