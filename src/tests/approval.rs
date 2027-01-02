use super::*;

#[test]
fn review_preserves_line_endings_in_whole_scripts_and_reverse_selections() {
    let mut app = query_fixture("PROD");
    let chosen = "SELECT N'Å🌲\r\nB\nC';\r\n";
    let sql = format!("-- prefix\n{chosen}SELECT 2;");
    app.active().editor = crate::editor::Editor::new(&sql);
    key(&mut app, F(5));
    assert!(matches!(&app.dialog, Some(Dialog::Approve(r))
        if r.snapshot.sql == sql && r.snapshot.selection.is_none()));
    key(&mut app, Esc);
    for _ in 0..4 {
        key(&mut app, Down);
    }
    for _ in 0..3 {
        app.input(Event::Key(KeyEvent::new(Up, Mods::SHIFT)));
    }
    assert_eq!(app.tab().editor.selected().as_deref(), Some(chosen));
    for f in [5, 9, 10, 11] {
        key(&mut app, F(f));
        assert!(matches!(&app.dialog, Some(Dialog::Approve(r))
            if r.snapshot.sql == chosen && r.snapshot.selection == Some((2, 1))));
        key(&mut app, Esc);
    }
    assert!(app.tab().query.session.is_none());
}

#[test]
fn demo_warning_and_confirmation_follow_the_tab_not_the_selected_connection() {
    for (index, (env, server)) in demo::TARGETS.into_iter().enumerate() {
        let mut app = App::new();
        app.active().target = index;
        let prod = env == Environment::Prod;
        app.select_target(demo::target(if prod {
            Environment::Dev
        } else {
            Environment::Prod
        }));
        let screen = paint(&mut app, 160, 46);
        assert!(screen.contains(&format!("{env} / Demo")));
        assert_eq!(screen.contains("active.sql PROD"), prod);
        key(&mut app, F(5));
        assert_eq!(matches!(app.dialog, Some(Dialog::Prod(_))), prod);
        if prod {
            assert!(paint(&mut app, 120, 34).contains(&format!("{server} / Demo · PROD")));
            key(&mut app, Esc);
            assert!(app.history.is_empty());
        } else {
            assert_eq!(app.history[0].environment, env);
        }
    }
}

#[test]
fn double_click_and_keyboard_preview_do_not_bypass_prod_on_rerun() {
    let mut a = App::new();
    a.act(Editor);
    ctrl(&mut a, 'a');
    a.act(Target(demo::target(Environment::Prod)));
    for by_mouse in [true, false] {
        a.act(Focus(Pane::Objects));
        paint(&mut a, 120, 34);
        let count = a.tabs.len();
        if by_mouse {
            click(&mut a, Table(0));
            paint(&mut a, 120, 34);
            click(&mut a, Table(0))
        } else {
            key(&mut a, Char('v'))
        }
        assert_eq!(a.tabs.len(), count + 1);
        assert!(a.dialog.is_none() && a.tab().preview);
        assert_eq!(a.tab().grid.rows.len(), 100);
        assert_eq!(a.tab().editor.text(), demo::preview(0));
        key(&mut a, F(5));
        key(&mut a, F(5));
        assert!(matches!(&a.dialog,Some(Dialog::Prod(sql)) if sql==&demo::preview(0)));
        assert!(paint(&mut a, 80, 24).contains("prod-sql / Demo"));
        key(&mut a, Enter);
        assert!(a.tab().preview);
        key(&mut a, F(5));
        paint(&mut a, 80, 24);
        click(&mut a, Confirm);
        assert!(!a.tab().preview);
        a.act(Switch(0));
        assert_eq!(a.tab().editor.selected().unwrap(), demo::SAMPLE);
    }
}

#[test]
fn live_prod_requires_current_selection_and_target() {
    let mut app = query_fixture("PROD");
    app.input(Event::Paste("SELECT 999;\nSELECT 1;".into()));
    paint(&mut app, 120, 34);
    let rect = find(&app, Editor);
    mouse(&mut app, Mouse::Down(L), rect.x, rect.y + 1);
    mouse(&mut app, Mouse::Drag(L), rect.x + 9, rect.y + 1);
    mouse(&mut app, Mouse::Up(L), rect.x + 9, rect.y + 1);
    assert_eq!(app.tab().editor.selected().as_deref(), Some("SELECT 1;"));
    for by_mouse in [true, false] {
        paint(&mut app, 80, 24);
        if by_mouse {
            click(&mut app, Run)
        } else {
            key(&mut app, F(5))
        }
        let screen = paint(&mut app, 80, 24);
        assert!(screen.contains("127.0.0.1:1433 / radverk_test"));
        assert!(
            matches!(&app.dialog,Some(Dialog::Approve(a)) if a.snapshot.sql=="SELECT 1;" && a.snapshot.selection==Some((2,1)))
        );
        key(&mut app, F(5));
        ctrl(&mut app, 'y');
        assert!(matches!(app.dialog, Some(Dialog::Approve(_))));
        key(&mut app, Enter);
        assert!(app.dialog.is_none() && app.tab().query.session.is_none());
    }
    app.act(Run);
    paint(&mut app, 80, 24);
    app.active().query.database = Some("another".into());
    key(&mut app, Char('y'));
    assert!(app.notice.contains("changed") && app.tab().query.session.is_none());
    app.act(Run);
    paint(&mut app, 80, 24);
    app.active().editor.insert("SELECT 2;");
    app.act(Confirm);
    assert!(app.tab().query.session.is_none());
    app.active().preview = true;
    app.act(Run);
    assert!(matches!(app.dialog, Some(Dialog::Approve(_))));
    app.act(Dismiss);
    assert!(app.tab().preview && app.tab().query.session.is_none());
}

#[test]
fn prod_review_pins_the_destination_and_reaches_the_last_display_line() {
    let mut app = query_fixture("PROD");
    app.sources[0].profile.name = "profile".repeat(12);
    let sql = format!(
        "SELECT\t1;\n--{}\n{}SELECT 909;",
        "語".repeat(90),
        "-- check\n".repeat(70_000)
    );
    app.active().editor = crate::editor::Editor::new(&sql);
    key(&mut app, F(5));
    let preparing = paint(&mut app, 80, 24);
    assert!(preparing.contains("Preparing SQL") && !preparing.contains("Run SQL"));
    key(&mut app, Char('y'));
    assert!(app.tab().query.session.is_none() && app.dialog.is_some());
    settle(&mut app);
    let start = paint(&mut app, 80, 24);
    assert!(start.contains("SELECT⇥1;") && start.contains("↳ "));
    assert!(start.contains("1–13 / 70005"));
    key(&mut app, PageDown);
    assert!(paint(&mut app, 80, 24).contains("14–26 / 70005"));
    click(&mut app, ScrollReview(-13));
    assert!(paint(&mut app, 80, 24).contains("1–13 / 70005"));
    mouse(&mut app, Mouse::ScrollDown, 30, 10);
    assert!(paint(&mut app, 80, 24).contains("3–15 / 70005"));
    click(&mut app, ScrollReview(isize::MAX));
    assert!(paint(&mut app, 80, 24).contains("70005 / 70005"));
    for (w, h) in [(80, 24), (120, 34), (80, 24)] {
        key(&mut app, End);
        let end = paint(&mut app, w, h);
        assert!(end.contains("127.0.0.1:1433 / radverk_test") && end.contains("Entire script"));
        assert!(end.contains("SELECT 909;") && end.contains("70005 / 70005"));
    }
    key(&mut app, Home);
    assert_eq!(paint(&mut app, 80, 24), start);
    key(&mut app, Esc);
    assert!(app.dialog.is_none() && app.tab().query.session.is_none() && app.history.is_empty());
}

#[test]
fn profile_color_follows_the_tab_and_keeps_the_prod_warning() {
    use radverk::storage::ProfileColor;
    use ratatui::style::Color::Rgb;
    let mut app = query_fixture("PROD");
    app.sources[0].profile.color = Some(ProfileColor(3, 210, 140));
    let mut dev = query_fixture("DEV").sources.remove(0);
    dev.profile.color = Some(ProfileColor(170, 130, 250));
    app.sources.push(dev);
    app.select_target(1);
    assert!(paint(&mut app, 160, 46).contains("untitled PROD"));
    app.act(Focus(Pane::Editor));
    for (width, height) in [(80, 24), (120, 34)] {
        let mut term = Terminal::new(TestBackend::new(width, height)).unwrap();
        term.draw(|f| ui::draw(f, &mut app)).unwrap();
        let buffer = term.backend().buffer();
        let header = &buffer.content[..width as usize];
        let marker = header.iter().position(|c| c.symbol() == "◆").unwrap();
        assert_eq!(header[marker].fg, Rgb(3, 210, 140));
        assert!(
            header[marker + 2..marker + 6]
                .iter()
                .all(|c| c.fg == Rgb(255, 123, 128))
        );
        if width >= 100 {
            for (y, color) in [(1, Rgb(3, 210, 140)), (2, Rgb(170, 130, 250))] {
                assert_eq!(buffer[(4, y)].symbol(), "◆");
                assert_eq!(buffer[(4, y)].fg, color);
            }
        }
    }
    app.active().editor.insert("SELECT 1;");
    key(&mut app, F(5));
    assert!(paint(&mut app, 80, 24).contains("Confirm SQL · PROD"));
}

#[test]
fn prod_tab_stays_red_and_moving_an_identical_selection_invalidates_approval() {
    let mut app = query_fixture("PROD");
    app.active().editor = crate::editor::Editor::new("SELECT 1;\nSELECT 1;");
    let select = |app: &mut App, row| {
        app.active().editor.click(0, row, false);
        app.active().editor.click(9, row, true);
        assert_eq!(app.tab().editor.selected().as_deref(), Some("SELECT 1;"));
    };
    select(&mut app, 0);
    let mut term = Terminal::new(TestBackend::new(80, 24)).unwrap();
    term.draw(|f| ui::draw(f, &mut app)).unwrap();
    let header = &term.backend().buffer().content[..80];
    let text: String = header.iter().map(|cell| cell.symbol()).collect();
    let pos = text.chars().take_while(|c| *c != 'P').count();
    assert!(text.contains("PROD / radverk_test") && text.contains("Run selection F5"));
    assert!(
        header[pos..pos + 4]
            .iter()
            .all(|c| c.fg == ratatui::style::Color::Rgb(255, 123, 128))
    );
    key(&mut app, F(5));
    assert!(paint(&mut app, 80, 24).contains("Selection from line 1, column 1"));
    select(&mut app, 1);
    key(&mut app, Char('y'));
    assert!(app.notice.contains("changed") && app.tab().query.session.is_none());
}

#[test]
fn prod_review_waits_for_sql_even_when_the_target_fills_the_page() {
    let mut app = query_fixture("PROD");
    app.sources[0].profile.name = "x".repeat(1400);
    app.input(Event::Paste("SELECT 17;".into()));
    key(&mut app, F(5));
    let first = paint(&mut app, 80, 24);
    assert!(first.contains("Scroll to review SQL") && !first.contains("y  Run SQL"));
    key(&mut app, Char('y'));
    assert!(app.dialog.is_some() && app.tab().query.session.is_none());
    key(&mut app, End);
    let last = paint(&mut app, 80, 24);
    assert!(
        last.contains("radverk_test") && last.contains("SELECT 17;") && last.contains("y  Run SQL")
    );
    key(&mut app, Enter);
    assert!(app.dialog.is_none() && app.tab().query.session.is_none());
}

#[test]
fn prod_review_needs_a_visible_page_and_sends_the_original_text() {
    use radverk::db::execution::Session;
    let mut app = query_fixture("PROD");
    let session = Session::with_login(app.sources[0].profile.clone(), |_| {
        Err("Synthetic login stopped".into())
    });
    app.active().query.session = Some(session);
    let sql = format!("SELECT\tN'{}';", "å".repeat(200));
    app.active().editor = crate::editor::Editor::new(&sql);
    key(&mut app, F(5));
    assert!(paint(&mut app, 80, 24).contains("y  Run SQL"));
    app.input(Event::Resize(79, 24));
    assert!(paint(&mut app, 79, 24).contains("Resize"));
    key(&mut app, Char('y'));
    assert!(app.dialog.is_some() && app.tab().query.run.is_none());
    app.input(Event::Resize(80, 24));
    paint(&mut app, 80, 24);
    app.input(Event::Paste("y".into()));
    assert!(app.dialog.is_some() && app.tab().query.run.is_none());
    click(&mut app, Confirm);
    assert_eq!(app.tab().last_sql, sql);
}

#[test]
fn prod_review_ignores_pasted_repeated_and_released_confirmation() {
    use crossterm::event::KeyEventKind;

    let mut app = query_fixture("PROD");
    app.sources[0].login = |_| Err("Unexpected SQL request".into());
    app.active().editor.insert("SELECT 1;");
    key(&mut app, F(5));
    assert!(paint(&mut app, 80, 24).contains("y  Run SQL"));
    app.input(Event::Paste("y\r\n".into()));
    for kind in [KeyEventKind::Repeat, KeyEventKind::Release] {
        app.input(Event::Key(KeyEvent::new_with_kind(
            Char('y'),
            Mods::empty(),
            kind,
        )));
    }
    assert!(matches!(app.dialog, Some(Dialog::Approve(_))));
    assert!(app.tab().query.session.is_none() && app.history.is_empty());
    key(&mut app, Enter);
    assert!(app.dialog.is_none() && app.tab().query.session.is_none());
}

#[test]
fn prod_dispatches_only_after_explicit_approval() {
    use radverk::db::execution::Session;
    for by_mouse in [true, false] {
        let mut app = query_fixture("PROD");
        let (tx, rx) = std::sync::mpsc::channel();
        let session = Session::with_login(app.sources[0].profile.clone(), move |_| {
            tx.send(()).unwrap();
            Err("Synthetic login stopped before network access".into())
        });
        app.active().query.session = Some(session);
        app.input(Event::Paste("SELECT 1;".into()));
        key(&mut app, F(5));
        paint(&mut app, 80, 24);
        click(&mut app, Dismiss);
        assert!(app.tab().query.run.is_none());
        key(&mut app, F(5));
        paint(&mut app, 80, 24);
        assert!(rx.try_recv().is_err() && app.tab().query.run.is_none());
        if by_mouse {
            click(&mut app, Confirm);
        } else {
            key(&mut app, Char('y'));
        }
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(app.tab().last_sql, "SELECT 1;");
        assert!(app.dialog.is_none() && app.tab().query.run.is_some());
    }
}

#[test]
fn lost_session_preserves_last_target_and_blocks_replay_before_prod_confirmation() {
    use radverk::db::execution::{Event as Sql, Outcome, Report};
    use radverk::grid::Column;
    let mut app = query_fixture("PROD");
    app.input(Event::Paste("SELECT 42;".into()));
    app.active().query.database = Some("radverk_alt".into());
    app.active().query.transaction = true;
    for name in ["Complete", "InProgress"] {
        app.active()
            .apply_event(Sql::Columns(vec![Column::new(name, "int", 12)]));
    }
    app.active().query.scroll = 12;
    app.active().apply_event(Sql::Finished(Report {
        diagnostics: vec![],
        origin: None,
        login_failed: false,
        errors: vec![],
        outcome: Outcome::Disconnected,
        database: "radverk_test".into(),
        transaction: false,
        partial: false,
        messages: "Session lost · Outcome unknown.".into(),
    }));
    assert_eq!(app.tab().query.database.as_deref(), Some("radverk_alt"));
    assert!(!app.tab().query.transaction);
    assert!(paint(&mut app, 80, 24).contains("F12 TX · Unknown"));
    assert!(app.tab().transaction_state().actions().is_empty());
    assert!(app.tab().grid.messages);
    assert_eq!(app.tab().query.scroll, 0);
    assert!(!app.tab().grid.partial);
    assert!(app.tab().query.sets[1].partial);
    for _ in 0..2 {
        app.act(Run);
        assert!(app.dialog.is_none() && app.tab().query.run.is_none());
        assert!(app.notice.contains("new tab"));
        assert_eq!(app.tab().status, Status::Disconnected);
    }
    assert!(app.history.is_empty());
    app.act(New);
    app.input(Event::Paste("SELECT 1;".into()));
    key(&mut app, F(5));
    assert!(matches!(app.dialog, Some(Dialog::Approve(_))));
}

#[test]
fn demo_rejects_custom_sql_without_showing_unrelated_rows() {
    for sql in [
        "SELECT 1 AS x",
        "SELECT 1 -- dbo.Users",
        "SELECT 'dbo.Wide'",
        "SELECT * FROM dbo.Wide WHERE Id = 1",
        "SELECT * FROM dbo.Wide; SELECT 1",
        "SELECT TOP (1) * FROM [dbo].[Accounts]",
    ] {
        let mut app = App::new();
        app.active().editor = crate::editor::Editor::new(sql);
        key(&mut app, F(5));
        assert!(app.tab().grid.rows.is_empty(), "{sql}");
        assert!(!app.tab().query_running() && app.export_error().is_some());
        app.notice.clear();
        assert!(paint(&mut app, 80, 24).contains("Demo supports only sample queries"));
        assert_eq!(app.history[0].outcome, "Unsupported SQL");
        assert_eq!(app.tab().editor.text(), sql);
    }
}

#[test]
fn demo_reruns_only_the_builtin_preview_for_each_table() {
    for table in 0..demo::TABLES.len() {
        let mut app = App::new();
        app.execute_demo(demo::preview(table));
        assert!(!app.tab().query_running());
        assert_eq!(app.tab().grid.rows.len(), 100);
        assert_eq!(app.tab().grid.cols[1].name, demo::schema(table)[1].name);
        assert_eq!(app.tab().grid.cols.len(), demo::schema(table).len());
    }
}
