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
