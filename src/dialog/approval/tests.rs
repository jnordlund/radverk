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
    app.sources[0].login = |_| Err("Offline fixture".into());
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
    assert!(app.hits.is_empty());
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
fn profiler_setting_changes_expire_the_previous_review() {
    let mut app = database();
    app.act(LiveProfiler);
    app.databases.as_mut().unwrap().entries.clear();
    for command in [Profiler::Template, Profiler::Duration, Profiler::Limit] {
        assert!(paint(&mut app, 80));
        app.act(ProfilerCommand(command));
        assert!(app.hits.is_empty());
        app.act(Confirm);
        assert!(matches!(&app.dialog, Some(Dialog::Profiler(p)) if p.review.is_some()));
    }
}

#[test]
fn cancelling_a_profiler_filter_cannot_reuse_the_covered_review() {
    let mut app = database();
    app.act(LiveProfiler);
    assert!(paint(&mut app, 80));
    app.act(ProfilerCommand(Profiler::Filter));
    assert!(app.hits.is_empty());
    paint(&mut app, 80);
    assert!(!app.hits.is_empty());
    app.act(Dismiss);
    assert!(app.hits.is_empty());
    app.databases.as_mut().unwrap().entries.clear();
    app.act(Confirm);
    assert!(matches!(&app.dialog, Some(Dialog::Profiler(p)) if p.review.is_some()));
    assert!(paint(&mut app, 80));
    app.act(Confirm);
    assert!(app.dialog.is_none() && app.notice.contains("Target changed"));
}

#[test]
fn csv_validation_and_page_changes_require_a_new_painted_offer() {
    use crate::csv_create::{Command as Csv, Stage};

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("items.csv");
    std::fs::write(&path, "Id,Name\n1,Sample\n").unwrap();
    let mut app = fixture();
    app.act(NewCsv);
    app.input(Event::Paste(path.to_string_lossy().into_owned()));
    key(&mut app, Tab);
    key(&mut app, Tab);
    app.input(Event::Paste("Items".into()));
    paint(&mut app, 80);
    key(&mut app, Enter);
    assert!(app.busy() && app.hits.is_empty());
    paint(&mut app, 80);
    assert!(!app.hits.is_empty());
    settle(&mut app);
    assert!(app.hits.is_empty());
    assert!(matches!(&app.dialog, Some(Dialog::NewCsv(p)) if p.stage == Stage::Columns));

    paint(&mut app, 80);
    key(&mut app, Char('r'));
    assert!(app.busy() && app.hits.is_empty());
    paint(&mut app, 80);
    settle(&mut app);
    assert!(app.hits.is_empty());
    assert!(matches!(&app.dialog, Some(Dialog::NewCsv(p)) if p.stage == Stage::Review));
    // Any accidental submission must fail the file check before connecting.
    std::fs::write(&path, "changed").unwrap();
    let create = CsvCommand(Csv::Create);
    app.act(create);
    assert!(!app.busy());

    paint(&mut app, 80);
    assert!(app.hits.iter().any(|(_, a)| *a == create));
    assert!(
        matches!(&app.dialog, Some(Dialog::NewCsv(p)) if !p.can_approve && p.approval.allows(p.scroll))
    );
    // A renderer that does not offer approval on the next frame fails closed.
    app.dialog.as_mut().unwrap().finish_frame(0);
    app.act(create);
    assert!(!app.busy());

    paint(&mut app, 80);
    app.input(Event::Mouse(crossterm::event::MouseEvent {
        kind: crossterm::event::MouseEventKind::ScrollDown,
        column: 5,
        row: 5,
        modifiers: crossterm::event::KeyModifiers::empty(),
    }));
    assert!(app.hits.is_empty());
    assert!(matches!(&app.dialog, Some(Dialog::NewCsv(p)) if p.scroll == 1));
    key(&mut app, Up);
    assert!(matches!(&app.dialog, Some(Dialog::NewCsv(p)) if p.scroll == 0));
    key(&mut app, Char('y'));
    assert!(!app.busy());
    paint(&mut app, 80);
    app.input(Event::Resize(120, 34));
    app.act(create);
    assert!(!app.busy() && app.hits.is_empty());
    paint(&mut app, 120);
    app.act(create);
    assert!(app.busy() && app.hits.is_empty());
    settle(&mut app);
    assert!(tests::paint(&mut app, 80, 24).contains("CSV changed"));
}

#[test]
fn designer_and_schema_replace_controls_inside_the_same_dialog() {
    use crate::{designer, schema_compare};

    let mut app = fixture();
    app.act(Designer);
    for (input, stage) in [
        (Char('n'), designer::Stage::Name),
        (Enter, designer::Stage::List),
        (Char('a'), designer::Stage::Column),
        (Esc, designer::Stage::List),
    ] {
        paint(&mut app, 80);
        assert!(!app.hits.is_empty());
        if input == Enter {
            app.input(Event::Paste("Items".into()));
        }
        key(&mut app, input);
        assert!(matches!(&app.dialog, Some(Dialog::Designer(p)) if p.stage == stage));
        assert!(app.hits.is_empty());
    }

    let mut app = database();
    app.act(CompareDatabases);
    for (cmd, stage) in [
        (
            schema_compare::Command::Choose(true),
            schema_compare::Stage::Profiles,
        ),
        (schema_compare::Command::Back, schema_compare::Stage::Setup),
    ] {
        paint(&mut app, 80);
        assert!(!app.hits.is_empty());
        app.act(SchemaCommand(cmd));
        assert!(matches!(&app.dialog, Some(Dialog::Schema(p)) if p.stage == stage));
        assert!(app.hits.is_empty());
    }
}

#[test]
fn cancelling_history_and_profile_steps_expires_their_buttons() {
    use crate::{
        history::Command::ClearHistory,
        profiles::{Command, Panel},
    };

    let mut app = fixture();
    app.active().last_sql = "SELECT 1".into();
    app.remember();
    app.act(History);
    paint(&mut app, 80);
    app.act(ClearHistory);
    assert!(app.hits.is_empty());
    assert!(paint(&mut app, 80));
    app.act(Dismiss);
    assert!(app.hits.is_empty() && app.history.len() == 1);

    let mut panel = Panel::default();
    panel.loaded = true;
    panel.profiles.push(app.sources[0].profile.clone());
    app.dialog = Some(Dialog::Profiles(Box::new(panel)));
    paint(&mut app, 80);
    app.act(ProfileCommand(Command::Edit));
    assert!(app.hits.is_empty());
    paint(&mut app, 80);
    app.act(Dismiss);
    assert!(app.hits.is_empty());
    paint(&mut app, 80);
    // A regression in the paint guard must never write the profile store.
    app.active().query.transaction = true;
    app.act(ProfileCommand(Command::Remove));
    assert!(app.hits.is_empty());
    app.act(Confirm);
    assert!(matches!(&app.dialog, Some(Dialog::Profiles(p)) if p.review.is_some()));
    assert!(paint(&mut app, 80));
    app.act(Dismiss);
    assert!(app.hits.is_empty() && !app.busy());
}
