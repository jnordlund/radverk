use super::*;
use crate::{
    layout::{Split, Splits},
    restore::Workspace,
};

#[test]
fn compact_layout_keeps_the_active_script_and_sql_target_visible() {
    for (env, name) in [("PROD", "review.sql"), ("DEV", "OrderList.sql")] {
        let mut app = query_fixture(env);
        app.sources[0].profile.port = Some(54321);
        app.active().name = name.into();
        app.act(Editor);
        for editing in [true, false] {
            let screen = paint(&mut app, 80, 24);
            assert_eq!(screen.contains("INSERT"), editing);
            assert!(screen.contains(name));
            assert!(screen.contains(&format!("{env} / radverk_test")));
            assert!(screen.contains("127.0.0.1:54321"));
            assert!(screen.contains("Run F5") && screen.contains("SQLCMD"));
            key(&mut app, Esc);
        }
    }
}

#[test]
fn maximize_tracks_focus_and_exposes_only_the_visible_panel() {
    for mut app in [App::new(), query_fixture("PROD")] {
        app.focus(Pane::Connections);
        key(&mut app, Char('z'));
        for (w, h) in [(80, 24), (120, 34), (160, 46)] {
            for i in 0..5 {
                let screen = paint(&mut app, w, h);
                assert!(
                    screen.contains("z Restore")
                        && screen.contains(if app.live() {
                            "PROD / radverk_test"
                        } else {
                            "DEV / Demo"
                        })
                );
                assert_eq!(app.focus, Pane::ALL[i]);
                for (n, rect) in app.panels.iter().enumerate() {
                    assert_eq!(
                        *rect,
                        if n == i {
                            Rect::new(0, 0, w, h - 3)
                        } else {
                            Rect::default()
                        }
                    );
                }
                assert!(
                    app.hits
                        .iter()
                        .all(|(r, a)| !matches!(a, Resize(_)) && r.right() <= w && r.bottom() <= h)
                );
                assert_eq!(app.hits.iter().any(|(_, a)| *a == Editor), i == 3);
                assert_eq!(app.hits.iter().any(|(_, a)| *a == Results), i == 4);
                if i % 2 == 0 {
                    key(&mut app, Tab)
                } else {
                    click(&mut app, Focus(Pane::ALL[i + 1]))
                }
            }
        }
        paint(&mut app, 120, 34);
        click(&mut app, Maximize);
        assert!(!app.maximized);
        assert!(paint(&mut app, 120, 34).contains("z Maximize"));
        assert!(app.panels.iter().all(|r| !r.is_empty()));
    }
}

#[test]
fn layout_respects_input_modes_and_keeps_editor_and_grid_selections() {
    let mut app = App::new();
    let cell = app.tab().grid.copy();
    app.act(Editor);
    ctrl(&mut app, 'a');
    for c in "z12345".chars() {
        key(&mut app, Char(c));
    }
    assert_eq!(app.tab().editor.text(), "z12345");
    assert!(!app.maximized);
    ctrl(&mut app, 'a');
    paint(&mut app, 80, 24);
    click(&mut app, Maximize);
    assert!(paint(&mut app, 80, 24).contains("Run selection F5"));
    key(&mut app, F(2));
    assert!(paint(&mut app, 80, 24).contains("Editor tools"));
    key(&mut app, Esc);
    key(&mut app, F(1));
    assert!(paint(&mut app, 80, 24).contains("Panel layout"));
    key(&mut app, Char('1'));
    key(&mut app, F(5));
    assert_eq!(app.focus, Pane::Editor);
    key(&mut app, Esc);
    assert!(app.editing);
    assert_eq!(app.tab().editor.selected().as_deref(), Some("z12345"));
    key(&mut app, Esc);
    key(&mut app, Char('5'));
    key(&mut app, Char('z'));
    assert_eq!(app.tab().grid.copy(), cell);
    assert!(app.tab().grid.detail && !app.maximized);
}

#[test]
fn split_drags_arrows_and_reset_use_the_same_constraints() {
    let mut app = App::new();
    paint(&mut app, 120, 34);
    let normal = app.panels;
    for (split, x, y, dx, dy) in [
        (Split::Sidebar, 30, 10, 8, 0),
        (Split::Query, 112, 8, 0, 3),
        (Split::Connections, 6, 5, 0, 2),
        (Split::Queries, 16, 25, 0, -2),
    ] {
        assert_eq!(app.hit(x, y).unwrap().1, Resize(split));
        mouse(&mut app, Mouse::Down(L), x, y);
        mouse(
            &mut app,
            Mouse::Drag(L),
            x.saturating_add_signed(dx),
            y.saturating_add_signed(dy),
        );
        mouse(
            &mut app,
            Mouse::Up(L),
            x.saturating_add_signed(dx),
            y.saturating_add_signed(dy),
        );
        paint(&mut app, 120, 34);
    }
    let expected = app.panels;
    assert_eq!(
        app.splits,
        Splits {
            sidebar: Some(39),
            query: Some(12),
            connections: Some(8),
            queries: Some(8)
        }
    );
    click(&mut app, Layout);
    key(&mut app, Char('r'));
    paint(&mut app, 120, 34);
    assert_eq!(app.panels, normal);
    key(&mut app, F(1));
    for n in [8, 3, 2, 2] {
        for _ in 0..n {
            key(&mut app, Right);
        }
        key(&mut app, Down);
    }
    paint(&mut app, 120, 34);
    assert_eq!(app.panels, expected);
    click(&mut app, Adjust(Split::Sidebar, -1));
    assert_eq!(app.splits.sidebar, Some(38));
    key(&mut app, Enter);
    app.focus(Pane::Objects);
    paint(&mut app, 80, 24);
    assert!(app.panels[0].width <= 26 && app.panels[1].height >= 7);
    app.input(Event::Resize(120, 34));
    paint(&mut app, 120, 34);
    assert_eq!(app.panels[0].width, 38);
    assert_eq!(app.panels[2].height, 8);
}

#[test]
fn workspace_round_trip_keeps_preferences_across_screen_sizes_and_resets() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let mut original = query_fixture("DEV");
    Workspace::load(path.clone(), &mut original).unwrap();
    original.splits = Splits {
        sidebar: Some(55),
        query: Some(28),
        connections: Some(10),
        queries: Some(14),
    };
    original.focus(Pane::Results);
    original.act(Maximize);
    original
        .workspace
        .as_ref()
        .unwrap()
        .save(&original)
        .unwrap();
    let saved = std::fs::read(&path).unwrap();
    let mut app = query_fixture("DEV");
    app.sources = original.sources;
    Workspace::load(path.clone(), &mut app).unwrap();
    assert!(app.maximized && app.focus == Pane::Results && !app.busy());
    paint(&mut app, 80, 24);
    app.workspace.as_ref().unwrap().save(&app).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), saved);
    key(&mut app, Char('z'));
    paint(&mut app, 160, 46);
    assert_eq!(app.panels[0], Rect::new(0, 0, 55, 10));
    assert_eq!(app.panels[2].height, 14);
    assert_eq!(app.panels[3].height, 28);
    app.act(ResetLayout);
    app.workspace.as_ref().unwrap().save(&app).unwrap();
    let reset = std::fs::read_to_string(&path).unwrap();
    assert!(!reset.contains("layout"));
    Workspace::load(path.clone(), &mut app).unwrap();
    assert_eq!(app.splits, Splits::default());
    assert!(!app.maximized && app.focus == Pane::Connections);
}

#[test]
fn invalid_panel_index_cannot_corrupt_the_previous_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let mut app = query_fixture("PROD");
    Workspace::load(path.clone(), &mut app).unwrap();
    app.act(Maximize);
    app.workspace.as_ref().unwrap().save(&app).unwrap();
    let mut data: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    data["layout"]["maximized"] = 5.into();
    let saved = data.to_string();
    std::fs::write(&path, &saved).unwrap();
    let mut next = query_fixture("PROD");
    assert!(Workspace::load(path.clone(), &mut next).is_err());
    assert!(next.workspace.is_none());
    assert_eq!(std::fs::read_to_string(path).unwrap(), saved);
}

#[test]
fn panel_shortcuts_and_mouse_clicks_reach_the_same_named_panels() {
    let mut app = App::new();
    for (digit, pane) in [
        ('1', Pane::Connections),
        ('2', Pane::Objects),
        ('3', Pane::Queries),
        ('4', Pane::Editor),
        ('5', Pane::Results),
    ] {
        key(&mut app, Char(digit));
        assert_eq!(app.focus, pane);
        key(&mut app, BackTab);
        assert_ne!(app.focus, pane);
        paint(&mut app, 160, 46);
        let area = app.panels[pane.index()];
        mouse(&mut app, Mouse::Down(L), area.x + 3, area.y);
        mouse(&mut app, Mouse::Up(L), area.x + 3, area.y);
        assert_eq!(app.focus, pane);
        assert_eq!(serde_json::to_value(pane).unwrap(), digit as u8 - b'1');
    }
    key(&mut app, Tab);
    assert_eq!(app.focus, Pane::Connections);
    key(&mut app, BackTab);
    assert_eq!(app.focus, Pane::Results);
    key(&mut app, Char('4'));
    key(&mut app, Enter);
    for digit in "12345".chars() {
        key(&mut app, Char(digit));
    }
    assert_eq!(app.focus, Pane::Editor);
    assert!(app.tab().editor.text().contains("12345"));
}

#[test]
fn demo_starts_with_grid_rows_even_when_detail_would_cover_them() {
    for (w, h, split) in [
        (80, 24, true),
        (99, 32, true),
        (100, 24, false),
        (100, 32, false),
        (101, 32, false),
        (102, 32, true),
        (120, 40, true),
    ] {
        let mut a = App::new();
        let screen = paint(&mut a, w, h);
        assert_eq!(screen.contains("Row detail"), split, "{w}x{h}");
        let header = find(&a, Sort(1));
        for (offset, text) in [(0, "FirstName"), (2, "Erik"), (3, "Sara")] {
            let start = usize::from((header.y + offset) * w + header.x);
            let value: String = screen
                .chars()
                .skip(start)
                .take(header.width.into())
                .collect();
            assert!(value.contains(text), "{w}x{h}: {value}");
        }
        assert_eq!(a.tab().grid.copy().unwrap(), "Sara");
    }
}

#[test]
fn demo_respects_explicit_detail_choices_after_resize() {
    let mut a = App::new();
    a.dialog = Some(Dialog::Profiles(Box::new(crate::profiles::Panel::welcome(
        Default::default(),
    ))));
    paint(&mut a, 120, 40);
    a.input(Event::Resize(100, 32));
    paint(&mut a, 100, 32);
    key(&mut a, Char('d'));
    assert!(!paint(&mut a, 100, 32).contains("Row detail"));
    key(&mut a, Enter);
    for w in [100, 120, 101] {
        a.input(Event::Resize(w, 32));
        assert!(paint(&mut a, w, 32).contains("Row detail"));
    }
    click(&mut a, Detail);
    for w in [101, 120, 100] {
        a.input(Event::Resize(w, 32));
        assert!(!paint(&mut a, w, 32).contains("Row detail"));
    }
    click(&mut a, Detail);
    assert!(paint(&mut a, 100, 32).contains("Row detail"));
    key(&mut a, Esc);
    assert!(!paint(&mut a, 100, 32).contains("Row detail"));
    assert_eq!(a.tab().grid.copy().unwrap(), "Sara");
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
            assert_eq!(a.focus, Pane::ALL[n as usize]);
            let area = a.panels[n as usize];
            mouse(&mut a, Mouse::Down(L), area.x + 3, area.y);
            assert_eq!(a.focus, Pane::ALL[n as usize]);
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
    assert_eq!(app.focus, Pane::Results);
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
        assert_eq!(app.focus, Pane::Editor);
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
    assert_eq!(app.focus, Pane::Results);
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
fn extreme_splits_keep_controls_inside_the_window() {
    let mut a = App::new();
    for w in [80, 100, 120, 160] {
        for bound in [0, u16::MAX] {
            a.splits.sidebar = Some(bound);
            a.splits.query = Some(bound);
            a.act(Editor);
            ctrl(&mut a, 'a');
            a.act(Focus(Pane::Connections));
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

#[test]
fn results_keep_the_run_origin_when_the_editor_and_target_change() {
    use radverk::db::execution::Origin;
    let mut app = query_fixture("PROD");
    app.sources.push(query_fixture("DEV").sources.remove(0));
    app.sources[1].profile.host = "other.local".into();
    app.select_target(1);
    app.focus(Pane::Editor);
    let mut origin = Origin::new(&app.sources[0].profile, "FirstDb");
    origin.sets.push("FirstDb".into());
    let t = app.active();
    t.query.origin = Some(Box::new(origin));
    t.query.database = Some("NextDb".into());
    t.query.document = Some(t.editor.document_id);
    t.query.revision = t.editor.revision;
    t.editor.insert(" -- changed");
    for (w, h) in [(80, 24), (160, 46)] {
        let screen = paint(&mut app, w, h);
        let row = app.panels[4].y as usize + 1;
        let source: String = screen
            .chars()
            .skip(row * w as usize)
            .take(w as usize)
            .collect();
        assert!(source.contains("From PROD / FirstDb"));
        assert!(source.contains("Changed") && source.contains("127.0.0.1"));
        assert!(screen.contains("PROD / NextDb"));
        assert!(!source.contains("other.local"));
    }
}

#[test]
fn auto_pin_and_temporary_sidebar_keep_focus_splits_and_sql() {
    for (w, h) in [
        (80, 24),
        (99, 30),
        (100, 30),
        (120, 34),
        (132, 40),
        (160, 46),
    ] {
        let mut a = App::new();
        a.focus(Pane::Results);
        paint(&mut a, w, h);
        let visible = w >= 100;
        assert_eq!(!a.panels[0].is_empty(), visible);
        for show in [!visible, visible] {
            key(&mut a, Char('0'));
            paint(&mut a, w, h);
            assert_eq!(!a.panels[0].is_empty(), show);
        }
        assert_eq!(a.sidebar_override, None);
        key(&mut a, Char('3'));
        key(&mut a, Down);
        let cursor = a.tab_cursor;
        let id = a.tab().id;
        paint(&mut a, w, h);
        let border = a.panels[0].right() - 1;
        mouse(&mut a, Mouse::Down(L), border, 2);
        mouse(&mut a, Mouse::Drag(L), border + 2, 2);
        mouse(&mut a, Mouse::Up(L), border + 2, 2);
        paint(&mut a, w, h);
        let panels = a.panels;
        assert_eq!(panels[0].width, border + 3);
        key(&mut a, Char('0'));
        paint(&mut a, w, h);
        assert!(a.panels[0].is_empty());
        key(&mut a, Char('0'));
        for _ in 0..2 {
            key(&mut a, Char('z'));
            paint(&mut a, w, h);
        }
        assert_eq!(a.panels, panels);
        assert_eq!(
            (a.focus, a.tab_cursor, a.tab().id),
            (Pane::Queries, cursor, id)
        );
        key(&mut a, F(1));
        paint(&mut a, w, h);
        click(&mut a, SetPreset(crate::layout::Preset::Compact));
        paint(&mut a, w, h);
        click(&mut a, PinSidebar);
        key(&mut a, Esc);
        a.act(New);
        for c in "012345M".chars() {
            key(&mut a, Char(c));
        }
        assert_eq!(a.tab().editor.text(), "012345M");
        assert!(a.dialog.is_none() && a.layout.pinned);
        paint(&mut a, w, h);
        assert_eq!(a.panels[0].width, panels[0].width);
        key(&mut a, Esc);
        key(&mut a, Char('0'));
        paint(&mut a, w, h);
        assert!(a.panels[0].is_empty() && a.layout.pinned);
    }
}

#[test]
fn saved_proportions_scale_without_saving_visibility_overrides() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let mut a = query_fixture("DEV");
    Workspace::load(path.clone(), &mut a).unwrap();
    a.focus(Pane::Results);
    paint(&mut a, 120, 33);
    a.act(Layout);
    a.act(SetPreset(crate::layout::Preset::Results));
    a.act(PinSidebar);
    key(&mut a, Esc);
    a.resize_split(Split::Sidebar, 36);
    a.resize_split(Split::Query, 12);
    key(&mut a, Char('0'));
    a.workspace.as_ref().unwrap().save(&a).unwrap();
    let mut restored = query_fixture("DEV");
    restored.sources = a.sources;
    Workspace::load(path, &mut restored).unwrap();
    restored.focus(Pane::Editor);
    paint(&mut restored, 160, 43);
    assert_eq!(restored.layout, a.layout);
    assert_eq!(restored.panels[0].width, 48);
    assert_eq!(restored.panels[3].height, 16);
    paint(&mut restored, 80, 24);
    assert_eq!(restored.panels[0].width, 24);
    paint(&mut restored, 120, 33);
    assert_eq!(restored.panels[0].width, 36);
}

#[test]
fn mixed_and_unknown_sources_do_not_claim_the_active_database() {
    use radverk::db::execution::{Origin, Outcome};
    let mut a = query_fixture("PROD");
    let mut origin = Origin::new(&a.sources[0].profile, "Start");
    origin.mixed = true;
    origin.sets.push("BeforeUse".into());
    a.active().query.origin = Some(Box::new(origin));
    a.active().query.database = Some("AfterUse".into());
    assert!(paint(&mut a, 80, 24).contains("Mixed · set context PROD / BeforeUse"));
    a.act(Messages);
    assert!(paint(&mut a, 80, 24).contains("Mixed · started on PROD / Start"));
    a.active().query.origin = None;
    a.active().query.outcome = Some(Outcome::Failed);
    assert!(paint(&mut a, 80, 24).contains("Source unconfirmed"));
}

#[test]
fn clipped_targets_have_an_offline_mouse_and_keyboard_review() {
    let mut a = query_fixture("PROD");
    a.sources[0].profile.name = format!("{} Tail", "Long".repeat(24));
    a.sources.push(query_fixture("DEV").sources.remove(0));
    a.select_target(1);
    a.act(Focus(Pane::Editor));
    paint(&mut a, 80, 24);
    click(&mut a, TargetDetails);
    for _ in 0..2 {
        let view = paint(&mut a, 80, 24);
        assert!(view.contains("Run target and result origin") && view.contains("Tail"));
        assert!(view.contains("PROD / radverk_test") && view.contains("DEV / radverk_test"));
        key(&mut a, Esc);
        assert!(a.dialog.is_none() && a.tab().query.session.is_none());
        if a.focus == Pane::Editor {
            key(&mut a, Char('5'));
            ctrl(&mut a, 'p');
            a.input(Event::Paste(">target".into()));
            key(&mut a, Enter);
        }
    }
}
