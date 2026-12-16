//! The interactive project picker.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::{Project, Result};

#[derive(Debug, PartialEq)]
enum Action {
    None,
    Open,
    Edit,
    Quit,
}

#[derive(Default)]
struct App {
    projects: Vec<Project>,
    filter: String,
    searching: bool,
    help: bool,
    /// Index into the filtered list.
    cursor: usize,
    error: Option<String>,
}

impl App {
    fn new(projects: Vec<Project>) -> App {
        App {
            projects,
            ..App::default()
        }
    }

    fn visible(&self) -> Vec<&Project> {
        let query = self.filter.to_lowercase();
        self.projects
            .iter()
            .filter(|p| {
                std::iter::once(&p.name)
                    .chain(&p.alias)
                    .any(|k| k.to_lowercase().contains(&query))
            })
            .collect()
    }

    fn selected(&self) -> Option<&Project> {
        self.visible().get(self.cursor).copied()
    }

    fn key(&mut self, key: KeyEvent) -> Action {
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            return match key.code {
                KeyCode::Char('c') => Action::Quit,
                _ => Action::None,
            };
        }
        if self.help {
            self.help = false;
            return Action::None;
        }
        match key.code {
            KeyCode::Up => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Down => self.down(),
            KeyCode::Enter if self.selected().is_some() => return Action::Open,
            KeyCode::Esc => {
                self.searching = false;
                self.filter.clear();
                self.cursor = 0;
            }
            KeyCode::Backspace if self.searching => {
                self.filter.pop();
                self.cursor = 0;
            }
            KeyCode::Char(c) if self.searching => {
                self.filter.push(c);
                self.cursor = 0;
            }
            KeyCode::Char('k') => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Char('j') => self.down(),
            KeyCode::Char('/') => self.searching = true,
            KeyCode::Char('?') => self.help = true,
            KeyCode::Char('e') => return Action::Edit,
            KeyCode::Char('q') => return Action::Quit,
            _ => {}
        }
        Action::None
    }

    fn down(&mut self) {
        self.cursor = (self.cursor + 1).min(self.visible().len().saturating_sub(1));
    }

    fn replace(&mut self, loaded: Result<Vec<Project>>) {
        match loaded {
            Ok(projects) => {
                self.projects = projects;
                self.error = None;
                self.cursor = self.cursor.min(self.visible().len().saturating_sub(1));
            }
            Err(e) => self.error = Some(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let toml = "
            [[projects]]
            name = 'Alpha'
            alias = ['one']
            dir = '/a'
            [[projects]]
            name = 'Bravo'
            alias = ['two']
            dir = '/b'
            [[projects]]
            name = 'Charlie'
            alias = ['jk']
            dir = '/c'
        ";
        App::new(crate::parse(toml).unwrap().projects)
    }

    fn press(app: &mut App, code: KeyCode) -> Action {
        app.key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn typed(app: &mut App, text: &str) {
        for c in text.chars() {
            press(app, KeyCode::Char(c));
        }
    }

    fn name(app: &App) -> Option<&str> {
        app.selected().map(|p| p.name.as_str())
    }

    #[test]
    fn moves_and_clamps() {
        let mut a = app();
        assert_eq!(name(&a), Some("Alpha"));
        press(&mut a, KeyCode::Char('k'));
        assert_eq!(name(&a), Some("Alpha"));
        press(&mut a, KeyCode::Char('j'));
        assert_eq!(name(&a), Some("Bravo"));
        press(&mut a, KeyCode::Down);
        press(&mut a, KeyCode::Down);
        assert_eq!(name(&a), Some("Charlie"));
        press(&mut a, KeyCode::Up);
        assert_eq!(name(&a), Some("Bravo"));
    }

    #[test]
    fn filters_by_name_or_alias() {
        let mut a = app();
        typed(&mut a, "/brav");
        assert_eq!(name(&a), Some("Bravo"));
        let mut a = app();
        typed(&mut a, "/two");
        assert_eq!(name(&a), Some("Bravo"));
    }

    #[test]
    fn esc_clears_filter() {
        let mut a = app();
        typed(&mut a, "/brav");
        assert_eq!(press(&mut a, KeyCode::Esc), Action::None);
        assert!(!a.searching && a.filter.is_empty());
        assert_eq!(name(&a), Some("Alpha"));
    }

    #[test]
    fn enter_on_no_match_does_nothing() {
        let mut a = app();
        assert_eq!(press(&mut a, KeyCode::Enter), Action::Open);
        typed(&mut a, "/zzzz");
        assert_eq!(press(&mut a, KeyCode::Enter), Action::None);
    }

    #[test]
    fn letters_are_text_while_searching() {
        let mut a = app();
        typed(&mut a, "/jk");
        assert_eq!(a.filter, "jk");
        assert_eq!(name(&a), Some("Charlie"));
        assert_eq!(press(&mut a, KeyCode::Char('q')), Action::None);
        let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert_eq!(a.key(ctrl_c), Action::Quit);
    }

    #[test]
    fn failed_reload_keeps_list() {
        let mut a = app();
        a.replace(Err("bad toml".into()));
        assert_eq!(name(&a), Some("Alpha"));
        assert_eq!(a.error.as_deref(), Some("bad toml"));
        assert_eq!(press(&mut a, KeyCode::Char('e')), Action::Edit);
        press(&mut a, KeyCode::Char('j'));
        press(&mut a, KeyCode::Char('j'));
        a.replace(Ok(crate::parse("[[projects]]\nname='Solo'\ndir='/s'").unwrap().projects));
        assert_eq!(name(&a), Some("Solo"));
        assert!(a.error.is_none());
    }
}
