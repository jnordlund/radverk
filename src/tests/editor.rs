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
