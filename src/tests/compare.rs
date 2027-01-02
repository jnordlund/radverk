use super::*;
use crate::{
    compare::Command as C,
    grid::{
        Column, Grid, Row,
        Value::{Decimal, Null, Number, Text},
    },
};

pub(super) fn grid(names: &[&str], rows: Vec<Row>) -> Grid {
    Grid::new(
        names
            .iter()
            .map(|n| Column::new(n, "fixture", 12))
            .collect(),
        rows,
    )
}

pub(super) fn pair(a: Grid, b: Grid) -> App {
    let mut app = query_fixture("PROD");
    let tab = app.active();
    tab.grid = a;
    tab.status = Status::Done;
    tab.query.sets = vec![Grid::default(), b];
    app.focus(Pane::Results);
    app
}

fn compare(app: &mut App) -> String {
    for k in [Char('d'), Enter, Enter] {
        key(app, k);
    }
    settle(app);
    paint(app, 80, 24)
}

fn filtering_result() -> Grid {
    let mut g = grid(&["Id"], (1..=8192).map(|id| vec![Number(id)]).collect());
    g.request_filter(crate::grid::LocalOrder {
        text: ":1 = 8192".into(),
        keys: vec![],
    });
    // Only the UI tick can publish the worker's result.
    assert!(g.pending_filter().is_some());
    g
}

#[test]
fn comparison_waits_for_a_before_capturing_rows_and_scope() {
    let mut app = pair(filtering_result(), grid(&["Id"], vec![vec![Number(1)]]));
    key(&mut app, Char('d'));
    assert!(app.dialog.is_none() && app.notice.contains("Wait for the local filter"));
    settle(&mut app);
    let screen = compare(&mut app);
    assert!(screen.contains("1/8192 rows · 1/1 columns · Filtered"));
    assert!(screen.contains("Only A 1   Only B 1   Same 0"), "{screen}");
}

#[test]
fn comparison_updates_b_when_another_tab_finishes_filtering() {
    let mut app = query_fixture("DEV");
    let a = app.active();
    a.preview = true;
    a.status = Status::TablePreview;
    a.grid = grid(&["Id"], vec![vec![Number(1)]]);
    let mut b = app.blank(0, "Other", "");
    b.status = Status::Partial;
    b.query.sets.push(Grid::default());
    b.grid = filtering_result();
    app.tabs.push(b);
    app.focus(Pane::Results);
    key(&mut app, Char('d'));
    for _ in 0..2 {
        paint(&mut app, 80, 24);
        click(&mut app, Confirm);
    }
    assert!(paint(&mut app, 80, 24).contains("Choose result B"));
    settle(&mut app);
    key(&mut app, Enter);
    key(&mut app, Enter);
    settle(&mut app);
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("1/8192 rows · 1/1 columns · Partial batch · Filtered"));
    assert!(screen.contains("Only A 1   Only B 1   Same 0"), "{screen}");
}

#[test]
fn comparison_keeps_pending_b_in_place_and_updates_it_before_swapping() {
    let ready = || grid(&["Id"], vec![vec![Number(1)]]);
    let mut app = pair(filtering_result(), ready());
    app.active().change_result(1);
    app.active().query.sets.push(ready());
    key(&mut app, Char('d'));
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("Filtering…") && !screen.contains("8192/8192"));
    click(&mut app, CompareCommand(C::Option(2)));
    key(&mut app, Enter);
    let Some(Dialog::Compare(panel)) = &app.dialog else {
        panic!()
    };
    assert!(panel.choosing && panel.a.label.contains("Result 2"));
    assert_eq!(panel.target, 0);
    assert!(panel.targets[0].label.contains("Result 1"));
    // Another ready result is still available while B is filtering.
    for k in [Down, Enter] {
        key(&mut app, k);
    }
    assert!(paint(&mut app, 80, 24).contains("Enter Compare"));
    for k in [Esc, Up, F(2), Enter] {
        key(&mut app, k);
    }
    assert!(paint(&mut app, 80, 24).contains("Choose result B"));
    settle(&mut app);
    for k in [F(2), Enter, Enter] {
        key(&mut app, k);
    }
    settle(&mut app);
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("Only A 1   Only B 1   Same 0"), "{screen}");
    let dir = tempfile::tempdir().unwrap();
    let file = export_comparison(
        &mut app,
        &dir.path().join("filtered.json"),
        "Export includes",
    );
    let rows: serde_json::Value = serde_json::from_str(&file).unwrap();
    assert_eq!(rows[0]["Scope A"], "1/8192 rows · 1/1 columns · Filtered");
    assert_eq!(rows[0]["Scope B"], "1/1 rows · 1/1 columns");
}

#[test]
fn align_by_name_and_key_preserving_both_results_and_sql() {
    let mut a = grid(
        &["Id", "City", "Hidden"],
        vec![
            vec![Number(3), Text("Åre".into()), Null],
            vec![Number(2), Null, Null],
            vec![Number(1), Text("Malmö".into()), Null],
        ],
    );
    a.toggle_column(2).unwrap();
    a.select(1, 1, false);
    let b = grid(
        &["City", "Id"],
        vec![
            vec![Text("Malmö".into()), Number(1)],
            vec![Text("NULL".into()), Number(2)],
            vec![Text("Oslo".into()), Number(4)],
        ],
    );
    let mut app = pair(a, b);
    app.active().editor.insert("SELECT 'unsaved'");
    let mut origin = radverk::db::execution::Origin::new(&app.sources[0].profile, "other");
    origin.sets = vec!["other".into(), "other".into()];
    app.active().query.origin = Some(Box::new(origin));
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("d Compare") && screen.contains("F12 TX"));
    click(&mut app, CompareData);
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("Result 2 · PROD · fixture / other") && screen.contains("2/3 columns"));
    click(&mut app, Confirm);
    assert!(paint(&mut app, 80, 24).contains("[x]  Id"));
    click(&mut app, Confirm);
    settle(&mut app);
    let screen = paint(&mut app, 80, 24);
    for label in [
        "Changed 1",
        "Only A 1",
        "Only B 1",
        "Same 1",
        r#"NULL → "NULL""#,
        "Id=3",
        "Id=4",
    ] {
        assert!(screen.contains(label), "{label}: {screen}");
    }
    click(&mut app, CompareCommand(C::Select(0)));
    settle(&mut app);
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("A   NULL") && screen.contains("B   \"NULL\""));
    key(&mut app, Esc);
    mouse(&mut app, Mouse::ScrollDown, 9, 10);
    key(&mut app, Enter);
    settle(&mut app);
    assert!(paint(&mut app, 80, 24).contains("A   \"Åre\""));
    key(&mut app, Char('q'));
    assert!(app.dialog.is_none() && !app.quit && app.tab().query.session.is_none());
    assert_eq!(app.tab().editor.text(), "SELECT 'unsaved'");
    assert_eq!(app.tab().grid.row, 1);
    assert_eq!(app.tab().grid.visible, [0, 1, 2]);
    assert_eq!(app.tab().query.current, 0);
    key(&mut app, Char(']'));
    assert_eq!(app.tab().grid.rows[0][1], Number(1));
}

#[test]
fn composite_keys_reject_ambiguous_rows_and_keep_decimal_precision() {
    let result = |extra| {
        grid(
            &["Group", "Seq", "Cost"],
            vec![
                vec![
                    Number(5),
                    Number(1),
                    Decimal {
                        units: 100,
                        scale: 2,
                    },
                ],
                vec![
                    Number(5),
                    Number(2),
                    Decimal {
                        units: 10_i128.pow(37) + extra,
                        scale: 2,
                    },
                ],
            ],
        )
    };
    let mut app = pair(result(0), result(1));
    assert!(compare(&mut app).contains("Duplicate key in A"));
    click(&mut app, CompareCommand(C::Select(1)));
    key(&mut app, Enter);
    settle(&mut app);
    let screen = paint(&mut app, 120, 34);
    assert!(
        screen.contains("Changed 1")
            && screen.contains("Same 1")
            && screen.contains("Group=5, Seq=2")
    );
    key(&mut app, Esc);
    key(&mut app, Char(' '));
    key(&mut app, Up);
    key(&mut app, Char(' '));
    key(&mut app, Enter);
    assert!(paint(&mut app, 80, 24).contains("at least one key"));
}

#[test]
fn preview_and_filtered_partial_results_use_only_visible_loaded_rows() {
    let mut app = query_fixture("DEV");
    app.sources.push(query_fixture("PROD").sources.remove(0));
    let mut page = radverk::db::execution::Origin::new(&app.sources[0].profile, "preview");
    page.sets.push("preview".into());
    let t = app.active();
    t.query.origin = Some(Box::new(page));
    t.preview = true;
    t.status = Status::TablePreview;
    t.grid = grid(&["n"], vec![vec![Number(1)]]);
    let mut other = app.blank(1, "query", "SELECT 1");
    other.grid = grid(&["n"], vec![vec![Number(2)], vec![Number(1)]]);
    other.grid.filter = "1".into();
    other.grid.refresh();
    other.grid.messages = true;
    other.status = Status::Partial;
    other.query.sets.push(Grid::default());
    let mut origin = radverk::db::execution::Origin::new(&app.sources[1].profile, "query");
    origin.sets.push("query".into());
    other.query.origin = Some(Box::new(origin));
    app.tabs.push(other);
    app.focus(Pane::Results);
    let screen = compare(&mut app);
    for label in [
        "Page 1 · DEV",
        "Page only",
        "Result 1 · PROD",
        "1/2 rows",
        "Partial",
        "Filtered",
        "Same 1",
        "No differences",
    ] {
        assert!(screen.contains(label), "{label}: {screen}");
    }
    assert!(app.tabs[1].grid.messages);
    key(&mut app, Char('q'));
    app.tabs[1].status = Status::Failed;
    key(&mut app, Char('d'));
    assert!(app.dialog.is_none() && app.notice.contains("second result"));
    app.active().status = Status::ReloadRequired;
    key(&mut app, Char('d'));
    assert!(app.dialog.is_none() && app.notice.contains("finished result"));
}

#[test]
fn original_row_reveals_a_preview_left_on_messages() {
    for (w, h) in [(80, 24), (120, 34)] {
        let mut app = query_fixture("DEV");
        let a = app.active();
        a.preview = true;
        a.status = Status::TablePreview;
        a.grid = grid(&["Id"], vec![vec![Number(1)]]);
        let mut b = app.blank(0, "Other", "");
        b.preview = true;
        b.status = Status::TablePreview;
        b.grid = grid(&["Id"], vec![vec![Number(1)], vec![Number(2)]]);
        b.grid.messages = true;
        app.tabs.push(b);
        app.focus(Pane::Results);
        assert!(compare(&mut app).contains("Only B 1"));
        assert!(app.tabs[1].grid.messages);
        if w == 80 {
            key(&mut app, Char('b'));
        } else {
            paint(&mut app, w, h);
            click(&mut app, CompareCommand(C::Original(true)));
        }
        assert!(app.dialog.is_none());
        assert_eq!(app.current, 1);
        assert!(!app.tab().grid.messages);
        assert_eq!(app.tab().grid.row, 1);
        paint(&mut app, w, h);
        find(&app, Cell(1, 0));
    }
}

#[test]
fn invalid_schemas_null_duplicate_and_mixed_key_types_are_explicit() {
    for (b, message) in [
        (grid(&["Id", "Id"], vec![]), "unique, non-empty"),
        (grid(&[""], vec![]), "unique, non-empty"),
        (grid(&["id"], vec![]), "names must match"),
        (grid(&["Id"], vec![vec![Null]]), "NULL key in B"),
        (
            grid(&["Id"], vec![vec![Text("1".into())]]),
            "Key types differ",
        ),
        (
            grid(&["Id"], vec![vec![Number(1)], vec![Number(1)]]),
            "Duplicate key in B",
        ),
    ] {
        let mut app = pair(grid(&["Id"], vec![vec![Number(1)]]), b);
        assert!(compare(&mut app).contains(message), "{message}");
    }
}

#[test]
fn empty_and_large_sets_and_wrapped_details_can_be_navigated() {
    let empty = || grid(&["Id", "Text"], vec![]);
    assert!(compare(&mut pair(empty(), empty())).contains("No differences"));
    let rows = (1..=100_000)
        .rev()
        .map(|i| {
            vec![
                Number(i),
                Text(if i == 100_000 {
                    format!("{}END", "東京".repeat(1500))
                } else {
                    String::new()
                }),
            ]
        })
        .collect();
    let mut app = pair(empty(), grid(&["Id", "Text"], rows));
    assert!(compare(&mut app).contains("Only B 100000"));
    key(&mut app, End);
    assert!(paint(&mut app, 80, 24).contains("Id=100000"));
    key(&mut app, Enter);
    settle(&mut app);
    key(&mut app, End);
    assert!(paint(&mut app, 80, 24).contains("END\""));
    key(&mut app, Home);
    assert!(paint(&mut app, 80, 24).contains("Key   \"Id\" = 100000"));
}

#[test]
fn grid_rules_match_equal_instants_and_scales_and_explain_numeric_type_changes() {
    use crate::grid::Value::Instant;
    let result = |time: &str, units, scale, count| {
        grid(
            &["Instant", "Amount", "Count"],
            vec![vec![
                Instant(time.parse().unwrap()),
                Decimal { units, scale },
                count,
            ]],
        )
    };
    let mut app = pair(
        result("2026-12-17T10:00:00+01:00", 10, 1, Number(1)),
        result(
            "2026-12-17T09:00:00Z",
            100,
            2,
            Decimal { units: 1, scale: 0 },
        ),
    );
    assert!(compare(&mut app).contains("Changed 1"));
    key(&mut app, Enter);
    settle(&mut app);
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("A   1 (integer)") && screen.contains("B   1 (decimal)"));
    assert!(!screen.contains("\"Amount\""));
}

#[test]
fn ambiguous_composite_key_links_to_its_original_result() {
    let result = |seq| {
        grid(
            &["Group", "Seq", "Cost"],
            vec![
                vec![Number(4), Number(1), Number(10)],
                vec![Number(5), Number(1), Number(30)],
                vec![Number(5), Number(seq), Number(40)],
            ],
        )
    };
    let mut app = pair(result(2), result(1));
    assert!(compare(&mut app).contains("Duplicate key in A"));
    click(&mut app, CompareCommand(C::Select(1)));
    key(&mut app, Enter);
    settle(&mut app);
    assert!(paint(&mut app, 120, 34).contains("Duplicate key in B"));
    key(&mut app, Char('b'));
    assert!(app.dialog.is_none());
    assert_eq!(app.tab().query.current, 1);
    assert_eq!(app.tab().grid.row, 1);
}

#[test]
fn binary_and_hex_text_are_distinct_but_both_searchable() {
    use radverk::grid::{Binary, Value};
    let columns = ["Id", "Payload"];
    let bytes = |data: &[u8]| Value::Binary(Binary::from_bytes(data));
    let mut a = grid(
        &columns,
        vec![
            vec![Number(1), bytes(&[0, 255, 16])],
            vec![Number(2), bytes(&[0])],
            vec![Number(3), Text("0x00FF10".into())],
        ],
    );
    a.sort_by(1);
    assert_eq!(a.visible, [1, 0, 2]);
    a.filter = "ff10".into();
    a.refresh();
    assert_eq!(a.visible, [0, 2]);
    let b = grid(&columns, vec![vec![Number(1), Text("0x00FF10".into())]]);
    let mut app = pair(a, b);
    let screen = compare(&mut app);
    assert!(screen.contains("Changed 1") && screen.contains(r#"0x00FF10 → "0x00FF10""#));
}

#[test]
fn empty_search_and_status_filters_do_not_claim_identical_inputs() {
    let mut app = pair(
        grid(&["Id"], vec![vec![Number(1)]]),
        grid(&["Id"], vec![vec![Number(1)], vec![Number(2)]]),
    );
    assert!(compare(&mut app).contains("Id=2"));
    for (w, h) in [(80, 24), (120, 34)] {
        key(&mut app, Char('/'));
        app.input(Event::Paste("absent".into()));
        key(&mut app, Enter);
        settle(&mut app);
        let screen = paint(&mut app, w, h);
        assert!(screen.contains("Only B 1") && screen.contains("Same 1"));
        assert!(screen.contains("No matching differences") && !screen.contains("No differences"));
        assert!(screen.contains("Ctrl+U Clear search"));
        if w == 80 {
            ctrl(&mut app, 'u');
        } else {
            click(&mut app, CompareCommand(C::ClearSearch));
        }
        settle(&mut app);
        assert!(paint(&mut app, w, h).contains("Id=2"));
    }
    key(&mut app, F(2));
    settle(&mut app);
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("F2 Changed") && screen.contains("No rows with this status"));
    assert!(!screen.contains("No differences"));
}

#[test]
fn clear_comparison_input_preserves_applied_search_and_export_scope() {
    let mut app = pair(
        grid(&["Id"], vec![vec![Number(1)]]),
        grid(&["Id"], vec![vec![Number(2)]]),
    );
    compare(&mut app);
    key(&mut app, Char('/'));
    app.input(Event::Paste("absent".into()));
    ctrl(&mut app, 'u');
    app.input(Event::Paste("2".into()));
    key(&mut app, Enter);
    settle(&mut app);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("matches.json");
    key(&mut app, Char('x'));
    app.input(Event::Paste("report.json".into()));
    ctrl(&mut app, 'u');
    assert!(paint(&mut app, 80, 24).contains("New .csv/.json/.xlsx · ▏"));
    app.input(Event::Paste(path.display().to_string()));
    key(&mut app, Enter);
    settle(&mut app);
    let data: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(data.as_array().unwrap().len(), 1);
    assert_eq!(data[0]["Status"], "Only B");
}

#[test]
fn explicit_mapping_filters_and_report_export_preserve_originals() {
    let mut app = pair(
        grid(
            &["Id", "Price"],
            vec![vec![Number(1), Number(10)], vec![Number(2), Number(4)]],
        ),
        grid(
            &["Code", "Price"],
            vec![vec![Number(1), Number(12)], vec![Number(2), Number(4)]],
        ),
    );
    for k in [Char('d'), Enter, Enter] {
        key(&mut app, k)
    }
    assert!(paint(&mut app, 80, 24).contains("names must match"));
    click(&mut app, CompareCommand(C::Option(2)));
    key(&mut app, Enter);
    settle(&mut app);
    assert!(paint(&mut app, 80, 24).contains("Changed 1"));
    key(&mut app, Enter);
    settle(&mut app);
    let s = paint(&mut app, 80, 24);
    assert!(s.contains("Δ 2") && s.contains("20.00%"), "{s}");
    key(&mut app, Esc);
    for _ in 0..4 {
        key(&mut app, F(2));
        settle(&mut app)
    }
    assert!(paint(&mut app, 80, 24).contains("Same    "));
    key(&mut app, Char('/'));
    app.input(Event::Paste("no matches".into()));
    key(&mut app, Enter);
    settle(&mut app);
    assert!(paint(&mut app, 80, 24).contains("No matching rows"));
    ctrl(&mut app, 'u');
    settle(&mut app);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("compared.json");
    for _ in 0..2 {
        key(&mut app, Char('x'));
        app.input(Event::Paste(path.display().to_string()));
        key(&mut app, Enter);
        settle(&mut app);
    }
    assert!(paint(&mut app, 80, 24).contains("Choose a new file"));
    let data: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(data[0]["Status"], "Same");
    assert_eq!(data.as_array().unwrap().len(), 1);
    assert!(app.history.is_empty() && app.tab().grid.rows[0][1] == Number(10));
}

#[test]
fn mapping_is_bijective_and_keys_are_exact_even_with_tolerance() {
    let mut app = pair(
        grid(
            &["Id", "Label"],
            vec![
                vec![Text("a".into()), Text(" One".into())],
                vec![Text("A".into()), Text("Two".into())],
            ],
        ),
        grid(
            &["Id", "Label"],
            vec![
                vec![Text("a".into()), Text("one".into())],
                vec![Text("A".into()), Text("two".into())],
            ],
        ),
    );
    for k in [Char('d'), F(2), Enter, F(2), Enter] {
        key(&mut app, k)
    }
    assert!(paint(&mut app, 80, 24).contains("map each"));
    for k in [F(2), F(3), F(4), Enter] {
        key(&mut app, k)
    }
    settle(&mut app);
    assert!(paint(&mut app, 80, 24).contains("Same 2"));
}

#[test]
fn comparison_follows_each_recorded_context_even_after_swapping_sides() {
    let make = || grid(&["Id"], vec![vec![Number(1)]]);
    let mut app = pair(make(), make());
    let mut origin = radverk::db::execution::Origin::new(&app.sources[0].profile, "BeforeUse");
    origin.sets = vec!["BeforeUse".into(), "AfterUse".into()];
    origin.mixed = true;
    app.active().query.origin = Some(Box::new(origin));
    app.active().query.database = Some("AfterUse".into());
    app.sources[0].profile.name = "Changed".into();
    assert!(paint(&mut app, 120, 34).contains("Mixed · set context PROD / BeforeUse"));
    key(&mut app, Char('d'));
    let a = "Result 1 · PROD · fixture / BeforeUse · Mixed";
    let b = "Result 2 · PROD · fixture / AfterUse · Mixed";
    for (first, second) in [(a, b), (b, a)] {
        let Some(Dialog::Compare(panel)) = &app.dialog else {
            panic!()
        };
        assert!(panel.a.label.contains(first));
        assert!(panel.targets[0].label.contains(second));
        key(&mut app, F(2));
    }
    key(&mut app, Esc);
    app.active().query.origin = None;
    key(&mut app, Char('d'));
    let Some(Dialog::Compare(panel)) = &app.dialog else {
        panic!()
    };
    assert!(panel.a.label.contains("Source unconfirmed"));
    assert!(panel.targets[0].label.contains("Source unconfirmed"));
}

#[test]
#[ignore = "requires scripts/test-mssql.py"]
fn isolated_result_context() {
    use crate::columns::scope;
    let mut app = isolated_sources();
    let run = |app: &mut App, first: &str| {
        let sql = format!(
            "USE {first}; SELECT 1 AS Id, 2 AS Note; USE radverk_test; SELECT 3 AS Id, 4 AS Note;"
        );
        app.active().editor.select_all();
        app.active().editor.insert(&sql);
        app.run_editor(radverk::db::execution::Mode::Run);
        settle_with_timeout(app, Duration::from_secs(20));
        assert_eq!(
            app.tab().status,
            Status::Done,
            "{}",
            app.tab().query.messages
        );
    };
    app.active().file = Some(crate::files::Document {
        path: "context.sql".into(),
        original: String::new(),
    });
    run(&mut app, "radverk_alt");
    app.focus(Pane::Results);
    key(&mut app, Char('d'));
    let Some(Dialog::Compare(panel)) = &app.dialog else {
        panic!()
    };
    assert!(panel.a.label.contains(" / radverk_alt · Mixed"));
    assert!(panel.targets[0].label.contains(" / radverk_test · Mixed"));
    key(&mut app, Esc);
    let fingerprint = scope(app.tab(), &app.sources, &app.tab().grid, 0).unwrap();
    app.active().grid.toggle_column(1).unwrap();
    let layout = app.tab().grid.layout_snapshot();
    app.result_layouts.data.insert(fingerprint, layout);
    for (db, hidden) in [("radverk_test", false), ("radverk_alt", true)] {
        run(&mut app, db);
        assert_eq!(app.tab().grid.cols[1].hidden, hidden);
    }

    // Actual plans are separate row sets interleaved with data in the same batch.
    app.active().editor.select_all();
    // Read the same table in both contexts. A three-part name does not change the session.
    app.active().editor.insert(
        "USE radverk_alt; SELECT id FROM radverk_test.dbo.Probe;
         USE radverk_test; SELECT id FROM dbo.Probe;",
    );
    app.focus(Pane::Editor);
    key(&mut app, F(10));
    paint(&mut app, 100, 28);
    click(&mut app, Confirm);
    settle_with_timeout(&mut app, Duration::from_secs(20));
    assert_eq!(
        app.tab().status,
        Status::Profiled,
        "{}",
        app.tab().query.messages
    );
    assert!(app.tab().has_plan(), "{}", app.tab().query.messages);
    app.act(PlanTree);
    settle(&mut app);
    key(&mut app, Char('c'));
    settle(&mut app);
    let Some(Dialog::Plan(panel)) = &app.dialog else {
        panic!()
    };
    let choices = &panel.comparison.as_ref().unwrap().choices;
    let labels: Vec<_> = choices.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(labels.len(), 2, "{labels:?}");
    assert!(labels[0].ends_with(" / radverk_alt · Mixed"), "{labels:?}");
    assert!(labels[1].ends_with(" / radverk_test · Mixed"), "{labels:?}");
}

#[test]
fn message_only_batch_cannot_supply_either_side_but_an_empty_select_can() {
    let mut app = query_fixture("DEV");
    let a = app.active();
    a.grid = grid(&["Result"], vec![vec![Number(1)]]);
    a.status = Status::Done;
    a.query.sets = vec![Grid::default()];
    let mut b = app.blank(0, "PrintOnly", "PRINT 'hello'");
    b.status = Status::Done;
    b.grid = Grid::new(vec![Column::new("Result", "", 16)], vec![]);
    b.grid.messages = true;
    b.query.outcome = Some(radverk::db::execution::Outcome::Complete);
    b.query.messages = "hello".into();
    app.tabs.push(b);
    app.focus(Pane::Results);
    key(&mut app, Char('d'));
    assert!(app.dialog.is_none() && app.notice.contains("second result"));
    app.act(Switch(1));
    app.act(CompareData);
    assert!(app.dialog.is_none() && app.notice.contains("finished result"));
    app.tabs[1].query.sets.push(Grid::default());
    app.act(Switch(0));
    app.focus(Pane::Results);
    assert!(compare(&mut app).contains("Only A 1"));
    assert!(app.tabs[1].grid.messages);
}

#[test]
#[ignore = "requires scripts/test-mssql.py"]
fn isolated_comparison_inputs() {
    let mut app = isolated_sources();
    let run = |app: &mut App, sql: &str| {
        app.active().editor.select_all();
        app.active().editor.insert(sql);
        app.run_editor(radverk::db::execution::Mode::Run);
        settle_with_timeout(app, Duration::from_secs(20));
        assert_eq!(
            app.tab().status,
            Status::Done,
            "{}",
            app.tab().query.messages
        );
    };
    run(&mut app, "SELECT 1 AS [Result];");
    app.act(New);
    for sql in ["PRINT N'hello';", "CREATE TABLE #empty (id int);"] {
        run(&mut app, sql);
        assert!(app.tab().query.sets.is_empty());
        app.act(Switch(0));
        app.act(CompareData);
        assert!(app.dialog.is_none() && app.notice.contains("second result"));
        app.act(Switch(1));
    }
    run(&mut app, "SELECT id AS [Result] FROM #empty;");
    assert!(app.tab().grid.rows.is_empty());
    assert_eq!(app.tab().query.sets.len(), 1);
    app.focus(Pane::Results);
    assert!(compare(&mut app).contains("Only B 1"));
}

fn export_comparison(app: &mut App, path: &std::path::Path, warning: &str) -> String {
    use std::io::Read;
    key(app, Char('x'));
    let screen = paint(app, 80, 24);
    assert!(screen.contains(warning), "{screen}");
    app.input(Event::Paste(path.display().to_string()));
    key(app, Enter);
    settle(app);
    assert!(paint(app, 80, 24).contains("Comparison exported"));
    if path.extension().unwrap() == "xlsx" {
        let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
        let mut xml = String::new();
        zip.by_name("xl/worksheets/sheet1.xml")
            .unwrap()
            .read_to_string(&mut xml)
            .unwrap();
        xml
    } else {
        std::fs::read_to_string(path).unwrap()
    }
}

#[test]
fn comparison_files_identify_partial_sides_and_keep_scope_without_matches() {
    let dir = tempfile::tempdir().unwrap();
    for (a_partial, b_partial, warning) in [
        (true, false, "Partial input A"),
        (false, true, "Partial input B"),
        (true, true, "Partial inputs A and B"),
    ] {
        let mut a = grid(&["Id", "X"], vec![vec![Number(1), Number(2)]]);
        let mut b = grid(&["Id", "X"], vec![vec![Number(1), Number(3)]]);
        a.partial = a_partial;
        b.partial = b_partial;
        let mut app = pair(a, b);
        assert!(compare(&mut app).contains("Changed 1"));
        key(&mut app, F(2));
        settle(&mut app);
        for empty in [false, true] {
            if empty {
                key(&mut app, Char('/'));
                app.input(Event::Paste("private-search".into()));
                key(&mut app, Enter);
                settle(&mut app);
            }
            for ext in ["json", "csv", "xlsx"] {
                let name = format!("{a_partial}-{b_partial}-{empty}.{ext}");
                let file = export_comparison(&mut app, &dir.path().join(name), warning);
                for field in [
                    "Status",
                    "Keys and differences",
                    "Scope A",
                    "Scope B",
                    "Report view",
                ] {
                    assert!(file.contains(field), "{field} in {ext}");
                }
                let view = if empty {
                    "Changed · Search active · Matches 0"
                } else {
                    "Changed · Matches 1"
                };
                assert!(file.contains(view), "{file}");
                assert!(!file.contains("private-search"));
                assert_eq!(
                    file.matches("Partial").count(),
                    usize::from(a_partial) + usize::from(b_partial)
                );
                if ext == "json" {
                    let rows: serde_json::Value = serde_json::from_str(&file).unwrap();
                    assert_eq!(rows.as_array().unwrap().len(), 1);
                    let row = &rows[0];
                    assert_eq!(row["Status"], if empty { "Scope" } else { "Changed" });
                    assert_eq!(
                        row["Keys and differences"].as_str().unwrap().is_empty(),
                        empty
                    );
                    for (field, partial) in [("Scope A", a_partial), ("Scope B", b_partial)] {
                        assert_eq!(row[field].as_str().unwrap().contains("Partial"), partial);
                    }
                }
            }
        }
    }
}

#[test]
fn comparison_export_follows_swapped_pages_and_filters_without_leaking_labels() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = query_fixture("DEV");
    let a = app.active();
    a.preview = true;
    a.cell.page.offset = 100;
    a.status = Status::TablePreview;
    a.grid = grid(
        &["Id", "Note"],
        vec![vec![Number(1), Text("hidden-value".into())]],
    );
    a.grid.toggle_column(1).unwrap();
    let mut b = app.blank(0, "private-label", "SELECT 1");
    b.grid = grid(&["Id"], vec![vec![Number(1)], vec![Number(2)]]);
    b.grid.filter = "1".into();
    b.grid.refresh();
    b.status = Status::Partial;
    b.query.sets.push(Grid::default());
    app.tabs.push(b);
    app.focus(Pane::Results);
    for code in [Char('d'), F(2), Enter, Enter] {
        key(&mut app, code);
    }
    settle(&mut app);
    assert!(paint(&mut app, 80, 24).contains("No differences"));
    for ext in ["json", "csv", "xlsx"] {
        let file = export_comparison(
            &mut app,
            &dir.path().join(format!("page.{ext}")),
            "Partial input A",
        );
        let a = "1/2 rows · 1/1 columns · Partial batch · Filtered";
        let b = "1/1 rows · 1/2 columns · Page only (#2)";
        assert!(file.contains(a) && file.contains(b), "{file}");
        assert!(!file.contains("hidden-value") && !file.contains("private-label"));
        if ext == "json" {
            let rows: serde_json::Value = serde_json::from_str(&file).unwrap();
            assert_eq!(rows[0]["Scope A"], a);
            assert_eq!(rows[0]["Scope B"], b);
            assert_eq!(rows[0]["Report view"], "Differences · Matches 0");
        }
    }
}

#[test]
fn demo_grids_compare_without_query_sets_and_cancelling_export_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cancelled.csv");
    let mut app = App::new();
    app.act(New);
    app.execute_demo(crate::demo::SAMPLE.into());
    app.focus(Pane::Results);
    assert!(app.tab().query.sets.is_empty());
    assert!(compare(&mut app).contains("No differences"));
    key(&mut app, Char('x'));
    app.input(Event::Paste(path.display().to_string()));
    key(&mut app, Esc);
    assert!(paint(&mut app, 80, 24).contains("x Export"));
    assert!(!app.busy() && !path.exists());
}
