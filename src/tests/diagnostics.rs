use super::*;

#[test]
fn diagnostics_require_visible_approval_and_preserve_selection() {
    let mut app = query_fixture("PROD");
    app.input(Event::Paste("SELECT 999;\nSELECT 1;".into()));
    paint(&mut app, 120, 34);
    let r = find(&app, Editor);
    mouse(&mut app, Mouse::Down(L), r.x, r.y + 1);
    mouse(&mut app, Mouse::Drag(L), r.x + 9, r.y + 1);
    mouse(&mut app, Mouse::Up(L), r.x + 9, r.y + 1);
    for action in [Estimate, ProfileQuery] {
        paint(&mut app, 80, 24);
        click(&mut app, action);
        key(&mut app, Char('y'));
        let s = paint(&mut app, 80, 24);
        assert!(s.contains("PROD") && s.contains("SELECT 1;"));
        assert!(matches!(&app.dialog,Some(Dialog::Approve(r)) if r.snapshot.sql=="SELECT 1;"));
        key(&mut app, Enter);
        assert!(app.dialog.is_none() && app.tabs.len() == 1);
    }
    key(&mut app, F(10));
    paint(&mut app, 120, 34);
    app.sources[0].profile.database = "other".into();
    click(&mut app, Confirm);
    assert!(app.notice.contains("changed") && app.tabs.len() == 1 && !app.busy());
}

#[test]
#[ignore = "requires scripts/test-mssql.py"]
fn isolated_diagnostics() {
    let mut app = isolated_app();
    let sql = "INSERT dbo.Transfer(id) VALUES (-301);";
    app.input(Event::Paste(sql.into()));
    key(&mut app, F(9));
    settle_with_timeout(&mut app, Duration::from_secs(15));
    assert_eq!(
        app.tab().status,
        "Estimated plan",
        "{}",
        app.tab().query.messages
    );
    assert!(app.tab().grid.cols.iter().any(|c| c.name == "PhysicalOp"));
    app.act(PlanTree);
    settle(&mut app);
    let s = paint(&mut app, 80, 24);
    assert!(s.contains("Clustered Index Insert") && s.contains("Statement 1/1"));
    key(&mut app, End);
    assert!(paint(&mut app, 80, 24).contains("[Transfer]"));
    key(&mut app, Esc);
    assert!(app.history.is_empty());
    app.act(Switch(0));
    assert_eq!(app.tab().editor.text(), sql);
    key(&mut app, F(10));
    let screen = paint(&mut app, 100, 28);
    assert!(screen.contains("Writes can commit") && screen.contains("DEV"));
    click(&mut app, Confirm);
    settle_with_timeout(&mut app, Duration::from_secs(15));
    assert_eq!(app.tab().status, "Profiled", "{}", app.tab().query.messages);
    assert!(
        app.tab().query.messages.contains("Actual plan"),
        "{}",
        app.tab().query.messages
    );
    assert!(app.tab().grid.cols.iter().any(|c| c.name == "Rows"));
    app.act(PlanTree);
    settle(&mut app);
    let s = paint(&mut app, 80, 24);
    assert!(s.contains("Clustered Index Insert") && s.contains("Statement 1/1"));
    key(&mut app, End);
    assert!(paint(&mut app, 80, 24).contains("[Transfer]"));
    // Compare the captured estimate against the actual insert. The independent
    // count below proves that inspecting either side never submits the SQL again.
    key(&mut app, Char('c'));
    settle(&mut app);
    key(&mut app, Home);
    key(&mut app, Enter);
    key(&mut app, Enter);
    settle(&mut app);
    let screen = paint(&mut app, 80, 24);
    for text in [
        "A  Tab 2 · Estimated",
        "B  Tab 3 · Actual",
        "Actual rows",
        "Changed",
    ] {
        assert!(screen.contains(text), "{screen}");
    }
    for _ in 0..4 {
        key(&mut app, Esc);
    }
    assert!(app.dialog.is_none());
    assert_eq!(app.history.len(), 1);
    app.act(New);
    app.input(Event::Paste(
        "SELECT COUNT(*) AS n FROM dbo.Transfer WHERE id=-301;".into(),
    ));
    key(&mut app, F(5));
    settle(&mut app);
    assert_eq!(app.tab().grid.rows[0][0].raw(), "1");
    assert_eq!(app.tab().query.sets.len(), 1);
    app.act(New);
    app.input(Event::Paste("SET SHOWPLAN_ALL OFF\nGO\nSELECT 1;".into()));
    key(&mut app, F(9));
    settle(&mut app);
    assert!(app.tab().query.messages.contains("one batch"));
}
