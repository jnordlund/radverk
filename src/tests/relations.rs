use super::*;

#[test]
fn self_reference_prioritizes_the_selected_column_and_retries_only_the_related_read() {
    use radverk::{
        db::{
            Kind, Object,
            schema::{Catalog, Relation},
        },
        grid::{Column, Grid, Value},
    };
    let mut app = query_fixture("PROD");
    let obj = Object {
        schema: "org".into(),
        name: "Staff".into(),
        kind: Kind::Table,
        columns: vec![
            ("id".into(), "int PK".into()),
            ("manager".into(), "int FK".into()),
        ],
    };
    let catalog = Catalog {
        omitted_identifiers: false,
        descriptions: Default::default(),
        objects: vec![obj.clone()],
        relations: vec![Relation {
            parent: 0,
            referenced: 0,
            protected: false,
            columns: vec![("manager".into(), "id".into())],
        }],
    };
    app.sources[0].install(catalog.clone());
    app.sources[0].login = |_| Err("Synthetic failure".into());
    app.focus(Pane::Results);
    let tab = app.active();
    tab.cell.object = Some(obj);
    tab.preview = true;
    tab.status = Status::TablePreview;
    tab.grid = Grid::new(
        vec![
            Column::new("id", "int PK", 12),
            Column::new("manager", "int FK", 12),
        ],
        vec![vec![Value::Number(12), Value::Number(7)]],
    );
    key(&mut app, Char('l'));
    let screen = paint(&mut app, 80, 24);
    assert!(screen.find("Children").unwrap() < screen.find("Parent").unwrap());
    assert!(screen.contains("id → manager") && screen.contains("manager → id"));
    key(&mut app, Char('/'));
    app.input(Event::Paste("nonexistent".into()));
    assert!(paint(&mut app, 80, 24).contains("No matching relationships"));
    key(&mut app, Enter);
    assert_eq!(app.tabs.len(), 1);
    key(&mut app, Esc);
    key(&mut app, F(2));
    assert!(!paint(&mut app, 80, 24).contains("id → manager"));
    key(&mut app, F(2));
    key(&mut app, F(2));
    key(&mut app, Down);
    app.sources[0].install(catalog.clone());
    key(&mut app, Enter);
    assert!(paint(&mut app, 80, 24).contains("Schema changed"));
    key(&mut app, Esc);
    let mut masked = catalog.clone();
    masked.relations[0].protected = true;
    app.sources[0].install(masked);
    key(&mut app, Char('l'));
    key(&mut app, Enter);
    assert!(paint(&mut app, 80, 24).contains("masked or encrypted key"));
    for n in 3..=6 {
        key(&mut app, F(n));
        assert!(paint(&mut app, 80, 24).contains("masked or encrypted key"));
    }
    key(&mut app, Esc);
    assert!(!app.busy() && app.tabs.len() == 1);
    app.sources[0].install(catalog.clone());
    key(&mut app, Char('l'));
    key(&mut app, F(3));
    let old = app.sources[0].profile.clone();
    app.sources[0].profile.database = "Other".into();
    settle(&mut app);
    assert!(paint(&mut app, 80, 24).contains("Schema changed"));
    key(&mut app, F(5));
    assert!(paint(&mut app, 80, 24).contains("Schema changed"));
    assert_eq!(app.tabs.len(), 1);
    key(&mut app, Esc);
    app.sources[0].profile = old;
    app.sources[0].install(catalog);
    key(&mut app, Right);
    key(&mut app, Char('l'));
    let screen = paint(&mut app, 80, 24);
    assert!(screen.find("Parent").unwrap() < screen.find("Children").unwrap());
    key(&mut app, Enter);
    settle(&mut app);
    assert_eq!(app.tab().cell.read_error, Some("Synthetic failure"));
    assert!(app.tab().last_sql.contains("WHERE [id] = N'7'"));
    assert_eq!(app.tab().cell.page.filters[0].value, "7");
    key(&mut app, Char('r'));
    settle(&mut app);
    assert_eq!(app.tab().cell.page.filters.len(), 1);
    assert_eq!(app.tab().cell.page.filters[0].value, "7");
    key(&mut app, Char('b'));
    assert_eq!(app.current, 0);
    assert_eq!(app.tab().grid.col, 1);
}

#[test]
#[ignore = "requires scripts/test-mssql.py"]
fn isolated_relations() {
    let mut app = isolated_app();
    app.act(Target(1));
    settle(&mut app);
    let i = app.sources[1].fixture_row("linkchild");
    app.table = i;
    app.focus(Pane::Objects);
    key(&mut app, F(4));
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("nvarchar (30) FK NULL"), "{screen}");
    key(&mut app, Esc);
    key(&mut app, Char('j'));
    key(&mut app, Enter);
    assert!(
        app.tab()
            .editor
            .text()
            .contains("ON [a].[owner] = [b].[tenant] AND [a].[ref] = [b].[co]]de]")
    );
    assert!(app.tab().last_sql.is_empty() && app.tab().query.session.is_none());
    assert_eq!(app.tab().target, 1);
    app.focus(Pane::Objects);
    app.act(Preview(i));
    settle(&mut app);
    let original = app.tab().id;
    app.select_target(0);
    // Follow the visible row after local sorting, not the same physical offset.
    app.act(Sort(0));
    app.act(Sort(0));
    app.active().grid.row = 0;
    assert_eq!(
        app.tab().grid.rows[app.tab().grid.visible[0]][0].raw(),
        "40"
    );
    let count = app.tabs.len();
    key(&mut app, Char('l'));
    key(&mut app, Enter);
    assert!(paint(&mut app, 80, 24).contains("key column is SQL NULL"));
    assert_eq!(app.tabs.len(), count);
    assert!(!app.busy());
    key(&mut app, Esc);
    key(&mut app, Down);
    app.active().grid.filter = "Malmö".into();
    app.active().grid.refresh();
    assert_eq!(app.tab().grid.visible.len(), 3);
    key(&mut app, End);
    let grid = &app.tab().grid;
    assert_eq!(grid.rows[grid.visible[grid.row]][0].raw(), "10");
    app.active().editor.insert("-- keep this draft\n");
    let draft = app.tab().editor.text();
    paint(&mut app, 80, 24);
    click(&mut app, Relations);
    assert!(paint(&mut app, 80, 24).contains("owner → tenant, ref → co]de"));
    let saved = app.current;
    click(&mut app, crate::relations::Command::Sample(false));
    settle(&mut app);
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("tenant=1"), "{screen}");
    key(&mut app, F(4));
    settle(&mut app);
    assert!(paint(&mut app, 80, 24).contains("Matching rows · 1"));
    assert_eq!(app.tab().id, original);
    assert_eq!(app.tab().editor.text(), draft);
    key(&mut app, F(5));
    assert!(
        app.tab()
            .editor
            .text()
            .contains("ON [a].[owner] = [b].[tenant]\n   AND [a].[ref] = [b].[co]]de]")
    );
    assert!(!app.tab().editor.text().contains("Malmö"));
    assert_eq!(app.tab().target, 1);
    assert!(app.tab().editor.dirty() && app.tab().last_sql.is_empty() && !app.busy());
    app.act(Switch(saved));
    app.focus(Pane::Results);
    key(&mut app, Char('l'));
    paint(&mut app, 80, 24);
    click(&mut app, FollowRelation(0));
    settle(&mut app);
    assert_eq!(app.tab().target, 1);
    assert_eq!(app.tab().origin, Some(original));
    assert_eq!(app.tab().grid.rows.len(), 1);
    assert_eq!(app.tab().grid.rows[0][0].raw(), "1");
    assert!(
        app.tab()
            .last_sql
            .contains("WHERE [tenant] = N'1'\n  AND [co]]de] = N'Malmö''s'")
    );
    assert_eq!(app.tab().editor.text(), app.tab().last_sql);
    let parent = app.tab().id;
    key(&mut app, Char('l'));
    key(&mut app, F(4));
    settle(&mut app);
    assert!(paint(&mut app, 80, 24).contains("Matching rows · 2"));
    key(&mut app, Enter);
    settle(&mut app);
    assert_eq!(app.tab().target, 1);
    assert_eq!(app.tab().grid.rows.len(), 2);
    assert_eq!(app.tab().grid.rows[0][0].raw(), "10");
    assert_eq!(app.tab().grid.rows[1][0].raw(), "30");
    assert_eq!(app.tab().origin, Some(parent));
    key(&mut app, Char('r'));
    settle(&mut app);
    for action in [Edit, DeleteRow, InsertRow, ImportCsv] {
        app.act(action);
        assert!(app.dialog.is_none() && !app.busy(), "{action:?}");
    }
    key(&mut app, F(5));
    assert!(matches!(app.dialog, Some(Dialog::Approve(_))));
    key(&mut app, Esc);
    let related = app.current;
    key(&mut app, Char('l'));
    key(&mut app, F(10));
    let joined = app.tab().editor.text();
    assert!(joined.contains("JOIN [dbo].[LinkRoot] AS [b]"), "{joined}");
    assert!(joined.contains("JOIN [dbo].[LinkChild] AS [t3]\n    ON [b].[tenant] = [t3].[owner]\n   AND [b].[co]]de] = [t3].[ref]"));
    assert!(app.tab().editor.dirty() && app.tab().last_sql.is_empty() && !app.busy());
    app.act(Switch(related));
    app.focus(Pane::Results);
    key(&mut app, Char('l'));
    key(&mut app, F(7));
    key(&mut app, F(9));
    assert_eq!(app.tab().id, original);
    assert_eq!(app.tab().editor.text(), draft);
    app.act(Switch(related));
    app.focus(Pane::Results);
    key(&mut app, Char('b'));
    assert_eq!(app.tab().id, parent);
    paint(&mut app, 80, 24);
    click(&mut app, BackToSource);
    assert_eq!(app.tab().id, original);
    assert_eq!(app.tab().editor.text(), draft);
    let grid = &app.tab().grid;
    assert_eq!(grid.filter, "Malmö");
    assert_eq!((grid.row, grid.visible.len()), (2, 3));
    assert_eq!(grid.rows[grid.visible[grid.row]][0].raw(), "10");
    assert_eq!(app.target, 0);
    assert!(!app.busy());
    app.act(Switch(related - 1));
    app.act(Close);
    assert_eq!(app.tab().origin, Some(parent));
    app.act(BackToSource);
    assert!(app.notice.contains("source tab was closed"));
    assert_eq!(app.tab().origin, Some(parent));

    let unused = app.sources[0].fixture_row("linkroot");
    app.act(Preview(unused));
    settle(&mut app);
    key(&mut app, End);
    key(&mut app, Char('l'));
    for k in [Char('p'), F(4)] {
        key(&mut app, k);
        settle(&mut app);
        let screen = paint(&mut app, 80, 24);
        assert!(screen.contains("No visible matches"), "{screen}");
    }
    key(&mut app, Esc);
    let child = app.sources[0].fixture_row("tickchild");
    app.act(Preview(child));
    settle(&mut app);
    for expected in ["TickParent", "TickChild"] {
        key(&mut app, Char('l'));
        key(&mut app, Enter);
        settle(&mut app);
        let tab = app.tab();
        assert_eq!(tab.grid.rows.len(), 1, "{}", app.notice);
        assert!(tab.last_sql.contains(expected));
        assert!(tab.last_sql.contains("12:23:34.003'"));
        assert!(
            tab.last_sql
                .contains("N'Tab' + NCHAR(9) + N'LF' + NCHAR(10) + N'End'")
        );
        assert_eq!(tab.cell.page.filters[1].value, "Tab\tLF\nEnd");
    }
    app.act(BackToSource);
    app.act(BackToSource);
    let i = app.sources[0].fixture_row("linkmasked");
    app.act(Preview(i));
    settle(&mut app);
    key(&mut app, Down);
    key(&mut app, Right);
    key(&mut app, Char('l'));
    key(&mut app, Enter);
    assert!(paint(&mut app, 80, 24).contains("masked or encrypted key"));
    assert!(!app.busy());
}
