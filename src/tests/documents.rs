use super::*;
use crate::{closing::Cmd as X, files::picker::Cmd as C, recovery::Cmd as R};
use std::fs;

fn reopen(app: &mut App, path: &std::path::Path) {
    ctrl(app, 'o');
    app.input(Event::Paste(path.display().to_string()));
    key(app, Enter);
    settle(app);
}

#[test]
fn reopening_a_changed_file_refreshes_the_editor_in_the_existing_session() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("report.sql");
    fs::write(&path, "SELECT 1;").unwrap();
    let mut app = query_fixture("DEV");
    reopen(&mut app, &path);
    let id = app.tab().id;
    let doc = app.tab().editor.document_id;
    app.active().editor.jump_to_location(1, 4);
    app.active().query.transaction = true;
    app.active().alias = Some("Report".into());
    app.active().pinned = true;
    reopen(&mut app, &path);
    assert_eq!(app.tab().editor.document_id, doc);
    fs::write(&path, "\u{feff}SELECT 2;\r\n").unwrap();
    app.act(Switch(0));
    reopen(&mut app, &path);
    assert_eq!(app.tabs.len(), 2);
    assert_eq!(app.tab().id, id);
    assert_ne!(app.tab().editor.document_id, doc);
    assert!(app.tab().pinned && app.tab().query.transaction);
    assert_eq!(app.tab().alias.as_deref(), Some("Report"));
    assert_eq!(app.tab().editor.caret().col, 3);
    assert_eq!(app.tab().editor.file_text(), "SELECT 2;\r\n");
    assert!(app.tab().editor.catalog.is_some());
    assert!(!app.tab().editor.dirty() && app.history.is_empty());
    app.active().editor.insert("X");
    ctrl(&mut app, 's');
    settle(&mut app);
    assert_eq!(fs::read_to_string(path).unwrap(), "\u{feff}SELXECT 2;\r\n");
}

#[test]
fn reopening_a_dirty_file_preserves_the_original_for_conflict_review() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("report.sql");
    let mut app = editing_file(&path);
    app.select_target(app.tab().target);
    let doc = app.tab().editor.document_id;
    fs::write(&path, "SELECT 2;").unwrap();
    reopen(&mut app, &path);
    assert_eq!(app.tab().editor.document_id, doc);
    assert_eq!(app.tab().editor.file_text(), "SELECT 1;");
    assert!(app.tab().editor.dirty() && app.notice.contains("Ctrl+S"));
    ctrl(&mut app, 's');
    settle(&mut app);
    assert!(matches!(app.dialog, Some(Dialog::Conflict(_))));
    assert_eq!(fs::read_to_string(path).unwrap(), "SELECT 2;");
}

#[test]
fn a_late_open_cannot_revert_an_intervening_save() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("input.sql");
    let mut app = editing_file(&path);
    let started = Instant::now();
    let old = crate::files::load(path.clone()).unwrap();
    ctrl(&mut app, 's');
    settle(&mut app);
    app.activate_file(app.tab().target, old, started);
    assert_eq!(app.tab().editor.file_text(), "SELECT 1;");
    assert!(!app.tab().editor.dirty());
    assert!(app.notice.contains("Reopen"));
}

#[test]
fn picker_batch_pin_preview_and_stale_directory_response() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().canonicalize().unwrap();
    fs::write(path.join("one.sql"), "SELECT 1;").unwrap();
    fs::write(path.join("two.sql"), "SELECT 2;").unwrap();
    let mut a = App::new();
    let count = a.tabs.len();
    a.act(Open);
    a.input(Event::Paste(format!("{}/", path.display())));
    key(&mut a, Enter);
    settle(&mut a);
    key(&mut a, Down);
    settle(&mut a);
    let screen = paint(&mut a, 80, 24);
    assert!(
        screen.contains("UTF-8") && screen.contains("SELECT 1;"),
        "{screen}"
    );
    click(&mut a, C::Pin);
    key(&mut a, F(8));
    key(&mut a, Down);
    key(&mut a, F(8));
    key(&mut a, Enter);
    settle(&mut a);
    assert_eq!(a.tabs.len(), count + 2);
    assert_eq!(a.tab().editor.text(), "SELECT 2;");
    a.act(QuickOpen);
    settle(&mut a);
    assert!(paint(&mut a, 80, 24).contains("★"));
    key(&mut a, Esc);
    assert!(a.history.is_empty());
}

#[test]
fn batch_open_fills_a_missing_tab_and_refreshes_an_existing_file() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().canonicalize().unwrap();
    let mut app = query_fixture("DEV");
    let first = folder.join("one.sql");
    let second = folder.join("two.sql");
    app.active().missing_file = Some(first.clone());
    fs::write(&second, "old").unwrap();
    reopen(&mut app, &second);
    fs::write(&first, "SELECT 1;").unwrap();
    fs::write(&second, "SELECT 2;").unwrap();
    app.act(Open);
    settle(&mut app);
    for _ in 0..2 {
        key(&mut app, Down);
        key(&mut app, F(8));
    }
    key(&mut app, Enter);
    settle(&mut app);
    assert_eq!(app.tabs.len(), 2);
    assert!(app.tabs[0].missing_file.is_none());
    assert_eq!(app.tabs[0].editor.text(), "SELECT 1;");
    assert_eq!(app.tab().editor.text(), "SELECT 2;");
}

fn save_conflict(dir: &std::path::Path) -> App {
    conflict_with_sql(dir, "SELECT 3;")
}

fn conflict_with_sql(dir: &std::path::Path, sql: &str) -> App {
    fs::write(dir.join("draft.sql"), "external").unwrap();
    let mut a = App::new();
    a.act(New);
    a.active().editor.insert(sql);
    a.act(SaveAs);
    a.input(Event::Paste(dir.join("draft").display().to_string()));
    key(&mut a, Enter);
    settle(&mut a);
    a
}

#[test]
fn file_conflict_requires_an_explicit_save_choice() {
    use crossterm::event::KeyEventKind::Repeat;

    let dir = tempfile::tempdir().unwrap();
    let mut a = save_conflict(dir.path());
    assert!(paint(&mut a, 120, 34).contains("draft-2.sql"));
    for k in [
        KeyEvent::new(Char('n'), Mods::CONTROL),
        KeyEvent::new(Char('n'), Mods::ALT),
        KeyEvent::new(Char('n'), Mods::SHIFT),
        KeyEvent::new(Char('g'), Mods::NONE),
        KeyEvent::new(Char('g'), Mods::ALT | Mods::CONTROL),
        KeyEvent::new(Char('y'), Mods::CONTROL),
        KeyEvent::new_with_kind(Char('n'), Mods::NONE, Repeat),
        KeyEvent::new_with_kind(Char('g'), Mods::CONTROL, Repeat),
        KeyEvent::new_with_kind(Char('y'), Mods::NONE, Repeat),
    ] {
        a.input(Event::Key(k));
        settle(&mut a);
        assert!(matches!(a.dialog, Some(Dialog::Conflict(_))), "{k:?}");
        assert!(!dir.path().join("draft-2.sql").exists());
        assert_eq!(
            fs::read_to_string(dir.path().join("draft.sql")).unwrap(),
            "external"
        );
        assert_eq!(a.tab().editor.text(), "SELECT 3;");
    }
    ctrl(&mut a, 'g');
    assert!(matches!(a.dialog, Some(Dialog::Path((true, _)))));
}

#[test]
fn collision_requires_paint_and_rechecks_disk_before_overwrite() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("draft.sql");
    let mut a = save_conflict(dir.path());
    key(&mut a, Char('y'));
    settle(&mut a);
    assert_eq!(fs::read_to_string(&path).unwrap(), "external");
    let screen = paint(&mut a, 80, 24);
    assert!(
        screen.contains("external")
            && screen.contains("SELECT 3;")
            && screen.contains("draft-2.sql"),
        "{screen}"
    );
    fs::write(&path, "new edit").unwrap();
    key(&mut a, Char('y'));
    settle(&mut a);
    assert_eq!(fs::read_to_string(&path).unwrap(), "new edit");
    assert!(paint(&mut a, 80, 24).contains("new edit"));
    key(&mut a, Char('n'));
    settle(&mut a);
    assert_eq!(
        fs::read_to_string(path.with_file_name("draft-2.sql")).unwrap(),
        "SELECT 3;"
    );
    assert!(a.history.is_empty());
}

#[test]
fn waiting_close_finishes_on_demo_cancellation_without_a_tick() {
    for quit in [false, true] {
        for mouse in [false, true] {
            let mut app = App::new();
            app.act(Switch(2));
            app.act(Run);
            let id = app.tab().id;
            if quit {
                key(&mut app, Char('q'));
            } else {
                ctrl(&mut app, 'w');
            }
            key(&mut app, Char('w'));
            assert!(paint(&mut app, 120, 34).contains("W Stop waiting"));
            if mouse {
                click(&mut app, Cancel);
            } else {
                key(&mut app, F(6));
            }
            assert!(app.dialog.is_none() && !app.closing.waiting);
            assert_eq!(app.quit, quit);
            assert_eq!(app.tabs.iter().any(|t| t.id == id), quit);
            assert_eq!(app.history.front().unwrap().outcome, "Cancelled · Partial");
        }
    }
}

#[test]
fn cancelling_demo_respects_stop_waiting_and_unresolved_choices() {
    for stop_waiting in [false, true] {
        let mut app = App::new();
        app.act(Switch(2));
        if !stop_waiting {
            app.active().editor.insert("-- draft\n");
        }
        app.act(Run);
        app.act(Quit);
        key(&mut app, Char('w'));
        if stop_waiting {
            key(&mut app, Char('w'));
        }
        key(&mut app, F(6));
        assert!(matches!(app.dialog, Some(Dialog::Discard(true))));
        assert!(!app.quit && !app.closing.waiting && !app.tab().query_running());
        if !stop_waiting {
            assert!(app.tab().editor.dirty());
            assert!(app.closing.message.contains("Choose Save"));
        }
        key(&mut app, Esc);
        assert!(!app.quit && app.dialog.is_none());
    }
}

#[test]
fn waiting_exit_only_finishes_after_the_last_demo_job_is_cancelled() {
    let mut app = App::new();
    for i in [0, 2] {
        app.act(Switch(i));
        app.execute_demo("SELECT * FROM dbo.Wide;".into());
    }
    app.act(Quit);
    key(&mut app, Char('w'));
    key(&mut app, F(6));
    assert!(app.closing.waiting && !app.quit);
    assert!(!app.tabs[0].query_running() && app.tabs[2].query_running());
    key(&mut app, Down);
    key(&mut app, Down);
    key(&mut app, F(6));
    assert!(app.quit && !app.closing.waiting);
}

#[test]
fn cancel_exit_keeps_edits_jobs_and_transactions_then_wait_rechecks() {
    let mut a = query_fixture("PROD");
    a.active().editor.insert("SELECT 1;");
    a.active().query.transaction = true;
    a.act(New);
    let (tx, rx) = std::sync::mpsc::channel();
    a.active().job = Some(rx);
    a.act(Quit);
    let screen = paint(&mut a, 80, 24);
    assert!(
        screen.contains("Open transaction") && screen.contains("Wait and exit"),
        "{screen}"
    );
    key(&mut a, Char('w'));
    key(&mut a, Esc);
    assert!(!a.quit && a.dialog.is_none() && a.tab().job.is_some());
    assert!(a.tabs[0].query.transaction && a.tabs[0].editor.dirty());
    a.act(Quit);
    a.act(X::Wait);
    drop(tx);
    a.tick();
    a.act(Confirm);
    assert!(!a.quit && a.tabs.len() == 2);
    key(&mut a, F(12));
    assert!(matches!(a.dialog, Some(Dialog::Transactions(_))));
    assert_eq!(a.current, 0);
}

#[test]
fn closing_rechecks_a_kept_draft_deleted_in_another_window() {
    for action in [Action::from(X::Finish), Confirm] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("recovery");
        let mut a = query_fixture("DEV");
        let id = a.sources[0].profile.id.clone();
        let load = || crate::recovery::Store::load(root.clone(), [id.clone()].into()).unwrap();
        a.recovery.store = load();
        a.active().editor.insert("SELECT 7807;");
        let tab = a.tab().id;
        a.begin_close(false, vec![0]);
        a.act(X::Keep);
        settle(&mut a);
        assert!(a.keeping(a.tab()));

        let mut b = query_fixture("DEV");
        b.sources[0].profile.id.clone_from(&id);
        b.recovery.store = load();
        b.review_recovery();
        b.act(R::Delete);
        assert!(paint(&mut b, 80, 24).contains("Confirm deletion"));
        b.act(R::Delete);
        settle(&mut b);
        assert!(load().copies.is_empty());

        a.act(action);
        assert!(a.closing.waiting && a.recovery.job.is_some());
        settle(&mut a);
        assert!(!a.keeping(a.tab()) && !a.closing.waiting);
        assert_eq!(a.tab().id, tab);
        assert_eq!(a.tab().editor.file_text(), "SELECT 7807;");
        assert!(paint(&mut a, 80, 24).contains("Draft unavailable"));
        a.act(Dismiss);
        a.review_recovery();
        settle(&mut a);
        assert!(paint(&mut a, 80, 24).contains("No pending drafts or missing files."));
        a.act(Dismiss);

        a.begin_close(false, vec![0]);
        a.act(X::Keep);
        settle(&mut a);
        a.act(action);
        settle(&mut a);
        assert_ne!(a.tab().id, tab);
        assert_eq!(load().copies[0].1.sql, "SELECT 7807;");
    }
}

#[test]
fn cancelling_a_kept_draft_check_does_not_authorize_later_exit() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = query_fixture("DEV");
    let id = a.sources[0].profile.id.clone();
    a.recovery.store =
        crate::recovery::Store::load(dir.path().join("recovery"), [id].into()).unwrap();
    a.active().editor.insert("SELECT 43;");
    a.begin_close(true, vec![0]);
    a.act(X::Keep);
    settle(&mut a);
    let path = a.recovery.store.copies[0].0.clone();
    a.act(X::Finish);
    a.act(Dismiss);
    settle(&mut a);
    assert!(!a.quit && a.dialog.is_none());
    let data = fs::read_to_string(&path).unwrap().replace("43;", "44;");
    fs::write(&path, data).unwrap();
    a.begin_close(true, vec![0]);
    a.act(X::Finish);
    settle(&mut a);
    assert!(!a.quit && !a.keeping(a.tab()) && a.tab().editor.dirty());
    assert!(a.closing.message.contains("Draft unavailable"));
    a.act(X::Discard);
    a.act(X::Finish);
    assert!(a.quit);
}

#[test]
fn recovery_keeps_disk_and_draft_separate_and_skips_another_live_session() {
    use crate::recovery::Store;
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("recovery");
    let file = dir.path().join("test.sql");
    fs::write(&file, "SELECT 1;").unwrap();
    let mut a = query_fixture("DEV");
    let id = a.sources[0].profile.id.clone();
    let load = || Store::load(root.clone(), [id.clone()].into()).unwrap();
    a.recovery.store = load();
    a.open(file.clone());
    settle(&mut a);
    a.active().editor.insert("-- draft\r\n");
    a.recovery_tick(Instant::now() + Duration::from_secs(31));
    assert!(!root.exists());
    a.act(RestoreWorkspace);
    a.act(R::Toggle);
    settle(&mut a);
    key(&mut a, Esc);
    a.recovery_tick(Instant::now() + Duration::from_secs(31));
    settle(&mut a);
    assert!(load().copies.is_empty());
    assert_eq!(root.metadata().unwrap().permissions().mode() & 0o077, 0);
    drop(a.recovery.store);
    a.recovery.store = load();
    assert_eq!(a.recovery.store.copies.len(), 1);
    fs::write(&file, "SELECT 2;").unwrap();
    a.act(RestoreWorkspace);
    settle(&mut a);
    assert!(paint(&mut a, 80, 24).contains("B Open both"));
    click(&mut a, R::Both);
    assert_eq!(a.tabs[a.current - 1].editor.text(), "SELECT 2;");
    assert!(a.tab().file.is_none() && a.tab().editor.dirty());
    assert_eq!(a.tab().editor.file_text(), "-- draft\r\nSELECT 1;");
    assert!(a.tab().query.session.is_none() && !a.tab().query.transaction && a.history.is_empty());
    assert_eq!(fs::read_to_string(file).unwrap(), "SELECT 2;");
    a.act(RestoreWorkspace);
    a.act(R::Delete);
    a.act(R::Delete);
    assert!(paint(&mut a, 80, 24).contains("Confirm deletion"));
    a.act(R::Delete);
    settle(&mut a);
    assert!(load().copies.is_empty());
}

fn editing_file(path: &std::path::Path) -> App {
    fs::write(path, "\u{feff}SELECT 0;\r\n").unwrap();
    let mut app = App::new();
    app.tabs[0] = app.file_tab(0, crate::files::load(path.to_owned()).unwrap());
    app.act(Editor);
    ctrl(&mut app, 'a');
    app.input(Event::Paste("SELECT 1;".into()));
    app
}

#[test]
fn rapid_saves_keep_the_last_requested_text_not_later_edits() {
    for action in [Save, SaveAll] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("input.sql");
        let mut app = editing_file(&path);
        ctrl(&mut app, 's');
        key(&mut app, Char('2'));
        ctrl(&mut app, 's');
        key(&mut app, Char('3'));
        app.act(action);
        key(&mut app, Char('4'));
        settle(&mut app);
        assert_eq!(fs::read_to_string(path).unwrap(), "\u{feff}SELECT 1;23");
        assert_eq!(app.tab().editor.text(), "SELECT 1;234");
        assert!(app.tab().editor.dirty());
        assert!(app.notice.contains("unsaved"), "{}", app.notice);
    }
}

#[test]
fn queued_save_rechecks_the_first_write_and_stops_on_conflict() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("input.sql");
    let mut app = editing_file(&path);
    ctrl(&mut app, 's');
    // Hold the first completion until another writer has changed the file.
    let (tx, rx) = std::sync::mpsc::channel();
    let first = app.active().saving.replace(rx).unwrap();
    key(&mut app, Char('2'));
    ctrl(&mut app, 's');
    app.tick();
    assert!(app.tab().busy());
    let result = first.recv().unwrap().unwrap();
    fs::write(&path, "external").unwrap();
    tx.send(Ok(result)).unwrap();
    settle(&mut app);
    assert!(matches!(app.dialog, Some(Dialog::Conflict(_))));
    assert_eq!(fs::read_to_string(path).unwrap(), "external");
    assert_eq!(app.tab().editor.text(), "SELECT 1;2");
    assert!(app.tab().editor.dirty());
}

#[test]
fn failed_first_save_drops_the_queued_write_before_retry() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("input.sql");
    let mut app = editing_file(&path);
    fs::write(&path, "external").unwrap();
    ctrl(&mut app, 's');
    key(&mut app, Char('2'));
    ctrl(&mut app, 's');
    settle(&mut app);
    assert!(matches!(app.dialog, Some(Dialog::Conflict(_))));
    assert_eq!(fs::read_to_string(&path).unwrap(), "external");
    key(&mut app, Esc);
    key(&mut app, Char('3'));
    let copy = dir.path().join("retry.sql");
    ctrl(&mut app, 'g');
    app.input(Event::Paste(copy.display().to_string()));
    key(&mut app, Enter);
    settle(&mut app);
    assert_eq!(fs::read_to_string(copy).unwrap(), "\u{feff}SELECT 1;23");
    assert_eq!(fs::read_to_string(path).unwrap(), "external");
}

#[test]
fn save_all_includes_undo_during_a_pending_write_even_after_switching_tabs() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("input.sql");
    let mut app = editing_file(&path);
    ctrl(&mut app, 's');
    ctrl(&mut app, 'z');
    assert!(!app.tab().editor.dirty());
    app.act(New);
    app.act(SaveAll);
    settle(&mut app);
    assert_eq!(fs::read_to_string(path).unwrap(), "\u{feff}SELECT 0;\r\n");
    assert!(!app.tabs[0].editor.dirty());
    assert!(app.tab().file.is_none());
}

#[test]
fn save_as_during_a_write_keeps_the_picker_and_the_original_job() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("input.sql");
    let copy = dir.path().join("copy.sql");
    let mut app = editing_file(&path);
    ctrl(&mut app, 's');
    key(&mut app, Char('2'));
    ctrl(&mut app, 'g');
    assert!(matches!(app.dialog, Some(Dialog::Path((true, _)))));
    app.input(Event::Paste(copy.display().to_string()));
    key(&mut app, Enter);
    assert!(matches!(app.dialog, Some(Dialog::Path((true, _)))));
    settle(&mut app);
    assert!(!copy.exists());
    assert_eq!(fs::read_to_string(&path).unwrap(), "\u{feff}SELECT 1;");
    key(&mut app, Enter);
    settle(&mut app);
    assert_eq!(fs::read_to_string(copy).unwrap(), "\u{feff}SELECT 1;2");
    assert!(!app.tab().editor.dirty());
}

#[test]
fn save_all_and_wait_for_exit_never_close_a_new_revision() {
    let mut a = query_fixture("DEV");
    let dir = tempfile::tempdir().unwrap();
    a.tabs.clear();
    for i in 0..2 {
        let file = dir.path().join(format!("{i}.sql"));
        fs::write(&file, "SELECT 1;").unwrap();
        let mut t = a.file_tab(0, crate::files::load(file).unwrap());
        t.editor.insert("-- saved\n");
        a.tabs.push(t);
    }
    a.act(Quit);
    a.act(SaveAll);
    a.act(X::Wait);
    a.tabs[1].editor.insert("-- late\n");
    settle(&mut a);
    assert!(!a.quit && a.tabs[1].editor.dirty());
    assert_eq!(
        fs::read_to_string(dir.path().join("1.sql")).unwrap(),
        "-- saved\nSELECT 1;"
    );
}

#[test]
fn clicking_above_the_last_visible_tab_does_not_scroll_before_mouse_up() {
    let mut a = App::new();
    for _ in 0..10 {
        a.act(New);
    }
    a.focus(Pane::Queries);
    let i = a.current - 1;
    paint(&mut a, 120, 34);
    let hit = find(&a, Switch(i));
    mouse(&mut a, Mouse::Down(L), hit.x, hit.y);
    paint(&mut a, 120, 34);
    mouse(&mut a, Mouse::Up(L), hit.x, hit.y);
    assert_eq!(a.current, i);
}

#[test]
fn failed_save_cancels_wait_and_does_not_reuse_an_old_discard_choice() {
    let mut a = query_fixture("DEV");
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("query.sql");
    fs::write(&file, "SELECT 1;").unwrap();
    a.tabs[0] = a.file_tab(0, crate::files::load(file.clone()).unwrap());
    a.active().editor.insert("-- draft\n");
    fs::write(&file, "SELECT 2;").unwrap();
    a.act(Quit);
    a.act(X::Discard);
    a.act(SaveAll);
    a.act(X::Wait);
    settle(&mut a);
    a.act(X::Finish);
    assert!(!a.quit && !a.closing.waiting && a.tab().editor.dirty());
    assert!(paint(&mut a, 80, 24).contains("Save failed"));
    assert_eq!(fs::read_to_string(file).unwrap(), "SELECT 2;");
}

#[test]
fn save_all_prompts_in_order_and_escape_cancels_the_remaining_paths() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = query_fixture("DEV");
    for sql in ["SELECT 1;", "SELECT 2;", "SELECT 3;"] {
        a.act(New);
        a.active().editor.insert(sql);
    }
    a.input(Event::Key(KeyEvent::new(
        Char('S'),
        Mods::CONTROL | Mods::SHIFT,
    )));
    for i in [1, 2] {
        assert!(paint(&mut a, 80, 24).contains("Save SQL as"));
        assert_eq!(a.current, i);
        a.input(Event::Paste(
            dir.path().join(i.to_string()).display().to_string(),
        ));
        key(&mut a, Enter);
    }
    assert_eq!(a.current, 3);
    key(&mut a, Esc);
    settle(&mut a);
    assert!(a.dialog.is_none() && a.tab().editor.dirty());
    for i in [1, 2] {
        assert_eq!(
            fs::read_to_string(dir.path().join(format!("{i}.sql"))).unwrap(),
            format!("SELECT {i};")
        );
    }
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
}

#[test]
fn save_all_keeps_failed_path_for_correction_after_a_later_success() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().canonicalize().unwrap();
    let failed = folder.join("missing/first.sql");
    let other = folder.join("second.sql");
    let mut app = query_fixture("DEV");
    app.active().editor.insert("SELECT 1;");
    app.act(New);
    app.active().editor.insert("SELECT 2;");
    app.act(SaveAll);
    for path in [&failed, &other] {
        app.input(Event::Paste(path.display().to_string()));
        key(&mut app, Enter);
        settle(&mut app);
    }
    assert_eq!(fs::read_to_string(other).unwrap(), "SELECT 2;");
    assert!(app.tabs[0].editor.dirty() && app.tabs[0].file.is_none());
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("Save failed · Ctrl+S on tab 1"), "{screen}");
    assert!(app.notice.contains("not found"), "{}", app.notice);

    app.act(Switch(0));
    ctrl(&mut app, 's');
    settle(&mut app);
    assert!(
        matches!(&app.dialog, Some(Dialog::Path((true, p))) if p.value == failed.to_str().unwrap())
    );
    ctrl(&mut app, 'u');
    let retry = folder.join("first.sql");
    app.input(Event::Paste(retry.display().to_string()));
    key(&mut app, Enter);
    settle(&mut app);
    assert_eq!(fs::read_to_string(retry).unwrap(), "SELECT 1;");
    assert!(
        app.tabs
            .iter()
            .all(|t| !t.editor.dirty() && t.save_error.is_none())
    );
    assert_eq!(app.notice, "Saved first.sql");
}

#[test]
fn failed_save_as_on_a_named_tab_does_not_redirect_save_or_suggest_it_as_a_retry() {
    let dir = tempfile::tempdir().unwrap();
    let original = dir.path().join("original.sql");
    let copy = dir.path().join("missing/copy.sql");
    let mut app = editing_file(&original);
    app.act(SaveAs);
    app.input(Event::Paste(copy.display().to_string()));
    key(&mut app, Enter);
    settle(&mut app);
    assert!(app.notice.contains("not found") && !app.notice.contains("Ctrl+S"));
    assert!(app.tab().editor.dirty());
    assert_eq!(
        fs::read_to_string(&original).unwrap(),
        "\u{feff}SELECT 0;\r\n"
    );

    fs::create_dir(copy.parent().unwrap()).unwrap();
    ctrl(&mut app, 's');
    settle(&mut app);
    assert_eq!(fs::read_to_string(original).unwrap(), "\u{feff}SELECT 1;");
    assert!(!copy.exists() && !app.tab().editor.dirty());
}

#[test]
fn save_all_reports_named_write_errors_and_conflicts_until_each_is_resolved() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().canonicalize().unwrap();
    let mut app = query_fixture("DEV");
    app.tabs.clear();
    for name in ["first.sql", "second.sql", "third.sql"] {
        let path = folder.join(name);
        fs::write(&path, "SELECT 1;").unwrap();
        let mut tab = app.file_tab(0, crate::files::load(path).unwrap());
        tab.editor.insert("-- edit\n");
        app.tabs.push(tab);
    }
    let first = folder.join("first.sql");
    let second = folder.join("second.sql");
    fs::write(&first, [0xff]).unwrap();
    fs::write(&second, "external").unwrap();
    app.act(Switch(2));
    app.act(SaveAll);
    settle(&mut app);
    let screen = paint(&mut app, 80, 24);
    assert!(
        screen.contains("Save failed · Ctrl+S on tabs 1, 2"),
        "{screen}"
    );
    assert_eq!(fs::read(&first).unwrap(), [0xff]);
    assert_eq!(
        fs::read_to_string(folder.join("third.sql")).unwrap(),
        "-- edit\nSELECT 1;"
    );

    fs::write(&first, "SELECT 1;").unwrap();
    app.act(Switch(0));
    ctrl(&mut app, 's');
    settle(&mut app);
    assert_eq!(fs::read_to_string(first).unwrap(), "-- edit\nSELECT 1;");
    assert!(app.notice.starts_with("Save conflict · Ctrl+S on tab 2"));
    app.act(Switch(1));
    ctrl(&mut app, 's');
    settle(&mut app);
    assert!(matches!(&app.dialog, Some(Dialog::Conflict(c)) if c.path == second));
    assert_eq!(fs::read_to_string(second).unwrap(), "external");
}

#[test]
fn save_all_keeps_earlier_conflicts_available_after_a_successful_save() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().canonicalize().unwrap();
    let path = folder.join("draft.sql");
    fs::write(&path, "external").unwrap();
    let mut app = query_fixture("DEV");
    app.active().editor.insert("SELECT 1;");
    app.act(New);
    app.active().editor.insert("SELECT 2;");
    app.act(SaveAll);
    for (i, name) in ["draft", "new"].into_iter().enumerate() {
        assert_eq!(app.current, i);
        app.input(Event::Paste(folder.join(name).display().to_string()));
        key(&mut app, Enter);
        settle(&mut app);
    }
    assert!(app.dialog.is_none() && app.tabs[0].editor.dirty());
    assert_eq!(
        fs::read_to_string(folder.join("new.sql")).unwrap(),
        "SELECT 2;"
    );
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("Ctrl+S on tab 1"), "{screen}");
    app.act(Switch(0));
    ctrl(&mut app, 's');
    settle(&mut app);
    assert!(matches!(&app.dialog, Some(Dialog::Conflict(c)) if c.path == path));
    assert!(paint(&mut app, 80, 24).contains("draft-2.sql"));
    key(&mut app, Char('n'));
    settle(&mut app);
    assert_eq!(fs::read_to_string(path).unwrap(), "external");
    assert_eq!(
        fs::read_to_string(folder.join("draft-2.sql")).unwrap(),
        "SELECT 1;"
    );
    assert!(app.tabs.iter().all(|t| !t.editor.dirty()));
}

#[test]
fn save_all_keeps_a_named_tabs_conflict_until_review() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().canonicalize().unwrap();
    let path = folder.join("report.sql");
    let other = folder.join("other.sql");
    let mut app = editing_file(&path);
    fs::write(&path, "external").unwrap();
    app.act(New);
    app.active().editor.insert("SELECT 2;");
    app.act(SaveAll);
    settle(&mut app);
    app.input(Event::Paste(other.display().to_string()));
    key(&mut app, Enter);
    settle(&mut app);
    assert!(app.notice.contains("Ctrl+S on tab 1"));
    app.active().editor.insert("-- newer");
    ctrl(&mut app, 's');
    settle(&mut app);
    assert!(app.notice.contains("Ctrl+S on tab 1"));
    fs::write(&path, "external again").unwrap();
    app.act(Switch(0));
    ctrl(&mut app, 's');
    settle(&mut app);
    assert!(matches!(&app.dialog, Some(Dialog::Conflict(c)) if c.path == path));
    let review = paint(&mut app, 80, 24);
    assert!(
        review.contains("external again") && review.contains("SELECT 1;"),
        "{review}"
    );
    key(&mut app, Esc);
    assert!(app.tab().editor.dirty());
    assert_eq!(app.tab().editor.file_text(), "SELECT 1;");
    assert_eq!(fs::read_to_string(path).unwrap(), "external again");
}

#[test]
fn locate_retry_and_skip_handle_missing_files_without_running_sql() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = query_fixture("DEV");
    let path = dir.path().join("moved.sql");
    fs::write(&path, "SELECT 91;").unwrap();
    for cmd in [R::Locate, R::Retry, R::Skip] {
        a.act(New);
        a.active().missing_file = Some(if cmd == R::Retry {
            path.clone()
        } else {
            dir.path().join("missing.sql")
        });
        a.act(RestoreWorkspace);
        assert!(paint(&mut a, 80, 24).contains("Locate file"));
        a.act(cmd);
        if cmd == R::Locate {
            a.input(Event::Paste(path.display().to_string()));
            key(&mut a, Enter);
        }
        settle(&mut a);
        assert!(
            a.tab().missing_file.is_none(),
            "{cmd:?} · {} · {}",
            a.editing,
            a.notice
        );
        assert_eq!(
            a.tab().editor.text(),
            if cmd == R::Skip { "" } else { "SELECT 91;" }
        );
        assert!(a.history.is_empty() && a.tab().query.session.is_none());
    }
}

#[test]
fn recovery_expires_only_recognized_private_drafts() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("recovery");
    let mut a = query_fixture("DEV");
    let id = a.sources[0].profile.id.clone();
    let load = || crate::recovery::Store::load(root.clone(), [id.clone()].into()).unwrap();
    a.recovery.store = load();
    a.active().editor.insert("SELECT 1;");
    a.keep_draft(0);
    settle(&mut a);
    let path = load().copies[0].0.clone();
    let other = path.with_file_name("other.json");
    fs::copy(&path, &other).unwrap();
    let old = std::time::SystemTime::now() - Duration::from_secs(8 * 86400);
    for f in [&path, &other] {
        fs::File::options()
            .write(true)
            .open(f)
            .unwrap()
            .set_modified(old)
            .unwrap();
    }
    assert!(load().copies.is_empty());
    assert!(other.exists() && !path.exists());
}

#[test]
fn recovery_choice_is_private_to_each_profile_and_can_be_changed() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("recovery");
    let mut a = query_fixture("DEV");
    a.sources.push(query_fixture("PROD").sources.remove(0));
    let first = a.place_key(0);
    let second = a.place_key(1);
    let load = || {
        crate::recovery::Store::load(root.clone(), [first.clone(), second.clone()].into()).unwrap()
    };
    a.recovery.store = load();
    let screen = paint(&mut a, 80, 24);
    assert!(screen.contains("Auto-copy SQL for fixture?"));
    assert!(screen.contains("Local plain text every 30s. Recent edits can be lost."));
    click(&mut a, RestoreWorkspace);
    assert!(paint(&mut a, 80, 24).contains("K Keep off"));
    key(&mut a, Esc);
    assert!(!root.exists());
    a.act(RestoreWorkspace);
    paint(&mut a, 80, 24);
    click(&mut a, R::KeepOff);
    settle(&mut a);
    key(&mut a, Esc);
    a.recovery.store = load();
    assert!(!paint(&mut a, 80, 24).contains("Auto-copy SQL for"));
    assert!(a.recovery.store.enabled.is_empty());
    assert!(a.recovery.store.needs_choice(&second));
    a.act(RestoreWorkspace);
    key(&mut a, Char('t'));
    settle(&mut a);
    a.recovery.store = load();
    assert!(a.recovery.store.enabled.contains(&first));
    assert!(!a.recovery.store.needs_choice(&first));
    assert!(a.recovery.store.needs_choice(&second));
    key(&mut a, Char('t'));
    settle(&mut a);
    let store = load();
    assert!(store.enabled.is_empty() && !store.needs_choice(&first));
}

#[test]
fn interrupted_workspace_warns_only_for_dirty_tabs_without_storing_their_sql() {
    use crate::restore::Workspace;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let file = dir.path().canonicalize().unwrap().join("saved.sql");
    fs::write(&file, "SELECT 12;").unwrap();
    let mut a = query_fixture("DEV");
    Workspace::load(path.clone(), &mut a).unwrap();
    a.act(New);
    a.active().editor.insert("draft one");
    a.tabs
        .push(a.file_tab(0, crate::files::load(file).unwrap()));
    a.tabs[2].editor.insert("draft two");
    let missing = dir.path().canonicalize().unwrap().join("gone.sql");
    fs::write(&missing, "SELECT 34;").unwrap();
    a.tabs
        .push(a.file_tab(0, crate::files::load(missing.clone()).unwrap()));
    a.tabs[3].editor.insert("draft three");
    fs::remove_file(missing).unwrap();
    a.workspace.as_ref().unwrap().save(&a).unwrap();
    let saved = fs::read_to_string(&path).unwrap();
    assert!(!saved.contains("draft") && !saved.contains("SELECT"));
    let mut b = query_fixture("DEV");
    b.sources = a.sources;
    Workspace::load(path, &mut b).unwrap();
    assert!(b.notice.contains("1 unavailable files"));
    b.review_recovery();
    let screen = paint(&mut b, 80, 24);
    assert!(!screen.contains("Previous tab 1"));
    assert!(screen.contains("Previous tab 2 · Untitled · empty editor"));
    assert!(screen.contains("Previous tab 3 · Saved version only · saved.sql"));
    assert!(screen.contains("Previous tab 4 · Missing · gone.sql"));
    assert!(screen.contains("No recovery copies available."));
    key(&mut b, Esc);
    settle(&mut b);
    assert!(b.tabs[1].editor.text().is_empty());
    assert_eq!(b.tabs[2].editor.text(), "SELECT 12;");
    assert!(b.tabs.iter().all(|t| !t.editor.dirty()));
}

#[test]
fn conflict_wraps_changed_sql_without_losing_wide_text_or_line_endings() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = save_conflict(dir.path());
    let prefix = format!(
        "UPDATE [Orders] SET [Note] = N'{}e\u{301}' WHERE Region = ",
        "北".repeat(60)
    );
    let Some(Dialog::Conflict(p)) = app.dialog.as_mut() else {
        panic!()
    };
    p.disk.as_mut().unwrap().original = format!("{prefix}'North';\r\n\tGO");
    app.active().editor = crate::editor::Editor::new(&format!("{prefix}'South';\nGO"));
    for (w, h) in [(80, 24), (120, 34)] {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| ui::draw(f, &mut app)).unwrap();
        let cells = &t.backend().buffer().content;
        let text: String = cells.iter().map(|c| c.symbol()).collect();
        for token in [
            "−    1", "+    1", "↳", "North", "South", "␍", "⇥GO", "e\u{301}",
        ] {
            assert!(text.contains(token), "{token} at {w}: {text}");
        }
        assert_eq!(text.matches('北').count(), 120);
        assert!(cells.iter().any(
            |c| c.symbol() == "S" && c.modifier.contains(ratatui::style::Modifier::UNDERLINED)
        ));
    }
}

#[test]
fn scrolling_a_wrapped_conflict_reveals_the_tail_and_requires_a_new_paint() {
    let dir = tempfile::tempdir().unwrap();
    let sql = format!("{} WHERE InvoiceId = 501;", "x".repeat(1200));
    let mut app = conflict_with_sql(dir.path(), &sql);
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("More changes") && !screen.contains("InvoiceId"));
    key(&mut app, PageDown);
    key(&mut app, Char('y'));
    assert!(matches!(app.dialog, Some(Dialog::Conflict(_))));
    assert_eq!(
        fs::read_to_string(dir.path().join("draft.sql")).unwrap(),
        "external"
    );
    for _ in 0..10 {
        key(&mut app, PageDown);
    }
    let screen = paint(&mut app, 80, 24);
    assert!(
        screen.contains("InvoiceId = 501;") && screen.contains("End of changes"),
        "{screen}"
    );
}
