use super::*;
use crate::columns::Command as C;

#[test]
fn local_sort_explains_server_order_and_hidden_filter_matches_are_visible() {
    let mut app = App::new();
    app.focus(Pane::Results);
    key(&mut app, Char('s'));
    assert!(app.notice.contains("Local sort") && app.notice.contains("ORDER BY"));
    let g = &mut app.active().grid;
    g.toggle_column(1).unwrap();
    g.filter = "Sara".into();
    g.refresh();
    assert!(!g.visible.is_empty());
    let screen = paint(&mut app, 120, 34);
    assert!(screen.contains("hidden match"));
    app.active().grid.toggle_column(1).unwrap();
    assert!(!paint(&mut app, 120, 34).contains("hidden match"));
    app.act(Clear);
    assert!(!app.tab().grid.hidden_match);
}

#[test]
fn arrange_with_mouse_and_keys_then_sum_in_a_narrow_terminal() {
    let mut app = App::new();
    key(&mut app, Char('5'));
    paint(&mut app, 80, 24);
    click(&mut app, Columns);
    assert!(paint(&mut app, 80, 24).contains("Result columns"));
    click(&mut app, ColumnCommand(C::Toggle(1)));
    assert_eq!(app.tab().grid.copy().unwrap(), "Dahl");
    key(&mut app, Down);
    key(&mut app, Left);
    key(&mut app, Left);
    key(&mut app, Enter);
    assert_eq!(app.tab().grid.order(), [2, 0, 3]);
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("1 hidden") && !screen.contains("Sara"));
    key(&mut app, Right);
    key(&mut app, Char('='));
    settle(&mut app);
    assert!(paint(&mut app, 80, 24).contains("1 cell selected · 1 numeric"));
    key(&mut app, Enter);
    key(&mut app, Char('v'));
    key(&mut app, Char('r'));
    key(&mut app, Esc);
    assert_eq!(app.tab().grid.order(), [0, 1, 2, 3]);
}

#[test]
fn closing_a_pending_summary_keeps_the_tab_job_running() {
    use std::sync::mpsc::channel;

    let mut app = App::new();
    let (summary, job) = channel();
    app.dialog = Some(Dialog::Summary((Some(job), "Summing…".into())));
    app.tick();
    assert!(app.busy());

    let (rows, job) = channel();
    app.active().job = Some(job);
    key(&mut app, Esc);
    assert!(app.dialog.is_none() && app.busy());
    assert!(summary.send(Ok("Late summary".into())).is_err());
    drop(rows);
    app.tick();
    assert!(!app.busy() && app.dialog.is_none());
}

#[test]
fn large_run_always_reviews_the_selection_and_rejects_a_changed_snapshot() {
    for env in ["DEV", "PROD"] {
        let mut app = query_fixture(env);
        app.sources[0].login = |_| Err("Unexpected SQL request".into());
        app.active().editor.insert("SELECT 78;");
        ctrl(&mut app, 'a');
        key(&mut app, F(11));
        key(&mut app, Char('y'));
        let screen = paint(&mut app, 80, 24);
        assert!(screen.contains("100,000 rows/set") && screen.contains("SELECT 78;"));
        app.active().editor.insert("SELECT 79;");
        key(&mut app, Char('y'));
        assert!(app.notice.contains("SQL changed"));
        assert!(app.tab().query.run.is_none());
    }
}

#[test]
fn drag_fit_pin_and_horizontal_navigation_preserve_selection() {
    let mut a = App::new();
    a.act(Preview(3));
    paint(&mut a, 120, 34);
    let r = find(&a, Divider(0));
    let width = a.tab().grid.cols[0].width;
    mouse(&mut a, Mouse::Down(L), r.x, r.y);
    mouse(&mut a, Mouse::Drag(L), r.x + 5, r.y + 1);
    mouse(&mut a, Mouse::Up(L), r.x + 5, r.y + 1);
    assert_eq!(a.tab().grid.cols[0].width, width + 5);
    paint(&mut a, 120, 34);
    click(&mut a, Divider(0));
    click(&mut a, Divider(0));
    assert!(a.tab().grid.cols[0].width < width + 5);
    assert_eq!(a.tab().grid.sort, None);
    key(&mut a, Char('p'));
    for _ in 0..49 {
        key(&mut a, Right);
        paint(&mut a, 80, 24);
    }
    let s = paint(&mut a, 120, 34);
    assert!(s.contains("◆Id") && s.contains("Field50"));
    assert_eq!(a.tab().grid.col, 49);
    assert_eq!(a.tab().grid.row, 0);
}

#[test]
fn numeric_sort_filter_empty_and_untruncated_copy() {
    let mut a = App::new();
    a.act(Preview(0));
    let g = &mut a.active().grid;
    g.select(9, 0, false);
    g.sort_by(0);
    assert_eq!(g.visible[1], 1);
    assert_eq!(g.visible[9], 9);
    g.sort_by(0);
    assert_eq!(g.copy().unwrap(), "10");
    g.sort_by(0);
    g.select(0, 0, false);
    g.select(1, 1, true);
    assert_eq!(g.copy().unwrap(), "1\tAnna\n2\tJohan");
    assert_eq!(g.rows[0][5].detail(), "SQL NULL");
    assert_eq!(g.rows[1][5].detail(), "\"\" (empty string)");
    assert_eq!(g.rows[2][5].detail(), "\"NULL\"");
    g.select(2, 3, false);
    assert_eq!(g.copy().unwrap(), "Malmö");
    g.select(2, 6, false);
    assert!(g.copy().unwrap().len() > 100);
    assert!(g.rows[2][6].detail().contains('\n'));
    key(&mut a, Char('/'));
    a.input(Event::Paste("zzz-no-match".into()));
    key(&mut a, Enter);
    assert!(paint(&mut a, 80, 24).contains("No matching rows"));
    assert!(a.tab().grid.copy().is_none());
    click(&mut a, Clear);
    assert_eq!(a.tab().grid.visible.len(), 100);
}

#[test]
fn streaming_preserves_filtered_row_identity() {
    let mut g = crate::grid::Grid::new(demo::schema(0), demo::rows(0, 0..12));
    g.filter = "Malmö".into();
    g.sort_by(0);
    g.sort_by(0);
    g.select(0, 0, false);
    let before = g.copy();
    g.append(demo::rows(0, 12..100));
    assert_eq!(g.copy(), before);
    assert!(g.row > 0);
}

#[test]
fn multiple_results_stream_independently_and_warn_on_transaction_close() {
    use radverk::{
        db::execution::{Event as Sql, Outcome, Report},
        grid::{Column, Value},
    };
    let mut app = query_fixture("DEV");
    app.act(Focus(Pane::Results));
    for i in 0..3 {
        app.active().apply_event(Sql::Columns(vec![Column::new(
            &format!("col{i}"),
            "int",
            9,
        )]));
        if i == 0 {
            app.active()
                .apply_event(Sql::Rows(vec![vec![Value::Number(17)]]));
        }
    }
    app.act(Pin);
    paint(&mut app, 80, 24);
    click(&mut app, ChangeResult(1));
    assert_eq!(app.tab().grid.cols[0].name, "col1");
    assert!(app.tab().grid.rows.is_empty());
    app.active()
        .apply_event(Sql::Rows(vec![vec![Value::Number(29)]]));
    key(&mut app, Char(']'));
    assert_eq!(app.tab().grid.rows[0][0].raw(), "29");
    app.active().apply_event(Sql::Partial);
    app.active().apply_event(Sql::Finished(Report {
        origin: None,
        login_failed: false,
        errors: vec![],
        outcome: Outcome::Complete,
        database: "radverk_test".into(),
        transaction: true,
        partial: true,
        messages: "Test".into(),
    }));
    assert!(paint(&mut app, 80, 24).contains("OPEN TRANSACTION"));
    assert!(app.tab().grid.partial);
    key(&mut app, Char('['));
    key(&mut app, Char('['));
    assert_eq!(app.tab().grid.rows[0][0].raw(), "17");
    assert!(app.tab().grid.cols[0].pinned && !app.tab().grid.partial);
    app.act(Quit);
    assert!(paint(&mut app, 80, 24).contains("Open transaction"));
    key(&mut app, Enter);
    assert!(!app.quit);
}
