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
    let editor = &app.tab().editor;
    let document = (editor.document_id, editor.revision);
    let response = |output, range| {
        Dialog::Sql(Pending {
            format: matches!(output, Output::Format { .. }),
            document,
            range,
            job: {
                let (tx, rx) = tokio::sync::oneshot::channel();
                tx.send(Ok(output)).unwrap();
                rx
            },
        })
    };

    for (a, b) in [(start, start), (0, 2), (start, usize::MAX)] {
        app.dialog = Some(response(
            Output::Statement { start: a, end: b },
            start..start,
        ));
        app.tick();
        assert!(app.dialog.is_none() && app.tab().query.session.is_none());
        assert!(!app.tab().editor.has_selection());
    }
    app.dialog = Some(response(Output::Statement { start, end }, start..start));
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
        start..end,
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
        let editor = &app.tab().editor;
        let (reply, job) = tokio::sync::oneshot::channel();
        app.dialog = Some(Dialog::Sql(Pending {
            format,
            job,
            range: editor.range(),
            document: (editor.document_id, editor.revision),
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
