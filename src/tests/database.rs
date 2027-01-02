use super::*;

#[test]
fn arrows_and_tab_switch_only_editable_database_fields() {
    let mut app = query_fixture("DEV");
    app.sources[0].login = |_| Err("Fixture only".into());
    app.act(ListDatabases);
    settle(&mut app);
    app.databases
        .as_mut()
        .unwrap()
        .entries
        .push(radverk::db::Database {
            name: "sample".into(),
            accessible: true,
            change_key: Some("A".repeat(64)),
            owner: "test_owner".into(),
            status: "Normal".into(),
        });
    for action in [
        RestoreDatabase,
        ImportBacpac,
        PublishDacpac,
        CompareSchema(0),
    ] {
        app.act(action);
        assert!(paint(&mut app, 80, 24).contains("Tab / ↑ ↓"));
        assert_no_modified_arrow_actions(&mut app, [Up, Down]);
        for (code, file) in [(Down, false), (Up, true), (Tab, false), (BackTab, true)] {
            key(&mut app, code);
            assert!(matches!(&app.dialog, Some(Dialog::Database(f)) if f.editing_file == file));
        }
        if action == PublishDacpac {
            key(&mut app, F(3));
            key(&mut app, Down);
            assert!(
                matches!(&app.dialog, Some(Dialog::Database(f)) if f.selected.is_some() && f.editing_file)
            );
        }
        key(&mut app, Esc);
        assert!(app.dialog.is_none() && !app.busy());
    }
}

#[test]
fn schema_and_trace_reviews_reject_changed_database_identity() {
    for action in [ExtractDacpac(0), CompareSchema(0), LiveProfiler] {
        let mut app = query_fixture("PROD");
        app.sources[0].login = |_| Err("Fixture only".into());
        app.act(ListDatabases);
        settle(&mut app);
        app.databases
            .as_mut()
            .unwrap()
            .entries
            .push(radverk::db::Database {
                name: "sample".into(),
                accessible: true,
                change_key: Some("A".repeat(64)),
                owner: "test_owner".into(),
                status: "Normal".into(),
            });
        paint(&mut app, 80, 24);
        click(&mut app, action);
        if action != LiveProfiler {
            app.input(Event::Paste("schema.bacpac".into()));
            key(&mut app, Enter);
            assert!(paint(&mut app, 80, 24).contains("ending in .dacpac"));
            ctrl(&mut app, 'u');
            app.input(Event::Paste("schema.dacpac".into()));
            if action == CompareSchema(0) {
                key(&mut app, Tab);
                app.input(Event::Paste("review.txt".into()));
                key(&mut app, Enter);
                assert!(paint(&mut app, 80, 24).contains("new .sql file"));
                ctrl(&mut app, 'u');
            }
            key(&mut app, Enter);
        }
        key(&mut app, Char('y'));
        assert!(!app.busy());
        let page = paint(&mut app, 80, 24);
        assert!(page.contains("sample") && page.contains("PROD · fixture"));
        app.databases.as_mut().unwrap().entries[0].change_key = Some("B".repeat(64));
        click(&mut app, Confirm);
        assert!(!app.busy());
        assert!(paint(&mut app, 80, 24).contains("Target changed"));
        assert_eq!(app.tabs.len(), 1);
    }
}

#[test]
fn database_review_is_modal_and_never_retargets_a_query() {
    for (w, h) in [(80, 24), (120, 34)] {
        let mut app = query_fixture("PROD");
        app.sources[0].login = |_| Err("Fixture only".into());
        app.act(ListDatabases);
        settle(&mut app);
        let page = paint(&mut app, w, h);
        assert!(page.contains("[Create]") && page.contains("i Import BACPAC"));
        click(&mut app, CreateDatabase);
        app.input(Event::Paste("test]123".into()));
        key(&mut app, Enter);
        let page = paint(&mut app, w, h);
        assert!(page.contains("PROD · fixture") && page.contains("127.0.0.1:1433"));
        assert!(page.contains("CREATE DATABASE [test]]123];"));
        app.input(Event::Paste("y".into()));
        key(&mut app, F(5));
        key(&mut app, Char('1'));
        assert!(!app.busy());
        paint(&mut app, 79, 24);
        key(&mut app, Char('y'));
        assert!(paint(&mut app, w, h).contains("y  Create"));
        key(&mut app, Enter);
        assert!(app.dialog.is_none());
        key(&mut app, Char('i'));
        app.input(Event::Paste("bad\nname".into()));
        assert!(paint(&mut app, w, h).contains("Paste a single line"));
        // Keep the filename on one line at 80 columns regardless of HOME length.
        let package = "/tmp/demo file.BACPAC";
        app.input(Event::Paste(package.into()));
        click(&mut app, DatabaseField(false));
        app.input(Event::Paste("db_2".into()));
        key(&mut app, Enter);
        let page = paint(&mut app, w, h);
        assert!(page.contains(package) && page.contains("y  Import"));
        app.sources[0].profile.host = "changed.invalid".into();
        click(&mut app, Confirm);
        assert!(paint(&mut app, w, h).contains("Target changed"));
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(
            app.sources[app.tab().target].profile.database,
            "radverk_test"
        );
        assert!(!app.busy());
    }
}

#[test]
fn database_commands_require_a_live_database_list_and_validate_input() {
    let mut app = App::new();
    app.act(CreateDatabase);
    assert!(app.dialog.is_none());
    let mut app = query_fixture("DEV");
    app.sources[0].login = |_| Err("Fixture only".into());
    app.act(ImportBacpac);
    assert!(app.dialog.is_none());
    app.act(ListDatabases);
    settle(&mut app);
    key(&mut app, Char('i'));
    app.input(Event::Paste("demo.bak".into()));
    key(&mut app, Tab);
    key(&mut app, Enter);
    assert!(paint(&mut app, 80, 24).contains("Use 1–128"));
    app.input(Event::Paste("new".into()));
    key(&mut app, Enter);
    assert!(paint(&mut app, 80, 24).contains("ending in .bacpac"));
    key(&mut app, BackTab);
    ctrl(&mut app, 'u');
    app.input(Event::Paste("missing.bacpac".into()));
    key(&mut app, Enter);
    let review = paint(&mut app, 80, 24);
    assert!(review.contains("y  Import") && review.contains("New DB   new"));
    assert!(review.contains("DacFx will create") && !review.contains("CREATE DATABASE"));
    key(&mut app, Char('y'));
    key(&mut app, Esc);
    assert!(app.dialog.is_some());
    settle(&mut app);
    assert!(paint(&mut app, 80, 24).contains("File or directory not found"));
}

#[test]
fn bacpac_export_uses_the_selected_accessible_database_and_requires_approval() {
    use radverk::db::Database;
    for (w, h) in [(80, 24), (120, 34)] {
        let mut app = query_fixture("PROD");
        app.sources[0].login = |_| Err("Fixture only".into());
        app.act(ListDatabases);
        settle(&mut app);
        let dbs = app.databases.as_mut().unwrap();
        dbs.entries = vec![
            Database {
                name: "blocked".into(),
                accessible: false,
                change_key: None,
                owner: "test_owner".into(),
                status: "Normal".into(),
            },
            Database {
                name: "other".into(),
                accessible: true,
                change_key: None,
                owner: "test_owner".into(),
                status: "Normal".into(),
            },
        ];
        key(&mut app, Char('x'));
        assert!(app.dialog.is_none() && app.notice.contains("No access"));
        key(&mut app, Down);
        assert!(paint(&mut app, w, h).contains("x Export"));
        key(&mut app, Char('x'));
        key(&mut app, Tab);
        app.input(Event::Paste("~/data.json".into()));
        key(&mut app, Enter);
        assert!(paint(&mut app, w, h).contains("ending in .bacpac"));
        ctrl(&mut app, 'u');
        app.input(Event::Paste("~/data.bacpac".into()));
        key(&mut app, Enter);
        let review = paint(&mut app, w, h);
        assert!(review.contains("Source   other") && review.contains("PROD · fixture"));
        assert!(review.contains("y  Export") && review.contains("entire database"));
        assert!(!review.contains("CREATE DATABASE"));
        app.input(Event::Paste("y".into()));
        key(&mut app, F(5));
        key(&mut app, Enter);
        assert!(app.dialog.is_none() && !app.busy());
        key(&mut app, Up);
        paint(&mut app, w, h);
        click(&mut app, ExportBacpac(1));
        assert_eq!(app.table, 1);
        assert!(paint(&mut app, w, h).contains("Save to"));
        key(&mut app, Esc);
        assert_eq!(
            app.sources[app.tab().target].profile.database,
            "radverk_test"
        );
    }
}

#[test]
fn database_changes_require_a_visible_current_target_and_acknowledgement() {
    let mut app = query_fixture("PROD");
    app.sources[0].login = |_| Err("Fixture only".into());
    app.act(ListDatabases);
    settle(&mut app);
    app.databases.as_mut().unwrap().entries = vec![
        radverk::db::Database {
            name: "master".into(),
            accessible: true,
            change_key: None,
            owner: "test_owner".into(),
            status: "Normal".into(),
        },
        radverk::db::Database {
            name: "Test]Db".into(),
            accessible: true,
            change_key: Some("f".repeat(64)),
            owner: "test_owner".into(),
            status: "Normal".into(),
        },
    ];
    for k in [Delete, F(2)] {
        key(&mut app, k);
        assert!(app.dialog.is_none() && app.notice.contains("Protected"));
    }
    key(&mut app, Down);
    paint(&mut app, 80, 24);
    click(&mut app, DeleteDatabase(1));
    let page = paint(&mut app, 80, 24);
    for text in [
        "Drop Database",
        "PROD · fixture",
        "Drop 'Test]Db'",
        "Database Details",
        "Name",
        "Owner",
        "Status",
        "test_owner",
        "Normal",
        "Drop Database Options",
        "[ ] I understand this action is permanent and irreversible",
    ] {
        assert!(page.contains(text), "Missing {text}");
    }
    assert!(!app.hits.iter().any(|(_, a)| *a == Confirm));
    app.input(Event::Paste("other_db y".into()));
    app.input(Event::Paste("other_db\ny".into()));
    key(&mut app, Char('y'));
    assert!(paint(&mut app, 80, 24).contains("[ ] I understand"));
    key(&mut app, Char(' '));
    key(&mut app, Char('y'));
    assert!(!app.busy());
    assert!(paint(&mut app, 80, 24).contains("y  Drop Database"));
    paint(&mut app, 79, 24);
    key(&mut app, Char('y'));
    assert!(paint(&mut app, 120, 34).contains("y  Drop Database"));
    app.input(Event::Paste("y".into()));
    key(&mut app, F(5));
    key(&mut app, Enter);
    assert!(app.dialog.is_none() && !app.busy());
    key(&mut app, F(2));
    app.input(Event::Paste("New]Db".into()));
    key(&mut app, Enter);
    let page = paint(&mut app, 80, 24);
    assert!(page.contains("ALTER DATABASE [Test]]Db] MODIFY NAME = [New]]Db];"));
    app.databases.as_mut().unwrap().entries[1].change_key = Some("0".repeat(64));
    click(&mut app, Confirm);
    assert!(paint(&mut app, 80, 24).contains("Target changed"));
    assert!(!app.busy());
}

#[test]
fn drop_options_are_checked_and_require_new_acknowledgement_on_change_or_retry() {
    let mut app = query_fixture("PROD");
    app.sources[0].login = |_| Err("Offline".into());
    app.act(ListDatabases);
    settle(&mut app);
    app.databases
        .as_mut()
        .unwrap()
        .entries
        .push(radverk::db::Database {
            name: "sample".into(),
            accessible: true,
            change_key: Some("a".repeat(64)),
            owner: "test_owner".into(),
            status: "Normal".into(),
        });
    key(&mut app, Delete);
    let page = paint(&mut app, 80, 24);
    assert!(
        page.contains("[x] Drop active connections")
            && page.contains("[x] Delete backup and restore history")
    );
    click(&mut app, PreviewDrop);
    let page = paint(&mut app, 80, 24);
    assert!(page.contains("SINGLE_USER") && page.contains("Keep backup files"));
    for _ in 0..20 {
        key(&mut app, Down);
    }
    let page = paint(&mut app, 80, 24);
    assert!(
        page.contains("sp_delete_database_backuphistory") && !page.contains("y  Drop Database")
    );
    key(&mut app, Char('y'));
    assert!(!app.busy());
    key(&mut app, Esc);
    paint(&mut app, 80, 24);
    click(&mut app, AcknowledgeDrop);
    assert!(paint(&mut app, 80, 24).contains("y  Drop Database"));
    key(&mut app, Tab);
    key(&mut app, Char(' '));
    let page = paint(&mut app, 80, 24);
    assert!(page.contains("[ ] Drop active connections") && page.contains("[ ] I understand"));
    key(&mut app, F(4));
    key(&mut app, Tab);
    key(&mut app, Char(' '));
    let page = paint(&mut app, 80, 24);
    assert!(
        page.contains("[ ] Delete backup and restore history") && page.contains("[x] I understand")
    );
    let Some(Dialog::Database(form)) = &mut app.dialog else {
        panic!()
    };
    form.state = crate::provision::State::Done(Err(radverk::db::provision::BUSY));
    key(&mut app, Char('r'));
    let page = paint(&mut app, 80, 24);
    assert!(page.contains("[ ] I understand") && !page.contains("y  Drop Database"));
    click(&mut app, ToggleDisconnect);
    key(&mut app, Char('s'));
    let page = paint(&mut app, 80, 24);
    assert!(page.contains("SINGLE_USER") && page.contains("Keep backup and restore history"));
    key(&mut app, Enter);
    paint(&mut app, 80, 24);
    click(&mut app, AcknowledgeDrop);
    paint(&mut app, 80, 24);
    app.databases.as_mut().unwrap().entries[0].change_key = Some("b".repeat(64));
    click(&mut app, Confirm);
    assert!(paint(&mut app, 80, 24).contains("Target changed"));
    assert!(!app.busy());
}

#[test]
fn long_database_review_requires_scrolling_to_the_end() {
    let mut app = query_fixture("PROD");
    app.sources[0].login = |_| Err("Fixture only".into());
    app.act(ListDatabases);
    settle(&mut app);
    app.databases.as_mut().unwrap().entries = vec![radverk::db::Database {
        name: "]".repeat(128),
        accessible: true,
        change_key: Some("b".repeat(64)),
        owner: "test_owner".into(),
        status: "Normal".into(),
    }];
    key(&mut app, F(2));
    app.input(Event::Paste("a]".repeat(64)));
    key(&mut app, Enter);
    let page = paint(&mut app, 80, 24);
    assert!(page.contains("Scroll to the end") && !page.contains("y  Rename"));
    key(&mut app, Char('y'));
    assert!(!app.busy());
    for _ in 0..20 {
        key(&mut app, Down);
    }
    let page = paint(&mut app, 80, 24);
    assert!(page.contains("Saved profiles are unchanged") && page.contains("y  Rename"));
    key(&mut app, Up);
    assert!(!paint(&mut app, 80, 24).contains("y  Rename"));
    key(&mut app, Esc);
    assert!(app.dialog.is_none() && !app.busy());
    app.databases.as_mut().unwrap().entries[0].name = "界".repeat(128);
    key(&mut app, Delete);
    key(&mut app, Char(' '));
    let page = paint(&mut app, 80, 24);
    assert!(page.contains("Scroll to the end") && !page.contains("y  Drop Database"));
    key(&mut app, Char('y'));
    assert!(!app.busy());
    for _ in 0..10 {
        key(&mut app, Down);
    }
    assert!(paint(&mut app, 80, 24).contains("y  Drop Database"));
    key(&mut app, Up);
    assert!(!paint(&mut app, 80, 24).contains("y  Drop Database"));
}

#[test]
fn database_change_keeps_sql_but_invalidates_the_old_tab_and_schema() {
    let mut app = query_fixture("DEV");
    app.sources[0].login = |_| Err("Fixture only".into());
    app.active().editor.insert("SELECT 42");
    let sql = app.tab().editor.text();
    let mut unknown = app.blank(0, "unknown", "");
    lose_session(&mut unknown);
    app.tabs.push(unknown);
    app.act(ListDatabases);
    settle(&mut app);
    app.databases
        .as_mut()
        .unwrap()
        .entries
        .push(radverk::db::Database {
            name: "radverk_test".into(),
            accessible: true,
            change_key: Some("a".repeat(64)),
            owner: "test_owner".into(),
            status: "Normal".into(),
        });
    key(&mut app, F(2));
    if let Some(Dialog::Database(form)) = &mut app.dialog {
        form.activity = Some(crate::provision::Activity::new("Renaming database…"));
        form.show_activity = true;
        form.state = crate::provision::State::Running {
            job: Some(crate::workspace::start(|| {
                Ok(crate::provision::Output::Done)
            })),
            stop: Default::default(),
            updates: std::sync::mpsc::channel().1,
        };
    }
    settle(&mut app);
    assert!(app.tab().query.lost);
    assert_eq!(app.tab().editor.text(), sql);
    use crate::query::TransactionState::{Closed, Unknown};
    assert_eq!(app.tabs[0].transaction_state(), Closed);
    assert_eq!(app.tabs[1].transaction_state(), Unknown);
    assert_eq!(app.sources[0].profile.database, "radverk_test");
    assert!(app.sources[0].status.contains("Database changed"));
}

#[test]
fn native_backup_requires_a_reviewed_server_path_and_never_uses_editor_sql() {
    use radverk::db::Database;
    for (w, h) in [(80, 24), (120, 34)] {
        let mut app = query_fixture("PROD");
        app.sources[0].login = |_| Err("Fixture only".into());
        app.active().editor.insert("SELECT 123");
        app.act(BackupDatabase(0));
        assert!(app.dialog.is_none());
        app.act(ListDatabases);
        settle(&mut app);
        app.databases.as_mut().unwrap().entries = vec![
            Database {
                name: "master".into(),
                accessible: true,
                change_key: None,
                owner: "test_owner".into(),
                status: "Normal".into(),
            },
            Database {
                name: "Other]DB".into(),
                accessible: true,
                change_key: Some("b".repeat(64)),
                owner: "test_owner".into(),
                status: "Normal".into(),
            },
        ];
        key(&mut app, Char('b'));
        assert!(app.dialog.is_none() && app.notice.contains("Protected"));
        key(&mut app, Down);
        let page = paint(&mut app, w, h);
        assert!(page.contains("b Backup") && page.contains("[Restore]"));
        click(&mut app, BackupDatabase(1));
        key(&mut app, F(4));
        settle(&mut app);
        let history = paint(&mut app, w, h);
        assert!(
            history.contains("Backup history") && history.contains("Fixture only"),
            "{history}"
        );
        key(&mut app, Enter);
        assert!(paint(&mut app, w, h).contains("Backup history"));
        key(&mut app, Esc);
        app.input(Event::Paste("/data/".into()));
        key(&mut app, F(3));
        assert!(paint(&mut app, w, h).contains("/data/Other_DB_"));
        assert!(!app.busy());
        ctrl(&mut app, 'u');
        app.input(Event::Paste("~/demo.bak".into()));
        key(&mut app, Enter);
        assert!(paint(&mut app, w, h).contains("absolute .bak path"));
        ctrl(&mut app, 'u');
        app.input(Event::Paste("/data/test.bak".into()));
        key(&mut app, Enter);
        key(&mut app, Char('y'));
        assert!(!app.busy());
        let page = paint(&mut app, w, h);
        assert!(page.contains("PROD · fixture") && page.contains("BACKUP DATABASE [Other]]DB]"));
        assert!(page.contains("y  Backup"));
        key(&mut app, Enter);
        assert!(app.dialog.is_none() && !app.busy());
        key(&mut app, Char('o'));
        assert!(app.dialog.is_none());
        paint(&mut app, w, h);
        click(&mut app, RestoreDatabase);
        app.input(Event::Paste("/data/test.bak".into()));
        paint(&mut app, w, h);
        click(&mut app, DatabaseField(false));
        app.input(Event::Paste("Restored".into()));
        key(&mut app, Enter);
        settle(&mut app);
        let page = paint(&mut app, w, h);
        assert!(page.contains("Fixture only") && !page.contains("y  Restore"));
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.tab().editor.text(), "SELECT 123");
    }
}
