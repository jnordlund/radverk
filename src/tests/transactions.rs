use super::*;
use radverk::db::execution::{Mode, Session, Transaction::*};

fn offline_session(app: &App) -> Session {
    Session::with_login(app.sources[0].profile.clone(), |_| {
        Err("No SQL in this test".into())
    })
}

#[test]
fn transaction_shortcuts_and_review_require_separate_unmodified_presses() {
    use crossterm::event::KeyEventKind::{Press, Release, Repeat};
    let ignored = |app: &mut App, code: char| {
        app.input(Event::Paste(code.to_string()));
        for (kind, mods) in [
            (Repeat, Mods::NONE),
            (Release, Mods::NONE),
            (Press, Mods::CONTROL),
            (Press, Mods::ALT),
            (Press, Mods::SHIFT),
        ] {
            app.input(Event::Key(KeyEvent::new_with_kind(Char(code), mods, kind)));
        }
    };
    let mut app = query_fixture("PROD");
    app.act(Editor);
    key(&mut app, F(12));
    ignored(&mut app, 'b');
    assert!(matches!(app.dialog, Some(Dialog::Transactions(()))));
    key(&mut app, Char('b'));
    assert!(paint(&mut app, 80, 24).contains("y  Begin"));
    ignored(&mut app, 'y');
    assert!(matches!(app.dialog, Some(Dialog::Approve(_))));
    key(&mut app, Enter);
    assert!(app.dialog.is_none() && app.tab().query.session.is_none());
    assert!(app.tab().editor.text().is_empty() && app.history.is_empty());
}

#[test]
fn begin_uses_the_editor_tab_and_never_sends_its_selected_text() {
    for env in ["DEV", "PROD"] {
        let mut app = query_fixture(env);
        app.sources[0].login = |_| Err("Unexpected login".into());
        app.sources.push(query_fixture("LOCAL").sources.remove(0));
        app.select_target(1);
        app.active().query.database = Some("other_db".into());
        app.active().editor.insert("SELECT 79;");
        ctrl(&mut app, 'a');
        paint(&mut app, 80, 24);
        click(&mut app, Transactions);
        let screen = paint(&mut app, 80, 24);
        assert!(screen.contains("No open transaction") && !screen.contains("c Commit"));
        click(&mut app, ReviewTransaction(Begin));
        key(&mut app, Char('y'));
        let screen = paint(&mut app, 80, 24);
        assert!(screen.contains(&format!("{env} · fixture · 127.0.0.1:1433 / other_db")));
        assert!(screen.contains("Tab 1 ·") && screen.contains("BEGIN TRANSACTION;"));
        let Some(Dialog::Approve(review)) = &app.dialog else {
            panic!()
        };
        assert_eq!(review.snapshot.sql, Begin.sql());
        assert!(review.snapshot.selection.is_none());
        app.input(Event::Paste("y".into()));
        ctrl(&mut app, 'y');
        paint(&mut app, 79, 24);
        key(&mut app, Char('y'));
        paint(&mut app, 80, 24);
        key(&mut app, Enter);
        assert!(app.dialog.is_none() && app.tab().query.session.is_none());
        assert_eq!(app.tab().editor.selected().as_deref(), Some("SELECT 79;"));
        assert!(app.history.is_empty());
    }
}

#[test]
fn rollback_review_replaces_the_transaction_menu_click_targets() {
    let mut app = query_fixture("PROD");
    app.active().query.session = Some(offline_session(&app));
    app.active().query.transaction = true;
    key(&mut app, F(12));
    paint(&mut app, 80, 24);
    let rollback = find(&app, ReviewTransaction(Rollback));
    click(&mut app, ReviewTransaction(Rollback));

    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("Rollback transaction") && screen.contains("y  Rollback"));
    assert!(
        !app.hits
            .iter()
            .any(|(_, a)| matches!(a, ReviewTransaction(_)))
    );
    // A second click in the same position must not approve the rollback.
    mouse(&mut app, Mouse::Down(L), rollback.x, rollback.y);
    assert!(matches!(app.dialog, Some(Dialog::Approve(_))));
    assert!(app.tab().query.run.is_none() && app.tab().query.transaction);
}

#[test]
fn transaction_approval_rejects_changed_tab_session_database_and_state() {
    for change in 0..5 {
        let mut app = query_fixture("PROD");
        app.active().query.session = Some(offline_session(&app));
        app.active().query.transaction = true;
        key(&mut app, F(12));
        let screen = paint(&mut app, 80, 24);
        assert!(screen.contains("r Rollback") && !screen.contains("b Begin"));
        key(&mut app, Char('c'));
        assert!(paint(&mut app, 80, 24).contains("y  Commit"));
        match change {
            0 => app.active().id = uuid::Uuid::new_v4(),
            1 => app.active().query.session = Some(offline_session(&app)),
            2 => app.active().query.database = Some("new_db".into()),
            3 => app.active().query.transaction = false,
            _ => app.active().query.lost = true,
        }
        key(&mut app, Char('y'));
        assert!(app.notice.contains("changed"));
        assert!(app.tab().query.run.is_none() && app.history.is_empty());
    }
}

#[test]
fn failed_begin_never_retries_or_reports_an_open_transaction() {
    let mut app = query_fixture("DEV");
    app.sources[0].login = |_| Err("Synthetic login failure".into());
    app.act(ReviewTransaction(Begin));
    paint(&mut app, 80, 24);
    key(&mut app, Char('y'));
    assert!(app.tab().transaction_state().actions().is_empty());
    settle(&mut app);
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("F12 TX · Closed") && screen.contains("No SQL sent"));
    assert!(!app.tab().query.transaction && app.history.is_empty());
    app.act(ReviewTransaction(Begin));
    assert!(app.dialog.is_none());
}

#[test]
fn transaction_actions_never_connect_to_resolve_missing_or_separate_sessions() {
    let mut app = query_fixture("DEV");
    app.sources[0].login = |_| Err("Unexpected login".into());
    for action in [Commit, Rollback] {
        app.act(ReviewTransaction(action));
        assert!(app.dialog.is_none());
    }
    for mode in [Mode::Estimate, Mode::Profile, Mode::Run] {
        app.active().query.mode = mode;
        app.active().preview = mode == Mode::Run;
        assert!(app.tab().transaction_state().actions().is_empty());
    }
    app.active().preview = false;
    app.active().query.transaction = true;
    assert!(paint(&mut app, 80, 24).contains("F12 TX · Unknown"));
    for action in [Begin, Commit, Rollback] {
        app.act(ReviewTransaction(action));
        assert!(app.dialog.is_none() && app.tab().query.session.is_none());
    }
    let mut demo = App::new();
    key(&mut demo, F(12));
    assert!(demo.dialog.is_none());
}
