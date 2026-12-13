//! A read-only, scrollable preview of the most recent exchange.

use ratatui::style::Style;
use ratatui_textarea::{TextArea, WrapMode};

use crate::http::Response;

pub(crate) struct ResponseView {
    pub(crate) summary: String,
    pub(crate) text: TextArea<'static>,
    pub(crate) success: bool,
    pub(crate) showing_headers: bool,
    alternate: TextArea<'static>,
}

fn preview(text: &str) -> TextArea<'static> {
    // Never pass remote control sequences through to the terminal.
    let mut area = TextArea::from(text.lines().map(|line| {
        line.chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect::<String>()
    }));
    area.set_wrap_mode(WrapMode::Glyph);
    area.set_cursor_style(Style::default());
    area.set_cursor_line_style(Style::default());
    area
}

impl ResponseView {
    pub(crate) fn new(response: &Response) -> Self {
        let suffix = if response.truncated {
            "+ (truncated)"
        } else {
            ""
        };
        let summary = format!(
            "{}  ·  {} ms  ·  {} B{suffix}",
            response.status,
            response.elapsed.as_millis(),
            response.body.len()
        );
        let body = String::from_utf8_lossy(&response.body);
        Self {
            summary,
            text: preview(if body.is_empty() {
                "(empty body)"
            } else {
                &body
            }),
            success: response.status.is_success(),
            showing_headers: false,
            alternate: preview(&response.headers),
        }
    }

    pub(crate) fn toggle_headers(&mut self) {
        std::mem::swap(&mut self.text, &mut self.alternate);
        self.showing_headers = !self.showing_headers;
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use reqwest::StatusCode;

    use super::*;

    #[test]
    fn switches_previews_without_emitting_terminal_commands() {
        let response = Response {
            status: StatusCode::OK,
            elapsed: Duration::from_millis(12),
            headers: "x-example: yes".into(),
            body: b"hello\x1b[2J\xff".to_vec(),
            truncated: true,
        };
        let mut view = ResponseView::new(&response);
        assert!(view.summary.contains("truncated"), "{}", view.summary);
        assert_eq!(view.text.lines(), &["hello [2J�"]);
        view.toggle_headers();
        assert_eq!(view.text.lines(), &["x-example: yes"]);
        view.toggle_headers();
        assert_eq!(view.text.lines(), &["hello [2J�"]);
    }
}
