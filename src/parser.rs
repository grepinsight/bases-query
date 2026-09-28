use crate::models::Base;
use anyhow::Result;
use std::fs;
use std::path::Path;

pub fn parse_base_file(path: &Path) -> Result<Base> {
    let content = fs::read_to_string(path)?;
    let base: Base = serde_yaml::from_str(&content)?;
    Ok(base)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn test_parse_simple_base() {
        let temp_dir = TempDir::new().unwrap();
        let base_file = temp_dir.path().join("test.base");

        let content = r#"
filters:
  and:
    - file.ext == "md"
    - tags.contains('project')
views:
  - type: table
    name: Projects
    order:
      - file.name
      - tags
      - created_at
"#;

        fs::write(&base_file, content).unwrap();
        let base = parse_base_file(&base_file).unwrap();

        assert_eq!(base.views.len(), 1);
        assert_eq!(base.views[0].name, "Projects");
        assert_eq!(base.views[0].view_type, "table");
    }

    #[test]
    fn test_parse_base_with_or() {
        let temp_dir = TempDir::new().unwrap();
        let base_file = temp_dir.path().join("test.base");

        let content = r#"
filters:
  or:
    - tags.contains('important')
    - tags.contains('urgent')
views:
  - type: table
    name: Priority
"#;

        fs::write(&base_file, content).unwrap();
        let base = parse_base_file(&base_file).unwrap();

        assert_eq!(base.views.len(), 1);
    }

    #[test]
    fn test_parse_projects_base_structure() {
        let temp_dir = TempDir::new().unwrap();
        let base_file = temp_dir.path().join("test.base");

        // Simplified version of Projects.base filter structure
        let content = r#"
filters:
  and:
    - file.ext == "md"
    - and:
        - or:
            - file.name.startsWith("Project -")
        - not:
            - tags.contains('archive')
views:
  - type: table
    name: Test
"#;

        fs::write(&base_file, content).unwrap();
        let base = parse_base_file(&base_file).unwrap();

        println!("Parsed filters: {:#?}", base.filters);

        // Try to parse the filters
        use crate::filter_parser;
        let filter = filter_parser::parse_filter_group(&base.filters);
        println!("Filter result: {:#?}", filter);

        assert!(filter.is_ok(), "Failed to parse filter: {:?}", filter.err());
    }
}
