use super::*;

#[test]
#[ignore = "requires scripts/test-mssql.py"]
fn isolated_csv() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rows.csv");
    let mut app = isolated_app();
    app.act(Target(1));
    settle(&mut app);
    let i = app.sources[1].fixture_row("transfer");
    app.act(Preview(i));
    settle(&mut app);
    let original = app.tab().grid.rows.len();
    let sql = app.tab().editor.text();
    app.act(Target(0));
    settle(&mut app);
    app.focus(Pane::Results);
    fs::write(&path, "external,ignored,n]ote\n10,private,First").unwrap();
    app.act(ImportCsv);
    app.input(Event::Paste(path.to_string_lossy().into()));
    use crate::csv_create::Command as C;
    paint(&mut app, 80, 24);
    click(&mut app, CsvCommand(C::Map));
    settle(&mut app);
    assert!(paint(&mut app, 80, 24).contains("external"));
    click(&mut app, CsvCommand(C::Destination(true)));
    paint(&mut app, 80, 24);
    click(&mut app, CsvCommand(C::Template(true)));
    settle(&mut app);
    assert!(
        !fs::read_to_string(path.with_extension("csv.append.json"))
            .unwrap()
            .contains("private")
    );
    key(&mut app, Char('x'));
    paint(&mut app, 80, 24);
    click(&mut app, CsvCommand(C::Template(false)));
    settle(&mut app);
    key(&mut app, Enter);
    settle(&mut app);
    let screen = paint(&mut app, 100, 30);
    assert!(
        screen.contains("First") && !screen.contains("private"),
        "{screen}"
    );
    key(&mut app, Esc);
    let review = |app: &mut App| {
        fs::write(&path, "id,n]ote\r\n10,First\r\n11,Second\r\n").unwrap();
        paint(app, 80, 24);
        click(app, ImportCsv);
        app.input(Event::Paste(path.to_string_lossy().into()));
        let screen = paint(app, 80, 24);
        assert!(screen.contains("Import CSV") && screen.contains("PROD"));
        let review = find(app, Confirm);
        click(app, Confirm);
        settle(app);
        key(app, Char('y'));
        let screen = paint(app, 80, 24);
        assert!(
            screen.contains("Append 2 rows")
                && screen.contains("PROD · fixture")
                && screen.contains("First"),
            "{screen}"
        );
        assert!(find(app, Confirm).x >= review.right());
    };
    review(&mut app);
    app.input(Event::Paste("y".into()));
    key(&mut app, F(5));
    key(&mut app, Enter);
    assert!(!app.busy() && app.dialog.is_none());
    review(&mut app);
    app.sources[1].profile.database = "other".into();
    click(&mut app, Confirm);
    assert!(app.notice.contains("Nothing sent") && !app.busy());
    app.sources[1].profile.database = "radverk_test".into();
    review(&mut app);
    fs::write(&path, "id\n12\n").unwrap();
    key(&mut app, Char('y'));
    settle(&mut app);
    assert!(app.tab().cell.message().contains("CSV changed"));
    app.act(Reload);
    settle(&mut app);
    assert_eq!(app.tab().grid.rows.len(), original);
    review(&mut app);
    click(&mut app, Confirm);
    app.act(Quit);
    assert!(!app.quit && app.tab().cell.pending.is_some());
    assert!(matches!(app.dialog, Some(Dialog::Discard(true))));
    key(&mut app, Esc);
    settle(&mut app);
    assert_eq!(
        app.tab().grid.rows.len(),
        original + 2,
        "{}",
        app.tab().cell.message()
    );
    assert_eq!(app.tab().editor.text(), sql);
    assert!(app.history.is_empty());
    assert_eq!(app.tab().grid.rows.last().unwrap()[1].raw(), "Second");
    let index = app.sources[0].fixture_row("readonlytest");
    app.act(Preview(index));
    settle(&mut app);
    key(&mut app, Char('c'));
    assert!(app.dialog.is_none());
    assert_eq!(app.notice, "No INSERT permission.");
}
