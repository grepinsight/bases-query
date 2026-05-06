use crate::models::Note;
use anyhow::Result;
use crossterm::{
    event::{self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyModifiers},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use fuzzy_matcher::skim::SkimMatcherV2;
use fuzzy_matcher::FuzzyMatcher;
use ratatui::{
    backend::{Backend, CrosstermBackend},
    layout::{Constraint, Direction, Layout},
    style::{Color, Modifier, Style},
    text::Line,
    widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap},
    Frame, Terminal,
};
use std::io;
use std::process::Command;

#[cfg(test)]
#[path = "tui_test.rs"]
mod tui_test;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Mode {
    Normal,
    Search,
    Preview,
}

pub(crate) struct App {
    pub(crate) notes: Vec<Note>,
    pub(crate) filtered_notes: Vec<usize>, // Indices into notes vec
    pub(crate) list_state: ListState,
    pub(crate) mode: Mode,
    pub(crate) search_query: String,
    pub(crate) scroll_offset: u16,
    pub(crate) pending_gg: bool, // Track if we're waiting for second 'g' in 'gg'
}

impl App {
    pub(crate) fn new(notes: Vec<Note>) -> Self {
        let filtered_notes: Vec<usize> = (0..notes.len()).collect();
        let mut list_state = ListState::default();
        if !notes.is_empty() {
            list_state.select(Some(0));
        }

        Self {
            notes,
            filtered_notes,
            list_state,
            mode: Mode::Normal,
            search_query: String::new(),
            scroll_offset: 0,
            pending_gg: false,
        }
    }

    pub(crate) fn selected_note(&self) -> Option<&Note> {
        self.list_state
            .selected()
            .and_then(|i| self.filtered_notes.get(i))
            .and_then(|&idx| self.notes.get(idx))
    }

    pub(crate) fn next(&mut self) {
        if self.filtered_notes.is_empty() {
            return;
        }
        let i = match self.list_state.selected() {
            Some(i) => {
                if i >= self.filtered_notes.len() - 1 {
                    i
                } else {
                    i + 1
                }
            }
            None => 0,
        };
        self.list_state.select(Some(i));
    }

    pub(crate) fn previous(&mut self) {
        if self.filtered_notes.is_empty() {
            return;
        }
        let i = match self.list_state.selected() {
            Some(i) => {
                if i == 0 {
                    0
                } else {
                    i - 1
                }
            }
            None => 0,
        };
        self.list_state.select(Some(i));
    }

    pub(crate) fn goto_top(&mut self) {
        if !self.filtered_notes.is_empty() {
            self.list_state.select(Some(0));
        }
    }

    pub(crate) fn goto_bottom(&mut self) {
        if !self.filtered_notes.is_empty() {
            self.list_state.select(Some(self.filtered_notes.len() - 1));
        }
    }

    pub(crate) fn apply_filter(&mut self) {
        if self.search_query.is_empty() {
            self.filtered_notes = (0..self.notes.len()).collect();
        } else {
            let matcher = SkimMatcherV2::default();
            let mut scored: Vec<(usize, i64)> = self
                .notes
                .iter()
                .enumerate()
                .filter_map(|(idx, note)| {
                    matcher
                        .fuzzy_match(&note.name, &self.search_query)
                        .map(|score| (idx, score))
                })
                .collect();
            scored.sort_by(|a, b| b.1.cmp(&a.1));
            self.filtered_notes = scored.into_iter().map(|(idx, _)| idx).collect();
        }

        // Reset selection to first item
        if !self.filtered_notes.is_empty() {
            self.list_state.select(Some(0));
        } else {
            self.list_state.select(None);
        }
    }

    fn edit_note(&self) -> Result<()> {
        if let Some(note) = self.selected_note() {
            let editor = std::env::var("EDITOR").unwrap_or_else(|_| "vim".to_string());
            Command::new(editor).arg(&note.path).status()?;
        }
        Ok(())
    }
}

pub fn run_interactive(notes: Vec<Note>) -> Result<()> {
    // Setup terminal
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let mut app = App::new(notes);
    let res = run_app(&mut terminal, &mut app);

    // Restore terminal
    disable_raw_mode()?;
    execute!(
        terminal.backend_mut(),
        LeaveAlternateScreen,
        DisableMouseCapture
    )?;
    terminal.show_cursor()?;

    res
}

fn run_app<B: Backend>(terminal: &mut Terminal<B>, app: &mut App) -> Result<()> {
    loop {
        terminal.draw(|f| ui(f, app))?;

        if let Event::Key(key) = event::read()? {
            match app.mode {
                Mode::Normal => {
                    match key.code {
                        KeyCode::Char('q') => return Ok(()),
                        KeyCode::Char('j') => {
                            app.next();
                            app.pending_gg = false;
                        }
                        KeyCode::Char('k') => {
                            app.previous();
                            app.pending_gg = false;
                        }
                        KeyCode::Char('g') => {
                            if app.pending_gg {
                                app.goto_top();
                                app.pending_gg = false;
                            } else {
                                app.pending_gg = true;
                            }
                        }
                        KeyCode::Char('G') => {
                            app.goto_bottom();
                            app.pending_gg = false;
                        }
                        KeyCode::Char('/') => {
                            app.mode = Mode::Search;
                            app.search_query.clear();
                            app.pending_gg = false;
                        }
                        KeyCode::Char(' ') => {
                            app.mode = Mode::Preview;
                            app.scroll_offset = 0;
                            app.pending_gg = false;
                        }
                        KeyCode::Char('e') => {
                            // Exit TUI, edit, then re-enter
                            disable_raw_mode()?;
                            let mut stdout = io::stdout();
                            execute!(
                                stdout,
                                LeaveAlternateScreen,
                                DisableMouseCapture
                            )?;

                            let _ = app.edit_note();

                            enable_raw_mode()?;
                            execute!(
                                stdout,
                                EnterAlternateScreen,
                                EnableMouseCapture
                            )?;
                            terminal.clear()?;
                            app.pending_gg = false;
                        }
                        KeyCode::Down => {
                            app.next();
                            app.pending_gg = false;
                        }
                        KeyCode::Up => {
                            app.previous();
                            app.pending_gg = false;
                        }
                        _ => {
                            app.pending_gg = false;
                        }
                    }
                }
                Mode::Search => match key.code {
                    KeyCode::Enter => {
                        app.mode = Mode::Normal;
                    }
                    KeyCode::Esc => {
                        app.mode = Mode::Normal;
                        app.search_query.clear();
                        app.apply_filter();
                    }
                    KeyCode::Char(c) => {
                        app.search_query.push(c);
                        app.apply_filter();
                    }
                    KeyCode::Backspace => {
                        app.search_query.pop();
                        app.apply_filter();
                    }
                    _ => {}
                },
                Mode::Preview => match key.code {
                    KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char(' ') => {
                        app.mode = Mode::Normal;
                        app.scroll_offset = 0;
                    }
                    KeyCode::Char('j') | KeyCode::Down => {
                        app.scroll_offset = app.scroll_offset.saturating_add(1);
                    }
                    KeyCode::Char('k') | KeyCode::Up => {
                        app.scroll_offset = app.scroll_offset.saturating_sub(1);
                    }
                    KeyCode::Char('d') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        app.scroll_offset = app.scroll_offset.saturating_add(10);
                    }
                    KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        app.scroll_offset = app.scroll_offset.saturating_sub(10);
                    }
                    _ => {}
                },
            }
        }
    }
}

fn ui(f: &mut Frame, app: &App) {
    match app.mode {
        Mode::Preview => {
            render_preview(f, app);
        }
        _ => {
            render_list(f, app);
        }
    }
}

fn render_list(f: &mut Frame, app: &App) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(3), Constraint::Length(3)])
        .split(f.area());

    // Render list
    let items: Vec<ListItem> = app
        .filtered_notes
        .iter()
        .map(|&idx| {
            let note = &app.notes[idx];
            let folder_display = if note.folder.is_empty() {
                String::new()
            } else {
                format!(" ({})", note.folder)
            };
            ListItem::new(format!("{}{}", note.name, folder_display))
        })
        .collect();

    let title = format!(" Notes ({}/{}) ", app.filtered_notes.len(), app.notes.len());
    let list = List::new(items)
        .block(Block::default().borders(Borders::ALL).title(title))
        .highlight_style(
            Style::default()
                .bg(Color::DarkGray)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("> ");

    let mut list_state = app.list_state.clone();
    f.render_stateful_widget(list, chunks[0], &mut list_state);

    // Render status bar
    let status_text = match app.mode {
        Mode::Normal => {
            if app.pending_gg {
                "g"
            } else {
                "j/k: navigate | gg: top | G: bottom | /: search | Space: preview | e: edit | q: quit"
            }
        }
        Mode::Search => &format!("Search: {}_", app.search_query),
        Mode::Preview => "Preview mode",
    };

    let status = Paragraph::new(status_text)
        .block(Block::default().borders(Borders::ALL))
        .style(Style::default().fg(Color::Yellow));

    f.render_widget(status, chunks[1]);
}

fn render_preview(f: &mut Frame, app: &App) {
    if let Some(note) = app.selected_note() {
        let content = if !note.content.is_empty() {
            &note.content
        } else {
            "(empty note)"
        };

        let lines: Vec<Line> = content
            .lines()
            .skip(app.scroll_offset as usize)
            .map(|line| Line::from(line.to_string()))
            .collect();

        let title = format!(" {} ", note.name);
        let paragraph = Paragraph::new(lines)
            .block(Block::default().borders(Borders::ALL).title(title))
            .wrap(Wrap { trim: false })
            .scroll((0, 0));

        f.render_widget(paragraph, f.area());
    } else {
        let text = Paragraph::new("No note selected")
            .block(Block::default().borders(Borders::ALL).title(" Preview "));
        f.render_widget(text, f.area());
    }
}