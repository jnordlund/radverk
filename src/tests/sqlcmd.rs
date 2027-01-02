use super::*;
use crate::editor::Editor;
use radverk::db::execution::Session;
use std::fs;

#[test]
fn compact_sidebar_preserves_the_selected_query_target_and_toggle() {
    let mut app = query_fixture("PROD");
    app.active().editor.insert("SELECT 1;");
    ctrl(&mut app, 'a');
    app.act(Focus(Pane::Objects));
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("PROD / radverk_test") && screen.contains("Run selection F5"));
    assert!(screen.contains("SQLCMD") && screen.contains("F9 Plan"));
    click(&mut app, ToggleSqlcmd);
    assert!(paint(&mut app, 80, 24).contains("SQLCMD ON"));
}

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
            Err("Unexpected login".into())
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
fn review_uses_the_expanded_sql_for_write_warnings() {
    let mut app = query_fixture("DEV");
    app.act(ToggleSqlcmd);
    app.active()
        .editor
        .insert(":setvar op DROP\n$(op) TABLE dbo.Queue;");
    key(&mut app, F(5));
    settle(&mut app);
    assert!(paint(&mut app, 80, 24).contains("F7 Reveal"));
    key(&mut app, F(7));
    settle(&mut app);
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("DROP or TRUNCATE"), "{screen}");
    key(&mut app, Esc);
    assert!(app.history.is_empty() && app.tab().query.session.is_none());
}

#[test]
fn frozen_expansion_is_reviewed_on_dev_and_stale_approvals_are_refused() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("seed file.sql");
    let mut app = query_fixture("DEV");
    app.active().query.session = Some(Session::with_login(app.sources[0].profile.clone(), |_| {
        Err("Offline".into())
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
    settle(&mut app);
    assert!(matches!(&app.dialog,Some(Dialog::SqlcmdError(e)) if e.contains("changed")));
    assert!(app.tab().last_sql.is_empty() && app.tab().query.run.is_none());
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

#[test]
#[ignore = "requires scripts/test-mssql.py with a disposable SQL Server"]
fn isolated_sqlcmd() {
    let mut app = isolated_app();
    app.select_target(1);
    app.act(New);
    let dir = tempfile::tempdir().unwrap();
    let nested = dir.path().join("Seed Data");
    fs::create_dir(&nested).unwrap();
    let root = dir.path().join("deploy.sql");
    let child = nested.join("nested.sql");
    fs::write(
        &root,
        ":setvar value 9876\nSELECT $(value) AS First;\nGO\n:r \"Seed Data/one.sql\"",
    )
    .unwrap();
    fs::write(
        nested.join("one.sql"),
        "SELECT 2 AS Second;\nGO\n:r nested.sql",
    )
    .unwrap();
    let source = "-- first line\nTHROW 51023, 'source check', 1;";
    fs::write(&child, source).unwrap();
    *app.active() = app.file_tab(1, crate::files::load(root).unwrap());
    app.act(ToggleSqlcmd);
    for cancel in [true, false] {
        key(&mut app, F(5));
        settle(&mut app);
        let page = paint(&mut app, 120, 40);
        assert!(
            page.contains("PROD · fixture")
                && page.contains("Batches: 3")
                && page.contains("SELECT 9876"),
            "{page}"
        );
        if cancel {
            key(&mut app, Esc);
            assert!(app.tab().query.session.is_none());
        } else {
            fs::write(&child, "SELECT 42").unwrap();
            click(&mut app, Confirm);
            settle(&mut app);
            assert!(paint(&mut app, 80, 24).contains("Included file changed"));
            assert!(app.tab().query.session.is_none() && app.history.is_empty());
            key(&mut app, Esc);
            fs::write(&child, source).unwrap();
            key(&mut app, F(5));
            settle(&mut app);
            paint(&mut app, 120, 40);
            click(&mut app, Confirm);
        }
    }
    settle_with_timeout(&mut app, Duration::from_secs(20));
    fs::write(&child, "SELECT 42").unwrap();
    let messages = &app.tab().query.messages;
    assert!(
        messages.contains("nested.sql:2")
            && messages.contains("Batch 3")
            && messages.contains("51023"),
        "{messages}"
    );
    assert_eq!(app.tab().query.sets.len(), 2);
    app.act(MessageCommand(crate::query::messages::Command::Filter));
    let selected = app.tab().error_copy(false).unwrap();
    assert!(selected.contains("nested.sql:2") && selected.contains("51023"));
    assert!(!selected.contains("9876") && app.tab().error_copy(true).is_none());
    assert!(paint(&mut app, 100, 34).contains("F4 Open source"));
    key(&mut app, F(4));
    assert!(app.notice.contains("File on disk may differ"));
    assert_eq!(app.tab().name, "nested.sql");
    assert_eq!(app.tab().target, 1);
    assert_eq!(app.tab().editor.text(), source);
    assert_eq!(app.tab().editor.range().start, 14);
}

#[test]
fn long_include_lists_require_visible_sql_and_escape_discards_pending_work() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("one.sql");
    fs::write(&file, "SELECT 1").unwrap();
    let mut app = query_fixture("PROD");
    app.active().editor = Editor::new(&format!(":r \"{}\"\n", file.display()).repeat(20));
    app.act(ToggleSqlcmd);
    key(&mut app, F(5));
    key(&mut app, Esc);
    app.tick();
    assert!(app.dialog.is_none());
    key(&mut app, F(5));
    settle(&mut app);
    let page = paint(&mut app, 80, 24);
    assert!(page.contains("Scroll to review SQL") && !page.contains("y  Run SQL"));
    key(&mut app, Char('y'));
    assert!(app.tab().query.session.is_none());
    key(&mut app, End);
    let page = paint(&mut app, 80, 24);
    assert!(
        page.contains("PROD · fixture") && page.contains("SELECT 1") && page.contains("y  Run SQL")
    );
    key(&mut app, Esc);
    assert!(app.tab().query.session.is_none());
}

#[test]
fn masked_variables_can_be_overridden_without_editing_or_executing_the_source() {
    let mut app = query_fixture("DEV");
    let sql = ":setvar Token Hidden123\n:setvar unused 0\nSELECT '$(Token)' AS A;\nGO\nSELECT 2;";
    app.active().editor = Editor::new(sql);
    app.act(ToggleSqlcmd);
    key(&mut app, F(5));
    settle(&mut app);
    let before = paint(&mut app, 80, 24);
    assert!(
        before.contains("•••") && !before.contains("Hidden123") && !before.contains("y  Run SQL"),
        "{before}"
    );
    key(&mut app, Char('y'));
    assert!(app.tab().query.session.is_none());
    key(&mut app, F(3));
    let vars = paint(&mut app, 80, 24);
    assert!(vars.contains("unused") && vars.contains("0:3") && !vars.contains("Hidden123"));
    key(&mut app, Enter);
    app.input(Event::Paste("Other456".into()));
    key(&mut app, Enter);
    settle(&mut app);
    assert!(!paint(&mut app, 80, 24).contains("Other456"));
    key(&mut app, F(7));
    settle(&mut app);
    assert!(paint(&mut app, 80, 24).contains("Other456"));
    key(&mut app, F(6));
    settle(&mut app);
    let diff = paint(&mut app, 80, 24);
    assert!(diff.contains("$(Token)") && diff.contains("Other456") && !diff.contains("y  Run SQL"));
    key(&mut app, Esc);
    settle(&mut app);
    ctrl(&mut app, 'o');
    assert_eq!(app.tabs[0].editor.text(), sql);
    assert!(app.tab().editor.text().contains("Other456") && app.tab().editor.dirty());
    assert!(app.history.is_empty() && app.tabs.iter().all(|t| t.query.session.is_none()));
}
