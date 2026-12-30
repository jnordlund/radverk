//! Replay deterministic reads for the manual and terminal tests only.
use super::*;
use crate::tests::{click, key, manual_frames, paint, query_fixture, settle};
use KeyCode::*;
use db::store::{Board, Query, Totals, Windows};
const SOURCE: &str = "CREATE PROCEDURE sales.InvoiceSummary\r\n    @region nvarchar(12) = NULL,\n    @total decimal(12,2) OUTPUT\nAS\nBEGIN\n    -- Only settled invoices count towards the total.\n    SELECT @total = SUM(Amount)\n    FROM sales.Invoices\n    WHERE InvoiceStatus = 'Paid' AND Region = @region;\n\n    SELECT InvoiceStatus, COUNT(*) AS Invoices\n    FROM sales.Invoices\n    GROUP BY InvoiceStatus;\nEND;";
fn item(name: &str, kind: &'static str) -> Item {
    Item {
        schema: "sales".into(),
        name: name.into(),
        kind,
        id: None,
    }
}
fn procedure() -> Item {
    item("InvoiceSummary", "Procedure")
}
pub(crate) fn procedure_signature() -> db::procedure::Signature {
    use db::procedure::{Argument, Signature};
    Signature {
        name: "[Shop].[sales].[InvoiceSummary]".into(),
        stamp: "A".repeat(64),
        legacy_stamp: "A".repeat(64),
        args: vec![
            Argument {
                name: "@region".into(),
                kind: "nvarchar".into(),
                bytes: 24,
                precision: 0,
                scale: 0,
                output: false,
                builtin: true,
                optional: false,
            },
            Argument {
                name: "@total".into(),
                kind: "decimal".into(),
                bytes: 9,
                precision: 12,
                scale: 2,
                output: true,
                builtin: true,
                optional: false,
            },
        ],
    }
}
fn fixture() -> App {
    let mut a = query_fixture("DEV");
    let s = &mut a.sources[0];
    s.profile.id = "inspection-fixture".into();
    s.profile.name = "Analytics".into();
    s.profile.database = "Shop".into();
    s.login = |_| Err("Offline fixture".into());
    s.install(
        vec![
            procedure().object().unwrap(),
            item("Invoices", "Table").object().unwrap(),
        ]
        .into(),
    );
    a.active().editor.insert("SELECT 42 AS Draft;");
    a.act(Action::Focus(Pane::Objects));
    a.table = 1;
    a
}

pub(super) fn respond(p: &mut Panel, jump: &Option<Jump>) -> bool {
    if p.profile.id != "inspection-fixture" {
        return false;
    }
    p.message = "";
    let item_now = p.page.item.clone().unwrap_or_else(procedure);
    let response = match p.page.view {
        View::Definition => {
            let mut c = Code::new(Definition {
                item: item_now,
                source: SOURCE.into(),
                note: "",
                created: "2026-03-01 09:00:00".into(),
                modified: "2026-06-02 14:25:00".into(),
                parameters: vec![
                    "@region [nvarchar](12)".into(),
                    "@total [decimal](12,2) OUTPUT".into(),
                ],
            });
            if let Some(j) = jump {
                c.mark = Some((j.line, j.col));
                c.needle = j.needle.clone()
            }
            Body::Source(c)
        }
        View::Dependencies => {
            let invoice = item("Invoices", "Table");
            let report = item("MonthlyReport", "Procedure");
            let legacy = item("LegacyReport", "Procedure");
            let mut edges = Edges {
                item: item_now,
                outbound: vec![],
                inbound: vec![],
                possible_outbound: vec![],
                possible_inbound: vec![],
                partial: false,
            };
            if edges.item == procedure() {
                edges.outbound.push(invoice);
                edges.inbound.push(report);
                edges.possible_inbound.push(legacy);
            } else if edges.item == report {
                edges.outbound.push(procedure());
            } else if edges.item == legacy {
                edges.possible_outbound.push(procedure());
            } else {
                edges.inbound.push(procedure());
            }
            Body::Links(edges)
        }
        View::Performance => Body::Stats(Cache {
            item: item_now,
            data: Ok(Some(Calls {
                plans: 2,
                runs: 120,
                since: "2026-06-02 14:26:00".into(),
                last: "2026-06-03 11:58:04".into(),
                average: [42., 12., 31.],
                maximum: [165., 50., 145.],
            })),
        }),
        View::Search => {
            let Body::Search(s) = &mut p.page.body else {
                unreachable!()
            };
            let mut hits = Matches::default();
            hits.collect(procedure(), SOURCE, &s.filter.term);
            s.results = Some(hits);
            p.page.selected = 0;
            p.page.top = 0;
            return true;
        }
    };
    p.install(response);
    true
}
pub(super) fn dashboard(p: &Panel, store: &mut crate::store::Panel) -> bool {
    if p.profile.id != "inspection-fixture" {
        return false;
    }
    store.board = Some(Board {
        state: "READ_WRITE · Capture ALL".into(),
        interval_minutes: 60,
        windows: Windows {
            start: "2026-06-01T12:00:00Z".parse().unwrap(),
            split: "2026-06-02T12:00:00Z".parse().unwrap(),
            end: "2026-06-03T12:00:00Z".parse().unwrap(),
            partial: false,
        },
        queries: [
            (
                417,
                "SELECT @total = SUM(Amount) FROM sales.Invoices",
                32.,
                16.,
            ),
            (420, "SELECT InvoiceStatus, COUNT(*) AS Invoices", 8., 8.),
        ]
        .into_iter()
        .map(|(id, sql, a, b)| Query {
            id,
            preview: sql.into(),
            periods: [a, b].map(|v| Totals {
                runs: 100,
                duration: v * 100.,
                cpu: 500.,
                reads: 3000.,
            }),
        })
        .collect(),
    });
    true
}

#[test]
#[ignore = "scripts/manual/check.py"]
fn manual_frames_inspection() {
    manual_frames::isolated();
    let mut a = fixture();
    manual_frames::seq(&mut a, "routine", 1, &["o", "p", "p", "s"]);
    let mut a = fixture();
    manual_frames::seq(&mut a, "links", 1, &["L", "enter", "esc"]);
    let mut a = fixture();
    manual_frames::seq(
        &mut a,
        "source",
        1,
        &["F", "InvoiceStatus", "enter", "down", "enter", "esc"],
    );
    let mut a = fixture();
    manual_frames::seq(&mut a, "calls", 1, &["u", "enter"]);
    let mut a = fixture();
    manual_frames::seq(
        &mut a,
        "execute",
        1,
        &["E", "North", "down", "right", "F5", "end"],
    );
    // Model a completed submission locally. The manual never connects.
    let Some(Dialog::Procedure(p)) = &a.dialog else {
        panic!("missing form")
    };
    a.procedure_inputs.remember(p);
    key(&mut a, Esc);
    key(&mut a, Esc);
    manual_frames::seq(&mut a, "execute", 7, &["E"]);
    key(&mut a, Delete);
    manual_frames::seq(&mut a, "execute", 8, &["South", "F5"]);
    key(&mut a, Esc);
    key(&mut a, F(4));
    key(&mut a, F(2));
    manual_frames::seq(&mut a, "execute", 10, &["Region", "enter", "F3", "enter"]);
}

#[test]
#[ignore = "Interactive Rex replay with temporary settings"]
fn rex_inspection() {
    assert!(std::env::var_os("RADVERK_CONFIG_DIR").is_some());
    let mut a = fixture();
    a.active().editor = crate::editor::Editor::new("SELECT 42 AS Draft;");
    crate::run_ui(a).unwrap()
}

fn panel(a: &mut App) -> &mut Panel {
    let Some(Dialog::Inspection(p)) = &mut a.dialog else {
        panic!("Expected inspection")
    };
    p
}

#[test]
fn query_store_compiled_parameters_stay_in_local_details() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sample.sqlplan");
    let plan = |value: &str| {
        let xml = format!(
            r#"<ShowPlanXML><StmtSimple><QueryPlan>
            <RelOp PhysicalOp="Filter"/>
            <ParameterList>
                <ColumnReference Column="@region" ParameterCompiledValue="{value}"/>
            </ParameterList>
        </QueryPlan></StmtSimple></ShowPlanXML>"#
        );
        std::fs::write(&path, xml).unwrap();
        db::plan::xml::read(&path).unwrap().remove(0)
    };
    let mut a = fixture();
    key(&mut a, Char('u'));
    key(&mut a, Enter);
    let mut plans = crate::plan::Panel::offline();
    plans.comparison = Some(crate::plan::comparison::Comparison::history(
        db::store::Plans {
            choices: vec![(1, plan("12345")), (2, plan("67890"))],
            partial: false,
        },
    ));
    panel(&mut a).store.as_mut().unwrap().plans = Some(Box::new(plans));
    key(&mut a, Enter);
    key(&mut a, Enter);
    settle(&mut a);
    let summary = paint(&mut a, 80, 24);
    assert!(summary.contains("Parameter captures differ"));
    assert!(summary.contains("Enter Parameters"));
    assert!(!summary.contains("12345") && !summary.contains("67890"));
    assert!(!summary.contains("Share pair"));
    key(&mut a, Enter);
    settle(&mut a);
    assert!(paint(&mut a, 80, 24).contains("@region · compiled 12345 · runtime not captured"));
    key(&mut a, Right);
    settle(&mut a);
    assert!(paint(&mut a, 80, 24).contains("@region · compiled 67890 · runtime not captured"));
}

#[test]
fn routes_preserve_sql_history_and_occurrence() {
    for (w, h) in [(80, 24), (132, 40)] {
        let mut a = fixture();
        a.active().query.database = Some("Another".into());
        assert!(paint(&mut a, w, h).contains("o Definition"));
        click(&mut a, Action::Explore(View::Definition));
        assert!(paint(&mut a, w, h).contains("Modified"));
        click(&mut a, Command::Parameters);
        assert!(paint(&mut a, w, h).contains("decimal](12,2) OUTPUT"));
        key(&mut a, Esc);
        key(&mut a, Char('/'));
        a.input(crossterm::event::Event::Paste("InvoiceStatus".into()));
        key(&mut a, Enter);
        assert_eq!(panel(&mut a).page.selected, 8);
        key(&mut a, Char('n'));
        assert_eq!(panel(&mut a).page.selected, 10);
        paint(&mut a, w, h);
        click(&mut a, Command::Show(View::Dependencies));
        let links = paint(&mut a, w, h);
        assert!(links.contains("Referenced by 1") && links.contains("Possible caller"));
        click(&mut a, Command::Open(2));
        let links = paint(&mut a, w, h);
        assert!(links.contains("Possible target") && links.contains("does not mean unused"));
        key(&mut a, Enter);
        assert!(paint(&mut a, w, h).contains("Possible caller"));
        key(&mut a, Esc);
        key(&mut a, Esc);
        assert_eq!(panel(&mut a).page.selected, 2);
        paint(&mut a, w, h);
        click(&mut a, Command::Open(0));
        assert!(paint(&mut a, w, h).contains("Table  [sales].[Invoices]"));
        key(&mut a, Enter);
        key(&mut a, Esc);
        key(&mut a, Esc);
        key(&mut a, Esc);
        assert_eq!(panel(&mut a).page.selected, 10);
        key(&mut a, Char('u'));
        assert!(paint(&mut a, w, h).contains("120 calls"));
        click(&mut a, Command::History);
        assert!(paint(&mut a, w, h).contains("+100.0%"));
        for _ in 0..3 {
            key(&mut a, Esc)
        }
        key(&mut a, Char('F'));
        a.input(crossterm::event::Event::Paste("InvoiceStatus".into()));
        key(&mut a, Tab);
        a.input(crossterm::event::Event::Paste("sales".into()));
        key(&mut a, Right);
        key(&mut a, Enter);
        assert!(paint(&mut a, w, h).contains("3 matches"));
        click(&mut a, Command::Open(2));
        assert_eq!(panel(&mut a).page.selected, 12);
        key(&mut a, Esc);
        assert_eq!(panel(&mut a).page.selected, 2);
        let Body::Search(s) = &panel(&mut a).page.body else {
            panic!()
        };
        assert_eq!((&*s.filter.schema, s.filter.kind), ("sales", 1));
        key(&mut a, Esc);
        assert!(a.dialog.is_none());
        assert_eq!(a.table, 1);
        assert_eq!(a.tabs.len(), 1);
        assert_eq!(a.tab().editor.text(), "SELECT 42 AS Draft;");
        assert_eq!(a.tab().query.database.as_deref(), Some("Another"));
    }
}
#[test]
fn cancelled_and_stale_jobs_cannot_apply() {
    for k in ['o', 'F', 'L', 'u'] {
        let mut a = fixture();
        a.sources[0].profile.id = "synthetic".into();
        key(&mut a, Char(k));
        if k == 'F' {
            key(&mut a, Char('1'));
            key(&mut a, Enter)
        }
        let token = panel(&mut a).stop.clone();
        assert!(paint(&mut a, 80, 24).contains("F6 Cancel"));
        key(&mut a, F(6));
        assert!(token.is_cancelled());
        settle(&mut a);
        assert!(paint(&mut a, 80, 24).contains("Read cancelled"));
        key(&mut a, Esc);
        key(&mut a, Char(k));
        if k == 'F' {
            key(&mut a, Char('2'));
            key(&mut a, Enter)
        }
        let token = panel(&mut a).stop.clone();
        a.sources[0].profile.database = "Changed".into();
        a.inspection_tick();
        assert!(a.dialog.is_none());
        assert!(token.is_cancelled());
    }
}

#[test]
fn procedure_review_requires_a_painted_call_and_the_same_target() {
    use crate::procedure::Command as C;
    let mut a = fixture();
    a.sources[0].profile.editor.read_only = true;
    key(&mut a, Char('E'));
    assert!(a.dialog.is_none() && a.notice.contains("Read-only"));
    a.sources[0].profile.editor.read_only = false;
    key(&mut a, Char('E'));
    settle(&mut a);
    key(&mut a, F(5));
    assert!(paint(&mut a, 80, 24).contains("Enter a value"));
    key(&mut a, Char('7'));
    key(&mut a, Right);
    key(&mut a, Left);
    paint(&mut a, 80, 24);
    click(&mut a, C::Select(1));
    paint(&mut a, 80, 24);
    click(&mut a, C::Mode(1));
    paint(&mut a, 80, 24);
    click(&mut a, C::Review);
    settle(&mut a);
    assert!(paint(&mut a, 80, 24).contains("@p1 = \"7\""));
    key(&mut a, End);
    key(&mut a, Char('y'));
    assert!(paint(&mut a, 80, 24).contains("Execute"));
    a.input(crossterm::event::Event::Paste("y".into()));
    assert!(matches!(a.dialog, Some(Dialog::Procedure(_))));
    a.sources[0].profile.database = "Other".into();
    a.act(Action::Confirm);
    assert!(a.dialog.is_none() && a.notice.contains("Target changed"));
    assert_eq!(a.tabs.len(), 1);
    assert_eq!(a.tab().editor.text(), "SELECT 42 AS Draft;");
}
