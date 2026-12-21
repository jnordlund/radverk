use super::*;
use crate::editor::commands::Command as Cmd;

fn with_text(sql: &str) -> App {
    let mut app = query_fixture("PROD");
    app.active().editor = crate::editor::Editor::new(sql);
    app.act(Editor);
    app
}

#[test]
fn find_rejects_multiline_paste_and_keeps_unhandled_keys_out_of_the_editor() {
    let mut app = with_text("SELECT 1;");
    ctrl(&mut app, 'f');
    app.input(Event::Paste("Å".into()));
    app.input(Event::Paste("bad\tpath\n".into()));
    key(&mut app, F(5));
    ctrl(&mut app, 'w');
    assert!(matches!(&app.dialog, Some(Dialog::Tools(p))
        if p.find == "Å" && p.status == "Paste a single line without tabs."));
    key(&mut app, Tab);
    app.input(Event::Paste("世界".into()));
    key(&mut app, Backspace);
    assert!(matches!(&app.dialog, Some(Dialog::Tools(p))
        if p.replacement == "世" && p.status.is_empty()));
    key(&mut app, Esc);
    assert!(app.editing && app.dialog.is_none());
    assert_eq!(app.tab().editor.text(), "SELECT 1;");
}

#[test]
fn editor_find_wraps_preserves_unicode_and_replaces_in_one_undo() {
    let original = "SELECT N'Åäö1', N'åäö1';\nSELECT N'Åäö1';";
    let mut app = with_text(original);
    for (w, h) in [(80, 24), (120, 34), (160, 46)] {
        paint(&mut app, w, h);
        click(&mut app, EditorCommand(Cmd::Menu));
        assert!(paint(&mut app, w, h).contains("Toggle line comments"));
        click(&mut app, EditorCommand(Cmd::Find));
        app.input(Event::Paste("Åäö".into()));
        key(&mut app, Char('1'));
        key(&mut app, Enter);
        assert!(paint(&mut app, w, h).contains("Match 1 of 2"));
        assert_eq!(app.tab().editor.selected().as_deref(), Some("Åäö1"));
        click(&mut app, EditorCommand(Cmd::Previous));
        assert_eq!(app.tab().editor.selection_start(), Some((2, 10)));
        key(&mut app, F(5));
        assert!(matches!(app.dialog, Some(Dialog::Tools(_))));
        key(&mut app, Tab);
        app.input(Event::Paste("東京".into()));
        click(&mut app, EditorCommand(Cmd::Replace));
        assert!(app.tab().editor.text().ends_with("N'東京';"));
        ctrl(&mut app, 't');
        assert_eq!(app.tab().editor.text(), original.replace("Åäö1", "東京"));
        key(&mut app, Enter);
        assert!(paint(&mut app, w, h).contains("No matches"));
        key(&mut app, Esc);
        ctrl(&mut app, 'z');
        ctrl(&mut app, 'z');
        assert_eq!(app.tab().editor.text(), original);
        assert!(app.editing && !app.busy());
    }
    ctrl(&mut app, 'f');
    app.input(Event::Paste("Åäö1".into()));
    ctrl(&mut app, 't');
    assert_eq!(app.tab().editor.text(), original.replace("Åäö1", ""));
    key(&mut app, Esc);
    ctrl(&mut app, 'z');
    assert_eq!(app.tab().editor.text(), original);
    ctrl(&mut app, 'y');
    assert_eq!(app.tab().editor.text(), original.replace("Åäö1", ""));
}

#[test]
fn editor_blocks_exclude_next_line_and_follow_move_and_duplicate() {
    let mut app = with_text("head\n  å\n\tB\nend");
    let e = &mut app.active().editor;
    e.click(0, 3, false);
    e.click(1, 1, true);
    ctrl(&mut app, 'k');
    assert_eq!(app.tab().editor.text(), "head\n  -- å\n\t-- B\nend");
    ctrl(&mut app, 'k');
    assert_eq!(app.tab().editor.selected().as_deref(), Some("  å\n\tB"));
    app.input(Event::Key(KeyEvent::new(Up, Mods::ALT)));
    assert_eq!(app.tab().editor.text(), "  å\n\tB\nhead\nend");
    app.input(Event::Key(KeyEvent::new(Up, Mods::ALT)));
    ctrl(&mut app, 'd');
    assert_eq!(app.tab().editor.selection_start(), Some((3, 1)));
    app.input(Event::Key(KeyEvent::new(Down, Mods::ALT)));
    assert_eq!(app.tab().editor.text(), "  å\n\tB\nhead\n  å\n\tB\nend");
    ctrl(&mut app, 'z');
    ctrl(&mut app, 'z');
    ctrl(&mut app, 'z');
    assert!(!app.tab().editor.dirty());
}

#[test]
fn paste_preserves_mixed_line_endings_and_surrounding_sql() {
    let mut app = with_text("-- Å\r\nSELECT 2;\r\n");
    key(&mut app, Down);
    let pasted = "SELECT N'🌲\nB\r\nC';\n";
    app.input(Event::Paste(pasted.into()));
    let sql = format!("-- Å\r\n{pasted}SELECT 2;\r\n");
    assert_eq!(app.tab().editor.sql_input(), sql);
    key(&mut app, Enter);
    assert_eq!(
        app.tab().editor.file_text(),
        format!("-- Å\r\n{pasted}\r\nSELECT 2;\r\n")
    );
    ctrl(&mut app, 'z');
    ctrl(&mut app, 'z');
    assert!(!app.tab().editor.dirty());
    ctrl(&mut app, 'y');
    key(&mut app, F(5));
    assert!(matches!(&app.dialog, Some(Dialog::Approve(r)) if r.snapshot.sql == sql));
}

#[test]
fn paste_changing_only_line_endings_is_one_undoable_edit() {
    let original = "SELECT N'A\nB';\r\n";
    let pasted = "SELECT N'A\r\nB';\n";
    let mut app = with_text(original);
    for _ in 0..2 {
        ctrl(&mut app, 'a');
        app.input(Event::Paste(pasted.into()));
        assert_eq!(app.tab().editor.file_text(), pasted);
        assert!(app.tab().editor.dirty());
    }
    ctrl(&mut app, 'z');
    assert_eq!(app.tab().editor.file_text(), original);
    assert!(!app.tab().editor.can_undo());
    ctrl(&mut app, 'y');
    assert_eq!(app.tab().editor.file_text(), pasted);
}

#[test]
fn mixed_endings_follow_line_edits_and_undo_history() {
    let original = "Å\r\nB\nC\r\nD";
    let mut app = with_text(original);
    key(&mut app, Down);
    ctrl(&mut app, 'd');
    assert_eq!(app.tab().editor.file_text(), "Å\r\nB\nB\nC\r\nD");
    app.input(Event::Key(KeyEvent::new(Down, Mods::ALT)));
    assert_eq!(app.tab().editor.file_text(), "Å\r\nB\nC\r\nB\nD");
    key(&mut app, Home);
    key(&mut app, Backspace);
    assert_eq!(app.tab().editor.file_text(), "Å\r\nB\nCB\nD");
    for _ in 0..3 {
        ctrl(&mut app, 'z');
    }
    assert_eq!(app.tab().editor.file_text(), original);
    assert!(!app.tab().editor.dirty());
    key(&mut app, Enter);
    assert!(!app.tab().editor.can_redo());
    assert_eq!(app.tab().editor.file_text(), "Å\r\n\r\nB\nC\r\nD");
}

#[test]
fn mixed_endings_survive_identical_lines_and_repeated_edits() {
    let mut app = with_text("X\nX\r\nX\nX");
    key(&mut app, End);
    key(&mut app, Delete);
    assert_eq!(app.tab().editor.file_text(), "XX\r\nX\nX");
    key(&mut app, Enter);
    assert_eq!(app.tab().editor.file_text(), "X\nX\r\nX\nX");
    key(&mut app, End);
    key(&mut app, Delete);
    key(&mut app, Enter);
    assert_eq!(app.tab().editor.file_text(), "X\nX\nX\nX");
    assert!(app.tab().editor.dirty());
    ctrl(&mut app, 'z');
    ctrl(&mut app, 'z');
    assert!(!app.tab().editor.dirty());
}

#[test]
fn formatting_can_add_lines_before_a_multiline_literal() {
    let original = "-- Åby\r\nselect 1; select N'A\nB';\r\n";
    let mut app = with_text(original);
    let editor = &mut app.active().editor;
    assert!(
        editor
            .apply_format("-- Åby\nSELECT 1;\n\nSELECT N'A\nB';\n", 0)
            .unwrap()
    );
    assert_eq!(
        editor.file_text(),
        "-- Åby\r\nSELECT 1;\r\n\r\nSELECT N'A\nB';\r\n"
    );
    ctrl(&mut app, 'z');
    assert_eq!(app.tab().editor.file_text(), original);
}

#[test]
fn editor_line_navigation_and_indent_do_not_change_paste_or_target() {
    let mut app = with_text("a\n\t  SELECT å\n");
    ctrl(&mut app, 'l');
    key(&mut app, Char('4'));
    key(&mut app, Enter);
    assert!(paint(&mut app, 80, 24).contains("Enter a line from 1 to 3"));
    ctrl(&mut app, 'u');
    key(&mut app, Char('2'));
    click(&mut app, EditorCommand(Cmd::Go));
    key(&mut app, End);
    key(&mut app, Enter);
    app.input(Event::Paste("x\r\ny".into()));
    assert_eq!(app.tab().editor.text(), "a\n\t  SELECT å\n\t  x\ny\n");
    key(&mut app, F(5));
    assert!(matches!(app.dialog, Some(Dialog::Approve(_))));
    assert!(!app.busy());
}

#[test]
fn editor_click_and_f4_follow_wrapped_error_messages_unless_changed() {
    let mut app = with_text("one\ntwo\nthree");
    let tab = app.active();
    tab.query.mode = radverk::db::execution::Mode::Profile;
    tab.grid.messages = true;
    tab.query.messages = format!("{}\n", "prefix ".repeat(20));
    for n in [2, 3] {
        tab.query.errors.push((tab.query.messages.len(), n));
        tab.query
            .messages
            .push_str(&format!("Batch {n} · line {n} · SQL 51001 · error\n"));
    }
    for w in [80, 120] {
        let screen = paint(&mut app, w, 24);
        for n in [2, 3] {
            let r = find(&app, EditorCommand(Cmd::Error(n)));
            let row = screen
                .chars()
                .skip(usize::from(w * r.y))
                .take(w as usize)
                .collect::<String>();
            if n == 3 {
                assert!(row.contains("Batch 3"), "{row}");
            }
        }
        click(&mut app, EditorCommand(Cmd::Error(3)));
        assert_eq!(app.tab().editor.range(), 8..8);
        key(&mut app, F(4));
        assert_eq!(app.tab().editor.range(), 4..4);
    }
    key(&mut app, Char('x'));
    assert!(paint(&mut app, 80, 24).contains("SQL changed since execution"));
    key(&mut app, F(4));
    assert_eq!(app.tab().editor.range(), 5..5);
}

#[test]
fn editor_tools_menu_works_without_alt_and_handles_empty_lines() {
    let mut app = with_text("");
    key(&mut app, F(2));
    key(&mut app, Up);
    key(&mut app, Enter);
    assert!(app.dialog.is_none());
    ctrl(&mut app, 'd');
    assert_eq!(app.tab().editor.text(), "\n");
    key(&mut app, Char('7'));
    key(&mut app, F(2));
    key(&mut app, Up);
    key(&mut app, Up);
    key(&mut app, Enter);
    assert_eq!(app.tab().editor.text(), "7\n");
    ctrl(&mut app, 'k');
    assert_eq!(app.tab().editor.text(), "-- 7\n");
    ctrl(&mut app, 'k');
    assert_eq!(app.tab().editor.range(), 1..1);
}

#[test]
fn editor_go_to_four_digit_line_scrolls_and_shows_matching_parenthesis() {
    let mut app = with_text(&("\n".repeat(1000) + "(Å)"));
    ctrl(&mut app, 'l');
    app.input(Event::Paste("1001".into()));
    key(&mut app, Enter);
    let mut term = Terminal::new(TestBackend::new(80, 24)).unwrap();
    term.draw(|f| ui::draw(f, &mut app)).unwrap();
    let buffer = term.backend().buffer();
    let cells = buffer.content();
    let text: String = cells.iter().map(|c| c.symbol()).collect();
    assert!(text.contains("1001 │(Å)"), "{text}");
    assert!(
        cells
            .iter()
            .any(|c| c.symbol() == ")" && c.bg == ratatui::style::Color::Rgb(243, 216, 113))
    );
}

#[test]
fn messages_scroll_through_a_long_wrapped_script() {
    let mut app = App::new();
    let tab = app.active();
    tab.last_sql = (0..5000)
        .map(|i| format!("-- line {i:05}{}\n", " ab".repeat(50)))
        .collect();
    tab.grid.messages = true;
    // Each line wraps to two rows. Only the lines on screen are drawn.
    let shown = |app: &mut App| -> Vec<usize> {
        let screen = paint(app, 120, 40);
        screen
            .match_indices("-- line ")
            .map(|(i, m)| screen[i + m.len()..][..5].parse().unwrap())
            .collect()
    };
    assert_eq!(shown(&mut app).first(), Some(&0));
    app.act(ScrollMessages(i16::MAX));
    let end = shown(&mut app);
    assert_eq!(end.last(), Some(&4999));
    app.act(ScrollMessages(-10));
    let up = shown(&mut app);
    assert!(up.windows(2).all(|w| w[1] == w[0] + 1), "{up:?}");
    assert_eq!(up.last(), Some(&(end.last().unwrap() - 5)));
}
