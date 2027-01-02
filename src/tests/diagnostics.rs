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
        Status::EstimatedPlan,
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
    assert_eq!(
        app.tab().status,
        Status::Profiled,
        "{}",
        app.tab().query.messages
    );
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

#[test]
#[ignore = "requires scripts/test-mssql.py"]
fn isolated_message_levels() {
    use crate::query::messages::Command as M;
    let mut app = isolated_app();
    app.input(Event::Paste(
        "PRINT 'fake-error';\nRAISERROR('warning-marker', 9, 1);\nTHROW 51011, 'real-error', 1;"
            .into(),
    ));
    key(&mut app, F(5));
    settle_with_timeout(&mut app, Duration::from_secs(15));
    assert_eq!(
        app.tab().status,
        Status::Failed,
        "{}",
        app.tab().query.messages
    );
    assert!(app.tab().grid.messages);
    assert_eq!(app.tab().query.error_line(), Some(3));
    app.focus(Pane::Results);
    paint(&mut app, 80, 24);
    click(&mut app, MessageCommand(M::Filter));
    let view = app.tab().query.message_display(String::new(), "");
    assert!(
        view.text.contains("SQL 51011")
            && !view.text.contains("fake-error")
            && !view.text.contains("warning-marker"),
        "{}",
        view.text
    );
    assert!(app.tab().error_copy(false).unwrap().ends_with("real-error"));
    key(&mut app, Char('f'));
    assert_eq!(
        app.tab()
            .query
            .message_display(String::new(), "")
            .text
            .trim(),
        "warning-marker"
    );
    key(&mut app, Char('f'));
    let info = app.tab().query.message_display(String::new(), "").text;
    assert!(
        info.contains("fake-error") && !info.contains("real-error"),
        "{info}"
    );
    app.active().editor.select_all();
    app.active().editor.insert("SELECT 17 AS value;");
    key(&mut app, F(5));
    settle(&mut app);
    assert_eq!(app.tab().status, Status::Done);
    assert!(!app.tab().grid.messages && app.tab().query.review.position().is_none());
    assert_eq!(app.tab().query.review.label(), "All");
}

fn marked_file(sql: &str) -> (tempfile::TempDir, App) {
    let mut app = isolated_sources();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("marked.sql");
    std::fs::write(&path, format!("\u{feff}{sql}")).unwrap();
    app.open(path);
    settle(&mut app);
    app.focus(Pane::Editor);
    (dir, app)
}

#[test]
#[ignore = "requires scripts/test-mssql.py"]
fn isolated_bom_file() {
    let (_dir, mut app) = marked_file("SELECT 42 AS v;\r\n");
    key(&mut app, F(5));
    settle_with_timeout(&mut app, Duration::from_secs(15));
    assert_eq!(
        app.tab().status,
        Status::Done,
        "{}",
        app.tab().query.messages
    );
    assert_eq!(app.tab().grid.rows[0][0].raw(), "42");
    app.focus(Pane::Editor);
    key(&mut app, F(9));
    settle_with_timeout(&mut app, Duration::from_secs(15));
    assert_eq!(
        app.tab().status,
        Status::EstimatedPlan,
        "{}",
        app.tab().query.messages
    );
    assert!(app.tab().has_plan());
    let (_dir, mut app) = marked_file("-- line one\r\nTHROW 51001, 'marker', 1;");
    key(&mut app, F(5));
    settle_with_timeout(&mut app, Duration::from_secs(15));
    assert_eq!(app.tab().query.error_line(), Some(2));
}

#[test]
#[ignore = "requires an isolated SQL Server and the SQL helper"]
fn isolated_bom_statement() {
    let (_dir, mut app) = marked_file("SELECT 42 AS v;\r\nSELECT 43 AS v;");
    key(&mut app, F(8));
    settle_with_timeout(&mut app, Duration::from_secs(20));
    assert_eq!(
        app.tab().status,
        Status::Done,
        "{} {}",
        app.notice,
        app.tab().query.messages
    );
    assert_eq!(app.tab().query.sets.len(), 1);
    assert_eq!(app.tab().grid.rows[0][0].raw(), "42");
}
