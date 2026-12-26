use super::*;

#[test]
fn row_commands_cannot_write_editor_results_or_replay_failed_reads() {
    let mut app = query_fixture("PROD");
    app.focus(Pane::Results);
    for command in [Char('i'), Delete] {
        key(&mut app, command);
        assert!(app.dialog.is_none() && !app.busy());
        assert!(app.notice.contains("Read-only grid"));
    }
    app.sources[0].login = |_| Err("Synthetic read failure".into());
    let tab = app.active();
    tab.preview = true;
    tab.cell.object = Some(radverk::db::Object {
        schema: "dbo".into(),
        name: "Items".into(),
        kind: radverk::db::Kind::Table,
        columns: vec![],
    });
    tab.cell.pending = Some(crate::workspace::start(|| {
        Ok(crate::cell::Applied::Deleted)
    }));
    settle(&mut app);
    assert!(
        app.tab()
            .cell
            .message()
            .contains("Committed. Reload failed.")
    );
    app.act(Results);
    app.act(InsertRow);
    assert!(app.notice.contains("Committed. Reload failed."));
    app.act(Export);
    assert!(app.dialog.is_none() && !app.busy());
    app.act(Reload);
    settle(&mut app);
    assert!(
        app.tab()
            .cell
            .message()
            .contains("Committed. Reload failed.")
    );
}

#[test]
fn failed_preview_retries_preserve_an_unknown_write_outcome() {
    use radverk::db::{Kind, Object};
    let mut app = query_fixture("DEV");
    app.sources[0].login = |_| Err("Synthetic read failure".into());
    let tab = app.active();
    tab.preview = true;
    tab.cell.object = Some(Object {
        schema: "dbo".into(),
        name: "Items".into(),
        kind: Kind::Table,
        columns: vec![],
    });
    tab.cell.pending = Some(crate::workspace::start(|| Err("Outcome unknown.".into())));
    settle(&mut app);
    for _ in 0..2 {
        app.act(Reload);
        settle(&mut app);
        let screen = paint(&mut app, 80, 24);
        assert!(screen.contains("Synthetic read failure") && screen.contains("Outcome unknown."));
        assert!(!screen.contains("Committed"));
        app.act(Results);
        assert_eq!(app.tab().editable().unwrap_err(), "Outcome unknown.".into());
    }
}

#[test]
#[ignore = "requires scripts/test-mssql.py"]
fn isolated_rows() {
    let mut app = isolated_app();
    let wait = |app: &mut App, action: &str| {
        eprint!("TIMING  App {action} ");
        let start = Instant::now();
        settle(app);
        eprintln!("{:?}", start.elapsed());
    };
    app.act(Target(1));
    wait(&mut app, "target");
    let i = app.sources[1].fixture_row("rowitems");
    app.act(Preview(i));
    wait(&mut app, "preview");
    assert!(app.tab().grid.rows.is_empty());
    let sql = app.tab().editor.text();
    key(&mut app, Delete);
    assert_eq!(app.notice, "No selected row.");
    let insert = |app: &mut App, name: &str| {
        paint(app, 80, 24);
        click(app, InsertRow);
        key(app, Enter);
        assert!(paint(app, 80, 24).contains("required column"));
        app.input(Event::Paste("bad\nvalue".into()));
        assert!(paint(app, 80, 24).contains("Paste a single value"));
        app.input(Event::Paste(name.into()));
        key(app, Tab);
        key(app, Char('4'));
        ctrl(app, 'd');
        key(app, Tab);
        ctrl(app, 'n');
        let form = paint(app, 80, 24);
        assert!(form.contains("DEFAULT") && form.contains("NULL"));
        click(app, Confirm);
        key(app, Char('y')); // No approval before the review has been painted.
        let review = paint(app, 80, 24);
        assert!(
            review.contains("PROD · fixture") && review.contains("INSERT INTO [dbo].[RowItems]")
        );
        assert!(review.contains(name) && review.contains("y  Insert"));
    };
    insert(&mut app, "Cancelled");
    key(&mut app, F(5));
    app.input(Event::Paste("y".into()));
    key(&mut app, Enter);
    assert!(app.dialog.is_none() && !app.busy());
    insert(&mut app, "Wrong target");
    app.sources[1].profile.database = "other".into();
    key(&mut app, Char('y'));
    assert!(app.notice.contains("Nothing sent") && !app.busy());
    app.sources[1].profile.database = "radverk_test".into();
    for name in ["First", "Second"] {
        insert(&mut app, name);
        click(&mut app, Confirm);
        app.act(Quit);
        assert!(!app.quit && app.tab().cell.pending.is_some());
        assert!(matches!(app.dialog, Some(Dialog::Discard(true))));
        key(&mut app, Esc);
        wait(&mut app, "insert");
        assert!(app.notice.contains("Inserted one row"), "{}", app.notice);
    }
    assert_eq!(app.tab().grid.rows.len(), 2);
    let source = app.current;
    app.active().grid.select(0, 1, false);
    key(&mut app, Char('D'));
    let page = paint(&mut app, 80, 24);
    assert!(
        page.contains("Insert row") && page.contains("First"),
        "{page}"
    );
    key(&mut app, Esc);
    assert!(paint(&mut app, 80, 24).contains("Unsaved changes"));
    key(&mut app, Esc);
    assert!(app.dialog.is_none() && !app.busy());
    key(&mut app, Char('D'));
    key(&mut app, Enter);
    settle(&mut app);
    assert!(paint(&mut app, 80, 24).contains("F6 SQL template"));
    key(&mut app, F(6));
    assert_ne!(app.current, source);
    let script = app.tab().editor.text();
    assert!(
        script.contains("INSERT INTO [dbo].[RowItems]")
            && !script.contains("First")
            && script.contains("@P1")
    );
    assert!(app.tab().last_sql.is_empty() && app.tab().file.is_none() && !app.busy());
    app.act(Switch(source));
    app.focus(Pane::Results);
    assert_eq!(app.tab().grid.rows.len(), 2);
    app.act(Sort(0));
    app.act(Sort(0));
    app.active().grid.select(0, 1, false);
    key(&mut app, Delete);
    wait(&mut app, "delete review");
    let review = paint(&mut app, 80, 24);
    assert!(
        review.contains("DELETE FROM") && review.contains("Second") && !review.contains("First")
    );
    app.active().grid.select(1, 1, false);
    key(&mut app, Char('y'));
    assert!(app.notice.contains("Nothing sent") && !app.busy());
    app.active().grid.select(0, 1, false);
    app.active().grid.select(1, 1, true);
    key(&mut app, Delete);
    assert!(app.dialog.is_none() && app.notice.contains("single cell"));
    app.active().grid.select(0, 1, false);
    key(&mut app, Char('f'));
    app.input(Event::Paste("Second".into()));
    key(&mut app, Enter);
    wait(&mut app, "filter");
    assert_eq!(app.tab().grid.rows.len(), 1);
    paint(&mut app, 80, 24);
    click(&mut app, DeleteRow);
    wait(&mut app, "filtered delete review");
    paint(&mut app, 79, 24);
    key(&mut app, Char('y'));
    assert!(paint(&mut app, 80, 24).contains("Confirm row deletion"));
    let approval = find(&app, Confirm);
    assert!(approval.right() <= 80 - 12);
    key(&mut app, Char('y'));
    wait(&mut app, "delete");
    assert!(app.tab().grid.rows.is_empty());
    assert!(app.notice.contains("Deleted one row"));
    key(&mut app, Char('f'));
    ctrl(&mut app, 'r');
    wait(&mut app, "reload");
    assert_eq!(app.tab().grid.rows.len(), 1);
    assert_eq!(app.tab().grid.rows[0][1].raw(), "First");
    assert_eq!(app.tab().editor.text(), sql);
    assert!(app.history.is_empty());
}
