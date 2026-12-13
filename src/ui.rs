//! Terminal layout. Keep the request and its response visible together.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect, Size};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, List, ListItem, ListState, Paragraph, Wrap};

use crate::app::{App, Field, Mode};
use crate::credentials;

const ACCENT: Color = Color::LightCyan;

pub(crate) fn fits(size: Size) -> bool {
    size.width >= 68 && size.height >= 20
}

pub(crate) fn draw(frame: &mut Frame, app: &App) {
    use Constraint::*;

    if !fits(frame.area().as_size()) {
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

    let title = Line::from(vec![
        " SILO ".black().bg(ACCENT).bold(),
        "  LOCAL  /  silo.local.json  ".bold(),
        if app.dirty {
            "● unsaved".yellow()
        } else {
            Span::default()
        },
    ]);
    frame.render_widget(title, header);
    requests(frame, sidebar, app);

    let request = app.current();
    field(frame, name, app, Field::Name, "Name", &request.name);
    let method = reqwest::Method::from(request.method);
    field(frame, url, app, Field::Url, method.as_str(), &request.url);
    field(
        frame,
        headers,
        app,
        Field::Headers,
        "Headers",
        &request.headers,
    );
    field(frame, body, app, Field::Body, "Body", &request.body);
    show_response(frame, response, app);
    footer(frame, status, help, app);
}

fn requests(frame: &mut Frame, area: Rect, app: &App) {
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
    let mut state = ListState::default().with_selected(Some(app.selected));
    frame.render_stateful_widget(list, area, &mut state);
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
            Field::Url => "Press i to enter an http:// or https:// URL",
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
