use super::*;
use crate::csv_create::Command as C;

#[test]
fn choice_clicks_focus_and_cycle_the_csv_delimiter() {
    let mut app = query_fixture("DEV");
    app.focus(Pane::Objects);
    paint(&mut app, 80, 24);
    click(&mut app, NewCsv);
    click_choice(&mut app, 80, 24, "Delimiter", '◀');
    assert!(paint(&mut app, 80, 24).contains("◀  Pipe (|)  ▶"));
    key(&mut app, Right);
    assert!(paint(&mut app, 80, 24).contains("◀  Comma (,)  ▶"));
    click_choice(&mut app, 120, 34, "Delimiter", '▶');
    assert!(paint(&mut app, 120, 34).contains("◀  Semicolon (;)  ▶"));
}

fn review(path: &std::path::Path) -> App {
    std::fs::write(path, "001;first\n002;second\n").unwrap();
    let mut app = query_fixture("PROD");
    app.sources[0].login = |_| panic!("Unexpected connection");
    app.focus(Pane::Objects);
    paint(&mut app, 80, 24);
    click(&mut app, NewCsv);
    app.input(Event::Paste(path.to_string_lossy().into()));
    key(&mut app, Tab);
    key(&mut app, Tab);
    app.input(Event::Paste("New]Items".into()));
    key(&mut app, Tab);
    assert_no_modified_arrow_actions(&mut app, [Left, Right]);
    key(&mut app, Left);
    assert!(paint(&mut app, 80, 24).contains("◀  Pipe (|)  ▶"));
    key(&mut app, Right);
    assert!(paint(&mut app, 80, 24).contains("◀  Comma (,)  ▶"));
    key(&mut app, Char(' '));
    key(&mut app, Tab);
    key(&mut app, Right);
    assert!(matches!(&app.dialog, Some(Dialog::NewCsv(p)) if p.header));
    key(&mut app, Char(' '));
    key(&mut app, Enter);
    settle(&mut app);
    let screen = paint(&mut app, 80, 24);
    assert!(
        screen.contains("Column1") && screen.contains("nvarchar(3)") && screen.contains("001"),
        "{screen}"
    );
    assert_no_modified_arrow_actions(&mut app, [Left, Right]);
    for (code, column) in [(Right, 1), (Right, 1), (Left, 0), (Down, 1), (Up, 0)] {
        key(&mut app, code);
        assert!(matches!(&app.dialog, Some(Dialog::NewCsv(p)) if p.selected == column));
    }
    click(&mut app, CsvCommand(C::Select(1)));
    key(&mut app, Enter);
    ctrl(&mut app, 'u');
    app.input(Event::Paste("note".into()));
    key(&mut app, Tab);
    ctrl(&mut app, 'u');
    app.input(Event::Paste("nvarchar(45)".into()));
    key(&mut app, Tab);
    key(&mut app, Char(' '));
    key(&mut app, Enter);
    paint(&mut app, 80, 24);
    let review_button = find(&app, CsvCommand(C::Review));
    key(&mut app, Char('r'));
    settle(&mut app);
    let screen = paint(&mut app, 80, 24);
    assert!(find(&app, CsvCommand(C::Create)).right() <= review_button.x);
    for expected in [
        "PROD",
        "radverk_test",
        "2 rows",
        "[dbo].[New]]Items]",
        "[note] nvarchar(45) NULL",
        "y Create table",
    ] {
        assert!(screen.contains(expected), "{screen}");
    }
    app
}

#[test]
fn csv_create_requires_a_fresh_review_after_validation_or_resize() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("example.csv");
    let mut app = review(&path);
    key(&mut app, Enter);
    key(&mut app, Char('r'));
    settle(&mut app);
    std::fs::write(&path, "changed").unwrap();
    key(&mut app, Char('y'));
    assert!(!app.busy());
    assert!(paint(&mut app, 80, 24).contains("y Create table"));
    app.input(Event::Resize(120, 34));
    app.act(CsvCommand(C::Create));
    assert!(!app.busy());
    paint(&mut app, 120, 34);
    click(&mut app, CsvCommand(C::Create));
    settle(&mut app);
    assert!(paint(&mut app, 120, 34).contains("CSV changed"));
}

#[test]
fn csv_create_requires_confirmation_and_rechecks_profile() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = review(&dir.path().join("example.csv"));
    app.input(Event::Paste("y".into()));
    ctrl(&mut app, 'y');
    app.input(Event::Key(KeyEvent::new_with_kind(
        Char('y'),
        Mods::empty(),
        crossterm::event::KeyEventKind::Repeat,
    )));
    assert!(!app.busy());
    key(&mut app, Enter);
    assert!(paint(&mut app, 80, 24).contains("Validate & review"));
    key(&mut app, Char('r'));
    settle(&mut app);
    app.sources[0].profile.database = "other".into();
    key(&mut app, Char('y'));
    assert!(app.dialog.is_none() && !app.busy() && app.notice.contains("Profile changed"));
}

#[test]
fn csv_create_rejects_changes_before_connecting() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("example.csv");
    let mut app = review(&path);
    std::fs::write(path, "changed").unwrap();
    click(&mut app, CsvCommand(C::Create));
    settle(&mut app);
    assert!(paint(&mut app, 80, 24).contains("CSV changed"));
    key(&mut app, Esc);
    assert!(app.dialog.is_none());
}

#[test]
fn template_restores_skips_but_never_contains_samples_or_replaces_a_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("input.csv");
    let mut app = review(&path);
    key(&mut app, Esc);
    key(&mut app, Char('x'));
    key(&mut app, F(3));
    settle(&mut app);
    let file = path.with_extension("csv.create.json");
    let saved = std::fs::read_to_string(&file).unwrap();
    assert!(!saved.contains("first") && !saved.contains("New]Items"));
    key(&mut app, Char('x'));
    key(&mut app, F(3));
    settle(&mut app);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), saved);
    key(&mut app, F(4));
    settle(&mut app);
    assert!(
        matches!(&app.dialog,Some(Dialog::NewCsv(p)) if p.table.columns[1].dropped && p.error.contains("Loaded")),
        "{}",
        paint(&mut app, 100, 30)
    );
}
