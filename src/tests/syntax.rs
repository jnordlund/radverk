use super::*;
use crate::syntax::Command::*;
use crate::{editor::Editor, syntax::Diagnostic};
use ratatui::style::Modifier;

const SQL: &str = "SELECT N'🌲', FROM a;\nGO\nSELECT FROM b;";

#[test]
fn marks_unicode_columns_and_navigates_without_changing_sql_or_server_messages() {
    let mut app = query_fixture("PROD");
    app.active().editor.insert(SQL);
    app.active().query.messages = "Server error".into();
    app.poll_syntax(Instant::now());
    app.syntax.errors = vec![
        Diagnostic {
            line: 1,
            column: 14,
            message: "Unexpected FROM".into(),
        },
        Diagnostic {
            line: 3,
            column: 8,
            message: "Unexpected FROM again".into(),
        },
    ];
    let mut term = Terminal::new(TestBackend::new(80, 24)).unwrap();
    term.draw(|frame| ui::draw(frame, &mut app)).unwrap();
    let area = find(&app, Editor);
    let cell = &term.backend().buffer()[(area.x + 14, area.y)];
    assert_eq!(cell.symbol(), "F");
    assert!(cell.modifier.contains(Modifier::UNDERLINED));
    let revision = app.tab().editor.revision;
    click(&mut app, SyntaxJump(1));
    let second = SQL.chars().count() - "FROM b;".len();
    assert_eq!(app.tab().editor.range(), second..second);
    for (key, offset) in [('n', 13), ('p', second)] {
        app.input(Event::Key(KeyEvent::new(Char(key), Mods::ALT)));
        assert_eq!(app.tab().editor.range(), offset..offset);
    }
    paint(&mut app, 80, 24);
    click(&mut app, SyntaxDetails);
    assert!(paint(&mut app, 80, 24).contains("Line 3, column 8"));
    key(&mut app, Esc);
    assert_eq!(app.tab().editor.text(), SQL);
    assert_eq!(app.tab().editor.revision, revision);
    assert_eq!(app.tab().query.messages, "Server error");
    assert!(app.tab().query.session.is_none() && app.history.is_empty());
    ctrl(&mut app, 'z');
    app.poll_syntax(Instant::now());
    assert!(app.tab().editor.text().is_empty() && app.syntax.errors.is_empty());
}

#[test]
fn syntax_can_be_disabled_from_the_palette_and_pauses_for_sqlcmd() {
    let mut app = query_fixture("DEV");
    app.active().editor = Editor::new(SQL);
    let now = Instant::now();
    app.poll_syntax(now);
    ctrl(&mut app, 'p');
    app.input(Event::Paste("disable live syntax".into()));
    key(&mut app, Enter);
    app.poll_syntax(now);
    assert_eq!(app.syntax.timeout(now), Duration::MAX);
    paint(&mut app, 80, 24);
    click(&mut app, ToggleSyntax);
    app.poll_syntax(now);
    assert!(app.syntax.timeout(now) < Duration::MAX);
    app.act(ToggleSqlcmd);
    app.poll_syntax(now);
    assert_eq!(app.syntax.timeout(now), Duration::MAX);
}

#[test]
#[ignore = "requires the current ScriptDom helper"]
fn scriptdom_offline_invalid_then_corrected_batches() {
    let mut app = App::new();
    app.act(New);
    for text in [
        SQL,
        "SELECT N'🌲';\nGO\nSELECT * FROM dbo.NoConnectionNeeded;",
    ] {
        ctrl(&mut app, 'a');
        app.input(Event::Paste(text.into()));
        let now = Instant::now();
        app.poll_syntax(now);
        assert!(app.syntax.errors.is_empty());
        let ready = now + Duration::from_secs(1);
        app.poll_syntax(ready);
        while app.syntax.timeout(ready) != Duration::MAX {
            assert!(now.elapsed() < Duration::from_secs(15));
            std::thread::sleep(Duration::from_millis(10));
            app.poll_syntax(ready);
        }
        assert_eq!(app.syntax.status, None);
        let locations: Vec<_> = app
            .syntax
            .errors
            .iter()
            .map(|e| (e.line, e.column))
            .collect();
        if text == SQL {
            assert_eq!(locations, [(1, 14), (3, 8)]);
            assert!(app.syntax.errors[0].message.contains("FROM"));
        } else {
            assert!(locations.is_empty());
        }
        assert_eq!(app.tab().editor.text(), text);
    }
    ctrl(&mut app, 'z');
    assert_eq!(app.tab().editor.text(), SQL);
}

#[test]
fn local_diagnostic_counts_follow_revisions_and_session_delay() {
    let mut a = App::new();
    let now = Instant::now();
    a.act(SyntaxDelay);
    a.poll_syntax(now);
    assert_eq!(a.syntax.timeout(now), Duration::from_millis(800));
    a.syntax.errors.push(Diagnostic {
        line: 1,
        column: 1,
        message: "Unexpected token".into(),
    });
    assert_eq!(a.syntax.count(a.tab()), 1);
    a.active().editor.insert("x");
    assert_eq!(a.syntax.count(a.tab()), 0);
    a.act(SyntaxDetails);
    assert!(a.dialog.is_none());
}

#[test]
#[ignore = "requires the current ScriptDom helper"]
fn scriptdom_quick_fix_needs_a_draw_and_a_fresh_revision() {
    use crate::sql_tools::review::Command as C;
    let sql = "select N'🌲, FROM', /* comment */ from dbo.T;";
    for change in 0..3 {
        let mut a = query_fixture("PROD");
        a.active().editor.insert(sql);
        let now = Instant::now();
        a.poll_syntax(now);
        let ready = now + Duration::from_secs(1);
        while a.syntax.timeout(ready) != Duration::MAX {
            a.poll_syntax(ready);
            assert!(now.elapsed() < Duration::from_secs(15));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(a.syntax.errors.len(), 1);
        a.act(SyntaxDetails);
        settle_with_timeout(&mut a, Duration::from_secs(15));
        a.act(C::Apply);
        assert_eq!(a.tab().editor.text(), sql);
        let screen = paint(&mut a, 80, 24);
        assert!(screen.contains("F Quick Fix"), "{screen}");
        if change == 2 {
            click(&mut a, C::Ask);
            assert!(
                a.tab()
                    .editor
                    .selected()
                    .unwrap()
                    .starts_with("-- Explain this local")
            );
            assert!(a.notice.contains("Nothing shared"));
            continue;
        }
        if change == 1 {
            // A fresh revision invalidates even byte-identical text.
            a.active().editor.revision += 1;
        }
        click(&mut a, C::Apply);
        assert!(a.dialog.is_none());
        if change == 0 {
            assert_eq!(a.tab().editor.text(), sql.replace(", /*", " /*"));
            a.poll_syntax(Instant::now());
            assert!(a.syntax.errors.is_empty() && a.syntax.checking());
            ctrl(&mut a, 'z');
        }
        assert_eq!(a.tab().editor.text(), sql);
        assert!(
            a.tab().query.session.is_none() && a.history.is_empty() && a.tab().saving.is_none()
        );
    }
}
