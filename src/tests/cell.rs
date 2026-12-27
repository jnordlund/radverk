use super::*;

#[test]
#[ignore = "requires scripts/test-mssql.py"]
fn isolated_cell_workflow() {
    let mut app = isolated_app();
    app.input(Event::Paste("SELECT 99;\nSELECT 7;".into()));
    paint(&mut app, 120, 34);
    let rect = find(&app, Editor);
    mouse(&mut app, Mouse::Down(L), rect.x, rect.y + 1);
    mouse(&mut app, Mouse::Drag(L), rect.x + 9, rect.y + 1);
    mouse(&mut app, Mouse::Up(L), rect.x + 9, rect.y + 1);
    app.act(Target(1));
    settle(&mut app);
    app.act(Focus(Pane::Editor));
    for by_mouse in [false, true] {
        assert!(paint(&mut app, 80, 24).contains("DEV / radverk_test"));
        if by_mouse {
            click(&mut app, Run)
        } else {
            key(&mut app, F(5))
        }
        assert!(app.dialog.is_none());
        settle(&mut app);
        assert_eq!(app.tab().last_sql, "SELECT 7;");
        assert_eq!(app.tab().grid.copy().as_deref(), Some("7"));
    }
    let i = app.sources[1].fixture_row("probe");
    app.table = i;
    app.act(Focus(Pane::Objects));
    paint(&mut app, 120, 34);
    // Expansion can move the object. A double-click stays at one position.
    let target = find(&app, Table(i));
    click(&mut app, Table(i));
    paint(&mut app, 120, 34);
    mouse(&mut app, Mouse::Down(L), target.x, target.y);
    mouse(&mut app, Mouse::Up(L), target.x, target.y);
    settle(&mut app);
    assert!(app.tab().preview && app.dialog.is_none());
    assert!(paint(&mut app, 80, 24).contains("PROD / radverk_test"));
    assert_eq!(app.tab().grid.rows.len(), 1);
    assert_eq!(app.tab().grid.rows[0][1].raw(), "0");
    key(&mut app, Char('e'));
    assert!(app.notice.contains("key"));
    key(&mut app, Right);
    paint(&mut app, 120, 34);
    let r = find(&app, Cell(0, 1));
    for _ in 0..2 {
        mouse(&mut app, Mouse::Down(L), r.x, r.y);
        mouse(&mut app, Mouse::Up(L), r.x, r.y);
    }
    assert!(matches!(app.dialog, Some(Dialog::Cell(_))));
    ctrl(&mut app, 'u');
    key(&mut app, Char('5'));
    key(&mut app, Esc);
    assert!(paint(&mut app, 80, 24).contains("Unsaved changes"));
    key(&mut app, F(3));
    key(&mut app, Esc);
    assert!(app.dialog.is_none() && !app.busy());
    let review = |app: &mut App| {
        paint(app, 80, 24);
        click(app, Edit);
        assert!(matches!(app.dialog, Some(Dialog::Cell(_))));
        ctrl(app, 'u');
        app.input(Event::Paste("37".into()));
        key(app, Enter);
        let screen = paint(app, 80, 24);
        assert!(
            screen.contains("PROD")
                && screen.contains("[id]")
                && screen.contains("UPDATE [dbo].[Probe]")
                && screen.contains("37"),
            "{screen}"
        );
    };
    review(&mut app);
    ctrl(&mut app, 'y');
    key(&mut app, F(5));
    key(&mut app, Enter);
    assert!(app.dialog.is_none() && !app.busy());
    review(&mut app);
    app.sources[1].profile.database = "changed".into();
    key(&mut app, Char('y'));
    assert!(app.notice.contains("Nothing sent") && !app.busy());
    app.sources[1].profile.database = "radverk_test".into();
    review(&mut app);
    app.active().grid.select(0, 0, false);
    key(&mut app, Char('y'));
    assert!(app.notice.contains("Nothing sent") && !app.busy());
    app.act(Focus(Pane::Objects));
    key(&mut app, Char('v'));
    settle(&mut app);
    assert!(app.tab().preview && app.dialog.is_none());
    assert_eq!(app.tab().grid.rows[0][1].raw(), "0");
    key(&mut app, Right);
    review(&mut app);
    click(&mut app, Confirm);
    app.act(Quit);
    assert!(!app.quit && app.tab().cell.pending.is_some());
    assert!(matches!(app.dialog, Some(Dialog::Discard(true))));
    key(&mut app, Esc);
    settle(&mut app);
    assert_eq!(
        app.tab().grid.rows[0][1].raw(),
        "37",
        "{}",
        app.tab().cell.message()
    );
    key(&mut app, F(5));
    assert!(matches!(app.dialog, Some(Dialog::Approve(_))));
    key(&mut app, Esc);
    assert!(app.tab().query.session.is_none() && app.tab().preview);
    key(&mut app, F(5));
    paint(&mut app, 80, 24);
    key(&mut app, Char('y'));
    settle(&mut app);
    assert_eq!(app.tab().grid.rows[0][1].raw(), "37");
    key(&mut app, Char('e'));
    assert!(app.notice.contains("Read-only"));
    app.act(Switch(1));
    app.act(Focus(Pane::Results));
    key(&mut app, Right);
    review(&mut app);
    key(&mut app, Char('y'));
    settle(&mut app);
    assert!(app.tab().grid.messages && app.tab().cell.message().contains("changed"));
    assert_eq!(app.tab().grid.rows[0][1].raw(), "0");
    assert!(app.tab().editable().is_err());
    app.select_target(0);
    paint(&mut app, 80, 24);
    click(&mut app, Reload);
    settle(&mut app);
    assert_eq!(app.tab().target, 1);
    assert_eq!(app.tab().grid.rows[0][1].raw(), "37");
    assert!(!app.tab().grid.messages);
    app.act(Switch(0));
    assert_eq!(app.tab().editor.selected().as_deref(), Some("SELECT 7;"));
}

#[test]
#[ignore = "requires scripts/test-mssql.py"]
fn isolated_cell_reload() {
    let mut app = isolated_app();
    app.select_target(1);
    let index = app.sources[1].fixture_row("reloadtest");
    app.act(Preview(index));
    settle(&mut app);
    key(&mut app, Right);
    assert_eq!(app.tab().grid.copy().as_deref(), Some("123"));
    key(&mut app, Char('e'));
    ctrl(&mut app, 'u');
    app.input(Event::Paste("saved".into()));
    key(&mut app, Enter);
    assert!(paint(&mut app, 80, 24).contains("UPDATE [dbo].[ReloadTest]"));
    click(&mut app, Confirm);
    settle(&mut app);

    // The non-persisted computed column fails only on SELECT *. Verify
    // the committed value independently through the original DEV tab.
    let warning = "Committed. Reload failed.";
    let screen = paint(&mut app, 80, 24);
    assert!(
        screen.contains(warning) && !screen.contains("Outcome unknown"),
        "{screen}"
    );
    assert!(app.tab().grid.messages);
    app.act(Switch(0));
    app.active().editor = crate::editor::Editor::new("SELECT note FROM dbo.ReloadTest WHERE id=1;");
    app.act(Run);
    settle(&mut app);
    assert_eq!(app.tab().grid.copy().as_deref(), Some("saved"));

    app.act(Switch(1));
    app.act(Focus(Pane::Results));
    key(&mut app, Char('r'));
    settle(&mut app);
    let screen = paint(&mut app, 80, 24);
    assert!(
        screen.contains(warning) && screen.contains("Preview failed"),
        "{screen}"
    );
    app.act(Results);
    assert_eq!(app.tab().grid.copy().as_deref(), Some("123"));
    key(&mut app, Char('e'));
    assert!(app.dialog.is_none() && app.notice.contains(warning));
    app.act(Export);
    assert!(app.dialog.is_none());
    app.act(Messages);

    // Restore readability without changing the edited field.
    app.act(Switch(0));
    app.active().editor =
        crate::editor::Editor::new("UPDATE dbo.ReloadTest SET skip_check=1 WHERE id=1;");
    app.act(Run);
    settle(&mut app);
    app.act(Switch(1));
    paint(&mut app, 80, 24);
    click(&mut app, Reload);
    settle(&mut app);
    assert_eq!(app.tab().target, 1);
    assert_eq!(app.tab().grid.rows[0][1].raw(), "saved");
    assert_eq!(app.tab().grid.rows[0][2].raw(), "1");
    assert!(!app.tab().grid.messages);
    key(&mut app, Right);
    assert!(app.tab().editable().is_ok());
    app.act(Messages);
    assert!(!paint(&mut app, 80, 24).contains(warning));
}

#[test]
#[ignore = "requires scripts/test-mssql.py"]
fn isolated_multiple_columns() {
    let mut app = isolated_app();
    app.act(Target(1));
    settle(&mut app);
    let preview = |a: &mut App, name: &str| {
        let i = a.sources[1].fixture_row(name);
        a.act(Preview(i));
        settle(a);
        a.focus(Pane::Results);
    };
    preview(&mut app, "linkroot");
    key(&mut app, End);
    app.active().grid.select(2, 0, false);
    preview(&mut app, "linkchild");
    app.active().grid.select(0, 1, false);
    key(&mut app, Char('e'));
    key(&mut app, F(4));
    key(&mut app, Enter);
    let screen = paint(&mut app, 120, 34);
    assert!(
        screen.contains("Unused") && screen.contains("[owner]") && screen.contains("[ref]"),
        "{screen}"
    );
    key(&mut app, Esc);
    assert!(!app.busy());
    preview(&mut app, "plain");
    let other = app.current;
    preview(&mut app, "plain");
    let stage = |a: &mut App, value: &str| {
        a.active().grid.select(0, 1, false);
        key(a, Char('e'));
        ctrl(a, 'u');
        a.input(Event::Paste(value.into()));
        paint(a, 80, 24);
        click(a, crate::rows::Command::RowField(1));
        a.input(Event::Paste("bad".into()));
        key(a, Enter);
        assert!(paint(a, 80, 24).contains("Invalid value"));
        ctrl(a, 'z');
        ctrl(a, 'u');
        a.input(Event::Paste("42".into()));
        key(a, Enter);
        let review = paint(a, 120, 34);
        assert!(
            review.contains("[note]=@P2, [qty]=@P3") && review.contains(value),
            "{review}"
        );
    };
    stage(&mut app, "first");
    key(&mut app, Char('y'));
    settle(&mut app);
    assert_eq!(app.tab().grid.rows[0][1].raw(), "first");
    assert_eq!(app.tab().grid.rows[0][2].raw(), "42");
    app.act(Switch(other));
    app.focus(Pane::Results);
    stage(&mut app, "second");
    key(&mut app, Char('y'));
    settle(&mut app);
    assert!(app.tab().cell.message().contains("changed"));
    app.act(Reload);
    settle(&mut app);
    assert_eq!(app.tab().grid.rows[0][1].raw(), "first");
}

#[test]
#[ignore = "requires scripts/test-mssql.py"]
fn isolated_visible_edit_fields() {
    let mut app = isolated_app();
    app.act(Target(1));
    settle(&mut app);
    for name in ["linkroot", "linkchild"] {
        let i = app.sources[1].fixture_row(name);
        app.act(Preview(i));
        settle(&mut app);
        app.focus(Pane::Results);
        if name == "linkroot" {
            app.active().grid.select(2, 0, false);
        }
    }
    let child = app.current;
    let parent = child - 1;
    for (tab, hidden) in [(child, 2), (child, 1), (parent, 0), (parent, 1)] {
        app.tabs[tab].grid.toggle_column(hidden).unwrap();
        let col = if tab == child && hidden == 1 { 2 } else { 1 };
        app.active().grid.select(0, col, false);
        let original = app.tab().grid.rows[0][col].raw();
        for by_mouse in [false, true] {
            if by_mouse {
                paint(&mut app, 120, 34);
                let r = find(&app, Cell(0, col));
                for _ in 0..2 {
                    mouse(&mut app, Mouse::Down(L), r.x, r.y);
                    mouse(&mut app, Mouse::Up(L), r.x, r.y);
                }
            } else {
                key(&mut app, Char('e'));
            }
            assert!(matches!(app.dialog, Some(Dialog::Cell(_))));
            if tab == child {
                for direction in [Tab, BackTab] {
                    key(&mut app, direction);
                    assert!(matches!(&app.dialog, Some(Dialog::Cell(d)) if d.text == original));
                }
            }
            if by_mouse {
                ctrl(&mut app, 'u');
                app.input(Event::Paste("42".into()));
            }
            assert!(!paint(&mut app, 120, 34).contains("F4 Related"));
            if by_mouse {
                click(&mut app, crate::rows::Command::UseRelated);
            } else {
                key(&mut app, F(4));
            }
            let expected = if by_mouse { "42" } else { &original };
            assert!(
                matches!(&app.dialog, Some(Dialog::Cell(d)) if !d.error.is_empty() && d.text == expected)
            );
            key(&mut app, Enter);
            if by_mouse {
                let review = paint(&mut app, 120, 34);
                assert!(matches!(app.dialog, Some(Dialog::Write(_))));
                assert!(
                    review.contains("42") && !review.contains("Unused"),
                    "{review}"
                );
            } else {
                assert!(matches!(app.dialog, Some(Dialog::Cell(_))));
            }
            key(&mut app, Esc);
            assert!(app.dialog.is_none() && !app.busy());
        }
        app.tabs[tab].grid.toggle_column(hidden).unwrap();
    }
    app.active().grid.select(0, 1, false);
    key(&mut app, Char('e'));
    assert!(paint(&mut app, 120, 34).contains("F4 Related"));
    click(&mut app, crate::rows::Command::UseRelated);
    key(&mut app, Enter);
    let review = paint(&mut app, 120, 34);
    assert!(review.contains("Unused") && review.contains("[owner]") && review.contains("[ref]"));
    key(&mut app, Esc);
    assert!(app.dialog.is_none() && !app.busy());
}
