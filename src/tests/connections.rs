use super::*;

#[test]
fn browsing_connections_does_not_start_a_login() {
    let mut app = query_fixture("DEV");
    let mut other = query_fixture("PROD").sources.remove(0);
    other.profile.name = "other".into();
    app.sources.push(other);
    for source in &mut app.sources {
        source.login = |_| panic!("unexpected login while browsing");
    }
    app.act(Focus(Pane::Connections));
    for (direction, target) in [(Down, 1), (Up, 0)] {
        key(&mut app, direction);
        assert_eq!(app.target, target);
        assert!(app.sources.iter().all(|s| s.job.is_none()));
        assert!(app.tab().query.session.is_none());
    }
}

#[test]
fn replacing_a_schema_job_cancels_only_its_own_login() {
    use crate::workspace::start_schema;
    use std::sync::mpsc;

    let mut app = query_fixture("DEV");
    let (tx, rx) = mpsc::channel();
    app.sources[0].job = Some(start_schema(move |_, stop| {
        tx.send(stop).unwrap();
        Ok(Default::default())
    }));
    let stop = rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(!stop.is_cancelled());
    app.sources[0].job = None;
    assert!(stop.is_cancelled());
    app.sources[0].login = |_| Err("New login".into());
    app.sources[0].refresh();
    settle(&mut app);
    assert_eq!(app.sources[0].status, "New login");
}

#[test]
fn separate_live_targets_and_failed_refresh() {
    use crate::workspace::{Source, start_schema};
    use radverk::{db::Object, storage::Profile};
    let mut a = App::new();
    for (env, db, col) in [
        (Environment::Dev, "One", "Alpha"),
        (Environment::Prod, "Two", "Beta"),
    ] {
        let mut s = Source::new(Profile {
            id: uuid::Uuid::new_v4().to_string(),
            name: db.into(),
            host: "fixture.invalid".into(),
            editor: Default::default(),
            #[cfg(target_os = "macos")]
            session_only: false,
            #[cfg(target_os = "linux")]
            secret_service: false,
            trust_server_certificate: false,
            server_certificate: None,
            user: "probe".into(),
            kerberos: false,
            entra: None,
            port: Some(1433),
            instance: None,
            database: db.into(),
            color: None,
            group: String::new(),
            environment: env,
        });
        s.install(
            vec![Object {
                schema: "dbo".into(),
                name: "Same".into(),
                columns: vec![(col.into(), "int".into())],
                kind: radverk::db::Kind::Table,
            }]
            .into(),
        );
        a.sources.push(s);
    }
    a.tabs.clear();
    a.select_target(0);
    a.act(New);
    a.input(Event::Paste("SELECT * FROM dbo.Same AS t WHERE t.".into()));
    a.act(Suggest);
    assert_eq!(a.tab().editor.choices.len(), 1);
    assert_eq!(a.tab().editor.choices[0].label, "Alpha");
    a.active()
        .grid
        .append(vec![vec![radverk::grid::Value::Number(12)]]);
    a.select_target(1);
    a.act(New);
    a.input(Event::Paste("SELECT * FROM dbo.Same AS t WHERE t.".into()));
    a.act(Suggest);
    assert_eq!(a.tab().editor.choices.len(), 1);
    assert_eq!(a.tab().editor.choices[0].label, "Beta");
    assert!(a.tab().grid.rows.is_empty());
    a.act(Run);
    assert!(matches!(&a.dialog, Some(Dialog::Approve(_))));
    key(&mut a, Esc);
    assert!(a.tab().query.session.is_none());
    assert!(a.tab().last_sql.is_empty());
    a.select_target(0);
    assert!(paint(&mut a, 80, 24).contains("PROD / Two"));
    a.act(Switch(0));
    assert_eq!(a.tab().grid.rows.len(), 1);
    a.sources[1].job = Some(start_schema(|_, _| Err("Keychain access denied".into())));
    settle(&mut a);
    assert!(
        a.tabs[1]
            .editor
            .catalog
            .as_ref()
            .unwrap()
            .objects
            .is_empty()
    );
    assert!(
        !a.tabs[0]
            .editor
            .catalog
            .as_ref()
            .unwrap()
            .objects
            .is_empty()
    );
    assert!(a.sources[1].status.contains("denied"));
    a.act(Focus(Pane::Objects));
    for size in [(80, 24), (120, 34), (160, 46)] {
        let text = paint(&mut a, size.0, size.1);
        assert!(text.contains("dbo.Same"));
        assert!(!text.contains("SIMULATED"));
    }

    let catalog = &mut std::sync::Arc::make_mut(&mut a.sources[0].catalog).objects;
    catalog.push(Object {
        schema: "report".into(),
        name: "Yearly".into(),
        kind: radverk::db::Kind::View,
        columns: (0..20)
            .map(|i| (format!("field{i}"), "int".into()))
            .collect(),
    });
    paint(&mut a, 80, 24);
    click(&mut a, FindObject);
    a.input(Event::Paste("yearly".into()));
    key(&mut a, Enter);
    assert_eq!(a.sources[0].object(a.table).unwrap().name, "Yearly");
    key(&mut a, Enter);
    assert!(paint(&mut a, 80, 24).contains("field0"));
    click(&mut a, MoreColumns);
    assert!(paint(&mut a, 80, 24).contains("field5"));
    key(&mut a, PageDown);
    assert!(paint(&mut a, 80, 24).contains("field10"));
    a.input(Event::Resize(120, 34));
    assert!(paint(&mut a, 120, 34).contains("field0"));
}

#[test]
#[ignore = "requires scripts/test-mssql.py --catalog"]
fn large_catalog() {
    let mut app = isolated_sources();
    app.act(Focus(Pane::Objects));
    for attempt in 1..=3 {
        let start = Instant::now();
        app.act(Refresh);
        assert!(app.busy());
        settle_with_timeout(&mut app, Duration::from_secs(30));
        let load = start.elapsed();
        let source = &mut app.sources[0];
        let tables = source
            .catalog
            .objects
            .iter()
            .filter(|o| o.schema.starts_with("scale"));
        assert_eq!(tables.clone().count(), 2_000, "{}", source.status);
        assert_eq!(tables.map(|o| o.columns.len()).sum::<usize>(), 40_000);
        paint(&mut app, 80, 24);
        let start = Instant::now();
        app.act(FindObject);
        app.input(Event::Paste("field19_99_18".into()));
        assert!(app.busy());
        settle(&mut app);
        let search = start.elapsed();
        assert!(paint(&mut app, 80, 24).contains("1 of 1"));
        key(&mut app, Enter);
        let source = &app.sources[0];
        assert_eq!(source.object(app.table).unwrap().label(), "scale19.item99");
        assert!(app.column_offset > 0);
        assert!(paint(&mut app, 80, 24).contains("› field19_99_18"));
        let mut editor = crate::editor::Editor::new("");
        editor.catalog = Some(app.sources[0].catalog.clone());
        editor.insert("SELECT * FROM scale19.item99 AS t WHERE t.field19_99_18");
        let start = Instant::now();
        editor.suggest();
        let completion = start.elapsed();
        assert_eq!(editor.choices.len(), 1);
        assert_eq!(editor.choices[0].label, "field19_99_18");
        let start = Instant::now();
        assert!(paint(&mut app, 120, 34).contains("scale19.item99"));
        eprintln!(
            "Attempt {attempt}: refresh {load:?}, column search {search:?}, completion {completion:?}, render {:?}",
            start.elapsed()
        );
    }
}

#[test]
#[ignore = "manual terminal check via scripts/test-mssql.py --interactive"]
fn interactive_sql() {
    if std::env::var("RADVERK_REX_INSPECTION").as_deref() == Ok("1") {
        let mut a = isolated_sources();
        let s = &mut a.sources[0];
        s.profile.database = "radverk_inspect".into();
        s.profile.user = "radverk_live".into();
        s.refresh();
        settle_with_timeout(&mut a, Duration::from_secs(30));
        a.table = a.sources[0].fixture_row("sales.InvoiceSummary");
        a.active().editor = crate::editor::Editor::new("SELECT 42 AS Draft;");
        a.act(Focus(Pane::Objects));
        return crate::run_ui(a).unwrap();
    }
    let mut app = isolated_app();
    app.active().editor =
        crate::editor::Editor::new("SELECT 1 AS First;\nGO\nSELECT 2 AS Second; PRINT 'Ready';");
    app.act(Focus(Pane::Editor));
    crate::run_ui(app).unwrap();
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires the temporary owner profile from scripts/test-mssql.py --keychain"]
fn keychain_denied() {
    use security_framework::{os::macos::keychain::SecKeychain, passwords::get_generic_password};
    use std::env;

    // A separate executable owns the item. Suppress authorization prompts only
    // in this dedicated test process and require a real OS denial, not a missing item.
    let port: u16 = env::var("RADVERK_TEST_PORT").unwrap().parse().unwrap();
    assert!(env::var_os("RADVERK_CONFIG_DIR").is_some());
    let launch = parse_launch(&["r05".into()]);
    assert_eq!(launch.profiles.len(), 1);
    let profile = &launch.profiles[0];
    assert_eq!(profile.host, "127.0.0.1");
    assert_eq!(profile.port, Some(port));
    assert_eq!(profile.user, "radverk_probe");
    assert_eq!(profile.database, "radverk_test");
    let _guard = SecKeychain::disable_user_interaction().unwrap();
    let code = get_generic_password("radverk.sql-login", &profile.account())
        .err()
        .map(|error| error.code());
    // errSecAuthFailed or errSecInteractionNotAllowed, never errSecItemNotFound.
    let Some(code @ (-25293 | -25308)) = code else {
        panic!("Unexpected Keychain status: {code:?}");
    };
    eprintln!("Denied Keychain read: OSStatus {code}");
    let args = ["profile", "test", "r05"].map(String::from);
    assert_eq!(
        crate::cli::parse(&args).err().map(|e| e.to_string()),
        Some("Keychain access denied or password unavailable.".into())
    );
    if std::io::IsTerminal::is_terminal(&std::io::stdout()) {
        crate::run_ui(App::launch(launch)).unwrap();
    }
}

fn saved_login_app() -> App {
    let app = query_fixture("DEV");
    #[cfg(target_os = "linux")]
    let app = {
        let mut app = app;
        app.sources[0].profile.secret_service = true;
        app
    };
    app
}

#[test]
fn keychain_wait_is_visible_and_f6_finishes_before_the_prompt_returns() {
    check_late_keychain_login(StopLogin::F6);
}

#[test]
fn dropping_a_tab_discards_its_pending_keychain_login() {
    check_late_keychain_login(StopLogin::DropTab);
}

#[test]
#[ignore = "waits for the full 60-second Keychain deadline"]
fn keychain_deadline_discards_a_successful_login_without_connecting() {
    check_late_keychain_login(StopLogin::Deadline);
}

enum StopLogin {
    F6,
    DropTab,
    Deadline,
}

fn check_late_keychain_login(stop: StopLogin) {
    use radverk::db::execution::{Event as QueryEvent, Outcome, Session};
    use std::{net::TcpListener, sync::mpsc};

    let mut app = saved_login_app();
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    server.set_nonblocking(true).unwrap();
    app.sources[0].profile.port = Some(server.local_addr().unwrap().port());
    let (release, blocked) = mpsc::channel();
    let (done, returned) = mpsc::channel();
    let profile = app.sources[0].profile.clone();
    app.active().query.session = Some(Session::with_login(profile, move |_| {
        blocked.recv_timeout(Duration::from_secs(70)).unwrap();
        done.send(()).unwrap();
        Ok(radverk::storage::Secret::new("synthetic".into()))
    }));
    app.active().editor.insert("SELECT 42;");
    let started = Instant::now();
    key(&mut app, F(5));
    let deadline = Instant::now() + Duration::from_secs(2);
    while app.tab().status != Status::WaitingForCredentials {
        app.tick();
        assert!(Instant::now() < deadline, "{}", app.tab().status);
        std::thread::sleep(Duration::from_millis(5));
    }
    for (width, height) in [(80, 24), (140, 40)] {
        let screen = paint(&mut app, width, height);
        assert!(
            screen.contains(crate::query::WAITING_FOR_KEYCHAIN)
                && screen.contains("60 s")
                && screen.contains("No SQL sent"),
            "{screen}"
        );
        assert!(!screen.contains("u Live stats"));
        assert!(!screen.contains("Objects may still connect"));
    }
    let outcome = match stop {
        StopLogin::F6 => {
            key(&mut app, F(6));
            settle_with_timeout(&mut app, Duration::from_secs(1));
            Some(Status::Cancelled)
        }
        StopLogin::Deadline => {
            settle_with_timeout(&mut app, Duration::from_secs(62));
            assert!(started.elapsed() >= Duration::from_secs(60));
            Some(Status::TimedOut)
        }
        StopLogin::DropTab => {
            // Normal close asks for F6 first. Keep only the worker's reply
            // channel to verify that tearing down the tab also stops the login.
            let run = app.active().query.run.as_mut().unwrap();
            let mut events = std::mem::replace(&mut run.events, tokio::sync::mpsc::channel(1).1);
            app.close(false);
            let deadline = Instant::now() + Duration::from_secs(1);
            loop {
                if let Ok(QueryEvent::Finished(report)) = events.try_recv() {
                    assert_eq!(report.outcome, Outcome::Cancelled);
                    assert!(report.login_failed && report.messages.contains("No SQL sent"));
                    break;
                }
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(5));
            }
            None
        }
    };
    release.send(()).unwrap();
    returned.recv_timeout(Duration::from_secs(1)).unwrap();
    app.tick();
    assert_eq!(
        server.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    if let Some(outcome) = outcome {
        assert_eq!(app.tab().status, outcome);
        assert!(app.tab().query.messages.contains("No SQL sent"));
        assert_eq!(app.tab().editor.text(), "SELECT 42;");
        assert!(app.tab().query.run.is_none() && app.tab().query.lost);
        let original = app.current;
        let mut other = query_fixture("PROD").sources.remove(0);
        other.profile.name = "other".into();
        app.sources.push(other);
        app.select_target(1);
        assert_ne!(app.target, app.tab().target);
        let screen = paint(&mut app, 80, 24);
        assert!(screen.contains("Copy SQL to new tab"), "{screen}");
        assert!(!screen.contains("Objects pending"));
        if matches!(stop, StopLogin::F6) {
            let id = app.tab().id;
            click(&mut app, CopyStoppedSql(id));
        } else {
            key(&mut app, Esc);
            key(&mut app, Char('D'));
        }
        assert_ne!(original, app.current);
        assert_eq!(app.tabs[original].editor.text(), "SELECT 42;");
        assert_eq!(app.tab().target, app.tabs[original].target);
        assert_eq!(app.tab().editor.text(), "SELECT 42;");
        assert!(app.editing && app.tab().editor.dirty());
        assert!(app.tab().query.run.is_none() && app.tab().query.session.is_none());
        assert!(app.sources[0].job.is_none());
    } else {
        assert!(app.tab().editor.text().is_empty());
        assert!(app.tab().query.session.is_none());
    }
}

#[test]
fn cancelling_a_query_keeps_its_pending_schema_visible_until_it_finishes() {
    static PROMPT: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let prompt = PROMPT.lock().unwrap();
    let mut app = saved_login_app();
    app.sources[0].login = |_| {
        let _reply = PROMPT.lock().unwrap();
        Err("Schema login denied".into())
    };
    app.sources[0].refresh();
    let profile = app.sources[0].profile.clone();
    app.active().query.session = Some(radverk::db::execution::Session::with_login(profile, |_| {
        let _reply = PROMPT.lock().unwrap();
        Err("Query login denied".into())
    }));
    app.active().editor.insert("SELECT 42;");
    key(&mut app, F(5));
    let deadline = Instant::now() + Duration::from_secs(3);
    while app.tab().status != Status::WaitingForCredentials
        || app.sources[0].credential_wait().is_none()
    {
        app.tick();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    // Browsing another profile must not hide this tab's schema job.
    app.sources.push(query_fixture("PROD").sources.remove(0));
    app.select_target(1);
    assert_ne!(app.target, app.tab().target);
    for (w, h) in [(80, 24), (100, 30), (140, 40)] {
        let screen = paint(&mut app, w, h);
        assert!(
            screen.contains("F6 cancels only this run")
                && screen.contains("Objects may still connect"),
            "{screen}"
        );
    }
    click(&mut app, Cancel);
    let deadline = Instant::now() + Duration::from_secs(2);
    while app.tab().query.run.is_some() {
        app.tick();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(app.tab().status, Status::Cancelled);
    assert!(app.tab().query.messages.contains("No SQL sent"));
    assert!(app.sources[0].credential_wait().is_some());
    for (w, h) in [(80, 24), (100, 30), (140, 40)] {
        let screen = paint(&mut app, w, h);
        assert!(
            screen.contains("Objects pending") && screen.contains("Copy SQL to new tab"),
            "{screen}"
        );
    }
    drop(prompt);
    settle(&mut app);
    assert!(!paint(&mut app, 80, 24).contains("Objects pending"));
    assert_eq!(app.tab().status, Status::Cancelled);
    assert_eq!(app.tab().editor.text(), "SELECT 42;");
}

#[test]
fn schema_shows_keychain_wait_until_the_lookup_finishes() {
    static PROMPT: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let mut app = saved_login_app();
    let prompt = PROMPT.lock().unwrap();
    app.sources[0].login = |_| {
        let _approved = PROMPT.lock().unwrap();
        Err("Keychain access denied".into())
    };
    app.sources[0].refresh();
    let deadline = Instant::now() + Duration::from_secs(2);
    while !app.sources[0]
        .status
        .starts_with(crate::query::WAITING_FOR_KEYCHAIN)
    {
        app.tick();
        assert!(Instant::now() < deadline, "{}", app.sources[0].status);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(paint(&mut app, 140, 40).contains(crate::query::WAITING_FOR_KEYCHAIN));
    drop(prompt);
    settle(&mut app);
    assert_eq!(app.sources[0].status, "Keychain access denied");
    assert!(paint(&mut app, 80, 24).contains("Reload schema"));
    app.act(Editor);
    for width in [80, 120] {
        let screen = paint(&mut app, width, 24);
        assert!(
            screen.contains("Reload schema") && screen.contains("Esc Done"),
            "{screen}"
        );
    }
    key(&mut app, Char('R'));
    key(&mut app, Char('D'));
    assert_eq!(app.tab().editor.text(), "RD");
    assert!(app.sources[0].job.is_none());
    key(&mut app, Esc);
    for width in [80, 120] {
        let screen = paint(&mut app, width, 24);
        assert!(screen.contains("Enter Edit"), "{screen}");
    }
    key(&mut app, Char('R'));
    assert!(app.sources[0].job.is_some());
    settle(&mut app);
    paint(&mut app, 140, 40);
    click(&mut app, RetrySchema(0));
    assert!(app.sources[0].job.is_some());
    app.sources[0].job = Some(crate::workspace::start_schema(
        |_, _| Ok(Default::default()),
    ));
    settle(&mut app);
    assert!(!app.sources[0].retry_credentials());
    let screen = paint(&mut app, 140, 40);
    assert!(screen.contains("Connected · Schema loaded"), "{screen}");
    assert!(app.tab().query.session.is_none());
}

#[test]
#[ignore = "interactive terminal check with a simulated credential prompt"]
fn interactive_credential_wait() {
    let mut app = saved_login_app();
    app.sources[0].login = |_| {
        std::thread::sleep(Duration::from_secs(4));
        Err("Test credential denied.".into())
    };
    app.sources[0].refresh();
    app.active().editor.insert("SELECT 42;");
    crate::run_ui(app).unwrap();
}

#[test]
fn keychain_timeout_leaves_the_sql_unsent_and_requires_a_new_session() {
    let mut app = saved_login_app();
    app.sources[0].login = |_| Err(radverk::storage::Error::Timeout("Keychain timed out."));
    app.active().editor.insert("SELECT 42;");
    key(&mut app, F(5));
    settle(&mut app);
    assert_eq!(app.tab().status, Status::TimedOut);
    assert!(app.tab().query.messages.contains("Keychain timed out."));
    assert!(app.tab().query.messages.contains("No SQL sent"));
    key(&mut app, F(5));
    assert!(app.tab().query.run.is_none());
    assert_eq!(app.notice, "Session closed. Open a new tab.");
}

#[test]
fn compact_list_separates_selection_from_active_tab_and_opens_a_blank_query() {
    for (width, height, pointer) in [
        (80, 24, false),
        (99, 30, true),
        (100, 30, false),
        (120, 34, true),
        (132, 40, false),
        (160, 46, true),
    ] {
        let mut a = query_fixture("DEV");
        let mut other = query_fixture("PROD").sources.remove(0);
        other.profile.name = "orders".into();
        other.profile.database = "OtherDb".into();
        a.sources.push(other);
        a.active().editor.insert("SELECT 17");
        a.act(Focus(Pane::Connections));
        paint(&mut a, width, height);
        if pointer {
            click(&mut a, SelectTarget(1));
        } else {
            key(&mut a, Down);
        }
        let text = paint(&mut a, width, height);
        let list = a.panels[0];
        let row = |y: u16| {
            text.chars()
                .skip(usize::from(y) * usize::from(width))
                .take(usize::from(list.width))
                .collect::<String>()
        };
        assert!(row(1).contains("DEV   fixture") && row(1).contains('●'));
        assert!(!row(2).contains('●'));
        assert!(
            text.contains("› PROD  orders") && text.contains("Disconnected"),
            "{text}"
        );
        assert_eq!((a.target, a.tab().target), (1, 0));
        assert!(a.dialog.is_none() && !a.busy());
        if pointer {
            mouse(&mut a, Mouse::Down(L), list.right() - 6, list.bottom() - 1);
        } else {
            key(&mut a, Char('i'));
        }
        let details = paint(&mut a, width, height);
        assert!(
            details.contains("127.0.0.1:1433")
                && details.contains("OtherDb")
                && details.contains("SQL password"),
            "{details}"
        );
        key(&mut a, Esc);
        let text = paint(&mut a, width, height);
        assert!(text.contains("n New"), "{text}");
        if pointer {
            let button = a
                .hits
                .iter()
                .find(|(r, id)| *id == New && r.y == height - 2)
                .unwrap()
                .0;
            mouse(&mut a, Mouse::Down(L), button.x, button.y);
        } else {
            key(&mut a, Char('n'));
        }
        assert_eq!(a.tabs.len(), 2);
        assert!(a.editing && a.tab().target == 1 && a.tab().editor.text().is_empty());
        assert_eq!(a.tabs[0].editor.text(), "SELECT 17");
        assert_eq!(a.tabs[0].target, 0);
        assert!(
            a.tabs
                .iter()
                .all(|t| t.query.session.is_none() && t.saving.is_none())
        );
        assert!(a.history.is_empty() && !a.busy());
    }
}

#[test]
fn connection_status_follows_schema_even_when_the_catalog_is_empty() {
    use crate::workspace::start_schema;
    let mut a = query_fixture("LOCAL");
    a.act(Focus(Pane::Connections));
    a.sources[0].job = Some(start_schema(|_, _| Ok(Default::default())));
    assert!(paint(&mut a, 80, 24).contains("Connecting"));
    settle(&mut a);
    let text = paint(&mut a, 80, 24);
    assert!(
        text.contains("Connected") && text.contains("No visible objects"),
        "{text}"
    );
    a.sources[0].job = Some(start_schema(|_, _| Err("Test denied".into())));
    settle(&mut a);
    let text = paint(&mut a, 80, 24);
    assert!(
        text.contains("Error") && text.contains("Test denied"),
        "{text}"
    );
    a.sources[0].install(Default::default());
    assert!(paint(&mut a, 80, 24).contains("Disconnected"));
}

#[test]
fn explicit_connect_uses_selected_profile_and_keeps_the_editor_after_denial() {
    for double_click in [false, true] {
        let mut a = query_fixture("DEV");
        let mut other = query_fixture("LOCAL").sources.remove(0);
        other.profile.name = "warehouse".into();
        other.login = |_| Err("Synthetic denial".into());
        a.sources.push(other);
        a.active().editor.insert("SELECT 17");
        paint(&mut a, 120, 34);
        click(&mut a, SelectTarget(1));
        assert!(a.focus == Pane::Connections && !a.busy());
        paint(&mut a, 120, 34);
        if double_click {
            click(&mut a, SelectTarget(1));
        } else {
            key(&mut a, Enter);
        }
        assert!(a.focus == Pane::Objects && a.sources[1].job.is_some());
        settle(&mut a);
        assert!(paint(&mut a, 120, 34).contains("Synthetic denial"));
        assert_eq!((a.target, a.tab().target), (1, 0));
        assert_eq!(a.tab().editor.text(), "SELECT 17");
        assert!(a.history.is_empty() && a.tab().query.session.is_none());
    }
}

#[test]
#[ignore = "requires the loopback HTTPS provider from scripts/test-entra.py --renewal"]
fn isolated_device_code_renewal() {
    use crate::{
        grid::{Column, Grid, Value},
        identity::Command as I,
    };
    use radverk::entra::{self, Entra, Method};
    let proxy = std::env::var("HTTPS_PROXY").unwrap();
    assert!(
        proxy
            .strip_prefix("http://127.0.0.1:")
            .unwrap()
            .parse::<u16>()
            .is_ok()
    );
    let mut app = query_fixture("DEV");
    let source = &mut app.sources[0];
    source.profile.host = "synthetic.database.windows.net".into();
    source.profile.user = "dev@example.test".into();
    source.profile.entra = Some(Entra {
        method: Method::DeviceCode,
        tenant: "11111111-2222-4333-8444-555555555555".into(),
        client_id: Some("22222222-2222-4333-8444-555555555555".parse().unwrap()),
    });
    source.login = |_| panic!("renewal must not log in to SQL");
    let profile = source.profile.clone();
    app.active().editor.insert("SELECT 193;");
    app.active().grid = Grid::new(
        vec![Column::new("Previous", "int", 10)],
        vec![vec![Value::Number(192)]],
    );
    let tab = app.tab().id;
    let reports = || [crate::jobs::report(false), crate::jobs::report(true)];
    let clean = |text: &str| {
        for marker in [
            "FIRST123",
            "NEXT4567",
            "private-device",
            "private-fixture",
            "private-diagnostic",
            "eyJ",
        ] {
            assert!(
                !text
                    .as_bytes()
                    .windows(marker.len())
                    .any(|b| b == marker.as_bytes())
            );
        }
    };
    let before = reports();
    let check = |a: &App| {
        assert_eq!(a.tab().id, tab);
        assert!(a.tabs.len() == 1 && a.history.is_empty());
        assert_eq!(a.tab().editor.text(), "SELECT 193;");
        assert_eq!(a.tab().grid.rows[0][0], Value::Number(192));
        assert!(a.tab().query.run.is_none() && a.tab().query.session.is_none());
        let current = reports();
        for r in &current {
            clean(r);
        }
        assert!(before == current);
    };
    app.act(Focus(Pane::Connections));
    key(&mut app, F(2));
    for (index, marker) in ["FIRST123", "NEXT4567"].into_iter().enumerate() {
        if index == 0 {
            key(&mut app, Char('r'));
        } else {
            click(&mut app, Identity(I::SignInAgain));
        }
        let start = Instant::now();
        loop {
            app.tick();
            let screen = paint(&mut app, 80, 24);
            if screen.contains(marker) {
                if index == 1 {
                    assert!(!screen.contains("FIRST123"));
                }
                break;
            }
            assert!(
                app.busy() && start.elapsed() < Duration::from_secs(8),
                "No active challenge"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        check(&app);
        settle_with_timeout(&mut app, Duration::from_secs(12));
        key(&mut app, F(2));
        let screen = paint(&mut app, 80, 24);
        clean(&screen);
        let Some(Dialog::Identity(p)) = &app.dialog else {
            panic!()
        };
        assert!(p.flow.challenge().is_none());
        if index == 0 {
            assert!(screen.contains("Device code expired") && screen.contains("Sign in again"));
            assert!(!entra::signed_in(&profile));
            clean(&format!("{:?}", p.flow.diagnostics.detail().unwrap()));
        } else {
            assert!(screen.contains("Signed in") && entra::signed_in(&profile));
            assert!(p.flow.diagnostics.detail().is_none());
        }
        check(&app);
    }
    key(&mut app, Char('s'));
    assert!(!entra::signed_in(&profile));
    key(&mut app, Esc);
    check(&app);
}

#[test]
#[ignore = "requires scripts/test-kerberos.py --sessions with two disposable MIT tickets"]
fn isolated_ticket_change_with_open_session() {
    use radverk::db::execution::Session;
    use std::{
        fs,
        io::{Seek, Write},
        path::PathBuf,
    };
    let dir = PathBuf::from(std::env::var_os("RADVERK_CONFIG_DIR").unwrap());
    let path = dir.join("active");
    assert_eq!(
        std::env::var("KRB5CCNAME").unwrap(),
        format!("FILE:{}", path.display())
    );
    let first = fs::read(dir.join("first")).unwrap();
    let second = fs::read(dir.join("second")).unwrap();
    let mut cache = fs::File::create_new(&path).unwrap();
    cache.write_all(&first).unwrap();

    // Real ticket observations and real SQL sessions, but no domain controller.
    // The test transport explicitly authenticates as the isolated SQL reader.
    let mut app = isolated_sources();
    let sql = app.sources[0].profile.clone();
    let login = app.sources[0].login;
    let profile = &mut app.sources[0].profile;
    profile.kerberos = true;
    profile.host = "test.example.invalid".into();
    profile.user.clear();
    profile.validate().unwrap();
    let profile = profile.clone();
    let connect = || {
        let sql = sql.clone();
        Session::with_config(profile.clone(), move |_| login(&sql))
    };
    app.sources[0].login = |_| panic!("local checks must never attempt SQL login");
    let run = |app: &mut App| {
        app.act(Focus(Pane::Editor));
        key(app, F(5));
        settle_with_timeout(app, Duration::from_secs(30));
        assert_eq!(
            app.tab().status,
            Status::Done,
            "{}",
            app.tab().query.messages
        );
        let row = &app.tab().grid.rows[0];
        assert_eq!(row[1].raw(), "radverk_probe");
        assert_eq!(row[2].raw(), "SQL");
        row[0].raw()
    };
    let statement =
        "SELECT @@SPID, ORIGINAL_LOGIN(), CONVERT(nvarchar(40),CONNECTIONPROPERTY('auth_scheme'));";
    app.active().editor.insert(statement);
    app.active().query.session = Some(connect());
    let spid = run(&mut app);
    let id = app.tab().query.session.as_ref().unwrap().id();
    let history = app.history.len();
    app.act(Focus(Pane::Connections));
    key(&mut app, F(2));
    settle_with_timeout(&mut app, Duration::from_secs(10));
    let before = paint(&mut app, 80, 24);
    assert!(
        before.contains("At SQL login   first@RADVERK.TEST")
            && before.contains("Local cache    first@RADVERK.TEST")
            && !before.contains("Account changed"),
        "{before}"
    );
    assert!(fs::read(&path).unwrap() == first);
    // Only the fixture changes the active cache, while the dialog stays open.
    cache.rewind().unwrap();
    cache.write_all(&second).unwrap();
    cache.set_len(second.len() as u64).unwrap();
    key(&mut app, Char('r'));
    settle_with_timeout(&mut app, Duration::from_secs(10));
    let changed = paint(&mut app, 80, 24);
    for marker in [
        "At SQL login   first@RADVERK.TEST",
        "Local cache    second@RADVERK.TEST",
        "Account changed",
        "minutes left",
        "credential delegation",
    ] {
        assert!(changed.contains(marker), "{changed}");
    }
    key(&mut app, Esc);
    assert_eq!(app.history.len(), history);
    assert_eq!(app.tab().editor.text(), statement);
    assert_eq!(app.tab().grid.rows[0][0].raw(), spid);
    assert_eq!(app.tab().query.session.as_ref().unwrap().id(), id);
    assert!(app.sources[0].profile == profile);
    assert_eq!(run(&mut app), spid);
    app.act(New);
    app.active().editor.insert(statement);
    app.active().query.session = Some(connect());
    assert_ne!(run(&mut app), spid);
    for (i, name) in ["first@RADVERK.TEST", "second@RADVERK.TEST"]
        .into_iter()
        .enumerate()
    {
        assert_eq!(
            app.tabs[i]
                .query
                .session
                .as_ref()
                .unwrap()
                .ticket_at_login(),
            Some(name)
        );
        for json in [true, false] {
            assert!(!crate::jobs::report(json).contains(name));
        }
    }
    assert!(fs::read(path).unwrap() == second);
    assert!(fs::read(dir.join("first")).unwrap() == first);
    assert!(fs::read(dir.join("second")).unwrap() == second);
}
