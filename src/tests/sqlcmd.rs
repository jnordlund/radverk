use super::*;
use crate::editor::Editor;
use radverk::db::execution::Session;
use std::fs;

#[test]
fn tab_mode_is_opt_in_and_off_keeps_original_sql() {
    let mut app = query_fixture("PROD");
    let sql = ":r missing.sql\nSELECT '$(name)'";
    app.active().editor.insert(sql);
    key(&mut app, F(5));
    assert!(
        matches!(&app.dialog, Some(Dialog::Approve(r)) if r.script.is_none() && r.snapshot.sql == sql)
    );
    key(&mut app, Esc);
    ctrl(&mut app, 'p');
    app.input(Event::Paste("sqlcmd".into()));
    key(&mut app, Enter);
    assert!(paint(&mut app, 80, 24).contains("SQLCMD ON"));
    app.act(New);
    assert!(!app.tab().sqlcmd);
    app.act(Switch(0));
    assert!(app.tab().sqlcmd);
    paint(&mut app, 80, 24);
    click(&mut app, ToggleSqlcmd);
    assert!(!app.tab().sqlcmd);
}

#[test]
fn failed_preflight_and_cancelled_review_never_submit_even_the_first_batch() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("cycle.sql");
    fs::write(&path, ":r cycle.sql").unwrap();
    let mut app = query_fixture("PROD");
    let (tx, rx) = std::sync::mpsc::channel();
    app.active().query.session = Some(Session::with_login(
        app.sources[0].profile.clone(),
        move |_| {
            tx.send(()).unwrap();
            Err("Unexpected login")
        },
    ));
    app.act(ToggleSqlcmd);
    for tail in [
        ":r missing.sql".into(),
        format!(":r \"{}\"", path.display()),
        ":!! echo".into(),
        "SELECT $(unknown)".into(),
    ] {
        app.active().editor = Editor::new(&format!("SELECT 1\nGO\n{tail}"));
        key(&mut app, F(5));
        settle(&mut app);
        assert!(paint(&mut app, 80, 24).contains("No SQL sent"));
        key(&mut app, Esc);
        assert!(app.tab().query.run.is_none());
    }
    app.active().editor = Editor::new(":setvar n 123\nSELECT $(n)");
    for f in [5, 9, 10, 11] {
        key(&mut app, F(f));
        settle(&mut app);
        let screen = paint(&mut app, 80, 24);
        assert!(screen.contains("PROD · fixture") && screen.contains("SELECT 123"));
        click(&mut app, Dismiss);
        assert!(app.tab().query.run.is_none());
    }
    assert!(rx.try_recv().is_err() && app.history.is_empty());
}

#[test]
fn frozen_expansion_is_reviewed_on_dev_and_stale_approvals_are_refused() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("seed file.sql");
    let mut app = query_fixture("DEV");
    app.active().query.session = Some(Session::with_login(app.sources[0].profile.clone(), |_| {
        Err("Offline")
    }));
    app.act(ToggleSqlcmd);
    let sql = format!(":r \"{}\"", path.display());
    for change in 0..4 {
        fs::write(&path, "SELECT 42").unwrap();
        app.active().editor = Editor::new(&sql);
        app.active().sqlcmd = true;
        key(&mut app, F(5));
        settle(&mut app);
        let screen = paint(&mut app, 120, 40);
        assert!(
            screen.contains("DEV · fixture")
                && screen.contains("SELECT 42")
                && screen.contains("Include")
        );
        fs::write(&path, "SELECT 99").unwrap();
        match change {
            0 => app.active().editor.insert("-- changed"),
            1 => app.active().query.database = Some("other".into()),
            2 => app.active().sqlcmd = false,
            _ => {}
        }
        click(&mut app, Confirm);
        if change < 3 {
            assert!(app.tab().query.run.is_none() && app.notice.contains("changed"));
        }
    }
    assert_eq!(app.tab().last_sql, "SELECT 42\n");
    assert!(app.history.is_empty());
}

#[test]
fn selection_has_its_own_variables_and_uses_original_line_numbers() {
    let mut app = query_fixture("PROD");
    app.act(ToggleSqlcmd);
    let sql = ":setvar n 3\nSELECT $(n)";
    app.active().editor = Editor::new(sql);
    app.active().editor.click(1, 1, false);
    assert!(app.active().editor.select_statement(12..sql.len()));
    key(&mut app, F(5));
    settle(&mut app);
    assert!(
        matches!(&app.dialog, Some(Dialog::SqlcmdError(e)) if e.contains("Editor:2") && e.contains("Undefined"))
    );
}
