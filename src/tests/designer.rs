use super::*;
use crate::designer::Command;

fn create() -> App {
    let mut app = query_fixture("PROD");
    app.sources[0].login = |_| Err("Unexpected connection".into());
    app.focus(Pane::Objects);
    paint(&mut app, 80, 24);
    click(&mut app, Designer);
    key(&mut app, Char('n'));
    app.input(Event::Paste("Example]".into()));
    key(&mut app, Enter);
    key(&mut app, Char('a'));
    app.input(Event::Paste("Row 1".into()));
    key(&mut app, Tab);
    app.input(Event::Paste("int".into()));
    paint(&mut app, 80, 24);
    click(&mut app, DesignCommand(Command::Field(5)));
    key(&mut app, Enter);
    app
}

#[test]
fn designer_preserves_prod_review_and_editor_target() {
    let mut app = create();
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("PROD") && screen.contains("Primary key  [Row 1]"));
    click(&mut app, DesignCommand(Command::Generate));
    let sql = app.tab().editor.text();
    assert!(sql.contains("CREATE TABLE [dbo].[Example]]]"));
    assert_eq!(app.tabs.len(), 2);
    assert_eq!(app.tab().target, 0);
    assert!(!app.busy());
    key(&mut app, F(5));
    assert!(matches!(&app.dialog,Some(Dialog::Approve(r)) if r.snapshot.sql==sql));
    key(&mut app, Esc);
    assert!(app.dialog.is_none() && !app.busy());
}

#[test]
fn designer_cancellation_discards_only_the_draft() {
    let mut app = create();
    key(&mut app, Enter);
    ctrl(&mut app, 'u');
    app.input(Event::Paste("discard".into()));
    key(&mut app, Esc);
    assert!(!paint(&mut app, 80, 24).contains("discard"));
    key(&mut app, Esc);
    assert_eq!(app.tabs.len(), 1);
    assert!(app.dialog.is_none() && !app.busy());
}

#[test]
fn designer_rejects_replaced_profile_before_opening_sql() {
    let mut app = create();
    app.sources[0].profile.database = "other".into();
    key(&mut app, Char('g'));
    assert_eq!(app.tabs.len(), 1);
    assert!(app.dialog.is_none() && app.notice.contains("Profile changed"));
}

#[test]
fn duplicate_copies_type_but_never_keys_defaults_or_identity() {
    let mut app = create();
    paint(&mut app, 80, 24);
    click(&mut app, DesignCommand(Command::Duplicate));
    app.input(Event::Paste("Second".into()));
    key(&mut app, Enter);
    key(&mut app, Char('g'));
    let text = app.tab().editor.text();
    assert!(text.contains("[Second] int"));
    assert!(!text.contains("[Row 1], [Second]"));
    assert!(app.tab().designed);
}
