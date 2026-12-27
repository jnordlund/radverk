use super::*;
use crate::{
    editor::Editor,
    grid::{Column, Grid, Value},
};
use radverk::db::execution::Mode;
use ratatui::{Terminal, backend::TestBackend};

fn paint(p: &mut Preview) -> String {
    let mut term = Terminal::new(TestBackend::new(80, 24)).unwrap();
    term.draw(|f| p.draw(f, f.area())).unwrap();
    term.backend()
        .buffer()
        .content
        .iter()
        .map(|cell| cell.symbol())
        .collect()
}

fn press(p: &mut Preview, c: char) {
    assert!(matches!(p.key(KeyCode::Char(c).into()), Decision::Stay));
}

fn confirm(p: &mut Preview) -> Decision {
    p.key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL))
}

fn select(sql: &str) -> Editor {
    let mut e = Editor::new(sql);
    assert!(e.select_statement(0..sql.chars().count()));
    e
}

#[test]
fn no_fallback_to_buffer_other_targets_or_results() {
    let mut app = App::new();
    app.target += 1;
    let mut p = Preview::new(&app, "#1 demo client");
    for c in "123".chars() {
        press(&mut p, c);
    }
    let screen = paint(&mut p);
    assert!(screen.contains("Select SQL in this tab"));
    assert!(screen.contains("Focus an object"));
    assert!(!screen.contains("SELECT"));
    assert!(matches!(confirm(&mut p), Decision::Stay));
    assert!(matches!(p.key(KeyCode::Esc.into()), Decision::Cancel));
}

#[test]
fn masks_literals_comments_and_partial_tokens_without_sharing_adjacent_text() {
    let mut app = App::new();
    let sql = "SELECT N'å''private', 42.3, 0xDEADBEEF, \"secret\", [escaped]]name] /* hidden /* nested */ note */ -- tail\nFROM dbo.Users";
    app.active().editor = select(sql);
    let mut p = Preview::new(&app, "#2 test");
    press(&mut p, '1');
    assert!(matches!(confirm(&mut p), Decision::Stay));
    let screen = paint(&mut p);
    assert!(screen.contains("Ctrl+S  Share"));
    assert!(screen.contains("cannot recall"));
    assert!(screen.contains("SELECT N?, ?, ?, ?, ? ? ?"));
    let Decision::Share(sent) = confirm(&mut p) else {
        panic!()
    };
    assert_eq!(
        sent,
        "Selected SQL (masked)\nSELECT N?, ?, ?, ?, ? ? ?\nFROM dbo.Users"
    );

    for (sql, offset) in [
        ("å 'password'", 5),
        ("å /*password*/", 6),
        ("å --password", 6),
        ("å 0xDEADBEEF", 6),
    ] {
        let mut editor = Editor::new(sql);
        editor.click(offset, 0, false);
        editor.click(offset + 3, 0, true);
        let (masked, raw) = content::selection(&editor).unwrap();
        assert_eq!(masked, "Selected SQL (masked)\n?");
        assert_eq!(
            raw,
            format!(
                "Selected SQL\n{}",
                sql.chars().skip(offset).take(3).collect::<String>()
            )
        );
    }
}

#[test]
fn unmask_requires_a_new_preview_and_sends_only_normalized_snapshot() {
    let mut app = App::new();
    app.active().editor = select("SELECT\t'private_literal\x1b\u{202e}\u{e0049}'");
    let mut p = Preview::new(&app, "#3 client");
    app.active().editor = select("SELECT 'changed'");
    press(&mut p, '1');
    assert!(!paint(&mut p).contains("private_literal"));
    press(&mut p, 'r');
    assert!(matches!(confirm(&mut p), Decision::Stay));
    let screen = paint(&mut p);
    let expected = r"SELECT    'private_literal\u{1b}\u{202e}\u{e0049}'";
    assert!(screen.contains(expected));
    assert!(screen.contains("#3 client"));
    assert!(screen.contains("OFF"));
    let Decision::Share(sent) = confirm(&mut p) else {
        panic!()
    };
    assert_eq!(sent, format!("Selected SQL\n{expected}"));
}

#[test]
fn schema_scrolls_at_minimum_size_and_oversize_payload_is_blocked() {
    let mut app = App::new();
    app.table = 3;
    app.active().editor = select(&"å".repeat(LIMIT / 2));
    let mut p = Preview::new(&app, "#4 client");
    press(&mut p, '1');
    press(&mut p, '2');
    assert!(paint(&mut p).contains("Over 64 KiB"));
    assert!(matches!(confirm(&mut p), Decision::Stay));
    press(&mut p, '1');
    let first = paint(&mut p);
    assert!(first.contains("[dbo].[Wide]"));
    assert!(!first.contains("Field50"));
    p.key(KeyCode::End.into());
    assert!(paint(&mut p).contains("[Field50] int"));
    let Decision::Share(sent) = confirm(&mut p) else {
        panic!()
    };
    assert!(sent.starts_with("Demo table [dbo].[Wide]"));
    assert!(sent.ends_with("[Field50] int"));
}

#[test]
fn plan_excludes_result_rows_statement_text_predicates_and_target() {
    use Value::{Number as I, Text as T};
    let mut app = App::new();
    let tab = app.active();
    tab.query.sets = vec![
        Grid::default(),
        Grid::new(
            [
                "StmtId",
                "NodeId",
                "Parent",
                "StmtText",
                "PhysicalOp",
                "EstimateRows",
                "Rows",
                "Argument",
                "Type",
            ]
            .map(|name| Column::new(name, "", 10))
            .into(),
            vec![vec![
                I(1),
                I(3),
                I(2),
                T("secret SQL".into()),
                T("Index Seek".into()),
                I(9),
                I(88),
                T("secret argument".into()),
                T("PLAN_ROW".into()),
            ]],
        ),
    ];
    assert!(content::plan(tab).is_none());
    tab.query.mode = Mode::Profile;
    let mut p = Preview::new(&app, "#5 demo");
    press(&mut p, '3');
    assert!(paint(&mut p).contains("Actual plan summary"));
    let Decision::Share(sent) = confirm(&mut p) else {
        panic!()
    };
    assert_eq!(
        sent,
        "Actual plan summary\nStmt Node Parent Operator | est. rows | actual rows | subtree cost\n1 3 2 Index Seek | 9 | 88 | -"
    );
    let tab = app.active();
    tab.query.mode = Mode::Estimate;
    tab.change_result(1);
    assert!(
        content::plan(tab)
            .unwrap()
            .starts_with("Estimated plan summary")
    );
}

#[test]
fn live_schema_uses_only_the_focused_object_and_matching_database() {
    use radverk::db::{Kind, Object};
    let mut app = crate::tests::query_fixture("DEV");
    let object = |name: &str| Object {
        schema: "dbo".into(),
        name: name.into(),
        kind: Kind::View,
        columns: vec![("k]ey".into(), "int NOT NULL".into())],
    };
    app.sources[0].install(vec![object("other"), object("focus")].into());
    app.table = app.sources[0].reveal(1).unwrap();
    app.active().editor = select("SELECT 123");
    let mut p = Preview::new(&app, "#6 client");
    press(&mut p, '1');
    press(&mut p, '2');
    let screen = paint(&mut p);
    assert!(screen.contains("View [dbo].[focus]"));
    let Decision::Share(sent) = confirm(&mut p) else {
        panic!()
    };
    assert_eq!(
        sent,
        "Selected SQL (masked)\nSELECT ?\n\nView [dbo].[focus]\n  [k]]ey] int NOT NULL"
    );
    app.active().query.database = Some("different".into());
    assert!(content::schema(&app).is_none());
}

#[test]
fn result_selection_is_frozen_in_display_order_without_hidden_cells() {
    let mut app = App::new();
    let mut grid = Grid::new(
        vec![
            Column::new("A", "int", 6),
            Column::new("Hidden", "text", 8),
            Column::new("B", "text", 8),
        ],
        vec![
            vec![
                Value::Number(1),
                Value::Text("secret".into()),
                Value::Text("NULL".into()),
            ],
            vec![Value::Number(2), Value::Text("other".into()), Value::Null],
        ],
    );
    grid.toggle_column(1).unwrap();
    grid.sort_by(0);
    grid.sort_by(0);
    grid.select(0, 0, false);
    grid.select(1, 2, true);
    app.active().job = None;
    app.active().grid = grid;
    let mut p = Preview::new(&app, "#1 test");
    app.active().grid.select(0, 0, false);
    press(&mut p, '4');
    assert!(paint(&mut p).contains("unmasked"));
    let Decision::Share(sent) = confirm(&mut p) else {
        panic!()
    };
    let data: serde_json::Value = serde_json::from_str(sent.lines().nth(1).unwrap()).unwrap();
    assert_eq!(
        data,
        serde_json::json!({"columns":["A","B"],"rows":[["2",null],["1","NULL"]],"simulated":true,"partial":false})
    );
    app.active().grid = Grid::new(
        vec![Column::new("A", "text", 6)],
        vec![vec![Value::Text("before\u{202e}after".into())]],
    );
    let sample = content::cells(&app).unwrap();
    assert!(sample.contains(r"before\u202eafter"));
    let data: serde_json::Value = serde_json::from_str(sample.lines().nth(1).unwrap()).unwrap();
    assert_eq!(data["rows"][0][0], "before\u{202e}after");
    app.active().grid = Grid::new(vec![Column::new("A", "int", 6)], vec![]);
    assert!(content::cells(&app).is_none());
    app.active()
        .grid
        .append((0..101).map(|i| vec![Value::Number(i)]).collect());
    app.active().grid.select(100, 0, true);
    assert!(content::cells(&app).is_none());
}

#[test]
fn connection_and_database_snapshots_omit_server_login_owner_and_change_key() {
    let mut app = crate::tests::query_fixture("DEV");
    app.databases = Some(crate::workspace::Databases {
        entries: vec![radverk::db::Database {
            name: "Example".into(),
            accessible: true,
            change_key: Some("private".into()),
            owner: "owner".into(),
            status: "online".into(),
        }],
        job: None,
        status: "ready",
    });
    let mut p = Preview::new(&app, "#1 test");
    press(&mut p, '5');
    press(&mut p, '6');
    paint(&mut p);
    let Decision::Share(sent) = confirm(&mut p) else {
        panic!()
    };
    assert_eq!(
        sent,
        "Tab connection\nProfile: fixture\nEnvironment: DEV\nDatabase: radverk_test\nTransaction open: false\n\nLoaded database names\n[Example]"
    );
    app.sources[0].retired = true;
    assert!(content::connection(&app).is_none() && content::databases(&app).is_none());
}

#[test]
fn history_is_bounded_masked_frozen_and_scoped_to_the_tabs_target() {
    let mut app = crate::tests::query_fixture("DEV");
    assert!(content::history(&app).is_none());
    for name in ["oldest", "alpha", "beta", "gamma", "delta", "omega"] {
        app.active().last_sql = format!("SELECT '{name}-secret' FROM {name} -- hidden");
        app.remember();
    }
    app.active().query.database = Some("elsewhere".into());
    app.active().last_sql = "SELECT wrong_database".into();
    app.remember();
    app.active().query.database = None;
    let mut preview = Preview::new(&app, "#1 test");
    app.history.clear();
    press(&mut preview, '8');
    assert!(paint(&mut preview).contains("Recent queries (masked)"));
    assert!(!preview.payload.contains("secret") && !preview.payload.contains("hidden"));
    assert!(preview.payload.find("omega").unwrap() < preview.payload.find("alpha").unwrap());
    press(&mut preview, 'r');
    assert!(matches!(confirm(&mut preview), Decision::Stay));
    paint(&mut preview);
    let Decision::Share(sent) = confirm(&mut preview) else {
        panic!()
    };
    assert_eq!(sent.matches("SELECT").count(), 5);
    assert!(
        sent.contains("omega-secret")
            && !sent.contains("oldest")
            && !sent.contains("wrong_database")
    );
    app.remember();
    app.sources[0].profile.id = "changed".into();
    assert!(content::history(&app).is_none());
}

#[test]
fn diagnostics_are_a_separate_snapshot_without_editor_or_submitted_sql() {
    use radverk::db::execution::{Event, Outcome, Report};
    let mut app = crate::tests::query_fixture("DEV");
    assert!(content::messages(&app).is_none());
    app.active().last_sql = "submitted-secret".into();
    app.active().apply_event(Event::Finished(Report {
        diagnostics: vec![],
        origin: None,
        outcome: Outcome::Failed,
        login_failed: false,
        database: "radverk_test".into(),
        transaction: false,
        messages: "Invalid column: Å\u{202e}".into(),
        errors: vec![(0, 1)],
        partial: false,
    }));
    app.active().editor.insert("editor-secret");
    app.syntax.errors.push(crate::syntax::Diagnostic {
        line: 2,
        column: 5,
        message: "Unexpected FROM".into(),
    });
    let mut preview = Preview::new(&app, "#1 test");
    app.active().query.messages = "changed-secret".into();
    assert!(preview.payload.is_empty());
    press(&mut preview, '7');
    paint(&mut preview);
    let Decision::Share(sent) = confirm(&mut preview) else {
        panic!()
    };
    assert!(sent.contains("Syntax 2:5 · Unexpected FROM"));
    assert!(sent.contains("Failed · editor changed since run"));
    assert!(sent.contains(r"Invalid column: Å\u{202e}"));
    assert!(!sent.contains("secret"));
}

#[test]
fn profile_names_require_separate_consent_and_exclude_retired_sources() {
    let mut app = crate::tests::query_fixture("DEV");
    let mut profile = app.sources[0].profile.clone();
    profile.name = "internal".into();
    let mut retired = crate::workspace::Source::new(profile);
    retired.retired = true;
    app.sources.push(retired);
    let mut preview = Preview::new(&app, "#1 Rex");
    assert!(preview.payload.is_empty());
    press(&mut preview, '9');
    assert!(paint(&mut preview).contains("Loaded profile names"));
    let Decision::Share(sent) = confirm(&mut preview) else {
        panic!()
    };
    assert_eq!(sent, "Loaded profile names\n[fixture]");
    app.sources[0].retired = true;
    assert!(content::profiles(&app).is_none());
}
