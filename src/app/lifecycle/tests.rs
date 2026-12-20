use crate::{
    app::{Action, App, Dialog, Pane},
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
fn ready_file_cannot_replace_the_tab_under_sql_review() {
    let mut app = query_fixture("PROD");
    app.active().editor.insert("SELECT 1;");
    let original = app.tab().id;
    app.opening = Some(ready((0, document("next.sql"))));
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
