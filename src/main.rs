//! Silo, a project-local terminal HTTP client.

mod app;
mod collection;
mod credentials;
mod http;
mod request;
mod response_view;
mod terminal;
mod ui;

use std::error::Error;
use std::io;

use ratatui::crossterm::event::DisableBracketedPaste;
use ratatui::crossterm::execute;
use tokio::runtime::Builder;

use crate::app::App;
use crate::collection::Collection;

fn main() -> Result<(), Box<dyn Error>> {
    let collection = Collection::open("silo.local.json".into())
        .map_err(|error| io::Error::other(format!("Cannot open silo.local.json: {error}")))?;
    let mut app = App::new(collection);
    let client = http::client()?;
    let runtime = Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()?;
    let mut terminal = ratatui::try_init()?;
    let result = terminal::run(&mut terminal, &mut app, &client, &runtime);
    let paste = execute!(io::stdout(), DisableBracketedPaste);
    ratatui::try_restore()?;
    paste?;
    result?;
    Ok(())
}
