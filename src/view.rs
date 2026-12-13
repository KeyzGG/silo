//! Terminal layout. Keep the request and its response visible together.

use ratatui::Frame;
use ratatui::crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::{Constraint, Layout, Margin, Position, Rect, Size};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, List, ListItem, ListState, Paragraph, Wrap};

use crate::app::{App, Command, Field, Mode};
use crate::credentials;

const ACCENT: Color = Color::LightCyan;

pub(crate) fn fits(size: Size) -> bool {
    size.width >= 68 && size.height >= 20
}

/// Hit testing uses only regions from the last rendered frame. The sidebar
/// offset comes from the list widget, including after a resize.
#[derive(Default)]
pub(crate) struct View {
    buttons: Vec<(Rect, Command)>,
    fields: Vec<(Rect, Field)>,
    list: ListState,
    sidebar: Rect,
    response: Rect,
    cancel: Rect,
    size: Size,
}

impl View {
    pub(crate) fn draw(&mut self, frame: &mut Frame, app: &App) {
        use Constraint::*;

        self.buttons.clear();
        self.fields.clear();
        self.cancel = Rect::default();
        self.size = frame.area().as_size();
        if !fits(self.size) {
            frame.render_widget(
                Paragraph::new("Resize Silo to at least 68 × 20"),
                frame.area(),
            );
            return;
        }
        let [header, area, status, help] =
            Layout::vertical([Length(1), Min(0), Length(1), Length(1)]).areas(frame.area());
        let [sidebar, main] = Layout::horizontal([Ratio(1, 4), Min(0)]).areas(area);
        let [name, url, headers, body, response] =
            Layout::vertical([Length(3), Length(3), Min(3), Min(3), Min(5)]).areas(main);
        self.toolbar(frame, header, app);
        self.sidebar = sidebar.inner(Margin::new(1, 1));
        requests(frame, sidebar, app, &mut self.list);
        let request = app.current();
        let method = reqwest::Method::from(request.method);
        for (outer, kind, label, value) in [
            (name, Field::Name, "Name", &request.name),
            (url, Field::Url, method.as_str(), &request.url),
            (headers, Field::Headers, "Headers", &request.headers),
            (body, Field::Body, "Body", &request.body),
        ] {
            self.fields.push((outer.inner(Margin::new(1, 1)), kind));
            field(frame, outer, app, kind, label, value);
        }
        self.buttons.push((
            Rect::new(url.x + 1, url.y, method.as_str().len() as u16 + 2, 1),
            Command::Method,
        ));
        self.response = response;
        if app.response.is_some() {
            self.buttons.push((
                Rect::new(response.x, response.y, response.width, 1),
                Command::ToggleResponse,
            ));
        }
        show_response(frame, response, app);
        footer(frame, status, help, app);
    }

    fn toolbar(&mut self, frame: &mut Frame, mut area: Rect, app: &App) {
        if app.mode == Mode::Sending {
            self.cancel = Rect::new(area.right() - 8, area.y, 8, 1);
            frame.render_widget(" Cancel ".black().on_yellow().bold(), self.cancel);
            area.width -= 9;
        } else if matches!(app.mode, Mode::Browse | Mode::Edit) {
            for (label, command) in [
                (" Send ", Command::Send),
                (" Save ", Command::Save),
                (" Secret ", Command::Secret),
                (" New ", Command::New),
            ] {
                let width = label.len() as u16;
                let rect = Rect::new(area.right() - width, area.y, width, 1);
                let color = if command == Command::Send {
                    ACCENT
                } else {
                    Color::Gray
                };
                frame.render_widget(label.black().bg(color).bold(), rect);
                self.buttons.push((rect, command));
                area.width -= width + 1;
            }
        }
        let title = Line::from(vec![
            " SILO ".black().bg(ACCENT).bold(),
            "  silo.local.json  ".bold(),
            if app.dirty {
                "● unsaved".yellow()
            } else {
                Span::default()
            },
        ]);
        frame.render_widget(title, area);
    }

    pub(crate) fn clicked_cancel(&self, mouse: MouseEvent) -> bool {
        mouse.kind == MouseEventKind::Down(MouseButton::Left)
            && self.cancel.contains(Position::new(mouse.column, mouse.row))
    }

    pub(crate) fn command(&self, app: &App, mouse: MouseEvent, size: Size) -> Option<Command> {
        if !fits(size) || self.size != size || !matches!(app.mode, Mode::Browse | Mode::Edit) {
            return None;
        }
        let point = Position::new(mouse.column, mouse.row);
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                if self.sidebar.contains(point) {
                    let index = self.list.offset() + usize::from(point.y - self.sidebar.y);
                    return (index < app.collection.requests.len())
                        .then_some(Command::Select(index));
                }
                for &(area, field) in &self.fields {
                    if area.contains(point) {
                        return Some(Command::Edit { field, area, point });
                    }
                }
                self.buttons
                    .iter()
                    .find(|(area, _)| area.contains(point))
                    .map(|(_, command)| *command)
            }
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                let down = mouse.kind == MouseEventKind::ScrollDown;
                let rows = if down { 3 } else { -3 };
                if self.sidebar.contains(point) {
                    let next = if down {
                        app.selected + 1
                    } else {
                        app.selected.checked_sub(1)?
                    };
                    return (next < app.collection.requests.len()).then_some(Command::Select(next));
                }
                if self.response.contains(point) && app.response.is_some() {
                    return Some(Command::ScrollResponse(rows));
                }
                if app.mode == Mode::Edit
                    && self
                        .fields
                        .iter()
                        .any(|(area, field)| *field == app.field && area.contains(point))
                {
                    return Some(Command::ScrollEditor(rows));
                }
                None
            }
            _ => None,
        }
    }
}

fn requests(frame: &mut Frame, area: Rect, app: &App, state: &mut ListState) {
    let items = app.collection.requests.iter().map(|request| {
        let name = if request.name.is_empty() {
            "Untitled"
        } else {
            &request.name
        };
        let method = reqwest::Method::from(request.method);
        ListItem::new(Line::from(vec![
            format!("{} ", method.as_str()).fg(ACCENT),
            name.into(),
        ]))
    });
    let list = List::new(items)
        .block(
            Block::bordered()
                .title(" Requests ")
                .border_style(Color::Gray),
        )
        .style(Style::default().white())
        .highlight_symbol("› ")
        .highlight_style(Style::default().bg(Color::DarkGray).white().bold());
    state.select(Some(app.selected));
    frame.render_stateful_widget(list, area, state);
}

fn field(frame: &mut Frame, area: Rect, app: &App, field: Field, label: &str, value: &str) {
    let active = app.field == field;
    let color = if active { ACCENT } else { Color::Gray };
    let block = Block::bordered()
        .title(format!(" {label} "))
        .border_style(color);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if active && app.mode == Mode::Credential {
        frame.render_widget(Paragraph::new(app.masked_input()).fg(ACCENT), inner);
    } else if active && app.mode == Mode::Edit {
        frame.render_widget(&app.editor, inner);
    } else if field == Field::Headers && !value.is_empty() {
        let lines: Vec<_> = value
            .lines()
            .map(|line| match line.split_once(':') {
                Some((name, value))
                    if credentials::sensitive(name) || value.trim().starts_with("{{silo:") =>
                {
                    Line::from(format!("{name}: ••••••••"))
                }
                _ => Line::from(line),
            })
            .collect();
        frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
    } else if value.is_empty() {
        let hint = match field {
            Field::Name => "Untitled",
            Field::Url => "Click or press i to enter an http:// or https:// URL",
            Field::Headers => "Name: value  ·  one per line",
            Field::Body => "Raw request body",
        };
        frame.render_widget(Paragraph::new(hint.dark_gray()), inner);
    } else {
        frame.render_widget(Paragraph::new(value).wrap(Wrap { trim: false }), inner);
    }
}

fn show_response(frame: &mut Frame, area: Rect, app: &App) {
    if let Some(response) = &app.response {
        let view = if response.showing_headers {
            "Headers"
        } else {
            "Body"
        };
        let color = if response.success {
            Color::LightGreen
        } else {
            Color::Yellow
        };
        let title = format!(" {view}  ·  {} ", response.summary);
        let block = Block::bordered().title(title.fg(color));
        let inner = block.inner(area);
        frame.render_widget(block, area);
        frame.render_widget(&response.text, inner);
    } else {
        let hint = if app.mode == Mode::Sending {
            "Sending…"
        } else {
            "Enter to send request"
        };
        frame.render_widget(
            Paragraph::new(hint.dark_gray()).block(Block::bordered().title(" Response ")),
            area,
        );
    }
}

fn footer(frame: &mut Frame, status: Rect, help: Rect, app: &App) {
    let (message, keys) = match app.mode {
        Mode::Browse => (
            " ↑↓ select   n new   d delete   a secret   h headers   j/k scroll",
            " Tab field   i edit   m method   Enter send   s save   q quit",
        ),
        Mode::Credential => (
            " SECRET HEADER   Type Name: value including any Bearer prefix",
            " Enter store in OS keyring   Esc cancel",
        ),
        Mode::Edit => (
            " EDIT",
            " Esc apply   Tab next field   Ctrl+R send   Ctrl+S save",
        ),
        Mode::ConfirmDelete => (
            " Delete this request from the collection?",
            " y delete   any other key cancel",
        ),
        Mode::ConfirmQuit => (
            " Discard unsaved changes?",
            " y quit   any other key cancel",
        ),
        Mode::Sending => (" Waiting for response", " Esc cancel"),
    };
    if app.message.is_empty() {
        frame.render_widget(Paragraph::new(message), status);
    } else {
        frame.render_widget(Paragraph::new(app.message.as_str()).yellow(), status);
    }
    frame.render_widget(Paragraph::new(keys).fg(ACCENT), help);
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::time::Duration;

    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::crossterm::event::{Event, KeyModifiers};
    use reqwest::StatusCode;

    use super::*;
    use crate::app::Action;
    use crate::collection::Collection;
    use crate::http::Response;
    use crate::request::Request;
    use crate::response_view::ResponseView;

    fn mouse(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
        MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        }
    }

    fn click(x: u16, y: u16) -> MouseEvent {
        mouse(MouseEventKind::Down(MouseButton::Left), x, y)
    }

    fn draw(app: &App, size: Size) -> View {
        let mut view = View::default();
        let mut terminal = Terminal::new(TestBackend::new(size.width, size.height))
            .expect("infallible test backend");
        terminal
            .draw(|frame| view.draw(frame, app))
            .expect("infallible test backend");
        view
    }

    #[test]
    fn click_positions_the_cursor_and_send_applies_edits() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let mut app = App::new(Collection::open(directory.path().join("requests.json"))?);
        app.collection.requests[0].url = "https://example.org/".into();
        let size = Size::new(80, 24);
        let view = draw(&app, size);
        let edit = view.command(&app, click(29, 5), size).expect("URL field");
        assert_eq!(app.command(edit), Action::Continue);
        assert_eq!(app.editor.cursor(), (0, 8));
        app.handle(Event::Paste("api.".into()));
        let send = view.command(&app, click(77, 0), size).expect("Send button");
        assert_eq!(app.command(send), Action::Send);
        assert_eq!(app.current().url, "https://api.example.org/");
        assert!(app.dirty);
        Ok(())
    }

    #[test]
    fn only_visible_controls_handle_clicks() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let mut app = App::new(Collection::open(directory.path().join("requests.json"))?);
        let size = Size::new(68, 20);
        let view = draw(&app, size);
        assert_eq!(
            view.command(&app, click(19, 4), size),
            Some(Command::Method)
        );
        assert_eq!(view.command(&app, click(65, 0), size), Some(Command::Send));
        assert_eq!(view.command(&app, click(65, 0), Size::new(80, 24)), None);
        assert_eq!(view.command(&app, click(2, 3), size), None);
        let release = mouse(MouseEventKind::Up(MouseButton::Left), 65, 0);
        assert_eq!(view.command(&app, release, size), None);
        for mode in [
            Mode::Credential,
            Mode::ConfirmDelete,
            Mode::ConfirmQuit,
            Mode::Sending,
        ] {
            app.mode = mode;
            assert_eq!(view.command(&app, click(65, 0), size), None);
            assert_eq!(app.command(Command::Send), Action::Continue);
        }
        let sending = draw(&app, size);
        assert!(sending.clicked_cancel(click(65, 0)));
        assert!(!sending.clicked_cancel(release));
        Ok(())
    }

    #[test]
    fn sidebar_uses_the_rendered_offset_and_wheel_direction() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let mut app = App::new(Collection::open(directory.path().join("requests.json"))?);
        app.collection.requests.resize_with(20, Request::default);
        app.selected = 19;
        let size = Size::new(68, 20);
        let view = draw(&app, size);
        assert_eq!(
            view.command(&app, click(2, 2), size),
            Some(Command::Select(5))
        );
        let up = mouse(MouseEventKind::ScrollUp, 3, 3);
        assert_eq!(view.command(&app, up, size), Some(Command::Select(18)));
        Ok(())
    }

    #[test]
    fn wheel_scrolls_the_response_independently_of_selection() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let mut app = App::new(Collection::open(directory.path().join("requests.json"))?);
        app.response = Some(ResponseView::new(&Response {
            status: StatusCode::OK,
            elapsed: Duration::ZERO,
            headers: "x-test: yes".into(),
            body: "example\n".repeat(80).into_bytes(),
            truncated: false,
        }));
        let size = Size::new(80, 24);
        let view = draw(&app, size);
        let down = mouse(MouseEventKind::ScrollDown, 32, view.response.y + 1);
        app.command(view.command(&app, down, size).expect("response wheel"));
        assert_eq!(
            app.response
                .as_ref()
                .expect("response")
                .text
                .scroll_offset()
                .0,
            3
        );
        app.command(
            view.command(&app, click(32, view.response.y), size)
                .expect("response title"),
        );
        assert!(app.response.as_ref().expect("response").showing_headers);
        Ok(())
    }
}
