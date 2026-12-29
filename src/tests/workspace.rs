use super::*;

#[test]
fn utf8_open_save_conflict_and_save_as() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("query1.sql");
    let other = dir.path().join("query2.sql");
    fs::write(&path, "SELECT N'Malmö';\r\n").unwrap();
    let mut a = App::new();
    a.act(Help);
    paint(&mut a, 80, 24);
    click(
        &mut a,
        Shortcuts(crate::help::Command::Choose(crate::help::Category::Files)),
    );
    paint(&mut a, 80, 24);
    click(&mut a, Open);
    a.input(Event::Paste(path.to_string_lossy().to_string()));
    key(&mut a, Enter);
    settle(&mut a);
    assert_eq!(a.tab().name, "query1.sql");
    assert_eq!(a.tab().editor.text(), "SELECT N'Malmö';\n");
    assert!(!a.tab().editor.dirty());
    assert!(a.tab().last_sql.is_empty());
    a.act(Editor);
    a.input(Event::Paste("-- 12345\n".into()));
    ctrl(&mut a, 's');
    settle(&mut a);
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "-- 12345\nSELECT N'Malmö';\r\n"
    );
    assert!(!a.tab().editor.dirty());
    fs::write(&path, "-- external").unwrap();
    key(&mut a, Char('X'));
    ctrl(&mut a, 's');
    settle(&mut a);
    assert!(a.tab().editor.dirty());
    assert!(a.notice.contains("changed"));
    assert_eq!(fs::read_to_string(&path).unwrap(), "-- external");
    ctrl(&mut a, 'g');
    a.input(Event::Paste(other.to_string_lossy().into()));
    key(&mut a, Enter);
    settle(&mut a);
    assert!(!a.tab().editor.dirty());
    assert!(fs::read_to_string(other).unwrap().contains('X'));
}

#[test]
fn mixed_line_endings_survive_save_edit_undo_and_save_as() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mixed.sql");
    let copy = dir.path().join("copy.sql");
    let original = "-- Åby\r\nSELECT N'A\nB';\r\n-- end";
    fs::write(&path, original).unwrap();
    let mut app = App::new();
    app.open(path.clone());
    settle(&mut app);
    assert_eq!(app.tab().editor.text(), original.replace("\r\n", "\n"));
    ctrl(&mut app, 's');
    settle(&mut app);
    assert_eq!(fs::read_to_string(&path).unwrap(), original);

    app.act(Editor);
    app.input(Event::Paste("-- new\n".into()));
    ctrl(&mut app, 'g');
    app.input(Event::Paste(copy.to_string_lossy().into()));
    key(&mut app, Enter);
    settle(&mut app);
    let edited = format!("-- new\n{original}");
    assert_eq!(fs::read_to_string(&copy).unwrap(), edited);
    assert!(!app.tab().editor.dirty());
    ctrl(&mut app, 'z');
    ctrl(&mut app, 's');
    settle(&mut app);
    assert_eq!(fs::read_to_string(&copy).unwrap(), original);
    ctrl(&mut app, 'y');
    ctrl(&mut app, 's');
    settle(&mut app);
    assert_eq!(fs::read_to_string(&copy).unwrap(), edited);
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
    assert!(!app.tab().editor.dirty());
}

#[test]
fn restored_file_keeps_lf_inside_a_literal_and_crlf_at_eof() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("restored.sql");
    let original = "SELECT N'A\nB';\r\n";
    std::fs::write(&path, original).unwrap();
    let mut app = query_fixture("DEV");
    let tab = app.active();
    tab.missing_file = Some(path.clone());
    tab.finish_restore(crate::files::load(path.clone()));
    app.act(Editor);
    app.input(Event::Paste("-- note\n".into()));
    ctrl(&mut app, 's');
    settle(&mut app);
    assert_eq!(
        std::fs::read_to_string(path).unwrap(),
        format!("-- note\n{original}")
    );
}

#[test]
fn restore_keeps_file_order_across_missing_files_and_profiles() {
    use crate::{files, restore::Workspace};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let mut a = query_fixture("DEV");
    a.sources.push(query_fixture("PROD").sources.remove(0));
    Workspace::load(path.clone(), &mut a).unwrap();
    for i in 1..=9 {
        let file = dir.path().join(format!("tab{i}.sql"));
        std::fs::write(&file, format!("SELECT {i};")).unwrap();
        let target = usize::from(i == 2);
        a.tabs.push(a.file_tab(target, files::load(file).unwrap()));
    }
    a.act(Switch(7));
    a.workspace.as_ref().unwrap().save(&a).unwrap();
    std::fs::remove_file(dir.path().join("tab3.sql")).unwrap();
    let mut b = query_fixture("DEV");
    b.sources[0].profile = a.sources[0].profile.clone();
    Workspace::load_with(path, &mut b, |path| {
        assert!(!path.ends_with("tab2.sql"));
        files::load(path)
    })
    .unwrap();
    assert_eq!((b.current, b.tab_cursor), (6, 6));
    assert_eq!(b.tab().editor.text(), "SELECT 7;");
    assert_eq!(b.tabs.len(), 9);
    assert!(b.tabs[0].file.is_none() && b.tabs[0].missing_file.is_none());
    assert!(
        b.tabs[2]
            .missing_file
            .as_ref()
            .unwrap()
            .ends_with("tab3.sql")
    );
    for (index, i) in [(1, 1), (3, 4), (4, 5), (5, 6), (7, 8), (8, 9)] {
        assert_eq!(b.tabs[index].editor.text(), format!("SELECT {i};"));
    }
    assert!(b.notice.contains("Skipped 1 tabs · 1 unavailable files"));
}

#[test]
fn stalled_workspace_keeps_local_files_and_protects_edits() {
    use crate::{files, restore::Workspace};
    use std::sync::{Arc, Condvar, Mutex};
    let dir = tempfile::tempdir().unwrap();
    let snapshot = dir.path().join("workspace.json");
    let share = dir.path().join("share");
    std::fs::create_dir(&share).unwrap();
    let mut app = query_fixture("DEV");
    Workspace::load(snapshot.clone(), &mut app).unwrap();
    app.tabs.clear();
    for i in 0..6 {
        let root = if i == 5 { dir.path() } else { &share };
        let path = root.join(format!("tab{i}.sql"));
        std::fs::write(&path, format!("SELECT {i};")).unwrap();
        app.tabs.push(app.file_tab(0, files::load(path).unwrap()));
    }
    app.workspace.as_ref().unwrap().save(&app).unwrap();
    let gate = Arc::new((Mutex::new(false), Condvar::new()));
    let worker = gate.clone();
    Workspace::load_with(snapshot, &mut app, move |path| {
        if path.parent().unwrap().ends_with("share") {
            let (lock, wake) = &*worker;
            let (_guard, timeout) = wake
                .wait_timeout_while(lock.lock().unwrap(), Duration::from_secs(5), |ready| {
                    !*ready
                })
                .unwrap();
            assert!(!timeout.timed_out());
        }
        files::load(path)
    })
    .unwrap();
    assert!(app.tab().restoring.is_some());
    assert_eq!(app.tabs[5].editor.text(), "SELECT 5;");
    app.act(Editor);
    app.input(Event::Paste("SELECT 999;".into()));
    key(&mut app, Esc);
    app.act(Quit);
    assert!(matches!(app.dialog, Some(Dialog::Discard(true))));
    *gate.0.lock().unwrap() = true;
    gate.1.notify_all();
    assert!(!app.poll_restores());
    assert!(app.tab().restoring.is_some());
    key(&mut app, Esc);
    settle(&mut app);
    assert_eq!(app.tab().editor.text(), "SELECT 999;");
    assert!(app.tab().editor.dirty() && app.tab().file.is_none());
    assert!(
        app.tab()
            .missing_file
            .as_ref()
            .unwrap()
            .ends_with("tab0.sql")
    );
    assert_eq!(app.tabs[1].editor.text(), "SELECT 1;");
    app.act(Save);
    assert!(matches!(app.dialog, Some(Dialog::Path((true, _)))));
}

#[test]
#[ignore = "local workspace latency measurement"]
fn large_workspace() {
    use crate::{files, restore::Workspace};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let mut a = query_fixture("DEV");
    assert!(!Workspace::load(path.clone(), &mut a).unwrap());
    a.tabs.clear();
    for i in 0..100 {
        let file = dir.path().join(format!("tab{i}.sql"));
        std::fs::write(&file, format!("SELECT {i};")).unwrap();
        a.tabs.push(a.file_tab(0, files::load(file).unwrap()));
    }
    a.act(Switch(57));
    a.workspace.as_ref().unwrap().save(&a).unwrap();

    for delay in [0, 10] {
        let mut b = query_fixture("DEV");
        b.sources[0].profile = a.sources[0].profile.clone();
        let start = Instant::now();
        let restored = Workspace::load_with(path.clone(), &mut b, move |path| {
            if delay > 0 {
                std::thread::sleep(Duration::from_millis(delay));
            }
            files::load(path)
        })
        .unwrap();
        settle(&mut b);
        let elapsed = start.elapsed();
        assert!(restored);
        assert_eq!(b.tabs.len(), 100);
        assert_eq!((b.current, b.tab_cursor), (57, 57));
        for (i, tab) in b.tabs.iter().enumerate() {
            assert_eq!(tab.editor.text(), format!("SELECT {i};"));
            assert!(tab.query.session.is_none());
        }
        assert!(!b.busy() && b.history.is_empty());
        assert!(paint(&mut b, 120, 34).contains("SELECT 57;"));
        eprintln!("100 files, {delay} ms added per read: {elapsed:?}");
    }
}

#[test]
fn restore_uses_ids_and_disk_files_without_sql_or_connections() {
    use crate::restore::Workspace;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let file = dir.path().canonicalize().unwrap().join("saved.sql");
    std::fs::write(&file, "SELECT 22;").unwrap();
    let mut a = query_fixture("DEV");
    a.sources.push(query_fixture("PROD").sources.remove(0));
    assert!(!Workspace::load(path.clone(), &mut a).unwrap());
    a.input(Event::Paste("unsaved secret".into()));
    a.active().last_sql = "secret history".into();
    a.active().query.database = Some("other".into());
    a.select_target(1);
    a.tabs
        .push(a.file_tab(1, crate::files::load(file.clone()).unwrap()));
    a.act(Switch(1));
    a.act(Editor);
    a.input(Event::Paste("discard me".into()));
    a.act(Quit);
    assert!(matches!(a.dialog, Some(Dialog::Discard(true))));
    key(&mut a, Esc);
    assert!(!a.quit);
    a.act(Quit);
    key(&mut a, Char('y'));
    assert!(a.quit);
    a.workspace.as_ref().unwrap().save(&a).unwrap();
    let bytes = std::fs::read_to_string(&path).unwrap();
    for field in [
        "SELECT",
        "secret",
        "discard me",
        "127.0.0.1",
        "radverk_probe",
        "fixture",
    ] {
        assert!(!bytes.contains(field));
    }
    std::fs::write(&file, "SELECT 33;").unwrap();
    let mut b = query_fixture("DEV");
    b.sources = a.sources;
    b.sources.reverse();
    assert!(Workspace::load(path.clone(), &mut b).unwrap());
    assert_eq!(b.tabs.len(), 2);
    assert_eq!(
        (b.current, b.tab_cursor, b.target, b.tab().target),
        (1, 1, 0, 0)
    );
    assert_eq!(b.sources[b.tabs[0].target].profile.database, "other");
    assert_eq!(
        b.sources[b.tabs[0].target].profile.environment,
        Environment::Dev
    );
    assert!(b.tabs[0].editor.text().is_empty());
    assert_eq!(b.tab().editor.text(), "SELECT 33;");
    assert!(!b.tab().editor.dirty());
    assert!(!b.busy());
    assert!(b.history.is_empty());
    assert!(b.tabs.iter().all(|t| t.grid.rows.is_empty()
        && t.query.session.is_none()
        && t.last_sql.is_empty()
        && !t.preview));
    b.act(Run);
    assert!(matches!(b.dialog, Some(Dialog::Approve(_))));

    // A missing file remains recoverable. A different profile with the same name is never substituted.
    std::fs::remove_file(&file).unwrap();
    let mut c = query_fixture("DEV");
    c.sources.push(b.sources.remove(0));
    Workspace::load(path, &mut c).unwrap();
    assert_eq!(c.tabs.len(), 1);
    assert_eq!(c.tab().target, 1);
    assert_eq!(c.tab().missing_file.as_deref(), Some(file.as_path()));
    assert!(c.notice.contains("Skipped 1"));
    assert!(c.tab().editor.text().is_empty());
}

#[test]
fn overlapping_save_cannot_replace_the_other_writers_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("query.sql");
    std::fs::write(&path, "SELECT 1").unwrap();
    let writer = std::fs::File::open(&path).unwrap();
    writer.lock().unwrap();
    let save = || crate::files::save(path.clone(), Some("SELECT 1".into()), "SELECT 2".into());
    assert!(save().is_err());
    drop(writer);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "SELECT 1");
    crate::files::save(path.clone(), Some("SELECT 1".into()), "SELECT 3".into()).unwrap();
    assert!(save().is_err());
    assert_eq!(std::fs::read_to_string(path).unwrap(), "SELECT 3");
}

#[test]
fn concurrent_identical_workspace_saves_succeed_without_overwriting_changes() {
    use crate::restore::Workspace;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let mut a = query_fixture("DEV");
    let mut b = query_fixture("DEV");
    b.sources[0].profile.id = a.sources[0].profile.id.clone();
    for new_tab in [false, true] {
        for app in [&mut a, &mut b] {
            Workspace::load(path.clone(), app).unwrap();
            if new_tab {
                app.act(New);
            }
        }
        a.workspace.as_ref().unwrap().save(&a).unwrap();
        let saved = std::fs::read(&path).unwrap();
        let lock = std::fs::File::open(path.with_extension("lock")).unwrap();
        lock.lock().unwrap();
        let release = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(40));
            drop(lock);
        });
        b.workspace.as_ref().unwrap().save(&b).unwrap();
        release.join().unwrap();
        b.act(New);
        assert!(b.workspace.as_ref().unwrap().save(&b).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), saved);
    }
}

#[test]
fn concurrent_and_unreadable_workspaces_are_preserved() {
    use crate::restore::Workspace;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let mut a = query_fixture("DEV");
    let mut b = query_fixture("DEV");
    Workspace::load(path.clone(), &mut a).unwrap();
    Workspace::load(path.clone(), &mut b).unwrap();
    a.workspace.as_ref().unwrap().save(&a).unwrap();
    let saved = std::fs::read(&path).unwrap();
    // Different profiles must still conflict even if the display names match.
    assert!(b.workspace.as_ref().unwrap().save(&b).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), saved);
    std::fs::write(&path, "broken").unwrap();
    let mut c = query_fixture("DEV");
    assert!(Workspace::load(path.clone(), &mut c).is_err());
    assert!(c.workspace.is_none());
    assert_eq!(std::fs::read_to_string(path).unwrap(), "broken");
}

#[test]
fn reconnect_refreshes_only_the_opened_profile_and_preserves_tab_targets() {
    let mut app = query_fixture("DEV");
    app.sources[0].login = |_| Err("Synthetic metadata login".into());
    app.sources.push(query_fixture("PROD").sources.remove(0));
    app.sources[1].login = |_| panic!("Unexpected login");
    let id = app.sources[0].profile.id.clone();
    let alternate = app.database_target(&id, "Other").unwrap();
    app.tabs[0] = app.blank(1, "saved.sql", "SELECT 33;");
    for (tree, expected) in [(1, 0), (alternate, alternate)] {
        app.select_target(tree);
        app.reconnect_restored(0);
        assert_eq!(app.target, expected);
        for (i, source) in app.sources.iter().enumerate() {
            assert_eq!(source.job.is_some(), i == expected);
        }
        settle(&mut app);
        assert_eq!(app.sources[expected].status, "Synthetic metadata login");
        assert_eq!(app.tab().target, 1);
        assert_eq!(app.tab().editor.text(), "SELECT 33;");
        assert!(app.tab().last_sql.is_empty() && app.tab().query.session.is_none());
        assert!(app.history.is_empty());
    }
}

#[test]
fn matching_file_names_follow_switch_save_as_and_close() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = App::new();
    let first = app.tabs.len();
    for (folder, sql) in [("finance", "SELECT 1;"), ("support", "SELECT 2;")] {
        let path = dir.path().join(folder);
        std::fs::create_dir(&path).unwrap();
        let file = path.join("report.sql");
        std::fs::write(&file, sql).unwrap();
        app.open(file);
        settle(&mut app);
        if folder == "finance" {
            assert!(!paint(&mut app, 160, 46).contains("finance/"));
        }
    }
    let screen = paint(&mut app, 160, 46);
    assert!(screen.contains("finance/report.sql"));
    assert_eq!(screen.matches("support/report.sql").count(), 2);
    click(&mut app, Switch(first));
    assert_eq!(app.tab().editor.text(), "SELECT 1;");
    assert_eq!(app.tab().name, "report.sql");
    assert!(paint(&mut app, 80, 24).contains("finance/report.sql"));
    key(&mut app, Char('3'));
    key(&mut app, Down);
    key(&mut app, Enter);
    assert_eq!(app.tab().editor.text(), "SELECT 2;");
    ctrl(&mut app, 'g');
    let copy = dir.path().join("renamed.sql");
    app.input(Event::Paste(copy.to_string_lossy().into()));
    key(&mut app, Enter);
    settle(&mut app);
    let screen = paint(&mut app, 160, 46);
    assert!(screen.contains("renamed.sql") && !screen.contains("finance/"));
    assert_eq!(std::fs::read_to_string(copy).unwrap(), "SELECT 2;");
    app.open(dir.path().join("support/report.sql"));
    settle(&mut app);
    assert!(paint(&mut app, 160, 46).contains("finance/report.sql"));
    ctrl(&mut app, 'w');
    let screen = paint(&mut app, 160, 46);
    assert!(screen.contains("report.sql") && !screen.contains("finance/"));
}

#[test]
fn matching_file_names_after_restore_show_only_distinguishing_folders() {
    use crate::{files, restore::Workspace};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let mut app = query_fixture("PROD");
    Workspace::load(path.clone(), &mut app).unwrap();
    for folder in ["Åby/sql", "West/sql", "Other"] {
        let parent = dir.path().join("private").join(folder);
        std::fs::create_dir_all(&parent).unwrap();
        let file = parent.join("id.sql");
        std::fs::write(&file, "SELECT 1;").unwrap();
        app.tabs.push(app.file_tab(0, files::load(file).unwrap()));
    }
    app.act(Switch(1));
    app.workspace.as_ref().unwrap().save(&app).unwrap();
    let mut restored = query_fixture("PROD");
    restored.sources[0].profile = app.sources[0].profile.clone();
    Workspace::load(path, &mut restored).unwrap();
    settle(&mut restored);
    restored.active().editor.insert("-- draft\n");
    let screen = paint(&mut restored, 160, 46);
    assert!(screen.contains("Åby/sql/id.sql * PROD"));
    assert!(screen.contains("West/sql/id.sql PROD"));
    assert!(screen.contains("Other/id.sql PROD"));
    assert!(!screen.contains("private/"));
    restored.focus(Pane::Queries);
    let sidebar = paint(&mut restored, 80, 24);
    assert!(sidebar.contains("#2 Åby") && sidebar.contains("… * PROD"));
    assert!(sidebar.contains("#3 West"));
    restored.focus(Pane::Editor);
    let compact = paint(&mut restored, 80, 24);
    assert!(compact.contains("Åby/sql/id.sql *"));
    assert!(compact.contains("PROD / radverk_test") && compact.contains("Run F5"));
}

#[test]
fn matching_file_names_on_two_targets_do_not_expose_the_full_path() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("shared.sql");
    std::fs::write(&path, "SELECT 1;").unwrap();
    let mut app = query_fixture("DEV");
    app.sources.push(query_fixture("PROD").sources.remove(0));
    for target in 0..2 {
        app.tabs
            .push(app.file_tab(target, crate::files::load(path.clone()).unwrap()));
    }
    app.act(Switch(2));
    let screen = paint(&mut app, 160, 46);
    assert!(screen.contains("#2 shared.sql") && screen.contains("#3 shared.sql PROD"));
    assert!(!screen.contains(&*dir.path().to_string_lossy()));
    key(&mut app, F(12));
    assert!(paint(&mut app, 120, 34).contains("Tab 3 · shared.sql"));
    key(&mut app, Char('b'));
    assert!(matches!(&app.dialog, Some(Dialog::Approve(review))
        if review.snapshot.target.contains("Tab 3 · shared.sql")));
    key(&mut app, Esc);
    assert!(app.tab().query.session.is_none());
}

#[test]
fn utf8_signature_is_file_metadata_and_part_of_the_disk_conflict_check() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("marked.sql");
    let sql = "SELECT N'\u{feff}' AS v;\r\n-- next\n";
    let raw = format!("\u{feff}{sql}");
    std::fs::write(&path, &raw).unwrap();
    let mut app = query_fixture("DEV");
    app.open(path.clone());
    settle(&mut app);
    assert_eq!(app.tab().editor.sql_input(), sql);
    assert!(!app.tab().editor.dirty());
    app.act(Save);
    settle(&mut app);
    assert_eq!(std::fs::read(&path).unwrap(), raw.as_bytes());
    app.active().editor.jump_to_location(1, 8);
    assert_eq!(app.tab().editor.caret().col, 7);
    assert_eq!(app.tab().editor.text().chars().nth(7), Some('N'));
    app.active().editor.select_all();
    assert_eq!(app.tab().editor.sql_input(), sql);
    app.active().editor.insert("SELECT 1;");
    app.act(Save);
    settle(&mut app);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "\u{feff}SELECT 1;");
    assert!(!app.tab().editor.dirty());
    std::fs::write(&path, "SELECT 1;").unwrap();
    app.active().editor.insert(" -- changed");
    app.act(Save);
    settle(&mut app);
    assert!(app.notice.contains("changed"));
    app.act(Save);
    settle(&mut app);
    assert!(paint(&mut app, 100, 30).contains("Replace will add a UTF-8 BOM"));
    assert_eq!(std::fs::read_to_string(path).unwrap(), "SELECT 1;");
    let copy = dir.path().join("copy.sql");
    app.act(Dismiss);
    app.active().save(copy.clone(), None);
    settle(&mut app);
    assert_eq!(
        std::fs::read_to_string(copy).unwrap(),
        "\u{feff}SELECT 1; -- changed"
    );
}

#[test]
fn new_query_uses_the_connection_or_highlighted_tab_according_to_focus() {
    for pane in ['1', '3'] {
        let mut app = App::new();
        let initial = app.tab().target;
        key(&mut app, Char('1'));
        key(&mut app, Down);
        let selected = app.target;
        assert_ne!(selected, initial);
        assert_eq!(app.tab().target, initial);
        key(&mut app, Char(pane));
        let count = app.tabs.len();
        key(&mut app, Char('n'));
        assert_eq!(app.tabs.len(), count + 1);
        assert_eq!(
            app.tab().target,
            if pane == '1' { selected } else { initial }
        );
    }
}

#[test]
fn clipped_file_names_follow_resize_switch_rename_and_save_as() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = query_fixture("DEV");
    for (region, sql) in [("north", "SELECT 1;"), ("south", "SELECT 2;")] {
        let path = dir
            .path()
            .join(format!("monthly_reconciliation_{region}.sql"));
        std::fs::write(&path, sql).unwrap();
        app.open(path);
        settle(&mut app);
    }
    let narrow = paint(&mut app, 100, 32);
    assert!(narrow.contains("monthly_re…north.sql"));
    assert!(narrow.contains("● monthly_re…south.sql"));
    click(&mut app, Switch(1));
    assert_eq!(app.tab().editor.text(), "SELECT 1;");
    let wide = paint(&mut app, 160, 40);
    assert!(wide.contains("● monthly_reconciliation_north.sql"));
    assert!(wide.contains("monthly_reconciliation_south.sql"));
    app.focus(Pane::Queries);
    key(&mut app, Down);
    key(&mut app, Enter);
    assert_eq!(app.tab().editor.text(), "SELECT 2;");
    app.focus(Pane::Queries);
    key(&mut app, Char('r'));
    app.input(Event::Paste("Summary".into()));
    key(&mut app, Enter);
    assert!(paint(&mut app, 100, 32).contains("● Summary"));
    key(&mut app, Char('r'));
    key(&mut app, Enter);
    assert!(paint(&mut app, 100, 32).contains("● monthly_re…south.sql"));
    ctrl(&mut app, 'g');
    let copy = dir.path().join("monthly_reconciliation_east.sql");
    app.input(Event::Paste(copy.to_string_lossy().into()));
    key(&mut app, Enter);
    settle(&mut app);
    let screen = paint(&mut app, 100, 32);
    assert!(screen.contains("east.sql") && !screen.contains("south.sql"));
    assert_eq!(std::fs::read_to_string(copy).unwrap(), "SELECT 2;");
}

#[test]
fn clipped_file_names_preserve_unicode_badges_and_disambiguate_shared_ends() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = query_fixture("PROD");
    for region in ["west", "east"] {
        let path = dir
            .path()
            .join(format!("monthly_reconciliation_{region}_report.sql"));
        std::fs::write(&path, "SELECT 1;").unwrap();
        app.open(path);
        settle(&mut app);
    }
    let narrow = paint(&mut app, 100, 32);
    assert!(narrow.contains("#2 ") && narrow.contains("#3 "));
    let path = dir.path().join("monthly_reconciliation_東e\u{301}.sql");
    std::fs::write(&path, "SELECT 3;").unwrap();
    app.open(path);
    settle(&mut app);
    app.active().editor.insert("-- draft\n");
    app.active().query.transaction = true;
    app.focus(Pane::Queries);
    let compact = paint(&mut app, 80, 24);
    assert!(compact.contains("●TX ") && compact.contains("e\u{301}.sql * PROD"));
}
