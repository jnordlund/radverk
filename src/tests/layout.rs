use super::*;
use crate::{
    layout::{Split, Splits},
    restore::Workspace,
};

#[test]
fn maximize_tracks_focus_and_exposes_only_the_visible_panel() {
    for mut app in [App::new(), query_fixture("PROD")] {
        app.focus(0);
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
                assert_eq!(app.focus, i);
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
                    click(&mut app, Focus(i + 1))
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
    assert_eq!(app.focus, 3);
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
    app.focus(1);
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
    original.focus(4);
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
    assert!(app.maximized && app.focus == 4 && !app.busy());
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
    assert!(!app.maximized && app.focus == 0);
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
