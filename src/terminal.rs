//! Drive the TUI without blocking keyboard input during network I/O.

use std::error::Error;
use std::io;
use std::time::Duration;

use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{
    self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
    Event, KeyCode, KeyEventKind, MouseEventKind,
};
use ratatui::crossterm::execute;
use reqwest::Client;
use tokio::runtime::Runtime;

use crate::app::{Action, App, Mode};
use crate::http;
use crate::response_view::ResponseView;
use crate::view::{self, View};

/// Restore the extra input modes even if drawing or reading an event fails.
struct InputModes {
    mouse: bool,
}

impl Drop for InputModes {
    fn drop(&mut self) {
        let _ = execute!(io::stdout(), DisableMouseCapture, DisableBracketedPaste);
    }
}

impl InputModes {
    fn toggle_mouse(&mut self, app: &mut App) -> io::Result<()> {
        if self.mouse {
            execute!(io::stdout(), DisableMouseCapture)?;
            app.message = "Mouse off · F2 to enable".into();
        } else {
            execute!(io::stdout(), EnableMouseCapture)?;
            app.message = "Mouse on · F2 to disable".into();
        }
        self.mouse = !self.mouse;
        Ok(())
    }
}

fn read_action(
    terminal: &DefaultTerminal,
    view: &View,
    app: &mut App,
    modes: &mut InputModes,
) -> io::Result<Action> {
    loop {
        let input = event::read()?;
        if let Event::Mouse(mouse) = input {
            // Movement and release events are frequent. They never require a redraw.
            if modes.mouse
                && matches!(
                    mouse.kind,
                    MouseEventKind::Down(_) | MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
                )
                && let Some(command) = view.command(app, mouse, terminal.size()?)
            {
                return Ok(app.command(command));
            }
            continue;
        }
        if matches!(input, Event::Key(key) if key.code == KeyCode::F(2) && key.kind == KeyEventKind::Press)
            && matches!(app.mode, Mode::Browse | Mode::Edit)
        {
            modes.toggle_mouse(app)?;
            return Ok(Action::Continue);
        }
        if view::fits(terminal.size()?) {
            return Ok(app.handle(input));
        }
        if !app.dirty
            && app.mode == Mode::Browse
            && matches!(input, Event::Key(key) if key.code == KeyCode::Char('q'))
        {
            return Ok(Action::Quit);
        }
        return Ok(Action::Continue);
    }
}

pub(crate) fn run(
    terminal: &mut DefaultTerminal,
    app: &mut App,
    client: &Client,
    runtime: &Runtime,
) -> io::Result<()> {
    let mut modes = InputModes { mouse: true };
    execute!(io::stdout(), EnableBracketedPaste, EnableMouseCapture)?;
    let mut view = View::default();
    loop {
        terminal.draw(|frame| view.draw(frame, app))?;
        match read_action(terminal, &view, app, &mut modes)? {
            Action::Quit => return Ok(()),
            Action::Continue => {}
            Action::Send => {
                app.mode = Mode::Sending;
                app.response = None;
                send(terminal, app, client, runtime, &mut view)?;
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
    view: &mut View,
) -> io::Result<()> {
    let builder = match http::prepare(client, app.current()) {
        Ok(builder) => builder,
        Err(error) => {
            app.message = error;
            return Ok(());
        }
    };
    let task = runtime.spawn(http::send(builder));
    terminal.draw(|frame| view.draw(frame, app))?;
    while !task.is_finished() {
        if event::poll(Duration::from_millis(40))? {
            let cancel = match event::read()? {
                Event::Key(key) => key.code == KeyCode::Esc && key.kind != KeyEventKind::Release,
                Event::Mouse(mouse) => view.clicked_cancel(mouse),
                Event::Resize(..) => {
                    terminal.draw(|frame| view.draw(frame, app))?;
                    false
                }
                _ => false,
            };
            if cancel {
                task.abort();
                app.message = "Cancelled".into();
                return Ok(());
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
