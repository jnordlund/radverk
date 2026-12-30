use super::*;

#[test]
fn inspector_reaches_the_end_of_a_large_value_and_discards_stale_rows() {
    use radverk::grid::{Column, Grid, Value::Text};
    let mut app = App::new();
    let long = format!("START\n{}THE LAST LINE", "東京\n".repeat(70_000));
    app.active().grid = Grid::new(
        vec![Column::new("Payload", "nvarchar", 16)],
        vec![vec![Text(long.clone())], vec![Text("next row".into())]],
    );
    key(&mut app, Enter);
    let first = paint(&mut app, 80, 24);
    assert!(app.inspector.busy());
    assert!(first.contains("Payload  nvarchar") && first.matches("START").count() == 2);
    assert!(!first.contains("Preparing row"));
    key(&mut app, Down);
    settle(&mut app);
    let r = find(&app, Inspector);
    let screen = paint(&mut app, 80, 24);
    // One occurrence in the grid and another inside the inspector.
    assert_eq!(screen.matches("next row").count(), 2);
    assert!(!screen.contains("Preparing row"));
    assert_eq!(app.tab().grid.row, 1);
    key(&mut app, Up);
    paint(&mut app, 80, 24);
    settle(&mut app);
    assert!(paint(&mut app, 80, 24).contains("Payload  nvarchar"));
    app.input(Event::Key(KeyEvent::new(PageDown, Mods::ALT)));
    paint(&mut app, 80, 24);
    assert_eq!(app.tab().grid.scroll, Some(app.page));
    app.input(Event::Key(KeyEvent::new(Home, Mods::ALT)));
    assert_eq!(app.tab().grid.scroll, Some(0));
    app.input(Event::Key(KeyEvent::new(End, Mods::ALT)));
    // The grid keeps the suffix in view even when the inspector scrolls away.
    let inspector_end = |app: &mut App| {
        let mut term = Terminal::new(TestBackend::new(80, 24)).unwrap();
        term.draw(|f| ui::draw(f, app)).unwrap();
        let buffer = term.backend().buffer();
        let contains_end = |area: Rect| {
            (area.y..area.bottom()).any(|y| {
                (area.x..area.right())
                    .map(|x| buffer[(x, y)].symbol())
                    .collect::<String>()
                    .contains("THE LAST LINE")
            })
        };
        assert!(contains_end(find(app, Cell(0, 0))));
        contains_end(find(app, Inspector))
    };
    assert!(inspector_end(&mut app));
    assert!(app.tab().grid.scroll.unwrap() > u16::MAX as usize);
    mouse(&mut app, Mouse::ScrollUp, r.x + 1, r.y + 4);
    assert!(!inspector_end(&mut app));
    click(&mut app, ScrollDetail(isize::MIN));
    paint(&mut app, 80, 24);
    assert_eq!(app.tab().grid.scroll, Some(0));
    click(&mut app, ScrollDetail(isize::MAX));
    assert!(inspector_end(&mut app));
    key(&mut app, Esc);
    assert_eq!(app.tab().grid.copy().unwrap(), long);
    assert_eq!(app.tab().grid.row, 0);
    assert!(!paint(&mut app, 80, 24).contains("Row detail"));
}

#[test]
fn inspector_preserves_viewport_and_selection_and_reveals_selected_field() {
    let mut app = App::new();
    app.act(Preview(3));
    app.active().grid.select(41, 48, false);
    app.active().grid.select(42, 49, true);
    paint(&mut app, 120, 34);
    let position = |a: &App| {
        let g = &a.tab().grid;
        (g.top, g.left, g.row, g.col, g.anchor, g.copy())
    };
    let before = position(&app);
    key(&mut app, Enter);
    let screen = paint(&mut app, 120, 34);
    assert!(screen.contains("Field50  int"));
    assert_eq!(position(&app), before);
    click(&mut app, Detail);
    assert!(!paint(&mut app, 120, 34).contains("Row detail"));
    assert_eq!(position(&app), before);
}

#[test]
fn raw_detail_keeps_the_selected_field_when_moving_between_rows() {
    use radverk::grid::{Column, Grid, Value::*};
    let mut a = App::new();
    a.focus(Pane::Results);
    a.active().grid = Grid::new(
        vec![Column::new("id", "int", 8), Column::new("note", "text", 12)],
        vec![
            vec![Null, Text("{\"a\":2}".into())],
            vec![Text("".into()), Text("   ".into())],
        ],
    );
    a.active().grid.col = 1;
    a.act(Detail);
    key(&mut a, Char('H'));
    key(&mut a, Char('R'));
    assert_eq!(a.tab().grid.detail_order(), [1]);
    assert!(paint(&mut a, 120, 34).contains("{\"a\":2}"));
    key(&mut a, Down);
    key(&mut a, Char('R'));
    assert_eq!((a.tab().grid.row, a.tab().grid.col), (1, 1));
    assert!(paint(&mut a, 120, 34).contains("whitespace"));
    key(&mut a, Left);
    assert_eq!(a.tab().grid.detail_order(), [0, 1]);
    assert!(paint(&mut a, 120, 34).contains("empty string"));
    key(&mut a, Up);
    assert!(paint(&mut a, 120, 34).contains("SQL NULL"));
}

#[test]
fn field_search_replaces_the_range_only_when_it_finds_a_cell() {
    use radverk::{
        export::{RowFormat, View},
        grid::Value::*,
    };
    for (expanded, term) in [(false, "City"), (true, "stockholm")] {
        let mut app = App::new();
        app.focus(Pane::Results);
        let mut grid = super::compare::grid(
            &["Id", "Name", "City"],
            vec![
                vec![Number(1), Text("Anna".into()), Text("Uppsala".into())],
                vec![Number(2), Text("Johan".into()), Text("Stockholm".into())],
            ],
        );
        grid.select(1, 1, true);
        app.active().grid = grid;
        key(&mut app, Enter);
        if expanded {
            key(&mut app, Char('Z'));
        }
        for search in ["absent", term] {
            assert_eq!(app.tab().grid.copy().unwrap(), "1\tAnna\n2\tJohan");
            key(&mut app, Char('G'));
            app.input(Event::Paste(search.into()));
            key(&mut app, Enter);
            settle(&mut app);
            if search == "absent" {
                assert!(paint(&mut app, 120, 34).contains("No matching field"));
                key(&mut app, Esc);
            }
        }
        let g = &app.tab().grid;
        assert_eq!((g.row, g.col, g.anchor), (1, 2, None));
        assert_eq!(g.copy().unwrap(), "Stockholm");
        let selected = View::selection(g).unwrap();
        assert_eq!(
            selected.row_text(RowFormat::Csv).unwrap(),
            "\"City\"\r\n\"Stockholm\"\r\n"
        );
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&selected.row_text(RowFormat::Json).unwrap())
                .unwrap(),
            serde_json::json!([{"City": "Stockholm"}])
        );
        key(&mut app, Esc);
        assert_eq!(app.tab().grid.copy().unwrap(), "Stockholm");
    }
}

#[test]
fn find_pin_and_copy_only_visible_source_fields() {
    use radverk::{
        export::{RowFormat::*, View},
        grid::Value::*,
    };
    let mut a = App::new();
    a.focus(Pane::Results);
    let mut g = super::compare::grid(
        &["Id", "A]B", "Hidden"],
        vec![vec![
            Number(1),
            Text("O'Malley".into()),
            Text("secret".into()),
        ]],
    );
    g.toggle_column(2).unwrap();
    a.active().grid = g;
    key(&mut a, Enter);
    key(&mut a, Char('G'));
    a.input(Event::Paste("secret".into()));
    key(&mut a, Enter);
    settle(&mut a);
    assert!(paint(&mut a, 80, 24).contains("No matching field"));
    key(&mut a, Esc);
    key(&mut a, Char('G'));
    a.input(Event::Paste("MALLEY".into()));
    key(&mut a, Enter);
    settle(&mut a);
    assert_eq!(a.tab().grid.col, 1);
    key(&mut a, Char('P'));
    assert_eq!(a.tab().grid.detail_order(), [1, 0]);
    key(&mut a, Char('Z'));
    assert_eq!(a.tab().grid.detail_order(), [1]);
    let g = &a.tab().grid;
    assert_eq!(g.order(), [0, 1]);
    let v = View::current_row(g).unwrap();
    assert!(
        v.row_text(Insert)
            .unwrap()
            .contains("[A]]B]) VALUES (1, N'O''Malley')")
    );
    for format in [Json, Csv, Insert] {
        let text = v.row_text(format).unwrap();
        assert!(text.contains("Malley") && !text.contains("secret"));
    }
    assert!(a.history.is_empty());
}

#[test]
fn pending_detail_tracks_selection_width_and_full_value_search() {
    use radverk::grid::{Column, Grid, Value::Text};
    let mut app = App::new();
    let large = "A\u{30a}🌍東京ö👩‍💻abc ".repeat(20_000);
    let second = format!("SECOND\n{large}needle");
    app.active().grid = Grid::new(
        vec![Column::new("Payload", "text", 12)],
        vec![
            vec![Text(format!("FIRST\n{large}"))],
            vec![Text(second.clone())],
        ],
    );
    key(&mut app, Enter);
    for (row, w, expected, other) in [
        (0, 80, "FIRST", "SECOND"),
        (1, 160, "SECOND", "FIRST"),
        (0, 120, "FIRST", "SECOND"),
        (1, 80, "SECOND", "FIRST"),
    ] {
        app.active().grid.select(row, 0, false);
        let mut term = Terminal::new(TestBackend::new(w, 24)).unwrap();
        term.draw(|f| ui::draw(f, &mut app)).unwrap();
        let r = find(&app, Inspector);
        let text: String = (r.y..r.bottom())
            .flat_map(|y| (r.x..r.right()).map(move |x| (x, y)))
            .map(|xy| term.backend().buffer()[xy].symbol())
            .collect();
        assert!(text.contains(expected) && !text.contains(other));
    }
    settle(&mut app);
    paint(&mut app, 80, 24);
    settle(&mut app);
    assert_eq!(app.tab().grid.copy().unwrap(), second);
    key(&mut app, Char('G'));
    app.input(Event::Paste("needle".into()));
    key(&mut app, Enter);
    settle(&mut app);
    assert_eq!(app.tab().grid.detail_search, "needle");
}
