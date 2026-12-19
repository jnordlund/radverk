use super::{
    app::{
        Action::{self, *},
        App, Dialog,
    },
    demo, ui,
};
use crate::{
    browse::Command::*, history::Command::PickHistory, provision::Command::*,
    relations::Command::FollowRelation,
};
use crossterm::event::{
    Event,
    KeyCode::{self, *},
    KeyEvent, KeyModifiers as Mods,
    MouseButton::Left as L,
    MouseEvent, MouseEventKind as Mouse,
};
use ratatui::{Terminal, backend::TestBackend, layout::Rect};
use std::time::{Duration, Instant};

pub(crate) fn paint(app: &mut App, w: u16, h: u16) -> String {
    let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
    term.draw(|f| ui::draw(f, app)).unwrap();
    term.backend()
        .buffer()
        .content
        .iter()
        .map(|cell| cell.symbol())
        .collect()
}
pub(crate) fn key(app: &mut App, k: KeyCode) {
    app.input(Event::Key(KeyEvent::new(k, Mods::empty())))
}
fn ctrl(app: &mut App, c: char) {
    app.input(Event::Key(KeyEvent::new(Char(c), Mods::CONTROL)))
}
fn find(app: &App, a: Action) -> Rect {
    app.hits
        .iter()
        .find(|(_, id)| *id == a)
        .unwrap_or_else(|| panic!("Missing {a:?}"))
        .0
}
fn mouse(app: &mut App, kind: Mouse, x: u16, y: u16) {
    app.input(Event::Mouse(MouseEvent {
        kind,
        column: x,
        row: y,
        modifiers: Mods::empty(),
    }))
}
fn click(app: &mut App, a: impl Into<Action>) {
    let r = find(app, a.into());
    mouse(app, Mouse::Down(L), r.x, r.y);
    mouse(app, Mouse::Up(L), r.x, r.y);
}

#[test]
fn fixed_sizes_keep_target_selection_and_hit_areas() {
    let mut a = App::new();
    for (w, h) in [(160, 46), (120, 34), (80, 24), (99, 25), (100, 24)] {
        a.input(Event::Resize(w, h));
        let s = paint(&mut a, w, h);
        assert!(s.contains("DEV / Demo") && s.contains("SIMULATED") && s.contains("Row detail"));
        assert_eq!(s.contains("Connections"), w >= 100);
        assert_eq!(a.tab().grid.copy().unwrap(), "Sara");
        assert!(
            a.hits
                .iter()
                .all(|(r, _)| r.right() <= w && r.bottom() <= h)
        );
        for n in 0..5 {
            key(&mut a, Char((b'1' + n) as char));
            paint(&mut a, w, h);
            assert_eq!(a.focus, n as usize);
            let area = a.panels[n as usize];
            mouse(&mut a, Mouse::Down(L), area.x + 3, area.y);
            assert_eq!(a.focus, n as usize);
        }
    }
    assert!(paint(&mut a, 60, 15).contains("Resize"));
    assert!(a.hits.is_empty());
    assert!(paint(&mut a, 120, 34).contains("Sara"));
}

#[test]
fn resize_preserves_editor_focus_grid_range_and_inspector() {
    let mut app = App::new();
    paint(&mut app, 120, 34);
    let start = find(&app, Cell(0, 1));
    let end = find(&app, Cell(1, 2));
    mouse(&mut app, Mouse::Down(L), start.x, start.y);
    mouse(&mut app, Mouse::Drag(L), end.x, end.y);
    let range = app.tab().grid.copy().unwrap();
    assert_eq!(range, "Erik\tEk\nSara\tDahl");
    app.input(Event::Resize(80, 24));
    paint(&mut app, 80, 24);
    // A drag from the old layout must not extend the selection on the new one.
    let other = find(&app, Cell(2, 1));
    mouse(&mut app, Mouse::Drag(L), other.x, other.y);
    mouse(&mut app, Mouse::Up(L), other.x, other.y);
    assert_eq!(app.tab().grid.copy().unwrap(), range);
    assert_eq!(app.focus, 4);
    let editor = find(&app, Editor);
    mouse(&mut app, Mouse::Down(L), editor.x, editor.y);
    mouse(&mut app, Mouse::Drag(L), editor.x + 6, editor.y);
    mouse(&mut app, Mouse::Up(L), editor.x + 6, editor.y);
    for (w, h) in [(160, 46), (79, 24), (80, 23), (80, 24), (120, 34)] {
        app.input(Event::Resize(w, h));
        let screen = paint(&mut app, w, h);
        if w < 80 || h < 24 {
            assert!(screen.contains("Resize"));
            app.input(Event::Paste("invisible".into()));
            key(&mut app, Char('5'));
            key(&mut app, F(5));
            mouse(&mut app, Mouse::ScrollDown, 20, 12);
        } else {
            assert!(screen.contains("Run selection F5") && screen.contains("INSERT"));
        }
        assert_eq!(app.focus, 3);
        assert!(app.editing && app.tab().grid.detail);
        assert_eq!(app.tab().grid.copy().unwrap(), range);
        assert_eq!(app.tab().editor.selected().as_deref(), Some("SELECT"));
        assert_eq!(app.tab().editor.text(), demo::SAMPLE);
        assert_eq!(app.tab().last_sql, demo::SAMPLE);
    }
}

#[test]
fn compact_sidebar_stays_in_place_during_selection() {
    let mut app = App::new();
    key(&mut app, Esc);
    key(&mut app, Char('1'));
    paint(&mut app, 80, 24);
    let start = find(&app, Cell(0, 1));
    let end = find(&app, Cell(1, 2));
    mouse(&mut app, Mouse::Down(L), start.x, start.y);
    paint(&mut app, 80, 24);
    assert_eq!(find(&app, Cell(1, 2)), end);
    mouse(&mut app, Mouse::Drag(L), end.x, end.y);
    paint(&mut app, 80, 24);
    mouse(&mut app, Mouse::Up(L), end.x, end.y);
    assert!(!paint(&mut app, 80, 24).contains("Connections"));
    assert_eq!(app.tab().grid.copy().unwrap(), "Erik\tEk\nSara\tDahl");

    key(&mut app, Char('2'));
    paint(&mut app, 80, 24);
    let r = find(&app, Editor);
    mouse(&mut app, Mouse::Down(L), r.x, r.y);
    paint(&mut app, 80, 24);
    assert_eq!(find(&app, Editor), r);
    mouse(&mut app, Mouse::Drag(L), r.x + 6, r.y);
    mouse(&mut app, Mouse::Up(L), r.x + 6, r.y);
    assert!(!paint(&mut app, 80, 24).contains("Connections"));
    assert_eq!(app.tab().editor.selected().as_deref(), Some("SELECT"));
}

#[test]
fn undersized_terminal_blocks_hidden_actions_but_allows_cancel_and_clean_exit() {
    let mut app = App::new();
    paint(&mut app, 70, 20);
    key(&mut app, Char('1'));
    assert_eq!(app.focus, 4);
    key(&mut app, Char('q'));
    assert!(app.quit);

    let mut app = App::new();
    app.act(Switch(2));
    app.act(Run);
    assert!(app.tab().job.is_some());
    paint(&mut app, 80, 20);
    key(&mut app, F(6));
    assert!(app.tab().job.is_none());
    assert!(app.tab().grid.partial);

    let mut app = App::new();
    app.act(New);
    app.input(Event::Paste("unsaved".into()));
    key(&mut app, Esc);
    key(&mut app, Char('q'));
    assert!(paint(&mut app, 80, 24).contains("Discard unsaved SQL?"));
    paint(&mut app, 79, 24);
    key(&mut app, Char('y'));
    assert!(!app.quit);
    assert!(paint(&mut app, 120, 34).contains("Discard unsaved SQL?"));
    click(&mut app, Dismiss);
    assert_eq!(app.tab().editor.text(), "unsaved");
}

#[test]
fn editor_shortcuts_and_paste_never_switch_panels() {
    let mut a = App::new();
    key(&mut a, Char('n'));
    for c in "select 12345q/?".chars() {
        key(&mut a, Char(c))
    }
    a.input(Event::Paste("\nq/?12345".into()));
    assert_eq!(a.tab().editor.text(), "select 12345q/?\nq/?12345");
    assert_eq!(a.focus, 3);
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
    a.act(Target(3));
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
fn alias_completion_is_modeless() {
    let mut a = App::new();
    a.act(New);
    a.input(Event::Paste("SELECT u FROM dbo.Users AS u".into()));
    a.active().editor.click(8, 0, false);
    key(&mut a, Char('.'));
    assert!(paint(&mut a, 120, 34).contains("FirstName"));
    key(&mut a, Down);
    key(&mut a, Tab);
    assert_eq!(
        a.tab().editor.text(),
        "SELECT u.FirstName FROM dbo.Users AS u"
    );
    key(&mut a, Char('q'));
    assert!(!a.quit);
}

#[test]
fn double_click_and_keyboard_preview_do_not_bypass_prod_on_rerun() {
    let mut a = App::new();
    a.act(Editor);
    ctrl(&mut a, 'a');
    a.act(Target(3));
    for by_mouse in [true, false] {
        a.act(Focus(1));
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
fn drag_fit_pin_and_horizontal_navigation_preserve_selection() {
    let mut a = App::new();
    a.act(Preview(3));
    paint(&mut a, 120, 34);
    let r = find(&a, Divider(0));
    let width = a.tab().grid.cols[0].width;
    mouse(&mut a, Mouse::Down(L), r.x, r.y);
    mouse(&mut a, Mouse::Drag(L), r.x + 5, r.y + 1);
    mouse(&mut a, Mouse::Up(L), r.x + 5, r.y + 1);
    assert_eq!(a.tab().grid.cols[0].width, width + 5);
    paint(&mut a, 120, 34);
    click(&mut a, Divider(0));
    click(&mut a, Divider(0));
    assert!(a.tab().grid.cols[0].width < width + 5);
    assert_eq!(a.tab().grid.sort, None);
    key(&mut a, Char('p'));
    for _ in 0..49 {
        key(&mut a, Right);
        paint(&mut a, 80, 24);
    }
    let s = paint(&mut a, 120, 34);
    assert!(s.contains("◆Id") && s.contains("Field50"));
    assert_eq!(a.tab().grid.col, 49);
    assert_eq!(a.tab().grid.row, 0);
}

#[test]
fn numeric_sort_filter_empty_and_untruncated_copy() {
    let mut a = App::new();
    a.act(Preview(0));
    let g = &mut a.active().grid;
    g.select(9, 0, false);
    g.sort_by(0);
    assert_eq!(g.visible[1], 1);
    assert_eq!(g.visible[9], 9);
    g.sort_by(0);
    assert_eq!(g.copy().unwrap(), "10");
    g.sort_by(0);
    g.select(0, 0, false);
    g.select(1, 1, true);
    assert_eq!(g.copy().unwrap(), "1\tAnna\n2\tJohan");
    assert_eq!(g.rows[0][5].detail(), "SQL NULL");
    assert_eq!(g.rows[1][5].detail(), "\"\" (empty string)");
    assert_eq!(g.rows[2][5].detail(), "\"NULL\"");
    g.select(2, 3, false);
    assert_eq!(g.copy().unwrap(), "Malmö");
    g.select(2, 6, false);
    assert!(g.copy().unwrap().len() > 100);
    assert!(g.rows[2][6].detail().contains('\n'));
    key(&mut a, Char('/'));
    a.input(Event::Paste("zzz-no-match".into()));
    key(&mut a, Enter);
    assert!(paint(&mut a, 80, 24).contains("No matching rows"));
    assert!(a.tab().grid.copy().is_none());
    click(&mut a, Clear);
    assert_eq!(a.tab().grid.visible.len(), 100);
}

#[test]
fn stream_limit_and_cancel_are_isolated_by_tab() {
    let mut a = App::new();
    a.act(Switch(2));
    a.act(Run);
    std::thread::sleep(Duration::from_millis(100));
    a.act(Width(4));
    a.act(Cancel);
    assert!(a.tab().job.is_none());
    assert_eq!(a.tab().grid.cols[0].width, 11);
    a.act(Run);
    a.act(Switch(0));
    let start = Instant::now();
    while a.busy() && start.elapsed() < Duration::from_secs(8) {
        a.tick();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(!a.busy());
    assert_eq!(a.tabs[2].grid.rows.len(), demo::LIMIT);
    assert_eq!(a.tabs[2].status, "Partial");
    assert_eq!(a.current, 0);
}

#[test]
#[ignore = "local latency measurement"]
fn input_to_buffer_latency() {
    let mut a = App::new();
    a.act(Switch(2));
    a.act(Focus(4));
    a.act(Run);
    let mut t = Terminal::new(TestBackend::new(160, 46)).unwrap();
    let mut samples = vec![];
    std::thread::sleep(Duration::from_millis(100));
    for i in 0..70 {
        let now = Instant::now();
        key(&mut a, Char(if i % 2 == 0 { '+' } else { '-' }));
        a.tick();
        t.draw(|f| ui::draw(f, &mut a)).unwrap();
        samples.push(now.elapsed());
    }
    samples.sort();
    println!(
        "Input to TestBackend, 160x46, n=70, p95 {:?}, {} rows received",
        samples[66],
        a.tab().grid.rows.len()
    );
    key(&mut a, F(6));
    assert!(!a.busy());
}

#[test]
fn double_click_follows_a_table_when_another_branch_collapses() {
    let mut a = App::new();
    paint(&mut a, 120, 34);
    let at = find(&a, Table(3));
    click(&mut a, Table(3));
    paint(&mut a, 120, 34);
    assert_ne!(find(&a, Table(3)).y, at.y);
    mouse(&mut a, Mouse::Down(L), at.x, at.y);
    assert_eq!(a.tab().name, "Wide");
    assert_eq!(a.tab().grid.cols.len(), 50);
}

#[test]
fn cancellation_releases_a_full_queue() {
    use std::sync::mpsc::{TrySendError, sync_channel};
    let mut a = App::new();
    let (tx, rx) = sync_channel(1);
    a.active().job = Some(rx);
    tx.try_send(demo::rows(0, 0..1)).unwrap();
    assert!(matches!(tx.try_send(vec![]), Err(TrySendError::Full(_))));
    key(&mut a, F(6));
    assert!(matches!(
        tx.try_send(vec![]),
        Err(TrySendError::Disconnected(_))
    ));
    assert!(!a.busy());
}

#[test]
fn alias_selects_correct_fixture_in_a_join() {
    for (alias, expected) in [
        ("a", Some("Account")),
        ("u", Some("FirstName")),
        ("unknown", None),
    ] {
        let mut editor = crate::editor::Editor::new(&format!(
            "SELECT {alias}. FROM dbo.Users u JOIN [dbo].[Accounts] AS a ON a.Id=u.Id"
        ));
        editor.click(8 + alias.len(), 0, false);
        editor.suggest();
        if let Some(name) = expected {
            assert!(editor.choices.iter().any(|c| c.label == name));
        } else {
            assert!(editor.choices.is_empty());
        }
    }
}

#[test]
fn streaming_preserves_filtered_row_identity() {
    let mut g = crate::grid::Grid::new(demo::schema(0), demo::rows(0, 0..12));
    g.filter = "Malmö".into();
    g.sort_by(0);
    g.sort_by(0);
    g.select(0, 0, false);
    let before = g.copy();
    g.append(demo::rows(0, 12..100));
    assert_eq!(g.copy(), before);
    assert!(g.row > 0);
}

#[test]
fn extreme_splits_keep_controls_inside_the_window() {
    let mut a = App::new();
    for w in [80, 100, 120, 160] {
        for bound in [0, u16::MAX] {
            a.splits.sidebar = Some(bound);
            a.splits.query = Some(bound);
            a.act(Editor);
            ctrl(&mut a, 'a');
            a.act(Focus(0));
            let s = paint(&mut a, w, 24);
            assert!(s.contains("DEV / Demo") && s.contains("Run selection"));
            assert!(
                a.hits
                    .iter()
                    .all(|(r, _)| r.right() <= w && r.bottom() <= 24)
            );
        }
    }
}

pub(crate) fn settle(a: &mut App) {
    settle_with_timeout(a, Duration::from_secs(3));
}

fn settle_with_timeout(a: &mut App, timeout: Duration) {
    let start = Instant::now();
    while a.busy() || a.restoring() {
        a.tick();
        a.poll_restores();
        std::thread::sleep(Duration::from_millis(1));
        assert!(
            start.elapsed() < timeout,
            "Background jobs still pending after {timeout:?}"
        );
    }
}

#[test]
fn utf8_open_save_conflict_and_save_as() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("query1.sql");
    let other = dir.path().join("query2.sql");
    fs::write(&path, "SELECT N'Malmö';\r\n").unwrap();
    let mut a = App::new();
    a.act(Help);
    paint(&mut a, 80, 24);
    click(
        &mut a,
        Shortcuts(crate::help::Command::Choose(crate::help::Category::Files)),
    );
    paint(&mut a, 80, 24);
    click(&mut a, Open);
    a.input(Event::Paste(path.to_string_lossy().to_string()));
    key(&mut a, Enter);
    settle(&mut a);
    assert_eq!(a.tab().name, "query1.sql");
    assert_eq!(a.tab().editor.text(), "SELECT N'Malmö';\n");
    assert!(!a.tab().editor.dirty());
    assert!(a.tab().last_sql.is_empty());
    a.act(Editor);
    a.input(Event::Paste("-- 12345\n".into()));
    ctrl(&mut a, 's');
    settle(&mut a);
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "-- 12345\r\nSELECT N'Malmö';\r\n"
    );
    assert!(!a.tab().editor.dirty());
    fs::write(&path, "-- external").unwrap();
    key(&mut a, Char('X'));
    ctrl(&mut a, 's');
    settle(&mut a);
    assert!(a.tab().editor.dirty());
    assert!(a.notice.contains("changed"));
    assert_eq!(fs::read_to_string(&path).unwrap(), "-- external");
    ctrl(&mut a, 'g');
    a.input(Event::Paste(other.to_string_lossy().into()));
    key(&mut a, Enter);
    settle(&mut a);
    assert!(!a.tab().editor.dirty());
    assert!(fs::read_to_string(other).unwrap().contains('X'));
}

#[test]
fn separate_live_targets_and_failed_refresh() {
    use crate::workspace::{Source, start};
    use radverk::{db::Object, storage::Profile};
    let mut a = App::new();
    for (env, db, col) in [("DEV", "One", "Alpha"), ("PROD", "Two", "Beta")] {
        let mut s = Source::new(Profile {
            id: uuid::Uuid::new_v4().to_string(),
            name: db.into(),
            host: "fixture.invalid".into(),
            #[cfg(target_os = "linux")]
            secret_service: false,
            trust_server_certificate: false,
            user: "probe".into(),
            kerberos: false,
            entra: None,
            port: 1433,
            database: db.into(),
            color: None,
            group: String::new(),
            environment: env.into(),
        });
        s.install(
            vec![Object {
                schema: "dbo".into(),
                name: "Same".into(),
                columns: vec![(col.into(), "int".into())],
                kind: radverk::db::Kind::Table,
            }]
            .into(),
        );
        a.sources.push(s);
    }
    a.tabs.clear();
    a.select_target(0);
    a.act(New);
    a.input(Event::Paste("SELECT * FROM dbo.Same AS t WHERE t.".into()));
    a.act(Suggest);
    assert_eq!(a.tab().editor.choices.len(), 1);
    assert_eq!(a.tab().editor.choices[0].label, "Alpha");
    a.active()
        .grid
        .append(vec![vec![radverk::grid::Value::Number(12)]]);
    a.select_target(1);
    a.act(New);
    a.input(Event::Paste("SELECT * FROM dbo.Same AS t WHERE t.".into()));
    a.act(Suggest);
    assert_eq!(a.tab().editor.choices.len(), 1);
    assert_eq!(a.tab().editor.choices[0].label, "Beta");
    assert!(a.tab().grid.rows.is_empty());
    a.act(Run);
    assert!(matches!(&a.dialog, Some(Dialog::Approve(_))));
    key(&mut a, Esc);
    assert!(a.tab().query.session.is_none());
    assert!(a.tab().last_sql.is_empty());
    a.select_target(0);
    assert!(paint(&mut a, 80, 24).contains("PROD / Two"));
    a.act(Switch(0));
    assert_eq!(a.tab().grid.rows.len(), 1);
    a.sources[1].job = Some(start(|| Err("Keychain access denied")));
    settle(&mut a);
    assert!(
        a.tabs[1]
            .editor
            .catalog
            .as_ref()
            .unwrap()
            .objects
            .is_empty()
    );
    assert!(
        !a.tabs[0]
            .editor
            .catalog
            .as_ref()
            .unwrap()
            .objects
            .is_empty()
    );
    assert!(a.sources[1].status.contains("denied"));
    a.act(Focus(1));
    for size in [(80, 24), (120, 34), (160, 46)] {
        let text = paint(&mut a, size.0, size.1);
        assert!(text.contains("dbo.Same"));
        assert!(!text.contains("SIMULATED"));
    }

    let catalog = &mut std::sync::Arc::make_mut(&mut a.sources[0].catalog).objects;
    catalog.push(Object {
        schema: "report".into(),
        name: "Yearly".into(),
        kind: radverk::db::Kind::View,
        columns: (0..20)
            .map(|i| (format!("field{i}"), "int".into()))
            .collect(),
    });
    paint(&mut a, 80, 24);
    click(&mut a, FindObject);
    a.input(Event::Paste("yearly".into()));
    key(&mut a, Enter);
    assert_eq!(a.sources[0].object(a.table).unwrap().name, "Yearly");
    key(&mut a, Enter);
    assert!(paint(&mut a, 80, 24).contains("field0"));
    click(&mut a, MoreColumns);
    assert!(paint(&mut a, 80, 24).contains("field5"));
    key(&mut a, PageDown);
    assert!(paint(&mut a, 80, 24).contains("field10"));
    a.input(Event::Resize(120, 34));
    assert!(paint(&mut a, 120, 34).contains("field0"));
}

pub(crate) fn query_fixture(environment: &str) -> App {
    let mut app = App::new();
    app.tabs.clear();
    app.sources = vec![crate::workspace::Source::new(radverk::storage::Profile {
        name: "fixture".into(),
        host: "127.0.0.1".into(),
        port: 1433,
        user: "radverk_probe".into(),
        kerberos: false,
        entra: None,
        database: "radverk_test".into(),
        group: String::new(),
        color: None,
        environment: environment.into(),
        id: uuid::Uuid::new_v4().to_string(),
        #[cfg(target_os = "linux")]
        secret_service: false,
        trust_server_certificate: environment == "LOCAL",
    })];
    app.select_target(0);
    app.act(New);
    app
}

#[test]
fn server_filter_shortcuts_stay_inside_the_dialog() {
    use radverk::db::{Kind, Object, browse::Operator};
    let mut app = query_fixture("PROD");
    app.sources[0].login = |_| Err("Unexpected read");
    let tab = app.active();
    tab.preview = true;
    tab.status = "Table preview";
    tab.cell.object = Some(Object {
        schema: "dbo".into(),
        name: "Items".into(),
        kind: Kind::Table,
        columns: vec![("Preview".into(), "nvarchar".into())],
    });
    app.focus(4);
    paint(&mut app, 80, 24);
    click(&mut app, ServerFilter);
    key(&mut app, Tab);
    key(&mut app, Enter);
    assert!(paint(&mut app, 80, 24).contains("Enter text to find"));
    app.input(Event::Paste("one\ntwo".into()));
    assert!(paint(&mut app, 80, 24).contains("Paste a single value"));
    key(&mut app, BackTab);
    key(&mut app, Char('2'));
    ctrl(&mut app, 'r');
    let Some(Dialog::Server(draft)) = &app.dialog else {
        panic!("Expected an open server filter");
    };
    let crate::browse::Rule::Filter(f) = &draft.rule else {
        panic!()
    };
    assert_eq!(f.op, Operator::Equals);
    assert_eq!(f.value, "2");
    key(&mut app, Esc);
    assert_eq!(app.focus, 4);
    assert!(app.tab().cell.page.filters.is_empty());
    assert!(!app.busy());
}

#[test]
fn preview_rules_scroll_and_cancel_without_changing_the_page() {
    use radverk::db::{
        Kind, Object,
        browse::{Filter, Operator, SortKey},
    };
    let mut app = query_fixture("PROD");
    let tab = app.active();
    tab.preview = true;
    tab.status = "Table preview";
    let column = tab.grid.cols[0].name.clone();
    tab.cell.object = Some(Object {
        schema: "dbo".into(),
        name: "Example".into(),
        kind: Kind::Table,
        columns: vec![(column.clone(), "int".into())],
    });
    tab.cell.page.filters = (1..=6)
        .map(|i| Filter {
            column: column.clone(),
            op: Operator::NotEqual,
            value: i.to_string(),
        })
        .collect();
    tab.cell.page.sorts = vec![SortKey {
        column,
        descending: true,
    }];
    let original = tab.cell.page.clone();
    app.focus(4);
    for w in [80, 100, 120, 160] {
        let screen = paint(&mut app, w, 24);
        if w == 80 {
            assert!(screen.contains("f 6 filters"));
        }
        assert!(find(&app, ServerFilter).right() < find(&app, ServerSort).x);
        assert!(find(&app, ServerSort).right() < find(&app, InsertRow).x);
    }
    key(&mut app, Char('f'));
    key(&mut app, Up);
    assert!(paint(&mut app, 80, 24).contains("Apply updates rule 6"));
    click(&mut app, PickRule(3));
    assert!(paint(&mut app, 80, 24).contains("Apply updates rule 4"));
    click(&mut app, AddFilter);
    assert!(paint(&mut app, 80, 24).contains("Apply adds rule 7"));
    key(&mut app, Esc);
    key(&mut app, Char('o'));
    key(&mut app, BackTab);
    assert!(
        matches!(&app.dialog, Some(Dialog::Server(d)) if matches!(&d.rule, crate::browse::Rule::Sort(s) if !s.descending))
    );
    key(&mut app, Esc);
    assert_eq!(app.tab().cell.page, original);
    assert!(!app.busy());
}

#[test]
fn row_commands_cannot_write_editor_results_or_replay_failed_reads() {
    let mut app = query_fixture("PROD");
    app.focus(4);
    for command in [Char('i'), Delete] {
        key(&mut app, command);
        assert!(app.dialog.is_none() && !app.busy());
        assert!(app.notice.contains("Read-only grid"));
    }
    app.sources[0].login = |_| Err("Synthetic read failure");
    let tab = app.active();
    tab.preview = true;
    tab.cell.object = Some(radverk::db::Object {
        schema: "dbo".into(),
        name: "Items".into(),
        kind: radverk::db::Kind::Table,
        columns: vec![],
    });
    tab.cell.pending = Some(crate::workspace::start(|| {
        Ok(crate::cell::Applied::Deleted)
    }));
    settle(&mut app);
    assert!(
        app.tab()
            .cell
            .message()
            .contains("Committed. Reload failed.")
    );
    app.act(Results);
    app.act(InsertRow);
    assert!(app.notice.contains("Committed. Reload failed."));
    app.act(Export);
    assert!(app.dialog.is_none() && !app.busy());
    app.act(Reload);
    settle(&mut app);
    assert!(
        app.tab()
            .cell
            .message()
            .contains("Committed. Reload failed.")
    );
}

#[test]
fn failed_preview_retries_preserve_an_unknown_write_outcome() {
    use radverk::db::{Kind, Object};
    let mut app = query_fixture("DEV");
    app.sources[0].login = |_| Err("Synthetic read failure");
    let tab = app.active();
    tab.preview = true;
    tab.cell.object = Some(Object {
        schema: "dbo".into(),
        name: "Items".into(),
        kind: Kind::Table,
        columns: vec![],
    });
    tab.cell.pending = Some(crate::workspace::start(|| Err("Outcome unknown.")));
    settle(&mut app);
    for _ in 0..2 {
        app.act(Reload);
        settle(&mut app);
        let screen = paint(&mut app, 80, 24);
        assert!(screen.contains("Synthetic read failure") && screen.contains("Outcome unknown."));
        assert!(!screen.contains("Committed"));
        app.act(Results);
        assert_eq!(app.tab().editable().unwrap_err(), "Outcome unknown.");
    }
}

impl crate::workspace::Source {
    fn fixture_row(&mut self, name: &str) -> usize {
        let index = self
            .catalog
            .objects
            .iter()
            .position(|obj| {
                obj.name.eq_ignore_ascii_case(name) || obj.label().eq_ignore_ascii_case(name)
            })
            .unwrap();
        self.reveal(index).unwrap()
    }
}

fn isolated_sources() -> App {
    use radverk::{db, storage::Secret};
    let mut app = query_fixture("DEV");
    app.sources.push(query_fixture("PROD").sources.remove(0));
    for s in &mut app.sources {
        s.profile.port = std::env::var("RADVERK_TEST_PORT").unwrap().parse().unwrap();
        s.login = |p| {
            let password = Secret::new(std::env::var("RADVERK_TEST_PASSWORD").unwrap());
            let mut cfg = db::config(p, &password)?;
            cfg.trust_cert_ca(std::env::var("RADVERK_TEST_CERT").unwrap());
            Ok(cfg)
        };
    }
    app
}

fn isolated_app() -> App {
    let mut app = isolated_sources();
    for s in &mut app.sources {
        s.refresh();
    }
    // Allow both initial catalog connections to finish on a cold SQL Server.
    settle_with_timeout(&mut app, Duration::from_secs(30));
    for s in &app.sources {
        assert!(!s.catalog.objects.is_empty(), "{}", s.status);
    }
    app
}

#[test]
#[ignore = "requires scripts/test-mssql.py --catalog"]
fn large_catalog() {
    let mut app = isolated_sources();
    app.act(Focus(1));
    for attempt in 1..=3 {
        let start = Instant::now();
        app.act(Refresh);
        assert!(app.busy());
        settle_with_timeout(&mut app, Duration::from_secs(30));
        let load = start.elapsed();
        let source = &mut app.sources[0];
        let tables = source
            .catalog
            .objects
            .iter()
            .filter(|o| o.schema.starts_with("scale"));
        assert_eq!(tables.clone().count(), 2_000, "{}", source.status);
        assert_eq!(tables.map(|o| o.columns.len()).sum::<usize>(), 40_000);
        paint(&mut app, 80, 24);
        let start = Instant::now();
        app.act(FindObject);
        app.input(Event::Paste("field19_99_18".into()));
        assert!(app.busy());
        settle(&mut app);
        let search = start.elapsed();
        assert!(paint(&mut app, 80, 24).contains("1 of 1"));
        key(&mut app, Enter);
        let source = &app.sources[0];
        assert_eq!(source.object(app.table).unwrap().label(), "scale19.item99");
        assert!(app.column_offset > 0);
        assert!(paint(&mut app, 80, 24).contains("› field19_99_18"));
        let mut editor = crate::editor::Editor::new("");
        editor.catalog = Some(app.sources[0].catalog.clone());
        editor.insert("SELECT * FROM scale19.item99 AS t WHERE t.field19_99_18");
        let start = Instant::now();
        editor.suggest();
        let completion = start.elapsed();
        assert_eq!(editor.choices.len(), 1);
        assert_eq!(editor.choices[0].label, "field19_99_18");
        let start = Instant::now();
        assert!(paint(&mut app, 120, 34).contains("scale19.item99"));
        eprintln!(
            "Attempt {attempt}: refresh {load:?}, column search {search:?}, completion {completion:?}, render {:?}",
            start.elapsed()
        );
    }
}

#[test]
#[ignore = "manual terminal check via scripts/test-mssql.py --interactive"]
fn interactive_sql() {
    let mut app = isolated_app();
    app.active().editor =
        crate::editor::Editor::new("SELECT 1 AS First;\nGO\nSELECT 2 AS Second; PRINT 'Ready';");
    app.act(Focus(3));
    crate::run_ui(app).unwrap();
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires the temporary owner profile from scripts/test-mssql.py --keychain"]
fn keychain_denied() {
    use security_framework::{os::macos::keychain::SecKeychain, passwords::get_generic_password};
    use std::env;

    // A separate executable owns the item. Suppress authorization prompts only
    // in this dedicated test process and require a real OS denial, not a missing item.
    let port: u16 = env::var("RADVERK_TEST_PORT").unwrap().parse().unwrap();
    assert!(env::var_os("RADVERK_CONFIG_DIR").is_some());
    let launch = crate::cli::parse(&["r05".into()]).unwrap().unwrap();
    assert_eq!(launch.profiles.len(), 1);
    let profile = &launch.profiles[0];
    assert_eq!(profile.host, "127.0.0.1");
    assert_eq!(profile.port, port);
    assert_eq!(profile.user, "radverk_probe");
    assert_eq!(profile.database, "radverk_test");
    let _guard = SecKeychain::disable_user_interaction().unwrap();
    let code = get_generic_password("radverk.sql-login", &profile.account())
        .err()
        .map(|error| error.code());
    // errSecAuthFailed or errSecInteractionNotAllowed, never errSecItemNotFound.
    let Some(code @ (-25293 | -25308)) = code else {
        panic!("Unexpected Keychain status: {code:?}");
    };
    eprintln!("Denied Keychain read: OSStatus {code}");
    let args = ["profile", "test", "r05"].map(String::from);
    assert_eq!(
        crate::cli::parse(&args).err(),
        Some("Keychain access denied or password unavailable.")
    );
    if std::io::IsTerminal::is_terminal(&std::io::stdout()) {
        crate::run_ui(App::launch(launch)).unwrap();
    }
}

#[test]
fn diagnostics_require_visible_approval_and_preserve_selection() {
    let mut app = query_fixture("PROD");
    app.input(Event::Paste("SELECT 999;\nSELECT 1;".into()));
    paint(&mut app, 120, 34);
    let r = find(&app, Editor);
    mouse(&mut app, Mouse::Down(L), r.x, r.y + 1);
    mouse(&mut app, Mouse::Drag(L), r.x + 9, r.y + 1);
    mouse(&mut app, Mouse::Up(L), r.x + 9, r.y + 1);
    for action in [Estimate, ProfileQuery] {
        paint(&mut app, 80, 24);
        click(&mut app, action);
        key(&mut app, Char('y'));
        let s = paint(&mut app, 80, 24);
        assert!(s.contains("PROD") && s.contains("SELECT 1;"));
        assert!(matches!(&app.dialog,Some(Dialog::Approve(r)) if r.snapshot.sql=="SELECT 1;"));
        key(&mut app, Enter);
        assert!(app.dialog.is_none() && app.tabs.len() == 1);
    }
    key(&mut app, F(10));
    paint(&mut app, 120, 34);
    app.sources[0].profile.database = "other".into();
    click(&mut app, Confirm);
    assert!(app.notice.contains("changed") && app.tabs.len() == 1 && !app.busy());
}

#[test]
#[ignore = "requires scripts/test-mssql.py"]
fn isolated_diagnostics() {
    let mut app = isolated_app();
    let sql = "INSERT dbo.Transfer(id) VALUES (-301);";
    app.input(Event::Paste(sql.into()));
    key(&mut app, F(9));
    settle_with_timeout(&mut app, Duration::from_secs(15));
    assert_eq!(
        app.tab().status,
        "Estimated plan",
        "{}",
        app.tab().query.messages
    );
    assert!(app.tab().grid.cols.iter().any(|c| c.name == "PhysicalOp"));
    app.act(PlanTree);
    settle(&mut app);
    let s = paint(&mut app, 80, 24);
    assert!(s.contains("Clustered Index Insert") && s.contains("Statement 1/1"));
    key(&mut app, End);
    assert!(paint(&mut app, 80, 24).contains("[Transfer]"));
    key(&mut app, Esc);
    assert!(app.history.is_empty());
    app.act(Switch(0));
    assert_eq!(app.tab().editor.text(), sql);
    key(&mut app, F(10));
    let screen = paint(&mut app, 100, 28);
    assert!(screen.contains("Writes can commit") && screen.contains("DEV"));
    click(&mut app, Confirm);
    settle_with_timeout(&mut app, Duration::from_secs(15));
    assert_eq!(app.tab().status, "Profiled", "{}", app.tab().query.messages);
    assert!(
        app.tab().query.messages.contains("Actual plan"),
        "{}",
        app.tab().query.messages
    );
    assert!(app.tab().grid.cols.iter().any(|c| c.name == "Rows"));
    app.act(PlanTree);
    settle(&mut app);
    let s = paint(&mut app, 80, 24);
    assert!(s.contains("Clustered Index Insert") && s.contains("Statement 1/1"));
    key(&mut app, End);
    assert!(paint(&mut app, 80, 24).contains("[Transfer]"));
    // Compare the captured estimate against the actual insert. The independent
    // count below proves that inspecting either side never submits the SQL again.
    key(&mut app, Char('c'));
    settle(&mut app);
    key(&mut app, Home);
    key(&mut app, Enter);
    key(&mut app, Enter);
    settle(&mut app);
    let screen = paint(&mut app, 80, 24);
    for text in [
        "A  Tab 2 · Estimated",
        "B  Tab 3 · Actual",
        "Actual rows",
        "Changed",
    ] {
        assert!(screen.contains(text), "{screen}");
    }
    for _ in 0..4 {
        key(&mut app, Esc);
    }
    assert!(app.dialog.is_none());
    assert_eq!(app.history.len(), 1);
    app.act(New);
    app.input(Event::Paste(
        "SELECT COUNT(*) AS n FROM dbo.Transfer WHERE id=-301;".into(),
    ));
    key(&mut app, F(5));
    settle(&mut app);
    assert_eq!(app.tab().grid.rows[0][0].raw(), "1");
    assert_eq!(app.tab().query.sets.len(), 1);
    app.act(New);
    app.input(Event::Paste("SET SHOWPLAN_ALL OFF\nGO\nSELECT 1;".into()));
    key(&mut app, F(9));
    settle(&mut app);
    assert!(app.tab().query.messages.contains("one batch"));
}

#[test]
#[ignore = "requires scripts/test-mssql.py"]
fn isolated_csv() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rows.csv");
    let mut app = isolated_app();
    app.act(Target(1));
    settle(&mut app);
    let i = app.sources[1].fixture_row("transfer");
    app.act(Preview(i));
    settle(&mut app);
    let original = app.tab().grid.rows.len();
    let sql = app.tab().editor.text();
    app.act(Target(0));
    settle(&mut app);
    app.focus(4);
    let review = |app: &mut App| {
        fs::write(&path, "id,n]ote\r\n10,First\r\n11,Second\r\n").unwrap();
        paint(app, 80, 24);
        click(app, ImportCsv);
        app.input(Event::Paste(path.to_string_lossy().into()));
        let screen = paint(app, 80, 24);
        assert!(screen.contains("Import CSV") && screen.contains("PROD"));
        let review = find(app, Confirm);
        click(app, Confirm);
        settle(app);
        key(app, Char('y'));
        let screen = paint(app, 80, 24);
        assert!(
            screen.contains("Append 2 rows")
                && screen.contains("PROD · fixture")
                && screen.contains("First"),
            "{screen}"
        );
        assert!(find(app, Confirm).x >= review.right());
    };
    review(&mut app);
    app.input(Event::Paste("y".into()));
    key(&mut app, F(5));
    key(&mut app, Enter);
    assert!(!app.busy() && app.dialog.is_none());
    review(&mut app);
    app.sources[1].profile.database = "other".into();
    click(&mut app, Confirm);
    assert!(app.notice.contains("Nothing sent") && !app.busy());
    app.sources[1].profile.database = "radverk_test".into();
    review(&mut app);
    fs::write(&path, "id\n12\n").unwrap();
    key(&mut app, Char('y'));
    settle(&mut app);
    assert!(app.tab().cell.message().contains("CSV changed"));
    app.act(Reload);
    settle(&mut app);
    assert_eq!(app.tab().grid.rows.len(), original);
    review(&mut app);
    click(&mut app, Confirm);
    app.act(Quit);
    assert!(!app.quit && app.tab().cell.pending.is_some());
    settle(&mut app);
    assert_eq!(
        app.tab().grid.rows.len(),
        original + 2,
        "{}",
        app.tab().cell.message()
    );
    assert_eq!(app.tab().editor.text(), sql);
    assert!(app.history.is_empty());
    assert_eq!(app.tab().grid.rows.last().unwrap()[1].raw(), "Second");
    let index = app.sources[0].fixture_row("readonlytest");
    app.act(Preview(index));
    settle(&mut app);
    key(&mut app, Char('c'));
    assert!(app.dialog.is_none() && app.notice.contains("permission"));
}

#[test]
#[ignore = "requires scripts/test-mssql.py"]
fn isolated_rows() {
    let mut app = isolated_app();
    let wait = |app: &mut App, action: &str| {
        eprint!("TIMING  App {action} ");
        let start = Instant::now();
        settle(app);
        eprintln!("{:?}", start.elapsed());
    };
    app.act(Target(1));
    wait(&mut app, "target");
    let i = app.sources[1].fixture_row("rowitems");
    app.act(Preview(i));
    wait(&mut app, "preview");
    assert!(app.tab().grid.rows.is_empty());
    let sql = app.tab().editor.text();
    key(&mut app, Delete);
    assert_eq!(app.notice, "No selected row.");
    let insert = |app: &mut App, name: &str| {
        paint(app, 80, 24);
        click(app, InsertRow);
        key(app, Enter);
        assert!(paint(app, 80, 24).contains("required column"));
        app.input(Event::Paste("bad\nvalue".into()));
        assert!(paint(app, 80, 24).contains("Paste a single value"));
        app.input(Event::Paste(name.into()));
        key(app, Tab);
        key(app, Char('4'));
        ctrl(app, 'd');
        key(app, Tab);
        ctrl(app, 'n');
        let form = paint(app, 80, 24);
        assert!(form.contains("DEFAULT") && form.contains("NULL"));
        click(app, Confirm);
        key(app, Char('y')); // No approval before the review has been painted.
        let review = paint(app, 80, 24);
        assert!(
            review.contains("PROD · fixture") && review.contains("INSERT INTO [dbo].[RowItems]")
        );
        assert!(review.contains(name) && review.contains("y  Insert"));
    };
    insert(&mut app, "Cancelled");
    key(&mut app, F(5));
    app.input(Event::Paste("y".into()));
    key(&mut app, Enter);
    assert!(app.dialog.is_none() && !app.busy());
    insert(&mut app, "Wrong target");
    app.sources[1].profile.database = "other".into();
    key(&mut app, Char('y'));
    assert!(app.notice.contains("Nothing sent") && !app.busy());
    app.sources[1].profile.database = "radverk_test".into();
    for name in ["First", "Second"] {
        insert(&mut app, name);
        click(&mut app, Confirm);
        app.act(Quit);
        assert!(!app.quit && app.tab().cell.pending.is_some());
        wait(&mut app, "insert");
        assert!(app.notice.contains("Inserted one row"), "{}", app.notice);
    }
    assert_eq!(app.tab().grid.rows.len(), 2);
    app.act(Sort(0));
    app.act(Sort(0));
    app.active().grid.select(0, 1, false);
    key(&mut app, Delete);
    wait(&mut app, "delete review");
    let review = paint(&mut app, 80, 24);
    assert!(
        review.contains("DELETE FROM") && review.contains("Second") && !review.contains("First")
    );
    app.active().grid.select(1, 1, false);
    key(&mut app, Char('y'));
    assert!(app.notice.contains("Nothing sent") && !app.busy());
    app.active().grid.select(0, 1, false);
    app.active().grid.select(1, 1, true);
    key(&mut app, Delete);
    assert!(app.dialog.is_none() && app.notice.contains("single cell"));
    app.active().grid.select(0, 1, false);
    key(&mut app, Char('f'));
    app.input(Event::Paste("Second".into()));
    key(&mut app, Enter);
    wait(&mut app, "filter");
    assert_eq!(app.tab().grid.rows.len(), 1);
    paint(&mut app, 80, 24);
    click(&mut app, DeleteRow);
    wait(&mut app, "filtered delete review");
    paint(&mut app, 79, 24);
    key(&mut app, Char('y'));
    assert!(paint(&mut app, 80, 24).contains("Confirm row deletion"));
    let approval = find(&app, Confirm);
    assert!(approval.right() <= 80 - 12);
    key(&mut app, Char('y'));
    wait(&mut app, "delete");
    assert!(app.tab().grid.rows.is_empty());
    assert!(app.notice.contains("Deleted one row"));
    key(&mut app, Char('f'));
    ctrl(&mut app, 'r');
    wait(&mut app, "reload");
    assert_eq!(app.tab().grid.rows.len(), 1);
    assert_eq!(app.tab().grid.rows[0][1].raw(), "First");
    assert_eq!(app.tab().editor.text(), sql);
    assert!(app.history.is_empty());
}

#[test]
fn self_reference_prioritizes_the_selected_column_and_retries_only_the_related_read() {
    use radverk::{
        db::{
            Kind, Object,
            schema::{Catalog, Relation},
        },
        grid::{Column, Grid, Value},
    };
    let mut app = query_fixture("PROD");
    let obj = Object {
        schema: "org".into(),
        name: "Staff".into(),
        kind: Kind::Table,
        columns: vec![
            ("id".into(), "int PK".into()),
            ("manager".into(), "int FK".into()),
        ],
    };
    let catalog = Catalog {
        objects: vec![obj.clone()],
        relations: vec![Relation {
            parent: 0,
            referenced: 0,
            protected: false,
            columns: vec![("manager".into(), "id".into())],
        }],
    };
    app.sources[0].install(catalog.clone());
    app.sources[0].login = |_| Err("Synthetic failure");
    app.focus(4);
    let tab = app.active();
    tab.cell.object = Some(obj);
    tab.preview = true;
    tab.status = "Table preview";
    tab.grid = Grid::new(
        vec![
            Column::new("id", "int PK", 12),
            Column::new("manager", "int FK", 12),
        ],
        vec![vec![Value::Number(12), Value::Number(7)]],
    );
    key(&mut app, Char('l'));
    let screen = paint(&mut app, 80, 24);
    assert!(screen.find("Children").unwrap() < screen.find("Parent").unwrap());
    assert!(screen.contains("id → manager") && screen.contains("manager → id"));
    key(&mut app, Down);
    app.sources[0].install(catalog.clone());
    key(&mut app, Enter);
    assert!(paint(&mut app, 80, 24).contains("Schema changed"));
    key(&mut app, Esc);
    let mut masked = catalog.clone();
    masked.relations[0].protected = true;
    app.sources[0].install(masked);
    key(&mut app, Char('l'));
    key(&mut app, Enter);
    assert!(paint(&mut app, 80, 24).contains("masked or encrypted key"));
    key(&mut app, Esc);
    assert!(!app.busy() && app.tabs.len() == 1);
    app.sources[0].install(catalog);
    key(&mut app, Right);
    key(&mut app, Char('l'));
    let screen = paint(&mut app, 80, 24);
    assert!(screen.find("Parent").unwrap() < screen.find("Children").unwrap());
    key(&mut app, Enter);
    settle(&mut app);
    assert_eq!(app.tab().cell.read_error, Some("Synthetic failure"));
    assert!(app.tab().last_sql.contains("WHERE [id] = N'7'"));
    assert_eq!(app.tab().cell.page.filters[0].value, "7");
    key(&mut app, Char('r'));
    settle(&mut app);
    assert_eq!(app.tab().cell.page.filters.len(), 1);
    assert_eq!(app.tab().cell.page.filters[0].value, "7");
    key(&mut app, Char('b'));
    assert_eq!(app.current, 0);
    assert_eq!(app.tab().grid.col, 1);
}

#[test]
#[ignore = "requires scripts/test-mssql.py"]
fn isolated_relations() {
    let mut app = isolated_app();
    app.act(Target(1));
    settle(&mut app);
    let i = app.sources[1].fixture_row("linkchild");
    app.act(Preview(i));
    settle(&mut app);
    let original = app.tab().id;
    app.select_target(0);
    // Follow the visible row after local sorting, not the same physical offset.
    app.act(Sort(0));
    app.act(Sort(0));
    app.active().grid.row = 0;
    assert_eq!(
        app.tab().grid.rows[app.tab().grid.visible[0]][0].raw(),
        "40"
    );
    let count = app.tabs.len();
    key(&mut app, Char('l'));
    key(&mut app, Enter);
    assert!(paint(&mut app, 80, 24).contains("key column is SQL NULL"));
    assert_eq!(app.tabs.len(), count);
    assert!(!app.busy());
    key(&mut app, Esc);
    key(&mut app, Down);
    app.active().editor.insert("-- keep this draft\n");
    let draft = app.tab().editor.text();
    paint(&mut app, 80, 24);
    click(&mut app, Relations);
    assert!(paint(&mut app, 80, 24).contains("owner → tenant, ref → co]de"));
    click(&mut app, FollowRelation(0));
    settle(&mut app);
    assert_eq!(app.tab().target, 1);
    assert_eq!(app.tab().origin, Some(original));
    assert_eq!(app.tab().grid.rows.len(), 1);
    assert_eq!(app.tab().grid.rows[0][0].raw(), "1");
    assert!(
        app.tab()
            .last_sql
            .contains("WHERE [tenant] = N'1'\n  AND [co]]de] = N'Malmö''s'")
    );
    assert_eq!(app.tab().editor.text(), app.tab().last_sql);
    let parent = app.tab().id;
    key(&mut app, Char('l'));
    key(&mut app, Enter);
    settle(&mut app);
    assert_eq!(app.tab().target, 1);
    assert_eq!(app.tab().grid.rows.len(), 2);
    assert_eq!(app.tab().grid.rows[0][0].raw(), "10");
    assert_eq!(app.tab().grid.rows[1][0].raw(), "30");
    assert_eq!(app.tab().origin, Some(parent));
    key(&mut app, Char('r'));
    settle(&mut app);
    for action in [Edit, DeleteRow, InsertRow, ImportCsv] {
        app.act(action);
        assert!(app.dialog.is_none() && !app.busy(), "{action:?}");
    }
    key(&mut app, F(5));
    assert!(matches!(app.dialog, Some(Dialog::Approve(_))));
    key(&mut app, Esc);
    let related = app.current;
    key(&mut app, Char('b'));
    assert_eq!(app.tab().id, parent);
    paint(&mut app, 80, 24);
    click(&mut app, BackToSource);
    assert_eq!(app.tab().id, original);
    assert_eq!(app.tab().editor.text(), draft);
    assert_eq!(app.tab().grid.row, 1);
    assert_eq!(app.target, 0);
    assert!(!app.busy());
    app.act(Switch(related - 1));
    app.act(Close);
    assert_eq!(app.tab().origin, Some(parent));
    app.act(BackToSource);
    assert!(app.notice.contains("source tab was closed"));
    assert_eq!(app.tab().origin, Some(parent));

    let i = app.sources[0].fixture_row("linkmasked");
    app.act(Preview(i));
    settle(&mut app);
    key(&mut app, Down);
    key(&mut app, Right);
    key(&mut app, Char('l'));
    key(&mut app, Enter);
    assert!(paint(&mut app, 80, 24).contains("masked or encrypted key"));
    assert!(!app.busy());
}

#[test]
#[ignore = "requires scripts/test-mssql.py"]
fn isolated_paging() {
    use radverk::db::browse::Operator;
    let mut app = isolated_app();
    app.act(Target(1));
    settle(&mut app);
    let open = |app: &mut App, name: &str| {
        let i = app.sources[1].fixture_row(name);
        app.act(Preview(i));
        settle(app);
        assert_eq!(app.tab().status, "Table preview");
    };
    open(&mut app, "odd]name");
    assert_eq!(app.tab().grid.rows[99][0].raw(), "100");
    assert!(app.tab().editor.text().ends_with("ORDER BY [id];"));
    app.active().grid.cols[1].pinned = true;
    app.active().grid.cols[1].width = 22;
    assert!(paint(&mut app, 80, 24).contains("Page 1"));
    click(&mut app, Page(true));
    key(&mut app, Char(']'));
    settle(&mut app);
    assert_eq!(app.tab().grid.rows.len(), 5);
    assert_eq!(app.tab().grid.rows[0][0].raw(), "101");
    assert!(app.tab().grid.cols[1].pinned);
    assert_eq!(app.tab().grid.cols[1].width, 22);
    assert!(app.tab().editor.text().contains("OFFSET 100 ROWS"));
    assert!(app.export_scope().contains("Page 2 only"));
    key(&mut app, Char(']'));
    assert!(!app.busy());
    key(&mut app, Char('['));
    settle(&mut app);
    assert_eq!(app.tab().cell.page.number(), 1);
    let filter = |app: &mut App, col, op, value: &str| {
        app.active().grid.col = col;
        key(app, Char('f'));
        ctrl(app, 'u');
        paint(app, 80, 24);
        click(app, FilterOperator(op));
        app.input(Event::Paste(value.to_owned()));
        key(app, Enter);
        settle(app);
        assert!(app.dialog.is_none());
    };
    filter(&mut app, 0, Operator::Less, "101");
    assert!(app.tab().editor.text().contains("WHERE [id] < N'101'"));
    key(&mut app, Char(']'));
    settle(&mut app);
    assert!(app.tab().cell.end);
    assert_eq!(app.tab().grid.rows.len(), 100);
    assert_eq!(app.tab().cell.page.number(), 1);
    filter(&mut app, 0, Operator::Greater, "100");
    assert_eq!(app.tab().grid.rows.len(), 5);
    key(&mut app, F(5));
    assert!(matches!(app.dialog, Some(Dialog::Approve(_))));
    key(&mut app, Esc);
    let sql = app.tab().last_sql.clone();
    filter(&mut app, 0, Operator::Equals, "invalid integer");
    assert!(app.tab().cell.read_error.is_some());
    assert_eq!(app.tab().last_sql, sql);
    assert_eq!(app.tab().grid.rows.len(), 5);
    app.act(Results);
    filter(&mut app, 0, Operator::Greater, "2");
    filter(&mut app, 1, Operator::Contains, "mö");
    assert_eq!(app.tab().cell.page.filters.len(), 2);
    assert_eq!(app.tab().grid.rows[0][0].raw(), "3");
    key(&mut app, Char('s'));
    assert!(app.tab().grid.sort.is_some());
    key(&mut app, Char('o'));
    key(&mut app, Enter);
    settle(&mut app);
    assert!(app.tab().grid.sort.is_none());
    assert!(app.tab().last_sql.ends_with("ORDER BY [city] ASC, [id];"));
    app.active().grid.col = 0;
    paint(&mut app, 80, 24);
    click(&mut app, ServerSort);
    paint(&mut app, 80, 24);
    click(&mut app, SortDirection(true));
    click(&mut app, Confirm);
    settle(&mut app);
    assert_eq!(app.tab().grid.rows[0][0].raw(), "105");
    assert_eq!(app.tab().grid.rows[99][0].raw(), "6");
    key(&mut app, Char(']'));
    settle(&mut app);
    assert_eq!(app.tab().grid.rows.len(), 3);
    assert_eq!(app.tab().grid.rows[0][0].raw(), "5");
    assert_eq!(app.tab().grid.rows[2][0].raw(), "3");
    assert!(
        app.tab()
            .editor
            .text()
            .contains("ORDER BY [city] ASC, [id] DESC\nOFFSET 100")
    );
    assert!(app.export_scope().contains("Server sort"));
    key(&mut app, Char('f'));
    ctrl(&mut app, 'n');
    key(&mut app, Char('4'));
    app.act(FilterOperator(Operator::LessEqual));
    key(&mut app, Enter);
    settle(&mut app);
    assert_eq!(app.tab().cell.page.number(), 1);
    assert_eq!(app.tab().grid.rows.len(), 2);
    assert_eq!(app.tab().grid.rows[0][0].raw(), "4");
    key(&mut app, Char('f'));
    key(&mut app, Up);
    ctrl(&mut app, 'r');
    settle(&mut app);
    assert_eq!(app.tab().cell.page.filters.len(), 2);
    key(&mut app, Char('o'));
    ctrl(&mut app, 'x');
    settle(&mut app);
    assert_eq!(app.tab().grid.rows[0][0].raw(), "3");
    key(&mut app, Char('f'));
    ctrl(&mut app, 'x');
    settle(&mut app);
    assert_eq!(app.tab().grid.rows[0][0].raw(), "1");
    filter(&mut app, 1, Operator::Contains, "Malmö' OR 1=1 --");
    assert!(app.tab().grid.rows.is_empty());
    assert!(app.tab().editor.text().contains("N'Malmö'' OR 1=1 --'"));
    filter(&mut app, 1, Operator::Contains, "%_");
    assert!(app.tab().grid.rows.is_empty());
    assert!(paint(&mut app, 80, 24).contains("No matching rows · f Server filter"));
    filter(&mut app, 1, Operator::Contains, "mö");
    assert_eq!(app.tab().grid.rows.len(), 100);
    app.active().editor.insert("-- draft\n");
    let draft = app.tab().editor.text();
    key(&mut app, Char(']'));
    settle(&mut app);
    key(&mut app, Char('r'));
    settle(&mut app);
    assert_eq!(app.tab().editor.text(), draft);
    assert!(app.tab().last_sql.contains("CHARINDEX"));
    assert_eq!(app.tab().grid.rows.len(), 5);
    filter(&mut app, 2, Operator::NotNull, "");
    assert!(app.tab().grid.rows.is_empty());
    filter(&mut app, 2, Operator::IsNull, "");
    assert_eq!(app.tab().grid.rows.len(), 100);
    key(&mut app, Char('f'));
    ctrl(&mut app, 'r');
    settle(&mut app);
    assert_eq!(app.tab().cell.page.filters.len(), 1);
    assert_eq!(app.tab().cell.page.filters[0].column, "city");
    assert_eq!(app.tab().editor.text(), draft);
    open(&mut app, "edit]test");
    assert!(app.tab().last_sql.contains("ORDER BY [tenant], [id]"));
    app.active().grid.col = 3;
    key(&mut app, Char('o'));
    key(&mut app, Enter);
    settle(&mut app);
    assert!(
        app.tab()
            .last_sql
            .ends_with("ORDER BY [qty] ASC, [tenant], [id];")
    );
    let tenant = app.tab().grid.rows[0][0].raw();
    let larger = app.tab().grid.rows[1][3].raw().parse::<i32>().unwrap() + 1;
    key(&mut app, Char('e'));
    ctrl(&mut app, 'u');
    app.input(Event::Paste(larger.to_string()));
    key(&mut app, Enter);
    key(&mut app, Char('y'));
    settle(&mut app);
    assert!(matches!(app.tab().cell.last_update, Some(Ok(_))));
    assert_eq!(app.tab().grid.rows[1][0].raw(), tenant);
    assert_eq!(app.tab().grid.rows[1][3].raw(), larger.to_string());
    open(&mut app, "reports.detail");
    assert!(app.tab().last_sql.contains("ORDER BY [code]"));
    open(&mut app, "nokey");
    key(&mut app, Char('o'));
    key(&mut app, Tab);
    key(&mut app, Enter);
    settle(&mut app);
    assert!(app.tab().last_sql.ends_with("ORDER BY [id] DESC;"));
    assert!(!app.tab().cell.page.pageable());
    key(&mut app, Char(']'));
    assert!(!app.busy() && app.notice.contains("unique key"));
    filter(&mut app, 0, Operator::Equals, "1");
    assert!(app.tab().last_sql.contains("WHERE [id]"));
    open(&mut app, "probe");
    let old = app.tab().grid.rows[0][1].raw();
    filter(&mut app, 1, Operator::Equals, &old);
    assert_eq!(app.tab().grid.rows.len(), 1);
    key(&mut app, Char('e'));
    ctrl(&mut app, 'u');
    app.input(Event::Paste("904".into()));
    key(&mut app, Enter);
    key(&mut app, Char('y'));
    settle(&mut app);
    assert!(matches!(app.tab().cell.last_update, Some(Ok(_))));
    assert!(app.tab().grid.rows.is_empty());
}

#[test]
#[ignore = "requires scripts/test-mssql.py"]
fn isolated_cell_workflow() {
    let mut app = isolated_app();
    app.input(Event::Paste("SELECT 99;\nSELECT 7;".into()));
    paint(&mut app, 120, 34);
    let rect = find(&app, Editor);
    mouse(&mut app, Mouse::Down(L), rect.x, rect.y + 1);
    mouse(&mut app, Mouse::Drag(L), rect.x + 9, rect.y + 1);
    mouse(&mut app, Mouse::Up(L), rect.x + 9, rect.y + 1);
    app.act(Target(1));
    settle(&mut app);
    app.act(Focus(3));
    for by_mouse in [false, true] {
        assert!(paint(&mut app, 80, 24).contains("DEV / radverk_test"));
        if by_mouse {
            click(&mut app, Run)
        } else {
            key(&mut app, F(5))
        }
        assert!(app.dialog.is_none());
        settle(&mut app);
        assert_eq!(app.tab().last_sql, "SELECT 7;");
        assert_eq!(app.tab().grid.copy().as_deref(), Some("7"));
    }
    let i = app.sources[1].fixture_row("probe");
    app.table = i;
    app.act(Focus(1));
    paint(&mut app, 120, 34);
    // Expansion can move the object. A double-click stays at one position.
    let target = find(&app, Table(i));
    click(&mut app, Table(i));
    paint(&mut app, 120, 34);
    mouse(&mut app, Mouse::Down(L), target.x, target.y);
    mouse(&mut app, Mouse::Up(L), target.x, target.y);
    settle(&mut app);
    assert!(app.tab().preview && app.dialog.is_none());
    assert!(paint(&mut app, 80, 24).contains("PROD / radverk_test"));
    assert_eq!(app.tab().grid.rows.len(), 1);
    assert_eq!(app.tab().grid.rows[0][1].raw(), "0");
    key(&mut app, Char('e'));
    assert!(app.notice.contains("key"));
    key(&mut app, Right);
    let review = |app: &mut App| {
        paint(app, 80, 24);
        click(app, Edit);
        assert!(matches!(app.dialog, Some(Dialog::Cell(_))));
        ctrl(app, 'u');
        app.input(Event::Paste("37".into()));
        key(app, Enter);
        let screen = paint(app, 80, 24);
        assert!(
            screen.contains("PROD")
                && screen.contains("[id]")
                && screen.contains("UPDATE [dbo].[Probe]")
                && screen.contains("37"),
            "{screen}"
        );
    };
    review(&mut app);
    ctrl(&mut app, 'y');
    key(&mut app, F(5));
    key(&mut app, Enter);
    assert!(app.dialog.is_none() && !app.busy());
    review(&mut app);
    app.sources[1].profile.database = "changed".into();
    key(&mut app, Char('y'));
    assert!(app.notice.contains("Nothing sent") && !app.busy());
    app.sources[1].profile.database = "radverk_test".into();
    review(&mut app);
    app.active().grid.select(0, 0, false);
    key(&mut app, Char('y'));
    assert!(app.notice.contains("Nothing sent") && !app.busy());
    app.act(Focus(1));
    key(&mut app, Char('v'));
    settle(&mut app);
    assert!(app.tab().preview && app.dialog.is_none());
    assert_eq!(app.tab().grid.rows[0][1].raw(), "0");
    key(&mut app, Right);
    review(&mut app);
    click(&mut app, Confirm);
    app.act(Quit);
    assert!(!app.quit && app.tab().cell.pending.is_some());
    settle(&mut app);
    assert_eq!(
        app.tab().grid.rows[0][1].raw(),
        "37",
        "{}",
        app.tab().cell.message()
    );
    key(&mut app, F(5));
    assert!(matches!(app.dialog, Some(Dialog::Approve(_))));
    key(&mut app, Esc);
    assert!(app.tab().query.session.is_none() && app.tab().preview);
    key(&mut app, F(5));
    paint(&mut app, 80, 24);
    key(&mut app, Char('y'));
    settle(&mut app);
    assert_eq!(app.tab().grid.rows[0][1].raw(), "37");
    key(&mut app, Char('e'));
    assert!(app.notice.contains("Read-only"));
    app.act(Switch(1));
    app.act(Focus(4));
    key(&mut app, Right);
    review(&mut app);
    key(&mut app, Char('y'));
    settle(&mut app);
    assert!(app.tab().grid.messages && app.tab().cell.message().contains("changed"));
    assert_eq!(app.tab().grid.rows[0][1].raw(), "0");
    assert!(app.tab().editable().is_err());
    app.select_target(0);
    paint(&mut app, 80, 24);
    click(&mut app, Reload);
    settle(&mut app);
    assert_eq!(app.tab().target, 1);
    assert_eq!(app.tab().grid.rows[0][1].raw(), "37");
    assert!(!app.tab().grid.messages);
    app.act(Switch(0));
    assert_eq!(app.tab().editor.selected().as_deref(), Some("SELECT 7;"));
}

#[test]
#[ignore = "requires scripts/test-mssql.py"]
fn isolated_cell_reload() {
    let mut app = isolated_app();
    app.select_target(1);
    let index = app.sources[1].fixture_row("reloadtest");
    app.act(Preview(index));
    settle(&mut app);
    key(&mut app, Right);
    assert_eq!(app.tab().grid.copy().as_deref(), Some("123"));
    key(&mut app, Char('e'));
    ctrl(&mut app, 'u');
    app.input(Event::Paste("saved".into()));
    key(&mut app, Enter);
    assert!(paint(&mut app, 80, 24).contains("UPDATE [dbo].[ReloadTest]"));
    click(&mut app, Confirm);
    settle(&mut app);

    // The non-persisted computed column fails only on SELECT *. Verify
    // the committed value independently through the original DEV tab.
    let warning = "Committed. Reload failed.";
    let screen = paint(&mut app, 80, 24);
    assert!(
        screen.contains(warning) && !screen.contains("Outcome unknown"),
        "{screen}"
    );
    assert!(app.tab().grid.messages);
    app.act(Switch(0));
    app.active().editor = crate::editor::Editor::new("SELECT note FROM dbo.ReloadTest WHERE id=1;");
    app.act(Run);
    settle(&mut app);
    assert_eq!(app.tab().grid.copy().as_deref(), Some("saved"));

    app.act(Switch(1));
    app.act(Focus(4));
    key(&mut app, Char('r'));
    settle(&mut app);
    let screen = paint(&mut app, 80, 24);
    assert!(
        screen.contains(warning) && screen.contains("Preview failed"),
        "{screen}"
    );
    app.act(Results);
    assert_eq!(app.tab().grid.copy().as_deref(), Some("123"));
    key(&mut app, Char('e'));
    assert!(app.dialog.is_none() && app.notice.contains(warning));
    app.act(Export);
    assert!(app.dialog.is_none());
    app.act(Messages);

    // Restore readability without changing the edited field.
    app.act(Switch(0));
    app.active().editor =
        crate::editor::Editor::new("UPDATE dbo.ReloadTest SET skip_check=1 WHERE id=1;");
    app.act(Run);
    settle(&mut app);
    app.act(Switch(1));
    paint(&mut app, 80, 24);
    click(&mut app, Reload);
    settle(&mut app);
    assert_eq!(app.tab().target, 1);
    assert_eq!(app.tab().grid.rows[0][1].raw(), "saved");
    assert_eq!(app.tab().grid.rows[0][2].raw(), "1");
    assert!(!app.tab().grid.messages);
    key(&mut app, Right);
    assert!(app.tab().editable().is_ok());
    app.act(Messages);
    assert!(!paint(&mut app, 80, 24).contains(warning));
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
    app.act(Focus(3));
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
        Err("Synthetic login stopped")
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
fn prod_dispatches_only_after_explicit_approval() {
    use radverk::db::execution::Session;
    for by_mouse in [true, false] {
        let mut app = query_fixture("PROD");
        let (tx, rx) = std::sync::mpsc::channel();
        let session = Session::with_login(app.sources[0].profile.clone(), move |_| {
            tx.send(()).unwrap();
            Err("Synthetic login stopped before network access")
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
fn multiple_results_stream_independently_and_warn_on_transaction_close() {
    use radverk::{
        db::execution::{Event as Sql, Outcome, Report},
        grid::{Column, Value},
    };
    let mut app = query_fixture("DEV");
    app.act(Focus(4));
    for i in 0..3 {
        app.active().apply_event(Sql::Columns(vec![Column::new(
            &format!("col{i}"),
            "int",
            9,
        )]));
        if i == 0 {
            app.active()
                .apply_event(Sql::Rows(vec![vec![Value::Number(17)]]));
        }
    }
    app.act(Pin);
    paint(&mut app, 80, 24);
    click(&mut app, ChangeResult(1));
    assert_eq!(app.tab().grid.cols[0].name, "col1");
    assert!(app.tab().grid.rows.is_empty());
    app.active()
        .apply_event(Sql::Rows(vec![vec![Value::Number(29)]]));
    key(&mut app, Char(']'));
    assert_eq!(app.tab().grid.rows[0][0].raw(), "29");
    app.active().apply_event(Sql::Partial);
    app.active().apply_event(Sql::Finished(Report {
        login_failed: false,
        errors: vec![],
        outcome: Outcome::Complete,
        database: "radverk_test".into(),
        transaction: true,
        partial: true,
        messages: "Test".into(),
    }));
    assert!(paint(&mut app, 80, 24).contains("OPEN TRANSACTION"));
    assert!(app.tab().grid.partial);
    key(&mut app, Char('['));
    key(&mut app, Char('['));
    assert_eq!(app.tab().grid.rows[0][0].raw(), "17");
    assert!(app.tab().grid.cols[0].pinned && !app.tab().grid.partial);
    app.act(Quit);
    assert!(paint(&mut app, 80, 24).contains("Open transaction"));
    key(&mut app, Enter);
    assert!(!app.quit);
}

#[test]
fn export_warning_tracks_the_exported_result_even_after_switching() {
    use radverk::{
        db::execution::{Event as Sql, Outcome, Report, Session},
        export::Destination,
        grid::{Column, Value},
    };
    let mut app = query_fixture("DEV");
    app.active().query.session = Some(Session::with_login(app.sources[0].profile.clone(), |_| {
        panic!("Export must not connect")
    }));
    for n in [7, 8] {
        app.active()
            .apply_event(Sql::Columns(vec![Column::new("n", "int", 8)]));
        app.active()
            .apply_event(Sql::Rows(vec![vec![Value::Number(n)]]));
        if n == 7 {
            app.active().apply_event(Sql::Partial);
        }
    }
    app.active().apply_event(Sql::Finished(Report {
        login_failed: false,
        errors: vec![],
        outcome: Outcome::Complete,
        database: "radverk_test".into(),
        transaction: false,
        partial: true,
        messages: String::new(),
    }));
    let dir = tempfile::tempdir().unwrap();
    let save = |app: &mut App, name: &str| {
        app.save_export(Destination::check(dir.path().join(name)).unwrap());
    };
    assert!(app.export_scope().contains("Result 1 of 2 · Partial"));
    assert!(app.export_scope().contains("Only loaded rows"));
    save(&mut app, "first.json");
    app.act(ChangeResult(1));
    settle(&mut app);
    assert_eq!(app.notice, "Exported 1 row · Partial");
    assert!(
        app.export_scope()
            .contains("Result 2 of 2 · Other results partial or omitted")
    );
    assert!(paint(&mut app, 80, 24).contains("Other results partial"));
    save(&mut app, "second.json");
    app.act(ChangeResult(-1));
    settle(&mut app);
    assert_eq!(app.notice, "Exported 1 row");
    for (name, n) in [("first.json", 7), ("second.json", 8)] {
        let bytes = std::fs::read(dir.path().join(name)).unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&bytes).unwrap(),
            serde_json::json!([{"n": n}])
        );
    }
    assert!(app.history.is_empty());
}

#[test]
fn export_matches_the_filtered_sorted_view_and_freezes_it() {
    use radverk::{
        export::{Destination, View},
        grid::{Column, Grid, Value::*},
    };
    let mut app = App::new();
    let mut grid = Grid::new(
        vec![
            Column::new("Id", "int", 8),
            Column::new("City", "nvarchar", 12),
        ],
        vec![
            vec![Number(3), Text("Malmö".into())],
            vec![Number(2), Text("Uppsala".into())],
            vec![Number(1), Text("Malmö".into())],
        ],
    );
    grid.cols[1].pinned = true;
    grid.filter = "malmö".into();
    grid.sort_by(0);
    grid.partial = true;
    grid.select(0, 1, false);
    grid.select(1, 0, true);
    assert_eq!(grid.copy().unwrap(), "Malmö\t1\nMalmö\t3");
    app.active().grid = grid;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("my city.csv");
    paint(&mut app, 80, 24);
    click(&mut app, Export);
    let screen = paint(&mut app, 80, 24);
    assert!(
        screen.contains("2 of 3 rows")
            && screen.contains("Partial")
            && screen.contains("filtered rows")
    );
    app.input(Event::Paste(path.to_string_lossy().into()));
    paint(&mut app, 80, 24);
    click(&mut app, Confirm);
    settle(&mut app);
    assert_eq!(
        std::fs::read_to_string(path).unwrap(),
        "\"City\",\"Id\"\r\n\"Malmö\",1\r\n\"Malmö\",3\r\n"
    );
    let empty = dir.path().join("empty.json");
    app.active().grid.filter = "no such city".into();
    app.active().grid.refresh();
    let snapshot = View::all(&app.tab().grid);
    app.act(Clear);
    Destination::check(empty.clone())
        .unwrap()
        .save(snapshot)
        .unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(empty).unwrap()).unwrap(),
        serde_json::json!([])
    );
}

#[test]
fn overwrite_needs_explicit_consent_and_unchanged_destination() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("my.json");
    fs::write(&path, "original").unwrap();
    let mut app = App::new();
    let export = |app: &mut App| {
        key(app, Char('x'));
        app.input(Event::Paste(path.to_string_lossy().into()));
        key(app, Enter);
        settle(app);
        assert!(paint(app, 80, 24).contains("Replace existing file?"));
    };
    export(&mut app);
    ctrl(&mut app, 'y');
    assert!(matches!(app.dialog, Some(Dialog::Overwrite(_))));
    key(&mut app, Enter);
    assert_eq!(fs::read_to_string(&path).unwrap(), "original");
    export(&mut app);
    fs::write(&path, "changed elsewhere").unwrap();
    key(&mut app, Char('y'));
    settle(&mut app);
    assert!(app.notice.contains("changed"));
    assert_eq!(fs::read_to_string(&path).unwrap(), "changed elsewhere");
    export(&mut app);
    click(&mut app, Confirm);
    settle(&mut app);
    let data: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(data.as_array().unwrap().len(), app.tab().grid.visible.len());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn history_is_bounded_and_reopens_the_selection_in_its_own_tab() {
    let mut app = App::new();
    app.act(New);
    app.input(Event::Paste("SELECT 99;\nSELECT 7;".into()));
    paint(&mut app, 120, 34);
    let rect = find(&app, Editor);
    mouse(&mut app, Mouse::Down(L), rect.x, rect.y + 1);
    mouse(&mut app, Mouse::Drag(L), rect.x + 9, rect.y + 1);
    mouse(&mut app, Mouse::Up(L), rect.x + 9, rect.y + 1);
    key(&mut app, F(5));
    assert_eq!(app.history[0].sql, "SELECT 7;");
    let first = app.current;
    app.act(Target(3));
    app.act(New);
    app.input(Event::Paste("SELECT 8;".into()));
    key(&mut app, F(5));
    key(&mut app, Esc);
    assert_eq!(app.history.len(), 1);
    key(&mut app, F(5));
    key(&mut app, Char('y'));
    key(&mut app, Esc);
    key(&mut app, Char('h'));
    key(&mut app, Down);
    assert!(paint(&mut app, 80, 24).contains("2 / 2"));
    key(&mut app, Enter);
    assert_eq!(app.tab().target, 1);
    assert_eq!(app.tab().editor.text(), "SELECT 7;");
    assert!(app.tab().last_sql.is_empty() && app.tab().grid.rows.is_empty());
    assert_eq!(app.tabs[first].editor.text(), "SELECT 99;\nSELECT 7;");
    key(&mut app, Char('?'));
    paint(&mut app, 80, 24);
    click(
        &mut app,
        Shortcuts(crate::help::Command::Choose(crate::help::Category::General)),
    );
    paint(&mut app, 80, 24);
    click(&mut app, History);
    paint(&mut app, 80, 24);
    click(&mut app, PickHistory(0));
    assert_eq!(app.tab().target, 3);
    assert_eq!(app.tab().editor.text(), "SELECT 8;");
    key(&mut app, F(5));
    assert!(matches!(app.dialog, Some(Dialog::Prod(_))));
    for i in 0..105 {
        app.active().last_sql = format!("SELECT {i}");
        app.remember();
    }
    assert_eq!(app.history.len(), 100);
    assert_eq!(app.history[99].sql, "SELECT 5");
    assert!(App::new().history.is_empty());
}

#[test]
fn history_keeps_live_database_and_prod_guard_without_reconnecting() {
    let mut app = query_fixture("PROD");
    app.active().query.database = Some("test_other".into());
    app.active().last_sql = "SELECT 1;".into();
    app.remember();
    app.active().query.database = None;
    app.act(History);
    assert!(paint(&mut app, 80, 24).contains("test_other"));
    key(&mut app, Enter);
    assert!(app.tab().query.session.is_none());
    assert_eq!(app.tab().query.database.as_deref(), Some("test_other"));
    assert!(
        app.tab()
            .editor
            .catalog
            .as_ref()
            .unwrap()
            .objects
            .is_empty()
    );
    key(&mut app, F(5));
    assert!(paint(&mut app, 80, 24).contains("127.0.0.1:1433 / test_other"));
    key(&mut app, Esc);
    assert_eq!(app.history.len(), 1);
    assert!(app.tab().query.session.is_none());
}

#[test]
fn restore_keeps_file_order_across_missing_files_and_profiles() {
    use crate::{files, restore::Workspace};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let mut a = query_fixture("DEV");
    a.sources.push(query_fixture("PROD").sources.remove(0));
    Workspace::load(path.clone(), &mut a).unwrap();
    for i in 1..=9 {
        let file = dir.path().join(format!("tab{i}.sql"));
        std::fs::write(&file, format!("SELECT {i};")).unwrap();
        let target = usize::from(i == 2);
        a.tabs.push(a.file_tab(target, files::load(file).unwrap()));
    }
    a.act(Switch(7));
    a.workspace.as_ref().unwrap().save(&a).unwrap();
    std::fs::remove_file(dir.path().join("tab3.sql")).unwrap();
    let mut b = query_fixture("DEV");
    b.sources[0].profile = a.sources[0].profile.clone();
    Workspace::load_with(path, &mut b, |path| {
        assert!(!path.ends_with("tab2.sql"));
        files::load(path)
    })
    .unwrap();
    assert_eq!((b.current, b.tab_cursor), (6, 6));
    assert_eq!(b.tab().editor.text(), "SELECT 7;");
    assert_eq!(b.tabs.len(), 9);
    assert!(b.tabs[0].file.is_none() && b.tabs[0].missing_file.is_none());
    assert!(
        b.tabs[2]
            .missing_file
            .as_ref()
            .unwrap()
            .ends_with("tab3.sql")
    );
    for (index, i) in [(1, 1), (3, 4), (4, 5), (5, 6), (7, 8), (8, 9)] {
        assert_eq!(b.tabs[index].editor.text(), format!("SELECT {i};"));
    }
    assert!(b.notice.contains("Skipped 1 tabs · 1 unavailable files"));
}

#[test]
fn stalled_workspace_keeps_local_files_and_protects_edits() {
    use crate::{files, restore::Workspace};
    use std::sync::{Arc, Condvar, Mutex};
    let dir = tempfile::tempdir().unwrap();
    let snapshot = dir.path().join("workspace.json");
    let share = dir.path().join("share");
    std::fs::create_dir(&share).unwrap();
    let mut app = query_fixture("DEV");
    Workspace::load(snapshot.clone(), &mut app).unwrap();
    app.tabs.clear();
    for i in 0..6 {
        let root = if i == 5 { dir.path() } else { &share };
        let path = root.join(format!("tab{i}.sql"));
        std::fs::write(&path, format!("SELECT {i};")).unwrap();
        app.tabs.push(app.file_tab(0, files::load(path).unwrap()));
    }
    app.workspace.as_ref().unwrap().save(&app).unwrap();
    let gate = Arc::new((Mutex::new(false), Condvar::new()));
    let worker = gate.clone();
    Workspace::load_with(snapshot, &mut app, move |path| {
        if path.parent().unwrap().ends_with("share") {
            let (lock, wake) = &*worker;
            let (_guard, timeout) = wake
                .wait_timeout_while(lock.lock().unwrap(), Duration::from_secs(5), |ready| {
                    !*ready
                })
                .unwrap();
            assert!(!timeout.timed_out());
        }
        files::load(path)
    })
    .unwrap();
    assert!(app.tab().restoring.is_some());
    assert_eq!(app.tabs[5].editor.text(), "SELECT 5;");
    app.act(Editor);
    app.input(Event::Paste("SELECT 999;".into()));
    key(&mut app, Esc);
    app.act(Quit);
    assert!(matches!(app.dialog, Some(Dialog::Discard(true))));
    *gate.0.lock().unwrap() = true;
    gate.1.notify_all();
    assert!(!app.poll_restores());
    assert!(app.tab().restoring.is_some());
    key(&mut app, Esc);
    settle(&mut app);
    assert_eq!(app.tab().editor.text(), "SELECT 999;");
    assert!(app.tab().editor.dirty() && app.tab().file.is_none());
    assert!(
        app.tab()
            .missing_file
            .as_ref()
            .unwrap()
            .ends_with("tab0.sql")
    );
    assert_eq!(app.tabs[1].editor.text(), "SELECT 1;");
    app.act(Save);
    assert!(matches!(app.dialog, Some(Dialog::Path(true, _))));
}

#[test]
#[ignore = "local workspace latency measurement"]
fn large_workspace() {
    use crate::{files, restore::Workspace};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let mut a = query_fixture("DEV");
    assert!(!Workspace::load(path.clone(), &mut a).unwrap());
    a.tabs.clear();
    for i in 0..100 {
        let file = dir.path().join(format!("tab{i}.sql"));
        std::fs::write(&file, format!("SELECT {i};")).unwrap();
        a.tabs.push(a.file_tab(0, files::load(file).unwrap()));
    }
    a.act(Switch(57));
    a.workspace.as_ref().unwrap().save(&a).unwrap();

    for delay in [0, 10] {
        let mut b = query_fixture("DEV");
        b.sources[0].profile = a.sources[0].profile.clone();
        let start = Instant::now();
        let restored = Workspace::load_with(path.clone(), &mut b, move |path| {
            if delay > 0 {
                std::thread::sleep(Duration::from_millis(delay));
            }
            files::load(path)
        })
        .unwrap();
        settle(&mut b);
        let elapsed = start.elapsed();
        assert!(restored);
        assert_eq!(b.tabs.len(), 100);
        assert_eq!((b.current, b.tab_cursor), (57, 57));
        for (i, tab) in b.tabs.iter().enumerate() {
            assert_eq!(tab.editor.text(), format!("SELECT {i};"));
            assert!(tab.query.session.is_none());
        }
        assert!(!b.busy() && b.history.is_empty());
        assert!(paint(&mut b, 120, 34).contains("SELECT 57;"));
        eprintln!("100 files, {delay} ms added per read: {elapsed:?}");
    }
}

#[test]
fn restore_uses_ids_and_disk_files_without_sql_or_connections() {
    use crate::restore::Workspace;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let file = dir.path().canonicalize().unwrap().join("saved.sql");
    std::fs::write(&file, "SELECT 22;").unwrap();
    let mut a = query_fixture("DEV");
    a.sources.push(query_fixture("PROD").sources.remove(0));
    assert!(!Workspace::load(path.clone(), &mut a).unwrap());
    a.input(Event::Paste("unsaved secret".into()));
    a.active().last_sql = "secret history".into();
    a.active().query.database = Some("other".into());
    a.select_target(1);
    a.tabs
        .push(a.file_tab(1, crate::files::load(file.clone()).unwrap()));
    a.act(Switch(1));
    a.act(Editor);
    a.input(Event::Paste("discard me".into()));
    a.act(Quit);
    assert!(matches!(a.dialog, Some(Dialog::Discard(true))));
    key(&mut a, Esc);
    assert!(!a.quit);
    a.act(Quit);
    key(&mut a, Char('y'));
    assert!(a.quit);
    a.workspace.as_ref().unwrap().save(&a).unwrap();
    let bytes = std::fs::read_to_string(&path).unwrap();
    for field in [
        "SELECT",
        "secret",
        "discard me",
        "127.0.0.1",
        "radverk_probe",
        "fixture",
    ] {
        assert!(!bytes.contains(field));
    }
    std::fs::write(&file, "SELECT 33;").unwrap();
    let mut b = query_fixture("DEV");
    b.sources = a.sources;
    b.sources.reverse();
    assert!(Workspace::load(path.clone(), &mut b).unwrap());
    assert_eq!(b.tabs.len(), 2);
    assert_eq!(
        (b.current, b.tab_cursor, b.target, b.tab().target),
        (1, 1, 0, 0)
    );
    assert_eq!(b.sources[b.tabs[0].target].profile.database, "other");
    assert_eq!(b.sources[b.tabs[0].target].profile.environment, "DEV");
    assert!(b.tabs[0].editor.text().is_empty());
    assert_eq!(b.tab().editor.text(), "SELECT 33;");
    assert!(!b.tab().editor.dirty());
    assert!(!b.busy());
    assert!(b.history.is_empty());
    assert!(b.tabs.iter().all(|t| t.grid.rows.is_empty()
        && t.query.session.is_none()
        && t.last_sql.is_empty()
        && !t.preview));
    b.act(Run);
    assert!(matches!(b.dialog, Some(Dialog::Approve(_))));

    // A missing file remains recoverable. A different profile with the same name is never substituted.
    std::fs::remove_file(&file).unwrap();
    let mut c = query_fixture("DEV");
    c.sources.push(b.sources.remove(0));
    Workspace::load(path, &mut c).unwrap();
    assert_eq!(c.tabs.len(), 1);
    assert_eq!(c.tab().target, 1);
    assert_eq!(c.tab().missing_file.as_deref(), Some(file.as_path()));
    assert!(c.notice.contains("Skipped 1"));
    assert!(c.tab().editor.text().is_empty());
}

#[test]
fn concurrent_and_unreadable_workspaces_are_preserved() {
    use crate::restore::Workspace;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let mut a = query_fixture("DEV");
    let mut b = query_fixture("DEV");
    Workspace::load(path.clone(), &mut a).unwrap();
    Workspace::load(path.clone(), &mut b).unwrap();
    a.workspace.as_ref().unwrap().save(&a).unwrap();
    let saved = std::fs::read(&path).unwrap();
    assert!(b.workspace.as_ref().unwrap().save(&b).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), saved);
    std::fs::write(&path, "broken").unwrap();
    let mut c = query_fixture("DEV");
    assert!(Workspace::load(path.clone(), &mut c).is_err());
    assert!(c.workspace.is_none());
    assert_eq!(std::fs::read_to_string(path).unwrap(), "broken");
}

#[test]
fn pasted_tabs_survive_selection_and_undo_at_their_display_width() {
    let mut a = App::new();
    a.act(New);
    let text = "SELECT N'å\t12345' AS city;\n-- q/?";
    a.input(Event::Paste(text.replace('\n', "\r\n")));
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
    assert_eq!(a.tab().editor.selected().as_deref(), Some(text));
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
        assert_eq!(app.tab().status, "Disconnected");
    }
    assert!(app.history.is_empty());
    app.act(New);
    app.input(Event::Paste("SELECT 1;".into()));
    key(&mut app, F(5));
    assert!(matches!(app.dialog, Some(Dialog::Approve(_))));
}

#[test]
fn inspector_reaches_the_end_of_a_large_value_and_discards_stale_rows() {
    use radverk::grid::{Column, Grid, Value::Text};
    let mut app = App::new();
    let long = format!("START\n{}THE LAST LINE", "東京\n".repeat(70_000));
    app.active().grid = Grid::new(
        vec![Column::new("Payload", "nvarchar", 16)],
        vec![vec![Text(long.clone())], vec![Text("next row".into())]],
    );
    key(&mut app, Enter);
    assert!(paint(&mut app, 80, 24).contains("Preparing row"));
    key(&mut app, Down);
    settle(&mut app);
    let r = find(&app, Inspector);
    let screen = paint(&mut app, 80, 24);
    // One occurrence in the grid and another inside the inspector.
    assert_eq!(screen.matches("next row").count(), 2);
    assert!(!screen.contains("Preparing row"));
    assert_eq!(app.tab().grid.row, 1);
    key(&mut app, Up);
    paint(&mut app, 80, 24);
    settle(&mut app);
    assert!(paint(&mut app, 80, 24).contains("Payload  nvarchar"));
    app.input(Event::Key(KeyEvent::new(PageDown, Mods::ALT)));
    paint(&mut app, 80, 24);
    assert_eq!(app.tab().grid.scroll, Some(app.page));
    app.input(Event::Key(KeyEvent::new(Home, Mods::ALT)));
    assert_eq!(app.tab().grid.scroll, Some(0));
    app.input(Event::Key(KeyEvent::new(End, Mods::ALT)));
    assert!(paint(&mut app, 80, 24).contains("THE LAST LINE"));
    assert!(app.tab().grid.scroll.unwrap() > u16::MAX as usize);
    mouse(&mut app, Mouse::ScrollUp, r.x + 1, r.y + 4);
    assert!(!paint(&mut app, 80, 24).contains("THE LAST LINE"));
    click(&mut app, ScrollDetail(isize::MIN));
    paint(&mut app, 80, 24);
    assert_eq!(app.tab().grid.scroll, Some(0));
    click(&mut app, ScrollDetail(isize::MAX));
    assert!(paint(&mut app, 80, 24).contains("THE LAST LINE"));
    key(&mut app, Esc);
    assert_eq!(app.tab().grid.copy().unwrap(), long);
    assert_eq!(app.tab().grid.row, 0);
    assert!(!paint(&mut app, 80, 24).contains("Row detail"));
}

#[test]
fn inspector_preserves_viewport_and_selection_and_reveals_selected_field() {
    let mut app = App::new();
    app.act(Preview(3));
    app.active().grid.select(41, 48, false);
    app.active().grid.select(42, 49, true);
    paint(&mut app, 120, 34);
    let position = |a: &App| {
        let g = &a.tab().grid;
        (g.top, g.left, g.row, g.col, g.anchor, g.copy())
    };
    let before = position(&app);
    key(&mut app, Enter);
    let screen = paint(&mut app, 120, 34);
    assert!(screen.contains("Field50  int"));
    assert_eq!(position(&app), before);
    click(&mut app, Detail);
    assert!(!paint(&mut app, 120, 34).contains("Row detail"));
    assert_eq!(position(&app), before);
}

mod mouse_guide;

#[test]
fn schema_and_trace_reviews_reject_changed_database_identity() {
    for action in [ExtractDacpac(0), CompareSchema(0), LiveProfiler] {
        let mut app = query_fixture("PROD");
        app.sources[0].login = |_| Err("Fixture only");
        app.act(ListDatabases);
        settle(&mut app);
        app.databases
            .as_mut()
            .unwrap()
            .entries
            .push(radverk::db::Database {
                name: "sample".into(),
                accessible: true,
                change_key: Some("A".repeat(64)),
                owner: "test_owner".into(),
                status: "Normal".into(),
            });
        paint(&mut app, 80, 24);
        click(&mut app, action);
        if action != LiveProfiler {
            app.input(Event::Paste("schema.bacpac".into()));
            key(&mut app, Enter);
            assert!(paint(&mut app, 80, 24).contains("ending in .dacpac"));
            ctrl(&mut app, 'u');
            app.input(Event::Paste("schema.dacpac".into()));
            if action == CompareSchema(0) {
                key(&mut app, Tab);
                app.input(Event::Paste("review.txt".into()));
                key(&mut app, Enter);
                assert!(paint(&mut app, 80, 24).contains("new .sql file"));
                ctrl(&mut app, 'u');
            }
            key(&mut app, Enter);
        }
        key(&mut app, Char('y'));
        assert!(!app.busy());
        let page = paint(&mut app, 80, 24);
        assert!(page.contains("sample") && page.contains("PROD · fixture"));
        app.databases.as_mut().unwrap().entries[0].change_key = Some("B".repeat(64));
        click(&mut app, Confirm);
        assert!(!app.busy());
        assert!(paint(&mut app, 80, 24).contains("Target changed"));
        assert_eq!(app.tabs.len(), 1);
    }
}

#[test]
fn database_review_is_modal_and_never_retargets_a_query() {
    for (w, h) in [(80, 24), (120, 34)] {
        let mut app = query_fixture("PROD");
        app.sources[0].login = |_| Err("Fixture only");
        app.act(ListDatabases);
        settle(&mut app);
        let page = paint(&mut app, w, h);
        assert!(page.contains("c Create") && page.contains("i Import BACPAC"));
        click(&mut app, CreateDatabase);
        app.input(Event::Paste("test]123".into()));
        key(&mut app, Enter);
        let page = paint(&mut app, w, h);
        assert!(page.contains("PROD · fixture") && page.contains("127.0.0.1:1433"));
        assert!(page.contains("CREATE DATABASE [test]]123];"));
        app.input(Event::Paste("y".into()));
        key(&mut app, F(5));
        key(&mut app, Char('1'));
        assert!(!app.busy());
        paint(&mut app, 79, 24);
        key(&mut app, Char('y'));
        assert!(paint(&mut app, w, h).contains("y  Create"));
        key(&mut app, Enter);
        assert!(app.dialog.is_none());
        key(&mut app, Char('i'));
        app.input(Event::Paste("bad\nname".into()));
        assert!(paint(&mut app, w, h).contains("Paste a single line"));
        // Keep the filename on one line at 80 columns regardless of HOME length.
        let package = "/tmp/demo file.BACPAC";
        app.input(Event::Paste(package.into()));
        click(&mut app, DatabaseField(false));
        app.input(Event::Paste("db_2".into()));
        key(&mut app, Enter);
        let page = paint(&mut app, w, h);
        assert!(page.contains(package) && page.contains("y  Import"));
        app.sources[0].profile.host = "changed.invalid".into();
        click(&mut app, Confirm);
        assert!(paint(&mut app, w, h).contains("Target changed"));
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(
            app.sources[app.tab().target].profile.database,
            "radverk_test"
        );
        assert!(!app.busy());
    }
}

#[test]
fn database_commands_require_a_live_database_list_and_validate_input() {
    let mut app = App::new();
    app.act(CreateDatabase);
    assert!(app.dialog.is_none());
    let mut app = query_fixture("DEV");
    app.sources[0].login = |_| Err("Fixture only");
    app.act(ImportBacpac);
    assert!(app.dialog.is_none());
    app.act(ListDatabases);
    settle(&mut app);
    key(&mut app, Char('i'));
    app.input(Event::Paste("demo.bak".into()));
    key(&mut app, Tab);
    key(&mut app, Enter);
    assert!(paint(&mut app, 80, 24).contains("Use 1–128"));
    app.input(Event::Paste("new".into()));
    key(&mut app, Enter);
    assert!(paint(&mut app, 80, 24).contains("ending in .bacpac"));
    key(&mut app, BackTab);
    ctrl(&mut app, 'u');
    app.input(Event::Paste("missing.bacpac".into()));
    key(&mut app, Enter);
    assert!(paint(&mut app, 80, 24).contains("y  Import"));
    key(&mut app, Char('y'));
    key(&mut app, Esc);
    assert!(app.dialog.is_some());
    settle(&mut app);
    assert!(paint(&mut app, 80, 24).contains("Choose an existing .bacpac"));
}

#[test]
fn bacpac_export_uses_the_selected_accessible_database_and_requires_approval() {
    use radverk::db::Database;
    for (w, h) in [(80, 24), (120, 34)] {
        let mut app = query_fixture("PROD");
        app.sources[0].login = |_| Err("Fixture only");
        app.act(ListDatabases);
        settle(&mut app);
        let dbs = app.databases.as_mut().unwrap();
        dbs.entries = vec![
            Database {
                name: "blocked".into(),
                accessible: false,
                change_key: None,
                owner: "test_owner".into(),
                status: "Normal".into(),
            },
            Database {
                name: "other".into(),
                accessible: true,
                change_key: None,
                owner: "test_owner".into(),
                status: "Normal".into(),
            },
        ];
        key(&mut app, Char('x'));
        assert!(app.dialog.is_none() && app.notice.contains("No access"));
        key(&mut app, Down);
        assert!(paint(&mut app, w, h).contains("x Export"));
        key(&mut app, Char('x'));
        key(&mut app, Tab);
        app.input(Event::Paste("~/data.json".into()));
        key(&mut app, Enter);
        assert!(paint(&mut app, w, h).contains("ending in .bacpac"));
        ctrl(&mut app, 'u');
        app.input(Event::Paste("~/data.bacpac".into()));
        key(&mut app, Enter);
        let review = paint(&mut app, w, h);
        assert!(review.contains("Source   other") && review.contains("PROD · fixture"));
        assert!(review.contains("y  Export") && review.contains("entire database"));
        assert!(!review.contains("CREATE DATABASE"));
        app.input(Event::Paste("y".into()));
        key(&mut app, F(5));
        key(&mut app, Enter);
        assert!(app.dialog.is_none() && !app.busy());
        key(&mut app, Up);
        paint(&mut app, w, h);
        click(&mut app, ExportBacpac(1));
        assert_eq!(app.table, 1);
        assert!(paint(&mut app, w, h).contains("Save to"));
        key(&mut app, Esc);
        assert_eq!(
            app.sources[app.tab().target].profile.database,
            "radverk_test"
        );
    }
}

#[test]
fn database_changes_require_a_visible_current_target_and_acknowledgement() {
    let mut app = query_fixture("PROD");
    app.sources[0].login = |_| Err("Fixture only");
    app.act(ListDatabases);
    settle(&mut app);
    app.databases.as_mut().unwrap().entries = vec![
        radverk::db::Database {
            name: "master".into(),
            accessible: true,
            change_key: None,
            owner: "test_owner".into(),
            status: "Normal".into(),
        },
        radverk::db::Database {
            name: "Test]Db".into(),
            accessible: true,
            change_key: Some("f".repeat(64)),
            owner: "test_owner".into(),
            status: "Normal".into(),
        },
    ];
    for k in [Delete, F(2)] {
        key(&mut app, k);
        assert!(app.dialog.is_none() && app.notice.contains("Protected"));
    }
    key(&mut app, Down);
    paint(&mut app, 80, 24);
    click(&mut app, DeleteDatabase(1));
    let page = paint(&mut app, 80, 24);
    for text in [
        "Drop Database",
        "PROD · fixture",
        "Drop 'Test]Db'",
        "Database Details",
        "Name",
        "Owner",
        "Status",
        "test_owner",
        "Normal",
        "Drop Database Options",
        "[ ] I understand this action is permanent and irreversible",
    ] {
        assert!(page.contains(text), "Missing {text}");
    }
    assert!(!app.hits.iter().any(|(_, a)| *a == Confirm));
    app.input(Event::Paste("other_db y".into()));
    app.input(Event::Paste("other_db\ny".into()));
    key(&mut app, Char('y'));
    assert!(paint(&mut app, 80, 24).contains("[ ] I understand"));
    key(&mut app, Char(' '));
    key(&mut app, Char('y'));
    assert!(!app.busy());
    assert!(paint(&mut app, 80, 24).contains("y  Drop Database"));
    paint(&mut app, 79, 24);
    key(&mut app, Char('y'));
    assert!(paint(&mut app, 120, 34).contains("y  Drop Database"));
    app.input(Event::Paste("y".into()));
    key(&mut app, F(5));
    key(&mut app, Enter);
    assert!(app.dialog.is_none() && !app.busy());
    key(&mut app, F(2));
    app.input(Event::Paste("New]Db".into()));
    key(&mut app, Enter);
    let page = paint(&mut app, 80, 24);
    assert!(page.contains("ALTER DATABASE [Test]]Db] MODIFY NAME = [New]]Db];"));
    app.databases.as_mut().unwrap().entries[1].change_key = Some("0".repeat(64));
    click(&mut app, Confirm);
    assert!(paint(&mut app, 80, 24).contains("Target changed"));
    assert!(!app.busy());
}

#[test]
fn drop_options_are_checked_and_require_new_acknowledgement_on_change_or_retry() {
    let mut app = query_fixture("PROD");
    app.sources[0].login = |_| Err("Offline");
    app.act(ListDatabases);
    settle(&mut app);
    app.databases
        .as_mut()
        .unwrap()
        .entries
        .push(radverk::db::Database {
            name: "sample".into(),
            accessible: true,
            change_key: Some("a".repeat(64)),
            owner: "test_owner".into(),
            status: "Normal".into(),
        });
    key(&mut app, Delete);
    let page = paint(&mut app, 80, 24);
    assert!(
        page.contains("[x] Drop active connections")
            && page.contains("[x] Delete backup and restore history")
    );
    click(&mut app, PreviewDrop);
    let page = paint(&mut app, 80, 24);
    assert!(page.contains("SINGLE_USER") && page.contains("Keep backup files"));
    for _ in 0..20 {
        key(&mut app, Down);
    }
    let page = paint(&mut app, 80, 24);
    assert!(
        page.contains("sp_delete_database_backuphistory") && !page.contains("y  Drop Database")
    );
    key(&mut app, Char('y'));
    assert!(!app.busy());
    key(&mut app, Esc);
    paint(&mut app, 80, 24);
    click(&mut app, AcknowledgeDrop);
    assert!(paint(&mut app, 80, 24).contains("y  Drop Database"));
    key(&mut app, Tab);
    key(&mut app, Char(' '));
    let page = paint(&mut app, 80, 24);
    assert!(page.contains("[ ] Drop active connections") && page.contains("[ ] I understand"));
    key(&mut app, F(4));
    key(&mut app, Tab);
    key(&mut app, Char(' '));
    let page = paint(&mut app, 80, 24);
    assert!(
        page.contains("[ ] Delete backup and restore history") && page.contains("[x] I understand")
    );
    let Some(Dialog::Database(form)) = &mut app.dialog else {
        panic!()
    };
    form.state = crate::provision::State::Done(Err(radverk::db::provision::BUSY));
    key(&mut app, Char('r'));
    let page = paint(&mut app, 80, 24);
    assert!(page.contains("[ ] I understand") && !page.contains("y  Drop Database"));
    click(&mut app, ToggleDisconnect);
    key(&mut app, Char('s'));
    let page = paint(&mut app, 80, 24);
    assert!(page.contains("SINGLE_USER") && page.contains("Keep backup and restore history"));
    key(&mut app, Enter);
    paint(&mut app, 80, 24);
    click(&mut app, AcknowledgeDrop);
    paint(&mut app, 80, 24);
    app.databases.as_mut().unwrap().entries[0].change_key = Some("b".repeat(64));
    click(&mut app, Confirm);
    assert!(paint(&mut app, 80, 24).contains("Target changed"));
    assert!(!app.busy());
}

#[test]
fn long_database_review_requires_scrolling_to_the_end() {
    let mut app = query_fixture("PROD");
    app.sources[0].login = |_| Err("Fixture only");
    app.act(ListDatabases);
    settle(&mut app);
    app.databases.as_mut().unwrap().entries = vec![radverk::db::Database {
        name: "]".repeat(128),
        accessible: true,
        change_key: Some("b".repeat(64)),
        owner: "test_owner".into(),
        status: "Normal".into(),
    }];
    key(&mut app, F(2));
    app.input(Event::Paste("a]".repeat(64)));
    key(&mut app, Enter);
    let page = paint(&mut app, 80, 24);
    assert!(page.contains("Scroll to the end") && !page.contains("y  Rename"));
    key(&mut app, Char('y'));
    assert!(!app.busy());
    for _ in 0..20 {
        key(&mut app, Down);
    }
    let page = paint(&mut app, 80, 24);
    assert!(page.contains("Saved profiles are unchanged") && page.contains("y  Rename"));
    key(&mut app, Up);
    assert!(!paint(&mut app, 80, 24).contains("y  Rename"));
    key(&mut app, Esc);
    assert!(app.dialog.is_none() && !app.busy());
    app.databases.as_mut().unwrap().entries[0].name = "界".repeat(128);
    key(&mut app, Delete);
    key(&mut app, Char(' '));
    let page = paint(&mut app, 80, 24);
    assert!(page.contains("Scroll to the end") && !page.contains("y  Drop Database"));
    key(&mut app, Char('y'));
    assert!(!app.busy());
    for _ in 0..10 {
        key(&mut app, Down);
    }
    assert!(paint(&mut app, 80, 24).contains("y  Drop Database"));
    key(&mut app, Up);
    assert!(!paint(&mut app, 80, 24).contains("y  Drop Database"));
}

#[test]
fn database_change_keeps_sql_but_invalidates_the_old_tab_and_schema() {
    let mut app = query_fixture("DEV");
    app.sources[0].login = |_| Err("Fixture only");
    app.active().editor.insert("SELECT 42");
    let sql = app.tab().editor.text();
    app.act(ListDatabases);
    settle(&mut app);
    app.databases
        .as_mut()
        .unwrap()
        .entries
        .push(radverk::db::Database {
            name: "radverk_test".into(),
            accessible: true,
            change_key: Some("a".repeat(64)),
            owner: "test_owner".into(),
            status: "Normal".into(),
        });
    key(&mut app, F(2));
    if let Some(Dialog::Database(form)) = &mut app.dialog {
        form.activity = Some(crate::provision::Activity::new("Renaming database…"));
        form.show_activity = true;
        form.state = crate::provision::State::Running {
            job: Some(crate::workspace::start(|| {
                Ok(crate::provision::Output::Done)
            })),
            stop: Default::default(),
            updates: std::sync::mpsc::channel().1,
        };
    }
    settle(&mut app);
    assert!(app.tab().query.lost);
    assert_eq!(app.tab().editor.text(), sql);
    assert_eq!(app.sources[0].profile.database, "radverk_test");
    assert!(app.sources[0].status.contains("Database changed"));
}

#[test]
fn script_menu_routes_to_a_new_target_bound_tab_with_prod_review() {
    use radverk::db::{Kind, Object, script::Script};
    let mut app = query_fixture("PROD");
    app.sources[0].login = |_| Err("Synthetic login error");
    app.sources[0].install(
        vec![Object {
            schema: "dbo".into(),
            name: "Report".into(),
            kind: Kind::Procedure,
            columns: vec![],
        }]
        .into(),
    );
    app.active().editor.insert("SELECT 42");
    app.active().query.database = Some("elsewhere".into());
    key(&mut app, Esc);
    key(&mut app, Char('2'));
    key(&mut app, Char('s'));
    assert!(app.dialog.is_none());
    key(&mut app, Down);
    assert!(paint(&mut app, 80, 24).contains("s Script as"));
    click(&mut app, Scripts);
    let menu = paint(&mut app, 80, 24);
    assert!(menu.contains("dbo.Report") && menu.contains("a  ALTER") && menu.contains("e  EXEC"));
    click(&mut app, Generate(Script::Exec));
    settle(&mut app);
    assert!(paint(&mut app, 80, 24).contains("Synthetic login error"));
    key(&mut app, Esc);
    assert_eq!(app.tabs.len(), 1);
    key(&mut app, Char('s'));
    key(&mut app, Char('d'));
    let sql = "DROP PROCEDURE [dbo].[Report];";
    let Some(Dialog::Scripts(menu)) = &mut app.dialog else {
        panic!()
    };
    assert_eq!(menu.action, Some(Script::Drop));
    menu.job = Some(crate::workspace::start(|| Ok(sql.into())));
    settle(&mut app);
    assert_eq!(app.tabs.len(), 2);
    assert_eq!(app.tabs[0].editor.text(), "SELECT 42");
    assert!(app.tabs[0].editor.dirty());
    assert_eq!(app.tab().editor.text(), sql);
    assert!(app.tab().query.database.is_none());
    assert!(!app.tab().preview && app.history.is_empty() && !app.busy());
    key(&mut app, F(5));
    let page = paint(&mut app, 120, 34);
    assert!(page.contains(sql) && page.contains("radverk_test") && page.contains("Run SQL"));
    assert!(matches!(app.dialog, Some(Dialog::Approve(_))));
    key(&mut app, Enter);
    assert!(!app.busy() && app.dialog.is_none());
}

#[test]
fn table_script_menu_ignores_invalid_actions_and_late_results() {
    use radverk::db::{Kind, Object, script::Script};
    let mut app = query_fixture("DEV");
    app.sources[0].login = |_| Err("No connection");
    app.sources[0].install(
        vec![Object {
            schema: "dbo".into(),
            name: "A".into(),
            kind: Kind::Table,
            columns: vec![],
        }]
        .into(),
    );
    app.focus(1);
    app.table = 1;
    paint(&mut app, 80, 24);
    click(&mut app, Scripts);
    let page = paint(&mut app, 80, 24);
    assert!(page.contains("d  DROP") && !page.contains("a  ALTER") && !page.contains("e  EXEC"));
    for k in [Char('e'), Char('a'), F(5)] {
        key(&mut app, k);
    }
    assert!(!app.busy());
    click(&mut app, Generate(Script::Create));
    key(&mut app, Esc);
    app.tick();
    assert!(app.dialog.is_none() && !app.busy() && app.tabs.len() == 1);
}

#[test]
fn native_backup_requires_a_reviewed_server_path_and_never_uses_editor_sql() {
    use radverk::db::Database;
    for (w, h) in [(80, 24), (120, 34)] {
        let mut app = query_fixture("PROD");
        app.sources[0].login = |_| Err("Fixture only");
        app.active().editor.insert("SELECT 123");
        app.act(BackupDatabase(0));
        assert!(app.dialog.is_none());
        app.act(ListDatabases);
        settle(&mut app);
        app.databases.as_mut().unwrap().entries = vec![
            Database {
                name: "master".into(),
                accessible: true,
                change_key: None,
                owner: "test_owner".into(),
                status: "Normal".into(),
            },
            Database {
                name: "Other]DB".into(),
                accessible: true,
                change_key: Some("b".repeat(64)),
                owner: "test_owner".into(),
                status: "Normal".into(),
            },
        ];
        key(&mut app, Char('b'));
        assert!(app.dialog.is_none() && app.notice.contains("Protected"));
        key(&mut app, Down);
        let page = paint(&mut app, w, h);
        assert!(page.contains("b Backup") && page.contains("o Restore"));
        click(&mut app, BackupDatabase(1));
        app.input(Event::Paste("~/demo.bak".into()));
        key(&mut app, Enter);
        assert!(paint(&mut app, w, h).contains("absolute .bak path"));
        ctrl(&mut app, 'u');
        app.input(Event::Paste("/data/test.bak".into()));
        key(&mut app, Enter);
        key(&mut app, Char('y'));
        assert!(!app.busy());
        let page = paint(&mut app, w, h);
        assert!(page.contains("PROD · fixture") && page.contains("BACKUP DATABASE [Other]]DB]"));
        assert!(page.contains("y  Backup"));
        key(&mut app, Enter);
        assert!(app.dialog.is_none() && !app.busy());
        key(&mut app, Char('o'));
        app.input(Event::Paste("/data/test.bak".into()));
        paint(&mut app, w, h);
        click(&mut app, DatabaseField(false));
        app.input(Event::Paste("Restored".into()));
        key(&mut app, Enter);
        settle(&mut app);
        let page = paint(&mut app, w, h);
        assert!(page.contains("Fixture only") && !page.contains("y  Restore"));
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.tab().editor.text(), "SELECT 123");
    }
}

#[test]
fn sql_tools_preserve_the_editor_and_review_only_the_original_statement() {
    use crate::sql_tools::{Output, Pending};
    let mut app = query_fixture("PROD");
    let first = "SELECT N'Å🌲;';\n";
    let chosen = "select  2;";
    let sql = format!("{first}{chosen}\nSELECT 3;");
    app.input(Event::Paste(sql.clone()));
    key(&mut app, Up);
    key(&mut app, Home);
    let start = first.chars().count();
    let end = start + chosen.chars().count();
    let response = |output| {
        Dialog::Sql(Pending {
            format: matches!(output, Output::Format { .. }),
            job: Some({
                let (tx, rx) = std::sync::mpsc::channel();
                tx.send(Ok(output)).unwrap();
                rx
            }),
        })
    };

    for (a, b) in [(start, start), (0, 2), (start, usize::MAX)] {
        app.dialog = Some(response(Output::Statement { start: a, end: b }));
        app.tick();
        assert!(app.dialog.is_none() && app.tab().query.session.is_none());
        assert!(!app.tab().editor.has_selection());
    }
    app.dialog = Some(response(Output::Statement { start, end }));
    app.tick();
    assert!(matches!(&app.dialog, Some(Dialog::Approve(review))
        if review.snapshot.sql == chosen && review.snapshot.selection == Some((2,1))));
    for code in [F(7), F(8), F(5)] {
        key(&mut app, code);
        assert!(matches!(app.dialog, Some(Dialog::Approve(_))));
    }
    key(&mut app, Esc);
    key(&mut app, F(8));
    assert!(app.notice.contains("F5") && app.tab().query.session.is_none());
    app.dialog = Some(response(Output::Format {
        formatted: "SELECT 2;".into(),
        cursor: 0,
    }));
    app.tick();
    assert_eq!(app.tab().editor.selected().as_deref(), Some("SELECT 2;"));
    assert_eq!(app.tab().editor.text(), sql.replace(chosen, "SELECT 2;"));
    ctrl(&mut app, 'z');
    assert_eq!(app.tab().editor.text(), sql);
    ctrl(&mut app, 'y');
    assert_eq!(app.tab().editor.text(), sql.replace(chosen, "SELECT 2;"));
    assert!(app.history.is_empty() && app.tab().query.session.is_none());
}

#[test]
fn sql_tool_buttons_fit_and_pending_work_can_be_dismissed() {
    let mut app = query_fixture("PROD");
    app.input(Event::Paste("SELECT 1;".into()));
    for width in [80, 100, 120] {
        app.splits.sidebar = Some(55);
        for action in [FormatSql, RunStatement] {
            let screen = paint(&mut app, width, 24);
            assert!(
                screen.contains(" INSERT ")
                    && screen.contains("F7 Format")
                    && screen.contains("F8 Run")
            );
            click(&mut app, action);
            assert!(matches!(&app.dialog,Some(Dialog::Sql(p)) if p.format == (action==FormatSql)));
            app.input(Event::Paste("x".into()));
            key(&mut app, Esc);
            app.tick();
            assert_eq!(app.tab().editor.text(), "SELECT 1;");
            assert!(app.dialog.is_none() && app.tab().query.session.is_none());
        }
    }
}

#[test]
fn metadata_branches_follow_the_clicked_object_and_preserve_the_editor() {
    use radverk::db::{Kind, Object, metadata::Section};
    let mut app = query_fixture("DEV");
    app.input(Event::Paste("SELECT 123;".into()));
    ctrl(&mut app, 'a');
    let mut source = query_fixture("PROD").sources.remove(0);
    source.profile.database = "other".into();
    source.login = |p| {
        assert_eq!(p.database, "other");
        Err("Synthetic metadata denial")
    };
    source.install(
        vec![
            Object {
                schema: "dbo".into(),
                name: "Reports".into(),
                kind: Kind::View,
                columns: (0..5)
                    .map(|i| (format!("field{i}"), "int".into()))
                    .collect(),
            },
            Object {
                schema: "dbo".into(),
                name: "Routine".into(),
                kind: Kind::Procedure,
                columns: vec![],
            },
        ]
        .into(),
    );
    app.sources.push(source);
    app.select_target(1);
    app.act(Focus(1));
    paint(&mut app, 80, 24);
    key(&mut app, Char('/'));
    app.input(Event::Paste("field4".into()));
    key(&mut app, Enter);
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("field0") && screen.contains("field4"));
    key(&mut app, Down);
    key(&mut app, Char('t'));
    assert!(app.dialog.is_none() && app.notice.contains("table or view"));
    paint(&mut app, 80, 24);
    click(&mut app, Inspect(Section::Indexes, 1));
    settle(&mut app);
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("PROD · fixture / other · View dbo.Reports"));
    assert!(screen.contains("Synthetic metadata denial") && !screen.contains("No visible indexes"));
    click(&mut app, Dismiss);
    key(&mut app, Char('k'));
    assert!(app.dialog.is_none());
    key(&mut app, Char('t'));
    assert!(matches!(&app.dialog,Some(Dialog::Metadata(p)) if p.section==Section::Triggers));
    key(&mut app, Esc);
    app.tick();
    assert!(app.dialog.is_none() && !app.busy());
    assert_eq!(app.tab().target, 0);
    assert_eq!(app.tab().editor.selected().as_deref(), Some("SELECT 123;"));
    assert!(app.tab().query.session.is_none() && app.history.is_empty());
}

#[test]
fn metadata_paging_filter_and_resize_preserve_complete_entries() {
    use crate::{
        document::{Document, Format},
        metadata::{Entry, Panel, WIDTH},
    };
    let mut app = query_fixture("PROD");
    app.dialog = Some(Dialog::Metadata(Box::new(Panel {
        section: radverk::db::metadata::Section::Indexes,
        target: Document::plain("PROD · dbo.Items", WIDTH, Format::Heading),
        filter: String::new(),
        job: None,
        error: None,
        top: 0,
        page: 0,
        entries: (0..30)
            .map(|i| Entry::new(format!("[Åland{i}]\n  UNIQUE\n  Keys  [col{i}] ASC")))
            .collect(),
    })));
    assert!(paint(&mut app, 80, 24).contains("[Åland0]"));
    click(&mut app, ScrollMetadata(15));
    assert!(!paint(&mut app, 80, 24).contains("[Åland0]"));
    key(&mut app, End);
    assert!(paint(&mut app, 80, 24).contains("[col29] ASC"));
    key(&mut app, Home);
    assert!(paint(&mut app, 80, 24).contains("[Åland0]"));
    app.input(Event::Paste("åLAND19".into()));
    app.input(Event::Resize(120, 34));
    let screen = paint(&mut app, 120, 34);
    assert!(
        screen.contains("1 / 30") && screen.contains("[col19]") && !screen.contains("[Åland0]")
    );
    key(&mut app, Char('x'));
    assert!(paint(&mut app, 80, 24).contains("No matches"));
    click(&mut app, Clear);
    assert!(paint(&mut app, 80, 24).contains("30 / 30"));
    key(&mut app, Enter);
    assert!(app.dialog.is_none() && app.tab().query.session.is_none());
}

mod activity;
mod completion;
mod editor_tools;
mod shortcuts;

mod library;

mod object_search;
mod palette;
mod plan;

mod compare;
mod csv_create;
mod designer;
mod history;
mod layout;
mod live;
mod profiles;
mod project;
mod results;
mod schema_compare;
mod sqlcmd;
mod store;
mod syntax;
mod transactions;
