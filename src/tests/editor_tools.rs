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
fn merged_escape_in_find_does_not_replace_or_silently_drop_a_save() {
    let mut app = with_text("SELECT 42;");
    ctrl(&mut app, 'f');
    app.input(Event::Paste("42".into()));
    key(&mut app, Tab);
    app.input(Event::Paste("77".into()));
    settle(&mut app);
    for c in ['r', 't', 'u'] {
        app.input(Event::Key(KeyEvent::new(
            Char(c),
            Mods::ALT | Mods::CONTROL,
        )));
        assert_eq!(app.tab().editor.text(), "SELECT 42;");
        assert!(matches!(&app.dialog, Some(Dialog::Tools(p))
            if !p.search.review && p.replacement == "77"));
    }
    ctrl(&mut app, 't');
    paint(&mut app, 120, 34);
    key(&mut app, Enter);
    settle(&mut app);
    assert_eq!(app.tab().editor.text(), "SELECT 77;");
    app.input(Event::Key(KeyEvent::new(
        Char('s'),
        Mods::ALT | Mods::CONTROL,
    )));
    assert!(paint(&mut app, 80, 24).contains("Not saved"));
    assert!(app.tab().saving.is_none() && app.tab().editor.dirty());
    key(&mut app, Esc);
    ctrl(&mut app, 's');
    assert!(matches!(app.dialog, Some(Dialog::Path((true, _)))));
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
        ctrl(&mut app, 'u');
        app.input(Event::Paste("Åäö".into()));
        key(&mut app, Char('1'));
        key(&mut app, Enter);
        let screen = paint(&mut app, w, h);
        assert!(screen.contains("Match 1 of 2"), "{screen}");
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
        paint(&mut app, 80, 24);
        key(&mut app, Enter);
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
    ctrl(&mut app, 'u');
    app.input(Event::Paste("Åäö1".into()));
    ctrl(&mut app, 't');
    paint(&mut app, 80, 24);
    key(&mut app, Enter);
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

#[test]
fn reviewed_multi_tab_replacement_is_atomic_and_undoable() {
    let mut a = with_text("x1 x2\r\nx3\nx4");
    a.tabs.push(a.blank(0, "Second", "x5 x6"));
    a.act(EditorCommand(Cmd::AllTabs));
    key(&mut a, F(7));
    a.input(Event::Paste(r"x(\d)".into()));
    key(&mut a, Tab);
    a.input(Event::Paste("å$1".into()));
    settle(&mut a);
    ctrl(&mut a, 't');
    paint(&mut a, 80, 24);
    assert!(paint(&mut a, 80, 24).contains("6 of 6 selected"));
    assert_eq!(a.tab().editor.revision, 0);
    click(&mut a, EditorCommand(Cmd::Pick(1)));
    key(&mut a, F(4));
    assert!(paint(&mut a, 80, 24).contains("6 of 6 selected"));
    key(&mut a, Char(' '));
    paint(&mut a, 80, 24);
    click(&mut a, EditorCommand(Cmd::Apply));
    settle(&mut a);
    assert_eq!(a.tab().editor.file_text(), "å1 x2\r\nå3\nå4");
    assert_eq!(a.tabs[1].editor.text(), "å5 å6");
    key(&mut a, Esc);
    a.tabs[1].editor.insert("extra");
    ctrl(&mut a, 'z');
    assert!(a.notice.contains("newer"));
    assert!(a.tab().editor.text().starts_with("å1"));
    a.current = 1;
    ctrl(&mut a, 'z');
    a.act(Undo);
    assert_eq!(a.tabs[0].editor.file_text(), "x1 x2\r\nx3\nx4");
    assert_eq!(a.tab().editor.text(), "x5 x6");
    ctrl(&mut a, 'y');
    assert_eq!(a.tab().editor.text(), "å5 å6");
    assert_eq!(a.tabs[0].editor.file_text(), "å1 x2\r\nå3\nå4");
    assert!(
        a.tabs
            .iter()
            .all(|t| t.editor.dirty() && t.saving.is_none() && t.query.session.is_none())
    );
    assert!(a.history.is_empty());
}

#[test]
fn search_rejects_stale_preview_even_after_undo_or_target_change() {
    for target in [false, true] {
        let mut a = with_text("a");
        a.tabs.push(a.blank(0, "Second", "a"));
        a.act(EditorCommand(Cmd::AllTabs));
        key(&mut a, Char('a'));
        key(&mut a, Tab);
        key(&mut a, Char('b'));
        ctrl(&mut a, 't');
        paint(&mut a, 80, 24);
        if target {
            a.tabs[1].query.database = Some("Changed".into())
        } else {
            let e = &mut a.tabs[1].editor;
            e.insert("x");
            e.key(KeyEvent::new(Char('z'), Mods::CONTROL));
        }
        key(&mut a, Enter);
        assert!(paint(&mut a, 80, 24).contains("Review again"));
        assert!(a.tabs.iter().all(|t| t.editor.text() == "a"));
    }
}

#[test]
fn find_scopes_code_and_selection() {
    let mut a = with_text("Å å Å2 /* Å /* Å */ */ 'Å' -- Å\nÅ");
    a.active().editor.click(0, 0, false);
    a.active().editor.click(1, 0, true);
    ctrl(&mut a, 'f');
    key(&mut a, F(8));
    key(&mut a, F(6));
    key(&mut a, F(4));
    assert!(paint(&mut a, 80, 24).contains("3 matches"));
    key(&mut a, F(2));
    key(&mut a, F(2));
    assert!(paint(&mut a, 80, 24).contains("1 matches"));
    key(&mut a, Tab);
    key(&mut a, Char('X'));
    ctrl(&mut a, 't');
    paint(&mut a, 80, 24);
    key(&mut a, Enter);
    key(&mut a, Esc);
    assert!(a.tab().editor.text().starts_with("X å Å2"));
    ctrl(&mut a, 'z');
    assert_eq!(a.tab().editor.selected().as_deref(), Some("Å"));
}

#[test]
fn find_requires_painted_review_and_filters_targets() {
    let mut a = with_text("a");
    let mut other = a.blank(0, "Second", "a");
    other.query.database = Some("Alternate".into());
    a.tabs.push(other);
    a.input(Event::Key(KeyEvent::new(
        Char('F'),
        Mods::CONTROL | Mods::SHIFT,
    )));
    key(&mut a, Char('a'));
    key(&mut a, Tab);
    key(&mut a, Char('b'));
    key(&mut a, F(10));
    assert!(paint(&mut a, 80, 24).contains("2 matches"));
    key(&mut a, F(10));
    assert!(paint(&mut a, 80, 24).contains("1 matches"));
    ctrl(&mut a, 't');
    key(&mut a, Enter);
    assert_eq!(a.tab().editor.text(), "a");
    assert!(paint(&mut a, 80, 24).contains("1 of 1 selected"));
    key(&mut a, Enter);
    assert_eq!(a.tab().editor.text(), "b");
    assert_eq!(a.tabs[1].editor.text(), "a");
    key(&mut a, Esc);
    ctrl(&mut a, 'h');
    key(&mut a, F(11));
    assert!(matches!(&a.dialog,Some(Dialog::Tools(p)) if p.find=="a"));
}

#[test]
fn regex_scan_discards_prior_requests_and_ignores_literals() {
    let mut a = with_text("SELECT foo FROM foo AS foo WHERE foo.id = 'foo'; -- foo");
    ctrl(&mut a, 'f');
    key(&mut a, F(7));
    a.input(Event::Paste("(".into()));
    settle(&mut a);
    assert!(paint(&mut a, 80, 24).contains("Invalid or overly complex"));
    ctrl(&mut a, 'u');
    a.input(Event::Paste("foo".into()));
    key(&mut a, F(8));
    key(&mut a, F(9));
    settle(&mut a);
    assert!(paint(&mut a, 80, 24).contains("1 matches"));
    key(&mut a, F(9));
    settle(&mut a);
    assert!(paint(&mut a, 80, 24).contains("1 matches"));
    key(&mut a, F(9));
    settle(&mut a);
    assert!(paint(&mut a, 80, 24).contains("2 matches"));
    assert_eq!(a.tab().editor.revision, 0);
}

#[test]
fn messages_reject_another_document_even_at_the_same_revision() {
    let mut app = with_text("first\nsecond");
    let t = app.active();
    t.query.mode = radverk::db::execution::Mode::Profile;
    t.grid.messages = true;
    t.query.document = Some(uuid::Uuid::new_v4());
    t.query.revision = t.editor.revision;
    t.query.errors.push((0, 2));
    t.query.messages = "error".into();
    let before = t.editor.range();
    key(&mut app, F(4));
    assert_eq!(app.tab().editor.range(), before);
    assert!(app.notice.contains("changed"));
}

#[test]
fn agent_lock_keeps_local_edits_and_is_reversible_from_the_palette() {
    let mut app = with_text("SELECT old");
    key(&mut app, F(2));
    assert!(paint(&mut app, 80, 24).contains("Lock agent edits for this tab"));
    click(&mut app, EditorCommand(Cmd::AgentLock));
    app.active().editor.select_all();
    app.input(Event::Paste("SELECT local".into()));
    assert_eq!(app.tab().editor.text(), "SELECT local");
    ctrl(&mut app, 'z');
    assert_eq!(app.tab().editor.text(), "SELECT old");
    assert!(app.tab().agent_edits_locked);
    ctrl(&mut app, 'p');
    app.input(Event::Paste("unlock agent edits".into()));
    assert!(paint(&mut app, 80, 24).contains("Unlock agent edits"));
    key(&mut app, Enter);
    assert!(!app.tab().agent_edits_locked);
    assert!(!app.tab().editor.dirty() && app.history.is_empty());
}

#[test]
fn fold_keeps_sql_and_prod_approval_and_reveals_navigation_targets() {
    let sql = "BEGIN\r\n SELECT 'END', [END]; -- END\n /* END */ SELECT CASE WHEN 1=1 THEN 1 END;\r\nEND;\nSELECT 999;";
    let mut app = with_text(sql);
    let revision = app.tab().editor.revision;
    key(&mut app, F(2));
    assert!(paint(&mut app, 80, 24).contains("Fold SQL block"));
    click(&mut app, EditorCommand(Cmd::Fold));
    let screen = paint(&mut app, 80, 24);
    assert!(
        screen.contains("▶│BEGIN")
            && screen.contains("   4 │END;")
            && screen.contains("SELECT 999")
            && !screen.contains("CASE WHEN"),
        "{screen}"
    );
    assert_eq!(app.tab().editor.file_text(), sql);
    assert_eq!(app.tab().editor.revision, revision);
    key(&mut app, F(5));
    assert!(matches!(&app.dialog,Some(Dialog::Approve(review)) if review.snapshot.sql==sql));
    key(&mut app, Esc);
    app.active().editor.jump_to_location(3, 1);
    assert!(paint(&mut app, 100, 34).contains("CASE WHEN"));
    assert!(app.history.is_empty() && !app.busy());
    app.active().editor.select_all();
    app.act(EditorCommand(Cmd::Fold));
    assert!(app.notice.contains("selection"));
    assert_eq!(app.tab().editor.selected().unwrap(), sql);
}

#[test]
fn soft_wrap_mouse_selection_and_undo_use_source_offsets_across_resizes() {
    let sql = format!("SELECT {}TAIL\r\nGO\nSELECT 42;", "x".repeat(90));
    let mut app = with_text(&sql);
    key(&mut app, F(2));
    paint(&mut app, 80, 24);
    click(&mut app, EditorCommand(Cmd::SoftWrap));
    for width in [80, 100, 132, 80] {
        let page = paint(&mut app, width, 34);
        assert!(page.contains("TAIL") && page.contains("   2 │GO"), "{page}");
        let mut term = Terminal::new(TestBackend::new(width, 34)).unwrap();
        term.draw(|f| ui::draw(f, &mut app)).unwrap();
        let pos = term
            .backend()
            .buffer()
            .content
            .windows(4)
            .position(|w| w.iter().map(|c| c.symbol()).collect::<String>() == "TAIL")
            .unwrap();
        let x = (pos % width as usize) as u16;
        let y = (pos / width as usize) as u16;
        mouse(&mut app, Mouse::Down(L), x, y);
        mouse(&mut app, Mouse::Drag(L), x + 4, y);
        mouse(&mut app, Mouse::Up(L), x + 4, y);
        assert_eq!(app.tab().editor.selected().as_deref(), Some("TAIL"));
    }
    app.input(Event::Paste("changed".into()));
    assert_eq!(app.tab().editor.file_text(), sql.replace("TAIL", "changed"));
    ctrl(&mut app, 'z');
    assert_eq!(app.tab().editor.file_text(), sql);
    app.act(New);
    key(&mut app, F(2));
    assert!(paint(&mut app, 80, 24).contains("Enable soft wrap"));
}

#[test]
fn wrapped_syntax_marker_and_click_refer_to_the_same_source_character() {
    use crate::syntax::Command::SyntaxJump;
    let line = format!("{}marker", "a".repeat(89));
    let mut app = with_text(&line);
    app.act(EditorCommand(Cmd::SoftWrap));
    app.poll_syntax(std::time::Instant::now());
    app.syntax.errors.push(crate::syntax::Diagnostic {
        line: 1,
        column: 90,
        message: "test marker".into(),
    });
    let screen = paint(&mut app, 80, 24);
    let r = find(&app, SyntaxJump(0).into());
    let row: String = screen
        .chars()
        .skip(usize::from(r.y) * 80)
        .take(80)
        .collect();
    assert!(row.contains("marker") && row.contains("↪"), "{row}");
    click(&mut app, SyntaxJump(0));
    assert_eq!(app.tab().editor.range(), 89..89);
    assert_eq!(app.tab().editor.file_text(), line);
}
