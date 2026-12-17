use super::*;
use crate::library::{Command as C, Section::*};
use radverk::db::{Kind, Object};
use std::fs;

fn fixture() -> (App, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = query_fixture("PROD");
    app.library_root = Ok(dir.path().join("library"));
    app.sources[0].login = |_| Err("Unexpected connection");
    (app, dir)
}

fn library(app: &mut App) {
    key(app, F(3));
    settle(app);
    assert!(matches!(app.dialog, Some(Dialog::Library(_))));
}

fn save(app: &mut App, name: &str) {
    ctrl(app, 'n');
    app.input(Event::Paste(name.into()));
    key(app, Enter);
    settle(app);
}

#[test]
fn query_copies_use_regular_files_and_never_overwrite_or_execute() {
    let (mut app, dir) = fixture();
    let sql = "SELECT N'Göteborg' AS City;\nGO\nSELECT 2;";
    app.active().editor.insert(sql);
    let id = app.tab().id;
    library(&mut app);
    assert!(!dir.path().join("library").exists());
    save(&mut app, "../outside");
    assert!(paint(&mut app, 80, 24).contains("without directories"));
    assert!(!dir.path().join("library/outside.sql").exists());
    key(&mut app, Esc);
    save(&mut app, "År 2026.SQL");
    let path = dir.path().join("library/queries/År 2026.SQL");
    assert_eq!(fs::read_to_string(&path).unwrap(), sql);
    assert!(app.tab().file.is_none() && app.tab().editor.dirty());
    assert_eq!(app.tab().id, id);
    fs::write(&path, "SELECT 3;").unwrap();
    save(&mut app, "År 2026.SQL");
    assert!(paint(&mut app, 80, 24).contains("Cannot create file"));
    assert_eq!(fs::read_to_string(&path).unwrap(), "SELECT 3;");
    key(&mut app, Esc);
    app.input(Event::Paste("år 2".into()));
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("› År 2026.SQL") && screen.contains("Open on   PROD"));
    click(&mut app, LibraryCommand(C::Pick(0)));
    settle(&mut app);
    assert_eq!(app.tab().editor.text(), "SELECT 3;");
    assert!(app.tab().file.is_some() && app.history.is_empty());
    assert_eq!(app.tab().status, "Ready");
    app.active().editor.insert("-- draft\n");
    library(&mut app);
    key(&mut app, Enter);
    settle(&mut app);
    assert_eq!(app.tabs.len(), 2);
    assert!(app.tab().editor.text().contains("-- draft"));
    key(&mut app, F(5));
    assert!(matches!(app.dialog, Some(Dialog::Approve(_))));
}

#[test]
fn snippet_round_trip_preserves_selection_undo_and_active_database() {
    let (mut app, dir) = fixture();
    app.sources.push(query_fixture("DEV").sources.remove(0));
    app.select_target(1);
    app.active().editor.insert("SELECT 123");
    for _ in 0..3 {
        app.input(Event::Key(KeyEvent::new(Left, Mods::SHIFT)));
    }
    let id = app.tab().id;
    library(&mut app);
    key(&mut app, Tab);
    settle(&mut app);
    save(&mut app, "value75");
    let file = dir.path().join("library/snippets/value75.sql");
    assert_eq!(fs::read_to_string(&file).unwrap(), "123");
    assert_eq!(app.tab().editor.selected().as_deref(), Some("123"));
    fs::write(&file, "N'Åby'\r\nAS City").unwrap();
    fs::write(file.with_extension("txt"), "ignore").unwrap();
    key(&mut app, Esc);
    library(&mut app);
    paint(&mut app, 80, 24);
    click(&mut app, LibraryCommand(C::Section(Snippets)));
    settle(&mut app);
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("Insert in   PROD") && !screen.contains("value75.txt"));
    key(&mut app, Char('7'));
    key(&mut app, Char('5'));
    key(&mut app, Enter);
    settle(&mut app);
    assert_eq!(app.tab().editor.text(), "SELECT N'Åby'\nAS City");
    assert_eq!(app.tab().id, id);
    assert_eq!(app.target, 1);
    assert!(app.editing && app.history.is_empty());
    ctrl(&mut app, 'z');
    assert_eq!(app.tab().editor.text(), "SELECT 123");
    ctrl(&mut app, 'y');
    assert_eq!(app.tab().editor.text(), "SELECT N'Åby'\nAS City");
    library(&mut app);
    key(&mut app, Tab);
    settle(&mut app);
    ctrl(&mut app, 'o');
    settle(&mut app);
    assert_eq!(app.tab().name, "value75.sql");
    assert!(app.tab().file.is_some());
    assert_eq!(app.tab().status, "Ready");
}

#[test]
fn favorites_are_scoped_and_reveal_the_exact_object_without_reading_rows() {
    let (mut app, dir) = fixture();
    let obj = |schema: &str, name: &str| Object {
        kind: Kind::View,
        schema: schema.into(),
        name: name.into(),
        columns: vec![],
    };
    let first = obj("dbo", "a.b");
    let second = obj("dbo.a", "b");
    app.sources[0].install(vec![first.clone(), second.clone()].into());
    app.table = app.sources[0].reveal(1).unwrap();
    app.focus(1);
    let p = app.sources[0].profile.clone();
    let original = app.tab().id;
    paint(&mut app, 80, 24);
    click(&mut app, LibraryCommand(C::Section(Favorites)));
    settle(&mut app);
    paint(&mut app, 80, 24);
    click(&mut app, LibraryCommand(C::Save));
    settle(&mut app);
    assert!(paint(&mut app, 80, 24).contains("Favorite added."));
    key(&mut app, Esc);
    let file = dir.path().join("library/favorites.json");
    let json = fs::read_to_string(&file).unwrap();
    assert!(!json.contains(&p.user) && !json.contains(&p.host));
    for (id, db) in [
        (p.id.clone(), "another"),
        (uuid::Uuid::new_v4().to_string(), "radverk_test"),
    ] {
        app.sources[0].profile.id = id;
        app.sources[0].profile.database = db.into();
        library(&mut app);
        assert!(paint(&mut app, 80, 24).contains("No entries yet"));
        key(&mut app, Esc);
    }
    app.sources[0].profile = p;
    app.sources[0].install(vec![first.clone()].into());
    app.table = 0;
    library(&mut app);
    key(&mut app, Enter);
    assert!(paint(&mut app, 80, 24).contains("Object unavailable"));
    key(&mut app, Esc);
    app.sources[0].install(vec![first, second].into());
    library(&mut app);
    key(&mut app, Enter);
    assert_eq!(app.sources[0].object(app.table).unwrap().schema, "dbo.a");
    assert_eq!(app.expanded, Some(app.table));
    assert_eq!(app.tab().id, original);
    assert!(!app.busy());
    library(&mut app);
    ctrl(&mut app, 'r');
    settle(&mut app);
    assert_eq!(fs::read_to_string(&file).unwrap(), "[]");
    key(&mut app, Esc);
    fs::write(&file, "bad index").unwrap();
    library(&mut app);
    ctrl(&mut app, 'n');
    settle(&mut app);
    assert!(paint(&mut app, 80, 24).contains("Cannot read favorites"));
    assert_eq!(fs::read_to_string(&file).unwrap(), "bad index");
}
