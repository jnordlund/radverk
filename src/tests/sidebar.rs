use super::*;
use crate::{sidebar::Command as C, workspace::Source};
use radverk::db::{
    Kind, Object,
    schema::{Catalog, Relation},
};

fn fixture() -> App {
    let mut a = query_fixture("DEV");
    let mut p = a.sources[0].profile.clone();
    p.name = "Other".into();
    p.database = "Elsewhere".into();
    p.id = uuid::Uuid::new_v4().to_string();
    p.environment = Environment::Prod;
    a.sources.push(Source::new(p));
    for s in &mut a.sources {
        s.login = |_| panic!("navigation must not connect");
    }
    a
}
fn object_app() -> App {
    let mut a = fixture();
    a.focus(Pane::Objects);
    a.sources[0].install(Catalog {
        objects: ["a", "b"]
            .map(|schema| Object {
                schema: schema.into(),
                name: "Order]".into(),
                columns: vec![
                    ("id".into(), "int PK NOT NULL".into()),
                    ("label".into(), "nvarchar(20) NULL".into()),
                ],
                kind: Kind::Table,
            })
            .into(),
        relations: vec![Relation {
            parent: 0,
            referenced: 1,
            protected: false,
            columns: vec![
                ("tenant".into(), "pk".into()),
                ("link]".into(), "id".into()),
            ],
        }],
        omitted_identifiers: false,
        descriptions: Default::default(),
    });
    a.table = a.sources[0].reveal(0).unwrap();
    a
}
fn choose(a: &mut App, cmd: C) {
    key(a, Char('M'));
    let Some(Dialog::Palette(p)) = &a.dialog else {
        panic!()
    };
    let i = p
        .entries
        .iter()
        .position(|e| e.action == Sidebar(cmd))
        .unwrap();
    a.act(PickCommand(i));
}
#[cfg(target_os = "linux")]
#[test]
fn session_password_retry_is_visible_and_uses_the_selected_connection() {
    let mut a = fixture();
    a.prompt_passwords = true;
    a.act(SelectTarget(1));
    for (width, height) in [(80, 24), (120, 34)] {
        let screen = paint(&mut a, width, height);
        assert!(screen.contains("u Session password"), "{screen}");
        click(&mut a, SessionPassword);
        assert!(matches!(a.dialog, Some(Dialog::Password(ref p)) if p.target == 1));
        key(&mut a, Esc);
        key(&mut a, Char('M'));
        let screen = paint(&mut a, width, height);
        assert!(
            screen.contains("Re-enter session password") && screen.contains("Change password"),
            "{screen}"
        );
        let Some(Dialog::Palette(menu)) = &a.dialog else {
            panic!()
        };
        let i = menu
            .entries
            .iter()
            .position(|e| e.action == SessionPassword)
            .unwrap();
        click(&mut a, PickCommand(i));
        assert!(matches!(a.dialog, Some(Dialog::Password(ref p)) if p.target == 1));
        key(&mut a, Esc);
        key(&mut a, Char('u'));
        assert!(matches!(a.dialog, Some(Dialog::Password(ref p)) if p.target == 1));
        key(&mut a, Esc);
        assert_eq!((a.target, a.tab().target), (1, 0));
    }
    a.sources[1].profile.kerberos = true;
    assert!(!paint(&mut a, 80, 24).contains("Session password"));
    key(&mut a, Char('M'));
    let Some(Dialog::Palette(menu)) = &a.dialog else {
        panic!()
    };
    assert!(!menu.entries.iter().any(|e| e.action == SessionPassword));
}

#[test]
fn profile_actions_are_shared_without_moving_the_run_target() {
    let mut a = fixture();
    let tmp = tempfile::tempdir().unwrap();
    a.library_root = Ok(tmp.path().into());
    a.act(SelectTarget(1));
    let view = paint(&mut a, 100, 30);
    assert!(view.contains("PROD") && view.contains("Disconnected"));
    let row = find(&a, SelectTarget(1));
    mouse(
        &mut a,
        Mouse::Down(crossterm::event::MouseButton::Right),
        row.x,
        row.y,
    );
    let Some(Dialog::Palette(p)) = &a.dialog else {
        panic!()
    };
    for cmd in [
        New,
        Sidebar(C::BrowseDatabases),
        Sidebar(C::Test),
        Sidebar(C::EditProfile),
        Sidebar(C::Star),
    ] {
        assert!(p.entries.iter().any(|e| e.action == cmd));
    }
    key(&mut a, Esc);
    key(&mut a, F(3));
    settle(&mut a);
    let id = a.sources[1].profile.id.clone();
    assert!(a.connections.stars.contains(&id));
    a.connections.stars.clear();
    a.load_profile_stars();
    assert!(paint(&mut a, 100, 30).contains("★ Other"));
    assert_eq!(a.tab().target, 0);
    let mut settings = radverk::storage::Profiles::default();
    settings.profiles.push(a.sources[1].profile.clone());
    a.dialog = Some(Dialog::Profiles(Box::new(crate::profiles::Panel::welcome(
        settings,
    ))));
    assert!(paint(&mut a, 80, 24).contains('★'));
    key(&mut a, F(3));
    settle(&mut a);
    assert!(!a.connections.stars.contains(&id));
    assert!(a.tabs.iter().all(|t| t.query.session.is_none()));
}

#[test]
fn join_uses_the_selected_schema_and_every_escaped_key_without_execution() {
    let mut a = object_app();
    key(&mut a, F(4));
    let page = paint(&mut a, 80, 24);
    assert!(page.contains("[a].[Order]]]") && page.contains("nvarchar(20) NULL"));
    key(&mut a, Esc);
    key(&mut a, Char('l'));
    key(&mut a, Enter);
    assert_eq!(a.sources[0].object(a.table).unwrap().schema, "b");
    choose(&mut a, C::Join);
    assert!(paint(&mut a, 80, 24).contains("Generate JOIN"));
    click(&mut a, Confirm);
    assert_eq!(
        a.tab().editor.text(),
        "SELECT a.*, b.*\nFROM [b].[Order]]] AS [a]\nJOIN [a].[Order]]] AS [b] ON [a].[pk] = [b].[tenant] AND [a].[id] = [b].[link]]];"
    );
    assert!(a.tab().editor.dirty() && !a.busy() && a.tab().last_sql.is_empty());
    assert_eq!(a.tab().target, 0);
    assert!(a.tabs[0].editor.text().is_empty());
}

#[test]
fn stale_catalog_or_foreign_target_cannot_insert_a_name_or_generate_a_join() {
    let mut a = object_app();
    a.active().target = 1;
    choose(&mut a, C::InsertName);
    assert!(a.tab().editor.text().is_empty() && a.notice.contains("same connection"));
    key(&mut a, Char('j'));
    a.sources[0].install(Default::default());
    key(&mut a, Enter);
    assert!(a.notice.contains("Catalog changed") && a.tabs.len() == 1 && !a.busy());
}

#[test]
fn rename_pin_reorder_and_search_keep_dirty_tabs_bound_to_their_own_targets() {
    let mut a = fixture();
    a.active().editor.insert("SELECT 1;");
    let dev = a.tab().id;
    a.act(SelectTarget(1));
    a.act(New);
    a.active().editor.insert("SELECT 2;");
    let prod = a.tab().id;
    a.focus(Pane::Queries);
    key(&mut a, Char('r'));
    a.input(Event::Paste("Orders".into()));
    key(&mut a, Enter);
    key(&mut a, Char('p'));
    assert_eq!(a.current, 0);
    assert!(a.tab().pinned && a.tab().id == prod && a.tab_label(0) == "Orders");
    a.input(Event::Key(KeyEvent::new(Down, Mods::SHIFT)));
    assert_eq!(a.current, 0);
    key(&mut a, Char('p'));
    a.input(Event::Key(KeyEvent::new(Down, Mods::SHIFT)));
    assert_eq!(a.current, 1);
    paint(&mut a, 120, 34);
    let r = find(&a, Switch(0));
    let to = find(&a, Switch(1));
    mouse(&mut a, Mouse::Down(L), r.x, r.y);
    mouse(&mut a, Mouse::Drag(L), to.x, to.y);
    mouse(&mut a, Mouse::Up(L), to.x, to.y);
    assert_eq!(a.current, 0);
    assert_eq!((a.tab().id, a.tabs[1].id), (prod, dev));
    assert_eq!((a.tab().target, a.tabs[1].target), (1, 0));
    assert!(a.tabs.iter().all(|t| t.editor.dirty()));
    assert_eq!(a.tab().editor.text(), "SELECT 2;");
    assert_eq!(a.tabs[1].editor.text(), "SELECT 1;");
    choose(&mut a, C::CloseOthers);
    assert!(matches!(a.dialog, Some(Dialog::Discard(false))));
    assert!(paint(&mut a, 80, 24).contains("Discard unsaved SQL?"));
    key(&mut a, Esc);
    assert_eq!(a.tabs.len(), 2);
    key(&mut a, Char('/'));
    a.input(Event::Paste("radverk_test".into()));
    settle(&mut a);
    key(&mut a, Enter);
    assert_eq!(a.tab().id, dev);
    key(&mut a, Char('/'));
    a.input(Event::Paste("Orders Elsewhere".into()));
    settle(&mut a);
    key(&mut a, Enter);
    assert_eq!(a.tab().id, prod);
}
#[test]
fn tab_menu_works_on_browsed_row_without_retargeting_an_open_transaction() {
    let mut a = fixture();
    a.active().editor.insert("SELECT 7;");
    a.active().query.transaction = true;
    a.act(SelectTarget(1));
    a.act(New);
    a.focus(Pane::Queries);
    key(&mut a, Up);
    choose(&mut a, C::Duplicate);
    assert_eq!(a.tabs.len(), 3);
    assert_eq!(a.tab().target, 0);
    assert_eq!(a.tab().editor.text(), "SELECT 7;");
    assert!(a.tabs[0].query.transaction && !a.tab().query.transaction);
    a.focus(Pane::Queries);
    choose(&mut a, C::Retarget);
    key(&mut a, Down);
    key(&mut a, Enter);
    let page = paint(&mut a, 80, 24);
    assert!(page.contains("Review connection") && page.contains("Elsewhere"));
    assert_eq!(a.tabs.len(), 3);
    key(&mut a, Enter);
    assert_eq!(a.tab().target, 1);
    assert!(a.tab().editor.dirty() && a.tab().query.session.is_none());
    assert!(a.tabs[0].query.transaction);
}

#[test]
fn close_others_reviews_only_unpinned_tabs_and_checks_again_after_a_late_edit() {
    let mut a = App::new();
    a.focus(Pane::Queries);
    key(&mut a, Char('p'));
    let pinned = a.tab().id;
    let count = a.tabs.len();
    key(&mut a, Down);
    let kept = a.tabs[a.tab_cursor].id;
    choose(&mut a, C::CloseOthers);
    assert!(paint(&mut a, 80, 24).contains("Close these unpinned tabs?"));
    a.tabs[2].editor.insert("-- late edit");
    click(&mut a, Confirm);
    assert!(a.notice.contains("changed") && a.tabs.len() == count);
    a.tabs[2].editor = crate::editor::Editor::new("SELECT 1;");
    a.tabs[2].query.transaction = true;
    choose(&mut a, C::CloseOthers);
    assert!(paint(&mut a, 80, 24).contains("Open transaction"));
    key(&mut a, Char('y'));
    assert!(matches!(a.dialog, Some(Dialog::Discard(false))) && a.tabs.len() == count);
    key(&mut a, Esc);
    a.tabs[2].query.transaction = false;
    choose(&mut a, C::CloseOthers);
    key(&mut a, Enter);
    assert_eq!(a.tabs.len(), 2);
    assert_eq!((a.tabs[0].id, a.tab().id), (pinned, kept));
}

#[test]
fn object_menu_uses_local_favorites_and_prepares_an_unshared_question() {
    let mut a = object_app();
    let tmp = tempfile::tempdir().unwrap();
    a.library_root = Ok(tmp.path().into());
    choose(&mut a, C::FavoriteObject);
    settle(&mut a);
    assert!(paint(&mut a, 100, 30).contains("Favorite added."));
    assert!(tmp.path().join("favorites.json").is_file());
    key(&mut a, Esc);
    choose(&mut a, C::AskAgent);
    let question = a.tab().editor.selected().unwrap();
    assert!(question.starts_with("-- Explain") && question.contains("[a].[Order]]]"));
    assert!(!a.agents.active() && a.tab().last_sql.is_empty() && !a.busy());
}

#[test]
fn comparison_and_save_to_library_use_the_browsed_document() {
    let mut a = fixture();
    let tmp = tempfile::tempdir().unwrap();
    a.library_root = Ok(tmp.path().into());
    a.active().editor.insert("SELECT 12;");
    a.act(New);
    a.active().editor.insert("SELECT 34;");
    a.focus(Pane::Queries);
    key(&mut a, Up);
    choose(&mut a, C::CompareSql);
    key(&mut a, Enter);
    let text = paint(&mut a, 80, 24);
    assert!(text.contains("- 1  SELECT 12;") && text.contains("+ 1  SELECT 34;"));
    key(&mut a, Esc);
    assert_eq!(a.current, 1);
    choose(&mut a, C::SaveLibrary);
    settle(&mut a);
    a.input(Event::Paste("Example".into()));
    key(&mut a, Enter);
    settle(&mut a);
    assert_eq!(
        std::fs::read_to_string(tmp.path().join("queries/Example.sql")).unwrap(),
        "SELECT 12;"
    );
    assert!(
        a.tabs
            .iter()
            .all(|tab| tab.editor.dirty() && tab.query.session.is_none())
    );
}

#[test]
fn connection_menu_and_keys_agree_in_every_schema_state() {
    use crate::workspace::{SchemaCheck::*, start_schema};
    with_temporary_config(|dir| {
        for (state, symbol) in [
            (Disconnected, '○'),
            (Connecting, '◌'),
            (Connected, '✓'),
            (Error, '!'),
        ] {
            for (shortcut, action) in [
                (Char('n'), New),
                (Char('d'), Sidebar(C::BrowseDatabases)),
                (Char('t'), Sidebar(C::Test)),
                (Char('e'), Sidebar(C::EditProfile)),
                (F(3), Sidebar(C::Star)),
            ] {
                for pointer in [false, true] {
                    let mut a = fixture();
                    a.library_root = Ok(dir.to_owned());
                    a.prompt_passwords = true;
                    a.sources[1].profile.name = "warehouse".into();
                    #[cfg(target_os = "macos")]
                    {
                        a.sources[1].profile.session_only = true;
                    }
                    let profile = a.sources[1].profile.clone();
                    assert!(profile.session_password());
                    radverk::storage::Profiles {
                        profiles: vec![profile.clone()],
                        ..Default::default()
                    }
                    .save()
                    .unwrap();
                    a.active().editor.insert("SELECT Original");
                    a.act(Focus(Pane::Connections));
                    if !matches!(state, Disconnected) {
                        a.sources[1].job = Some(start_schema(move |_, _| {
                            if matches!(state, Error) {
                                Err("Fixture denied".into())
                            } else {
                                Ok(Default::default())
                            }
                        }));
                        if !matches!(state, Connecting) {
                            settle(&mut a);
                        }
                    }
                    paint(&mut a, 100, 30);
                    key(&mut a, Down);
                    let view = paint(&mut a, 100, 30);
                    let row = find(&a, SelectTarget(1));
                    let line = view
                        .chars()
                        .skip(100 * usize::from(row.y))
                        .take(usize::from(a.panels[0].width))
                        .collect::<String>();
                    assert!(
                        line.contains("PROD") && line.contains(symbol) && !line.contains('●'),
                        "{line}"
                    );
                    assert!(view.contains(state.label()), "{view}");
                    assert_eq!((a.target, a.tab().target), (1, 0));
                    if pointer {
                        key(&mut a, Up);
                        paint(&mut a, 100, 30);
                        mouse(
                            &mut a,
                            Mouse::Down(crossterm::event::MouseButton::Right),
                            row.x,
                            row.y,
                        );
                        paint(&mut a, 100, 30);
                        let Some(Dialog::Palette(menu)) = &a.dialog else {
                            panic!()
                        };
                        let i = menu
                            .entries
                            .iter()
                            .position(|e| e.action == action)
                            .unwrap();
                        click(&mut a, PickCommand(i));
                    } else {
                        key(&mut a, shortcut);
                    }
                    settle(&mut a);
                    match action {
                        New => assert!(
                            a.tabs.len() == 2
                                && a.tab().target == 1
                                && a.tab().editor.text().is_empty()
                        ),
                        Sidebar(C::BrowseDatabases) => {
                            assert!(matches!(a.dialog,Some(Dialog::Password(ref p)) if p.target==1))
                        }
                        Sidebar(C::EditProfile | C::Test) => {
                            let Some(Dialog::Profiles(p)) = &a.dialog else {
                                panic!()
                            };
                            let f = p.form.as_ref().unwrap();
                            assert!(f.original.as_ref() == Some(&profile));
                            assert_eq!(f.field == crate::profiles::PASSWORD, shortcut == Char('t'));
                        }
                        Sidebar(C::Star) => assert!(a.connections.stars.contains(&profile.id)),
                        _ => unreachable!(),
                    }
                    assert_eq!(a.tabs[0].target, 0);
                    assert_eq!(a.tabs[0].editor.text(), "SELECT Original");
                    assert!(
                        a.history.is_empty() && a.tabs.iter().all(|t| t.query.session.is_none())
                    );
                }
            }
        }
    });
}
