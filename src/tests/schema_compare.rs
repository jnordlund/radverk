use super::*;
use crate::schema_compare::{Command, Stage};

fn fixture() -> App {
    let mut app = query_fixture("DEV");
    app.sources[0].login = |_| Err("Fixture only");
    app.act(ListDatabases);
    settle(&mut app);
    app.databases
        .as_mut()
        .unwrap()
        .entries
        .push(radverk::db::Database {
            name: "sample".into(),
            accessible: true,
            change_key: None,
            owner: "test_owner".into(),
            status: "Normal".into(),
        });
    paint(&mut app, 80, 24);
    app
}

#[test]
fn live_comparison_uses_selected_database_and_keeps_profile_input_local() {
    let mut app = fixture();
    click(&mut app, CompareDatabases);
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("sample") && screen.contains("b Target"));
    key(&mut app, Char('b'));
    app.input(Event::Paste("fixture 1".into()));
    assert!(paint(&mut app, 80, 24).contains("No matches"));
    ctrl(&mut app, 'u');
    assert!(paint(&mut app, 80, 24).contains("DEV · fixture"));
    key(&mut app, Esc);
    key(&mut app, Esc);
    assert!(app.dialog.is_none());
    assert_eq!(app.sources[0].profile.database, "radverk_test");
    assert_eq!(app.table, 0);
}

#[test]
fn swap_preserves_endpoints_and_save_navigation_keeps_the_review_selection() {
    let mut app = fixture();
    key(&mut app, Char('l'));
    let Some(Dialog::Schema(p)) = &mut app.dialog else {
        panic!("Expected comparison")
    };
    let mut target = p.source.clone();
    target.host = "other".into();
    target.database = "green".into();
    target.environment = "PROD".into();
    p.target = Some(target);
    p.command(Command::Swap);
    assert_eq!(p.source.database, "green");
    assert_eq!(p.source.host, "other");
    assert_eq!(p.source.environment, "PROD");
    assert_eq!(p.target.as_ref().unwrap().database, "sample");
    p.stage = Stage::Script;
    p.selected = 2;
    p.command(Command::Save);
    p.command(Command::Move(isize::MIN));
    p.command(Command::Back);
    p.command(Command::Back);
    assert!(p.stage == Stage::Changes);
    assert_eq!(p.selected, 2);
    p.command(Command::Generate);
    assert_eq!(p.message, "No included changes.");
}
