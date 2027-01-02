use super::*;
use crate::columns::Command as C;

#[test]
fn result_range_is_visible_without_color_with_mouse_and_keyboard() {
    use ratatui::style::Modifier;

    for (w, h) in [(80, 24), (120, 36)] {
        for drag in [false, true] {
            let mut app = App::new();
            app.active().grid.detail = false;
            app.active().grid.select(0, 0, false);
            paint(&mut app, w, h);
            if drag {
                let start = find(&app, Cell(0, 0));
                let end = find(&app, Cell(1, 1));
                mouse(&mut app, Mouse::Down(L), start.x, start.y);
                mouse(&mut app, Mouse::Drag(L), end.x, end.y);
                mouse(&mut app, Mouse::Up(L), end.x, end.y);
            } else {
                for code in [Right, Down] {
                    app.input(Event::Key(KeyEvent::new(code, Mods::SHIFT)));
                }
            }
            let selected = app.tab().grid.copy().unwrap();
            assert_eq!(selected.lines().count(), 2);
            assert!(selected.lines().all(|row| row.split('\t').count() == 2));
            assert!(paint(&mut app, w, h).contains("2 × 2 selected"));
            let divider = find(&app, Divider(0));
            assert!(matches!(
                app.hit(divider.x, divider.y + 1),
                Some((_, Focus(Pane::Results)))
            ));

            let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
            term.draw(|f| ui::draw(f, &mut app)).unwrap();
            let style = |row, col| {
                let r = find(&app, Cell(row, col));
                term.backend().buffer()[(r.x + 1, r.y)].modifier
            };
            assert!(style(0, 0).contains(Modifier::UNDERLINED));
            assert!(style(1, 1).contains(Modifier::BOLD));
            assert!(!style(2, 0).contains(Modifier::UNDERLINED));

            click(&mut app, Cell(1, 1));
            assert!(!paint(&mut app, w, h).contains("2 × 2 selected"));
            assert_eq!(
                app.tab().grid.copy().unwrap(),
                selected.rsplit_once('\t').unwrap().1
            );
        }
    }
}

#[test]
fn result_range_counts_visible_columns_and_rows_outside_the_viewport() {
    let mut app = App::new();
    let grid = &mut app.active().grid;
    grid.detail = false;
    grid.toggle_column(1).unwrap();
    grid.select(99, 3, false);
    grid.select(0, 0, true);
    assert!(paint(&mut app, 80, 24).contains("100 × 3 selected"));
    app.active().grid.select(99, 0, true);
    assert!(paint(&mut app, 80, 24).contains("1 × 3 selected"));
    app.active().grid.select(99, 3, true);
    assert!(!paint(&mut app, 80, 24).contains("selected"));
}

#[test]
fn scrolling_messages_keeps_the_hidden_grid_selection() {
    for maximized in [false, true] {
        let mut app = App::new();
        app.focus(Pane::Results);
        let grid = &mut app.active().grid;
        grid.detail = false;
        grid.select(0, 1, false);
        grid.select(1, 2, true);
        let before = grid.copy().unwrap();
        if maximized {
            key(&mut app, Char('z'));
        }
        key(&mut app, Char('m'));
        paint(&mut app, 120, 34);
        assert!(app.tab().grid.messages);
        let area = app.panels[4];
        let (x, y) = (area.x + 5, area.y + 2);
        for wheel in [
            Mouse::ScrollRight,
            Mouse::ScrollLeft,
            Mouse::ScrollDown,
            Mouse::ScrollUp,
        ] {
            mouse(&mut app, wheel, x, y);
            let grid = &app.tab().grid;
            assert_eq!((grid.row, grid.col, grid.anchor), (1, 2, Some((0, 1))));
            assert_eq!(grid.copy().unwrap(), before);
        }
        key(&mut app, Char('m'));
        assert!(paint(&mut app, 120, 34).contains("2 × 2 selected"));
        mouse(&mut app, Mouse::ScrollRight, x, y);
        assert_eq!(app.tab().grid.selection(), (1..=1, vec![3]));
        mouse(&mut app, Mouse::ScrollLeft, x, y);
        assert_eq!(app.tab().grid.selection(), (1..=1, vec![2]));
    }
}

#[test]
fn showing_only_marked_columns_never_adds_cells_to_a_copy_or_export() {
    use radverk::export::{RowFormat, View};
    let mut app = App::new();
    app.focus(Pane::Results);
    let grid = &mut app.active().grid;
    grid.detail = false;
    grid.toggle_column(1).unwrap();
    grid.select(0, 0, false);
    grid.select(1, 2, true);
    assert_eq!(grid.selection(), (0..=1, vec![0, 2]));
    let value = grid.rows[grid.visible[1]][2].raw();
    for code in [
        Char('v'),
        Home,
        Char('m'),
        Down,
        Char('m'),
        Down,
        Char('m'),
        Down,
        Char('m'),
        Char('o'),
        Esc,
    ] {
        key(&mut app, code);
    }
    let grid = &app.tab().grid;
    assert_eq!(grid.order(), [0, 1, 2, 3]);
    assert_eq!((grid.row, grid.col, grid.anchor), (1, 2, None));
    assert_eq!(grid.copy().unwrap(), value);
    let view = View::selection(grid).unwrap();
    let json: serde_json::Value =
        serde_json::from_str(&view.row_text(RowFormat::Json).unwrap()).unwrap();
    assert_eq!(json, serde_json::json!([{"LastName": value}]));
}

#[test]
fn batch_visibility_moves_the_cursor_only_when_its_column_disappears() {
    let mut app = App::new();
    let grid = &mut app.active().grid;
    grid.toggle_pin(3);
    grid.select(0, 3, false);
    grid.select(1, 0, true);
    let selection = grid.selection();
    grid.show_only(&[0, 1, 2, 3]).unwrap();
    assert_eq!(grid.selection(), selection);
    assert!(grid.set_columns_hidden(&[0, 1, 2, 3], true).is_err());
    assert_eq!(grid.order(), [3, 0, 1, 2]);
    assert_eq!(grid.selection(), selection);
    grid.set_columns_hidden(&[0, 1], true).unwrap();
    assert_eq!(grid.selection(), (1..=1, vec![2]));
    grid.show_only(&[1, 3]).unwrap();
    assert_eq!(grid.selection(), (1..=1, vec![1]));
}

#[test]
fn rejected_column_changes_preserve_undo() {
    let mut app = App::new();
    app.focus(Pane::Results);
    for code in [Char('v'), Home, Char('o'), Char(' ')] {
        key(&mut app, code);
    }
    assert_eq!(app.tab().grid.order(), [0]);
    assert!(paint(&mut app, 80, 24).contains("Keep at least one column visible"));
    key(&mut app, Char('u'));
    assert_eq!(app.tab().grid.order(), [0, 1, 2, 3]);
}

#[test]
fn showing_a_hidden_filter_hit_updates_the_warning_and_undo_restores_it() {
    let mut app = App::new();
    app.focus(Pane::Results);
    let grid = &mut app.active().grid;
    grid.select(0, 0, false);
    grid.toggle_column(1).unwrap();
    grid.filter = "Sara".into();
    grid.refresh();
    let rows = grid.visible.clone();
    assert!(paint(&mut app, 120, 34).contains("hidden match"));
    key(&mut app, Char('v'));
    for i in 0..4 {
        app.act(ColumnCommand(C::Select(i)));
        app.act(ColumnCommand(C::Mark));
    }
    app.act(ColumnCommand(C::Only));
    assert!(!app.tab().grid.hidden_match);
    assert_eq!(app.tab().grid.visible, rows);
    key(&mut app, Char('u'));
    key(&mut app, Esc);
    assert!(paint(&mut app, 120, 34).contains("hidden match"));
    assert_eq!(app.tab().grid.visible, rows);
}

#[test]
fn local_numeric_equality_uses_the_range_comparison_without_coercing_text() {
    use crate::grid::Value::{Decimal, Float, Null, Number, Real, Text};
    let mut g = super::compare::grid(
        &["value"],
        vec![
            vec![Number(61)],
            vec![Decimal {
                units: 6100,
                scale: 2,
            }],
            vec![Real(61.0)],
            vec![Float(61.0)],
            vec![Text("61".into())],
            vec![Text("61.00".into())],
            vec![Null],
            vec![Number(62)],
        ],
    );
    for (expr, rows) in [
        (":1 = 61.00", &[0, 1, 2, 3, 5][..]),
        (":1 between 61.00,61.00", &[0, 1, 2, 3, 5]),
        (":1 = 61", &[0, 1, 2, 3, 4]),
        (":1 != 61.00", &[4, 7]),
        (":1 in 62, 061.0", &[0, 1, 2, 3, 7]),
        (":1 != abc", &[4, 5]),
        (":1 null", &[6]),
        (":1 starts 61.", &[1, 5]),
    ] {
        g.filter = expr.into();
        g.refresh();
        assert_eq!(g.visible, rows, "{expr}");
    }
}

#[test]
fn local_numeric_equality_preserves_exact_digits_and_sign() {
    use crate::grid::Value::{Decimal, Number};
    let mut g = super::compare::grid(
        &["value"],
        vec![
            vec![Number(9_007_199_254_740_992)],
            vec![Number(9_007_199_254_740_993)],
            vec![Decimal {
                units: 10_i128.pow(38) - 1,
                scale: 0,
            }],
            vec![Decimal {
                units: -1,
                scale: 2,
            }],
            vec![Number(0)],
        ],
    );
    for (expr, row) in [
        (":1 = 9007199254740993.00", 1),
        (":1 = 99999999999999999999999999999999999999.00", 2),
        (":1 = -0.010", 3),
        (":1 = .00", 4),
    ] {
        g.filter = expr.into();
        g.refresh();
        assert_eq!(g.visible, [row], "{expr}");
    }
}

#[test]
fn structured_filter_warns_only_for_rows_that_need_a_hidden_column() {
    let mut app = App::new();
    app.act(Preview(0));
    let g = &mut app.active().grid;
    g.toggle_column(1).unwrap();
    g.filter = "Anna".into();
    g.refresh();
    let rows = g.visible.clone();
    assert_eq!(rows.len(), 5);
    g.filter = ":2 = Anna".into();
    g.refresh();
    assert_eq!(g.visible, rows);
    assert!(paint(&mut app, 120, 34).contains("hidden match"));
    let g = &mut app.active().grid;
    g.filter = ":2 = Anna && 1 = 1 || 1 = 2".into();
    g.refresh();
    assert_eq!(g.visible, [0, 1]);
    assert!(g.hidden_match);
    g.toggle_column(1).unwrap();
    assert!(!g.hidden_match);
    g.toggle_column(1).unwrap();
    assert!(g.hidden_match);
    for expr in [
        ":2 = Anna && 1 = 1 || 1 < 3",
        ":1 < 3 || 2 = Anna && 1 = 1",
        ":2 = Anna && 1 = 2 || 1 < 3",
    ] {
        g.filter = expr.into();
        g.refresh();
        assert_eq!(g.visible, [0, 1]);
        assert!(!g.hidden_match, "{expr}");
    }
}

#[test]
fn streaming_structured_filter_keeps_hidden_matches_across_batches() {
    let mut g = crate::grid::Grid::new(demo::schema(0), demo::rows(0, 0..1));
    g.toggle_column(1).unwrap();
    g.filter = ":2 = Johan".into();
    g.refresh();
    assert!(g.visible.is_empty() && !g.hidden_match);
    g.append(demo::rows(0, 1..2));
    assert!(g.hidden_match);
    g.append(demo::rows(0, 2..4));
    assert!(g.hidden_match);
    assert_eq!(g.visible, [1]);
}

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
fn escape_clears_an_empty_filter_like_clicking_clear_even_with_row_detail_open() {
    for (width, height) in [(80, 24), (132, 40)] {
        for mouse in [false, true] {
            let mut app = App::new();
            app.act(Preview(0));
            app.active().grid.select(0, 2, false);
            key(&mut app, Enter);
            assert!(paint(&mut app, width, height).contains("Row detail"));
            key(&mut app, Char('/'));
            app.input(Event::Paste("unseen-demo".into()));
            key(&mut app, Enter);
            let empty = paint(&mut app, width, height);
            assert!(empty.contains("No matching rows") && !empty.contains("Row detail"));
            assert!(empty.contains("Esc Clear filter"));
            if mouse {
                click(&mut app, Clear);
            } else {
                key(&mut app, Esc);
            }
            let grid = &app.tab().grid;
            assert!(grid.filter.is_empty());
            assert_eq!(grid.visible.len(), 100);
            assert_eq!(grid.col, 2);
            assert!(paint(&mut app, width, height).contains("Row detail"));
        }
    }
}

#[test]
fn escape_closes_visible_row_detail_before_removing_a_matching_filter() {
    let mut app = App::new();
    app.act(Preview(0));
    key(&mut app, Enter);
    key(&mut app, Char('/'));
    app.input(Event::Paste("Anna".into()));
    key(&mut app, Enter);
    assert!(paint(&mut app, 120, 34).contains("Row detail"));
    key(&mut app, Esc);
    assert!(!app.tab().grid.detail);
    assert_eq!(app.tab().grid.filter, "Anna");
    key(&mut app, Esc);
    assert_eq!(app.tab().grid.visible.len(), 100);
    assert!(!app.tab().grid.detail);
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
    assert!(paint(&mut app, 80, 24).contains("0 rows"));
    app.active()
        .apply_event(Sql::Rows(vec![vec![Value::Number(29)]]));
    key(&mut app, Char(']'));
    assert_eq!(app.tab().grid.rows[0][0].raw(), "29");
    app.active().apply_event(Sql::Partial);
    app.active().apply_event(Sql::Finished(Report {
        diagnostics: vec![],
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
    assert!(paint(&mut app, 80, 24).contains("Row 1 of 1 · Partial"));
    key(&mut app, Char('['));
    key(&mut app, Char('['));
    assert_eq!(app.tab().grid.rows[0][0].raw(), "17");
    assert!(app.tab().grid.cols[0].pinned && !app.tab().grid.partial);
    app.act(Quit);
    assert!(paint(&mut app, 80, 24).contains("Open transaction"));
    key(&mut app, Enter);
    assert!(!app.quit);
}

#[test]
fn hybrid_widths_give_spare_space_to_clipped_values_and_keep_manual_choices() {
    use radverk::grid::{Column, Grid, Value::*};
    let mut a = App::new();
    a.focus(Pane::Results);
    a.active().grid = Grid::new(
        ["Product", "Units", "Code"]
            .map(|name| Column::new(name, "", 16))
            .into(),
        vec![
            vec![Text("Mountain-200 Silver, 46".into()), Number(40), Null],
            vec![Text("Road, 42".into()), Number(25), Text("NULL".into())],
        ],
    );
    let screen = paint(&mut a, 120, 34);
    assert!(screen.contains("Mountain-200 Silver, 46") && screen.contains("\"NULL\""));
    assert_eq!(find(&a, Cell(0, 0)).width, 25);
    assert_eq!(find(&a, Cell(0, 1)).width, 9);
    assert_eq!(find(&a, Cell(0, 2)).width, 8);
    let r = find(&a, Divider(0));
    mouse(&mut a, Mouse::Down(L), r.x, r.y);
    mouse(&mut a, Mouse::Drag(L), r.x - 10, r.y);
    mouse(&mut a, Mouse::Up(L), r.x - 10, r.y);
    a.active().grid.filter = "Silver".into();
    a.act(Sort(1));
    let text = paint(&mut a, 160, 46);
    assert_eq!(find(&a, Cell(0, 0)).width, 15);
    assert!(text.contains("Moun") && text.contains("…") && text.contains(", 46"));
    assert_eq!(a.tab().grid.copy().unwrap(), "Mountain-200 Silver, 46");
    a.act(Clear);
    a.act(Width(1));
    paint(&mut a, 80, 24);
    assert_eq!(find(&a, Cell(0, 0)).width, 16);
    a.act(Fit(0));
    assert!(paint(&mut a, 80, 24).contains("Mountain-200 Silver, 46"));
}

#[test]
fn earlier_sql_and_messages_keep_grid_range_and_partial_warning() {
    let mut a = App::new();
    a.active().editor.insert("-- draft\n");
    a.focus(Pane::Results);
    a.active().grid.select(1, 1, false);
    a.active().grid.select(2, 2, true);
    a.active().grid.partial = true;
    let copied = a.tab().grid.copy().unwrap();
    for (w, h) in [
        (80, 24),
        (99, 30),
        (100, 30),
        (120, 34),
        (132, 40),
        (160, 46),
    ] {
        let view = paint(&mut a, w, h);
        assert!(
            view.contains("SQL Changed")
                && view.contains("Row 3 of 100")
                && view.contains("Partial"),
            "{view}"
        );
        click_choice(&mut a, w, h, "SQL Changed", 'S');
        assert!(a.tab().grid.messages);
        let messages = paint(&mut a, w, h);
        assert!(
            messages.contains("SELECT TOP (100)")
                && !messages
                    .split("Fixture data")
                    .nth(1)
                    .unwrap()
                    .contains("-- draft")
        );
        key(&mut a, Char('m'));
        assert!(!a.tab().grid.messages);
        assert_eq!(a.tab().grid.copy().unwrap(), copied);
        assert_eq!(a.tab().grid.anchor, Some((1, 1)));
    }
}

#[test]
fn multi_sort_and_predicates_keep_source_ids_across_layout_and_append() {
    use radverk::grid::{Column, Grid, Value::*};
    let mut g = Grid::new(
        vec![
            Column::new("id", "int", 8),
            Column::new("name", "text", 10),
            Column::new("note", "text", 8),
        ],
        vec![
            vec![Number(9), Text("Ada".into()), Null],
            vec![Number(1), Text("Ada".into()), Text("".into())],
            vec![Number(2), Text("Bo".into()), Null],
        ],
    );
    g.sort_by(1);
    g.extend_sort(0);
    assert_eq!(g.visible, [1, 0, 2]);
    assert_eq!(g.visible[g.row], 0);
    g.filter = ":2 starts ad && 3 null || 1 between 2,3".into();
    g.refresh();
    g.move_column(0, true).unwrap();
    g.toggle_column(2).unwrap();
    g.append(vec![vec![Number(3), Text("Bo".into()), Null]]);
    assert_eq!(g.visible, [0, 2, 3]);
    g.extend_sort(0);
    assert_eq!(g.visible, [0, 3, 2]);
    g.filter = ":!2 starts AD".into();
    g.refresh();
    assert!(g.visible.is_empty());
    assert!(!g.valid_filter(":4 null"));
    g.filter = ":1 > 9007199254740992".into();
    g.refresh();
    g.append(vec![vec![
        Number(9007199254740993),
        Text("big".into()),
        Null,
    ]]);
    assert_eq!(g.visible, [4]);
}
#[test]
fn mark_size_save_and_restore_columns_at_minimum_width() {
    let mut a = App::new();
    a.focus(Pane::Results);
    a.act(Columns);
    for code in [
        Home,
        Char('m'),
        Down,
        Char('m'),
        Char('p'),
        Char('w'),
        Char('1'),
        Char('3'),
        Enter,
        Char('o'),
    ] {
        key(&mut a, code)
    }
    assert_eq!(a.tab().grid.order(), [0, 1]);
    assert!(a.tab().grid.cols[..2].iter().all(|c| c.pinned));
    assert!(paint(&mut a, 80, 24).contains("2 hidden"));
    assert!(a.tab().grid.cols[..2].iter().all(|c| c.width == 13));
    for code in [
        Char('s'),
        Char('a'),
        Enter,
        Char('p'),
        Char('r'),
        Char('l'),
        Char('a'),
        Enter,
    ] {
        key(&mut a, code)
    }
    assert_eq!(a.tab().grid.order(), [0, 1]);
    assert!(
        a.tab().grid.cols[..2]
            .iter()
            .all(|c| c.pinned && c.width == 13)
    );
    key(&mut a, Char('u'));
    assert_eq!(a.tab().grid.order(), [0, 1, 2, 3]);
    assert!(a.tab().grid.cols.iter().all(|c| !c.pinned));
    key(&mut a, Char('/'));
    a.input(Event::Paste("firstname".into()));
    key(&mut a, Enter);
    let s = paint(&mut a, 80, 24);
    assert!(s.contains("FirstName") && !s.contains("LastName"), "{s}");
}

pub(crate) fn message_fixture() -> App {
    use radverk::db::execution::{Diagnostic, Event as Sql, Mode, Outcome, Report};
    let mut app = query_fixture("DEV");
    let tab = app.active();
    tab.editor = crate::editor::Editor::new("one\ntwo\nthree");
    tab.last_sql = "SELECT N'submitted-secret' AS Price2".into();
    tab.query.mode = Mode::Profile;
    tab.query.document = Some(tab.editor.document_id);
    tab.query.revision = tab.editor.revision;
    tab.query.messages = "DEV · fixture\n".into();
    let mut messages = String::from("PRINT · SQL 50000 · fake-error\n");
    let mut diagnostics = Vec::new();
    let mut errors = Vec::new();
    for (line, text) in [
        (2, "Batch 1 · line 2 · SQL 50201 · å-first\ncontinued\n"),
        (0, "warning-marker\n"),
        (3, "Batch 1 · line 3 · SQL 50202 · second-error\n"),
        (0, "Batch 1 · P, line 1 · SQL 50203 · procedure-error\n"),
    ] {
        let start = messages.len();
        if line != 0 {
            errors.push((start, line));
        }
        messages.push_str(text);
        diagnostics.push(Diagnostic {
            range: start..messages.len(),
            warning: text.starts_with("warning"),
        });
    }
    tab.apply_event(Sql::Finished(Report {
        origin: None,
        login_failed: false,
        database: "radverk_test".into(),
        transaction: false,
        partial: false,
        outcome: Outcome::Failed,
        messages,
        errors,
        diagnostics,
    }));
    app.focus(Pane::Results);
    app
}

#[test]
fn previous_sql_review_preserves_edits_and_rechecks_target_and_outcome() {
    use radverk::db::execution::{Mode, Origin, Outcome};
    let mut app = query_fixture("PROD");
    let p = app.sources[0].profile.clone();
    let mut origin = Origin::new(&p, &p.database);
    origin.retained_bytes = 123;
    let t = app.active();
    t.query.origin = Some(Box::new(origin));
    t.query.mode = Mode::Run;
    t.query.outcome = Some(Outcome::Complete);
    t.query.plain_run = true;
    t.status = Status::Done;
    t.query.submitted_scope = "Selection";
    t.query.database = Some(p.database);
    t.last_sql = "SELECT N'å';".into();
    t.editor.insert("DELETE FROM Changed");
    t.editor.select_all();
    let edited = t.editor.text();
    app.act(TargetDetails);
    let s = paint(&mut app, 100, 30);
    assert!(s.contains("123 bytes retained"), "{s}");
    click(&mut app, ReviewRerun);
    assert!(
        matches!(&app.dialog,Some(Dialog::Approve(r)) if r.rerun && r.snapshot.sql=="SELECT N'å';")
    );
    assert!(paint(&mut app, 100, 30).contains("New tab and session"));
    let n = app.tabs.len();
    app.active().query.database = Some("other".into());
    key(&mut app, Char('y'));
    assert_eq!(app.tabs.len(), n);
    assert_eq!(app.tab().editor.text(), edited);
    assert!(app.tab().query.session.is_none() && app.history.is_empty());
    assert!(!app.can_rerun());
    app.active().query.database = Some("radverk_test".into());
    assert!(app.can_rerun());
    app.active().query.transaction = true;
    assert!(!app.can_rerun());
    app.active().query.transaction = false;
    app.active().query.outcome = Some(Outcome::Disconnected);
    assert!(!app.can_rerun());
}
#[test]
fn message_levels_keep_original_error_offsets_and_copy_the_submitted_text_only() {
    use crate::query::messages::Command as M;
    let mut app = message_fixture();
    assert!(app.tab().grid.messages);
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("Error 1/3"), "{screen}");
    assert_eq!(
        app.tab().error_copy(false).unwrap(),
        "Batch 1 · line 2 · SQL 50201 · å-first\ncontinued"
    );
    click(&mut app, MessageCommand(M::Filter));
    let screen = paint(&mut app, 120, 34);
    assert!(
        screen.contains("f Errors")
            && !screen.contains("fake-error")
            && !screen.contains("warning-marker"),
        "{screen}"
    );
    let view = app.tab().query.message_display(String::new(), "");
    assert!(view.text[view.links[1].0..].starts_with("Batch 1 · line 3"));
    click(&mut app, MessageCommand(M::Step(true)));
    assert_eq!(app.tab().query.error_line(), Some(3));
    key(&mut app, Char('.'));
    assert_eq!(app.tab().query.error_line(), None);
    assert!(
        app.tab()
            .selected_error()
            .unwrap()
            .contains("procedure-error")
    );
    key(&mut app, Char(','));
    key(&mut app, F(4));
    assert_eq!(app.tab().editor.range(), 8..8);
    app.active().editor.insert("other-secret");
    let copy = app.tab().error_copy(true).unwrap();
    assert!(
        copy.contains("50202")
            && copy.contains("submitted-secret")
            && !copy.contains("other-secret")
    );
    app.focus(Pane::Results);
    key(&mut app, Char('f'));
    let view = app.tab().query.message_display(String::new(), "");
    assert_eq!(view.text, "warning-marker\n");
    assert!(app.tab().error_copy(true).is_none() && view.links.is_empty());
    key(&mut app, Char('f'));
    let view = app.tab().query.message_display(String::new(), "");
    assert!(view.text.contains("fake-error") && !view.text.contains("second-error"));
    key(&mut app, Char('f'));
    assert!(
        app.tab()
            .query
            .message_display(String::new(), "")
            .text
            .contains("second-error")
    );
    key(&mut app, Char('a'));
    assert!(app.dialog.is_none() && app.notice.contains("No active agent"));
}

#[test]
fn demo_file_recalls_matching_columns_on_rerun_and_restart_until_forgotten() {
    with_temporary_config(|dir| {
        let open = |name: &str, sql: &str| {
            let mut app = App::new();
            let path = dir.join(name);
            std::fs::write(&path, sql).unwrap();
            app.tabs[0] = app.file_tab(app.target, crate::files::load(path).unwrap());
            app.load_settings();
            key(&mut app, F(5));
            app
        };
        let sql = &demo::preview(0);
        let mut app = open("people.sql", sql);
        let grid = &mut app.active().grid;
        grid.select(0, 2, false);
        grid.cols[0].set_width(25);
        grid.toggle_pin(1);
        key(&mut app, Char('v'));
        key(&mut app, Char(' '));
        key(&mut app, F(4));
        settle(&mut app);
        assert_eq!(app.result_layouts.status, "Saved");
        key(&mut app, Esc);
        let layout = app.tab().grid.layout_snapshot();
        assert_eq!(app.tab().grid.order(), [1, 0, 3, 4, 5, 6]);
        key(&mut app, F(5));
        assert!(app.tab().grid.layout_snapshot() == layout);
        drop(app);

        assert!(!open("other.sql", sql).tab().grid.cols[2].hidden);
        let changed = open("people.sql", &demo::preview(1));
        assert_eq!(changed.tab().grid.order(), [0, 1, 2, 3]);
        let mut app = open("people.sql", sql);
        assert!(app.tab().grid.layout_snapshot() == layout);
        key(&mut app, Char('v'));
        key(&mut app, F(5));
        settle(&mut app);
        assert_eq!(app.result_layouts.status, "Saved");
        key(&mut app, Esc);
        assert!(app.tab().grid.layout_snapshot() == layout);
        key(&mut app, F(5));
        assert_eq!(app.tab().grid.order(), [0, 1, 2, 3, 4, 5, 6]);
        assert!(!open("people.sql", sql).tab().grid.cols[2].hidden);
    });
}

#[test]
fn streaming_demo_waits_for_completion_before_restoring_columns() {
    let mut app = App::new();
    app.act(Switch(2));
    app.active().file = Some(crate::files::Document {
        path: "wide.sql".into(),
        original: "SELECT * FROM dbo.Wide;".into(),
    });
    app.active().grid.toggle_column(2).unwrap();
    let tab = app.tab();
    let key = crate::columns::scope(tab, &app.sources, &tab.grid, 0).unwrap();
    let layout = tab.grid.layout_snapshot();
    app.result_layouts.data.insert(key, layout);
    app.act(Run);
    assert!(app.tab().query_running() && !app.tab().grid.cols[2].hidden);
    settle_with_timeout(&mut app, Duration::from_secs(8));
    assert!(app.tab().grid.cols[2].hidden);
}

#[test]
fn remembered_layout_requires_matching_target_file_and_schema_and_safe_indices() {
    use crate::columns::{recall, scope};
    let mut app = query_fixture("DEV");
    let mut origin = radverk::db::execution::Origin::new(&app.sources[0].profile, "First");
    origin.sets = vec!["First".into(), "AfterUse".into()];
    origin.mixed = true;
    let t = &mut app.tabs[0];
    t.query.database = Some("AfterUse".into());
    t.query.origin = Some(Box::new(origin));
    t.file = Some(crate::files::Document {
        path: "original.sql".into(),
        original: "".into(),
    });
    t.grid = super::compare::grid(&["Id", "City", "Note"], vec![]);
    let key = scope(t, &app.sources, &t.grid, 0).unwrap();
    t.grid.toggle_column(2).unwrap();
    t.grid.cols[0].set_width(33);
    let snap = t.grid.layout_snapshot();
    let data = [(key.clone(), snap.clone())].into_iter().collect();
    t.grid = super::compare::grid(&["Id", "City", "Note"], vec![]);
    recall(t, &app.sources, &data);
    assert!(t.grid.cols[2].hidden);
    assert_eq!(t.grid.cols[0].width, 33);
    t.grid.reset_columns();
    // Same final database, file, index and schema, but a different first set.
    t.query.origin.as_mut().unwrap().sets[0] = "Second".into();
    recall(t, &app.sources, &data);
    assert!(!t.grid.cols[2].hidden);
    t.query.origin.as_mut().unwrap().sets[0] = "First".into();
    t.query.database = Some("DifferentFinal".into());
    app.sources[0].profile.host = "changed.local".into();
    assert_eq!(scope(t, &app.sources, &t.grid, 0), Some(key.clone()));
    assert_eq!(scope(t, &app.sources, &t.grid, 2), None);
    t.query.origin.as_mut().unwrap().sets[0].clear();
    assert_eq!(scope(t, &app.sources, &t.grid, 0), None);
    t.query.origin.as_mut().unwrap().sets[0] = "First".into();
    t.file.as_mut().unwrap().path = "other.sql".into();
    assert_ne!(scope(t, &app.sources, &t.grid, 0), Some(key.clone()));
    t.file.as_mut().unwrap().path = "original.sql".into();
    t.grid.cols[0].name = "New".into();
    assert_ne!(scope(t, &app.sources, &t.grid, 0), Some(key));
    let mut invalid = serde_json::to_value(snap).unwrap();
    invalid["order"] = serde_json::json!([1, 1, 77]);
    t.grid
        .restore_layout(serde_json::from_value(invalid).unwrap());
    assert_eq!(t.grid.order(), [0, 1, 2]);
}
#[test]
fn dragging_a_column_in_its_pin_group_supports_undo() {
    let mut app = App::new();
    app.act(Columns);
    paint(&mut app, 80, 24);
    let a = find(&app, ColumnCommand(C::Select(0)));
    let b = find(&app, ColumnCommand(C::Select(2)));
    mouse(&mut app, Mouse::Down(L), a.x, a.y);
    mouse(&mut app, Mouse::Up(L), b.x, b.y);
    assert_eq!(app.tab().grid.order(), [1, 2, 0, 3]);
    key(&mut app, Char('u'));
    assert_eq!(app.tab().grid.order(), [0, 1, 2, 3]);
}

#[test]
fn named_filter_replays_sort_and_undo_without_running_sql() {
    use radverk::grid::Value::*;
    let mut a = App::new();
    a.focus(Pane::Results);
    a.active().grid = super::compare::grid(
        &["I]d", "City"],
        vec![
            vec![Number(1), Text("O'Neil".into())],
            vec![Number(2), Null],
        ],
    );
    a.act(Sort(0));
    a.act(AddSort(1));
    key(&mut a, Char('/'));
    a.input(Event::Paste(":!2 = O'Neil".into()));
    paint(&mut a, 80, 24);
    click(&mut a, LocalFilter(2));
    a.input(Event::Paste("Example".into()));
    key(&mut a, Enter);
    key(&mut a, Esc);
    assert_eq!(a.tab().grid.visible.len(), 2);
    a.act(Sort(1));
    key(&mut a, Char('/'));
    key(&mut a, F(3));
    key(&mut a, Enter);
    let g = &a.tab().grid;
    assert_eq!(g.visible, [0]);
    assert_eq!(
        g.order_sql(&g.local_order()).unwrap(),
        "WHERE ([City] = N'O''Neil')\nORDER BY [I]]d] ASC, [City] ASC"
    );
    key(&mut a, Char('/'));
    key(&mut a, F(5));
    assert_eq!(a.tab().grid.visible.len(), 2);
    assert_eq!(a.tab().grid.sort, Some((1, false)));
    a.act(FilterValue("="));
    assert!(matches!(a.dialog, Some(Dialog::Filter(_))));
    key(&mut a, Esc);
    assert!(a.history.is_empty() && !a.busy());
}

#[test]
fn remembered_layout_reopens_only_for_the_recorded_profile_and_set() {
    with_temporary_config(|dir| {
        let open = |host: &str, database: Option<&str>| {
            let mut app = query_fixture("DEV");
            let profile = &mut app.sources[0].profile;
            profile.id = "same-profile".into();
            profile.host = host.into();
            let origin = database.map(|db| {
                let mut o = radverk::db::execution::Origin::new(profile, db);
                o.sets = vec![db.into(), "Final".into()];
                o.mixed = true;
                Box::new(o)
            });
            let grid = || super::compare::grid(&["Id", "Note"], vec![]);
            let t = app.active();
            t.file = Some(crate::files::Document {
                path: dir.join("query.sql"),
                original: String::new(),
            });
            t.query.origin = origin;
            t.query.database = Some("Final".into());
            t.query.sets = vec![Default::default(), grid()];
            t.grid = grid();
            t.status = Status::Done;
            app.result_layouts.load();
            crate::columns::recall(&mut app.tabs[0], &app.sources, &app.result_layouts.data);
            app
        };
        let mut app = open("first.local", Some("A"));
        app.active().grid.toggle_column(1).unwrap();
        app.act(Columns);
        key(&mut app, F(4));
        assert!(app.result_layouts.busy());
        paint(&mut app, 100, 30);
        click(&mut app, ColumnCommand(C::Forget));
        settle(&mut app);
        assert_eq!(app.result_layouts.status, "Saved");
        assert!(!open("first.local", Some("A")).tab().grid.cols[1].hidden);

        key(&mut app, F(4));
        settle(&mut app);
        key(&mut app, F(5));
        assert!(app.result_layouts.busy());
        paint(&mut app, 100, 30);
        click(&mut app, ColumnCommand(C::Remember));
        settle(&mut app);
        assert_eq!(app.result_layouts.status, "Saved");
        drop(app);
        let same = open("first.local", Some("A"));
        assert!(same.tab().grid.cols[1].hidden);
        assert!(!same.tab().query.sets[1].cols[1].hidden);
        assert!(!open("first.local", Some("B")).tab().grid.cols[1].hidden);
        assert!(!open("second.local", Some("A")).tab().grid.cols[1].hidden);
        let mut unknown = open("first.local", None);
        assert!(!unknown.tab().grid.cols[1].hidden);
        unknown.act(Columns);
        key(&mut unknown, F(4));
        assert!(paint(&mut unknown, 80, 24).contains("Source unconfirmed"));
        assert!(!unknown.result_layouts.busy());
    });
}

#[test]
#[ignore = "requires scripts/test-mssql.py"]
fn isolated_reviewed_rerun() {
    let mut app = isolated_sources();
    let sql = "SELECT 17 AS value;";
    app.active().editor = crate::editor::Editor::new(&format!("{sql} SELECT 99;"));
    assert!(app.active().editor.select_statement(0..sql.len()));
    app.act(Run);
    settle_with_timeout(&mut app, Duration::from_secs(15));
    assert_eq!(
        app.tab().status,
        Status::Done,
        "{}",
        app.tab().query.messages
    );
    assert!(app.tab().query.origin.as_ref().unwrap().retained_bytes > 0);
    app.active().editor = crate::editor::Editor::new("SELECT 89;");
    let original = app.current;
    app.act(TargetDetails);
    key(&mut app, Char('r'));
    assert!(paint(&mut app, 80, 24).contains("New tab and session"));
    click(&mut app, Confirm);
    settle_with_timeout(&mut app, Duration::from_secs(15));
    assert_ne!(app.current, original);
    assert_eq!(app.tab().last_sql, sql);
    assert_eq!(app.tab().grid.rows[0][0].raw(), "17");
    assert_eq!(app.tabs[original].editor.text(), "SELECT 89;");
}

#[test]
#[ignore = "requires scripts/test-mssql.py"]
fn isolated_document_results() {
    let mut app = isolated_sources();
    for format in ["JSON PATH", "XML PATH('item')"] {
        let sql = format!(
            "SELECT value AS id, N'Malmö' AS city FROM GENERATE_SERIES(1,500) ORDER BY value FOR {format}; SELECT 42;"
        );
        app.active().editor = crate::editor::Editor::new(&sql);
        app.act(Run);
        settle_with_timeout(&mut app, Duration::from_secs(15));
        let tab = app.tab();
        assert_eq!(tab.status, Status::Done, "{}", tab.query.messages);
        assert_eq!(tab.query.sets.len(), 2);
        assert_eq!(
            tab.grid.rows.len(),
            1,
            "{} {}",
            tab.grid.cols[0].name,
            tab.grid.cols[0].kind
        );
        let text = tab.grid.copy().unwrap();
        if format.starts_with("JSON") {
            let rows: Vec<serde_json::Value> = serde_json::from_str(&text).unwrap();
            assert_eq!(rows.len(), 500);
            assert_eq!(rows[499], serde_json::json!({"id":500,"city":"Malmö"}));
        } else {
            assert_eq!(
                text,
                (1..=500)
                    .map(|id| format!("<item><id>{id}</id><city>Malmö</city></item>"))
                    .collect::<String>()
            );
        }
        assert_eq!(tab.query.sets[1].rows[0][0].raw(), "42");
    }
}

#[test]
#[ignore = "requires scripts/test-mssql.py"]
fn isolated_query_bursts_and_full_queue_cancel() {
    let mut app = isolated_sources();
    let mut run = |sql: String, cancel: bool| {
        app.active().editor = crate::editor::Editor::new(&sql);
        app.act(Run);
        // Deliberately withhold UI ticks. Small results must finish on the worker.
        let query = app.tab().query.run.as_ref().unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while if cancel {
            query.events.capacity() != 0
        } else {
            query.finished_at().is_none()
        } {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        let finished = query.finished_at();
        if cancel {
            assert!(finished.is_none());
            key(&mut app, F(6));
        }
        settle_with_timeout(&mut app, Duration::from_secs(15));
        let tab = app.tab();
        if let Some(end) = finished {
            assert_eq!(tab.ms, end.saturating_duration_since(tab.start).as_millis());
            assert_eq!(tab.status, Status::Done, "{}", tab.query.messages);
            assert_eq!(tab.query.sets.len(), 120);
        } else {
            assert_eq!(tab.status, Status::Cancelled, "{}", tab.query.messages);
        }
    };
    run("SELECT 1;".repeat(120), false);
    run(
        "SELECT 1;".repeat(127)
            + "SELECT value FROM GENERATE_SERIES(1,100000); WAITFOR DELAY '00:00:20';",
        true,
    );
}

#[test]
#[ignore = "requires scripts/test-mssql.py --server-2025"]
fn isolated_sql_server_2025() {
    let mut app = isolated_sources();
    app.active().editor = crate::editor::Editor::new(
        "SELECT CAST(SERVERPROPERTY('ProductMajorVersion') AS int) AS version
         WHERE REGEXP_LIKE('abc', '^a');
         SELECT JSON_OBJECTAGG(k:v) AS obj, JSON_ARRAYAGG(v ORDER BY v) AS arr
         FROM (VALUES ('b', 2), ('a', 1)) t(k,v);",
    );
    app.act(Run);
    settle_with_timeout(&mut app, Duration::from_secs(15));
    let tab = app.tab();
    assert_eq!(tab.status, Status::Done, "{}", tab.query.messages);
    assert_eq!(tab.query.sets.len(), 2);
    assert_eq!(tab.grid.rows[0][0].raw(), "17");
    let row = &tab.query.sets[1].rows[0];
    let json = |i: usize| serde_json::from_str::<serde_json::Value>(&row[i].raw()).unwrap();
    assert_eq!(json(0), serde_json::json!({"a": 1, "b": 2}));
    assert_eq!(json(1), serde_json::json!([1, 2]));
}

#[test]
fn latest_large_filter_wins_while_navigation_and_streaming_continue() {
    use crate::grid::Value::{Number, Text};
    let text = "Malmö A\u{30a}東京🌍 ".repeat(292);
    assert_eq!(text.len(), 6132);
    let mut app = App::new();
    app.focus(Pane::Results);
    app.active().grid = super::compare::grid(
        &["Id", "City"],
        (0..10000)
            .map(|id| vec![Number(id), Text(text.clone())])
            .collect(),
    );
    app.active().grid.toggle_column(1).unwrap();
    key(&mut app, Char('/'));
    app.input(Event::Paste("never_found".into()));
    key(&mut app, Enter);
    assert!(app.busy());
    assert!(paint(&mut app, 160, 46).contains("Filtering…"));
    assert!(app.export_error().is_some());
    key(&mut app, Down);
    assert_eq!(app.tab().grid.row, 1);

    key(&mut app, Char('/'));
    assert!(matches!(&app.dialog,Some(Dialog::Filter(p)) if p.order.text == "never_found"));
    for _ in "never_found".chars() {
        key(&mut app, Backspace);
    }
    app.input(Event::Paste("MALMÖ".into()));
    key(&mut app, Enter);
    key(&mut app, Down);
    app.active().grid.append(vec![
        vec![Number(10000), Text("Malmö".into())],
        vec![Number(10001), Text("Other".into())],
    ]);
    settle_with_timeout(&mut app, Duration::from_secs(15));
    let g = &app.tab().grid;
    assert_eq!(g.filter, "MALMÖ");
    assert_eq!(g.visible, (0..10001).collect::<Vec<_>>());
    assert!(g.hidden_match);
    assert_eq!(g.visible[g.row], 2);
    assert!(app.export_error().is_none());
}

#[test]
fn sorting_a_pending_filter_exports_only_the_sorted_matches() {
    use crate::grid::Value::{Number, Text};
    let mut app = App::new();
    app.focus(Pane::Results);
    app.active().grid = super::compare::grid(
        &["Group", "Id", "Note"],
        vec![
            vec![Number(2), Number(1), Text("hit".into())],
            vec![Number(1), Number(2), Text("hit".into())],
            vec![Number(1), Number(3), Text("a".repeat(300000))],
        ],
    );
    key(&mut app, Char('/'));
    app.input(Event::Paste("hit".into()));
    key(&mut app, Enter);
    // No tick between requests, even if a worker has already finished.
    key(&mut app, Char('s'));
    assert!(app.export_error().is_some());
    key(&mut app, Right);
    key(&mut app, Char('S'));
    key(&mut app, Char('S'));
    assert!(app.export_error().is_some());
    assert_eq!(app.tab().grid.visible, [0, 1, 2]);
    app.active()
        .grid
        .append(vec![vec![Number(1), Number(4), Text("hit".into())]]);
    settle(&mut app);
    let grid = &app.tab().grid;
    assert_eq!(grid.filter, "hit");
    assert_eq!(grid.visible, [3, 1, 0]);
    assert_eq!(grid.visible[grid.row], 0);
    assert!(app.export_error().is_none());
    assert!(app.export_scope().contains("3 of 4 rows"));
    assert!(app.export_scope().contains("filtered rows"));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("matches.json");
    app.save_export(radverk::export::Destination::check(path.clone()).unwrap());
    settle(&mut app);
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(path).unwrap()).unwrap(),
        serde_json::json!([
            {"Group": 1, "Id": 4, "Note": "hit"},
            {"Group": 1, "Id": 2, "Note": "hit"},
            {"Group": 2, "Id": 1, "Note": "hit"},
        ])
    );
}

#[test]
fn column_changes_preserve_pending_filter_sort_and_export() {
    use crate::grid::Value::{Number, Text};
    for (keys, columns) in [
        ("o", &[0][..]),
        (" ", &[1]),
        ("or", &[0, 1]),
        ("ou", &[0, 1]),
        ("r", &[0, 1]),
    ] {
        let mut app = App::new();
        app.focus(Pane::Results);
        app.active().grid = super::compare::grid(
            &["Id", "Note"],
            vec![
                vec![Number(2), Text("hit".into())],
                vec![Number(1), Text("hit".into())],
                vec![Number(3), Text("x".repeat(300000))],
            ],
        );
        key(&mut app, Char('/'));
        app.input(Event::Paste(":2 = hit".into()));
        key(&mut app, Enter);
        key(&mut app, Char('s'));
        key(&mut app, Char('v'));
        for ch in keys.chars() {
            key(&mut app, Char(ch));
            // Until the first tick the new view cannot be committed, even if
            // a worker finished before the column command.
            assert!(app.export_error().is_some(), "{keys:?} after {ch:?}");
        }
        key(&mut app, Esc);
        settle(&mut app);
        let g = &app.tab().grid;
        assert_eq!(g.filter, ":2 = hit");
        assert_eq!(g.visible, [1, 0]);
        assert_eq!(g.order(), columns, "{keys:?}");
        assert_eq!(g.hidden_match, !columns.contains(&1), "{keys:?}");
        assert!(app.export_error().is_none());
        assert!(app.export_scope().contains("2 of 3 rows"));
        if columns == [0] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("ids.json");
            app.save_export(radverk::export::Destination::check(path.clone()).unwrap());
            settle(&mut app);
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&std::fs::read(path).unwrap()).unwrap(),
                serde_json::json!([{"Id": 1}, {"Id": 2}])
            );
        }
    }
}

#[test]
fn cancelling_after_a_column_change_keeps_the_committed_hidden_match() {
    use crate::grid::Value::{Number, Text};
    let mut g = super::compare::grid(
        &["Id", "Note"],
        vec![
            vec![Number(1), Text("x".repeat(300000))],
            vec![Number(2), Text("short".into())],
        ],
    );
    g.filter = "short".into();
    g.refresh();
    for hide in [true, false] {
        let mut order = g.local_order();
        order.text = ":1 = 1".into();
        g.request_filter(order);
        g.set_columns_hidden(&[1], hide).unwrap();
        assert_eq!(g.pending_filter().unwrap().text, ":1 = 1");
        g.cancel_filter();
        assert_eq!(g.filter, "short");
        assert_eq!(g.visible, [1]);
        assert_eq!(g.hidden_match, hide);
    }
}

#[test]
fn cancelling_a_pending_filter_keeps_the_committed_view() {
    use crate::grid::Value::{Number, Text};
    let mut app = App::new();
    app.focus(Pane::Results);
    app.active().grid = super::compare::grid(
        &["Id", "Note"],
        vec![
            vec![Number(1), Text("a".repeat(300000))],
            vec![Number(2), Text("short".into())],
        ],
    );
    app.active().grid.filter = "short".into();
    app.active().grid.refresh();
    for mouse in [false, true] {
        key(&mut app, Char('/'));
        app.input(Event::Paste("er".into()));
        key(&mut app, Enter);
        key(&mut app, Char('s'));
        assert!(app.busy());
        if mouse {
            paint(&mut app, 120, 34);
            click(&mut app, Clear);
        } else {
            key(&mut app, Esc);
        }
        app.tick();
        assert!(!app.busy());
        assert_eq!(app.tab().grid.sort, None);
        assert_eq!(app.tab().grid.filter, "short");
        assert_eq!(app.tab().grid.visible, [1]);
    }
}

#[test]
fn pending_filter_stays_with_its_result_set() {
    use super::compare::{grid, pair};
    use crate::grid::Value::Text;
    let mut app = pair(
        grid(
            &["Note"],
            vec![vec![Text("a".repeat(300000))], vec![Text("hit".into())]],
        ),
        grid(&["Note"], vec![vec![Text("other".into())]]),
    );
    key(&mut app, Char('/'));
    app.input(Event::Paste("hit".into()));
    key(&mut app, Enter);
    assert!(app.tab().grid.pending_filter().is_some());

    app.active().change_result(1);
    app.tick();
    assert!(app.tab().grid.pending_filter().is_none());
    assert!(app.tab().grid.filter.is_empty());
    assert_eq!(app.tab().grid.visible, [0]);

    app.active().change_result(-1);
    settle(&mut app);
    assert_eq!(app.tab().grid.filter, "hit");
    assert_eq!(app.tab().grid.visible, [1]);
}

#[test]
fn large_row_ordinals_keep_headers_dividers_and_cell_hits_aligned() {
    use radverk::grid::{Column, Grid, Value};
    let mut app = App::new();
    let mut grid = Grid::new(
        vec![Column::new("id", "int", 8)],
        vec![vec![Value::Number(1)]],
    );
    grid.visible = vec![0; 1_000_000];
    app.active().grid = grid;
    app.focus(Pane::Results);
    for (w, h) in [(80, 24), (160, 46)] {
        let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
        for n in [99_999, 100_000, 999_999, 1_000_000] {
            app.active().grid.select(n - 1, 0, false);
            app.active().grid.top = 0;
            term.draw(|f| ui::draw(f, &mut app)).unwrap();
            let cell = find(&app, Cell(n - 1, 0));
            let label: String = (cell.x - 7..cell.x)
                .map(|x| term.backend().buffer()[(x, cell.y)].symbol())
                .collect();
            assert_eq!(label.trim(), n.to_string());
            assert_eq!(find(&app, Sort(0)).x, cell.x);
            assert_eq!(find(&app, Divider(0)).x, cell.right());
            click(&mut app, Cell(n - 2, 0));
            assert_eq!(app.tab().grid.row, n - 2);
        }
    }
}
