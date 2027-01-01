use super::*;
use crate::{palette::Panel, workspace::Databases};

fn panel(app: &App) -> &Panel {
    let Some(Dialog::Palette(p)) = &app.dialog else {
        panic!("Expected command palette")
    };
    p
}

fn has(app: &App, a: Action) -> bool {
    panel(app).entries.iter().any(|e| e.action == a)
}

#[test]
fn palette_captures_text_without_editing_or_running() {
    let mut app = query_fixture("PROD");
    app.active().editor.insert("SELECT 76");
    ctrl(&mut app, 'a');
    ctrl(&mut app, 'p');
    for k in [Char('q'), Char('y'), Char('5'), Char('?'), F(5), Enter] {
        key(&mut app, k);
    }
    assert_eq!(panel(&app).query, "qy5?");
    assert!(app.tab().query.run.is_none() && app.tab().query.session.is_none());
    settle(&mut app); // Local filename and metadata search.
    assert!(paint(&mut app, 80, 24).contains("No matching commands"));
    assert!(!app.quit && !app.busy());
    ctrl(&mut app, 'u');
    app.input(Event::Paste("SELECTION\n run".into()));
    assert_eq!(panel(&app).matches.len(), 1);
    assert_eq!(panel(&app).entries[panel(&app).matches[0]].action, Run);
    assert!(!has(&app, RunStatement));
    key(&mut app, Esc);
    assert!(app.editing);
    assert_eq!(app.tab().editor.selected().as_deref(), Some("SELECT 76"));
    assert!(app.dialog.is_none());
}

#[test]
fn palette_uses_the_tab_and_preserves_prod_review() {
    let mut app = query_fixture("PROD");
    app.sources[0].login = |_| Err("Unexpected SQL request".into());
    app.sources.push(query_fixture("DEV").sources.remove(0));
    app.select_target(1);
    app.active().editor.insert("SELECT 76");
    ctrl(&mut app, 'a');
    for shortcut in ["F5", "F9", "F10", "F11"] {
        ctrl(&mut app, 'p');
        app.input(Event::Paste(shortcut.into()));
        let page = paint(&mut app, 80, 24);
        assert!(page.contains("Active tab   PROD"));
        if shortcut == "F5" {
            let id = panel(&app).matches[0];
            click(&mut app, PickCommand(id));
        } else {
            key(&mut app, Enter);
        }
        ctrl(&mut app, 'p');
        let Some(Dialog::Approve(review)) = &app.dialog else {
            panic!("Missing review for {shortcut}")
        };
        assert!(review.snapshot.target.starts_with("PROD"));
        assert_eq!(review.snapshot.sql, "SELECT 76");
        assert!(review.snapshot.selection.is_some());
        key(&mut app, Esc);
        assert!(!app.busy());
    }
    ctrl(&mut app, 'p');
    app.input(Event::Paste("Ctrl+W".into()));
    key(&mut app, Enter);
    assert!(matches!(app.dialog, Some(Dialog::Discard(false))));
    assert_eq!(app.tabs.len(), 1);
}

#[test]
fn switching_from_palette_to_sql_review_replaces_mouse_targets() {
    let mut app = query_fixture("PROD");
    app.sources[0].login = |_| Err("Unexpected SQL request".into());
    app.active().editor.insert("SELECT 1;");
    paint(&mut app, 120, 34);
    click(&mut app, Palette);
    app.input(Event::Paste("F5".into()));
    paint(&mut app, 120, 34);
    let run = PickCommand(panel(&app).matches[0]);
    let row = find(&app, run);
    click(&mut app, run);

    paint(&mut app, 120, 34);
    assert!(matches!(app.dialog, Some(Dialog::Approve(_))));
    assert!(app.hits.iter().any(|(_, a)| *a == Confirm));
    assert!(
        !app.hits
            .iter()
            .any(|(_, a)| matches!(a, PickCommand(_) | Run | Editor))
    );
    mouse(&mut app, Mouse::Down(L), row.x, row.y);
    assert!(matches!(app.dialog, Some(Dialog::Approve(_))));
    assert!(app.tab().query.session.is_none());

    key(&mut app, Esc);
    paint(&mut app, 120, 34);
    assert!(app.hits.iter().any(|(_, a)| *a == Run));
    assert!(!app.hits.iter().any(|(_, a)| *a == Confirm));
}

#[test]
fn palette_mouse_and_keyboard_share_grid_actions() {
    let mut app = App::new();
    let col = app.tab().grid.col;
    let pinned = app.tab().grid.cols[col].pinned;
    assert!(paint(&mut app, 80, 24).contains("Ctrl+P Commands"));
    click(&mut app, Palette);
    assert!(has(&app, Pin) && has(&app, Export));
    assert!(!has(&app, ServerFilter) && !has(&app, Estimate) && !has(&app, DeleteRow));
    mouse(&mut app, Mouse::ScrollDown, 17, 9);
    assert_eq!(panel(&app).selected, 1);
    key(&mut app, PageDown);
    assert_eq!(panel(&app).selected, 11);
    key(&mut app, End);
    assert!(paint(&mut app, 80, 24).contains("Quit Radverk"));
    key(&mut app, Home);
    key(&mut app, Char('p'));
    let id = panel(&app).matches[0];
    assert_eq!(panel(&app).entries[id].action, Pin);
    paint(&mut app, 80, 24);
    click(&mut app, PickCommand(id));
    assert_ne!(app.tab().grid.cols[col].pinned, pinned);
    assert_eq!(app.focus, Pane::Results);
    ctrl(&mut app, 'p');
    app.input(Event::Paste("column pin".into()));
    key(&mut app, Enter);
    assert_eq!(app.tab().grid.cols[col].pinned, pinned);
    key(&mut app, Char('2'));
    ctrl(&mut app, 'p');
    assert!(has(&app, Preview(app.table)) && !has(&app, Pin));
    app.input(Event::Paste("100".into()));
    key(&mut app, Enter);
    assert!(app.tab().preview);
    assert_eq!(app.tab().grid.rows.len(), 100);
}

#[test]
fn database_choices_respect_access_and_open_only_the_form() {
    let mut app = query_fixture("PROD");
    app.sources[0].login = |_| Err("Unexpected SQL request".into());
    app.databases = Some(Databases {
        entries: vec![radverk::db::Database {
            name: "radverk_test".into(),
            accessible: false,
            change_key: None,
            owner: String::new(),
            status: "ONLINE".into(),
        }],
        status: "",
        job: None,
    });
    app.act(Focus(Pane::Objects));
    ctrl(&mut app, 'p');
    assert!(has(&app, CreateDatabase) && !has(&app, ExportBacpac(0)));
    key(&mut app, Esc);
    app.databases.as_mut().unwrap().entries[0].accessible = true;
    ctrl(&mut app, 'p');
    assert!(has(&app, ExportBacpac(0)) && !has(&app, DeleteDatabase(0)));
    key(&mut app, Esc);
    app.databases.as_mut().unwrap().entries[0].change_key = Some("synthetic".into());
    ctrl(&mut app, 'p');
    app.input(Event::Paste("drop".into()));
    key(&mut app, Enter);
    assert!(matches!(app.dialog, Some(Dialog::Database(_))));
    assert!(!app.busy());
}

#[test]
fn stale_palette_choice_cannot_run_another_command() {
    let mut app = App::new();
    app.active().job = Some(std::sync::mpsc::channel().1);
    ctrl(&mut app, 'p');
    assert!(!has(&app, Run));
    app.input(Event::Paste("F6".into()));
    assert!(paint(&mut app, 80, 24).contains("Cancel query"));
    app.tick();
    assert!(app.tab().job.is_none());
    key(&mut app, Enter);
    assert!(app.notice.contains("Context changed"));
    assert!(!app.busy() && app.dialog.is_none());
}

#[test]
fn palette_tracks_sql_selection_and_edit_history() {
    let mut app = query_fixture("PROD");
    app.active().editor.insert("SELECT 1;  ");
    app.input(Event::Key(KeyEvent::new(Left, Mods::SHIFT)));
    ctrl(&mut app, 'p');
    assert!(!has(&app, Run) && !has(&app, FormatSql));
    assert!(has(&app, Undo) && !has(&app, Redo));
    app.input(Event::Paste("undo".into()));
    key(&mut app, Enter);
    assert!(app.tab().editor.text().is_empty());
    ctrl(&mut app, 'p');
    assert!(!has(&app, Undo) && has(&app, Redo));
    assert!(!has(&app, Run));
    app.input(Event::Paste("redo".into()));
    key(&mut app, Enter);
    assert_eq!(app.tab().editor.text(), "SELECT 1;  ");
    ctrl(&mut app, 'p');
    assert!(has(&app, Run) && has(&app, RunStatement));
    app.input(Event::Paste("F5".into()));
    app.active().editor.insert("SELECT 2;");
    key(&mut app, Enter);
    assert!(app.dialog.is_none() && app.notice.contains("Context changed"));
}

#[test]
fn palette_distinguishes_the_active_tab_from_the_selected_object() {
    use radverk::db::{Kind, Object, metadata::Section};
    let mut app = query_fixture("PROD");
    let mut source = query_fixture("DEV").sources.remove(0);
    source.login = |_| Err("Unexpected connection".into());
    source.install(
        [Kind::Table, Kind::View, Kind::Procedure]
            .into_iter()
            .enumerate()
            .map(|(i, kind)| Object {
                kind,
                name: format!("Probe{i}"),
                schema: "dbo".into(),
                columns: vec![],
            })
            .collect::<Vec<_>>()
            .into(),
    );
    app.sources.push(source);
    app.select_target(1);
    app.act(Focus(Pane::Objects));
    for i in 0..3 {
        app.table = app.sources[1].reveal(i).unwrap();
        ctrl(&mut app, 'p');
        let screen = paint(&mut app, 80, 24);
        assert!(screen.contains("Active tab   PROD"));
        assert!(screen.contains(&format!(
            "Selected   DEV · fixture / radverk_test / dbo.Probe{i}"
        )));
        assert!(has(&app, Scripts));
        assert_eq!(has(&app, Preview(app.table)), i < 2);
        assert_eq!(has(&app, Inspect(Section::Indexes, app.table)), i < 2);
        assert_eq!(has(&app, Inspect(Section::Keys, app.table)), i == 0);
        key(&mut app, Esc);
    }
}

#[test]
fn workspace_links_use_loaded_metadata_and_never_request_credentials() {
    use radverk::db::{Kind, Object};
    let mut app = query_fixture("PROD");
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("queries")).unwrap();
    std::fs::write(dir.path().join("queries/customer.sql"), "SELECT 99").unwrap();
    app.library_root = Ok(dir.path().into());
    let mut second = query_fixture("DEV").sources.remove(0);
    second.profile.name = "Sales".into();
    second.install(
        vec![Object {
            schema: "Sales".into(),
            kind: Kind::Table,
            name: "Products".into(),
            columns: vec![("ProductID".into(), "int".into())],
        }]
        .into(),
    );
    app.sources.push(second);
    for s in &mut app.sources {
        s.login = |_| panic!("navigation attempted login");
    }
    app.active().name = "report.sql".into();
    let first = app.tab().id;
    app.act(New);
    paint(&mut app, 80, 24);
    for query in ["!sales", "@sales", "#productid", ":report", "~customer"] {
        app.act(Palette);
        app.input(Event::Paste(query.into()));
        settle(&mut app);
        assert_eq!(panel(&app).matches.len(), 1, "{query}");
        key(&mut app, Enter);
        match query {
            "!sales" => assert_eq!(app.target, 1),
            "@sales" => assert_eq!(app.sources[1].object(app.table).unwrap().name, "Products"),
            "#productid" => assert!(paint(&mut app, 80, 24).contains("ProductID")),
            ":report" => assert_eq!(app.tab().id, first),
            _ => {
                settle(&mut app);
                assert!(
                    matches!(&app.dialog,Some(Dialog::Library(p)) if p.search=="customer.sql" && p.matches().len()==1)
                );
            }
        }
        assert_eq!(app.tab().target, 0);
        assert!(app.tab().query.session.is_none() && app.history.is_empty());
    }
}

#[test]
fn context_menus_start_with_panel_actions_and_leave_other_commands_in_the_palette() {
    let mut app = App::new();
    for (pane, action) in [
        (Pane::Connections, Profiles),
        (Pane::Objects, Table(app.table)),
        (Pane::Queries, Sidebar(crate::sidebar::Command::TabInfo)),
        (Pane::Editor, Editor),
        (Pane::Results, Detail),
    ] {
        app.focus(pane);
        key(&mut app, Char('M'));
        let menu = panel(&app);
        assert!(menu.context);
        assert_eq!(menu.entries[menu.matches[0]].action, action);
        assert_eq!(has(&app, Run), pane == Pane::Editor);
        assert!(!has(&app, Settings) && !has(&app, JobsPanel));
        let count = menu.entries.len();
        ctrl(&mut app, 'p');
        assert!(!panel(&app).context && panel(&app).entries.len() > count);
        assert!(has(&app, Settings) && has(&app, JobsPanel) && has(&app, Run));
        key(&mut app, Esc);
    }
}

#[test]
fn all_commands_keeps_the_search_and_never_uses_an_old_menu_click() {
    for (width, height) in [(80, 24), (120, 34)] {
        let mut app = App::new();
        app.focus(Pane::Objects);
        key(&mut app, Down);
        key(&mut app, Char('M'));
        app.input(Event::Paste(">settings".into()));
        let screen = paint(&mut app, width, height);
        assert!(screen.contains("Selected   DEV · dev-sql / Demo / dbo.Accounts"));
        assert!(screen.contains("No matching panel actions"));
        assert!(screen.contains("Ctrl+P All commands"));
        let expand = find(&app, Palette);
        assert!(expand.width >= 19 && expand.right() <= width);
        click(&mut app, Palette);
        assert!(app.hits.is_empty());
        assert!(!panel(&app).context);
        assert_eq!(panel(&app).query, ">settings");
        assert!(paint(&mut app, width, height).contains("Command palette"));
        mouse(&mut app, Mouse::Down(L), expand.x + 2, expand.y);
        assert_eq!(panel(&app).matches.len(), 1);
        key(&mut app, Enter);
        assert!(matches!(app.dialog, Some(Dialog::Settings(_))));
    }
}

#[test]
fn widening_a_right_click_search_keeps_the_active_target_and_escape_restores_editing() {
    let mut app = query_fixture("PROD");
    app.sources.push(query_fixture("DEV").sources.remove(0));
    app.active().editor.insert("SELECT 1;");
    paint(&mut app, 120, 34);
    let row = find(&app, SelectTarget(1));
    mouse(
        &mut app,
        Mouse::Down(crossterm::event::MouseButton::Right),
        row.x,
        row.y,
    );
    app.input(Event::Paste(">F5".into()));
    assert!(panel(&app).matches.is_empty() && !has(&app, Run));
    ctrl(&mut app, 'p');
    let page = paint(&mut app, 80, 24);
    assert!(page.contains("Active tab   PROD") && page.contains("Selected   DEV"));
    assert!(page.contains("May change data"));
    key(&mut app, Esc);
    assert!(app.editing && app.focus == Pane::Editor);
    assert_eq!((app.target, app.tab().target), (1, 0));
    assert!(app.tab().query.session.is_none());
}

#[test]
fn context_menu_preselects_without_switching_and_rechecks_permissions() {
    use crossterm::event::MouseButton::Right as Secondary;
    let mut a = query_fixture("PROD");
    a.sources.push(query_fixture("DEV").sources.remove(0));
    a.active().editor.insert("SELECT 1");
    a.act(Editor);
    paint(&mut a, 120, 34);
    let r = find(&a, SelectTarget(1));
    mouse(&mut a, Mouse::Down(Secondary), r.x, r.y);
    assert!(panel(&a).context && has(&a, Target(1)));
    assert_eq!((a.target, a.tab().target), (1, 0));
    assert!(!a.busy() && a.tab().query.session.is_none());
    key(&mut a, Esc);
    assert!(a.editing && a.focus == Pane::Editor);
    key(&mut a, Esc);
    key(&mut a, Char('M'));
    assert!(panel(&a).context);
    a.input(Event::Paste("F5".into()));
    assert!(paint(&mut a, 80, 24).contains("May change data"));
    a.active().query.lost = true;
    key(&mut a, Enter);
    assert!(a.notice.contains("Context changed") && a.dialog.is_none());
    key(&mut a, Char('M'));
    assert!(!has(&a, Run) && !has(&a, DeleteRow));
    assert!(a.tab().query.session.is_none());
}

#[test]
fn command_prefix_recent_actions_aliases_and_replaced_catalog() {
    let mut a = App::new();
    a.act(Palette);
    a.input(Event::Paste(">downl".into()));
    assert_eq!(panel(&a).entries[panel(&a).matches[0]].action, Export);
    ctrl(&mut a, 'u');
    a.input(Event::Paste(">download".into()));
    assert_eq!(panel(&a).entries[panel(&a).matches[0]].action, Export);
    ctrl(&mut a, 'u');
    a.input(Event::Paste(">codex".into()));
    assert_eq!(panel(&a).entries[panel(&a).matches[0]].action, Agents);
    ctrl(&mut a, 'u');
    a.input(Event::Paste(">pin column".into()));
    key(&mut a, Enter);
    a.act(Palette);
    assert_eq!(panel(&a).entries[0].action, Pin);
    let mut a = query_fixture("DEV");
    a.sources[0].install(crate::demo::completion_catalog().clone());
    a.act(Palette);
    a.input(Event::Paste("@users".into()));
    settle(&mut a);
    a.sources[0].install(Default::default());
    key(&mut a, Enter);
    assert!(a.notice.contains("Context changed") && !a.busy());
}

#[test]
fn moving_the_selection_or_browsing_another_tab_cannot_redirect_run() {
    let mut a = query_fixture("PROD");
    a.active().editor = crate::editor::Editor::new("SELECT 1;\nSELECT 2;");
    a.active().editor.click(0, 0, false);
    a.active().editor.click(9, 0, true);
    a.act(Palette);
    a.input(Event::Paste(">F5".into()));
    a.active().editor.click(0, 1, false);
    a.active().editor.click(9, 1, true);
    key(&mut a, Enter);
    assert!(a.dialog.is_none() && a.notice.contains("Context changed"));
    a.act(New);
    a.active().editor.insert("SELECT 3;");
    a.focus(Pane::Queries);
    key(&mut a, Up);
    key(&mut a, Char('M'));
    assert!(has(&a, Switch(0)) && !has(&a, Run));
    assert_eq!(a.current, 1);
    key(&mut a, Enter);
    assert_eq!(a.current, 0);
    assert!(a.tabs.iter().all(|t| t.query.session.is_none()));
}

#[test]
fn denied_login_does_not_offer_to_repeat_the_run() {
    let mut a = query_fixture("DEV");
    a.sources[0].login = |_| Err("Login denied for test profile".into());
    a.active().editor.insert("SELECT 1;");
    key(&mut a, F(5));
    settle(&mut a);
    assert!(a.tab().query.messages.contains("No SQL sent"));
    assert!(a.tab().query.lost);
    a.focus(Pane::Editor);
    key(&mut a, Char('M'));
    assert!(!has(&a, Run));
    a.input(Event::Paste("F5".into()));
    assert!(paint(&mut a, 80, 24).contains("Session closed"));
    key(&mut a, Enter);
    assert!(a.tab().query.run.is_none() && a.tab().editor.text() == "SELECT 1;");
}

#[test]
fn database_tools_explain_blocked_operations_and_stop_existing_restore_locally() {
    let mut app = query_fixture("DEV");
    app.sources[0].login = |_| panic!("Must not connect");
    app.databases = Some(Databases {
        entries: vec![radverk::db::Database {
            name: "sample_db".into(),
            accessible: false,
            change_key: None,
            owner: String::new(),
            status: "ONLINE".into(),
        }],
        status: "",
        job: None,
    });
    app.focus(Pane::Objects);
    for (width, label) in [
        (24, "M Back"),
        (29, "M Back"),
        (30, "M Tools Back"),
        (31, "M Tools Back"),
    ] {
        app.splits.sidebar = Some(width);
        let screen = paint(&mut app, 120, 34);
        let title = screen
            .lines()
            .find(|line| line.contains("[2] Databases"))
            .unwrap();
        assert!(title.contains(label), "{title}");
        click(&mut app, ContextMenu);
        assert!(paint(&mut app, 120, 34).contains("Database tools"));
        key(&mut app, Esc);
    }
    app.splits.sidebar = None;
    key(&mut app, Char('M'));
    app.input(Event::Paste("backup".into()));
    let screen = paint(&mut app, 80, 24);
    assert!(
        screen.contains("Database tools")
            && screen.contains("sample_db")
            && screen.contains("Blocked · no access"),
        "{screen}"
    );
    key(&mut app, Enter);
    assert!(matches!(app.dialog, Some(Dialog::Palette(_))));
    key(&mut app, Esc);
    app.act(RestoreDatabase);
    app.input(Event::Paste("/data/test.bak".into()));
    key(&mut app, Tab);
    app.input(Event::Paste("sample_db".into()));
    key(&mut app, Enter);
    assert!(paint(&mut app, 80, 24).contains("already exists") && !app.busy());
}

#[test]
fn settings_preview_esc_restores_theme_and_key_test_cannot_run() {
    use crate::settings::{Command as C, Item};
    let mut app = App::new();
    let frame = |app: &mut App| {
        let mut term = Terminal::new(TestBackend::new(80, 24)).unwrap();
        term.draw(|f| ui::draw(f, app)).unwrap();
        term.backend().buffer().clone()
    };
    let before = frame(&mut app);
    app.act(Settings);
    app.act(Preference(C::Select(Item::Theme)));
    key(&mut app, Enter);
    assert!(app.light_theme());
    paint(&mut app, 80, 24);
    key(&mut app, Char('t'));
    key(&mut app, F(5));
    assert!(paint(&mut app, 80, 24).contains("Reserved"));
    assert!(app.tab().job.is_none());
    key(&mut app, Esc);
    key(&mut app, Esc);
    assert!(!app.light_theme());
    assert_eq!(frame(&mut app), before);
    app.act(Settings);
    app.act(Preference(C::Select(Item::Bindings)));
    key(&mut app, Enter);
    ctrl(&mut app, 's');
    let entries = crate::palette::available(&app);
    assert!(
        entries
            .iter()
            .any(|e| e.action == Layout && e.key == "Ctrl+B")
    );
    ctrl(&mut app, 'b');
    assert!(matches!(app.dialog, Some(Dialog::Layout(_))));
}

#[test]
fn jobs_keep_attention_rows_and_only_copy_the_local_report() {
    use crate::jobs::Command as C;
    let mut app = App::new();
    let focus = app.focus;
    app.active().save_error = Some("private-save-diagnostic".into());
    app.inbox
        .finished(app.tab().id, "sensitive SQL literal", 123);
    app.act(JobsPanel);
    paint(&mut app, 80, 24);
    click(&mut app, JobCommand(C::Read));
    assert_eq!(app.inbox.unread(), 0);
    assert!(paint(&mut app, 80, 24).contains("Save failed"));
    click(&mut app, JobCommand(C::Doctor));
    settle(&mut app);
    let screen = paint(&mut app, 80, 24);
    let Some(Dialog::Jobs(panel)) = &app.dialog else {
        panic!()
    };
    let text = panel.preview.as_ref().unwrap();
    assert!(!text.contains("private") && !text.contains("sensitive") && !text.contains('/'));
    for line in text.lines() {
        assert!(screen.contains(line), "{line} in {screen}")
    }
    assert!(text.contains("Code signature"));
    key(&mut app, Char('s'));
    settle(&mut app);
    let screen = paint(&mut app, 80, 24);
    assert!(!screen.contains("Code signature") && screen.contains("SQL helper"));
    key(&mut app, Char('t'));
    settle(&mut app);
    assert!(
        matches!(&app.dialog,Some(Dialog::Jobs(p)) if p.preview.as_deref()==Some(&format!("- Radverk  {}",crate::cli::VERSION)))
    );
    key(&mut app, Esc);
    key(&mut app, Esc);
    assert!(app.focus == focus);
}

#[test]
fn appearance_preview_restores_every_workspace_role_on_escape() {
    use crate::settings::{Command as C, Item};
    let mut app = App::new();
    let before = paint(&mut app, 80, 24);
    app.act(Settings);
    for item in [Item::Accent, Item::Contrast, Item::Corners] {
        app.act(Preference(C::Select(item)));
        key(&mut app, Enter);
        assert!(app.appearance(item));
    }
    let screen = paint(&mut app, 80, 24);
    assert!(
        screen.contains("Rounded") && screen.contains("Blue") && screen.contains("High"),
        "{screen}"
    );
    key(&mut app, Esc);
    assert!(
        !app.appearance(Item::Accent)
            && !app.appearance(Item::Contrast)
            && !app.appearance(Item::Corners)
    );
    assert_eq!(before, paint(&mut app, 80, 24));
}

#[test]
fn remap_requires_a_conflict_decision_and_preserves_inverse_help() {
    let mut a = App::new();
    a.act(Settings);
    key(&mut a, Char('k'));
    key(&mut a, F(5));
    assert!(paint(&mut a, 80, 24).contains("Reserved"));
    ctrl(&mut a, 'o');
    assert!(paint(&mut a, 80, 24).contains("Conflict with Open file"));
    key(&mut a, Enter);
    key(&mut a, Down);
    ctrl(&mut a, 'o');
    key(&mut a, Enter);
    key(&mut a, Esc);
    ctrl(&mut a, 's');
    assert_eq!(a.shortcut(Layout), Some("Ctrl+B"));
    assert_eq!(a.shortcut(Open), Some("F1"));
    assert_eq!(a.shortcut(Project), Some("Ctrl+O"));
    let mut h = crate::help::Panel::new(&a);
    h.category = crate::help::Category::General;
    assert!(
        h.entries()
            .iter()
            .any(|e| e.key == "Ctrl+B" && e.label.contains("layout"))
    );
    ctrl(&mut a, 'b');
    assert!(matches!(a.dialog, Some(Dialog::Layout(_))));
}

#[test]
fn extra_keys_conflict_and_reassign_without_intercepting_sql() {
    use crate::settings::Command as C;
    let mut a = App::new();
    let chord = KeyEvent::new(Char('j'), crossterm::event::KeyModifiers::ALT);
    a.act(Settings);
    key(&mut a, Char('k'));
    a.act(Preference(C::Choose(5)));
    a.input(Event::Key(chord));
    key(&mut a, Enter);
    a.act(Preference(C::Choose(6)));
    a.input(Event::Key(chord));
    assert!(paint(&mut a, 80, 24).contains("in use by Settings"));
    key(&mut a, Enter);
    key(&mut a, Esc);
    ctrl(&mut a, 's');
    assert_eq!(a.extra_key(chord), Some(JobsPanel));
    a.editing = true;
    assert_eq!(a.extra_key(chord), None);
    a.editing = false;
    let mut h = crate::help::Panel::new(&a);
    h.query = Some("Alt+J".into());
    assert!(h.entries().iter().any(|e| e.label == "Jobs"));
    a.input(Event::Key(chord));
    assert!(matches!(a.dialog, Some(Dialog::Jobs(_))));
}

#[test]
fn query_palette_only_offers_agent_lock_for_the_active_tab() {
    let mut app = query_fixture("DEV");
    app.act(New);
    app.act(Switch(1));
    let lock = EditorCommand(crate::editor::commands::Command::AgentLock);
    ctrl(&mut app, 'p');
    assert!(has(&app, lock));
    app.input(Event::Paste("lock agent edits".into()));
    key(&mut app, Enter);
    assert!(app.tabs[1].agent_edits_locked);
    key(&mut app, Up);
    assert_eq!(app.tab_cursor, 0);
    ctrl(&mut app, 'p');
    assert!(!has(&app, lock));
    key(&mut app, Esc);
    key(&mut app, Down);
    ctrl(&mut app, 'p');
    let palette = panel(&app);
    assert_ne!(palette.entries[palette.matches[0]].action, lock);
    app.input(Event::Paste("unlock agent edits".into()));
    key(&mut app, Enter);
    assert!(!app.tabs[1].agent_edits_locked && !app.tabs[0].agent_edits_locked);
}

#[test]
fn remove_column_filter_previews_remaining_groups_and_preserves_sort_for_undo() {
    use crossterm::event::MouseButton::Right as Secondary;
    use radverk::grid::Value::*;
    let mut app = App::new();
    app.focus(Pane::Results);
    app.active().grid = super::compare::grid(
        &["Id", "City", "Tag"],
        vec![
            vec![Number(1), Text("Lund".into()), Text("Blue".into())],
            vec![Number(2), Text("Umeå".into()), Text("Red".into())],
            vec![Number(3), Text("Lund".into()), Text("Red".into())],
        ],
    );
    app.act(Sort(0));
    app.act(AddSort(2));
    let before = ":!2 = Lund && 1 = 1 && 3 = Blue || 2 null || 1 = 2 && 2 != Umeå";
    let after = ":!1 = 1 && 3 = Blue || 1 = 2";
    key(&mut app, Char('/'));
    app.input(Event::Paste(before.into()));
    key(&mut app, Enter);
    let original = app.tab().grid.local_order();
    assert_eq!(app.tab().grid.visible, [0]);
    paint(&mut app, 120, 34);
    let r = find(&app, Cell(0, 1));
    mouse(&mut app, Mouse::Down(Secondary), r.x, r.y);
    assert!(panel(&app).context && has(&app, Clear));
    let label = "Remove column filter";
    app.input(Event::Paste(label.into()));
    assert!(paint(&mut app, 80, 24).contains(label));
    assert_eq!(panel(&app).matches.len(), 1);
    let cmd = PickCommand(panel(&app).matches[0]);
    click(&mut app, cmd);
    assert!(paint(&mut app, 80, 24).contains(after));
    key(&mut app, Esc);
    assert!(app.tab().grid.local_order() == original);
    key(&mut app, Char('M'));
    app.input(Event::Paste(label.into()));
    key(&mut app, Enter);
    key(&mut app, Enter);
    assert_eq!(app.tab().grid.filter, after);
    assert_eq!(app.tab().grid.visible, [0, 1]);
    assert_eq!(app.tab().grid.local_order().keys, original.keys);
    key(&mut app, Char('/'));
    key(&mut app, F(5));
    assert!(app.tab().grid.local_order() == original);
    assert_eq!(app.tab().grid.visible, [0]);
    assert!(app.history.is_empty() && !app.busy());
}

#[test]
fn remove_column_filter_uses_source_numbers_and_ignores_free_text() {
    let mut app = App::new();
    app.focus(Pane::Results);
    let g = &mut app.active().grid;
    g.move_column(0, true).unwrap();
    g.filter = ":2 starts Sa || 1 null || 2 contains LUND".into();
    assert_eq!(
        g.filter_without_column(0).as_deref(),
        Some(":2 starts Sa || 2 contains LUND")
    );
    assert_eq!(g.filter_without_column(2), None);
    g.filter = ":1 null || 1 = 4".into();
    g.refresh();
    g.select(0, 0, false);
    key(&mut app, Char('M'));
    assert!(has(&app, RemoveColumnFilter));
    app.input(Event::Paste("Remove column filter".into()));
    key(&mut app, Enter);
    key(&mut app, Enter);
    assert!(app.tab().grid.filter.is_empty());
    assert_eq!(app.tab().grid.visible.len(), app.tab().grid.rows.len());
    for text in ["::1 null", "Stockholm", ":2 null"] {
        app.active().grid.filter = text.into();
        app.active().grid.refresh();
        key(&mut app, Char('M'));
        assert!(has(&app, Clear) && !has(&app, RemoveColumnFilter));
        key(&mut app, Esc);
    }
}

#[test]
fn job_filters_and_read_marks_follow_notices_even_as_tabs_change() {
    use crate::jobs::Filter::*;
    let mut a = query_fixture("DEV");
    let id = a.tab().id;
    a.inbox.finished(id, "Failed", 1);
    a.inbox.finished(id, "Done", 2);
    a.act(New);
    let current = a.tab().id;
    assert_ne!(id, current);
    assert_eq!(a.job_counts(), [0, 1, 2]);
    for width in [80, 99, 100, 132] {
        paint(&mut a, width, 24);
        for f in [Running, Attention, Unread] {
            find(&a, JobFilter(f));
        }
    }
    click(&mut a, JobFilter(Unread));
    paint(&mut a, 80, 24);
    key(&mut a, Down);
    a.inbox.finished(current, "Done", 3);
    key(&mut a, Char('m'));
    assert_eq!(a.job_counts(), [0, 1, 2]);
    assert!(
        a.job_rows(Unread)
            .iter()
            .all(|r| !r.text.contains("Failed"))
    );
    paint(&mut a, 80, 24);
    key(&mut a, Char('!'));
    paint(&mut a, 80, 24);
    key(&mut a, Enter);
    assert_eq!(a.tab().id, id);
    a.close(false);
    assert_eq!(a.tab().id, current);
    a.act(JobFilter(Attention));
    assert!(paint(&mut a, 80, 24).contains("Closed tab"));
    key(&mut a, Enter);
    assert_eq!(a.tab().id, current);
    assert!(a.notice.contains("closed"));
}

#[test]
fn stale_job_cancellation_cannot_hit_the_next_query_on_the_same_tab() {
    use crate::jobs::Filter;
    let mut a = App::new();
    let (_tx, rx) = std::sync::mpsc::channel();
    a.active().job = Some(rx);
    a.act(JobFilter(Filter::Running));
    assert!(paint(&mut a, 80, 24).contains("F6 Stop"));
    a.active().start += Duration::from_secs(1);
    key(&mut a, F(6));
    assert!(a.tab().job.is_some());
    paint(&mut a, 80, 24);
    key(&mut a, F(6));
    assert!(a.tab().job.is_some());
    key(&mut a, Down);
    paint(&mut a, 80, 24);
    key(&mut a, F(6));
    assert!(a.tab().job.is_none());
}

#[test]
#[ignore = "uses the disposable database from scripts/test-mssql.py"]
fn isolated_job_cancel_only_selected_query() {
    let mut a = isolated_sources();
    let first = a.current;
    a.active()
        .editor
        .insert("WAITFOR DELAY '00:00:12'; SELECT 111;");
    a.act(Run);
    a.act(New);
    let second = a.current;
    a.active()
        .editor
        .insert("WAITFOR DELAY '00:00:02'; SELECT 222;");
    a.act(Run);
    assert_eq!(a.job_counts()[0], 2);
    a.act(JobFilter(crate::jobs::Filter::Running));
    paint(&mut a, 80, 24);
    key(&mut a, F(6));
    assert!(paint(&mut a, 80, 24).contains("cancel requested"));
    assert_eq!(a.current, second);
    key(&mut a, Esc);
    settle_with_timeout(&mut a, Duration::from_secs(20));
    assert_eq!(
        a.tabs[first].status, "Cancelled",
        "{}",
        a.tabs[first].query.messages
    );
    assert_eq!(a.tabs[second].status, "Done");
    assert_eq!(a.tabs[second].grid.rows[0][0].raw(), "222");
}

#[test]
fn switching_object_lists_does_not_turn_demo_or_read_keys_into_database_commands() {
    let mut demo = App::new();
    key(&mut demo, Char('2'));
    key(&mut demo, Char('c'));
    assert!(matches!(demo.dialog, Some(Dialog::Profiles(_))));

    let mut app = query_fixture("DEV");
    app.sources[0].login = |_| Err("Offline fixture".into());
    for c in "co".chars() {
        key(&mut app, Char(c));
    }
    assert_eq!(app.tab().editor.text(), "co");
    key(&mut app, Esc);
    key(&mut app, Char('2'));
    key(&mut app, Char('c'));
    assert!(app.dialog.is_none());
    key(&mut app, Char('M'));
    assert!(
        panel(&app)
            .entries
            .iter()
            .any(|e| e.action == NewCsv && e.key.is_empty())
    );
    app.input(Event::Paste("table from csv".into()));
    key(&mut app, Enter);
    assert!(matches!(app.dialog, Some(Dialog::NewCsv(_))));
    key(&mut app, Esc);
    key(&mut app, Char('d'));
    assert!(app.databases.is_some());
    for c in ['c', 'o'] {
        key(&mut app, Char(c));
        assert!(app.dialog.is_none());
    }
    settle(&mut app);
    for (action, label) in [
        (RestoreDatabase, "Restore database"),
        (CreateDatabase, "Create database"),
    ] {
        ctrl(&mut app, 'p');
        assert!(
            panel(&app)
                .entries
                .iter()
                .any(|e| e.action == action && e.key.is_empty())
        );
        app.input(Event::Paste(label.into()));
        key(&mut app, Enter);
        assert!(matches!(app.dialog, Some(Dialog::Database(_))));
        for c in ['c', 'o'] {
            key(&mut app, Char(c));
        }
        let Some(Dialog::Database(form)) = &app.dialog else {
            panic!("Input closed the database form");
        };
        match action {
            RestoreDatabase => assert_eq!(form.file, "co"),
            CreateDatabase => assert_eq!(form.name, "co"),
            _ => unreachable!(),
        }
        key(&mut app, Esc);
        assert!(app.dialog.is_none() && !app.busy());
    }
    key(&mut app, Char('d'));
    assert!(app.databases.is_none());
    key(&mut app, Char('c'));
    assert!(app.dialog.is_none());
    assert_eq!(app.tab().editor.text(), "co");
}

#[test]
fn demo_connection_context_uses_the_row_under_the_pointer() {
    let mut app = App::new();
    let prod = demo::target(Environment::Prod);
    paint(&mut app, 120, 34);
    let r = find(&app, Target(prod));
    mouse(
        &mut app,
        Mouse::Down(crossterm::event::MouseButton::Right),
        r.x,
        r.y,
    );
    assert!(paint(&mut app, 80, 24).contains("Selected   PROD"));
    assert_ne!(app.tab().target, prod);
    app.input(Event::Paste("New query tab".into()));
    key(&mut app, Enter);
    assert_eq!(app.tab().target, prod);
    assert!(app.history.is_empty());
}

#[test]
fn all_commands_keeps_quick_query_target_visible_while_browsing_tabs() {
    let (mut app, _dir) = super::library::fixture();
    super::library::seed(&mut app, "Sessions.sql", "SELECT 26;");
    super::library::bind(&mut app, "Sessions", '1');
    app.act(New);
    app.focus(Pane::Queries);
    key(&mut app, Up);
    assert_ne!(app.current, app.tab_cursor);
    key(&mut app, Char('M'));
    app.input(Event::Paste(">Sessions.sql".into()));
    ctrl(&mut app, 'p');
    let screen = paint(&mut app, 80, 24);
    assert!(
        screen.contains("Run on   PROD · fixture / radverk_test"),
        "{screen}"
    );
    key(&mut app, Esc);
    assert!(app.tab().query.session.is_none());
}
