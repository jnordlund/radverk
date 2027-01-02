use super::*;
use crate::{
    grid::{Column, Grid, Row, Value},
    plan::{Command as C, Panel},
};
use radverk::db::execution::Mode;

// The raw grid, unlike the plan parser, needs a cell for every column.
fn plan_row(mut row: Row) -> Row {
    row.resize_with(13, || Value::Null);
    row
}

fn grid(rows: Vec<Row>) -> Grid {
    Grid::new(
        [
            "StmtId",
            "NodeId",
            "Parent",
            "StmtText",
            "PhysicalOp",
            "Argument",
            "EstimateRows",
            "Rows",
            "EstimateCPU",
            "EstimateIO",
            "TotalSubtreeCost",
            "EstimateExecutions",
            "Executes",
        ]
        .into_iter()
        .map(|name| Column::new(name, "", 14))
        .collect(),
        rows.into_iter().map(plan_row).collect(),
    )
}

fn fixture() -> App {
    use Value::{Float as F, Null as N, Number as I, Text as T};
    let mut app = query_fixture("DEV");
    let tab = app.active();
    tab.query.mode = Mode::Profile;
    tab.query.sets = vec![
        Grid::default(),
        grid(vec![
            vec![
                I(1),
                I(1),
                I(0),
                T("SELECT o.Id FROM Orders o JOIN Items i ON o.Id = i.OrderId".into()),
                N,
                N,
                I(80),
                I(700),
                N,
                N,
                F(1.0),
                N,
            ],
            vec![
                I(1),
                I(2),
                I(1),
                N,
                T("Nested Loops".into()),
                N,
                I(80),
                I(700),
                F(0.01),
                F(0.0),
                F(1.0),
                I(1),
            ],
            vec![
                I(1),
                I(3),
                I(2),
                N,
                T("Index Seek".into()),
                T("OBJECT:([dbo].[Orders])".into()),
                I(10),
                I(10),
                F(0.04),
                F(0.05),
                F(0.09),
                I(1),
            ],
            vec![
                I(1),
                I(4),
                I(2),
                N,
                T("Index Seek".into()),
                T("OBJECT:([dbo].[Items]), SEEK:([OrderId]=[Id])".into()),
                I(4),
                I(700),
                F(0.1),
                F(0.8),
                F(0.9),
                I(10),
            ],
            vec![I(2), I(1), I(0), T("SELECT 1".into()), N],
            vec![I(2), I(2), I(1), N, T("Constant Scan".into())],
        ]),
    ];
    tab.grid = Grid::new(vec![Column::new("Id", "int", 10)], vec![vec![I(1)]]);
    tab.status = Status::Profiled;
    app.focus(Pane::Results);
    app
}

fn panel(app: &App) -> &Panel {
    let Some(Dialog::Plan(p)) = &app.dialog else {
        panic!("Expected plan tree")
    };
    p
}

#[test]
fn actual_plan_navigation_retains_grid_and_compares_total_rows() {
    let mut app = fixture();
    assert!(paint(&mut app, 80, 24).contains("t Tree"));
    click(&mut app, PlanTree);
    settle(&mut app);
    let s = paint(&mut app, 80, 24);
    assert!(s.contains("Statement 1/2") && s.contains("Nested Loops") && s.contains("!~"));
    let ops = &panel(&app).statements[0].operators;
    assert_eq!(ops[2].parent, Some(1));
    assert_eq!(ops[3].parent, Some(1));
    assert_eq!(ops[3].estimate, Some(40.0));
    assert!(ops[3].expensive && ops[3].skew);
    assert!(!ops[2].expensive && !ops[2].skew);
    key(&mut app, Right);
    key(&mut app, Left);
    assert_eq!(panel(&app).visible, vec![0, 1]);
    key(&mut app, Char(']'));
    let s = paint(&mut app, 80, 24);
    assert!(s.contains("Constant Scan") && s.contains("—"));
    click(&mut app, PlanCommand(C::Statement(-1)));
    assert_eq!(panel(&app).visible, vec![0, 1]);
    paint(&mut app, 80, 24);
    click(&mut app, PlanCommand(C::SelectBranch(1)));
    key(&mut app, End);
    assert!(paint(&mut app, 80, 24).contains("[dbo].[Items]"));
    key(&mut app, Enter);
    settle(&mut app);
    assert!(paint(&mut app, 80, 24).contains("Operator details · Index Seek"));
    key(&mut app, End);
    assert!(paint(&mut app, 80, 24).contains("EstimateExecutions"));
    key(&mut app, Esc);
    key(&mut app, F(5));
    key(&mut app, F(10));
    key(&mut app, Esc);
    assert!(app.dialog.is_none() && !app.busy() && app.history.is_empty());
    assert_eq!(app.tab().query.current, 0);
    assert_eq!(app.tab().grid.rows[0][0].raw(), "1");
}

#[test]
fn partial_estimate_survives_deep_chains_cycles_and_grid_filtering() {
    use Value::{Null, Number as I, Text as T};
    let mut app = fixture();
    let mut rows: Vec<_> = (1..=10000)
        .map(|i| vec![I(1), I(i), I(i - 1), Null, T("Sort".into())])
        .collect();
    rows[0][3] = T("SELECT * FROM dbo.Parts".into());
    rows[9999][4] = T("Scan".into());
    let tab = app.active();
    tab.query.mode = Mode::Estimate;
    tab.grid = grid(rows);
    tab.grid.partial = true;
    tab.grid.filter = "unmatched".into();
    tab.grid.visible.clear();
    tab.query.sets = vec![
        Grid::default(),
        grid(vec![
            vec![I(1), I(1), I(2), Null, T("Sort".into())],
            vec![I(1), I(2), I(1), Null, T("Sort".into())],
            vec![I(1), I(3), I(99), Null, T("Scan".into())],
        ]),
    ];
    key(&mut app, Char('t'));
    settle(&mut app);
    let s = paint(&mut app, 80, 24);
    assert!(s.contains("Estimated plan · Tree") && s.contains("Partial"));
    key(&mut app, End);
    let s = paint(&mut app, 80, 24);
    assert!(s.contains("Depth 9999") && s.contains("Scan"));
    key(&mut app, Left);
    assert_eq!(panel(&app).selected, 9998);
    key(&mut app, Home);
    key(&mut app, Char(' '));
    assert_eq!(panel(&app).visible.len(), 1);
    key(&mut app, Char(']'));
    assert_eq!(panel(&app).visible.len(), 3);
    key(&mut app, Esc);
    assert_eq!(app.tab().grid.filter, "unmatched");
    assert!(app.tab().grid.visible.is_empty());
}

#[test]
fn ordinary_queries_and_empty_plans_never_offer_a_tree() {
    let mut app = fixture();
    app.active().query.mode = Mode::Run;
    key(&mut app, Char('t'));
    assert!(app.dialog.is_none() && !app.tab().has_plan());
    app.active().query.mode = Mode::Estimate;
    app.active().query.sets[1].rows.clear();
    assert!(!app.tab().has_plan());
}

#[test]
#[ignore = "Rex replay with captured synthetic plan rows"]
fn interactive_plan() {
    crate::run_ui(pair()).unwrap();
}

pub(super) fn pair() -> App {
    use Value::{Float as F, Null as N, Number as I, Text as T};
    let mut app = fixture();
    let mut other = fixture().tabs.remove(0);
    app.sources[0].profile.name = "Sales".into();
    app.sources[0].profile.database = "Shop".into();
    let before = &mut app.active().query.sets[1];
    let row = std::sync::Arc::get_mut(&mut before.rows[2]).unwrap();
    row[4] = T("Index Scan".into());
    row[5] = T("OBJECT:([Shop].[dbo].[Orders].[PK_Orders])".into());
    row[6] = I(25000);
    row[7] = I(26000);
    row[8] = F(0.5);
    row[9] = F(0.4);
    row[10] = F(0.9);
    row[12] = I(1);
    let after = &mut other.query.sets[1];
    let row = std::sync::Arc::get_mut(&mut after.rows[2]).unwrap();
    row[5] = T("OBJECT:([Shop].[dbo].[Orders].[IX_Orders_Date])".into());
    row[12] = I(1);
    let row = std::sync::Arc::get_mut(&mut after.rows[1]).unwrap();
    row[4] = T("Hash Match".into());
    row[8] = F(0.);
    let row = std::sync::Arc::get_mut(&mut after.rows[3]).unwrap();
    row[6] = I(65);
    after.rows.insert(
        4,
        plan_row(vec![I(1), I(5), I(2), N, T("Filter".into())]).into(),
    );
    app.tabs.push(other);
    app
}

#[test]
fn compare_across_tabs_inspects_each_side_and_preserves_the_original_tree() {
    let mut app = pair();
    key(&mut app, Char('t'));
    settle(&mut app);
    key(&mut app, End);
    paint(&mut app, 80, 24);
    click(&mut app, PlanCommand(C::Compare));
    settle(&mut app);
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("Choose baseline A") && screen.contains("Tab 2 · Actual · R2 S2"));
    key(&mut app, Enter);
    key(&mut app, Enter);
    settle(&mut app);
    let screen = paint(&mut app, 80, 24);
    for text in [
        "Nested Loops",
        "Hash Match",
        "Added",
        "Changed",
        "Δ B − A",
        "−0.01",
    ] {
        assert!(screen.contains(text), "{screen}");
    }
    mouse(&mut app, Mouse::ScrollDown, 10, 10);
    let screen = paint(&mut app, 80, 24);
    assert!(
        screen.contains("IX_Orders_Date") && screen.contains("−25990"),
        "{screen}"
    );
    click(&mut app, PlanCommand(C::Details));
    settle(&mut app);
    assert!(paint(&mut app, 80, 24).contains("PK_Orders"));
    key(&mut app, Right);
    settle(&mut app);
    assert!(paint(&mut app, 120, 34).contains("IX_Orders_Date"));
    key(&mut app, Esc);
    key(&mut app, End);
    key(&mut app, Enter);
    settle(&mut app);
    assert!(paint(&mut app, 80, 24).contains("B · Filter"));
    key(&mut app, F(10));
    for _ in 0..4 {
        key(&mut app, Esc);
    }
    assert_eq!(panel(&app).selected, 3);
    key(&mut app, Esc);
    assert!(app.dialog.is_none() && app.history.is_empty());
    assert_eq!(app.current, 0);
    assert_eq!(app.tab().grid.rows[0][0].raw(), "1");
}

#[test]
fn compare_identical_statements_and_zero_or_missing_metrics() {
    let mut app = pair();
    key(&mut app, Char('t'));
    settle(&mut app);
    key(&mut app, Char(']'));
    key(&mut app, Char('c'));
    settle(&mut app);
    key(&mut app, Enter);
    key(&mut app, End);
    key(&mut app, Enter);
    settle(&mut app);
    assert!(paint(&mut app, 80, 24).contains("No operator differences"));
    key(&mut app, Esc);
    key(&mut app, Esc);
    key(&mut app, Down);
    key(&mut app, Enter);
    key(&mut app, Home);
    key(&mut app, Enter);
    settle(&mut app);
    let screen = paint(&mut app, 80, 24);
    assert!(
        screen.contains("+0.01") && !screen.contains('%'),
        "{screen}"
    );
    assert!(screen.contains("Executions"));
}

#[test]
fn highest_cost_expands_ancestors_and_swapping_recomputes_differences_locally() {
    let mut app = pair();
    key(&mut app, Char('t'));
    settle(&mut app);
    key(&mut app, Char(' '));
    paint(&mut app, 80, 24);
    click(&mut app, PlanCommand(C::Hottest));
    let p = panel(&app);
    let ops = &p.statements[p.current].operators;
    let selected = ops[p.visible[p.selected]].cost.unwrap();
    assert!(ops.iter().filter_map(|o| o.cost).all(|c| c <= selected));
    for k in [Char('c'), Enter, Enter] {
        key(&mut app, k);
        settle(&mut app);
    }
    let before = panel(&app).comparison.as_ref().unwrap().pair;
    assert_ne!(before[0], before[1]);
    paint(&mut app, 80, 24);
    click(&mut app, PlanCommand(C::Swap));
    settle(&mut app);
    assert_eq!(
        panel(&app).comparison.as_ref().unwrap().pair,
        [before[1], before[0]]
    );
    assert!(paint(&mut app, 80, 24).contains("Removed"));
    assert!(app.history.is_empty() && app.tab().query.run.is_none());
}

#[test]
fn reordered_repeated_seeks_stay_ambiguous_after_swap_without_execution() {
    let mut app = fixture();
    let mut other = fixture().tabs.remove(0);
    for tab in [app.active(), &mut other] {
        let rows = &mut tab.query.sets[1].rows;
        use Value::{Null as N, Number as I, Text as T};
        let repeated = vec![
            I(1),
            I(5),
            I(2),
            N,
            T("Index Seek".into()),
            T("OBJECT:([dbo].[Orders])".into()),
            I(10),
            I(900),
        ];
        rows.insert(4, plan_row(repeated).into());
    }
    other.query.sets[1].rows[2..5].rotate_right(1);
    app.tabs.push(other);
    for k in [Char('t'), Char('c'), Enter, Enter] {
        key(&mut app, k);
        settle(&mut app);
    }
    let pair = panel(&app).comparison.as_ref().unwrap().pair;
    assert_ne!(pair[0], pair[1]);
    for expected in [pair, [pair[1], pair[0]]] {
        if expected != pair {
            key(&mut app, Char('s'));
            settle(&mut app);
        }
        let c = panel(&app).comparison.as_ref().unwrap();
        assert_eq!(c.pair, expected);
        assert_eq!(c.changes.iter().filter(|x| x.ambiguous).count(), 2);
        assert!(c.changes.iter().any(|x| x.reason == "Inputs / order"));
        let i = c.changes.iter().position(|x| x.ambiguous).unwrap();
        paint(&mut app, 80, 24);
        click(&mut app, PlanCommand(C::Select(i)));
        let view = paint(&mut app, 80, 24);
        assert!(
            view.contains("? Changed") && view.contains("? Ambiguous match"),
            "{view}"
        );
        assert!(app.history.is_empty() && app.tabs.iter().all(|t| t.query.run.is_none()));
    }
}

#[test]
fn reopening_the_same_plan_restores_the_selected_operator() {
    let mut app = fixture();
    key(&mut app, Char(']'));
    assert_eq!(app.tab().query.current, 1);
    key(&mut app, Char('t'));
    settle(&mut app);
    key(&mut app, End);
    let p = panel(&app);
    let wanted = p.visible[p.selected];
    assert!(p.statements[p.current].operators[wanted].skew);
    key(&mut app, Char('t'));
    assert!(app.dialog.is_none());
    assert_eq!(app.tab().query.current, 1);
    key(&mut app, Char('t'));
    settle(&mut app);
    let p = panel(&app);
    assert_eq!(p.visible[p.selected], wanted);
    assert!(paint(&mut app, 80, 24).contains("[dbo].[Items]"));
    key(&mut app, Char(']'));
    key(&mut app, End);
    key(&mut app, Esc);
    paint(&mut app, 80, 24);
    click(&mut app, PlanTree);
    settle(&mut app);
    assert_eq!(panel(&app).current, 1);
    assert_eq!(panel(&app).selected, 1);
    key(&mut app, Esc);
    key(&mut app, Char('['));
    key(&mut app, Char('t'));
    settle(&mut app);
    assert_eq!(panel(&app).current, 0);
    assert_eq!(panel(&app).selected, 0);
    assert!(app.history.is_empty() && app.tab().query.run.is_none());
}

#[test]
fn plan_choices_follow_the_captured_result_index_for_each_statement() {
    let mut app = fixture();
    let mut origin = radverk::db::execution::Origin::new(&app.sources[0].profile, "BeforeUse");
    origin.mixed = true;
    origin.sets = vec![
        "BeforeUse".into(),
        "BeforeUse".into(),
        "AfterUse".into(),
        String::new(),
    ];
    app.active().query.origin = Some(Box::new(origin));
    app.active().query.database = Some("AfterUse".into());
    app.sources[0].profile.name = "Changed".into();
    for _ in 0..3 {
        let plan = fixture().tabs.remove(0).query.sets.remove(1);
        app.active().query.sets.push(plan);
    }
    key(&mut app, Char('t'));
    settle(&mut app);
    key(&mut app, Char('c'));
    settle(&mut app);
    let choices = &panel(&app).comparison.as_ref().unwrap().choices;
    assert_eq!(choices.len(), 8);
    for (pair, expected) in choices.as_chunks::<2>().0.iter().zip([
        "DEV · fixture / BeforeUse · Mixed",
        "DEV · fixture / AfterUse · Mixed",
        "Source unconfirmed",
        "Source unconfirmed",
    ]) {
        for c in pair {
            assert!(c.label.ends_with(expected), "{}", c.label);
        }
    }
}

#[test]
fn parameter_only_differences_are_local_and_follow_the_selected_side() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = App::new();
    app.act(ComparePlans);
    for (side, params) in [
        (
            "a",
            r#"<ColumnReference Column="@private" ParameterRuntimeValue="2316"/>"#,
        ),
        (
            "b",
            r#"<ColumnReference Column="@private" ParameterCompiledValue="1245" ParameterRuntimeValue="2317"/>"#,
        ),
    ] {
        let path = dir.path().join(format!("{side}.sqlplan"));
        let xml = format!(
            r#"<ShowPlanXML xmlns="urn:sql"><StmtSimple StatementText="SELECT @private"><QueryPlan><RelOp PhysicalOp="Filter"/><ParameterList>{params}</ParameterList></QueryPlan></StmtSimple></ShowPlanXML>"#
        );
        std::fs::write(&path, xml).unwrap();
        key(&mut app, Char('i'));
        app.input(Event::Paste(path.display().to_string()));
        for _ in 0..2 {
            key(&mut app, Enter);
            settle(&mut app);
        }
    }
    for (first, second) in [("2316", "2317"), ("2317", "2316")] {
        let page = paint(&mut app, 80, 24);
        assert!(page.contains("Parameter captures differ"), "{page}");
        let c = panel(&app).comparison.as_ref().unwrap();
        assert!(c.changes.is_empty());
        let report = c.report().unwrap();
        assert!(!report.contains(".sqlplan"));
        for secret in ["@private", first, second, "1245"] {
            assert!(!report.contains(secret) && !page.contains(secret));
        }
        assert!(page.contains("Enter Parameters"), "{page}");
        if first == "2316" {
            key(&mut app, Enter);
        } else {
            click(&mut app, PlanCommand(C::Details));
        }
        settle(&mut app);
        let a = paint(&mut app, 80, 24);
        assert!(a.contains(first) && !a.contains(second), "{a}");
        assert!(panel(&app).comparison.as_ref().unwrap().report().is_none());
        click(&mut app, PlanCommand(C::Branch(true)));
        settle(&mut app);
        let b = paint(&mut app, 80, 24);
        assert!(b.contains(second) && !b.contains(first), "{b}");
        for page in [a, b] {
            assert!(page.contains("@private"));
            assert!(page.contains(if page.contains("2316") {
                "not captured"
            } else {
                "1245"
            }));
        }
        key(&mut app, Left);
        settle(&mut app);
        assert!(paint(&mut app, 80, 24).contains(first));
        key(&mut app, Esc);
        key(&mut app, Char('s'));
        settle(&mut app);
    }
    assert!(app.history.is_empty() && app.tab().query.run.is_none());
}

#[test]
fn operator_share_uses_only_the_visible_selection() {
    let mut app = fixture();
    app.act(PlanTree);
    settle(&mut app);
    key(&mut app, Home);
    key(&mut app, Down);
    key(&mut app, Down);
    let text = panel(&app).operator_report().unwrap();
    assert!(
        text.contains("Index Seek") && text.contains("Actual rows: 10"),
        "{text}"
    );
    assert!(!text.contains("Orders") && !text.contains("Nested Loops") && !text.contains("700"));
    assert!(paint(&mut app, 80, 24).contains("Share operator"));
    click(&mut app, PlanCommand(C::ShareOperator));
    assert!(paint(&mut app, 80, 24).contains("Connect an active Rex agent"));
}

#[test]
fn manual_saved_plans_compare_offline() {
    let mut app = App::new();
    app.act(ComparePlans);
    for file in ["scan.sqlplan", "seek.sqlplan"] {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("docs/manual/assets")
            .join(file);
        key(&mut app, Char('i'));
        app.input(Event::Paste(path.display().to_string()));
        for _ in 0..2 {
            key(&mut app, Enter);
            settle(&mut app);
        }
    }
    let page = paint(&mut app, 120, 40);
    for expected in ["Index Scan", "Index Seek", "−25990"] {
        assert!(page.contains(expected), "{page}");
    }
}
