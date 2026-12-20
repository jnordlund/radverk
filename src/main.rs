mod agent_cli;
mod app;
mod browse;
mod cell;
mod change_password;
mod cli;
mod collab;
mod columns;
mod compare;
mod connections;
mod containers;
mod csv_create;
mod demo;
mod designer;
mod dialog;
mod document;
mod editor;
mod files;
mod help;
mod history;
mod layout;
mod library;
mod mcp;
mod metadata;
mod object_search;
mod palette;
#[cfg(target_os = "linux")]
mod password;
mod plan;
mod profiler;
mod profiles;
mod project;
mod provision;
mod query;
mod relations;
mod restore;
mod rows;
mod schema_compare;
mod scripting;
mod sql_tools;
mod store;
mod syntax;
mod transfer;
mod workspace;
use radverk::grid;
mod input;
mod inspector;
mod ui;
use crossterm::{
    event::{
        self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
        Event, MouseEventKind,
    },
    execute,
};
use std::{
    io,
    time::{Duration, Instant},
};

struct Capture;
impl Drop for Capture {
    fn drop(&mut self) {
        let _ = execute!(io::stdout(), DisableMouseCapture, DisableBracketedPaste);
    }
}
fn main() -> io::Result<()> {
    #[cfg(target_os = "linux")]
    let _session = radverk::storage::vault::Session;
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args == ["mcp"] {
        return mcp::serve();
    }
    if let Some(code) = agent_cli::dispatch(&args)? {
        if code != 0 {
            std::process::exit(code);
        }
        return Ok(());
    }
    let Some(launch) = cli::parse(&args).map_err(io::Error::other)? else {
        return Ok(());
    };
    let local = launch.local_history.then_some(launch.target);
    let mut app = app::App::launch(launch);
    if args.is_empty() {
        match radverk::storage::Profiles::load() {
            Ok(settings) if settings.profiles.is_empty() => {
                app.dialog = Some(app::Dialog::Profiles(Box::new(profiles::Panel::welcome(
                    settings,
                ))));
            }
            Err(error) => app.notice = error.into(),
            _ => {}
        }
    }
    if let Some(target) = local {
        let root = radverk::storage::Profiles::path()
            .map_err(io::Error::other)?
            .with_file_name("history");
        history::Store::open(&root, &mut app, target).map_err(io::Error::other)?;
    }
    run_ui(app)
}

fn run_ui(mut app: app::App) -> io::Result<()> {
    loop {
        run_workspace(&mut app)?;
        let Some(launch) = app.next_launch.take() else {
            return Ok(());
        };
        // Finish the demo (including its optional local history) before opening
        // a fresh workspace. Never assign a real target to a demo tab.
        app = app::App::launch(launch);
    }
}

fn run_workspace(app: &mut app::App) -> io::Result<()> {
    app.load_shortcuts();
    ratatui::run(|terminal| -> io::Result<()> {
        let _capture = Capture;
        execute!(io::stdout(), EnableMouseCapture, EnableBracketedPaste)?;
        let mut next = Instant::now();
        let mut agent_poll = next;
        app.poll_syntax(next);
        terminal.draw(|f| ui::draw(f, app))?;
        while !app.quit {
            let timeout = if app.busy() {
                next.saturating_duration_since(Instant::now())
            } else if app.restoring() {
                // A stalled filesystem may take minutes. Avoid redrawing every frame.
                Duration::from_millis(100)
            } else {
                Duration::from_secs(60)
            };
            let timeout = if app.agents.active() {
                timeout.min(agent_poll.saturating_duration_since(Instant::now()))
            } else {
                timeout
            };
            let mut dirty = false;
            if event::poll(timeout.min(app.syntax.timeout(Instant::now())))? {
                let input = event::read()?;
                if !matches!(input,Event::Mouse(m) if m.kind==MouseEventKind::Moved) {
                    app.input(input);
                    dirty = true;
                }
            }
            if app.agents.active() && Instant::now() >= agent_poll {
                dirty |= app.poll_agents();
                agent_poll = Instant::now() + Duration::from_millis(100);
            }
            if app.busy() && Instant::now() >= next {
                app.tick();
                next = Instant::now() + Duration::from_millis(20);
                dirty = true;
            }
            if app.restoring() {
                dirty |= app.poll_restores();
            }
            if !app.quit {
                dirty |= app.poll_syntax(Instant::now());
            }
            if dirty && !app.quit {
                terminal.draw(|f| ui::draw(f, app))?;
            }
        }
        Ok(())
    })?;
    let history = app
        .history_store
        .as_ref()
        .map(|store| store.save(&app.history))
        .transpose();
    if let Some(workspace) = &app.workspace {
        workspace.save(app).map_err(io::Error::other)?;
    }
    history.map_err(io::Error::other)?;
    Ok(())
}

#[cfg(test)]
mod tests;
