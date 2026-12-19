use crate::{
    app::{Action::*, App, Dialog},
    profiler::Command as Profiler,
    provision::{Command::*, State},
    tests::{self, key, query_fixture, settle},
    workspace::Databases,
};
use crossterm::event::{Event, KeyCode::*};
use radverk::db::Database;

fn paint(app: &mut App, width: u16) -> bool {
    tests::paint(app, width, 24);
    app.hits.iter().any(|(_, action)| *action == Confirm)
}

fn fixture() -> App {
    let mut app = query_fixture("PROD");
    app.sources[0].login = |_| Err("Offline fixture");
    app.active().editor.insert("SELECT 17;");
    app
}

fn database() -> App {
    let mut app = fixture();
    app.databases = Some(Databases {
        entries: vec![Database {
            name: "sample".into(),
            accessible: true,
            change_key: Some("A".repeat(64)),
            owner: "owner".into(),
            status: "Normal".into(),
        }],
        status: "",
        job: None,
    });
    app
}

#[test]
fn sqlcmd_handoffs_drop_the_previous_dialog_and_workspace_controls() {
    let mut app = fixture();
    app.active().sqlcmd = true;
    paint(&mut app, 80);
    assert!(!app.hits.is_empty());
    app.act(Run);
    assert!(matches!(app.dialog, Some(Dialog::Sqlcmd(_))));
    assert!(app.hits.is_empty());
    paint(&mut app, 80);
    assert!(!app.hits.is_empty());
    settle(&mut app);
    assert!(matches!(app.dialog, Some(Dialog::Approve(_))));
    assert!(app.hits.is_empty());
    assert!(paint(&mut app, 80));
    app.act(Dismiss);
    assert!(app.dialog.is_none() && app.hits.is_empty());
}

#[test]
fn resize_revokes_a_visible_sql_review_immediately() {
    let mut app = fixture();
    app.act(Run);
    assert!(paint(&mut app, 80));
    app.input(Event::Resize(120, 34));
    key(&mut app, Char('y'));
    assert!(matches!(app.dialog, Some(Dialog::Approve(_))));
    assert!(app.tab().query.session.is_none());
    assert!(!paint(&mut app, 79));
    app.act(Confirm);
    assert!(matches!(app.dialog, Some(Dialog::Approve(_))));
    assert!(paint(&mut app, 120));
    app.active().editor.insert(" -- changed");
    app.act(Confirm);
    assert!(app.notice.contains("changed") && app.tab().query.session.is_none());
}

#[test]
fn scrolling_back_to_a_hidden_statement_revokes_the_previous_page() {
    let mut app = fixture();
    app.sources[0].profile.name = "x".repeat(1400);
    app.act(Run);
    assert!(!paint(&mut app, 80));
    key(&mut app, End);
    assert!(paint(&mut app, 80));
    key(&mut app, Home);
    app.act(Confirm);
    assert!(matches!(app.dialog, Some(Dialog::Approve(_))));
    assert!(!paint(&mut app, 80));
    assert!(app.history.is_empty() && app.tab().query.session.is_none());
}

#[test]
fn a_prepared_statement_still_needs_its_first_frame() {
    let mut app = fixture();
    app.active().editor.insert(&" -- text\n".repeat(1100));
    app.act(Run);
    assert!(!paint(&mut app, 80));
    settle(&mut app);
    app.act(Confirm);
    assert!(matches!(app.dialog, Some(Dialog::Approve(_))));
    assert!(app.tab().query.session.is_none());
    assert!(paint(&mut app, 80));
    app.act(Dismiss);
    app.act(Run);
    app.act(Confirm);
    assert!(matches!(app.dialog, Some(Dialog::Approve(_))));
}

#[test]
fn failed_sql_preparation_cannot_leave_an_earlier_approval_available() {
    let mut app = fixture();
    app.act(Run);
    assert!(paint(&mut app, 80));
    let review = app.dialog.as_mut().unwrap().review().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    review.sql = None;
    review.pending = Some(rx);
    drop(tx);
    app.tick();
    assert!(!app.busy());
    assert!(tests::paint(&mut app, 80, 24).contains("Cannot display SQL"));
    key(&mut app, Char('y'));
    assert!(matches!(app.dialog, Some(Dialog::Approve(_))));
    assert!(app.history.is_empty() && app.tab().query.session.is_none());
}

#[test]
fn create_import_and_export_need_a_painted_review_not_the_edit_button() {
    for action in [CreateDatabase, ImportBacpac, ExportBacpac(0)] {
        let mut app = database();
        app.act(action);
        if action != CreateDatabase {
            app.input(Event::Paste("/tmp/example.bacpac".into()));
        }
        if action == ImportBacpac {
            key(&mut app, Tab);
        }
        if action != ExportBacpac(0) {
            app.input(Event::Paste("new_name".into()));
        }
        assert!(paint(&mut app, 80));
        app.act(Confirm);
        assert!(app.hits.is_empty());
        // Any actual submission would stop at the profile check, before I/O.
        app.sources[0].profile.host = "changed.invalid".into();
        app.act(Confirm);
        assert!(
            matches!(&app.dialog, Some(Dialog::Database(f)) if matches!(f.state, State::Review { .. })),
            "{action:?}"
        );
        assert!(paint(&mut app, 80));
        app.act(Confirm);
        assert!(
            matches!(&app.dialog, Some(Dialog::Database(f)) if matches!(f.state, State::Done(Err(_))))
        );
        assert!(!app.busy());
    }
}

#[test]
fn changing_the_drop_page_or_options_requires_a_new_frame() {
    let mut app = database();
    app.act(DeleteDatabase(0));
    app.act(AcknowledgeDrop);
    assert!(paint(&mut app, 80));
    app.sources[0].profile.host = "changed.invalid".into();
    key(&mut app, Down);
    app.act(Confirm);
    assert!(matches!(&app.dialog, Some(Dialog::Database(f)) if f.editing_delete()));
    assert!(paint(&mut app, 80));
    app.act(ToggleDisconnect);
    app.act(AcknowledgeDrop);
    app.act(Confirm);
    assert!(matches!(&app.dialog, Some(Dialog::Database(f)) if f.editing_delete()));
    assert!(paint(&mut app, 80));
    app.act(PreviewDrop);
    assert!(!paint(&mut app, 80));
    app.act(Dismiss);
    app.act(Confirm);
    assert!(matches!(&app.dialog, Some(Dialog::Database(f)) if f.editing_delete()));
    assert!(!app.busy());
}

#[test]
fn cancelling_a_profiler_filter_cannot_reuse_the_covered_review() {
    let mut app = database();
    app.act(LiveProfiler);
    assert!(paint(&mut app, 80));
    app.act(ProfilerCommand(Profiler::Filter));
    app.act(Dismiss);
    app.databases.as_mut().unwrap().entries.clear();
    app.act(Confirm);
    assert!(matches!(&app.dialog, Some(Dialog::Profiler(p)) if p.review.is_some()));
    assert!(paint(&mut app, 80));
    app.act(Confirm);
    assert!(app.dialog.is_none() && app.notice.contains("Target changed"));
}
