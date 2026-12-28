use super::*;
use radverk::db::store::{self, Filter, Metric, Request, Response};

#[test]
#[ignore = "requires scripts/test-mssql.py"]
fn isolated_store() {
    let mut source = isolated_sources().sources.remove(0);
    let filter = Filter {
        hours: 24,
        ..Default::default()
    };
    for (db, message) in [
        ("radverk_test", "VIEW DATABASE"),
        ("radverk_alt", "Query Store OFF"),
    ] {
        source.profile.database = db.into();
        let got = store::fetch(
            &source.profile,
            source.login,
            Default::default(),
            Request::Rank(filter),
        )
        .err()
        .unwrap();
        assert!(got.to_string().contains(message), "{got}");
    }
    source.profile.database = "radverk_store".into();
    let run =
        |request| store::fetch(&source.profile, source.login, Default::default(), request).unwrap();
    let Response::Ranked(board) = run(Request::Rank(filter)) else {
        panic!()
    };
    assert!(board.state.contains("READ_WRITE"));
    let query = board
        .queries
        .iter()
        .find(|q| q.preview.contains("StoreProbe"))
        .expect("Missing synthetic statement");
    assert_eq!(query.periods[0].runs, 3);
    assert_eq!(query.periods[1].runs, 0);
    let Response::Details(detail) = run(Request::Inspect(board.windows, query.id)) else {
        panic!()
    };
    assert!(detail.sql.contains("StoreFixture"));
    assert_eq!(detail.capture, "ON");
    assert_eq!(
        detail.intervals.iter().map(|i| i.totals.runs).sum::<i64>(),
        3
    );
    for metric in [Metric::Cpu, Metric::Reads, Metric::Runs] {
        let Response::Ranked(previous) = run(Request::Rank(Filter {
            metric,
            average: true,
            older: true,
            ..filter
        })) else {
            panic!()
        };
        assert!(previous.queries.is_empty());
    }
    let stop = tokio_util::sync::CancellationToken::new();
    stop.cancel();
    assert_eq!(
        store::fetch(&source.profile, source.login, stop, Request::Rank(filter)).err(),
        Some("SQL read cancelled.".into())
    );

    // Cancel a blocked read on a real connection, well before its deadline.
    let stop = tokio_util::sync::CancellationToken::new();
    let cancel = stop.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        rx.recv_timeout(Duration::from_secs(10)).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        cancel.cancel();
    });
    let result = radverk::db::read_cancellable(&source.profile, source.login, stop, async |db| {
        tx.send(()).unwrap();
        db.simple_query("WAITFOR DELAY '00:00:10'")
            .await
            .map_err(|_| "Wait failed.")?;
        Ok(())
    });
    worker.join().unwrap();
    assert_eq!(result, Err("SQL read cancelled.".into()));

    // Multiple plans and two active fragments for plan 7, with unequal counts.
    radverk::db::read_using(&source.profile, source.login, async |db| {
        let sql = format!(
            "SELECT {} FROM (VALUES
          (7,1,1000e0,2000e0,20e0),(7,2,4000e0,1000e0,4e0),(8,7,3000e0,1000e0,6e0))
          r(plan_id,count_executions,avg_duration,avg_cpu_time,avg_logical_io_reads)",
            include_str!("../db/store_totals.sql")
        );
        let rows = db.simple_query(sql).await.unwrap().into_first_result();
        let r = &rows[0];
        assert_eq!(r.get::<i32, _>(0), Some(10));
        assert_eq!(r.get::<f64, _>(1), Some(30.));
        assert_eq!(r.get::<f64, _>(2), Some(11.));
        assert_eq!(r.get::<f64, _>(3), Some(70.));
        Ok(())
    })
    .unwrap();
}

pub(super) fn comparison() -> App {
    use crate::store::Panel;
    use store::{Board, Query, Totals, Windows};
    let mut app = query_fixture("DEV");
    let mut profile = app.sources[0].profile.clone();
    profile.name = "Analytics".into();
    profile.database = "Shop".into();
    let mut panel = Panel::new(profile, |_| Err("Offline fixture".into()));
    let windows = Windows {
        start: "2026-12-16T12:00:00Z".parse().unwrap(),
        split: "2026-12-17T12:00:00Z".parse().unwrap(),
        end: "2026-12-18T12:00:00Z".parse().unwrap(),
        partial: false,
    };
    let rows = [
        (417, "SELECT SUM(Total) FROM Orders", 184.5, 61.5),
        (106, "EXEC dbo.MonthlyReport @year", 96., 80.),
        (208, "SELECT * FROM Shipments", 68., 0.),
        (312, "UPDATE Stock SET Qty = @qty", 42., 56.),
        (195, "SELECT Id FROM Products", 35., 35.),
        (371, "EXEC dbo.FindCustomer @id", 22.2, 24.),
        (93, "SELECT COUNT(*) FROM Orders", 16.8, 12.),
        (426, "SELECT Code FROM Regions", 9.5, 19.),
        (511, "SELECT Name FROM Categories", 6., 4.),
        (549, "SELECT Id FROM Warehouses", 3.5, 5.),
    ];
    panel.board = Some(Board {
        windows,
        interval_minutes: 60,
        state: "READ_WRITE · Capture AUTO".into(),
        queries: rows
            .into_iter()
            .map(|(id, sql, a, b)| Query {
                id,
                preview: sql.into(),
                periods: [
                    Totals {
                        runs: 10,
                        duration: a * 10.,
                        ..Default::default()
                    },
                    Totals {
                        runs: if b > 0. { 2 } else { 0 },
                        duration: b * 2.,
                        ..Default::default()
                    },
                ],
            })
            .collect(),
    });
    app.dialog = Some(Dialog::Store(Box::new(panel)));
    app
}

#[test]
fn comparison_supports_mouse_paging_and_cancels_without_changing_the_editor() {
    use crate::store::Command as C;
    let mut app = comparison();
    let text = paint(&mut app, 80, 24);
    for label in [
        "Analytics / Shop",
        "184.50",
        "+200.0%",
        "-25.0%",
        "—",
        "1 / 10",
    ] {
        assert!(text.contains(label), "{label}");
    }
    mouse(&mut app, Mouse::ScrollDown, 10, 10);
    assert!(paint(&mut app, 80, 24).contains("2 / 10"));
    key(&mut app, End);
    assert!(paint(&mut app, 80, 24).contains("10 / 10"));
    click(&mut app, StoreCommand(C::Open(9)));
    assert!(paint(&mut app, 80, 24).contains("F6 Cancel"));
    key(&mut app, F(6));
    assert!(paint(&mut app, 80, 24).contains("Read cancelled."));
    key(&mut app, Esc);
    assert!(app.dialog.is_none());
    assert_eq!(app.sources[0].profile.database, "radverk_test");
    assert!(app.tab().query.run.is_none());
}

#[test]
#[ignore = "Rex replay with synthetic Query Store statistics"]
fn interactive_store() {
    crate::run_ui(comparison()).unwrap();
}

#[test]
#[ignore = "requires scripts/test-mssql.py --store-periods"]
fn isolated_store_periods() {
    use crate::store::{Command as C, Panel};
    let mut app = isolated_sources();
    let mut profile = app.sources[0].profile.clone();
    profile.database = "radverk_store".into();
    let login = app.sources[0].login;
    let read = |r| store::fetch(&profile, login, Default::default(), r).unwrap();
    let Response::Ranked(latest) = read(Request::Rank(Filter::default())) else {
        panic!()
    };
    let probe = latest
        .queries
        .iter()
        .find(|q| q.preview.starts_with("SELECT COUNT_BIG(*) AS PeriodProbe"))
        .unwrap();
    let Response::Details(detail) = read(Request::Inspect(latest.windows, probe.id)) else {
        panic!()
    };
    let [a, b] = detail.intervals.as_slice() else {
        panic!("Expected two intervals, got {}", detail.intervals.len())
    };
    assert_ne!(a.plan, b.plan);
    assert_eq!((a.totals.runs, b.totals.runs), (5, 2));
    let split = chrono::NaiveDateTime::parse_from_str(&a.start, "%F %R")
        .unwrap()
        .and_utc();
    let mut panel = Panel::new(profile.clone(), login);
    panel.filter.hours = 1;
    panel.filter.end = Some(split + chrono::Duration::hours(1));
    let routine = radverk::db::inspection::Item {
        schema: "dbo".into(),
        name: "PeriodRoutine".into(),
        kind: "Procedure",
        id: None,
    };
    let scoped = |request| {
        store::fetch_scoped(&profile, login, Default::default(), request, Some(&routine)).unwrap()
    };
    let Response::Ranked(statements) = scoped(Request::Rank(panel.filter)) else {
        panic!()
    };
    let q = statements
        .queries
        .iter()
        .find(|q| q.preview.contains("RoutineProbe"))
        .unwrap();
    assert_eq!(q.periods.map(|t| t.runs), [3, 2]);
    let Response::Details(measured) = scoped(Request::Inspect(statements.windows, q.id)) else {
        panic!()
    };
    let ids: Vec<_> = measured.intervals.iter().map(|r| r.plan).collect();
    assert_eq!(ids.len(), 2);
    assert_ne!(ids[0], ids[1]);
    let plans = radverk::db::read_using(&profile, login, async |db| {
        store::plans(db, &routine, q.id, &ids).await
    })
    .unwrap();
    assert!(!plans.partial);
    let mut comparison = crate::plan::comparison::Comparison::history(plans);
    use crate::plan::Command as P;
    comparison.command(P::Toggle, &[], 10);
    assert_eq!(comparison.operator, Some(0));
    comparison.command(P::Back, &[], 10);
    comparison.command(P::Details, &[], 10);
    comparison.command(P::Details, &[], 10);
    let deadline = Instant::now() + Duration::from_secs(3);
    while comparison.busy() {
        assert!(Instant::now() < deadline);
        comparison.tick();
        std::thread::yield_now()
    }
    assert!(!comparison.changes.is_empty());
    app.dialog = Some(Dialog::Store(Box::new(panel)));
    let select = |app: &mut App, runs: [i64; 2]| {
        settle_with_timeout(app, Duration::from_secs(30));
        let Some(Dialog::Store(p)) = &app.dialog else {
            panic!()
        };
        let board = p.board.as_ref().expect("missing ranking");
        let i = board.queries.iter().position(|q| q.id == probe.id).unwrap();
        assert_eq!(board.queries[i].periods.map(|t| t.runs), runs);
        let text = paint(app, 100, 30);
        assert!(text.contains("PeriodProbe"), "{text}");
        click(app, StoreCommand(C::Open(i)));
        settle_with_timeout(app, Duration::from_secs(30));
        let view = paint(app, 100, 30);
        assert!(view.contains(&format!("Query {} ·", probe.id)), "{view}");
        view
    };
    key(&mut app, Char('e'));
    let both = select(&mut app, [5, 2]);
    assert!(both.contains("Different observed plans"));
    key(&mut app, Tab);
    let check = |app: &mut App, side: &str, row: &store::Interval, other: &store::Interval| {
        let view = paint(app, 100, 30);
        assert!(
            view.contains(&format!("Window {side} · Plan {} ·", row.plan))
                && view.contains(&row.start)
                && view.contains(&format!("{} runs · avg", row.totals.runs))
                && !view.contains(&format!("{} runs · avg", other.totals.runs)),
            "{view}"
        );
    };
    check(&mut app, "A", a, b);
    click(&mut app, StoreCommand(C::Plan(1)));
    check(&mut app, "B", b, a);
    key(&mut app, Esc);
    key(&mut app, Tab);
    assert!(select(&mut app, [5, 2]).contains("Different observed plans"));
    key(&mut app, Esc);
    key(&mut app, Tab);
    settle_with_timeout(&mut app, Duration::from_secs(30));
    key(&mut app, Left);
    let shifted = select(&mut app, [2, 0]);
    assert!(!shifted.contains("Different observed plans"));
    key(&mut app, Tab);
    check(&mut app, "A", b, a);
    assert!(app.history.is_empty() && app.tab().query.session.is_none());
    println!(
        "Verified plan {} (5 runs) and plan {} (2 runs), then shifted A to the previous B",
        a.plan, b.plan
    );
}
