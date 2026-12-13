//! Collection editing shared by the keyboard and mouse. Only the active field needs an edit buffer.

use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::{Position, Rect};
use ratatui_textarea::{CursorMove, Scrolling, TextArea, WrapMode};

use secrecy::zeroize::Zeroizing;

use crate::collection::Collection;
use crate::credentials::{self, Native};
use crate::request::Request;
use crate::response_view::ResponseView;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Field {
    Name,
    Url,
    Headers,
    Body,
}

impl Field {
    fn next(self) -> Self {
        match self {
            Self::Name => Self::Url,
            Self::Url => Self::Headers,
            Self::Headers => Self::Body,
            Self::Body => Self::Name,
        }
    }

    fn previous(self) -> Self {
        match self {
            Self::Name => Self::Body,
            Self::Url => Self::Name,
            Self::Headers => Self::Url,
            Self::Body => Self::Headers,
        }
    }

    fn value(self, request: &mut Request) -> &mut String {
        match self {
            Self::Name => &mut request.name,
            Self::Url => &mut request.url,
            Self::Headers => &mut request.headers,
            Self::Body => &mut request.body,
        }
    }

    fn single_line(self) -> bool {
        matches!(self, Self::Name | Self::Url)
    }
}

#[derive(PartialEq, Eq)]
pub(crate) enum Mode {
    Browse,
    Edit,
    Credential,
    ConfirmDelete,
    ConfirmQuit,
    Sending,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Continue,
    Send,
    Quit,
}

/// Commands available to both keyboard shortcuts and rendered controls.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Command {
    New,
    Save,
    Secret,
    Method,
    Send,
    ToggleResponse,
    Select(usize),
    Edit {
        field: Field,
        area: Rect,
        point: Position,
    },
    ScrollResponse(i16),
    ScrollEditor(i16),
}

pub(crate) struct App {
    pub(crate) collection: Collection,
    pub(crate) selected: usize,
    pub(crate) field: Field,
    pub(crate) mode: Mode,
    credential: Zeroizing<String>,
    pub(crate) editor: TextArea<'static>,
    pub(crate) response: Option<ResponseView>,
    pub(crate) dirty: bool,
    pub(crate) message: String,
}

impl App {
    pub(crate) fn new(collection: Collection) -> Self {
        Self {
            collection,
            selected: 0,
            field: Field::Url,
            mode: Mode::Browse,
            credential: Zeroizing::default(),
            editor: TextArea::default(),
            response: None,
            dirty: false,
            message: String::new(),
        }
    }

    pub(crate) fn current(&self) -> &Request {
        &self.collection.requests[self.selected]
    }

    fn select(&mut self, index: usize) {
        self.selected = index;
        self.response = None;
        self.field = Field::Url;
    }

    fn edit(&mut self) {
        let value = self
            .field
            .value(&mut self.collection.requests[self.selected]);
        self.editor = TextArea::from(value.split('\n'));
        if !self.field.single_line() {
            self.editor.set_wrap_mode(WrapMode::Glyph);
        }
        self.editor.move_cursor(CursorMove::Bottom);
        self.editor.move_cursor(CursorMove::End);
        self.mode = Mode::Edit;
    }

    fn apply(&mut self) {
        if self.mode == Mode::Edit {
            let value = self
                .field
                .value(&mut self.collection.requests[self.selected]);
            let edited = self.editor.lines().join("\n");
            if *value != edited {
                *value = edited;
                self.dirty = true;
                self.response = None;
            }
            self.editor = TextArea::default();
            self.mode = Mode::Browse;
        }
    }

    fn confirm(&mut self, key: KeyCode) -> Action {
        if key == KeyCode::Char('y') {
            if self.mode == Mode::ConfirmQuit {
                return Action::Quit;
            }
            let requests = &mut self.collection.requests;
            requests.remove(self.selected);
            if requests.is_empty() {
                requests.push(Request::default());
            }
            let index = self.selected.min(requests.len() - 1);
            self.select(index);
            self.dirty = true;
        }
        self.mode = Mode::Browse;
        Action::Continue
    }

    pub(crate) fn handle(&mut self, event: Event) -> Action {
        match event {
            Event::Key(key) if key.kind != KeyEventKind::Release => self.key(key),
            Event::Paste(text) if self.mode == Mode::Credential => {
                let text = Zeroizing::new(text);
                if text.chars().any(char::is_control) {
                    self.message = "Paste one line only".into();
                } else {
                    self.credential.push_str(&text);
                }
                Action::Continue
            }
            Event::Paste(text) if self.mode == Mode::Edit => {
                if self.field.single_line() && text.contains(['\r', '\n']) {
                    self.message = "Paste a single line here".into();
                } else {
                    self.editor.insert_str(text);
                }
                Action::Continue
            }
            _ => Action::Continue,
        }
    }

    pub(crate) fn masked_input(&self) -> String {
        "•".repeat(self.credential.chars().count().min(48))
    }

    fn credential_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {}
            KeyCode::Enter => {
                let request = &mut self.collection.requests[self.selected];
                if let Err(error) = credentials::insert(&Native, request, &self.credential) {
                    self.message = error.to_string();
                    return;
                }
                self.message = "Stored in OS keyring. Press s to save the reference".into();
                self.dirty = true;
                self.response = None;
            }
            KeyCode::Backspace => {
                self.credential.pop();
                return;
            }
            KeyCode::Char(c)
                if !c.is_control() && !key.modifiers.contains(KeyModifiers::CONTROL) =>
            {
                self.credential.push(c);
                return;
            }
            _ => return,
        }
        self.credential = Zeroizing::default();
        self.mode = Mode::Browse;
    }

    fn key(&mut self, key: KeyEvent) -> Action {
        use KeyCode::*;

        self.message.clear();
        if self.mode == Mode::Credential {
            self.credential_key(key);
            return Action::Continue;
        }
        if matches!(self.mode, Mode::ConfirmDelete | Mode::ConfirmQuit) {
            return self.confirm(key.code);
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            match key.code {
                Char('c') => {
                    self.apply();
                    return self.quit();
                }
                Char('s') => return self.command(Command::Save),
                Char('r') => return self.command(Command::Send),
                _ => {}
            }
        }
        match key.code {
            Tab | BackTab => {
                self.apply();
                self.field = if key.code == Tab {
                    self.field.next()
                } else {
                    self.field.previous()
                };
            }
            Esc if self.mode == Mode::Edit => self.apply(),
            Enter if self.mode == Mode::Edit && self.field.single_line() => self.apply(),
            _ if self.mode == Mode::Edit => {
                // Built-in editor shortcuts can insert line breaks even without Enter.
                if !self.field.single_line()
                    || key.modifiers.is_empty()
                    || key.modifiers == KeyModifiers::SHIFT
                {
                    self.editor.input(key);
                }
            }
            _ if key
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) => {}
            _ => return self.browse(key.code),
        }
        Action::Continue
    }

    fn browse(&mut self, code: KeyCode) -> Action {
        use KeyCode::*;

        match code {
            Char('a') => self.command(Command::Secret),
            Char('m') => self.command(Command::Method),
            Char('n') => self.command(Command::New),
            Char('s') => self.command(Command::Save),
            Char('h') => self.command(Command::ToggleResponse),
            Char('j') => self.command(Command::ScrollResponse(1)),
            Char('k') => self.command(Command::ScrollResponse(-1)),
            Enter => self.command(Command::Send),
            Up if self.selected > 0 => self.command(Command::Select(self.selected - 1)),
            Down => self.command(Command::Select(self.selected + 1)),
            Char('i') => {
                self.edit();
                Action::Continue
            }
            Char('d') => {
                self.mode = Mode::ConfirmDelete;
                Action::Continue
            }
            Char('q') => self.quit(),
            PageDown | PageUp => {
                if let Some(response) = &mut self.response {
                    response.text.scroll(if code == PageDown {
                        Scrolling::PageDown
                    } else {
                        Scrolling::PageUp
                    });
                }
                Action::Continue
            }
            _ => Action::Continue,
        }
    }

    fn edit_at(&mut self, field: Field, area: Rect, point: Position) {
        if self.mode != Mode::Edit || self.field != field {
            use ratatui::buffer::Buffer;
            use ratatui::widgets::Widget;

            self.apply();
            self.field = field;
            self.edit();
            // The editor calculates soft wraps at render time. Lay it out once
            // from the top so the very first click can target a wrapped line.
            self.editor.move_cursor(CursorMove::Top);
            self.editor.move_cursor(CursorMove::Head);
            (&self.editor).render(area, &mut Buffer::empty(area));
        }
        let (row, col) = self.editor.scroll_offset();
        let cursor = self.editor.screen_to_data(
            usize::from(row) + usize::from(point.y - area.y),
            usize::from(col) + usize::from(point.x - area.x),
        );
        if let (Ok(row), Ok(col)) = (cursor.0.try_into(), cursor.1.try_into()) {
            self.editor.move_cursor(CursorMove::Jump(row, col));
        }
    }

    pub(crate) fn command(&mut self, command: Command) -> Action {
        if !matches!(self.mode, Mode::Browse | Mode::Edit) {
            return Action::Continue;
        }
        self.message.clear();
        if !matches!(
            command,
            Command::Edit { .. } | Command::ScrollResponse(_) | Command::ScrollEditor(_)
        ) {
            self.apply();
        }
        match command {
            Command::Edit { field, area, point } => {
                self.edit_at(field, area, point);
            }
            Command::ScrollEditor(rows) => {
                self.editor.scroll((rows, 0));
            }
            Command::ScrollResponse(rows) => {
                if let Some(response) = &mut self.response {
                    response.text.scroll((rows, 0));
                }
            }
            Command::Secret => {
                self.field = Field::Headers;
                self.mode = Mode::Credential;
            }
            Command::Method => {
                let request = &mut self.collection.requests[self.selected];
                request.method = request.method.next();
                self.dirty = true;
                self.response = None;
            }
            Command::New => {
                self.collection.requests.push(Request::default());
                self.select(self.collection.requests.len() - 1);
                self.dirty = true;
                self.field = Field::Name;
                self.edit();
            }
            Command::Save => self.save(),
            Command::Send => return Action::Send,
            Command::Select(index) => {
                if index < self.collection.requests.len() && index != self.selected {
                    self.select(index);
                }
            }
            Command::ToggleResponse => {
                if let Some(response) = &mut self.response {
                    response.toggle_headers();
                }
            }
        }
        Action::Continue
    }

    fn save(&mut self) {
        match self.collection.save() {
            Ok(()) => {
                self.dirty = false;
                self.message = "Saved collection locally".into();
            }
            Err(error) => self.message = format!("Save failed: {error}"),
        }
    }

    fn quit(&mut self) -> Action {
        if self.dirty {
            self.mode = Mode::ConfirmQuit;
            Action::Continue
        } else {
            Action::Quit
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io;

    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use super::*;
    use crate::request::Method;
    use crate::view::View;

    fn press(app: &mut App, code: KeyCode) -> Action {
        app.handle(Event::Key(KeyEvent::new(code, KeyModifiers::NONE)))
    }

    #[test]
    fn editing_and_sending_are_separate_from_saving() -> io::Result<()> {
        use KeyCode::*;

        let directory = tempfile::tempdir()?;
        let path = directory.path().join("requests.json");
        let mut app = App::new(Collection::open(path.clone())?);
        press(&mut app, Char('m'));
        press(&mut app, Char('i'));
        app.handle(Event::Paste("http://localhost/search?q=test".into()));
        press(&mut app, Tab);
        press(&mut app, Char('i'));
        app.handle(Event::Paste("Content-Type: text/plain".into()));
        press(&mut app, Tab);
        press(&mut app, Char('i'));
        press(&mut app, Char('q'));
        assert_eq!(press(&mut app, Enter), Action::Continue);
        press(&mut app, Char('s'));
        press(&mut app, Esc);
        assert_eq!(press(&mut app, Enter), Action::Send);
        assert_eq!(app.current().method, Method::Post);
        assert_eq!(app.current().body, "q\ns");
        assert_eq!(app.current().headers, "Content-Type: text/plain");
        assert_eq!(app.current().url, "http://localhost/search?q=test");
        assert!(!path.exists());
        assert_eq!(press(&mut app, Char('q')), Action::Continue);
        press(&mut app, Esc);
        press(&mut app, Char('s'));
        assert_eq!(press(&mut app, Char('q')), Action::Quit);
        assert_eq!(Collection::open(path)?.requests, app.collection.requests);
        Ok(())
    }

    #[test]
    fn deleting_requires_confirmation_and_leaves_an_editable_draft() -> io::Result<()> {
        use KeyCode::*;

        let directory = tempfile::tempdir()?;
        let mut app = App::new(Collection::open(directory.path().join("requests.json"))?);
        press(&mut app, Char('n'));
        app.handle(Event::Paste("second".into()));
        press(&mut app, Esc);
        press(&mut app, Up);
        press(&mut app, Char('d'));
        press(&mut app, Esc);
        assert_eq!(app.collection.requests.len(), 2);
        press(&mut app, Char('d'));
        press(&mut app, Char('y'));
        assert_eq!(app.current().name, "second");
        press(&mut app, Char('d'));
        press(&mut app, Char('y'));
        assert_eq!(app.current(), &Request::default());
        Ok(())
    }

    #[test]
    fn renders_the_request_at_minimum_size() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let app = App::new(Collection::open(directory.path().join("requests.json"))?);
        let mut terminal =
            Terminal::new(TestBackend::new(68, 20)).expect("infallible test backend");
        terminal
            .draw(|frame| View::default().draw(frame, &app))
            .expect("infallible test backend");
        let screen: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        for label in [
            "Requests",
            "Name",
            "GET",
            "Headers",
            "Body",
            "Response",
            "Enter send",
        ] {
            assert!(screen.contains(label), "missing {label} on {screen}");
        }
        Ok(())
    }

    #[test]
    fn credential_input_is_masked_and_cancellation_clears_it() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let mut app = App::new(Collection::open(directory.path().join("requests.json"))?);
        press(&mut app, KeyCode::Char('a'));
        app.handle(Event::Paste("Authorization: Bearer sensitive-data".into()));
        assert!(!app.masked_input().is_empty());
        assert!(app.masked_input().chars().all(|c| c == '•'));
        assert_eq!(press(&mut app, KeyCode::Enter), Action::Continue);
        assert!(!app.message.contains("sensitive-data"));
        press(&mut app, KeyCode::Esc);
        assert!(app.masked_input().is_empty());
        assert!(app.current().headers.is_empty());
        assert!(!app.dirty);
        Ok(())
    }
}
