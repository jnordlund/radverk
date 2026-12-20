use super::*;

#[test]
fn separate_live_targets_and_failed_refresh() {
    use crate::workspace::{Source, start};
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
    a.sources[1].job = Some(start(|| Err("Keychain access denied".into())));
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
