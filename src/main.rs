mod about;
mod agent_cli;
mod app;
mod browse;
mod cell;
mod change_password;
mod cli;
mod closing;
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
#[cfg(test)]
mod fragments;
mod help;
mod history;
mod jobs;
mod layout;
mod library;
mod mcp;
mod metadata;
mod object_search;
mod palette;
mod password;
mod plan;
mod profiler;
mod profiles;
mod project;
mod provision;
mod query;
mod recovery;
mod relations;
mod restore;
mod rows;
mod schema_compare;
mod script_review;
mod scripting;
mod settings;
mod sidebar;
mod sql_tools;
mod store;
mod syntax;
mod transfer;
mod workspace;
use radverk::grid;
mod identity;
mod input;
mod inspection;
mod inspector;
mod procedure;
mod ui;
use crossterm::{
    event::{
        self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
        Event, MouseEventKind,
    },
    execute,
};
use std::{
    io::{self, Write},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

struct Capture;
impl Drop for Capture {
    fn drop(&mut self) {
        let _ = execute!(
            io::stdout(),
            DisableMouseCapture,
            DisableBracketedPaste,
            event::DisableFocusChange
        );
    }
}
fn main() -> std::process::ExitCode {
    match run() {
        Ok(code) => code.into(),
        Err(error) => {
            let _ = writeln!(io::stderr(), "Error: {error}");
            if error.kind() == io::ErrorKind::InvalidInput {
                2.into()
            } else {
                std::process::ExitCode::FAILURE
            }
        }
    }
}

fn run() -> io::Result<u8> {
    let _session = radverk::storage::session::Session;
    let args: Vec<_> = std::env::args_os()
        .skip(1)
        .map(|arg| {
            arg.into_string().map_err(|_| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "Arguments must be valid UTF-8. Run `radverk --help`.",
                )
            })
        })
        .collect::<io::Result<_>>()?;
    let launch = match cli::parse(&args)? {
        cli::Mode::Launch(launch) => launch,
        cli::Mode::Exit(code) => return Ok(code),
        #[cfg(target_os = "linux")]
        cli::Mode::RexMcp(target) => return mcp::rex::serve(target).map(|()| 0),
        cli::Mode::Mcp => return mcp::serve().map(|()| 0),
    };
    let local = launch.local_history.then_some(launch.target);
    let mut app = app::App::launch(launch);
    if args.is_empty() {
        welcome(&mut app);
    }
    if let Some(target) = local {
        let root = radverk::storage::Profiles::path()?.with_file_name("history");
        history::Store::open(&root, &mut app, target)?;
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    app.start_rex_demo();
    run_ui(app).map(|()| 0)
}

fn welcome(app: &mut app::App) {
    match radverk::storage::Profiles::load() {
        Ok(settings) => {
            app.dialog = Some(app::Dialog::Profiles(Box::new(profiles::Panel::welcome(
                settings,
            ))));
        }
        Err(error) => app.notice = error.into(),
    }
}

static TERMINATING: AtomicBool = AtomicBool::new(false);

fn run_ui(mut app: app::App) -> io::Result<()> {
    // Wake Crossterm's existing resize pipe instead of shortening idle polls.
    // The signal iterator runs outside the async-signal context.
    let mut signals = signal_hook::iterator::Signals::new([libc::SIGHUP, libc::SIGTERM])?;
    std::thread::Builder::new()
        .name("terminal-exit".into())
        .spawn(move || {
            if signals.forever().next().is_some() {
                TERMINATING.store(true, Ordering::Release);
                let _ = signal_hook::low_level::raise(libc::SIGWINCH);
            }
        })?;
    loop {
        run_workspace(&mut app)?;
        if TERMINATING.load(Ordering::Acquire) {
            return Ok(());
        }
        let Some(launch) = app.next_launch.take() else {
            return Ok(());
        };
        // Finish the demo (including its optional local history) before opening
        // a fresh workspace. Never assign a real target to a demo tab.
        app = app::App::launch(launch.prepare()?);
    }
}

fn run_workspace(app: &mut app::App) -> io::Result<()> {
    about::remember_binary();
    app.load_settings();
    app.load_profile_stars();
    app.init_recovery();
    app.load_shortcuts();
    app.places = files::picker::Places::read();
    app.styles = sql_tools::styles::Styles::load();
    let mut terminal = ratatui::try_init()?;
    let capture = Capture;
    let result = (|| -> io::Result<()> {
        execute!(
            io::stdout(),
            EnableMouseCapture,
            EnableBracketedPaste,
            event::EnableFocusChange
        )?;
        let mut next = Instant::now();
        let mut agent_poll = next;
        app.poll_syntax(next);
        terminal.draw(|f| ui::draw(f, app))?;
        while !app.quit && !TERMINATING.load(Ordering::Acquire) {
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
            let watch_ticket =
                matches!(&app.dialog,Some(app::Dialog::Identity(p)) if p.ticket.is_some());
            let timeout = if watch_ticket {
                timeout.min(Duration::from_secs(15))
            } else {
                timeout
            };
            let mut dirty = watch_ticket;
            let expiry = app.sources.iter().filter_map(|s| s.recovered_until).min();
            let timeout = expiry.map_or(timeout, |until| {
                timeout.min(until.saturating_duration_since(Instant::now()))
            });
            // Crossterm's Unix poll backend skips input entirely at zero.
            // Keep keys responsive even when a slow frame ran past the next tick.
            let timeout = timeout.min(app.recovery.timeout(Instant::now()));
            let timeout = timeout.min(app.syntax.timeout(Instant::now()));
            let ready = event::poll(timeout.max(Duration::from_millis(1)))?;
            if TERMINATING.load(Ordering::Acquire) {
                break;
            }
            if ready {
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
            if app.recovery.timeout(Instant::now()).is_zero() {
                app.recovery_tick(Instant::now());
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
            if expiry.is_some_and(|until| Instant::now() >= until) {
                for source in &mut app.sources {
                    if source
                        .recovered_until
                        .is_some_and(|until| Instant::now() >= until)
                    {
                        source.recovered_until = None;
                        dirty = true;
                    }
                }
            }
            if dirty && !app.quit {
                app.offer_recovery();
                terminal.draw(|f| ui::draw(f, app))?;
            }
        }
        Ok(())
    })();
    // A disconnected PTY may fail on any write, even during Drop. Persist
    // references and opted-in history first. Keep existing recovery copies
    // unless the user completed the ordinary close flow.
    let saved = save_workspace(app);
    drop(capture);
    let restored = ratatui::try_restore();
    if terminal.show_cursor().is_err() {
        // Terminal::drop would retry and panic printing to the same dead PTY.
        // This is the final terminal of a terminating process.
        std::mem::forget(terminal);
    }
    saved?;
    // On macOS a closed PTY can fail a draw or flush before the signal
    // thread sees SIGHUP. Check the terminal itself, after handling save errors.
    let result = result.and(restored);
    if result.is_err() && stdout_hung_up() {
        TERMINATING.store(true, Ordering::Release);
    }
    if TERMINATING.load(Ordering::Acquire) {
        return Ok(());
    }
    result
}

fn stdout_hung_up() -> bool {
    let mut output = libc::pollfd {
        fd: libc::STDOUT_FILENO,
        events: libc::POLLOUT,
        revents: 0,
    };
    // SAFETY: one initialized descriptor, borrowed for this nonblocking poll.
    let ready = unsafe { libc::poll(&mut output, 1, 0) };
    ready == 1 && output.revents & libc::POLLHUP != 0
}

fn save_workspace(app: &mut app::App) -> io::Result<()> {
    let cleanup = app.quit.then(|| app.recovery.finish()).transpose();
    let places = app.places.persist();
    let history = app
        .history_store
        .as_ref()
        .map(|store| store.save(&app.history))
        .transpose();
    if let Some(workspace) = &app.workspace {
        workspace.save(app)?;
        let _ = workspace.remember();
    }
    cleanup?;
    places?;
    history?;
    Ok(())
}

#[cfg(test)]
mod tests;
