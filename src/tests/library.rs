use super::*;
use crate::library::{Command as C, Section::*};
use radverk::db::{Kind, Object};
use std::fs;

pub(super) fn fixture() -> (App, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = query_fixture("PROD");
    app.library_root = Ok(dir.path().join("library"));
    app.sources[0].login = |_| Err("Unexpected connection".into());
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
fn arrows_and_tabs_cycle_library_sections_without_opening_an_entry() {
    let (mut app, _dir) = fixture();
    library(&mut app);
    assert_no_modified_arrow_actions(&mut app, [Left, Right]);
    for (code, section) in [
        (Left, Favorites),
        (Left, Snippets),
        (Right, Favorites),
        (Tab, Queries),
        (BackTab, Favorites),
    ] {
        key(&mut app, code);
        settle(&mut app);
        assert!(matches!(&app.dialog, Some(Dialog::Library(p)) if p.section == section));
    }
}

#[test]
fn escape_from_save_returns_to_search_then_to_the_editor_selection() {
    let (mut app, dir) = fixture();
    app.active().editor.insert("SELECT 17;");
    ctrl(&mut app, 'a');
    library(&mut app);
    app.input(Event::Paste("orders".into()));
    ctrl(&mut app, 'n');
    key(&mut app, Char('q'));
    key(&mut app, Right);
    app.input(Event::Paste("uery".into()));
    app.input(Event::Paste("\ny".into()));
    key(&mut app, F(5));
    assert!(paint(&mut app, 80, 24).contains("Paste a single line"));
    assert!(matches!(&app.dialog, Some(Dialog::Library(p)) if p.name.as_deref() == Some("query")));

    key(&mut app, Esc);
    assert!(
        matches!(&app.dialog, Some(Dialog::Library(p)) if p.name.is_none() && p.search == "orders")
    );
    key(&mut app, Esc);
    assert!(app.dialog.is_none() && app.editing && !app.quit);
    assert_eq!(app.tab().editor.selected().as_deref(), Some("SELECT 17;"));
    assert!(!dir.path().join("library").exists());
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
    assert!(paint(&mut app, 80, 24).contains("File already exists"));
    assert_eq!(fs::read_to_string(&path).unwrap(), "SELECT 3;");
    key(&mut app, Esc);
    app.input(Event::Paste("år 2".into()));
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("› År 2026.SQL") && screen.contains("Open on   PROD"));
    click(&mut app, LibraryCommand(C::Pick(0)));
    settle(&mut app);
    assert_eq!(app.tab().editor.text(), "SELECT 3;");
    assert!(app.tab().file.is_some() && app.history.is_empty());
    assert_eq!(app.tab().status, Status::Ready);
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
fn snippet_preserves_mixed_line_endings_when_replacing_a_selection() {
    let (mut app, dir) = fixture();
    let folder = dir.path().join("library/snippets");
    fs::create_dir_all(&folder).unwrap();
    let snippet = "N'Å\r\nB\nC'";
    fs::write(folder.join("literal.sql"), format!("\u{feff}{snippet}")).unwrap();
    let choices = crate::library::snippets(&dir.path().join("library"), "lit").unwrap();
    assert_eq!(choices[0].1, snippet);
    let original = "SELECT 1\nFROM t;";
    app.active().editor = crate::editor::Editor::new(original);
    key(&mut app, End);
    app.input(Event::Key(KeyEvent::new(Left, Mods::SHIFT)));
    library(&mut app);
    key(&mut app, Tab);
    settle(&mut app);
    key(&mut app, Enter);
    settle(&mut app);
    let expected = format!("SELECT {snippet}\nFROM t;");
    assert_eq!(app.tab().editor.file_text(), expected);
    ctrl(&mut app, 'z');
    assert_eq!(app.tab().editor.file_text(), original);
    ctrl(&mut app, 'y');
    assert_eq!(app.tab().editor.sql_input(), expected);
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
    assert_eq!(app.tab().status, Status::Ready);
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
    app.focus(Pane::Objects);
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

fn quick(app: &mut App, n: char) {
    key(app, Char(' '));
    key(app, Char(n));
}

pub(super) fn seed(app: &mut App, name: &str, sql: &str) {
    let dir = app.library_root.as_ref().unwrap().join("queries");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(name), sql).unwrap();
}

pub(super) fn bind(app: &mut App, file: &str, n: char) {
    app.act(Focus(Pane::Queries));
    library(app);
    app.input(Event::Paste(file.into()));
    ctrl(app, 'k');
    key(app, Char(n));
    key(app, Enter);
    settle(app);
    assert!(paint(app, 80, 24).contains("Shortcut saved."));
    key(app, Esc);
}

#[test]
fn shortcut_assignment_accepts_repeated_navigation_but_requires_a_fresh_key_to_save() {
    use crossterm::event::KeyEventKind::Repeat;
    let (mut app, _dir) = fixture();
    seed(&mut app, "A.sql", "SELECT 1;");
    app.act(Editor);
    library(&mut app);
    app.input(Event::Paste("A".into()));
    app.input(Event::Paste("B\nC".into()));
    assert!(matches!(&app.dialog, Some(Dialog::Library(p))
        if p.search == "A" && p.message == "Paste a single line."));
    ctrl(&mut app, 'k');
    app.input(Event::Paste("8".into()));
    for code in [Down, Char('9'), Enter, Esc] {
        app.input(Event::Key(KeyEvent::new_with_kind(
            code,
            Mods::NONE,
            Repeat,
        )));
    }
    assert!(matches!(&app.dialog, Some(Dialog::Library(p)) if p.slot == Some(1)));
    assert!(!app.busy() && app.tab().editor.text().is_empty());
    key(&mut app, Enter);
    settle(&mut app);
    assert_eq!(app.quick.as_ref().unwrap().file(1), Some("A.sql"));
}

#[test]
fn saved_and_quick_queries_preserve_line_endings_inside_literals() {
    let (mut app, dir) = fixture();
    let sql = "SELECT N'A\r\nB';\n";
    app.active().editor = crate::editor::Editor::new(sql);
    library(&mut app);
    save(&mut app, "Multiline");
    assert_eq!(
        fs::read_to_string(dir.path().join("library/queries/Multiline.sql")).unwrap(),
        sql
    );
    key(&mut app, Esc);
    bind(&mut app, "Multiline", '1');
    quick(&mut app, '1');
    settle(&mut app);
    assert!(matches!(&app.dialog, Some(Dialog::Approve(r)) if r.snapshot.sql == sql));
}

#[test]
fn quick_query_reviews_destructive_sql_on_dev() {
    let (mut app, _dir) = fixture();
    app.sources[0].profile.environment = Environment::Dev;
    seed(&mut app, "Reset.sql", "TRUNCATE TABLE dbo.Queue;");
    bind(&mut app, "Reset", '1');
    quick(&mut app, '1');
    settle(&mut app);
    assert!(paint(&mut app, 80, 24).contains("DROP or TRUNCATE"));
    key(&mut app, Esc);
    assert!(app.history.is_empty() && app.tab().query.session.is_none());
}

#[test]
fn quick_query_restart_palette_prod_cancel_and_removal() {
    let (mut app, dir) = fixture();
    seed(&mut app, "Sessions.sql", "SELECT 26 AS Sessions;");
    bind(&mut app, "Sessions", '1');
    let json = fs::read_to_string(dir.path().join("library/quick-queries.json")).unwrap();
    assert!(!json.contains("SELECT") && !json.contains("fixture"));
    let mut app = query_fixture("DEV");
    app.library_root = Ok(dir.path().join("library"));
    app.load_shortcuts();
    let mut prod = query_fixture("PROD").sources.remove(0);
    prod.profile.database = "Operations".into();
    prod.login = |_| Err("Unexpected connection".into());
    app.sources.push(prod);
    app.select_target(1);
    app.active().editor.insert("SELECT 'draft';");
    let original = app.tab().id;
    quick(&mut app, '1');
    assert!(app.dialog.is_none() && app.tab().id == original);
    assert_eq!(app.tab().editor.text(), "SELECT 'draft'; 1");
    key(&mut app, Esc);
    ctrl(&mut app, 'p');
    app.input(Event::Paste("sessions".into()));
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("Quick Query · Sessions.sql") && screen.contains("Space 1"));
    assert!(screen.contains("Run on   PROD · fixture / Operations"));
    key(&mut app, Enter);
    settle(&mut app);
    let screen = paint(&mut app, 80, 24);
    assert!(
        screen.contains("Confirm SQL · PROD")
            && screen.contains("Operations")
            && screen.contains("SELECT 26")
    );
    assert_eq!(app.tab().target, 1);
    assert_eq!(app.tabs[0].editor.text(), "SELECT 'draft'; 1");
    key(&mut app, Esc);
    assert!(app.history.is_empty() && app.tab().query.session.is_none());
    app.act(Focus(Pane::Queries));
    library(&mut app);
    paint(&mut app, 80, 24);
    click(&mut app, LibraryCommand(C::Shortcuts));
    paint(&mut app, 80, 24);
    click(&mut app, LibraryCommand(C::Remove));
    settle(&mut app);
    assert!(paint(&mut app, 80, 24).contains("Shortcut removed."));
    key(&mut app, Esc);
    app.load_shortcuts();
    quick(&mut app, '1');
    assert!(app.notice.contains("Unassigned"));
    assert!(dir.path().join("library/queries/Sessions.sql").exists());
}

#[test]
fn quick_query_rejects_conflicts_then_moves_without_replacing_another_file() {
    let (mut app, _dir) = fixture();
    seed(&mut app, "A.sql", "SELECT 1;");
    seed(&mut app, "B.sql", "SELECT 2;");
    bind(&mut app, "A.sql", '1');
    bind(&mut app, "B.sql", '2');
    library(&mut app);
    ctrl(&mut app, 'k');
    key(&mut app, F(5));
    assert!(paint(&mut app, 80, 24).contains("Reserved"));
    key(&mut app, Enter);
    assert!(!app.busy() && !paint(&mut app, 80, 24).contains("Enter Save"));
    key(&mut app, Char('2'));
    assert!(paint(&mut app, 80, 24).contains("already assigned"));
    key(&mut app, Enter);
    assert!(!app.busy());
    click(&mut app, LibraryCommand(C::Slot(2)));
    paint(&mut app, 80, 24);
    click(&mut app, Confirm);
    settle(&mut app);
    let bindings = app.quick.as_ref().unwrap();
    assert_eq!(bindings.file(0), None);
    assert_eq!(bindings.file(1), Some("B.sql"));
    assert_eq!(bindings.file(2), Some("A.sql"));
    assert!(app.history.is_empty());
}

#[test]
fn quick_query_never_substitutes_a_renamed_or_changed_file_or_profile() {
    let (mut app, dir) = fixture();
    seed(&mut app, "A.sql", "SELECT 1;");
    bind(&mut app, "A.sql", '1');
    let file = dir.path().join("library/queries/A.sql");
    fs::rename(&file, file.with_file_name("B.sql")).unwrap();
    quick(&mut app, '1');
    settle(&mut app);
    assert!(app.notice.contains("missing or renamed"));
    seed(&mut app, "A.sql", "\u{feff}SELECT 1;");
    quick(&mut app, '1');
    settle(&mut app);
    assert!(app.notice.contains("Query changed"));
    seed(&mut app, "A.sql", "SELECT 2;");
    quick(&mut app, '1');
    settle(&mut app);
    assert!(app.notice.contains("Query changed"));
    seed(&mut app, "A.sql", "SELECT 1;");
    quick(&mut app, '1');
    app.sources[0].profile.database = "Other".into();
    settle(&mut app);
    assert!(app.notice.contains("live database"));
    app.sources[0].retired = true;
    quick(&mut app, '1');
    assert!(app.notice.contains("live database"));
    assert_eq!(app.tabs.len(), 1);
    assert!(app.dialog.is_none() && app.history.is_empty());
    fs::remove_file(file).unwrap();
    library(&mut app);
    ctrl(&mut app, 'k');
    assert!(paint(&mut app, 80, 24).contains("Missing file"));
    key(&mut app, Char('1'));
    ctrl(&mut app, 'r');
    settle(&mut app);
    assert_eq!(app.quick.as_ref().unwrap().file(0), None);
}

#[test]
fn quick_query_rechecks_the_binding_after_another_instance_changes_it() {
    let (mut a, _dir) = fixture();
    seed(&mut a, "A.sql", "SELECT 1;");
    bind(&mut a, "A.sql", '1');
    let mut b = query_fixture("PROD");
    b.library_root = a.library_root.clone();
    library(&mut a);
    ctrl(&mut a, 'k');
    bind(&mut b, "A.sql", '2');
    key(&mut a, Char('3'));
    key(&mut a, Enter);
    settle(&mut a);
    assert!(paint(&mut a, 80, 24).contains("Shortcuts changed"));
    key(&mut a, Esc);
    key(&mut a, Esc);
    quick(&mut a, '1');
    settle(&mut a);
    assert!(a.notice.contains("Shortcuts changed") && a.tabs.len() == 1);
}

#[test]
#[ignore = "requires the disposable SQL Server from scripts/test-mssql.py"]
fn isolated_quick_query() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("library");
    let mut setup = query_fixture("DEV");
    setup.library_root = Ok(root.clone());
    let sql = "SELECT 26 AS QuickResult, DATALENGTH(N'A\r\nB') AS LiteralBytes;\n";
    seed(&mut setup, "Count.sql", &format!("\u{feff}{sql}"));
    bind(&mut setup, "Count.sql", '3');
    seed(
        &mut setup,
        "Slow.sql",
        "WAITFOR DELAY '00:00:10'; SELECT 27;",
    );
    bind(&mut setup, "Slow.sql", '4');
    seed(
        &mut setup,
        "Typed.sql",
        "-- @param Id int = 72\n-- @param Label nvarchar\n-- @param Enabled bit = 1\n-- @param N bigint = 4000000000\nSELECT @Id AS Id, @Label AS Label, @Enabled AS Enabled, @N AS N;",
    );
    bind(&mut setup, "Typed.sql", '5');
    drop(setup);

    let mut app = isolated_app();
    app.library_root = Ok(root);
    app.load_shortcuts();
    app.focus(Pane::Queries);
    quick(&mut app, '3');
    settle(&mut app);
    assert_eq!(app.tab().grid.rows[0][0].raw(), "26");
    assert_eq!(app.tab().grid.rows[0][1].raw(), "8");
    assert_eq!(app.history.len(), 1);
    assert_eq!(app.history[0].sql, sql);
    assert_eq!(app.history[0].environment, Environment::Dev);
    assert!(app.history_store.is_none());
    quick(&mut app, '5');
    settle(&mut app);
    let value = "O'Neil Å · @Id";
    key(&mut app, Tab);
    app.input(Event::Paste(value.into()));
    key(&mut app, Enter);
    settle(&mut app);
    let screen = paint(&mut app, 104, 36);
    assert!(
        screen.contains(value) && screen.contains("y  Run SQL"),
        "{screen}"
    );
    key(&mut app, Char('y'));
    settle_with_timeout(&mut app, Duration::from_secs(20));
    assert_eq!(app.tab().grid.rows.len(), 1, "{}", app.tab().query.messages);
    assert_eq!(app.tab().grid.rows[0][0].raw(), "72");
    assert_eq!(app.tab().grid.rows[0][1].raw(), value);
    assert_eq!(app.tab().grid.rows[0][3].raw(), "4000000000");
    assert_eq!(app.history.len(), 1);
    assert!(!app.tab().last_sql.contains(value));
    quick(&mut app, '4');
    let started = Instant::now();
    while app.tab().query.run.is_none() {
        app.tick();
        assert!(started.elapsed() < Duration::from_secs(3));
        std::thread::sleep(Duration::from_millis(2));
    }
    key(&mut app, F(6));
    settle_with_timeout(&mut app, Duration::from_secs(8));
    assert_eq!(app.tab().status, Status::Cancelled);
    let history_len = app.history.len();
    app.select_target(1);
    quick(&mut app, '3');
    settle(&mut app);
    assert!(paint(&mut app, 80, 24).contains("Confirm SQL · PROD"));
    key(&mut app, Esc);
    assert!(app.tab().query.session.is_none());
    assert_eq!(app.history.len(), history_len);
    library(&mut app);
    ctrl(&mut app, 'k');
    ctrl(&mut app, 'r');
    settle(&mut app);
    key(&mut app, Esc);
    app.load_shortcuts();
    assert_eq!(app.quick.as_ref().unwrap().file(2), None);
}

#[test]
#[ignore = "Rex replay with synthetic saved queries and an offline profile"]
fn interactive_quick_queries() {
    let (mut app, _dir) = fixture();
    let profile = &mut app.sources[0].profile;
    profile.name = "Northwind".into();
    profile.database = "Operations".into();
    for (key, file, sql) in [
        ('1', "Active sessions.sql", "SELECT 26 AS Sessions;"),
        ('2', "Blocking queries.sql", "SELECT 0 AS Blocked;"),
        ('3', "Database sizes.sql", "SELECT 128 AS SizeMB;"),
        ('5', "Recent orders.sql", "SELECT 42 AS Orders;"),
    ] {
        seed(&mut app, file, sql);
        bind(&mut app, file, key);
    }
    app.active().editor = crate::editor::Editor::new(
        "SELECT TOP (10) OrderId, CreatedAt\nFROM dbo.Orders\nORDER BY CreatedAt DESC;",
    );
    app.act(Focus(Pane::Queries));
    crate::run_ui(app).unwrap();
}

#[test]
fn quick_menu_handles_sparse_numbers_arrows_clicks_and_cancel() {
    let (mut app, _dir) = fixture();
    seed(&mut app, "First.sql", "SELECT 1;");
    seed(&mut app, "Last.sql", "SELECT 9;");
    bind(&mut app, "Last", '9');
    bind(&mut app, "First", '1');
    key(&mut app, Char('2'));
    assert_eq!(app.focus, Pane::Objects);
    key(&mut app, Char(' '));
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("Run on   PROD · fixture / radverk_test"));
    assert!(screen.contains("›  1   First.sql") && screen.contains("9   Last.sql"));
    key(&mut app, Down);
    assert!(paint(&mut app, 80, 24).contains("›  9   Last.sql"));
    key(&mut app, Esc);
    assert!(app.dialog.is_none() && app.tabs.len() == 1 && app.focus == Pane::Objects);
    key(&mut app, Char(' '));
    mouse(&mut app, Mouse::ScrollDown, 34, 12);
    key(&mut app, Enter);
    settle(&mut app);
    assert!(paint(&mut app, 80, 24).contains("SELECT 9;"));
    key(&mut app, Esc);
    key(&mut app, Char(' '));
    paint(&mut app, 80, 24);
    click(&mut app, QuickQuery(0));
    settle(&mut app);
    assert!(paint(&mut app, 80, 24).contains("SELECT 1;"));
    key(&mut app, Esc);
    quick(&mut app, '9');
    settle(&mut app);
    assert!(paint(&mut app, 80, 24).contains("SELECT 9;"));
    assert!(app.history.is_empty());
}

#[test]
fn space_is_text_in_fields_and_only_opens_the_menu_in_navigation() {
    let (mut app, _dir) = fixture();
    app.focus(Pane::Queries);
    key(&mut app, Char(' '));
    assert!(paint(&mut app, 80, 24).contains("No shortcuts yet"));
    key(&mut app, Enter);
    assert!(matches!(app.dialog, Some(Dialog::QuickMenu(_))));
    key(&mut app, F(3));
    settle(&mut app);
    for c in "Query 1".chars() {
        key(&mut app, Char(c));
    }
    assert!(matches!(&app.dialog,Some(Dialog::Library(p)) if p.search == "Query 1"));
    key(&mut app, Esc);
    ctrl(&mut app, 'p');
    for c in "quick query".chars() {
        key(&mut app, Char(c));
    }
    assert!(matches!(&app.dialog,Some(Dialog::Palette(p)) if p.query == "quick query"));
    key(&mut app, Esc);
    app.act(Open);
    quick(&mut app, '1');
    assert!(matches!(&app.dialog,Some(Dialog::Path((false, path))) if path.value==" 1"));
    key(&mut app, Esc);
    app.input(Event::Key(KeyEvent::new(Char('1'), Mods::ALT)));
    assert_eq!(app.focus, Pane::Queries);
    assert!(app.dialog.is_none());
}

#[test]
fn quick_menu_does_not_dispatch_on_a_different_target() {
    let (mut app, _dir) = fixture();
    seed(&mut app, "Query.sql", "SELECT 1;");
    bind(&mut app, "Query", '1');
    app.sources.push(query_fixture("DEV").sources.remove(0));
    key(&mut app, Char(' '));
    app.select_target(1);
    key(&mut app, Char('1'));
    assert!(app.notice.contains("live database"));
    assert!(app.dialog.is_none() && !app.busy() && app.tabs.len() == 1);
}

#[test]
fn selected_query_round_trip_through_folder_tags_and_insert_preserves_target() {
    let (mut a, dir) = fixture();
    a.active().editor.insert("SELECT 123;");
    for _ in 0..4 {
        a.input(Event::Key(KeyEvent::new(Left, Mods::SHIFT)))
    }
    library(&mut a);
    save(&mut a, "Sales/Part");
    let path = dir.path().join("library/queries/Sales/Part.sql");
    assert_eq!(fs::read_to_string(&path).unwrap(), "123;");
    key(&mut a, Char('M'));
    assert!(paint(&mut a, 80, 24).contains("Move to folder"));
    click(&mut a, LibraryCommand(C::Choose(7)));
    a.input(Event::Paste("weekly".into()));
    key(&mut a, Enter);
    settle(&mut a);
    key(&mut a, Esc);
    a.active().editor = crate::editor::Editor::new("SELECT ");
    key(&mut a, End);
    library(&mut a);
    a.input(Event::Paste("weekly".into()));
    let ui = paint(&mut a, 80, 24);
    assert!(
        ui.contains("123;") && ui.contains("Sales/Part.sql") && ui.contains("PROD"),
        "{ui}"
    );
    let hit = find(&a, LibraryCommand(C::Pick(0)));
    mouse(
        &mut a,
        Mouse::Down(crossterm::event::MouseButton::Right),
        hit.x,
        hit.y,
    );
    assert!(paint(&mut a, 80, 24).contains("Insert in   PROD"));
    click(&mut a, LibraryCommand(C::Choose(1)));
    assert_eq!(a.tab().editor.text(), "SELECT 123;");
    assert!(a.history.is_empty() && a.tab().query.session.is_none());
    ctrl(&mut a, 'z');
    assert_eq!(a.tab().editor.text(), "SELECT ");
}

#[test]
fn quick_parameter_review_rejects_file_binding_and_target_changes() {
    for change in 0..6 {
        let (mut a, dir) = fixture();
        seed(
            &mut a,
            "Lookup.sql",
            "-- @param Id int\nSELECT @Id AS Value;",
        );
        bind(&mut a, "Lookup", '3');
        quick(&mut a, '3');
        settle(&mut a);
        key(&mut a, Enter);
        assert!(paint(&mut a, 80, 24).contains("required parameter"));
        a.input(Event::Paste("51".into()));
        if change == 0 {
            a.sources[0].profile.database = "Elsewhere".into();
        }
        key(&mut a, Enter);
        settle(&mut a);
        if change != 0 {
            let screen = paint(&mut a, 80, 24);
            assert!(
                screen.contains("@Id  int")
                    && screen.contains("51")
                    && screen.contains("SELECT @Id"),
                "{screen}"
            );
            match change {
                1 => fs::write(dir.path().join("library/queries/Lookup.sql"), "SELECT 2;").unwrap(),
                2 => fs::remove_file(dir.path().join("library/quick-queries.json")).unwrap(),
                3 => a.sources[0].profile.host = "changed.invalid".into(),
                4 => a.active().editor.revision += 1,
                _ => a.tabs[0].editor.document_id = uuid::Uuid::new_v4(),
            }
            key(&mut a, Char('y'));
            settle(&mut a);
        }
        assert!(a.tabs.iter().all(|t| t.query.session.is_none()) && a.history.is_empty());
    }
}

#[test]
fn shortcut_scope_always_review_and_search_are_independent_of_prod() {
    let (mut a, dir) = fixture();
    a.sources[0].profile.environment = Environment::Dev;
    a.focus(Pane::Queries);
    seed(&mut a, "Scoped.sql", "SELECT 62 AS Needle;");
    library(&mut a);
    ctrl(&mut a, 'k');
    key(&mut a, F(2));
    key(&mut a, F(4));
    key(&mut a, Enter);
    settle(&mut a);
    key(&mut a, Esc);
    a.load_shortcuts();
    key(&mut a, Char(' '));
    key(&mut a, Char('/'));
    a.input(Event::Paste("needle".into()));
    settle(&mut a);
    assert!(paint(&mut a, 80, 24).contains("Scoped.sql"));
    key(&mut a, Enter);
    settle(&mut a);
    assert!(paint(&mut a, 80, 24).contains("Quick Query · Review"));
    key(&mut a, Esc);
    let mut other = query_fixture("DEV");
    other.library_root = Ok(dir.path().join("library"));
    other.load_shortcuts();
    other.focus(Pane::Queries);
    quick(&mut other, '1');
    settle(&mut other);
    assert_eq!(other.tabs.len(), 1);
    assert!(other.tab().query.session.is_none());
}

#[test]
fn diagnostics_are_optional_repeatable_and_keep_existing_files() {
    let (mut a, dir) = fixture();
    library(&mut a);
    let diagnostics = dir.path().join("library/queries/Diagnostics");
    assert!(!diagnostics.exists());
    key(&mut a, F(9));
    settle(&mut a);
    assert_eq!(fs::read_dir(&diagnostics).unwrap().count(), 5);
    let own = diagnostics.join("Sessions.sql");
    fs::write(&own, "SELECT 29;").unwrap();
    key(&mut a, F(9));
    settle(&mut a);
    assert_eq!(fs::read_to_string(own).unwrap(), "SELECT 29;");
    assert!(a.history.is_empty() && a.tab().query.session.is_none());
}

#[test]
fn library_preserves_concurrent_changes_and_rejects_directory_links() {
    let (mut a, dir) = fixture();
    seed(&mut a, "Example.sql", "SELECT 41;");
    let base = dir.path().join("library/queries");
    std::os::unix::fs::symlink(dir.path(), base.join("Outside")).unwrap();
    a.active().editor.insert("SELECT 51;");
    library(&mut a);
    save(&mut a, "Outside/New");
    assert!(!dir.path().join("New.sql").exists());
    key(&mut a, Esc);
    key(&mut a, Char('M'));
    paint(&mut a, 80, 24);
    click(&mut a, LibraryCommand(C::Choose(12)));
    key(&mut a, Char('y'));
    assert!(paint(&mut a, 80, 24).contains("Delete this SQL file"));
    fs::write(base.join("Example.sql"), "SELECT 42;").unwrap();
    key(&mut a, Char('y'));
    settle(&mut a);
    assert!(paint(&mut a, 80, 24).contains("Library file changed"));
    assert_eq!(
        fs::read_to_string(base.join("Example.sql")).unwrap(),
        "SELECT 42;"
    );
}

#[test]
fn quick_menu_sorts_by_session_usage_and_opens_reviewed_text_without_running() {
    let (mut a, dir) = fixture();
    seed(&mut a, "A.sql", "SELECT 11;");
    seed(&mut a, "B.sql", "SELECT 22;");
    bind(&mut a, "A.sql", '1');
    bind(&mut a, "B.sql", '2');
    let t = std::time::Instant::now();
    for (name, count, last) in [
        ("A.sql", 5, t),
        ("B.sql", 2, t + std::time::Duration::from_secs(1)),
    ] {
        a.usage.insert(
            name.into(),
            crate::library::quick::Usage {
                count,
                last: Some(last),
                ..Default::default()
            },
        );
    }
    key(&mut a, Char(' '));
    settle(&mut a);
    key(&mut a, F(4));
    assert!(paint(&mut a, 80, 24).contains("›  2   B.sql"));
    key(&mut a, F(4));
    assert!(paint(&mut a, 80, 24).contains("›  1   A.sql"));
    fs::write(dir.path().join("library/queries/A.sql"), "SELECT 99;").unwrap();
    key(&mut a, Char('O'));
    assert_eq!(a.tab().editor.text(), "SELECT 11;");
    assert!(a.tab().editor.dirty() && a.tab().query.session.is_none() && a.history.is_empty());
}
