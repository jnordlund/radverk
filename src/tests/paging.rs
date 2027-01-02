use super::*;

fn preview_fixture() -> App {
    use radverk::db::{Kind, Object};
    let mut app = query_fixture("PROD");
    app.sources[0].login = |_| Err("Unexpected read".into());
    let tab = app.active();
    tab.preview = true;
    tab.status = Status::TablePreview;
    tab.cell.object = Some(Object {
        schema: "dbo".into(),
        name: "Items".into(),
        kind: Kind::Table,
        columns: vec![("Preview".into(), "nvarchar".into())],
    });
    app.focus(Pane::Results);
    app
}

#[test]
fn narrow_preview_keeps_hidden_match_clear_and_server_sort_controls() {
    use radverk::grid::{Column, Grid, Value};
    let mut app = preview_fixture();
    let mut grid = Grid::new(
        vec![
            Column::new("Preview", "nvarchar", 12),
            Column::new("Category", "nvarchar", 12),
        ],
        vec![vec![
            Value::Text("Shown".into()),
            Value::Text("BlueTest".into()),
        ]],
    );
    grid.filter = "Blue".into();
    grid.toggle_column(1).unwrap();
    app.active().grid = grid;
    app.act(Sort(0));
    assert!(app.notice.contains("o for SQL Server order"));
    let screen = paint(&mut app, 80, 24);
    assert!(
        screen.contains("Filter: Blue · hidden match") && screen.contains("l Related"),
        "{screen}"
    );
    assert!(!screen.contains("BlueTest"));
    click(&mut app, Clear);
    assert!(app.tab().grid.filter.is_empty());
}

#[test]
#[ignore = "Rex replay with a synthetic preview and no SQL connection"]
fn interactive_choices() {
    crate::run_ui(preview_fixture()).unwrap();
}

#[test]
fn server_filter_shortcuts_stay_inside_the_dialog() {
    use radverk::db::browse::Operator;
    let mut app = preview_fixture();
    paint(&mut app, 80, 24);
    click(&mut app, ServerFilter);
    click_choice(&mut app, 80, 24, "Equals", '◀');
    assert!(paint(&mut app, 80, 24).contains("No value needed"));
    click_choice(&mut app, 120, 34, "Equals", '▶');
    assert!(
        matches!(&app.dialog, Some(Dialog::Server(d)) if matches!(&d.rule, crate::browse::Rule::Filter(f) if f.op == Operator::Equals))
    );
    assert_no_modified_arrow_actions(&mut app, [Left, Right]);
    key(&mut app, Tab);
    key(&mut app, Enter);
    assert!(paint(&mut app, 80, 24).contains("Enter text to find"));
    app.input(Event::Paste("one\ntwo".into()));
    assert!(paint(&mut app, 80, 24).contains("Paste a single value"));
    key(&mut app, BackTab);
    key(&mut app, Char('2'));
    key(&mut app, Left);
    assert!(paint(&mut app, 80, 24).contains("No value needed"));
    key(&mut app, Right);
    ctrl(&mut app, 'r');
    let Some(Dialog::Server(draft)) = &app.dialog else {
        panic!("Expected an open server filter");
    };
    let crate::browse::Rule::Filter(f) = &draft.rule else {
        panic!()
    };
    assert_eq!(f.op, Operator::Equals);
    assert_eq!(f.value, "2");
    key(&mut app, Esc);
    assert_eq!(app.focus, Pane::Results);
    assert!(app.tab().cell.page.filters.is_empty());
    assert!(!app.busy());
}

#[test]
fn preview_rules_scroll_and_cancel_without_changing_the_page() {
    use radverk::db::{
        Kind, Object,
        browse::{Filter, Operator, SortKey},
    };
    let mut app = query_fixture("PROD");
    let tab = app.active();
    tab.preview = true;
    tab.status = Status::TablePreview;
    let column = tab.grid.cols[0].name.clone();
    tab.cell.object = Some(Object {
        schema: "dbo".into(),
        name: "Example".into(),
        kind: Kind::Table,
        columns: vec![(column.clone(), "int".into())],
    });
    tab.cell.page.filters = (1..=6)
        .map(|i| Filter {
            column: column.clone(),
            op: Operator::NotEqual,
            value: i.to_string(),
        })
        .collect();
    tab.cell.page.sorts = vec![SortKey {
        column,
        descending: true,
    }];
    let original = tab.cell.page.clone();
    app.focus(Pane::Results);
    for w in [80, 100, 120, 160] {
        let screen = paint(&mut app, w, 24);
        if w == 80 {
            assert!(screen.contains("f 6 filters"));
        }
        assert!(find(&app, ServerFilter).right() < find(&app, ServerSort).x);
        assert!(find(&app, ServerSort).right() < find(&app, InsertRow).x);
    }
    key(&mut app, Char('f'));
    key(&mut app, Up);
    assert!(paint(&mut app, 80, 24).contains("Apply updates rule 6"));
    click(&mut app, PickRule(3));
    assert!(paint(&mut app, 80, 24).contains("Apply updates rule 4"));
    click(&mut app, AddFilter);
    assert!(paint(&mut app, 80, 24).contains("Apply adds rule 7"));
    key(&mut app, Esc);
    key(&mut app, Char('o'));
    for (arrow, descending) in [('◀', false), ('▶', true)] {
        click_choice(&mut app, 80, 24, "Ascending", arrow);
        assert!(
            matches!(&app.dialog, Some(Dialog::Server(d)) if matches!(&d.rule, crate::browse::Rule::Sort(s) if s.descending == descending))
        );
    }
    assert_no_modified_arrow_actions(&mut app, [Left, Right]);
    for (code, descending) in [(Left, false), (Right, true), (BackTab, false)] {
        key(&mut app, code);
        assert!(
            matches!(&app.dialog, Some(Dialog::Server(d)) if matches!(&d.rule, crate::browse::Rule::Sort(s) if s.descending == descending))
        );
    }
    key(&mut app, Esc);
    assert_eq!(app.tab().cell.page, original);
    assert!(!app.busy());
}

#[test]
#[ignore = "requires scripts/test-mssql.py"]
fn isolated_paging() {
    use radverk::db::browse::Operator;
    let mut app = isolated_app();
    app.act(Target(1));
    settle(&mut app);
    let open = |app: &mut App, name: &str| {
        let i = app.sources[1].fixture_row(name);
        app.act(Preview(i));
        settle(app);
        assert_eq!(app.tab().status, Status::TablePreview);
    };
    open(&mut app, "odd]name");
    assert_eq!(app.tab().grid.rows[99][0].raw(), "100");
    assert!(app.tab().editor.text().ends_with("ORDER BY [id];"));
    app.active().grid.cols[1].pinned = true;
    app.active().grid.cols[1].set_width(22);
    assert!(paint(&mut app, 80, 24).contains("Page 1"));
    click(&mut app, Page(true));
    key(&mut app, Char(']'));
    settle(&mut app);
    assert_eq!(app.tab().grid.rows.len(), 5);
    assert_eq!(app.tab().grid.rows[0][0].raw(), "101");
    assert!(app.tab().grid.cols[1].pinned);
    assert!(paint(&mut app, 80, 24).contains("Page 2"));
    assert_eq!(app.tab().grid.cols[1].width, 22);
    assert!(app.tab().editor.text().contains("OFFSET 100 ROWS"));
    assert!(app.export_scope().contains("Page 2 only"));
    key(&mut app, Char(']'));
    assert!(!app.busy());
    key(&mut app, Char('['));
    settle(&mut app);
    assert_eq!(app.tab().cell.page.number(), 1);
    let filter = |app: &mut App, col, op, value: &str| {
        app.active().grid.col = col;
        key(app, Char('f'));
        ctrl(app, 'u');
        paint(app, 80, 24);
        click(app, FilterOperator(op));
        app.input(Event::Paste(value.to_owned()));
        key(app, Enter);
        settle(app);
        assert!(app.dialog.is_none());
    };
    filter(&mut app, 0, Operator::Less, "101");
    assert!(app.tab().editor.text().contains("WHERE [id] < N'101'"));
    key(&mut app, Char(']'));
    settle(&mut app);
    assert!(app.tab().cell.end);
    assert_eq!(app.tab().grid.rows.len(), 100);
    assert_eq!(app.tab().cell.page.number(), 1);
    filter(&mut app, 0, Operator::Greater, "100");
    assert_eq!(app.tab().grid.rows.len(), 5);
    key(&mut app, F(5));
    assert!(matches!(app.dialog, Some(Dialog::Approve(_))));
    key(&mut app, Esc);
    let sql = app.tab().last_sql.clone();
    filter(&mut app, 0, Operator::Equals, "invalid integer");
    assert!(app.tab().cell.read_error.is_some());
    assert_eq!(app.tab().last_sql, sql);
    assert_eq!(app.tab().grid.rows.len(), 5);
    app.act(Results);
    filter(&mut app, 0, Operator::Greater, "2");
    filter(&mut app, 1, Operator::Contains, "mö");
    assert_eq!(app.tab().cell.page.filters.len(), 2);
    assert_eq!(app.tab().grid.rows[0][0].raw(), "3");
    key(&mut app, Char('s'));
    assert!(app.tab().grid.sort.is_some());
    key(&mut app, Char('o'));
    key(&mut app, Enter);
    settle(&mut app);
    assert!(app.tab().grid.sort.is_none());
    assert!(app.tab().last_sql.ends_with("ORDER BY [city] ASC, [id];"));
    app.active().grid.col = 0;
    paint(&mut app, 80, 24);
    click(&mut app, ServerSort);
    paint(&mut app, 80, 24);
    click(&mut app, SortDirection(true));
    click(&mut app, Confirm);
    settle(&mut app);
    assert_eq!(app.tab().grid.rows[0][0].raw(), "105");
    assert_eq!(app.tab().grid.rows[99][0].raw(), "6");
    key(&mut app, Char(']'));
    settle(&mut app);
    assert_eq!(app.tab().grid.rows.len(), 3);
    assert_eq!(app.tab().grid.rows[0][0].raw(), "5");
    assert_eq!(app.tab().grid.rows[2][0].raw(), "3");
    let server_sql = app.tab().last_sql.clone();
    app.active().grid.filter = ":1 = 4".into();
    app.active().grid.refresh();
    assert_eq!(app.tab().grid.visible, [1]);
    assert!(app.export_scope().contains("Server filter"));
    app.act(Clear);
    assert_eq!(app.tab().grid.visible, [0, 1, 2]);
    assert_eq!(app.tab().cell.page.filters.len(), 2);
    assert_eq!(app.tab().last_sql, server_sql);
    assert!(!app.busy());
    assert!(
        app.tab()
            .editor
            .text()
            .contains("ORDER BY [city] ASC, [id] DESC\nOFFSET 100")
    );
    assert!(app.export_scope().contains("Server sort"));
    key(&mut app, Char('f'));
    ctrl(&mut app, 'n');
    key(&mut app, Char('4'));
    app.act(FilterOperator(Operator::LessEqual));
    key(&mut app, Enter);
    settle(&mut app);
    assert_eq!(app.tab().cell.page.number(), 1);
    assert_eq!(app.tab().grid.rows.len(), 2);
    assert_eq!(app.tab().grid.rows[0][0].raw(), "4");
    key(&mut app, Char('f'));
    key(&mut app, Up);
    ctrl(&mut app, 'r');
    settle(&mut app);
    assert_eq!(app.tab().cell.page.filters.len(), 2);
    key(&mut app, Char('o'));
    ctrl(&mut app, 'x');
    settle(&mut app);
    assert_eq!(app.tab().grid.rows[0][0].raw(), "3");
    key(&mut app, Char('f'));
    ctrl(&mut app, 'x');
    settle(&mut app);
    assert_eq!(app.tab().grid.rows[0][0].raw(), "1");
    filter(&mut app, 1, Operator::Contains, "Malmö' OR 1=1 --");
    assert!(app.tab().grid.rows.is_empty());
    assert!(app.tab().editor.text().contains("N'Malmö'' OR 1=1 --'"));
    filter(&mut app, 1, Operator::Contains, "%_");
    assert!(app.tab().grid.rows.is_empty());
    assert!(paint(&mut app, 80, 24).contains("No matching rows · f Server filter"));
    filter(&mut app, 1, Operator::Contains, "mö");
    assert_eq!(app.tab().grid.rows.len(), 100);
    app.active().editor.insert("-- draft\n");
    let draft = app.tab().editor.text();
    key(&mut app, Char(']'));
    settle(&mut app);
    key(&mut app, Char('r'));
    settle(&mut app);
    assert_eq!(app.tab().editor.text(), draft);
    assert!(app.tab().last_sql.contains("CHARINDEX"));
    assert_eq!(app.tab().grid.rows.len(), 5);
    filter(&mut app, 2, Operator::NotNull, "");
    assert!(app.tab().grid.rows.is_empty());
    filter(&mut app, 2, Operator::IsNull, "");
    assert_eq!(app.tab().grid.rows.len(), 100);
    key(&mut app, Char('f'));
    ctrl(&mut app, 'r');
    settle(&mut app);
    assert_eq!(app.tab().cell.page.filters.len(), 1);
    assert_eq!(app.tab().cell.page.filters[0].column, "city");
    assert_eq!(app.tab().editor.text(), draft);
    open(&mut app, "edit]test");
    assert!(app.tab().last_sql.contains("ORDER BY [tenant], [id]"));
    app.active().grid.col = 3;
    key(&mut app, Char('o'));
    key(&mut app, Enter);
    settle(&mut app);
    assert!(
        app.tab()
            .last_sql
            .ends_with("ORDER BY [qty] ASC, [tenant], [id];")
    );
    let tenant = app.tab().grid.rows[0][0].raw();
    let larger = app.tab().grid.rows[1][3].raw().parse::<i32>().unwrap() + 1;
    key(&mut app, Char('e'));
    ctrl(&mut app, 'u');
    app.input(Event::Paste(larger.to_string()));
    key(&mut app, Enter);
    key(&mut app, Char('y'));
    settle(&mut app);
    assert!(matches!(app.tab().cell.last_update, Some(Ok(_))));
    assert_eq!(app.tab().grid.rows[1][0].raw(), tenant);
    assert_eq!(app.tab().grid.rows[1][3].raw(), larger.to_string());
    open(&mut app, "reports.detail");
    assert!(app.tab().last_sql.contains("ORDER BY [code]"));
    open(&mut app, "nokey");
    key(&mut app, Char('o'));
    key(&mut app, Tab);
    key(&mut app, Enter);
    settle(&mut app);
    assert!(app.tab().last_sql.ends_with("ORDER BY [id] DESC;"));
    assert!(!app.tab().cell.page.pageable());
    key(&mut app, Char(']'));
    assert!(!app.busy() && app.notice.contains("unique key"));
    filter(&mut app, 0, Operator::Equals, "1");
    assert!(app.tab().last_sql.contains("WHERE [id]"));
    open(&mut app, "probe");
    let old = app.tab().grid.rows[0][1].raw();
    filter(&mut app, 1, Operator::Equals, &old);
    assert_eq!(app.tab().grid.rows.len(), 1);
    key(&mut app, Char('e'));
    ctrl(&mut app, 'u');
    app.input(Event::Paste("904".into()));
    key(&mut app, Enter);
    key(&mut app, Char('y'));
    settle(&mut app);
    assert!(matches!(app.tab().cell.last_update, Some(Ok(_))));
    assert!(app.tab().grid.rows.is_empty());
}
