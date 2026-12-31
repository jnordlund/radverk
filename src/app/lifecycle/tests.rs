use crate::{
    app::{Action, App, Dialog, OpenedFile, Pane},
    files::Document,
    tests::query_fixture,
    workspace::Job,
};
use std::sync::mpsc;

fn ready<T>(value: T) -> Job<T> {
    let (tx, rx) = mpsc::channel();
    tx.send(Ok(value)).unwrap();
    rx
}

fn document(name: &str) -> Document {
    Document {
        path: name.into(),
        original: "SELECT 2;".into(),
    }
}

#[test]
fn pending_launch_never_runs_the_restored_query_or_overwrites_a_new_draft() {
    let mut app = query_fixture("PROD");
    app.tabs[0] = app.file_tab(0, document("prior.sql"));
    let profile = app.sources[0].profile.id.clone();
    let target = app.database_target(&profile, "Other").unwrap();
    let placeholder = app.select_launch_tab(target, true);
    let (tx, rx) = mpsc::channel();
    app.opening = Some(rx);

    app.act(Action::Run);
    assert_eq!(app.notice, "No SQL to run");
    assert!(app.dialog.is_none());
    assert_eq!(app.tab().target, target);
    app.active().editor.insert("SELECT 3;");
    tx.send(Ok(OpenedFile {
        started: std::time::Instant::now(),
        jump: None,
        target,
        doc: document("new.sql"),
        placeholder,
    }))
    .unwrap();
    app.tick();

    assert_eq!(app.tabs.len(), 3);
    assert_eq!(app.tabs[0].target, 0);
    assert_eq!(app.tabs[0].name, "prior.sql");
    assert_eq!(app.tabs[1].editor.text(), "SELECT 3;");
    assert_eq!(app.tab().name, "new.sql");
    assert_eq!(app.tab().target, target);
}

#[test]
fn launch_reuses_an_empty_tab_but_never_a_missing_file() {
    let mut app = query_fixture("DEV");
    app.tabs[0].missing_file = Some("missing.sql".into());
    let id = app.select_launch_tab(0, true).unwrap();
    assert_eq!(app.tabs.len(), 2);
    app.act(Action::Switch(0));
    assert_eq!(app.select_launch_tab(0, true), None);
    assert_eq!(app.tab().id, id);
    assert_eq!(app.tab_cursor, app.current);
    assert_eq!(app.tabs.len(), 2);
}

#[test]
fn launch_of_an_already_restored_file_drops_only_the_temporary_tab() {
    let mut app = query_fixture("DEV");
    app.tabs[0] = app.file_tab(0, document("prior.sql"));
    let prior = app.tab().id;
    let placeholder = app.select_launch_tab(0, true);
    app.opening = Some(ready(OpenedFile {
        started: std::time::Instant::now(),
        jump: None,
        target: 0,
        doc: document("prior.sql"),
        placeholder,
    }));
    app.tick();
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.tab().id, prior);
    assert_eq!(app.tab_cursor, 0);
}

#[test]
fn ready_file_cannot_replace_the_tab_under_sql_review() {
    let mut app = query_fixture("PROD");
    app.active().editor.insert("SELECT 1;");
    let original = app.tab().id;
    app.opening = Some(ready(OpenedFile {
        started: std::time::Instant::now(),
        jump: None,
        target: 0,
        doc: document("next.sql"),
        placeholder: None,
    }));
    app.act(Action::Run);
    assert!(matches!(app.dialog, Some(Dialog::Approve(_))));

    app.tick();
    assert_eq!(app.tab().id, original);
    assert!(app.opening.is_some() && app.busy());
    app.act(Action::Dismiss);
    app.tick();
    assert_eq!(app.tab().name, "next.sql");
    assert_eq!(app.tabs[0].editor.text(), "SELECT 1;");
    assert!(app.tabs[0].query.session.is_none() && !app.busy());
}

#[test]
fn inactive_save_finishes_while_restoration_waits_for_the_dialog_and_editor() {
    let mut app = App::new();
    app.tabs[1].saving = Some(ready(document("saved.sql")));
    app.active().missing_file = Some("restored.sql".into());
    app.active().restoring = Some(ready(document("restored.sql")));
    app.act(Action::Help);
    assert!(app.busy() && !app.restoring());
    app.tick();
    assert_eq!(app.tabs[1].name, "saved.sql");
    assert!(!app.busy() && !app.poll_restores());

    app.act(Action::Dismiss);
    app.act(Action::Editor);
    assert!(!app.restoring() && !app.poll_restores());
    app.focus(Pane::Queries);
    assert!(!app.busy() && app.restoring());
    assert!(app.poll_restores());
    assert_eq!(app.tab().name, "restored.sql");
    assert!(!app.restoring());
}

#[test]
fn a_stopped_dialog_worker_leaves_the_result_visible_and_the_loop_idle() {
    let mut app = App::new();
    let (tx, rx) = mpsc::channel();
    app.dialog = Some(Dialog::Summary((Some(rx), "Summing…".into())));
    app.tick();
    assert!(app.busy());
    drop(tx);
    app.tick();
    assert!(!app.busy());
    assert!(
        matches!(app.dialog, Some(Dialog::Summary((None, ref text))) if text == "Worker stopped.")
    );
}
