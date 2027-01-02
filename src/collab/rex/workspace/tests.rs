use super::super::access::Scope;
use super::*;
use crate::grid::Column;
use radverk::db::execution::{Event, Outcome, Report};

fn grant(app: &App) -> Grant {
    Grant {
        scope: Scope::current(&app.sources, app.tab()).unwrap(),
        bits: RESULTS | MESSAGES | PLAN | HISTORY,
        mask: true,
    }
}

#[test]
fn unsupported_demo_sql_does_not_share_the_previous_grid() {
    let mut app = App::new();
    let grant = grant(&app);
    assert!(read(&app, &grant, "results").is_ok());
    app.execute_demo("SELECT 1 AS x".into());
    assert_eq!(read(&app, &grant, "results"), Err("unavailable"));
}

#[test]
fn masked_sql_preserves_digits_in_column_names_but_hides_literal_values() {
    let mut app = App::new();
    let mut g = grant(&app);
    g.bits = SQL | SELECTION;
    let sql = "SELECT Demo123ABC456D, 91234, t.År2026, _2, [Col3], 42.5, 0xDEAD, 1e6";
    app.active().editor = crate::editor::Editor::new(sql);
    assert_eq!(
        read(&app, &g, "current_sql").unwrap(),
        json!({"text":"SELECT Demo123ABC456D, ?, t.År2026, _2, ?, ?, ?, ?", "masked":true})
    );

    // Both selections contain just "123". Only the preceding text distinguishes them.
    for (start, expected) in [
        (sql.find("123").unwrap(), "123"),
        (sql.rfind("123").unwrap(), "?"),
    ] {
        app.active().editor.click(start, 0, false);
        app.active().editor.click(start + 3, 0, true);
        assert_eq!(
            read(&app, &g, "selection").unwrap(),
            json!({"text":expected, "masked":true})
        );
    }
}

#[test]
fn session_edit_expires_even_if_the_document_is_unchanged() {
    let mut app = App::new();
    let before = app.tab().editor.text();
    let mut data = read(&app, &grant(&app), "current_sql").unwrap();
    let mut edit = prepare_edit(&app, 1, "current_sql", &mut data).unwrap();
    edit.created -= crate::collab::SHARE;
    let request = json!({"edit_id":data["edit_id"], "sql":"SELECT Region"});
    assert_eq!(
        Edit::replace(
            &mut Some(edit),
            1,
            &request,
            &app.sources,
            &mut app.tabs[0],
            || Ok(())
        ),
        Err("edit_unavailable")
    );
    assert_eq!(app.tab().editor.text(), before);
}

#[test]
fn returning_to_the_approved_database_cannot_relabel_rows_or_messages() {
    let mut app = crate::tests::query_fixture("DEV");
    let g = grant(&app);
    let tab = app.active();
    tab.query.database = Some("radverk_alt".into());
    tab.apply_event(Event::Columns(vec![Column::new("City", "text", 8)]));
    tab.apply_event(Event::Rows(vec![vec![Cell::Text("other-db".into())]]));
    tab.apply_event(Event::Finished(Report {
        diagnostics: vec![],
        origin: None,
        outcome: Outcome::Complete,
        login_failed: false,
        database: "radverk_test".into(),
        transaction: false,
        messages: "other-db".into(),
        errors: vec![],
        partial: false,
    }));
    assert!(Scope::current(&app.sources, app.tab()).as_ref() == Some(&g.scope));
    for method in ["results", "messages", "plan"] {
        assert_eq!(read(&app, &g, method), Err("unavailable"), "{method}");
    }
}

#[test]
#[ignore = "requires scripts/test-mssql.py"]
fn isolated_result_origin() {
    use radverk::db::execution::Mode;
    let mut app = crate::tests::isolated_sources();
    let g = grant(&app);
    let run = |app: &mut App, sql: &str| {
        let tab = app.active();
        tab.editor.select_all();
        tab.editor.insert(sql);
        app.run_editor(Mode::Run);
        crate::tests::settle_with_timeout(app, std::time::Duration::from_secs(20));
        assert_eq!(
            app.tab().status,
            crate::app::Status::Done,
            "{}",
            app.tab().query.messages
        );
    };
    run(&mut app, "USE radverk_alt;");
    assert_eq!(app.tab().query.database.as_deref(), Some("radverk_alt"));
    run(
        &mut app,
        "SELECT other FROM dbo.Probe; PRINT N'other-db'; USE radverk_test;",
    );
    assert_eq!(app.tab().grid.rows[0][0].raw(), "91");
    assert_eq!(app.tab().query.database.as_deref(), Some("radverk_test"));
    assert_eq!(read(&app, &g, "results"), Err("unavailable"));
    assert_eq!(read(&app, &g, "messages"), Err("unavailable"));

    let origin = app.tab().query.origin.as_ref().unwrap();
    assert_eq!(origin.database, "radverk_alt");
    assert_eq!(origin.sets, ["radverk_alt"]);
    assert!(origin.mixed);
    let history = read(&app, &g, "history").unwrap();
    assert!(!history["text"].as_str().unwrap().contains("SELECT other"));

    run(
        &mut app,
        "SELECT DB_NAME(); USE radverk_alt; SELECT DB_NAME(); USE radverk_test; SELECT DB_NAME();",
    );
    let origin = app.tab().query.origin.as_ref().unwrap();
    assert_eq!(origin.database, "radverk_test");
    assert_eq!(origin.sets, ["radverk_test", "radverk_alt", "radverk_test"]);
    assert!(origin.mixed);
    for _ in 0..3 {
        assert_eq!(read(&app, &g, "results"), Err("unavailable"));
        app.active().change_result(1);
    }
    run(&mut app, "SELECT other FROM radverk_alt.dbo.Probe;");
    assert_eq!(read(&app, &g, "results"), Err("unavailable"));
    run(
        &mut app,
        "PRINT N'local'; SELECT TOP (5) id, missing FROM dbo.[Odd]]Name] ORDER BY id; SELECT id FROM dbo.Probe WHERE 1=0;",
    );
    let rows = read(&app, &g, "results").unwrap();
    assert_eq!(
        rows["rows"],
        json!([
            ["1", null],
            ["2", null],
            ["3", null],
            ["4", null],
            ["5", null]
        ])
    );
    assert_eq!(rows["editor_changed"], false);
    assert_eq!(rows["simulated"], false);
    assert_eq!(rows["partial"], false);
    app.active().change_result(1);
    assert_eq!(read(&app, &g, "results").unwrap()["rows"], json!([]));
    app.active().change_result(-1);
    app.active().editor.insert(" -- changed");
    let stale = read(&app, &g, "results").unwrap();
    assert_eq!(stale["editor_changed"], true);
    assert_eq!(stale["rows"], rows["rows"]);
    let messages = read(&app, &g, "messages").unwrap();
    assert!(messages["text"].as_str().unwrap().contains("local"));
    assert_eq!(messages["editor_changed"], true);
    app.active().editor.select_all();
    app.active().editor.insert("SELECT id FROM dbo.Probe;");
    app.run_editor(Mode::Estimate);
    crate::tests::settle_with_timeout(&mut app, std::time::Duration::from_secs(20));
    assert!(
        read(&app, &g, "plan").unwrap()["text"]
            .as_str()
            .unwrap()
            .contains("Estimated")
    );
    assert_eq!(read(&app, &g, "results"), Err("unavailable"));
    app.active().editor.insert(" -- changed");
    assert_eq!(read(&app, &g, "plan").unwrap()["editor_changed"], true);

    app.current = 0;
    app.active().editor.select_all();
    app.active()
        .editor
        .insert("SELECT id FROM dbo.Probe;\nGO\nWAITFOR DELAY '00:00:10';");
    app.run_editor(Mode::Run);
    let start = std::time::Instant::now();
    while app.tab().grid.rows.is_empty() {
        assert!(start.elapsed().as_secs() < 5);
        app.tick();
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(read(&app, &g, "results"), Err("unavailable"));
    app.tab().query.run.as_ref().unwrap().cancel();
    crate::tests::settle_with_timeout(&mut app, std::time::Duration::from_secs(15));
    assert_eq!(app.tab().status, crate::app::Status::Cancelled);
    assert_eq!(read(&app, &g, "results"), Err("unavailable"));

    let mut tab = app.blank(0, "Preview", "");
    tab.preview = true;
    tab.load_preview(
        &app.sources[0],
        radverk::db::Object {
            schema: "dbo".into(),
            name: "Probe".into(),
            kind: radverk::db::Kind::Table,
            columns: vec![],
        },
    );
    app.tabs.push(tab);
    app.current = app.tabs.len() - 1;
    crate::tests::settle_with_timeout(&mut app, std::time::Duration::from_secs(20));
    let preview = read(&app, &g, "results").unwrap();
    assert_eq!(preview["rows"].as_array().unwrap().len(), 1);
    assert_eq!(preview["editor_changed"], false);
    app.active().editor.insert(" -- changed");
    let current = app.current;
    app.tabs[current].read_page(
        &app.sources[0],
        Default::default(),
        crate::browse::Purpose::Reload,
    );
    crate::tests::settle_with_timeout(&mut app, std::time::Duration::from_secs(20));
    assert_eq!(read(&app, &g, "results").unwrap()["editor_changed"], true);
}

fn output(app: &mut App, outcome: Outcome) {
    use radverk::db::execution::Origin;
    let profile = &app.sources[0].profile;
    let mut origin = Origin::new(profile, &profile.database);
    origin.sets.push(profile.database.clone());
    let tab = app.active();
    tab.query.document = Some(tab.editor.document_id);
    tab.query.revision = tab.editor.revision;
    tab.apply_event(Event::Columns(vec![Column::new("City", "text", 8)]));
    tab.apply_event(Event::Rows(vec![vec![Cell::Text("Oslo".into())]]));
    tab.apply_event(Event::Finished(Report {
        diagnostics: vec![],
        origin: Some(Box::new(origin)),
        outcome,
        login_failed: false,
        database: "radverk_test".into(),
        transaction: false,
        messages: "local".into(),
        errors: vec![],
        partial: false,
    }));
}

#[test]
fn interrupted_results_and_unbound_diagnostics_are_not_automatically_shared() {
    for outcome in [Outcome::Cancelled, Outcome::TimedOut, Outcome::Disconnected] {
        let mut app = crate::tests::query_fixture("DEV");
        let g = grant(&app);
        output(&mut app, outcome);
        for method in ["results", "messages", "plan"] {
            assert_eq!(read(&app, &g, method), Err("unavailable"));
        }
    }
    let mut app = crate::tests::query_fixture("DEV");
    let g = grant(&app);
    output(&mut app, Outcome::Failed);
    app.syntax.errors.push(crate::syntax::Diagnostic {
        line: 1,
        column: 1,
        message: "unrelated".into(),
    });
    app.active().cell.read_error = Some("unrelated");
    let messages = read(&app, &g, "messages").unwrap();
    let text = messages["text"].as_str().unwrap();
    assert!(text.contains("local") && !text.contains("unrelated"));
    assert_eq!(read(&app, &g, "results"), Err("unavailable"));
}

#[test]
fn tab_switch_document_replacement_and_reused_profile_cannot_relabel_output() {
    let mut app = crate::tests::query_fixture("DEV");
    let g = grant(&app);
    output(&mut app, Outcome::Complete);
    app.tabs.push(app.blank(0, "Second", "SELECT 2"));
    app.current = 1;
    assert_eq!(read(&app, &g, "results"), Err("unavailable"));
    app.current = 0;
    assert_eq!(read(&app, &g, "results").unwrap()["editor_changed"], false);
    app.active().editor = crate::editor::Editor::new("SELECT Different");
    assert_eq!(read(&app, &g, "results").unwrap()["editor_changed"], true);
    app.sources[0].profile.host = "changed.example".into();
    assert_eq!(read(&app, &g, "results"), Err("not_shared"));
    assert_eq!(read(&app, &grant(&app), "results"), Err("unavailable"));
}

#[test]
fn grid_preserves_visible_order_duplicate_names_nulls_and_complete_rows_only() {
    let mut app = App::new();
    let g = grant(&app);
    let grid = &mut app.active().grid;
    *grid = crate::grid::Grid::new(
        vec![
            Column::new("same", "int", 8),
            Column::new("hidden", "text", 8),
            Column::new("same", "text", 8),
        ],
        (1..=103)
            .rev()
            .map(|n| vec![Cell::Number(n), Cell::Text("hidden".into()), Cell::Null])
            .collect(),
    );
    grid.toggle_column(1).unwrap();
    grid.toggle_pin(2);
    grid.sort_by(0);
    let value = read(&app, &g, "results").unwrap();
    assert_eq!(value["columns"], json!(["same", "same"]));
    assert_eq!(value["rows"][0], json!([null, "1"]));
    assert_eq!(value["rows"][99], json!([null, "100"]));
    assert_eq!(value["rows"].as_array().unwrap().len(), 100);
    assert_eq!(value["simulated"], true);
    assert_eq!(value["partial"], true);
    let grid = &mut app.active().grid;
    std::sync::Arc::get_mut(&mut grid.rows[grid.visible[1]]).unwrap()[2] =
        Cell::Text("\n".repeat(LIMIT));
    let limited = read(&app, &g, "results").unwrap();
    assert_eq!(limited["rows"], json!([[null, "1"]]));
    assert_eq!(limited["partial"], true);
    let grid = &mut app.active().grid;
    std::sync::Arc::get_mut(&mut grid.rows[grid.visible[0]]).unwrap()[2] =
        Cell::Text("\n".repeat(LIMIT));
    assert_eq!(read(&app, &g, "results"), Err(LARGE));
}

#[test]
fn history_uses_five_latest_matching_submissions_and_masks_by_default() {
    let mut app = crate::tests::query_fixture("DEV");
    let g = grant(&app);
    for name in ["oldest", "alpha", "beta", "gamma", "delta", "omega"] {
        app.active().last_sql = format!("SELECT '{name}-secret' FROM {name}");
        app.remember();
    }
    app.active().query.database = Some("radverk_alt".into());
    app.active().last_sql = "SELECT wrong_db".into();
    app.remember();
    app.active().query.database = None;
    let h = read(&app, &g, "history").unwrap();
    let text = h["text"].as_str().unwrap();
    assert_eq!(text.matches("SELECT").count(), 5);
    assert!(text.find("omega").unwrap() < text.find("alpha").unwrap());
    assert!(!text.contains("secret") && !text.contains("wrong_db") && !text.contains("oldest"));
    assert_eq!(h["masked"], true);
    app.sources[0].profile.host = "changed.example".into();
    assert_eq!(read(&app, &grant(&app), "history").unwrap()["text"], "");
}

#[test]
fn masked_partial_selection_uses_file_offsets_inside_a_literal() {
    let mut app = App::new();
    let mut g = grant(&app);
    g.bits = SELECTION;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("partial.sql");
    std::fs::write(
        &path,
        "SELECT År,\r\n N'private',\r\n City, -- note\r\n Region\nFROM Places",
    )
    .unwrap();
    app.tabs[0] = app.file_tab(app.tab().target, crate::files::load(path).unwrap());
    app.active().editor.click(4, 1, false);
    app.active().editor.click(7, 3, true);
    assert_eq!(
        read(&app, &g, "selection").unwrap()["text"],
        "?,\r\n City, ?\r\n Region"
    );
}
