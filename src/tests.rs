mod activity;
mod approval;
mod baselines;
mod cell;
mod compare;
mod completion;
mod connections;
mod csv_create;
mod csv_import;
mod database;
mod designer;
mod diagnostics;
mod documents;
mod editor;
mod editor_tools;
mod export;
mod history;
mod inspection;
mod inspector;
mod layout;
mod library;
mod live;
mod metadata;
mod mouse_guide;
mod navigation;
mod object_search;
mod paging;
mod palette;
mod paths;
mod plan;
mod procedure;
mod profiles;
mod project;
mod properties;
mod recovery_names;
mod relations;
mod results;
pub(crate) use results::message_fixture;
mod rows;
mod schema_compare;
mod scripting;
mod shortcuts;
mod sidebar;
mod sql_tools;
mod sqlcmd;
mod store;
mod streaming;
mod syntax;
mod transactions;
mod workspace;

use super::{
    app::{
        Action::{self, *},
        App, Dialog, Pane, Status,
    },
    demo, ui,
};
use crate::{
    browse::Command::*, history::Command::PickHistory, provision::Command::*,
    relations::Command::FollowRelation,
};
use crossterm::event::{
    Event,
    KeyCode::{self, *},
    KeyEvent, KeyModifiers as Mods,
    MouseButton::Left as L,
    MouseEvent, MouseEventKind as Mouse,
};
use radverk::storage::Environment;
use ratatui::{Terminal, backend::TestBackend, layout::Rect};
use std::time::{Duration, Instant};

pub(crate) fn paint(app: &mut App, w: u16, h: u16) -> String {
    let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
    term.draw(|f| ui::draw(f, app)).unwrap();
    term.backend()
        .buffer()
        .content
        .iter()
        .map(|cell| cell.symbol())
        .collect()
}
pub(crate) fn key(app: &mut App, k: KeyCode) {
    app.input(Event::Key(KeyEvent::new(k, Mods::empty())))
}

#[track_caller]
fn assert_no_modified_arrow_actions(app: &mut App, arrows: [KeyCode; 2]) {
    let dialog = app.dialog.as_mut().expect("Expected an open dialog");
    for code in arrows {
        for modifier in [Mods::CONTROL, Mods::ALT, Mods::SHIFT] {
            let event = KeyEvent::new(code, modifier);
            assert_eq!(dialog.key(event, &mut 0), None, "{event:?}");
        }
    }
}

pub(crate) fn ctrl(app: &mut App, c: char) {
    app.input(Event::Key(KeyEvent::new(Char(c), Mods::CONTROL)))
}
fn find(app: &App, a: Action) -> Rect {
    app.hits
        .iter()
        .find(|(_, id)| *id == a)
        .unwrap_or_else(|| panic!("Missing {a:?}"))
        .0
}
fn mouse(app: &mut App, kind: Mouse, x: u16, y: u16) {
    app.input(Event::Mouse(MouseEvent {
        kind,
        column: x,
        row: y,
        modifiers: Mods::empty(),
    }))
}
pub(crate) fn click(app: &mut App, a: impl Into<Action>) {
    let r = find(app, a.into());
    mouse(app, Mouse::Down(L), r.x, r.y);
    mouse(app, Mouse::Up(L), r.x, r.y);
}

// Find the painted arrow independently of the registered mouse targets.
#[track_caller]
pub(crate) fn click_choice(app: &mut App, width: u16, height: u16, label: &str, arrow: char) {
    let mut term = Terminal::new(TestBackend::new(width, height)).unwrap();
    term.draw(|f| ui::draw(f, app)).unwrap();
    let cells = &term.backend().buffer().content;
    for (y, row) in cells.chunks(width as usize).enumerate() {
        let line: String = row.iter().map(|cell| cell.symbol()).collect();
        if line.contains(label)
            && let Some(x) = row.iter().position(|cell| cell.symbol().starts_with(arrow))
        {
            mouse(app, Mouse::Down(L), x as u16, y as u16);
            mouse(app, Mouse::Up(L), x as u16, y as u16);
            return;
        }
    }
    panic!("Missing {arrow} on {label}");
}

pub(crate) fn settle(a: &mut App) {
    settle_with_timeout(a, Duration::from_secs(3));
}

pub(crate) fn settle_with_timeout(a: &mut App, timeout: Duration) {
    let start = Instant::now();
    while a.busy() || a.restoring() {
        a.tick();
        a.poll_restores();
        std::thread::sleep(Duration::from_millis(1));
        assert!(
            start.elapsed() < timeout,
            "Background jobs still pending after {timeout:?}"
        );
    }
}

pub(crate) fn query_fixture(environment: &str) -> App {
    let environment: Environment = environment.parse().unwrap();
    let mut app = App::new();
    app.tabs.clear();
    app.sources = vec![crate::workspace::Source::new(radverk::storage::Profile {
        name: "fixture".into(),
        host: "127.0.0.1".into(),
        port: Some(1433),
        instance: None,
        user: "radverk_probe".into(),
        kerberos: false,
        entra: None,
        database: "radverk_test".into(),
        group: String::new(),
        color: None,
        environment,
        id: uuid::Uuid::new_v4().to_string(),
        editor: Default::default(),
        #[cfg(target_os = "macos")]
        session_only: false,
        #[cfg(target_os = "linux")]
        secret_service: false,
        trust_server_certificate: environment == Environment::Local,
        server_certificate: None,
    })];
    app.select_target(0);
    app.act(New);
    app
}

impl crate::workspace::Source {
    pub(crate) fn fixture_row(&mut self, name: &str) -> usize {
        let index = self
            .catalog
            .objects
            .iter()
            .position(|obj| {
                obj.name.eq_ignore_ascii_case(name) || obj.label().eq_ignore_ascii_case(name)
            })
            .unwrap();
        self.reveal(index).unwrap()
    }
}

/// End the session while a transaction is open, before the server confirms.
fn lose_session(tab: &mut crate::app::Tab) {
    use radverk::db::execution::{Event as Sql, Outcome, Report};
    tab.query.transaction = true;
    tab.apply_event(Sql::Finished(Report {
        diagnostics: vec![],
        origin: None,
        login_failed: false,
        errors: vec![],
        outcome: Outcome::Disconnected,
        database: "radverk_test".into(),
        transaction: false,
        partial: false,
        messages: "Session lost · Outcome unknown.".into(),
    }));
}

pub(crate) fn isolated_sources() -> App {
    use radverk::{db, storage::Secret};
    let mut app = query_fixture("DEV");
    app.sources.push(query_fixture("PROD").sources.remove(0));
    for s in &mut app.sources {
        s.profile.port = Some(std::env::var("RADVERK_TEST_PORT").unwrap().parse().unwrap());
        s.login = |p| {
            let password = Secret::new(std::env::var("RADVERK_TEST_PASSWORD").unwrap());
            let mut cfg = db::config(p, &password)?;
            cfg.trust_cert_ca(std::env::var("RADVERK_TEST_CERT").unwrap());
            Ok(cfg)
        };
    }
    app
}

fn isolated_app() -> App {
    let mut app = isolated_sources();
    for s in &mut app.sources {
        s.refresh();
    }
    // Allow both initial catalog connections to finish on a cold SQL Server.
    settle_with_timeout(&mut app, Duration::from_secs(30));
    for s in &app.sources {
        assert!(!s.catalog.objects.is_empty(), "{}", s.status);
    }
    app
}

fn parse_launch(args: &[String]) -> crate::cli::Launch {
    let crate::cli::Mode::Launch(launch) = crate::cli::parse(args).unwrap() else {
        panic!("expected a workspace launch")
    };
    launch
}

// Keep settings and profile favorites out of the parent test process.
fn with_temporary_config(test: impl FnOnce(&std::path::Path)) {
    use std::{env, process::Command};
    const CHILD: &str = "RADVERK_TEMPORARY_CONFIG_TEST";
    let thread = std::thread::current();
    let name = thread.name().unwrap();
    if env::var(CHILD).as_deref() == Ok(name) {
        let root = std::path::PathBuf::from(env::var_os("RADVERK_CONFIG_DIR").unwrap());
        assert_eq!(
            std::fs::read_to_string(root.join("test-name")).unwrap(),
            name
        );
        test(&root);
        std::fs::write(root.join("passed"), name).unwrap();
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("test-name"), name).unwrap();
    let status = Command::new(env::current_exe().unwrap())
        .env(CHILD, name)
        .env("RADVERK_CONFIG_DIR", dir.path())
        .env("HOME", dir.path())
        .env_remove("XDG_CONFIG_HOME")
        .args(["--exact", name])
        .status()
        .unwrap();
    assert!(status.success() && dir.path().join("passed").exists());
}
pub(crate) mod manual_frames;
