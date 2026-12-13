//! Drive the TUI without blocking keyboard input during network I/O.

use std::error::Error;
use std::io;
use std::time::Duration;

use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, EnableBracketedPaste, Event, KeyCode};
use ratatui::crossterm::execute;
use reqwest::Client;
use tokio::runtime::Runtime;

use crate::app::{Action, App, Mode};
use crate::response_view::ResponseView;
use crate::{http, ui};

pub(crate) fn run(
    terminal: &mut DefaultTerminal,
    app: &mut App,
    client: &Client,
    runtime: &Runtime,
) -> io::Result<()> {
    execute!(io::stdout(), EnableBracketedPaste)?;
    loop {
        terminal.draw(|frame| ui::draw(frame, app))?;
        let input = event::read()?;
        if !ui::fits(terminal.size()?) {
            // A hidden selection must never trigger a request or a save.
            if !app.dirty
                && app.mode == Mode::Browse
                && matches!(input, Event::Key(key) if key.code == KeyCode::Char('q'))
            {
                return Ok(());
            }
            continue;
        }
        match app.handle(input) {
            Action::Quit => return Ok(()),
            Action::Continue => {}
            Action::Send => {
                app.mode = Mode::Sending;
                app.response = None;
                send(terminal, app, client, runtime)?;
                app.mode = Mode::Browse;
            }
        }
    }
}

fn send(
    terminal: &mut DefaultTerminal,
    app: &mut App,
    client: &Client,
    runtime: &Runtime,
) -> io::Result<()> {
    let builder = match http::prepare(client, app.current()) {
        Ok(builder) => builder,
        Err(error) => {
            app.message = error;
            return Ok(());
        }
    };
    let task = runtime.spawn(http::send(builder));
    terminal.draw(|frame| ui::draw(frame, app))?;
    while !task.is_finished() {
        if event::poll(Duration::from_millis(40))? {
            match event::read()? {
                Event::Key(key) if key.code == KeyCode::Esc => {
                    task.abort();
                    app.message = "Cancelled".into();
                    return Ok(());
                }
                Event::Resize(..) => {
                    terminal.draw(|frame| ui::draw(frame, app))?;
                }
                _ => {}
            }
        }
    }
    match runtime.block_on(task).map_err(io::Error::other)? {
        Ok(response) => app.response = Some(ResponseView::new(&response)),
        Err(error) => {
            let error = error.without_url();
            let mut cause: &dyn Error = &error;
            while let Some(source) = cause.source() {
                cause = source;
            }
            app.message = format!("Request failed: {cause}");
        }
    }
    Ok(())
}
