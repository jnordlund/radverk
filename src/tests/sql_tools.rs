use super::*;

#[test]
fn sql_tools_preserve_the_editor_and_review_only_the_original_statement() {
    use crate::sql_tools::{Output, Pending};
    let mut app = query_fixture("PROD");
    let first = "SELECT N'Å🌲;';\n";
    let chosen = "select  2;";
    let sql = format!("{first}{chosen}\nSELECT 3;");
    app.input(Event::Paste(sql.clone()));
    key(&mut app, Up);
    key(&mut app, Home);
    let start = first.chars().count();
    let end = start + chosen.chars().count();
    let response = |output, app: &App| {
        Dialog::Sql(Pending {
            select_only: false,
            format: matches!(output, Output::Format { .. }),
            source: crate::sql_tools::review::Source::new(app),
            style: None,
            job: {
                let (tx, rx) = tokio::sync::oneshot::channel();
                tx.send(Ok(output)).unwrap();
                rx
            },
        })
    };

    for (a, b) in [(start, start), (0, 2), (start, usize::MAX)] {
        app.dialog = Some(response(Output::Statement { start: a, end: b }, &app));
        app.tick();
        assert!(app.dialog.is_none() && app.tab().query.session.is_none());
        assert!(!app.tab().editor.has_selection());
    }
    app.act(SelectStatement);
    let Some(Dialog::Sql(p)) = &mut app.dialog else {
        panic!()
    };
    assert!(p.select_only);
    let (tx, rx) = tokio::sync::oneshot::channel();
    tx.send(Ok(Output::Statement { start, end })).unwrap();
    p.job = rx;
    app.tick();
    assert!(app.dialog.is_none() && app.history.is_empty() && app.tab().query.session.is_none());
    assert_eq!(app.tab().editor.selected().as_deref(), Some(chosen));
    key(&mut app, Left);
    app.dialog = Some(response(Output::Statement { start, end }, &app));
    app.tick();
    assert!(matches!(&app.dialog, Some(Dialog::Approve(review))
        if review.snapshot.sql == chosen && review.snapshot.selection == Some((2,1))));
    for code in [F(7), F(8), F(5)] {
        key(&mut app, code);
        assert!(matches!(app.dialog, Some(Dialog::Approve(_))));
    }
    key(&mut app, Esc);
    key(&mut app, F(8));
    assert!(app.notice.contains("F5") && app.tab().query.session.is_none());
    app.dialog = Some(response(
        Output::Format {
            formatted: "SELECT 2;".into(),
            cursor: 0,
        },
        &app,
    ));
    app.tick();
    assert_eq!(app.tab().editor.selected().as_deref(), Some("SELECT 2;"));
    assert_eq!(app.tab().editor.text(), sql.replace(chosen, "SELECT 2;"));
    ctrl(&mut app, 'z');
    assert_eq!(app.tab().editor.text(), sql);
    ctrl(&mut app, 'y');
    assert_eq!(app.tab().editor.text(), sql.replace(chosen, "SELECT 2;"));
    assert!(app.history.is_empty() && app.tab().query.session.is_none());
}

#[test]
#[ignore = "requires the installed SQL helper"]
fn scriptdom_current_statement_preserves_line_endings_after_unicode_prefix() {
    let mut app = query_fixture("PROD");
    let chosen = "SELECT N'A\r\nB';";
    let sql = format!("SELECT N'🌲';\n  {chosen} SELECT 3;");
    app.active().editor = crate::editor::Editor::new(&sql);
    key(&mut app, Down);
    for _ in 0..4 {
        key(&mut app, Right);
    }
    key(&mut app, F(8));
    settle_with_timeout(&mut app, Duration::from_secs(15));
    assert!(matches!(&app.dialog, Some(Dialog::Approve(r))
        if r.snapshot.sql == chosen && r.snapshot.selection == Some((2, 3))));
}

#[test]
fn sql_tool_buttons_fit_and_pending_work_can_be_dismissed() {
    let mut app = query_fixture("PROD");
    app.input(Event::Paste("SELECT 1;".into()));
    for width in [80, 100, 120] {
        app.splits.sidebar = Some(55);
        for action in [FormatSql, RunStatement] {
            let screen = paint(&mut app, width, 24);
            assert!(
                screen.contains(" INSERT ")
                    && screen.contains("F7 Format")
                    && screen.contains("F8 Run")
            );
            click(&mut app, action);
            assert!(matches!(&app.dialog,Some(Dialog::Sql(p)) if p.format == (action==FormatSql)));
            app.input(Event::Paste("x".into()));
            key(&mut app, Esc);
            app.tick();
            assert_eq!(app.tab().editor.text(), "SELECT 1;");
            assert!(app.dialog.is_none() && app.tab().query.session.is_none());
        }
    }
}

#[test]
#[ignore = "requires the installed SQL helper"]
fn scriptdom_format_then_review_current_statement() {
    let mut app = query_fixture("PROD");
    app.input(Event::Paste("select  1 as x;".into()));
    key(&mut app, F(7));
    settle_with_timeout(&mut app, Duration::from_secs(15));
    assert_eq!(app.tab().editor.text(), "SELECT 1 AS x;");
    key(&mut app, F(8));
    settle_with_timeout(&mut app, Duration::from_secs(15));
    assert!(matches!(&app.dialog, Some(Dialog::Approve(review))
        if review.snapshot.sql == "SELECT 1 AS x;"));
    assert!(app.history.is_empty() && app.tab().query.session.is_none());
}

#[test]
fn rejects_analysis_for_a_replaced_or_changed_document() {
    use crate::sql_tools::{Output, Pending};
    for format in [false, true] {
        let mut app = query_fixture("PROD");
        app.input(Event::Paste("SELECT 1;".into()));
        let (reply, job) = tokio::sync::oneshot::channel();
        app.dialog = Some(Dialog::Sql(Pending {
            format,
            select_only: false,
            job,
            source: crate::sql_tools::review::Source::new(&app),
            style: None,
        }));
        let editor = &mut app.active().editor;
        if format {
            editor.revision += 1;
            reply
                .send(Ok(Output::Format {
                    formatted: "SELECT 2;".into(),
                    cursor: 0,
                }))
                .unwrap();
        } else {
            editor.document_id = uuid::Uuid::new_v4();
            reply
                .send(Ok(Output::Statement { start: 0, end: 9 }))
                .unwrap();
        }
        app.tick();
        assert_eq!(app.tab().editor.text(), "SELECT 1;");
        assert!(app.dialog.is_none() && !app.tab().editor.has_selection());
    }
}

fn review(app: &mut App) {
    app.input(Event::Key(KeyEvent::new(F(7), Mods::SHIFT)));
    assert!(matches!(app.dialog, Some(Dialog::SqlReview(_))));
}
#[test]
fn format_review_cancels_without_edits_and_rejects_stale_input() {
    use crate::sql_tools::review::Command as C;
    for change in 0..5 {
        let mut a = query_fixture("DEV");
        a.active().editor.insert("select  1;");
        review(&mut a);
        assert!(paint(&mut a, 80, 24).contains("SQL Formatter"));
        a.act(C::Apply);
        assert!(a.dialog.is_some());
        match change {
            0 => key(&mut a, Esc),
            1 => a.active().editor.select_all(),
            2 => a.sources[0].profile.database = "other".into(),
            3 => a.active().sqlcmd = true,
            _ => a.active().editor.document_id = uuid::Uuid::new_v4(),
        }
        a.act(C::Apply);
        assert!(a.dialog.is_none() && a.history.is_empty());
        assert_eq!(a.tab().editor.text(), "select  1;");
    }
}

#[test]
fn format_review_validates_pasted_styles_and_keeps_sqlcmd_paused() {
    let mut a = query_fixture("PROD");
    a.active().editor.insert("select 1;");
    review(&mut a);
    key(&mut a, Char('i'));
    a.input(Event::Paste(r#"{"lower":true,"sql":"DELETE"}"#.into()));
    key(&mut a, Enter);
    assert!(paint(&mut a, 80, 24).contains("Invalid or unsupported"));
    key(&mut a, Esc);
    key(&mut a, Char('i'));
    let mut style = crate::sql_tools::styles::Style::STANDARD;
    style.lower = true;
    a.input(Event::Paste(serde_json::to_string(&style).unwrap()));
    key(&mut a, Enter);
    assert!(paint(&mut a, 80, 24).contains("Keywords lower"));
    key(&mut a, Esc);
    a.active().sqlcmd = true;
    a.act(ReviewFormat);
    assert!(a.dialog.is_none() && a.history.is_empty());
    assert_eq!(a.tab().editor.text(), "select 1;");
}

#[test]
#[ignore = "requires the current ScriptDom helper"]
fn scriptdom_format_review_selection_preserves_literals_comments_and_mixed_endings() {
    use crate::sql_tools::review::Command as C;
    let mut a = query_fixture("PROD");
    let selection = "select  N'Å🌳\r\nB' as x -- keep\n, 123 as y from dbo.T;";
    let sql = format!("-- keep prefix\n{selection}\r\nselect 3;");
    a.active().editor = crate::editor::Editor::new(&sql);
    key(&mut a, Down);
    let start = "-- keep prefix\n".len();
    assert!(
        a.active()
            .editor
            .select_statement(start..start + selection.replace("\r\n", "\n").chars().count())
    );
    review(&mut a);
    settle_with_timeout(&mut a, Duration::from_secs(15));
    key(&mut a, Enter);
    assert_eq!(a.tab().editor.file_text(), sql);
    let preview = paint(&mut a, 80, 24);
    assert!(preview.contains("Enter Apply"), "{preview}");
    click(&mut a, C::View);
    key(&mut a, Enter);
    assert_eq!(a.tab().editor.file_text(), sql);
    assert!(paint(&mut a, 80, 24).contains("Before | After"));
    click(&mut a, C::Apply);
    let selected = a.tab().editor.selected().unwrap();
    assert!(selected.contains("SELECT N'Å🌳\r\nB' AS x -- keep\n,"));
    assert_eq!(
        a.tab().editor.file_text(),
        sql.replace(selection, &selected)
    );
    ctrl(&mut a, 'z');
    assert_eq!(a.tab().editor.file_text(), sql);
    assert!(a.tab().query.session.is_none() && a.tab().saving.is_none() && a.history.is_empty());
}

#[test]
#[ignore = "requires the current ScriptDom helper"]
fn scriptdom_format_current_statement_is_an_edit_only() {
    let mut a = query_fixture("PROD");
    let sql = "select N'🌳';\nselect  a, b from dbo.T;\nselect  3;";
    a.active().editor = crate::editor::Editor::new(sql);
    key(&mut a, Down);
    review(&mut a);
    key(&mut a, Char('r'));
    key(&mut a, Tab);
    key(&mut a, Tab);
    settle_with_timeout(&mut a, Duration::from_secs(15));
    let preview = paint(&mut a, 80, 24);
    assert!(
        preview.contains("Expanded") && preview.contains("Enter Apply"),
        "{preview}"
    );
    key(&mut a, Enter);
    assert!(a.dialog.is_none());
    assert_eq!(a.tab().editor.caret().row, 1);
    let edited = a.tab().editor.file_text();
    assert!(
        edited.starts_with("select N'🌳';\nSELECT a,\n") && edited.ends_with("\nselect  3;"),
        "{edited}"
    );
    ctrl(&mut a, 'z');
    assert_eq!(a.tab().editor.file_text(), sql);
    assert!(a.tab().query.session.is_none() && a.tab().saving.is_none() && a.history.is_empty());
}

#[test]
#[ignore = "requires the current ScriptDom helper"]
fn scriptdom_style_matrix_and_standard_parity() {
    use crate::sql_tools::{Operation, Output, Worker, styles::Style};
    let mut w = Worker::default();
    let sql = "select a as x, bbb as y from dbo.t as a join dbo.t as b on a.id=b.id where a.b=1 and b.c=2 or b.d=3;";
    let Output::Format {
        formatted: standard,
        ..
    } = w
        .submit(Operation::Format, sql.into(), 0..0)
        .blocking_recv()
        .unwrap()
        .unwrap()
    else {
        panic!()
    };
    for n in 0..24 {
        let style = Style {
            lower: n & 1 != 0,
            columns: n & 2 != 0,
            leading: n & 4 != 0,
            indent: [4, 2, 0][n / 8],
            ..Style::STANDARD
        };
        let Output::Styled {
            formatted,
            style: actual,
            ..
        } = w
            .styled(sql.into(), 0..0, 0, style)
            .blocking_recv()
            .unwrap()
            .unwrap()
        else {
            panic!()
        };
        assert_eq!(actual, style);
        if n == 0 {
            assert_eq!(formatted, standard)
        }
        assert!(formatted.starts_with(if style.lower { "select" } else { "SELECT" }));
        assert!(formatted.contains(if style.lower { "join" } else { "JOIN" }));
    }
}
