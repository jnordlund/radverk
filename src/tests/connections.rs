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

#[cfg(target_os = "macos")]
#[test]
fn keychain_wait_is_visible_and_f6_finishes_before_the_prompt_returns() {
    check_late_keychain_login(StopLogin::F6);
}

#[cfg(target_os = "macos")]
#[test]
fn dropping_a_tab_discards_its_pending_keychain_login() {
    check_late_keychain_login(StopLogin::DropTab);
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "waits for the full 60-second Keychain deadline"]
fn keychain_deadline_discards_a_successful_login_without_connecting() {
    check_late_keychain_login(StopLogin::Deadline);
}

#[cfg(target_os = "macos")]
enum StopLogin {
    F6,
    DropTab,
    Deadline,
}

#[cfg(target_os = "macos")]
fn check_late_keychain_login(stop: StopLogin) {
    use radverk::db::execution::{Event as QueryEvent, Outcome, Session};
    use std::{net::TcpListener, sync::mpsc};

    let mut app = query_fixture("DEV");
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
    while app.tab().status != crate::query::WAITING_FOR_KEYCHAIN {
        app.tick();
        assert!(Instant::now() < deadline, "{}", app.tab().status);
        std::thread::sleep(Duration::from_millis(5));
    }
    for (width, height) in [(80, 24), (140, 40)] {
        let screen = paint(&mut app, width, height);
        assert!(
            screen.contains("Waiting for Keychain") && screen.contains("No SQL sent"),
            "{screen}"
        );
        assert!(!screen.contains("u Live stats"));
    }
    let outcome = match stop {
        StopLogin::F6 => {
            key(&mut app, F(6));
            settle_with_timeout(&mut app, Duration::from_secs(1));
            Some("Cancelled")
        }
        StopLogin::Deadline => {
            settle_with_timeout(&mut app, Duration::from_secs(62));
            assert!(started.elapsed() >= Duration::from_secs(60));
            Some("Timed out")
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
    } else {
        assert!(app.tab().editor.text().is_empty());
        assert!(app.tab().query.session.is_none());
    }
}

#[cfg(target_os = "macos")]
#[test]
fn schema_shows_keychain_wait_until_the_lookup_finishes() {
    static PROMPT: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let mut app = query_fixture("DEV");
    let prompt = PROMPT.lock().unwrap();
    app.sources[0].login = |_| {
        let _approved = PROMPT.lock().unwrap();
        Err("Keychain access denied".into())
    };
    app.sources[0].refresh();
    let deadline = Instant::now() + Duration::from_secs(2);
    while !app.sources[0].status.starts_with("Waiting for Keychain") {
        app.tick();
        assert!(Instant::now() < deadline, "{}", app.sources[0].status);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(paint(&mut app, 140, 40).contains("Waiting for Keychain"));
    drop(prompt);
    settle(&mut app);
    assert_eq!(app.sources[0].status, "Keychain access denied");
}

#[cfg(target_os = "macos")]
#[test]
fn keychain_timeout_leaves_the_sql_unsent_and_requires_a_new_session() {
    let mut app = query_fixture("DEV");
    app.sources[0].login = |_| Err(radverk::storage::Error::Timeout("Keychain timed out."));
    app.active().editor.insert("SELECT 42;");
    key(&mut app, F(5));
    settle(&mut app);
    assert_eq!(app.tab().status, "Timed out");
    assert!(app.tab().query.messages.contains("Keychain timed out."));
    assert!(app.tab().query.messages.contains("No SQL sent"));
    key(&mut app, F(5));
    assert!(app.tab().query.run.is_none());
    assert_eq!(app.notice, "Session closed. Open a new tab.");
}
