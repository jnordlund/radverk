use super::*;
use crate::history::Command::ClearHistory;
use crate::history::Store;
use std::fs;

fn submit(app: &mut App, sql: &str) {
    let tab = app.active();
    tab.last_sql = sql.into();
    tab.status = Status::Done;
    tab.ms = 76;
    app.remember();
}

#[test]
fn history_search_uses_full_sql_metadata_and_original_hit_indices() {
    let mut app = query_fixture("PROD");
    app.active().query.database = Some("TestÖ".into());
    submit(
        &mut app,
        &format!("-- {}\nSELECT N'Ångström'", "x".repeat(800)),
    );
    app.active().query.database = None;
    submit(&mut app, "SELECT 7");
    app.act(History);
    app.input(Event::Paste("testö\nÅNGSTRÖM FIXTURE prod".into()));
    let page = paint(&mut app, 80, 24);
    assert!(
        page.contains("1 / 1") && page.contains("76 ms") && page.contains("PROD · fixture / TestÖ")
    );
    assert!(page.contains(&app.history[1].started()) && page.contains("Ångström"));
    key(&mut app, Char('5'));
    key(&mut app, Char('q'));
    key(&mut app, Enter);
    assert!(paint(&mut app, 80, 24).contains("No matching queries"));
    assert!(!app.quit && app.tabs.len() == 1);
    ctrl(&mut app, 'u');
    app.input(Event::Paste("ångström".into()));
    paint(&mut app, 120, 34);
    click(&mut app, PickHistory(1));
    assert!(app.tab().editor.text().ends_with("SELECT N'Ångström'"));
    assert_eq!(app.tab().query.database.as_deref(), Some("TestÖ"));
    assert!(app.tab().query.session.is_none() && app.tab().last_sql.is_empty());
    key(&mut app, F(5));
    assert!(matches!(app.dialog, Some(Dialog::Approve(_))));
}

#[test]
fn large_search_rejects_stale_matches_and_respects_the_byte_limit() {
    let mut app = App::new();
    submit(&mut app, &"a".repeat(8 * 1024 * 1024));
    submit(&mut app, &format!("{} Needle", "x".repeat(256 * 1024)));
    submit(&mut app, "SELECT 7");
    submit(&mut app, &"z".repeat(8 * 1024 * 1024 + 1));
    assert_eq!(app.history.len(), 2);
    app.act(History);
    app.input(Event::Paste("select".into()));
    ctrl(&mut app, 'u');
    app.input(Event::Paste("needle".into()));
    key(&mut app, Enter);
    assert!(app.busy());
    settle(&mut app);
    assert!(paint(&mut app, 80, 24).contains("1 / 1"));
    key(&mut app, Enter);
    assert!(app.tab().editor.text().ends_with("Needle"));
}

#[test]
fn concurrent_submissions_finish_even_when_history_is_open() {
    let mut app = App::new();
    let (first, rx) = std::sync::mpsc::channel();
    app.active().job = Some(rx);
    app.active().last_sql = "SELECT 77".into();
    app.remember();
    app.act(New);
    let (second, rx) = std::sync::mpsc::channel();
    app.active().job = Some(rx);
    app.active().last_sql = "SELECT 78".into();
    app.remember();
    app.act(History);
    drop(first);
    app.tick();
    assert!(app.history[1].elapsed_ms.is_some());
    assert!(app.history[0].elapsed_ms.is_none());
    let page = paint(&mut app, 80, 24);
    assert!(page.contains("Partial") && page.contains("Running"));
    key(&mut app, Esc);
    key(&mut app, F(6));
    drop(second);
    assert_eq!(app.history[0].outcome, "Cancelled · Partial");
    assert!(app.history[0].elapsed_ms.is_some());
}

#[test]
fn clear_requires_confirmation_and_includes_filtered_out_entries() {
    let mut app = App::new();
    for i in 0..9 {
        submit(&mut app, &format!("SELECT {i}"));
    }
    app.act(History);
    key(&mut app, PageDown);
    assert!(paint(&mut app, 80, 24).contains("7 / 9"));
    mouse(&mut app, Mouse::ScrollDown, 25, 10);
    assert!(paint(&mut app, 80, 24).contains("8 / 9"));
    app.input(Event::Paste("select 3".into()));
    ctrl(&mut app, 'x');
    assert!(paint(&mut app, 80, 24).contains("including hidden entries"));
    key(&mut app, Enter);
    assert_eq!(app.history.len(), 9);
    paint(&mut app, 80, 24);
    click(&mut app, ClearHistory);
    app.input(Event::Paste("y".into()));
    assert_eq!(app.history.len(), 9);
    paint(&mut app, 80, 24);
    click(&mut app, Confirm);
    assert!(app.history.is_empty() && app.dialog.is_none());
}

#[test]
fn local_history_requires_opt_in_and_never_retargets_another_profile() {
    assert!(!parse_launch(&[]).local_history);
    assert!(parse_launch(&["--local-history".into()]).local_history);
    assert!(crate::cli::parse(&["--local-history".into(), "--local-history".into()]).is_err());
    let dir = tempfile::tempdir().unwrap();
    let mut a = query_fixture("PROD");
    let id = a.sources[0].profile.id.clone();
    let path = dir.path().join(format!("{id}.json"));
    Store::open(dir.path(), &mut a, 0).unwrap();
    a.active().query.database = Some("original".into());
    submit(&mut a, "SELECT 77");
    a.active().query.database = Some("after_use".into());
    a.sources.push(query_fixture("DEV").sources.remove(0));
    a.select_target(1);
    a.act(New);
    submit(&mut a, "SELECT 78");
    a.history_store.as_ref().unwrap().save(&a.history).unwrap();
    let data = fs::read_to_string(&path).unwrap();
    assert!(data.contains("SELECT 77") && data.contains("original"));
    for hidden in [
        "SELECT 78",
        "after_use",
        "127.0.0.1",
        "radverk_probe",
        "fixture",
        "target",
        "password",
    ] {
        assert!(!data.contains(hidden));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o077, 0);
    }
    let mut b = query_fixture("DEV");
    b.sources.push(query_fixture("PROD").sources.remove(0));
    b.sources[1].profile.id = id;
    Store::open(dir.path(), &mut b, 1).unwrap();
    assert_eq!(b.history.len(), 1);
    b.act(History);
    key(&mut b, Enter);
    assert_eq!(b.tab().target, 1);
    assert_eq!(b.tab().query.database.as_deref(), Some("original"));
    assert!(b.tab().query.session.is_none());
    key(&mut b, F(5));
    assert!(matches!(b.dialog, Some(Dialog::Approve(_))));
    key(&mut b, Esc);
    b.act(History);
    ctrl(&mut b, 'x');
    key(&mut b, Char('y'));
    b.history_store.as_ref().unwrap().save(&b.history).unwrap();
    assert_eq!(fs::read_to_string(path).unwrap(), "[]");
}

#[test]
fn local_history_reports_an_invalid_parent_directory() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("file");
    fs::write(&path, "").unwrap();
    let mut app = App::new();
    assert!(matches!(
        Store::open(&path, &mut app, 0),
        Err(radverk::storage::Error::Io {
            kind: std::io::ErrorKind::NotADirectory,
            ..
        })
    ));
    assert!(app.history_store.is_none());
}

#[test]
fn local_history_preserves_corrupt_files_and_concurrent_changes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("demo.json");
    let mut a = App::new();
    let mut b = App::new();
    Store::open(dir.path(), &mut a, 0).unwrap();
    Store::open(dir.path(), &mut b, 0).unwrap();
    submit(&mut a, "SELECT 1");
    submit(&mut b, "SELECT 2");
    a.history_store.as_ref().unwrap().save(&a.history).unwrap();
    b.history_store.as_ref().unwrap().save(&b.history).unwrap();
    let mut c = App::new();
    Store::open(dir.path(), &mut c, 0).unwrap();
    assert_eq!(c.history.len(), 2);
    assert_eq!(c.history[0].sql, "SELECT 2");
    assert_eq!(c.history[1].sql, "SELECT 1");
    submit(&mut c, "SELECT 3");
    fs::write(&path, "oops").unwrap();
    assert!(c.history_store.as_ref().unwrap().save(&c.history).is_err());
    let mut d = App::new();
    assert!(Store::open(dir.path(), &mut d, 0).is_err());
    assert!(d.history_store.is_none());
    assert_eq!(fs::read_to_string(path).unwrap(), "oops");
}

#[test]
fn history_is_bounded_and_reopens_the_selection_in_its_own_tab() {
    let mut app = App::new();
    app.act(New);
    app.input(Event::Paste("SELECT 99;\nSELECT 7;".into()));
    paint(&mut app, 120, 34);
    let rect = find(&app, Editor);
    mouse(&mut app, Mouse::Down(L), rect.x, rect.y + 1);
    mouse(&mut app, Mouse::Drag(L), rect.x + 9, rect.y + 1);
    mouse(&mut app, Mouse::Up(L), rect.x + 9, rect.y + 1);
    key(&mut app, F(5));
    assert_eq!(app.history[0].sql, "SELECT 7;");
    let first = app.current;
    app.act(Target(demo::target(Environment::Prod)));
    app.act(New);
    app.input(Event::Paste("SELECT 8;".into()));
    key(&mut app, F(5));
    key(&mut app, Esc);
    assert_eq!(app.history.len(), 1);
    key(&mut app, F(5));
    key(&mut app, Char('y'));
    key(&mut app, Esc);
    key(&mut app, Char('h'));
    key(&mut app, Down);
    assert!(paint(&mut app, 80, 24).contains("2 / 2"));
    key(&mut app, Enter);
    assert_eq!(app.tab().target, 1);
    assert_eq!(app.tab().editor.text(), "SELECT 7;");
    assert!(app.tab().last_sql.is_empty() && app.tab().grid.rows.is_empty());
    assert_eq!(app.tabs[first].editor.text(), "SELECT 99;\nSELECT 7;");
    key(&mut app, Char('?'));
    paint(&mut app, 80, 24);
    click(
        &mut app,
        Shortcuts(crate::help::Command::Choose(crate::help::Category::General)),
    );
    paint(&mut app, 80, 24);
    click(&mut app, History);
    paint(&mut app, 80, 24);
    click(&mut app, PickHistory(0));
    assert_eq!(app.tab().target, demo::target(Environment::Prod));
    assert_eq!(app.tab().editor.text(), "SELECT 8;");
    key(&mut app, F(5));
    assert!(matches!(app.dialog, Some(Dialog::Prod(_))));
    for i in 0..105 {
        app.active().last_sql = format!("SELECT {i}");
        app.remember();
    }
    assert_eq!(app.history.len(), 100);
    assert_eq!(app.history[99].sql, "SELECT 5");
    assert!(App::new().history.is_empty());
}

#[test]
fn history_keeps_live_database_and_prod_guard_without_reconnecting() {
    let mut app = query_fixture("PROD");
    app.active().query.database = Some("test_other".into());
    app.active().last_sql = "SELECT 1;".into();
    app.remember();
    app.active().query.database = None;
    app.act(History);
    assert!(paint(&mut app, 80, 24).contains("test_other"));
    key(&mut app, Enter);
    assert!(app.tab().query.session.is_none());
    assert_eq!(app.tab().query.database.as_deref(), Some("test_other"));
    assert!(
        app.tab()
            .editor
            .catalog
            .as_ref()
            .unwrap()
            .objects
            .is_empty()
    );
    key(&mut app, F(5));
    assert!(paint(&mut app, 80, 24).contains("127.0.0.1:1433 / test_other"));
    key(&mut app, Esc);
    assert_eq!(app.history.len(), 1);
    assert!(app.tab().query.session.is_none());
}

#[test]
fn history_groups_only_adjacent_runs_on_the_same_database() {
    let mut app = query_fixture("DEV");
    submit(&mut app, "SELECT 1;");
    submit(&mut app, "SELECT 1;");
    app.active().query.database = Some("other_db".into());
    submit(&mut app, "SELECT 1;");
    app.act(History);
    let page = paint(&mut app, 120, 34);
    assert!(page.contains("×2") && page.contains("1 / 2"), "{page}");
    key(&mut app, F(2));
    assert!(paint(&mut app, 120, 34).contains("1 / 3"));
    key(&mut app, F(2));
    app.input(Event::Paste("select".into()));
    assert!(paint(&mut app, 120, 34).contains("1 / 3"));
}

#[test]
fn comparing_history_keeps_the_editor_and_never_submits() {
    let mut app = query_fixture("DEV");
    submit(&mut app, "SELECT 1;");
    submit(&mut app, "SELECT 2;");
    app.act(History);
    for k in [F(3), Down, F(3)] {
        key(&mut app, k);
    }
    let page = paint(&mut app, 80, 24);
    assert!(
        page.contains("SELECT 1;") && page.contains("SELECT 2;") && page.contains("SQL by line")
    );
    key(&mut app, Enter);
    key(&mut app, Esc);
    assert!(paint(&mut app, 80, 24).contains("Mark A"));
    assert_eq!(app.tabs.len(), 1);
    assert!(!app.busy());
}

#[test]
fn shared_history_merges_new_entries_only_and_respects_clears() {
    for clear_first in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let open = || {
            let mut app = App::new();
            Store::open(dir.path(), &mut app, 0).unwrap();
            app
        };
        let save = |app: &App| {
            app.history_store
                .as_ref()
                .unwrap()
                .save(&app.history)
                .unwrap()
        };
        let mut seed = open();
        submit(&mut seed, "old");
        save(&seed);
        let mut a = open();
        let mut b = open();
        submit(&mut a, "A");
        std::thread::sleep(std::time::Duration::from_millis(3));
        submit(&mut b, "B");
        save(&b);
        save(&a);
        let mut clear = open();
        assert_eq!(
            clear
                .history
                .iter()
                .map(|e| e.sql.as_str())
                .collect::<Vec<_>>(),
            ["B", "A", "old"]
        );
        let mut other = open();
        submit(&mut other, "new");
        clear.act(History);
        ctrl(&mut clear, 'x');
        key(&mut clear, Char('y'));
        if clear_first {
            save(&clear);
            save(&other);
        } else {
            save(&other);
            save(&clear);
        }
        let result = open();
        assert_eq!(result.history.len(), 1);
        assert_eq!(result.history[0].sql, "new");
    }
}

#[test]
fn shared_history_limits_apply_after_concurrent_saves() {
    for size in [8, 100_000] {
        let dir = tempfile::tempdir().unwrap();
        let mut a = App::new();
        let mut b = App::new();
        Store::open(dir.path(), &mut a, 0).unwrap();
        Store::open(dir.path(), &mut b, 0).unwrap();
        for app in [&mut a, &mut b] {
            for _ in 0..60 {
                submit(app, &"x".repeat(size));
            }
            app.history_store
                .as_ref()
                .unwrap()
                .save(&app.history)
                .unwrap();
        }
        let mut c = App::new();
        Store::open(dir.path(), &mut c, 0).unwrap();
        assert_eq!(c.history.len(), 100.min(8 * 1024 * 1024 / size));
    }
}

#[test]
fn simultaneous_history_saves_keep_both_submissions() {
    let dir = tempfile::tempdir().unwrap();
    let ready = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        for sql in ["SELECT 1", "SELECT 2"] {
            let mut app = App::new();
            Store::open(dir.path(), &mut app, 0).unwrap();
            submit(&mut app, sql);
            let store = app.history_store.take().unwrap();
            let history = std::mem::take(&mut app.history);
            let ready = &ready;
            scope.spawn(move || {
                ready.wait();
                store.save(&history).unwrap();
            });
        }
    });
    let mut result = App::new();
    Store::open(dir.path(), &mut result, 0).unwrap();
    assert_eq!(result.history.len(), 2);
    assert_ne!(result.history[0].sql, result.history[1].sql);
}

#[test]
fn history_filters_keep_individual_outcomes_and_original_targets() {
    let mut app = query_fixture("DEV");
    submit(&mut app, "SELECT 9");
    app.active().query.database = Some("different".into());
    submit(&mut app, "SELECT 7");
    app.history[0].outcome = "Failed".into();
    submit(&mut app, "SELECT 7");
    app.act(History);
    assert!(paint(&mut app, 80, 24).contains("×2 Done"));
    click(&mut app, crate::history::Command::FilterDatabase);
    key(&mut app, F(7));
    assert!(paint(&mut app, 80, 24).contains("1 / 1"));
    key(&mut app, F(6));
    let page = paint(&mut app, 80, 24);
    assert!(page.contains("F6 Success") && !page.contains("×2 Done"));
    key(&mut app, F(6));
    app.input(Event::Paste("select".into()));
    assert!(paint(&mut app, 80, 24).contains("F6 Failed"));
    key(&mut app, F(6));
    assert!(paint(&mut app, 80, 24).contains("No matching queries"));
    key(&mut app, F(8));
    key(&mut app, F(6));
    assert!(paint(&mut app, 80, 24).contains("1 / 3"));
    key(&mut app, End);
    key(&mut app, Enter);
    assert_eq!(app.tab().editor.text(), "SELECT 9");
}

#[test]
fn history_compares_the_entire_editor_and_saves_only_the_run() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = App::new();
    app.library_root = Ok(dir.path().join("library"));
    app.active().editor.select_all();
    app.active().editor.insert("SELECT 123\n-- current buffer");
    app.active().agent_revision = Some(app.tab().editor.revision);
    submit(&mut app, "SELECT N'Å';");
    let revision = app.tab().editor.revision;
    app.act(History);
    assert!(paint(&mut app, 80, 24).contains("Run by You · agent edit"));
    click(&mut app, crate::history::Command::CompareEditor);
    let page = paint(&mut app, 80, 24);
    assert!(
        page.contains("Editor · not run")
            && page.contains("current buffer")
            && page.contains("SELECT N'Å';"),
        "{page}"
    );
    key(&mut app, Esc);
    paint(&mut app, 80, 24);
    click(&mut app, crate::history::Command::SaveRun);
    settle(&mut app);
    assert!(paint(&mut app, 80, 24).contains("selected history run"));
    app.input(Event::Paste("Saved run".into()));
    key(&mut app, Enter);
    settle(&mut app);
    assert_eq!(
        fs::read_to_string(dir.path().join("library/queries/Saved run.sql")).unwrap(),
        "SELECT N'Å';"
    );
    key(&mut app, Esc);
    app.act(History);
    key(&mut app, F(9));
    key(&mut app, Esc);
    settle(&mut app);
    assert!(!paint(&mut app, 80, 24).contains("selected history run"));
    assert_eq!(app.tab().editor.revision, revision);
    assert_eq!(app.history.len(), 1);
    assert!(!app.tab().query_running());
}
