use super::*;
use crate::help::{Category, Command, Panel};
use crate::workspace::Databases;

fn fixture() -> App {
    let mut app = query_fixture("PROD");
    app.sources[0].login = |_| Err("Offline shortcut fixture".into());
    app.databases = Some(Databases {
        entries: vec![],
        status: "",
        job: None,
    });
    app.act(Focus(Pane::Objects));
    app
}

fn panel(app: &App) -> &Panel {
    let Some(Dialog::Help(panel)) = &app.dialog else {
        panic!("Expected shortcuts")
    };
    panel
}

#[test]
fn global_shortcuts_require_their_exact_modifiers() {
    let action = |code, mods| crate::palette::global_key(KeyEvent::new(code, mods), true);
    for (code, expected) in [
        (F(5), Run),
        (F(6), Cancel),
        (F(8), RunStatement),
        (F(9), Estimate),
        (F(10), ProfileQuery),
        (F(11), RunLarge),
    ] {
        assert_eq!(action(code, Mods::NONE), Some(expected));
        for mods in [
            Mods::CONTROL,
            Mods::ALT,
            Mods::SHIFT,
            Mods::CONTROL | Mods::SHIFT,
        ] {
            assert_eq!(action(code, mods), None, "{code:?} {mods:?}");
        }
    }
    assert_eq!(action(F(7), Mods::NONE), Some(FormatSql));
    assert_eq!(action(F(7), Mods::SHIFT), Some(ReviewFormat));
    assert_eq!(action(F(7), Mods::SHIFT | Mods::ALT), None);
    assert_eq!(action(Char('s'), Mods::CONTROL), Some(Save));
    assert_eq!(action(Char('g'), Mods::CONTROL), Some(SaveAs));
    for code in [Char('s'), Char('S')] {
        let all = Mods::CONTROL | Mods::SHIFT;
        assert_eq!(action(code, all), Some(SaveAll));
        assert_eq!(action(code, all | Mods::ALT), None);
    }
}

#[test]
fn extra_modifiers_neither_run_sql_nor_save_or_sort() {
    let mut app = App::new();
    app.act(New);
    app.input(Event::Paste("SELECT 42;".into()));
    for editing in [true, false] {
        if !editing {
            key(&mut app, Esc);
        }
        for mods in [
            Mods::CONTROL,
            Mods::ALT,
            Mods::SHIFT,
            Mods::CONTROL | Mods::SHIFT,
        ] {
            app.input(Event::Key(KeyEvent::new(F(5), mods)));
            assert!(app.history.is_empty() && app.tab().last_sql.is_empty());
        }
        app.input(Event::Key(KeyEvent::new(
            Char('s'),
            Mods::CONTROL | Mods::ALT,
        )));
        assert!(app.dialog.is_none() && app.tab().saving.is_none());
        assert_eq!(app.editing, editing);
        assert_eq!(app.tab().editor.text(), "SELECT 42;");
    }
    key(&mut app, F(5));
    assert_eq!(app.tab().last_sql, "SELECT 42;");
    app.act(Focus(Pane::Results));
    app.input(Event::Key(KeyEvent::new(
        Char('s'),
        Mods::CONTROL | Mods::ALT,
    )));
    assert!(app.dialog.is_none() && app.tab().grid.sort.is_none());
}

#[test]
fn help_opens_for_the_active_panel_and_never_runs_sql() {
    let mut app = fixture();
    for (i, category) in [
        Category::Connections,
        Category::Databases,
        Category::General,
        Category::Editor,
        Category::Results,
    ]
    .into_iter()
    .enumerate()
    {
        app.act(Focus(Pane::ALL[i]));
        key(&mut app, Char('?'));
        let page = paint(&mut app, 80, 24);
        assert_eq!(panel(&app).category, category);
        assert_eq!(
            page.contains("PROD requires confirmation"),
            category == Category::Editor
        );
        if category == Category::Databases {
            assert!(page.contains("Compare schema") && page.contains("Live Profiler"));
        }
        key(&mut app, F(5));
        assert!(!app.busy());
        click(&mut app, Dismiss);
        assert!(app.dialog.is_none());
        assert_eq!(app.focus, Pane::ALL[i]);
    }
    app.databases = None;
    app.act(Focus(Pane::Objects));
    app.act(Help);
    assert_eq!(panel(&app).category, Category::Objects);
}

#[test]
fn help_preserves_full_keys_and_descriptions_at_minimum_size() {
    for mut app in [fixture(), App::new()] {
        app.act(Help);
        let categories: Vec<_> = panel(&app).categories().collect();
        for category in categories {
            app.act(Shortcuts(Command::Choose(category)));
            let entries = panel(&app).entries();
            assert!(!entries.is_empty());
            for (width, height) in [(80, 24), (96, 26), (120, 34), (160, 46)] {
                key(&mut app, Home);
                let mut count = 0;
                loop {
                    let screen = paint(&mut app, width, height);
                    if category == Category::General && count == 0 {
                        assert!(screen.contains("Quit ›"), "Quit hidden at {width}x{height}");
                    }
                    let chars: Vec<_> = screen.chars().collect();
                    let view = panel(&app);
                    for entry in entries.iter().skip(view.top).take(view.page) {
                        assert!(
                            chars.chunks(width as usize).any(|line| {
                                let line: String = line.iter().collect();
                                line.contains(entry.key) && line.contains(entry.label)
                            }),
                            "Missing {} {} at {width}x{height}",
                            entry.key,
                            entry.label
                        );
                        count += 1;
                    }
                    if view.top + view.page >= entries.len() {
                        break;
                    }
                    key(&mut app, PageDown);
                }
                assert!(count >= entries.len());
            }
        }
    }
}

#[test]
fn search_groups_matches_by_context_and_consumes_input() {
    let mut app = fixture();
    key(&mut app, Char('?'));
    key(&mut app, Char('/'));
    key(&mut app, Right);
    assert!(!panel(&app).list_focus);
    key(&mut app, Char('m'));
    let page = paint(&mut app, 80, 24);
    assert!(page.contains("Compare schema") && page.contains("Toggle messages"));
    assert_eq!(panel(&app).entries().len(), 2);
    ctrl(&mut app, 'u');
    app.input(Event::Paste("IMPORT bacpac".into()));
    assert_eq!(panel(&app).entries().len(), 1);
    assert!(paint(&mut app, 80, 24).contains("Import BACPAC"));
    key(&mut app, Backspace);
    key(&mut app, Char('q'));
    app.input(Event::Paste("12345\n?".into()));
    assert!(paint(&mut app, 80, 24).contains("No matching shortcuts"));
    click(&mut app, Shortcuts(Command::ClearSearch));
    app.input(Event::Paste("ctrl+g".into()));
    assert!(paint(&mut app, 80, 24).contains("Save SQL as a new file"));
    assert_eq!(app.focus, Pane::Objects);
    assert!(!app.quit);
    click(&mut app, Shortcuts(Command::Choose(Category::Files)));
    assert_eq!(panel(&app).category, Category::Files);
    assert!(panel(&app).query.is_none());
    paint(&mut app, 80, 24);
    click(&mut app, Shortcuts(Command::Search));
    key(&mut app, Esc);
    assert_eq!(panel(&app).category, Category::Files);
    key(&mut app, Esc);
    assert!(app.dialog.is_none());
}

#[test]
fn mouse_and_keys_scroll_independently_of_the_underlying_grid() {
    let mut app = App::new();
    let row = app.tab().grid.row;
    app.act(Help);
    paint(&mut app, 80, 24);
    assert!(!panel(&app).categories().any(|c| c == Category::Databases));
    let area = find(&app, Shortcuts(Command::Choose(Category::Results)));
    mouse(&mut app, Mouse::ScrollDown, area.x, area.y);
    assert_eq!(panel(&app).category, Category::Files);
    key(&mut app, Up);
    assert_eq!(panel(&app).category, Category::Results);
    assert_no_modified_arrow_actions(&mut app, [Left, Right]);
    for (code, list) in [(Right, true), (Right, true), (Left, false), (Left, false)] {
        key(&mut app, code);
        assert_eq!(panel(&app).list_focus, list);
    }
    key(&mut app, Tab);
    key(&mut app, Down);
    assert_eq!(panel(&app).top, 1);
    mouse(&mut app, Mouse::ScrollDown, 48, 10);
    assert_eq!(panel(&app).top, 3);
    key(&mut app, End);
    assert!(paint(&mut app, 80, 24).contains("Scroll row detail"));
    app.input(Event::Resize(79, 24));
    paint(&mut app, 79, 24);
    key(&mut app, Char('q'));
    app.input(Event::Resize(120, 34));
    paint(&mut app, 120, 34);
    let view = panel(&app);
    assert_eq!(view.top, view.entries().len().saturating_sub(view.page));
    assert_eq!(app.tab().grid.row, row);
    assert!(!app.quit);
}

#[test]
#[ignore = "Rex replay with a synthetic SQL Server profile and no connection"]
fn interactive() {
    let mut app = fixture();
    app.act(Help);
    crate::run_ui(app).unwrap();
}

#[test]
fn offline_xel_is_available_without_a_connection() {
    let mut app = App::new();
    app.act(Help);
    key(&mut app, Char('/'));
    app.input(Event::Paste("xel".into()));
    assert!(paint(&mut app, 80, 24).contains("Open XEL"));
    click(&mut app, OpenXel);
    assert!(paint(&mut app, 80, 24).contains("Open local .xel"));
    key(&mut app, Esc);
    assert!(app.dialog.is_none());
}

#[test]
fn examples_and_troubleshooting_work_offline_and_follow_focus() {
    let mut a = App::new();
    for (pane, action, url) in [
        (Pane::Editor, Run, "docs/editor/"),
        (Pane::Results, Detail, "docs/results/"),
    ] {
        a.act(Focus(pane));
        key(&mut a, Char('?'));
        let tips = &panel(&a).tips;
        assert_eq!(tips.len(), 3);
        assert!(tips.iter().any(|e| e.action == action));
        key(&mut a, Enter);
        assert!(paint(&mut a, 80, 24).contains(url));
        key(&mut a, Enter);
        assert!(!paint(&mut a, 80, 24).contains(url));
        a.act(Shortcuts(Command::Choose(Category::Troubleshooting)));
        assert!(paint(&mut a, 80, 24).contains("Check blocking"));
        key(&mut a, Char('/'));
        a.input(Event::Paste("codex".into()));
        assert!(
            panel(&a)
                .entries()
                .iter()
                .any(|e| e.category == Category::Agents)
        );
        key(&mut a, Esc);
        key(&mut a, Esc);
        assert_eq!(a.focus, pane);
    }
}
