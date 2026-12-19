//! The interactive project picker.

use ratatui::Frame;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::{Constraint, Layout};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, BorderType, Clear, List, ListItem, ListState, Padding, Paragraph, Wrap,
};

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
                let was = self.selected().map(|p| p.name.clone());
                self.projects = projects;
                self.error = None;
                // Follow the project, not the row: the edit may have reordered the list.
                let visible = self.visible();
                let found = visible.iter().position(|p| Some(&p.name) == was.as_ref());
                let last = visible.len().saturating_sub(1);
                self.cursor = found.unwrap_or(self.cursor.min(last));
            }
            Err(e) => self.error = Some(e),
        }
    }
}

/// Run the picker. `None` means the user quit without choosing.
/// With a query, only the projects matching it are listed.
pub fn pick(query: Option<&str>) -> Result<Option<Project>> {
    let load = || -> Result<Vec<Project>> {
        let all = crate::load()?.projects;
        Ok(match query {
            Some(q) => crate::find(&all, q).into_iter().cloned().collect(),
            None => all,
        })
    };
    let projects = load()?;
    if projects.is_empty() {
        return Err("no projects yet; run `ws add` inside one".into());
    }
    let mut app = App::new(projects);
    let err = |e: std::io::Error| format!("terminal error: {e}");
    let mut terminal = ratatui::try_init().map_err(err)?;
    let result = loop {
        if let Err(e) = terminal.draw(|frame| draw(frame, &app)) {
            break Err(err(e));
        }
        let key = match event::read() {
            Ok(Event::Key(key)) if key.kind != KeyEventKind::Release => key,
            Ok(_) => continue,
            Err(e) => break Err(err(e)),
        };
        match app.key(key) {
            Action::None => {}
            Action::Quit => break Ok(None),
            Action::Open => break Ok(app.selected().cloned()),
            Action::Edit => {
                // The editor needs the normal terminal to itself.
                ratatui::restore();
                let edited = crate::edit();
                terminal = match ratatui::try_init() {
                    Ok(t) => t,
                    Err(e) => break Err(err(e)),
                };
                app.replace(edited.and_then(|code| match code {
                    0 => load(),
                    code => Err(format!("editor exited with status {code}")),
                }));
            }
        }
    };
    ratatui::restore();
    result
}

fn panel(title: &str) -> Block<'_> {
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .padding(Padding::horizontal(1));
    if title.is_empty() {
        block
    } else {
        block
            .title(format!(" {title} "))
            .title_style(Style::new().bold())
    }
}

fn info(p: &Project) -> Vec<Line<'static>> {
    let kind = match (&p.exec, &p.host, &p.tmux) {
        (Some(_), _, _) => "custom command",
        (_, Some(_), Some(_)) => "ssh + tmux",
        (_, Some(_), None) => "ssh",
        (_, None, Some(_)) => "local + tmux",
        (_, None, None) => "local",
    };
    let field = |label: &str, value: &str| {
        Line::from(vec![
            Span::from(format!("{label:<7}")),
            Span::from(value.to_string()),
        ])
    };
    let mut lines = vec![Line::default()];
    if !p.alias.is_empty() {
        lines.push(field("Alias", &p.alias.join(", ")));
    }
    lines.push(field("Type", kind));
    for (label, value) in [("Host", &p.host), ("Dir", &p.dir), ("tmux", &p.tmux)] {
        if let Some(value) = value {
            lines.push(field(label, value));
        }
    }
    let argv = crate::command_for(p, std::env::var_os("TMUX").is_some());
    let command = if argv[0] == "sh" {
        argv[2].clone()
    } else {
        argv.join(" ")
    };
    lines.push(Line::default());
    lines.push(Line::from("Command"));
    lines.extend(command.lines().map(|l| Line::from(l.to_string())));
    lines
}

fn draw(frame: &mut Frame, app: &App) {
    let area = frame.area();
    // A parse error spans several lines, and the last one says what is wrong.
    let error = app.error.as_deref().filter(|_| !app.searching);
    let footer_height = match error {
        Some(e) => (e.trim().lines().count() as u16 + 4).min(12),
        None => 3,
    };
    let [content, footer] =
        Layout::vertical([Constraint::Min(0), Constraint::Length(footer_height)]).areas(area);
    let [sider, main] =
        Layout::horizontal([Constraint::Percentage(38), Constraint::Min(0)]).areas(content);
    let [header, nav] = Layout::vertical([Constraint::Length(3), Constraint::Min(0)]).areas(sider);

    frame.render_widget(
        Paragraph::new(" Tmux Workspace Launcher ").bold().centered().block(panel("")),
        header,
    );

    let visible = app.visible();
    if visible.is_empty() {
        frame.render_widget(
            Paragraph::new("No matches").dim().block(panel("Projects")),
            nav,
        );
    } else {
        let list = List::new(visible.iter().map(|p| ListItem::new(p.name.as_str())))
            .block(panel("Projects"))
            .highlight_symbol("▸ ")
            .highlight_style(Style::new().reversed());
        let mut state = ListState::default().with_selected(Some(app.cursor));
        frame.render_stateful_widget(list, nav, &mut state);
    }

    let details = match app.selected() {
        Some(p) => Paragraph::new(info(p)).block(panel(&p.name)),
        None => Paragraph::new("").block(panel("")),
    };
    frame.render_widget(details.wrap(Wrap { trim: false }), main);

    let hint: Vec<Line> = if let Some(error) = error {
        let mut lines = vec![Line::from("e edit again   q quit").bold()];
        lines.extend(error.trim().lines().map(|l| Line::from(l).fg(Color::Red)));
        lines
    } else if app.searching {
        vec![Line::from(format!(
            "/{}█   enter open   esc clear",
            app.filter
        ))]
    } else {
        vec![Line::from(
            "↑↓/jk move   enter open   / search   e edit   ? keys   q quit",
        )]
    };
    let mut hint = Paragraph::new(hint).block(panel(""));
    if error.is_some() {
        hint = hint.wrap(Wrap { trim: false });
    }
    frame.render_widget(hint, footer);

    if app.help {
        let keys = [
            "j  ↓     move down",
            "k  ↑     move up",
            "enter    open project",
            "/        search name or alias",
            "esc      clear search",
            "e        edit config",
            "q  ^C    quit",
            "",
            "press any key to close",
        ];
        let popup = area.centered(
            Constraint::Length(38),
            Constraint::Length(keys.len() as u16 + 2),
        );
        frame.render_widget(Clear, popup);
        frame.render_widget(
            Paragraph::new(keys.map(Line::from).to_vec()).block(panel("Keys")),
            popup,
        );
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
        a.replace(Ok(crate::parse("[[projects]]\nname='Solo'\ndir='/s'")
            .unwrap()
            .projects));
        assert_eq!(name(&a), Some("Solo"));
        assert!(a.error.is_none());
    }

    fn render(app: &App, width: u16, height: u16) -> String {
        let backend = ratatui::backend::TestBackend::new(width, height);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|f| draw(f, app)).unwrap();
        let buffer = terminal.backend().buffer();
        buffer.content.iter().map(|c| c.symbol()).collect()
    }

    #[test]
    fn draws_layout() {
        let screen = render(&app(), 100, 24);
        for text in [
            " ws ", "Projects", "Alpha", "Bravo", "Charlie", "one", "/a", "q quit", "╭",
        ] {
            assert!(screen.contains(text), "missing {text:?}");
        }
    }

    #[test]
    fn tiny_terminal_does_not_panic() {
        let mut a = app();
        for (w, h) in [(1, 1), (10, 3), (30, 8)] {
            render(&a, w, h);
        }
        a.help = true;
        render(&a, 5, 2);
    }

    #[test]
    fn reload_keeps_the_selected_project() {
        let mut a = app();
        press(&mut a, KeyCode::Char('j'));
        let toml = "[[projects]]\nname='New'\ndir='/n'\n[[projects]]\nname='Alpha'\ndir='/a'\n[[projects]]\nname='Bravo'\ndir='/b'";
        a.replace(Ok(crate::parse(toml).unwrap().projects));
        assert_eq!(name(&a), Some("Bravo"));
    }

    #[test]
    fn search_input_is_visible_after_a_reload_error() {
        let mut a = app();
        a.replace(Err("bad toml".into()));
        typed(&mut a, "/br");
        assert!(render(&a, 100, 24).contains("/br█"));
    }

    #[test]
    fn error_cause_is_visible() {
        let mut a = app();
        a.replace(Err(
            crate::parse("[[projects]]\nname = 'x'\ndir = /a").unwrap_err()
        ));
        let cause = a.error.clone().unwrap();
        let cause = cause.trim().lines().last().unwrap();
        let screen = render(&a, 90, 30);
        assert!(screen.contains(&cause[..30]), "{screen}");
        assert!(screen.contains("e edit again"));
    }

    #[test]
    fn colors_come_from_the_terminal_theme() {
        use ratatui::style::{Color, Modifier};
        let draw_cells = |app: &App| {
            let backend = ratatui::backend::TestBackend::new(100, 30);
            let mut terminal = ratatui::Terminal::new(backend).unwrap();
            terminal.draw(|f| draw(f, app)).unwrap();
            terminal.backend().buffer().content.clone()
        };
        let mut a = app();
        let normal = draw_cells(&a);
        assert!(
            normal
                .iter()
                .any(|c| c.modifier.contains(Modifier::REVERSED))
        );
        assert!(
            normal
                .iter()
                .all(|c| c.fg == Color::Reset && c.bg == Color::Reset)
        );
        a.help = true;
        assert!(
            draw_cells(&a)
                .iter()
                .all(|c| c.fg == Color::Reset && c.bg == Color::Reset)
        );
        a.help = false;
        a.replace(Err("bad toml".into()));
        let failed = draw_cells(&a);
        assert!(failed.iter().any(|c| c.fg == Color::Red));
        assert!(
            failed
                .iter()
                .all(|c| matches!(c.fg, Color::Reset | Color::Red) && c.bg == Color::Reset)
        );
    }
}
