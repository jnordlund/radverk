use super::*;
use radverk::db::live::Snapshot;

fn launch(app: &mut App, sql: &str) {
    app.active().editor = crate::editor::Editor::new(sql);
    key(app, F(5));
    assert!(app.tab().query.run.is_some());
    assert!(app.tab().query.stats.is_none());
}

fn wait_for(app: &mut App, ready: impl Fn(&Snapshot) -> bool) -> i32 {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        app.tick();
        let tab = app.tab();
        let stats = tab
            .query
            .stats
            .as_ref()
            .unwrap_or_else(|| panic!("{} {}", tab.status, tab.query.messages));
        let sample = stats.latest.as_ref().unwrap();
        if let Some(s) = sample
            && ready(s)
        {
            return s.session;
        }
        assert!(Instant::now() < deadline, "{sample:?}");
        std::thread::sleep(Duration::from_millis(15));
    }
}

#[test]
#[ignore = "requires scripts/test-mssql.py"]
fn isolated_live() {
    let mut app = isolated_sources();
    app.sources[0].profile.user = "radverk_live".into();
    launch(&mut app, "WAITFOR DELAY '00:00:30'; SELECT 19 AS Other;");
    app.act(LiveStats);
    let other = wait_for(&mut app, |s| s.statement.contains("WAITFOR"));
    app.act(New);
    app.tick();
    assert!(app.tabs[0].query.stats.is_none());

    launch(
        &mut app,
        "SET NOCOUNT ON;
        SELECT SUM(CONVERT(bigint,a.value)+b.value) AS Total
        FROM GENERATE_SERIES(1,35000) a CROSS JOIN GENERATE_SERIES(1,35000) b
        OPTION (MAXDOP 1);",
    );
    assert!(paint(&mut app, 80, 24).contains("u Live stats"));
    click(&mut app, LiveStats);
    let session = wait_for(&mut app, |s| {
        s.statement.starts_with("SELECT SUM")
            && s.operators.iter().any(|op| op.delta.is_some_and(|n| n > 0))
    });
    assert_ne!(other, session);
    let screen = paint(&mut app, 80, 24);
    for label in ["Observed", "Estimated", "Δ rows", "SELECT SUM"] {
        assert!(screen.contains(label), "{screen}");
    }
    assert!(!screen.contains('%'));
    click(&mut app, FreezeStats);
    assert!(paint(&mut app, 80, 24).contains("Frozen"));
    app.focus(Pane::Results);
    key(&mut app, Char('f'));
    assert!(app.dialog.is_none() && !paint(&mut app, 80, 24).contains("Frozen"));
    app.act(Editor);
    app.input(Event::Paste("-- Changed while running\n".into()));
    assert!(app.tab().editor.text().contains("Changed while running"));
    app.act(Focus(Pane::Results));
    key(&mut app, Esc);
    assert!(app.tab().query.stats.is_none());
    assert!(app.tab().query.run.is_some());
    key(&mut app, Char('u'));
    assert_eq!(session, wait_for(&mut app, |s| !s.operators.is_empty()));
    key(&mut app, F(6));
    assert!(app.tab().query.stats.is_none());
    assert_eq!(app.tabs[0].status, Status::Running);
    app.act(Switch(0));
    key(&mut app, F(6));
    settle_with_timeout(&mut app, Duration::from_secs(15));
    assert!(app.tabs.iter().all(|t| t.status == Status::Cancelled));

    // The same connection is reused. Closing and reopening must not repeat the insert.
    launch(
        &mut app,
        "CREATE TABLE #seen(id int); INSERT #seen VALUES(1);
        WAITFOR DELAY '00:00:04'; SELECT COUNT(*) AS hits FROM #seen;",
    );
    app.act(LiveStats);
    wait_for(&mut app, |s| s.statement.contains("WAITFOR"));
    assert!(paint(&mut app, 80, 24).contains("Operator counts unavailable"));
    click(&mut app, Results);
    assert!(app.tab().query.stats.is_none());
    app.act(LiveStats);
    settle_with_timeout(&mut app, Duration::from_secs(12));
    assert!(app.tab().query.stats.is_none());
    assert_eq!(app.tab().status, Status::Done);
    assert_eq!(app.tab().grid.rows[0][0].raw(), "1");

    let mut denied = isolated_sources();
    launch(&mut denied, "WAITFOR DELAY '00:00:03'; SELECT 73 AS Final;");
    denied.act(LiveStats);
    let deadline = Instant::now() + Duration::from_secs(5);
    while denied.tab().query.stats.as_ref().unwrap().latest.is_ok() {
        denied.tick();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(paint(&mut denied, 80, 24).contains("VIEW SERVER"));
    settle_with_timeout(&mut denied, Duration::from_secs(10));
    assert!(denied.tab().query.stats.is_none());
    assert_eq!(denied.tab().grid.rows[0][0].raw(), "73");
}
