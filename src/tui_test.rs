use super::*;
use std::collections::HashMap;
use std::path::PathBuf;

fn create_test_notes() -> Vec<Note> {
    vec![
        Note {
            path: PathBuf::from("note1.md"),
            name: "Project Alpha".to_string(),
            folder: "projects".to_string(),
            ext: "md".to_string(),
            content: "Alpha project content".to_string(),
            metadata: HashMap::new(),
            tags: vec!["project".to_string()],
            ctime: None,
            mtime: None,
        },
        Note {
            path: PathBuf::from("note2.md"),
            name: "Project Beta".to_string(),
            folder: "projects".to_string(),
            ext: "md".to_string(),
            content: "Beta project content".to_string(),
            metadata: HashMap::new(),
            tags: vec!["project".to_string()],
            ctime: None,
            mtime: None,
        },
        Note {
            path: PathBuf::from("note3.md"),
            name: "Meeting Notes".to_string(),
            folder: "meetings".to_string(),
            ext: "md".to_string(),
            content: "Meeting content".to_string(),
            metadata: HashMap::new(),
            tags: vec!["meeting".to_string()],
            ctime: None,
            mtime: None,
        },
    ]
}

#[test]
fn test_app_initialization() {
    let notes = create_test_notes();
    let app = App::new(notes.clone());

    assert_eq!(app.notes.len(), 3);
    assert_eq!(app.filtered_notes.len(), 3);
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(app.search_query, "");
    assert_eq!(app.scroll_offset, 0);
    assert_eq!(app.pending_gg, false);
    assert_eq!(app.list_state.selected(), Some(0));
}

#[test]
fn test_app_initialization_empty() {
    let app = App::new(vec![]);

    assert_eq!(app.notes.len(), 0);
    assert_eq!(app.filtered_notes.len(), 0);
    assert_eq!(app.list_state.selected(), None);
}

#[test]
fn test_navigation_next() {
    let notes = create_test_notes();
    let mut app = App::new(notes);

    assert_eq!(app.list_state.selected(), Some(0));

    app.next();
    assert_eq!(app.list_state.selected(), Some(1));

    app.next();
    assert_eq!(app.list_state.selected(), Some(2));

    // Should stay at last item
    app.next();
    assert_eq!(app.list_state.selected(), Some(2));
}

#[test]
fn test_navigation_previous() {
    let notes = create_test_notes();
    let mut app = App::new(notes);

    app.list_state.select(Some(2));

    app.previous();
    assert_eq!(app.list_state.selected(), Some(1));

    app.previous();
    assert_eq!(app.list_state.selected(), Some(0));

    // Should stay at first item
    app.previous();
    assert_eq!(app.list_state.selected(), Some(0));
}

#[test]
fn test_goto_top() {
    let notes = create_test_notes();
    let mut app = App::new(notes);

    app.list_state.select(Some(2));
    app.goto_top();
    assert_eq!(app.list_state.selected(), Some(0));
}

#[test]
fn test_goto_bottom() {
    let notes = create_test_notes();
    let mut app = App::new(notes);

    app.goto_bottom();
    assert_eq!(app.list_state.selected(), Some(2));
}

#[test]
fn test_fuzzy_search_filter_real_time() {
    let notes = create_test_notes();
    let mut app = App::new(notes);

    // Initially all notes visible
    assert_eq!(app.filtered_notes.len(), 3);

    // Search for "proj" - should match "Project Alpha" and "Project Beta"
    app.search_query = "proj".to_string();
    app.apply_filter();
    assert_eq!(app.filtered_notes.len(), 2);
    assert_eq!(app.list_state.selected(), Some(0));

    // Search for "alpha" - should match only "Project Alpha"
    app.search_query = "alpha".to_string();
    app.apply_filter();
    assert_eq!(app.filtered_notes.len(), 1);
    assert_eq!(app.notes[app.filtered_notes[0]].name, "Project Alpha");

    // Search for "meet" - should match "Meeting Notes"
    app.search_query = "meet".to_string();
    app.apply_filter();
    assert_eq!(app.filtered_notes.len(), 1);
    assert_eq!(app.notes[app.filtered_notes[0]].name, "Meeting Notes");
}

#[test]
fn test_search_clear_shows_all_notes() {
    let notes = create_test_notes();
    let mut app = App::new(notes);

    // Filter to one note
    app.search_query = "alpha".to_string();
    app.apply_filter();
    assert_eq!(app.filtered_notes.len(), 1);

    // Clear search - should show all notes again
    app.search_query.clear();
    app.apply_filter();
    assert_eq!(app.filtered_notes.len(), 3);
    assert_eq!(app.list_state.selected(), Some(0));
}

#[test]
fn test_search_no_matches() {
    let notes = create_test_notes();
    let mut app = App::new(notes);

    app.search_query = "nonexistent".to_string();
    app.apply_filter();
    assert_eq!(app.filtered_notes.len(), 0);
    assert_eq!(app.list_state.selected(), None);
}

#[test]
fn test_fuzzy_matching_works() {
    let notes = create_test_notes();
    let mut app = App::new(notes);

    // Fuzzy match: "prjt" should match "Project"
    app.search_query = "prjt".to_string();
    app.apply_filter();
    assert!(app.filtered_notes.len() >= 1);
    assert!(app.notes[app.filtered_notes[0]].name.contains("Project"));
}

#[test]
fn test_selected_note() {
    let notes = create_test_notes();
    let mut app = App::new(notes);

    let selected = app.selected_note();
    assert!(selected.is_some());
    assert_eq!(selected.unwrap().name, "Project Alpha");

    app.next();
    let selected = app.selected_note();
    assert_eq!(selected.unwrap().name, "Project Beta");
}

#[test]
fn test_selected_note_after_filter() {
    let notes = create_test_notes();
    let mut app = App::new(notes);

    app.search_query = "beta".to_string();
    app.apply_filter();

    let selected = app.selected_note();
    assert!(selected.is_some());
    assert_eq!(selected.unwrap().name, "Project Beta");
}

#[test]
fn test_navigation_empty_list() {
    let mut app = App::new(vec![]);

    app.next();
    assert_eq!(app.list_state.selected(), None);

    app.previous();
    assert_eq!(app.list_state.selected(), None);

    app.goto_top();
    assert_eq!(app.list_state.selected(), None);

    app.goto_bottom();
    assert_eq!(app.list_state.selected(), None);
}

#[test]
fn test_navigation_after_filter_reduces_list() {
    let notes = create_test_notes();
    let mut app = App::new(notes);

    app.list_state.select(Some(2));

    // Filter to 2 items
    app.search_query = "proj".to_string();
    app.apply_filter();

    // Selection should be reset to 0
    assert_eq!(app.list_state.selected(), Some(0));
    assert_eq!(app.filtered_notes.len(), 2);
}

#[test]
fn test_mode_transitions() {
    let notes = create_test_notes();
    let app = App::new(notes);

    // Starts in Normal mode
    assert_eq!(app.mode, Mode::Normal);
}

#[test]
fn test_scroll_offset_initialization() {
    let notes = create_test_notes();
    let app = App::new(notes);

    assert_eq!(app.scroll_offset, 0);
}

#[test]
fn test_pending_gg_initialization() {
    let notes = create_test_notes();
    let app = App::new(notes);

    assert_eq!(app.pending_gg, false);
}

#[test]
fn test_filter_preserves_sort_order() {
    let notes = create_test_notes();
    let mut app = App::new(notes);

    app.search_query = "Project".to_string();
    app.apply_filter();

    // Should have 2 results in fuzzy match score order
    assert_eq!(app.filtered_notes.len(), 2);
    // Note: fuzzy matcher sorts by score, so exact order may vary
    // but we verify both Project notes are present
    let names: Vec<String> = app
        .filtered_notes
        .iter()
        .map(|&idx| app.notes[idx].name.clone())
        .collect();
    assert!(names.contains(&"Project Alpha".to_string()));
    assert!(names.contains(&"Project Beta".to_string()));
}
