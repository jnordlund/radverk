use super::*;
use crate::tests::{query_fixture, settle};

fn window(root: &Path, id: &str) -> App {
    let mut app = query_fixture("DEV");
    app.sources[0].profile.id = id.into();
    app.recovery.store = Store::load(root.into(), [id.to_owned()].into()).unwrap();
    app.recovery.due = Some(Instant::now() + INTERVAL);
    app
}

fn toggle(app: &mut App) {
    app.review_recovery();
    app.recover(Cmd::Toggle);
    settle(app);
    assert!(!app.recovery.failed);
    app.act(Action::Dismiss);
}

fn interval(app: &mut App) {
    app.recovery_tick(app.recovery.due.unwrap());
    settle(app);
}

#[test]
fn discard_retires_only_the_closed_tabs_before_hangup() {
    use crate::closing::Cmd as Close;

    for confirm in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("recovery");
        let id = Uuid::new_v4().to_string();
        let mut a = window(&root, &id);
        toggle(&mut a);
        a.active().editor.insert("SELECT 1;");
        a.keep_draft(0);
        settle(&mut a);
        a.active().editor.insert(" -- discarded");
        a.act(Action::New);
        a.active().editor.insert("SELECT 2;");
        interval(&mut a);
        assert_eq!(a.recovery.store.live.len(), 2);
        let discarded = a.recovery.store.live[&a.tabs[0].id].0.clone();
        if !confirm {
            // A due copy can be interrupted while refreshing preferences.
            a.recovery_tick(a.recovery.due.unwrap());
            assert!(a.recovery.preferences.is_some());
        }
        a.begin_close(false, vec![0]);
        if confirm {
            a.act(Action::Confirm);
        } else {
            a.act(Close::Discard);
            assert!(discarded.exists());
            a.act(Close::Finish);
        }
        assert!(a.recovery.job.is_some());
        assert_eq!(a.tabs.len(), 2);
        settle(&mut a);
        assert_eq!(a.tabs.len(), 1);
        if !confirm {
            assert!(a.recovery.timeout(Instant::now()).is_zero());
            interval(&mut a);
        }
        assert!(!discarded.exists());
        drop(a);
        let mut sql: Vec<_> = window(&root, &id)
            .recovery
            .store
            .copies
            .into_iter()
            .map(|(_, draft)| draft.sql)
            .collect();
        sql.sort();
        assert_eq!(sql, ["SELECT 1;", "SELECT 2;"]);
    }
}

#[test]
fn cancelling_discard_restores_auto_copy_before_the_next_interval() {
    let wait = crate::closing::Cmd::Wait.into();
    for cancel in [Action::Dismiss, wait] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("recovery");
        let id = Uuid::new_v4().to_string();
        let mut a = window(&root, &id);
        toggle(&mut a);
        a.active().editor.insert("SELECT 1;");
        interval(&mut a);
        a.active().editor.insert(" -- latest");
        let sql = a.tab().editor.file_text();
        a.begin_close(false, vec![0]);
        a.act(Action::Confirm);
        assert!(a.closing.preparing());
        a.act(cancel);
        settle(&mut a);
        assert!(!a.closing.waiting && a.tab().editor.dirty());
        drop(a);
        let copies = window(&root, &id).recovery.store.copies;
        assert_eq!(copies.len(), 1);
        assert_eq!(copies[0].1.sql, sql);
    }
}

#[test]
fn failed_discard_cleanup_leaves_the_tab_open_for_retry() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("recovery");
    let id = Uuid::new_v4().to_string();
    let mut a = window(&root, &id);
    toggle(&mut a);
    a.active().editor.insert("SELECT 17;");
    interval(&mut a);
    let file = a.recovery.store.live[&a.tab().id].0.clone();
    fs::remove_file(&file).unwrap();
    fs::create_dir(&file).unwrap();
    a.begin_close(false, vec![0]);
    a.act(Action::Confirm);
    settle(&mut a);
    assert!(matches!(a.dialog, Some(Dialog::Discard(false))));
    assert_eq!(a.tab().editor.file_text(), "SELECT 17;");
    assert_eq!(a.closing.message, ERROR);
    assert!(!a.closing.waiting);
    fs::remove_dir(&file).unwrap();
    a.act(Action::Confirm);
    settle(&mut a);
    assert!(a.dialog.is_none() && !a.tab().editor.dirty());
}

#[test]
fn undo_to_saved_text_wakes_cleanup_without_waiting_for_another_interval() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("recovery");
    let id = Uuid::new_v4().to_string();
    let mut a = window(&root, &id);
    toggle(&mut a);
    a.active().editor.insert("SELECT 42;");
    interval(&mut a);
    let file = a.recovery.store.live[&a.tab().id].0.clone();
    let due = a.recovery.due;
    a.act(Action::Undo);
    assert!(!a.tab().editor.dirty());
    settle(&mut a);
    assert_eq!(a.recovery.due, due);
    assert!(!file.exists());
}

#[test]
fn profile_changes_propagate_in_both_directions_and_leave_kept_drafts_alone() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("recovery");
    let id = Uuid::new_v4().to_string();
    let mut a = window(&root, &id);
    let mut b = window(&root, &id);
    a.active().editor.insert("SELECT 1;");
    a.keep_draft(0);
    settle(&mut a);
    let explicit = a.recovery.store.copies[0].0.clone();
    a.active().editor.insert(" -- more");
    interval(&mut a);
    assert!(a.recovery.store.live.is_empty());
    toggle(&mut b);
    interval(&mut a);
    assert!(a.recovery.store.enabled.contains(&id));
    let live = a.recovery.store.live[&a.tab().id].0.clone();
    assert!(live.exists());
    assert_eq!(window(&root, &id).recovery.store.copies.len(), 1);
    toggle(&mut b);
    a.active().editor.insert(" -- private");
    interval(&mut a);
    assert!(!a.recovery.store.enabled.contains(&id));
    assert!(!live.exists());
    drop(a);
    let c = window(&root, &id);
    let copies = &c.recovery.store.copies;
    assert_eq!(copies.len(), 1);
    assert_eq!(copies[0].0, explicit);
    assert_eq!(copies[0].1.sql, "SELECT 1;");
}

#[test]
fn opening_recovery_refreshes_choices_without_postponing_automatic_copies() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("recovery");
    let id = Uuid::new_v4().to_string();
    let mut a = window(&root, &id);
    let mut b = window(&root, &id);
    let due = a.recovery.due;
    for enabled in [true, false, true] {
        toggle(&mut b);
        a.review_recovery();
        settle(&mut a);
        assert_eq!(a.recovery.store.enabled.contains(&id), enabled);
        assert_eq!(a.recovery.due, due);
        a.act(Action::Dismiss);
    }
    a.active().editor.insert("SELECT 2;");
    interval(&mut a);
    assert!(a.recovery.store.live.contains_key(&a.tab().id));
}

#[test]
fn save_confirmation_waits_for_an_in_flight_copy_and_retires_it_before_hangup() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("recovery");
    let id = Uuid::new_v4().to_string();
    let mut a = window(&root, &id);
    toggle(&mut a);
    let file = dir.path().join("report.sql");
    fs::write(&file, "SELECT 1;").unwrap();
    a.open(file.clone());
    settle(&mut a);
    a.active().editor.insert("-- draft\n");
    let draft = a.recovery_draft(a.current, a.tab().editor.file_text());
    let tab = a.tab().id;
    let (release, gate) = std::sync::mpsc::channel();
    a.recovery.update(move |store| {
        gate.recv().unwrap();
        store.write(tab, draft, None)
    });
    a.active().editor.insert("-- saved\n");
    a.act(Action::Save);
    let saved = a.active().saving.take().unwrap().recv().unwrap();
    let (sender, receiver) = std::sync::mpsc::channel();
    sender.send(saved).unwrap();
    a.active().saving = Some(receiver);
    a.tick();
    assert!(!a.notice.contains("Saved report.sql"));
    release.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    while !a.notice.contains("Saved report.sql") {
        assert!(Instant::now() < deadline);
        a.tick();
        std::thread::yield_now();
    }
    assert_eq!(
        fs::read_to_string(file).unwrap(),
        a.tab().editor.file_text()
    );
    assert!(!a.tab().editor.dirty());
    drop(a);
    assert!(window(&root, &id).recovery.store.copies.is_empty());
}

#[test]
fn a_newer_unsaved_copy_survives_an_older_save_and_a_conflict() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("recovery");
    let id = Uuid::new_v4().to_string();
    let mut a = window(&root, &id);
    toggle(&mut a);
    let file = dir.path().join("report.sql");
    fs::write(&file, "SELECT 1;").unwrap();
    a.open(file.clone());
    settle(&mut a);
    a.active().editor.insert("-- saved\n");
    a.act(Action::Save);
    a.active().editor.insert("-- new\n");
    let newer = a.tab().editor.file_text();
    interval(&mut a);
    assert!(a.tab().editor.dirty());
    assert!(a.recovery.store.live.contains_key(&a.tab().id));
    fs::write(&file, "external").unwrap();
    a.act(Action::Save);
    settle(&mut a);
    assert!(matches!(a.dialog, Some(Dialog::Conflict(_))));
    drop(a);
    let copies = window(&root, &id).recovery.store.copies;
    assert_eq!(copies.len(), 1);
    assert_eq!(copies[0].1.sql, newer);
}

#[test]
fn pending_refresh_cannot_override_a_newer_manual_toggle() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("recovery");
    let id = Uuid::new_v4().to_string();
    let mut a = window(&root, &id);
    let mut b = window(&root, &id);
    a.review_recovery();
    let (tx, rx) = std::sync::mpsc::channel();
    tx.send(Store::preferences(root.clone(), [id.clone()].into()))
        .unwrap();
    a.recovery.preferences = Some(rx);
    toggle(&mut b);
    // The first window still displays Enable. Both windows chose the same state.
    a.recover(Cmd::Toggle);
    settle(&mut a);
    assert!(!a.recovery.failed);
    assert!(a.recovery.store.enabled.contains(&id));
    toggle(&mut b);
    a.recover(Cmd::Toggle);
    settle(&mut a);
    assert!(!a.recovery.failed);
    assert!(!a.recovery.store.enabled.contains(&id));
    assert!(!enabled(&root.join(id)).unwrap());
}

#[test]
fn failed_copy_cleanup_warns_without_retrying_or_failing_the_sql_save() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("recovery");
    let id = Uuid::new_v4().to_string();
    let mut a = window(&root, &id);
    toggle(&mut a);
    a.active().editor.insert("SELECT 17;");
    interval(&mut a);
    let live = a.recovery.store.live[&a.tab().id].0.clone();
    // Simulate a cleanup error even on test runners with elevated permissions.
    fs::remove_file(&live).unwrap();
    fs::create_dir(&live).unwrap();
    let file = dir.path().join("report.sql");
    a.active().save(file.clone(), None);
    settle(&mut a);
    assert_eq!(fs::read_to_string(file).unwrap(), "SELECT 17;");
    assert!(!a.tab().editor.dirty());
    assert!(a.tab().save_error.is_none());
    assert!(a.notice.contains("Could not remove older automatic copy"));
}

#[test]
fn copies_yield_and_retry_edited_tabs_without_splicing_revisions() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("recovery");
    let id = Uuid::new_v4().to_string();
    let mut a = window(&root, &id);
    toggle(&mut a);
    let mut second = a.blank(0, "other", "");
    let lines = "\r\n\n".repeat(36_000);
    second.editor.insert(&lines);
    a.tabs.push(second);
    let wide = format!("{}\r\n{}\n", "Ω".repeat(32 * 1024), "🌲".repeat(40_000));
    a.active().editor.insert(&wide);
    a.recovery_tick(a.recovery.due.unwrap());
    let deadline = Instant::now() + Duration::from_secs(3);
    while a.recovery.preparing.is_none() {
        assert!(Instant::now() < deadline);
        a.tick();
        std::thread::yield_now();
    }
    let mut copies = a.recovery.preparing.take().unwrap();
    copies.step(&a);
    assert!(copies.tabs[0].partial.is_some());
    a.active().editor.select_all();
    let replacement = format!("-- new\n{wide}");
    a.active().editor.insert(&replacement);
    copies.step(&a);
    assert_eq!(copies.tabs[0].tab, a.tabs[1].id);
    a.tabs.swap(0, 1);
    a.recovery.preparing = Some(copies);
    assert!(a.recovery.timeout(Instant::now()).is_zero());
    settle(&mut a);
    drop(a);
    let mut sql: Vec<_> = window(&root, &id)
        .recovery
        .store
        .copies
        .into_iter()
        .map(|(_, draft)| draft.sql)
        .collect();
    sql.sort();
    assert_eq!(sql, [lines, replacement]);
}

#[test]
fn keep_during_a_running_job_stores_every_requested_tab() {
    use crate::closing::Cmd as Close;
    #[derive(Clone, Copy, PartialEq)]
    enum Before {
        Keep,
        Copy,
        Failure,
    }
    for before in [Before::Keep, Before::Copy, Before::Failure] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("recovery");
        let id = Uuid::new_v4().to_string();
        let mut a = window(&root, &id);
        toggle(&mut a);
        a.active().editor.insert("SELECT 1;");
        a.act(Action::New);
        a.active().editor.insert("SELECT 2;");
        a.begin_close(false, vec![0, 1]);
        match before {
            Before::Keep => {}
            Before::Copy => {
                a.recovery_tick(a.recovery.due.unwrap());
                let deadline = Instant::now() + Duration::from_secs(3);
                while a.recovery.job.is_none() {
                    assert!(Instant::now() < deadline);
                    a.tick();
                    std::thread::yield_now();
                }
            }
            Before::Failure => a.recovery.update(|_| Err(ERROR.into())),
        }
        for tab in 0..2 {
            a.act(Close::Select(tab));
            a.act(Close::Keep);
            a.act(Close::Keep);
        }
        assert!(a.tabs.iter().all(|t| a.keeping(t)));
        a.act(Close::Finish);
        assert_eq!(a.tabs.len(), 2);
        settle(&mut a);
        assert!(a.tabs.iter().all(|t| a.keeping(t)));
        assert!(a.recovery.store.live.is_empty());
        a.act(Close::Finish);
        settle(&mut a);
        assert!(a.dialog.is_none() && a.tabs.iter().all(|t| !t.editor.dirty()));
        drop(a);
        let copies = window(&root, &id).recovery.store.copies;
        let mut sql: Vec<_> = copies.into_iter().map(|(_, draft)| draft.sql).collect();
        sql.sort();
        assert_eq!(sql, ["SELECT 1;", "SELECT 2;"]);
    }
}

mod properties {
    use super::*;
    use proptest::{collection::vec, prelude::*, sample::select};

    #[derive(Clone, Debug)]
    enum Op {
        Type(&'static str),
        Undo,
        Save,
        Interval,
        Keep,
        KeepTwice,
        External,
    }

    fn op() -> impl Strategy<Value = Op> {
        prop_oneof![
            4 => select(vec!["x", "\n", "å", "-- note\r\n"]).prop_map(Op::Type),
            2 => Just(Op::Undo),
            2 => Just(Op::Save),
            3 => Just(Op::Interval),
            1 => Just(Op::Keep),
            1 => Just(Op::KeepTwice),
            1 => Just(Op::External),
        ]
    }

    fn sql(copies: &[(PathBuf, Draft)]) -> Vec<String> {
        let mut sql: Vec<_> = copies.iter().map(|(_, draft)| draft.sql.clone()).collect();
        sql.sort();
        sql
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(24))]

        /// #267, 4ebb1fe and 90d875a: whatever happens before a hangup, the file, the
        /// editor and the drafts never lose text or resurrect saved text.
        #[test]
        fn saves_and_drafts_never_lose_or_resurrect_text(ops in vec(op(), 1..16)) {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().join("recovery");
            let id = Uuid::new_v4().to_string();
            let mut a = window(&root, &id);
            toggle(&mut a);
            let file = dir.path().join("report.sql");
            let mut saved = "SELECT 1;".to_owned();
            fs::write(&file, &saved).unwrap();
            a.open(file.clone());
            settle(&mut a);
            let mut kept = vec![];
            for (i, op) in ops.into_iter().enumerate() {
                let disk = fs::read_to_string(&file).unwrap();
                let text = a.tab().editor.file_text();
                match op {
                    Op::Type(text) => a.active().editor.insert(text),
                    Op::Undo => a.act(Action::Undo),
                    Op::Save => {
                        a.act(Action::Save);
                        settle(&mut a);
                        let now = fs::read_to_string(&file).unwrap();
                        if disk == saved {
                            prop_assert_eq!(&now, &text);
                            prop_assert!(!a.tab().editor.dirty() && a.dialog.is_none());
                            saved = now;
                        } else {
                            prop_assert_eq!(now, disk, "A save replaced an external change");
                        }
                        prop_assert_eq!(a.tab().editor.file_text(), text);
                        a.dialog = None;
                    }
                    Op::Keep => {
                        if a.tab().editor.dirty() {
                            kept.push(text);
                        }
                        a.keep_draft(a.current);
                        settle(&mut a);
                    }
                    Op::KeepTwice => {
                        // The second request arrives while the first is being written.
                        for _ in 0..2 {
                            a.active().editor.insert("k");
                            // Typing can also restore the saved text after an undo.
                            if a.tab().editor.dirty() {
                                kept.push(a.tab().editor.file_text());
                            }
                            a.keep_draft(a.current);
                        }
                        settle(&mut a);
                    }
                    Op::External => {
                        fs::write(&file, format!("SELECT {i}; -- elsewhere")).unwrap();
                    }
                    Op::Interval => {
                        interval(&mut a);
                        let live = a.recovery.store.live.get(&a.tab().id);
                        prop_assert!(
                            live.is_some() || !a.tab().editor.dirty() || kept.contains(&text),
                            "Unsaved text has no copy"
                        );
                        if let Some((path, _)) = live {
                            let draft: Draft =
                                serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
                            prop_assert_eq!(draft.sql, text);
                        }
                    }
                }
                settle(&mut a);
                prop_assert_eq!(a.tab().editor.dirty(), a.tab().editor.file_text() != saved);
                // A hangup can come before the next interval, so saved text
                // must not wait for it to lose its automatic copy.
                let live = a.recovery.store.live.contains_key(&a.tab().id);
                prop_assert!(a.tab().editor.dirty() || !live, "Saved text kept its copy");
            }
            if let Some((path, _)) = a.recovery.store.live.get(&a.tab().id) {
                let draft: Draft = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
                kept.push(draft.sql);
            }
            drop(a);
            kept.sort();
            prop_assert_eq!(sql(&window(&root, &id).recovery.store.copies), kept);
        }
    }
}
