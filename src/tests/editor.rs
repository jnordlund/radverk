use super::*;

#[test]
fn editor_shortcuts_and_paste_never_switch_panels() {
    let mut a = App::new();
    key(&mut a, Char('n'));
    for c in "select 12345q/?".chars() {
        key(&mut a, Char(c))
    }
    a.input(Event::Paste("\nq/?12345".into()));
    assert_eq!(a.tab().editor.text(), "select 12345q/?\nq/?12345");
    assert_eq!(a.focus, Pane::Editor);
    key(&mut a, Esc);
    key(&mut a, Char('?'));
    assert!(paint(&mut a, 80, 24).contains("Help"));
    key(&mut a, Esc);
    assert!(a.dialog.is_none() && !a.quit);
    key(&mut a, Char('q'));
    key(&mut a, Enter);
    assert!(!a.quit);
}

#[test]
fn unbound_alt_characters_neither_edit_sql_nor_trigger_navigation() {
    let sql = "SELECT 42;";
    for (editing, selected) in [(true, true), (true, false), (false, false)] {
        let mut app = App::new();
        app.act(New);
        app.input(Event::Paste(sql.into()));
        if selected {
            ctrl(&mut app, 'a');
        }
        if !editing {
            key(&mut app, Esc);
        }
        let revision = app.tab().editor.revision;
        let range = app.tab().editor.range();
        for c in ['q', '?', 'c', 'z', 'h', ' ', '6', 'Å'] {
            for mods in [Mods::ALT, Mods::ALT | Mods::SHIFT] {
                app.input(Event::Key(KeyEvent::new(Char(c), mods)));
                assert_eq!(app.tab().editor.text(), sql);
                assert_eq!(app.tab().editor.range(), range);
                assert_eq!(app.tab().editor.revision, revision);
                assert_eq!(app.editing, editing);
                assert!(app.dialog.is_none() && !app.quit && !app.maximized);
                assert!(app.history.is_empty() && app.tab().saving.is_none());
                assert!(app.notice.contains("Esc"));
            }
        }
    }
}

#[test]
fn merged_escape_and_digit_navigate_without_editing_sql() {
    for digit in '0'..='5' {
        let mut app = App::new();
        app.act(New);
        app.input(Event::Paste("SELECT 12345;".into()));
        let revision = app.tab().editor.revision;
        let mut separate = App::new();
        separate.act(New);
        key(&mut separate, Esc);
        key(&mut separate, Char(digit));

        app.input(Event::Key(KeyEvent::new(Char(digit), Mods::ALT)));
        assert_eq!(app.tab().editor.text(), "SELECT 12345;");
        assert_eq!(app.tab().editor.revision, revision);
        assert!(app.tab().query.run.is_none() && !app.editing);
        assert_eq!(app.focus, separate.focus);
        assert_eq!(app.sidebar_override, separate.sidebar_override);
    }
}

#[test]
fn merged_escape_and_digit_respect_completion_before_navigation() {
    let mut app = App::new();
    app.act(New);
    app.active().editor.due = Some(Instant::now());
    app.input(Event::Key(KeyEvent::new(Char('5'), Mods::ALT)));
    assert!(app.tab().editor.due.is_none());
    assert!(app.editing && app.tab().editor.text().is_empty());
    assert_eq!(app.focus, Pane::Editor);
    key(&mut app, Char('5'));
    assert_eq!(app.tab().editor.text(), "5");
}

#[test]
fn mouse_selection_survives_undo_and_runs_only_selected_text() {
    let mut a = App::new();
    a.act(New);
    a.input(Event::Paste("åSELECT 1\nFROM dbo.Users".into()));
    paint(&mut a, 120, 34);
    let r = find(&a, Editor);
    let select = |a: &mut App| {
        mouse(a, Mouse::Down(L), r.x + 1, r.y);
        mouse(a, Mouse::Drag(L), r.x + 4, r.y + 1);
        mouse(a, Mouse::Up(L), r.x + 4, r.y + 1);
    };
    select(&mut a);
    assert_eq!(a.tab().editor.selected().unwrap(), "SELECT 1\nFROM");
    a.input(Event::Paste("2".into()));
    assert_eq!(a.tab().editor.text(), "å2 dbo.Users");
    ctrl(&mut a, 'z');
    assert_eq!(a.tab().editor.text(), "åSELECT 1\nFROM dbo.Users");
    ctrl(&mut a, 'y');
    assert_eq!(a.tab().editor.text(), "å2 dbo.Users");
    ctrl(&mut a, 'z');
    select(&mut a);
    key(&mut a, Esc);
    a.act(Target(demo::target(Environment::Prod)));
    let s = paint(&mut a, 80, 24);
    assert!(s.contains("Run selection") && s.contains("DEV / Demo"));
    for click_run in [false, true] {
        if click_run {
            click(&mut a, Run)
        } else {
            key(&mut a, F(5))
        }
        assert_eq!(a.tab().last_sql, "SELECT 1\nFROM");
        assert_eq!(a.tab().target, 1);
        assert!(a.dialog.is_none());
    }
}

#[test]
fn pasted_tabs_survive_selection_and_undo_at_their_display_width() {
    let mut a = App::new();
    a.act(New);
    let text = "SELECT N'å\t12345' AS city;\n-- q/?";
    let pasted = text.replace('\n', "\r\n");
    a.input(Event::Paste(pasted.clone()));
    assert_eq!(a.tab().editor.text(), text);
    assert!(paint(&mut a, 80, 24).contains("å    12345"));
    let r = find(&a, Editor);
    mouse(&mut a, Mouse::Down(L), r.x + 14, r.y);
    mouse(&mut a, Mouse::Drag(L), r.x + 19, r.y);
    mouse(&mut a, Mouse::Up(L), r.x + 19, r.y);
    assert_eq!(a.tab().editor.selected().as_deref(), Some("12345"));
    a.input(Event::Paste("Malmö".into()));
    assert!(a.tab().editor.text().contains("å\tMalmö"));
    ctrl(&mut a, 'z');
    assert_eq!(a.tab().editor.text(), text);
    ctrl(&mut a, 'a');
    assert_eq!(a.tab().editor.selected().as_deref(), Some(pasted.as_str()));
}

#[test]
fn query_header_tracks_reverse_selection_without_moving_the_sql() {
    for (width, height) in [
        (80, 24),
        (99, 30),
        (100, 30),
        (120, 34),
        (132, 40),
        (160, 46),
    ] {
        let mut a = query_fixture("PROD");
        a.active().editor = crate::editor::Editor::new("åSELECT 1\r\nFROM dbo.Users");
        a.act(Focus(Pane::Connections));
        let before = paint(&mut a, width, height);
        assert!(
            before.contains("Script") && before.contains("Ln 1, Col 1"),
            "{before}"
        );
        let area = find(&a, Editor);
        mouse(&mut a, Mouse::Down(L), area.x + 4, area.y + 1);
        mouse(&mut a, Mouse::Drag(L), area.x + 1, area.y);
        let selected = paint(&mut a, width, height);
        assert_eq!(find(&a, Editor), area);
        assert!(selected.contains("Selection 1:2–2:5"), "{selected}");
        assert!(selected.contains("PROD / radverk_test") && selected.contains("127.0.0.1:1433"));
        mouse(&mut a, Mouse::Up(L), area.x + 1, area.y);
        paint(&mut a, width, height);
        click(&mut a, Run);
        assert!(matches!(&a.dialog, Some(Dialog::Approve(r))
            if r.snapshot.sql == "SELECT 1\r\nFROM" && r.snapshot.selection == Some((1,2))));
        assert!(a.tab().query.session.is_none());
    }
}

#[test]
fn running_header_keeps_submitted_scope_and_time_across_edits_and_tab_switches() {
    let mut a = App::new();
    a.act(New);
    a.active().editor.insert("SELECT * FROM dbo.Wide");
    ctrl(&mut a, 'a');
    key(&mut a, F(5));
    let index = a.current;
    a.active().ms = 71_000;
    a.input(Event::Paste("SELECT 2".into()));
    assert_eq!(a.tab().last_sql, "SELECT * FROM dbo.Wide");
    a.act(Switch(0));
    assert!(!paint(&mut a, 80, 24).contains("Cancel F6"));
    a.act(Switch(index));
    a.act(Focus(Pane::Editor));
    a.act(Maximize);
    let running = paint(&mut a, 80, 24);
    assert!(
        running.contains("Selection · 1m 11s") && running.contains("Changed"),
        "{running}"
    );
    assert!(running.contains("Cancel F6") && !running.contains("Run F5"));
    click(&mut a, Cancel);
    let stopped = paint(&mut a, 80, 24);
    assert!(stopped.contains("Cancelled") && stopped.contains("Run F5"));
    assert!(a.tab().job.is_none() && a.tab().grid.partial);
    assert_eq!(a.tab().editor.text(), "SELECT 2");
}

#[test]
fn selection_ending_at_column_one_excludes_that_line_from_the_gutter() {
    let mut a = query_fixture("DEV");
    a.active().editor = crate::editor::Editor::new("SELECT 1;\nGO\nSELECT 2;");
    a.active().editor.click(0, 0, false);
    a.active().editor.click(0, 2, true);
    a.act(Focus(Pane::Editor));
    let mut term = Terminal::new(TestBackend::new(80, 24)).unwrap();
    term.draw(|f| ui::draw(f, &mut a)).unwrap();
    let area = find(&a, Editor);
    let bg = |row| term.backend().buffer()[(area.x - 3, area.y + row)].bg;
    assert_eq!(bg(0), bg(1));
    assert_ne!(bg(1), bg(2));
    assert_eq!(
        a.tab().editor.selected().as_deref(),
        Some("SELECT 1;\nGO\n")
    );
    assert!(paint(&mut a, 80, 24).contains("Selection 1:1–3:1"));
}
