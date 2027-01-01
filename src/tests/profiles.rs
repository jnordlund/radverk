use super::*;
use crate::profiles::{Command as C, HOST, PASSWORD, Panel, TRUST};

fn manager(app: &mut App) {
    let mut panel = Panel::default();
    panel.profiles = app.sources.iter().map(|s| s.profile.clone()).collect();
    panel.loaded = true;
    app.dialog = Some(Dialog::Profiles(Box::new(panel)));
}

fn panel(app: &App) -> &Panel {
    let Some(Dialog::Profiles(p)) = &app.dialog else {
        panic!("Expected profile manager")
    };
    p
}

#[test]
fn masked_import_and_review_cannot_change_the_editor_or_approve_pasted_input() {
    let mut app = query_fixture("PROD");
    app.active().editor.insert("SELECT 710;");
    ctrl(&mut app, 'a');
    manager(&mut app);
    paint(&mut app, 80, 24);
    click(&mut app, ProfileCommand(C::Add));
    let input = "Server=localhost,1444;Database=Lab;UID=probe;Password='secret;710';TrustServerCertificate=True";
    app.input(Event::Paste(input.into()));
    let s = paint(&mut app, 80, 24);
    assert!(s.contains("Use Import") && !s.contains("secret;710"));
    app.input(Event::Paste("new710".into()));
    key(&mut app, F(8));
    app.input(Event::Paste(input.into()));
    let s = paint(&mut app, 80, 24);
    assert!(s.contains("••••••••••") && !s.contains("secret;710"));
    assert!(s.contains("new710") && !panel(&app).busy());
    assert!(
        s.contains("localhost") && s.contains("Skip verification") && !s.contains("secret;710")
    );
    click(&mut app, ProfileCommand(C::Save));
    key(&mut app, Char('y'));
    let s = paint(&mut app, 80, 24);
    assert!(s.contains("NOT verified") && !s.contains("secret;710"));
    app.input(Event::Paste("y".into()));
    ctrl(&mut app, 'y');
    paint(&mut app, 79, 24);
    key(&mut app, Char('y'));
    paint(&mut app, 80, 24);
    assert!(panel(&app).review.is_some() && !panel(&app).busy());
    key(&mut app, Enter);
    key(&mut app, Esc);
    key(&mut app, Esc);
    assert!(app.dialog.is_none() && app.history.is_empty());
    assert_eq!(app.tab().editor.selected().as_deref(), Some("SELECT 710;"));
}

#[test]
fn paste_accepts_equals_in_names_but_keeps_connection_options_hidden() {
    use crate::profiles::{DATABASE, USER};
    let mut app = first_launch();
    key(&mut app, Enter);
    for (field, name) in [
        (USER, "fixture=reader"),
        (DATABASE, "radverk=eq"),
        (DATABASE, "lab;report=eq"),
    ] {
        app.act(ProfileCommand(C::Field(field)));
        ctrl(&mut app, 'u');
        app.input(Event::Paste(name.into()));
        assert_eq!(panel(&app).form.as_ref().unwrap().fields[field], name);
        assert!(!panel(&app).error);
        for rejected in [
            "Server=host;UID=fixture;Pwd=not-visible-262",
            "Unknown=one;Other=not-visible-262",
            " pWd =not-visible-262",
            "PASSWORD=not-visible-262",
            "prefix;Password=not-visible-262",
            "Data Source=not-visible-262",
            "User Id=not-visible-262",
        ] {
            app.input(Event::Paste(rejected.into()));
            let screen = paint(&mut app, 80, 24);
            assert!(screen.contains("Use Import") && !screen.contains("not-visible-262"));
            assert_eq!(panel(&app).form.as_ref().unwrap().fields[field], name);
        }
    }
}

#[test]
fn changed_destination_never_uses_the_saved_password_and_tls_stays_guarded() {
    let mut app = query_fixture("PROD");
    manager(&mut app);
    key(&mut app, Char('e'));
    paint(&mut app, 80, 24);
    click(&mut app, ProfileCommand(C::Field(HOST)));
    ctrl(&mut app, 'u');
    app.input(Event::Paste("example.invalid".into()));
    key(&mut app, F(3));
    assert!(panel(&app).message.contains("Enter a password") && !panel(&app).busy());
    for cmd in ['s', 't'] {
        ctrl(&mut app, cmd);
        assert!(panel(&app).message.contains("Enter a password"));
        assert!(!panel(&app).busy() && panel(&app).review.is_none());
    }
    paint(&mut app, 80, 24);
    click(&mut app, ProfileCommand(C::Advanced));
    paint(&mut app, 80, 24);
    click(&mut app, ProfileCommand(C::Field(TRUST)));
    ctrl(&mut app, 's');
    assert!(
        panel(&app)
            .message
            .contains("Enable certificate verification")
    );
    key(&mut app, Esc);
    key(&mut app, Char('a'));
    app.input(Event::Paste("5".into()));
    assert_eq!(app.focus, Pane::Editor);
    ctrl(&mut app, 's');
    assert!(panel(&app).error && panel(&app).review.is_none());
}

#[test]
fn named_instance_is_visible_in_the_form_and_review_and_cannot_have_a_port() {
    use crate::profiles::{DATABASE, NAME, PORT, USER};
    let mut app = query_fixture("DEV");
    manager(&mut app);
    app.act(ProfileCommand(C::Add));
    for (field, value) in [
        (NAME, "Test"),
        (HOST, r"db\REPORTS"),
        (DATABASE, "Sample"),
        (USER, "reader"),
        (PASSWORD, "synthetic-secret"),
        (PORT, "1433"),
    ] {
        app.act(ProfileCommand(C::Field(field)));
        app.input(Event::Paste(value.into()));
    }
    ctrl(&mut app, 's');
    assert!(panel(&app).message.contains("Clear Port"));
    ctrl(&mut app, 'u');
    app.act(ProfileCommand(C::Field(HOST)));
    assert!(paint(&mut app, 80, 24).contains("SQL Browser"));
    ctrl(&mut app, 's');
    assert!(paint(&mut app, 80, 24).contains(r"db\REPORTS / Sample"));
    let p = panel(&app)
        .review
        .as_ref()
        .unwrap()
        .next
        .as_ref()
        .unwrap()
        .clone();
    app.sources[0].profile = p;
    app.dialog = None;
    assert!(paint(&mut app, 80, 24).contains(r"DEV / Sample · db\REPORTS"));
    manager(&mut app);
    assert!(paint(&mut app, 80, 24).contains(r"db\REPORTS / Sample"));
    key(&mut app, Char('e'));
    let f = panel(&app).form.as_ref().unwrap();
    assert_eq!(f.fields[HOST], r"db\REPORTS");
    assert!(f.fields[PORT].is_empty());
}

#[test]
fn removal_checks_all_tabs_and_databases_for_open_transactions() {
    let mut app = query_fixture("DEV");
    let old = app.sources[0].profile.clone();
    manager(&mut app);
    let alt = app.database_target(&old.id, "other").unwrap();
    app.tabs.push(app.blank(alt, "other", "SELECT 1;"));
    app.tabs[1].query.transaction = true;
    key(&mut app, Delete);
    assert!(paint(&mut app, 80, 24).contains("y  Remove"));
    app.input(Event::Resize(100, 34));
    key(&mut app, Char('y'));
    assert!(panel(&app).review.is_some() && !app.busy());
    assert!(paint(&mut app, 100, 34).contains("y  Remove"));
    key(&mut app, Char('y'));
    assert!(panel(&app).message.contains("open transactions"));
    assert!(!app.busy() && !app.sources[0].retired);
    assert!(app.tabs[1].query.transaction);
}

#[test]
fn metadata_keeps_all_targets_and_replacement_never_retargets_old_tabs() {
    let mut app = query_fixture("DEV");
    let old = app.sources[0].profile.clone();
    let alt = app.database_target(&old.id, "other").unwrap();
    app.active().editor.insert("SELECT 710;");
    app.tabs.push(app.blank(alt, "other", "SELECT 1;"));
    let mut renamed = old.clone();
    renamed.name = "renamed".into();
    app.update_sources(Some(&old), Some(&renamed));
    assert_eq!(app.sources[alt].profile.database, "other");
    assert_eq!(app.sources[alt].profile.name, "renamed");
    assert!(!app.tab().query.lost);
    let mut next = renamed.clone();
    next.id = uuid::Uuid::new_v4().to_string();
    next.environment = Environment::Prod;
    app.update_sources(Some(&renamed), Some(&next));
    assert_eq!(app.target, 2);
    assert_eq!(app.tab().target, 0);
    assert_eq!(app.tab().editor.text(), "SELECT 710;");
    assert!(app.tabs.iter().all(|t| t.query.lost));
    key(&mut app, F(5));
    assert!(app.dialog.is_none() && !app.busy());
    app.act(New);
    assert_eq!(app.tab().target, 2);
    app.act(Browse(-1));
    assert_eq!(app.target, 2);
    app.update_sources(Some(&next), None);
    assert!(paint(&mut app, 120, 34).contains("p Profiles"));
    assert!(app.live());
}

#[cfg(target_os = "linux")]
#[test]
fn session_sign_in_masks_input_and_never_approves_a_query() {
    use radverk::storage::vault;
    let mut app = query_fixture("PROD");
    app.prompt_passwords = true;
    let profile = app.sources[0].profile.clone();
    app.active().editor.insert("SELECT 710;");
    app.act(Run);
    assert!(matches!(app.dialog, Some(Dialog::Password(_))));
    app.input(Event::Paste("never\nsubmit".into()));
    assert!(paint(&mut app, 80, 24).contains("single line"));
    key(&mut app, Enter);
    assert!(paint(&mut app, 80, 24).contains("Enter a password"));
    app.input(Event::Paste("cancel-me".into()));
    key(&mut app, Esc);
    assert!(app.dialog.is_none() && profile.password().is_err());

    app.act(Run);
    app.input(Event::Paste("clear-me".into()));
    ctrl(&mut app, 'u');
    app.input(Event::Paste("Å;secret=710".into()));
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("••••••••") && !screen.contains("secret"));
    assert!(screen.contains("radverk_probe") && screen.contains("127.0.0.1"));
    key(&mut app, Enter);
    assert!(profile.password().is_ok_and(|s| *s == "Å;secret=710"));
    assert_eq!(app.tab().editor.text(), "SELECT 710;");
    assert!(app.history.is_empty() && app.dialog.is_none() && !app.busy());
    app.act(Run);
    assert!(matches!(app.dialog, Some(Dialog::Approve(_))));
    key(&mut app, Esc);
    assert!(app.tab().query.session.is_none());
    vault::remove(&profile.account()).unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn session_sign_in_refreshes_only_the_selected_profile() {
    use radverk::storage::{Secret, vault};
    let mut app = query_fixture("DEV");
    app.prompt_passwords = true;
    let first = app.sources[0].profile.clone();
    vault::set(&first.account(), &Secret::new("first".into())).unwrap();
    let mut second = query_fixture("LOCAL").sources.remove(0);
    second.login = |p| {
        if p.password().is_ok_and(|s| *s == "second") {
            Err("Got second password".into())
        } else {
            Err("Wrong password".into())
        }
    };
    let other = second.profile.clone();
    app.sources.push(second);
    app.act(Target(1));
    assert!(paint(&mut app, 80, 24).contains("NOT verified"));
    assert!(!app.busy());
    app.input(Event::Paste("second".into()));
    key(&mut app, Enter);
    settle(&mut app);
    assert_eq!(app.sources[1].status, "Got second password");
    assert!(first.password().is_ok_and(|s| *s == "first"));
    let alt = app.database_target(&other.id, "alternate").unwrap();
    app.act(Target(alt));
    assert!(app.dialog.is_none());
    settle(&mut app);
    assert_eq!(app.sources[alt].status, "Got second password");
    app.act(Focus(Pane::Connections));
    key(&mut app, Char('u'));
    app.input(Event::Paste("changed".into()));
    key(&mut app, Enter);
    settle(&mut app);
    assert!(other.password().is_ok_and(|s| *s == "changed"));
    assert!(first.password().is_ok_and(|s| *s == "first"));
    vault::remove(&first.account()).unwrap();
    vault::remove(&other.account()).unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn testing_a_profile_without_a_session_password_focuses_the_hidden_field() {
    let mut app = query_fixture("DEV");
    manager(&mut app);
    key(&mut app, Char('t'));
    assert_eq!(panel(&app).form.as_ref().unwrap().field, PASSWORD);
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("Ctrl+T to test") && !screen.contains("Keychain"));
    assert!(!app.busy());
}

#[cfg(target_os = "linux")]
#[test]
fn secret_service_requires_explicit_selection_and_a_new_password() {
    use crate::profiles::STORAGE;
    let mut app = query_fixture("DEV");
    manager(&mut app);
    key(&mut app, Char('e'));
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("Session only"));
    click(&mut app, ProfileCommand(C::Field(STORAGE)));
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("Secret Service") && screen.contains("desktop keyring"));
    key(&mut app, Left);
    assert!(paint(&mut app, 80, 24).contains("◀  Session only  ▶"));
    key(&mut app, Right);
    assert!(paint(&mut app, 80, 24).contains("◀  Secret Service  ▶"));
    ctrl(&mut app, 's');
    assert!(panel(&app).message.contains("Enter a password"));
    click(&mut app, ProfileCommand(C::Field(PASSWORD)));
    app.input(Event::Paste("never-render-this".into()));
    ctrl(&mut app, 's');
    let review = panel(&app).review.as_ref().unwrap();
    let next = review.next.as_ref().unwrap();
    assert!(next.secret_service);
    assert_ne!(next.id, app.sources[0].profile.id);
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("Secret Service") && !screen.contains("never-render-this"));
    key(&mut app, Esc);
    assert!(!app.sources[0].profile.secret_service);
}

#[cfg(target_os = "linux")]
#[test]
fn stored_profiles_skip_the_session_prompt_but_allow_temporary_overrides() {
    let mut app = query_fixture("DEV");
    app.prompt_passwords = true;
    app.sources[0].profile.secret_service = true;
    app.sources[0].login = |_| Err("Synthetic connection".into());
    app.act(Refresh);
    settle(&mut app);
    assert!(app.dialog.is_none());
    assert_eq!(app.sources[0].status, "Synthetic connection");
    app.act(SessionPassword);
    assert!(matches!(app.dialog, Some(Dialog::Password(_))));
    key(&mut app, Esc);
    manager(&mut app);
    key(&mut app, Char('e'));
    assert!(paint(&mut app, 80, 24).contains("Secret Service"));
    ctrl(&mut app, 's');
    let review = panel(&app).review.as_ref().unwrap();
    assert!(review.next.as_ref().unwrap() == &app.sources[0].profile);
}

#[test]
fn groups_keep_targets_stable_and_never_connect_on_navigation() {
    use crate::connections::Row::*;
    let mut app = query_fixture("PROD");
    app.sources[0].profile.group = "Team/Orders".into();
    let mut local = query_fixture("LOCAL").sources.remove(0);
    local.profile.name = "local".into();
    app.sources.push(local);
    app.focus(Pane::Connections);
    let (rows, pos) = app.connection_rows();
    assert!(rows == [Source(1), Group("Team"), Group("Team/Orders"), Source(0)]);
    assert_eq!(pos, 3);
    key(&mut app, Left);
    key(&mut app, Enter);
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("▸ Orders") && screen.contains("g Edit group"));
    key(&mut app, Char('r'));
    key(&mut app, Char('d'));
    assert!(app.databases.is_none() && !app.busy());
    click(&mut app, ToggleGroup(Some(1)));
    assert!(app.connection_rows().0 == [Source(1), Group("Team")]);
    assert_eq!(app.target, 0);
    key(&mut app, Right);
    key(&mut app, Right);
    assert_eq!(app.connections.group.as_deref(), Some("Team/Orders"));
    key(&mut app, Right);
    key(&mut app, Down);
    assert_eq!(app.target, 0);
    key(&mut app, Up);
    key(&mut app, Up);
    key(&mut app, Up);
    assert_eq!(app.target, 1);
    assert_eq!(app.tab().target, 0);
    assert!(app.connections.group.is_none() && !app.busy() && app.dialog.is_none());
    key(&mut app, End);
    assert_eq!(app.target, 0);
    key(&mut app, PageUp);
    assert_eq!(app.target, 1);
    key(&mut app, PageDown);
    assert_eq!(app.target, 0);
    key(&mut app, Home);
    assert_eq!(app.target, 1);
    assert!(!app.busy());
}

#[test]
fn rename_preserves_descendants_colors_logins_and_sibling_prefixes() {
    use crate::connections::{Connections, Edit};
    use radverk::storage::ProfileColor;
    let mut profiles = vec![];
    for path in ["A", "A/B", "A/B/C", "AB", ""] {
        let mut p = query_fixture("PROD").sources.remove(0).profile;
        p.group = path.into();
        profiles.push(p);
    }
    let red = ProfileColor(200, 20, 20);
    let blue = ProfileColor(0, 10, 200);
    let green = ProfileColor(20, 200, 30);
    profiles[2].color = Some(green);
    let original = profiles.clone();
    let mut tree = Connections::default();
    tree.colors.insert("A/B".into(), blue);
    let mut edit = Edit {
        from: "A".into(),
        to: String::new(),
        color: Some(red),
    };
    for invalid in ["", "A/B/C", "AB", "Team//Orders", "/Team", "Team/ "] {
        edit.to = invalid.into();
        assert!(edit.apply(&mut profiles, &mut tree.colors).is_err());
        assert!(profiles == original);
    }
    edit.to = "Group/New".into();
    edit.apply(&mut profiles, &mut tree.colors).unwrap();
    assert_eq!(profiles[2].group, "Group/New/B/C");
    assert_eq!(profiles[3].group, "AB");
    assert!(profiles[4].group.is_empty());
    assert!(tree.marker(&profiles[0]) == Some(red));
    assert!(tree.marker(&profiles[1]) == Some(blue));
    assert!(tree.marker(&profiles[2]) == Some(green));
    assert!(tree.marker(&profiles[3]).is_none());
    assert!(!tree.colors.contains_key("A/B"));
    for (p, old) in profiles.iter().zip(original) {
        assert_eq!(p.account(), old.account());
        assert!(p.same_connection(&old));
    }
}

#[test]
fn folded_groups_and_database_tabs_survive_workspace_restart() {
    use crate::restore::Workspace;
    let mut app = query_fixture("PROD");
    app.sources[0].profile.group = "Team/Data".into();
    let p = app.sources[0].profile.clone();
    let alt = app.database_target(&p.id, "Reporting").unwrap();
    app.tabs.push(app.blank(alt, "readonly", ""));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    Workspace::load(path.clone(), &mut app).unwrap();
    app.focus(Pane::Connections);
    key(&mut app, Left);
    key(&mut app, Left);
    app.workspace.as_ref().unwrap().save(&app).unwrap();
    let mut next = query_fixture("PROD");
    next.sources[0].profile = p;
    assert!(Workspace::load(path, &mut next).unwrap());
    assert!(paint(&mut next, 80, 24).contains("▸ Data"));
    key(&mut next, Enter);
    assert!(paint(&mut next, 80, 24).contains("▾ Data"));
    assert!(!next.busy());
    assert_eq!(next.tabs.len(), 2);
    assert_eq!(
        next.sources[next.tabs[1].target].profile.database,
        "Reporting"
    );
}

#[test]
#[ignore = "Rex replay with isolated synthetic profiles"]
fn interactive_groups() {
    use radverk::storage::Profiles;
    let dir = std::env::var_os("RADVERK_CONFIG_DIR").unwrap();
    let path = std::path::Path::new(&dir).join("groups.json");
    let settings = Profiles::load().unwrap();
    let target = settings.find("orders").unwrap();
    let mut app = query_fixture("PROD");
    app.sources = settings
        .profiles
        .into_iter()
        .map(crate::workspace::Source::new)
        .collect();
    for s in &mut app.sources {
        s.login = |_| Err("Unexpected connection".into());
    }
    app.connections.colors = settings.group_colors;
    app.select_target(target);
    app.tabs = vec![app.blank(target, "untitled", "")];
    app.focus(Pane::Connections);
    crate::restore::Workspace::load(path, &mut app).unwrap();
    let id = app.sources[app.tab().target].profile.id.clone();
    let account = app.sources[app.tab().target].profile.account();
    crate::run_ui(app).unwrap();
    let saved = Profiles::load().unwrap();
    let updated = &saved.profiles[saved.find("orders").unwrap()];
    assert_eq!(updated.group, "North/Live");
    assert!(
        saved.group_colors.get("North") == Some(&radverk::storage::ProfileColor(0x18, 0xbf, 0xaa))
    );
    let archive = &saved.profiles[saved.find("archive").unwrap()];
    assert_eq!(archive.group, "North/Archive");
    assert!(archive.color == Some(radverk::storage::ProfileColor(0xa7, 0x8b, 0xfa)));
    assert_eq!(id, updated.id);
    assert_eq!(account, updated.account());
}

#[test]
fn switching_authentication_keeps_separate_login_drafts_and_sql_storage() {
    use crate::profiles::{AUTH, STORAGE, USER};
    let mut app = first_launch();
    key(&mut app, Enter);
    app.act(ProfileCommand(C::Field(USER)));
    app.input(Event::Paste("fixture=reader".into()));
    app.act(ProfileCommand(C::Field(STORAGE)));
    let storage = panel(&app).form.as_ref().unwrap().fields[STORAGE].clone();
    app.act(ProfileCommand(C::Field(PASSWORD)));
    app.input(Event::Paste("synthetic-secret".into()));
    click_choice(&mut app, 80, 24, "Authentication", '▶');
    let f = panel(&app).form.as_ref().unwrap();
    assert!(f.entra() && f.secret.is_empty() && f.fields[USER].is_empty());
    app.act(ProfileCommand(C::Field(USER)));
    app.input(Event::Paste("dev@example.test".into()));
    app.act(ProfileCommand(C::Cycle(AUTH, -1)));
    for backwards in [false, true] {
        let f = panel(&app).form.as_ref().unwrap();
        assert_eq!(f.fields[USER], "fixture=reader");
        assert_eq!(f.fields[STORAGE], storage);
        assert!(f.secret.is_empty());
        let arrow = if backwards { Left } else { Right };
        for _ in 0..3 {
            key(&mut app, arrow);
            let f = panel(&app).form.as_ref().unwrap();
            if f.entra() {
                assert_eq!(f.fields[USER], "dev@example.test");
            } else {
                assert!(f.kerberos() && !f.order().contains(&USER));
            }
        }
        key(&mut app, arrow);
    }
}

#[test]
fn switching_authentication_removes_the_sql_password_from_the_review() {
    use crate::profiles::{AUTH, DATABASE, NAME, TENANT, USER};
    let mut app = query_fixture("DEV");
    manager(&mut app);
    app.act(ProfileCommand(C::Add));
    app.act(ProfileCommand(C::Field(PASSWORD)));
    app.input(Event::Paste("synthetic-secret".into()));
    paint(&mut app, 80, 24);
    click(&mut app, ProfileCommand(C::Field(AUTH)));
    assert!(panel(&app).form.as_ref().unwrap().secret.is_empty());
    let screen = paint(&mut app, 80, 24);
    assert!(
        screen.contains("Entra MFA") && screen.contains("Tenant ID") && !screen.contains("••••")
    );
    key(&mut app, Char(' '));
    for (field, value) in [
        (NAME, "Test"),
        (HOST, "sample.database.windows.net"),
        (DATABASE, "Sample"),
        (USER, "dev@example.test"),
        (TENANT, "11111111-2222-4333-8444-555555555555"),
    ] {
        app.act(ProfileCommand(C::Field(field)));
        app.input(Event::Paste(value.into()));
    }
    ctrl(&mut app, 's');
    let review = paint(&mut app, 80, 24);
    assert!(
        review.contains("Azure CLI")
            && review.contains("dev@example.test")
            && review.contains("11111111-2222")
            && !review.contains("synthetic-secret")
    );
    key(&mut app, Esc);
    assert!(panel(&app).review.is_none());
}

#[test]
fn converting_to_kerberos_discards_the_sql_secret_and_rotates_the_workspace() {
    use crate::profiles::AUTH;
    let mut app = query_fixture("DEV");
    manager(&mut app);
    app.act(ProfileCommand(C::Edit));
    app.act(ProfileCommand(C::Field(PASSWORD)));
    app.input(Event::Paste("synthetic-secret".into()));
    app.act(ProfileCommand(C::Field(HOST)));
    ctrl(&mut app, 'u');
    app.input(Event::Paste("sql.example.test".into()));
    app.act(ProfileCommand(C::Field(AUTH)));
    key(&mut app, Char(' '));
    key(&mut app, Char(' '));
    let f = panel(&app).form.as_ref().unwrap();
    assert!(f.kerberos() && f.secret.is_empty() && !f.order().contains(&PASSWORD));
    ctrl(&mut app, 's');
    let review = panel(&app).review.as_ref().unwrap();
    let draft = review.next.as_ref().unwrap();
    assert!(draft.kerberos && draft.user.is_empty() && !draft.trust_server_certificate);
    assert_ne!(draft.id, app.sources[0].profile.id);
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("Remove the SQL password") && !screen.contains("synthetic-secret"));
    key(&mut app, Esc);
    assert!(app.sources[0].profile.uses_password());
}

#[test]
fn password_change_masks_validates_and_cancels_without_running_sql() {
    use radverk::db::password;
    for reason in [password::REQUIRED, password::EXPIRED] {
        let mut app = query_fixture("PROD");
        app.active().editor.insert("SELECT 710;");
        app.sources[0].job = Some(crate::workspace::start_schema(move |_, _| Err(reason)));
        settle(&mut app);
        let s = paint(&mut app, 80, 24);
        assert!(
            s.contains(reason.message())
                && s.contains("radverk_probe")
                && s.contains("Change SQL password")
        );
        click(&mut app, Confirm);
        assert!(paint(&mut app, 80, 24).contains("Enter the new password twice"));
        app.input(Event::Paste("never\nsubmit".into()));
        assert!(paint(&mut app, 80, 24).contains("single line"));
        app.input(Event::Paste("Å;secret=710".into()));
        key(&mut app, Tab);
        app.input(Event::Paste("different".into()));
        let screen = paint(&mut app, 120, 34);
        assert!(screen.contains("••••••••••••") && screen.contains("Passwords do not match"));
        assert!(!screen.contains("secret") && !screen.contains("different"));
        key(&mut app, Enter);
        assert!(paint(&mut app, 80, 24).contains("Passwords do not match"));
        click(&mut app, PasswordField(0));
        ctrl(&mut app, 'u');
        assert!(!paint(&mut app, 80, 24).contains("••••••••"));
        click(&mut app, Dismiss);
        assert!(app.dialog.is_none() && !app.busy() && app.history.is_empty());
        assert_eq!(app.tab().editor.text(), "SELECT 710;");
    }
}

#[test]
fn password_change_does_not_replace_another_dialog_or_kerberos_login() {
    for kerberos in [true, false] {
        let mut app = query_fixture("DEV");
        app.sources[0].profile.kerberos = kerberos;
        if !kerberos {
            manager(&mut app);
        }
        app.sources[0].job = Some(crate::workspace::start_schema(|_, _| {
            Err(radverk::db::password::REQUIRED)
        }));
        settle(&mut app);
        assert!(!matches!(app.dialog, Some(Dialog::ChangePassword(_))));
        assert_eq!(app.dialog.is_none(), kerberos);
    }
}

#[cfg(target_os = "linux")]
#[test]
fn password_change_rejection_keeps_the_session_and_allows_correction() {
    use radverk::storage::{Secret, vault};
    let mut app = query_fixture("DEV");
    let p = app.sources[0].profile.clone();
    let old = Secret::new("unchanged".into());
    vault::set(&p.account(), &old).unwrap();
    app.sources[0].job = Some(crate::workspace::start_schema(|_, _| {
        Err(radverk::db::password::EXPIRED)
    }));
    settle(&mut app);
    app.input(Event::Paste(old.to_string()));
    key(&mut app, Enter);
    app.input(Event::Paste(old.to_string()));
    key(&mut app, Enter);
    key(&mut app, Esc);
    settle(&mut app);
    let s = paint(&mut app, 80, 24);
    assert!(s.contains("different from your current one") && !s.contains("unchanged"));
    assert!(p.password().is_ok_and(|s| s == old));
    key(&mut app, Esc);
    assert!(app.dialog.is_none());
    vault::remove(&p.account()).unwrap();
}

#[test]
fn pin_certificate_with_mouse_and_keyboard_and_review_fingerprint() {
    use crate::profiles::{AUTH, PIN};
    let mut app = query_fixture("DEV");
    manager(&mut app);
    app.act(ProfileCommand(C::Edit));
    app.act(ProfileCommand(C::Field(HOST)));
    ctrl(&mut app, 'u');
    app.input(Event::Paste("sql.example.test".into()));
    paint(&mut app, 80, 24);
    click(&mut app, ProfileCommand(C::Advanced));
    paint(&mut app, 80, 24);
    click(&mut app, ProfileCommand(C::Field(PIN)));
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/server.pem");
    app.input(Event::Paste(path.into()));
    key(&mut app, Tab);
    assert_eq!(panel(&app).form.as_ref().unwrap().field, AUTH);
    key(&mut app, Char(' '));
    key(&mut app, Char(' '));
    key(&mut app, Char(' '));
    let form = paint(&mut app, 80, 24);
    assert!(form.contains("Pin certificate") && form.contains("server.pem"));
    ctrl(&mut app, 's');
    settle(&mut app);
    let s = paint(&mut app, 80, 24);
    assert!(s.contains("TLS · Inspect") && s.contains("Issuer"), "{s}");
    app.input(Event::Paste("00".repeat(32)));
    key(&mut app, Enter);
    assert!(paint(&mut app, 80, 24).contains("Fingerprint mismatch"));
    ctrl(&mut app, 'u');
    let expected = radverk::storage::ServerCertificate::from_file(path)
        .unwrap()
        .sha256;
    app.input(Event::Paste(expected.to_uppercase()));
    key(&mut app, Enter);
    ctrl(&mut app, 's');
    let review = panel(&app).review.as_ref().unwrap();
    let pin = review
        .next
        .as_ref()
        .unwrap()
        .server_certificate
        .as_ref()
        .unwrap();
    assert_eq!(pin.path, path);
    let prefix = pin.sha256[..12].to_owned();
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("SHA-256") && screen.contains(&prefix));
}

fn first_launch() -> App {
    let mut app = App::new();
    app.dialog = Some(Dialog::Profiles(Box::new(Panel::welcome(
        Default::default(),
    ))));
    app
}

#[test]
fn welcome_arrows_move_the_highlight_and_enter_opens_only_that_choice() {
    let mut app = first_launch();
    assert_no_modified_arrow_actions(&mut app, [Up, Down]);
    for (code, marked) in [
        (Up, "› c     Connect to SQL Server"),
        (Down, "› i     Import a connection string"),
        (Down, "› d     Try the demo"),
        (Down, "› d     Try the demo"),
        (Up, "› i     Import a connection string"),
    ] {
        key(&mut app, code);
        let screen = paint(&mut app, 80, 24);
        assert!(screen.contains(marked));
        assert_eq!(screen.matches('›').count(), 1);
        assert!(panel(&app).form.is_none() && !app.busy());
    }
    mouse(&mut app, Mouse::ScrollDown, 30, 10);
    key(&mut app, Enter);
    assert!(panel(&app).form.as_ref().unwrap().import);
    key(&mut app, Esc);
    assert!(paint(&mut app, 120, 34).contains("› i     Import"));
    key(&mut app, Down);
    key(&mut app, Enter);
    assert!(app.dialog.is_none() && !app.live() && !app.quit);
}

#[test]
fn choice_clicks_focus_and_cycle_profile_fields_in_both_directions() {
    for entry in ['c', 'i'] {
        let mut app = first_launch();
        key(&mut app, Char(entry));
        click_choice(&mut app, 80, 24, "Environment", '◀');
        assert!(paint(&mut app, 80, 24).contains("◀  LOCAL  ▶"));
        key(&mut app, Right);
        assert!(paint(&mut app, 80, 24).contains("◀  DEV  ▶"));
        click_choice(&mut app, 120, 34, "Environment", '▶');
        assert!(paint(&mut app, 120, 34).contains("◀  STAGE  ▶"));
    }

    let mut app = first_launch();
    key(&mut app, Char('c'));
    click_choice(&mut app, 80, 24, "Authentication", '◀');
    assert!(paint(&mut app, 80, 24).contains("◀  Kerberos  ▶"));
    click_choice(&mut app, 120, 34, "Authentication", '▶');
    assert!(paint(&mut app, 120, 34).contains("◀  SQL password  ▶"));
    #[cfg(target_os = "linux")]
    {
        click_choice(&mut app, 80, 24, "Password storage", '◀');
        assert!(paint(&mut app, 80, 24).contains("◀  Secret Service  ▶"));
        click_choice(&mut app, 80, 24, "Password storage", '▶');
        assert!(paint(&mut app, 80, 24).contains("◀  Session only  ▶"));
    }
}

#[test]
fn profile_arrows_cycle_options_in_both_directions_without_leaving_the_field() {
    let mut app = first_launch();
    key(&mut app, Char('i'));
    key(&mut app, Right);
    key(&mut app, Down);
    assert_no_modified_arrow_actions(&mut app, [Left, Right]);
    for (code, value) in [
        (Left, "LOCAL"),
        (Left, "PROD"),
        (Right, "LOCAL"),
        (Char(' '), "DEV"),
        (Right, "STAGE"),
    ] {
        key(&mut app, code);
        let screen = paint(&mut app, 80, 24);
        assert!(screen.contains("› Environment"));
        assert!(screen.contains(&format!("◀  {value}  ▶")));
    }
    key(&mut app, Esc);
    key(&mut app, Char('c'));
    key(&mut app, BackTab);
    key(&mut app, Left);
    assert!(paint(&mut app, 80, 24).contains("◀  Kerberos  ▶"));
    key(&mut app, Right);
    assert!(paint(&mut app, 80, 24).contains("◀  SQL password  ▶"));
    key(&mut app, F(4));
    key(&mut app, Up);
    key(&mut app, Up);
    for code in [Left, Right] {
        key(&mut app, code);
        let screen = paint(&mut app, 80, 24);
        assert!(screen.contains("› Trust certificate"));
        assert!(screen.contains("[ ] Verify server certificate"));
    }
}

#[test]
fn welcome_and_demo_support_keyboard_and_mouse_without_retargeting_edits() {
    for keyboard in [false, true] {
        let mut app = first_launch();
        let screen = paint(&mut app, 80, 24);
        assert!(screen.contains("Connect to SQL Server") && screen.contains("Try the demo"));
        assert!(!screen.contains("active.sql"));
        if keyboard {
            key(&mut app, Enter);
        } else {
            click(&mut app, ProfileCommand(C::Add));
        }
        let screen = paint(&mut app, 80, 24);
        assert!(screen.contains("Server *") && screen.contains("SQL user *"));
        assert!(screen.contains("Verify server certificate"));
        assert!(!screen.contains("Ctrl+S Review"));
        key(&mut app, BackTab);
        key(&mut app, Char(' '));
        let entra = paint(&mut app, 80, 24);
        assert!(entra.contains("Entra account *") && entra.contains("Tenant ID *"));
        assert!(!entra.contains("SQL user *"));
        key(&mut app, Char(' '));
        key(&mut app, Char(' '));
        let kerberos = paint(&mut app, 80, 24);
        assert!(kerberos.contains("Kerberos") && !kerberos.contains("Password *"));
        key(&mut app, Esc);
        paint(&mut app, 80, 24);
        if keyboard {
            key(&mut app, Char('d'));
        } else {
            click(&mut app, Dismiss);
        }
        let demo = paint(&mut app, 80, 24);
        assert!(demo.contains("SIMULATED · Samples") && demo.contains("c Connect"));
        app.act(Editor);
        key(&mut app, Char('c'));
        assert!(app.dialog.is_none() && app.tab().editor.dirty());
        key(&mut app, Esc);
        paint(&mut app, 80, 24);
        if keyboard {
            key(&mut app, Char('c'));
        } else {
            click(&mut app, Connect);
        }
        assert!(app.notice.contains("Save") && app.dialog.is_none());
        assert!(!app.live() && app.tab().editor.dirty());
    }
}

#[test]
fn first_connection_import_masks_secrets_and_requires_an_explicit_test() {
    let mut app = first_launch();
    key(&mut app, Char('i'));
    ctrl(&mut app, 's');
    assert!(panel(&app).error);
    app.input(Event::Paste("lab".into()));
    ctrl(&mut app, 's');
    assert_eq!(panel(&app).form.as_ref().unwrap().field, PASSWORD);
    app.input(Event::Paste(
        "Server=sql.example.test;Database=Sample;UID=reader;Password=secret96".into(),
    ));
    let form = paint(&mut app, 80, 24);
    assert!(form.contains("Parsed.") && !form.contains("secret96"));
    assert!(form.contains("sql.example.test") && !form.contains("secret96"));
    ctrl(&mut app, 's');
    assert!(panel(&app).message.contains("Ctrl+T"));
    assert!(!app.busy() && panel(&app).review.is_none());
    key(&mut app, Esc);
    key(&mut app, Esc);
    assert!(!app.live() && app.dialog.is_none());
}

fn returning_user() -> App {
    let mut settings = radverk::storage::Profiles::default();
    for i in (0..12).rev() {
        let mut profile = query_fixture(if i == 0 { "PROD" } else { "STAGE" })
            .sources
            .remove(0)
            .profile;
        profile.name = format!("lab-{i:02}");
        profile.database = format!("Sample{i}");
        settings.profiles.push(profile);
    }
    let mut app = App::new();
    app.dialog = Some(Dialog::Profiles(Box::new(Panel::welcome(settings))));
    app
}

#[test]
fn saved_profiles_require_explicit_open_and_keep_the_selected_target() {
    for keyboard in [false, true] {
        let mut app = returning_user();
        let screen = paint(&mut app, 80, 24);
        for label in [
            "PROD",
            "lab-00",
            "SQL password · 127.0.0.1:1433",
            "Sample0",
            "1 / 12",
            "Try the demo",
        ] {
            assert!(screen.contains(label));
        }
        assert!(!screen.contains("active.sql"));
        key(&mut app, End);
        assert!(paint(&mut app, 80, 24).contains("lab-11"));
        key(&mut app, PageUp);
        assert_eq!(panel(&app).selected, 2);
        key(&mut app, Home);
        paint(&mut app, 80, 24);
        if keyboard {
            key(&mut app, Down);
        } else {
            click(&mut app, ProfileCommand(C::Select(1)));
        }
        assert!(paint(&mut app, 80, 24).contains("STAGE / Sample1"));
        assert!(!app.live() && !app.quit && app.next_launch.is_none());
        if keyboard {
            key(&mut app, Enter);
        } else {
            click(&mut app, ProfileCommand(C::Open));
        }
        assert!(app.quit && app.dialog.is_none() && !app.live());
        let Some(crate::cli::NextLaunch::Saved(selected, crate::cli::OpenMode::Restore)) =
            app.next_launch
        else {
            panic!("Expected a saved profile");
        };
        assert_eq!(selected.name, "lab-01");
    }
}

#[test]
fn picker_returns_from_setup_and_demo_cannot_leave_with_a_running_task() {
    let mut app = returning_user();
    key(&mut app, Down);
    key(&mut app, Char('a'));
    assert!(!panel(&app).form.as_ref().unwrap().import);
    key(&mut app, Esc);
    paint(&mut app, 80, 24);
    click(&mut app, ProfileCommand(C::Import));
    assert!(panel(&app).form.as_ref().unwrap().import);
    key(&mut app, Esc);
    assert_eq!(panel(&app).selected, 1);
    key(&mut app, Char('d'));
    assert!(app.dialog.is_none() && !app.live() && app.next_launch.is_none());
    let (_tx, rx) = std::sync::mpsc::channel();
    app.active().job = Some(rx);
    key(&mut app, Char('c'));
    assert!(app.notice.contains("Finish tasks"));
    assert!(app.dialog.is_none() && !app.quit && app.next_launch.is_none());
}

#[test]
fn advanced_fields_preserve_the_draft_and_skipped_verification_stays_visible() {
    use crate::profiles::{AUTH, GROUP};
    let mut app = first_launch();
    key(&mut app, Enter);
    let basic = paint(&mut app, 80, 24);
    assert!(basic.contains("F3 Databases") && basic.contains("F4 Advanced"));
    assert!(!basic.contains("Pin certificate") && !basic.contains("Group"));
    key(&mut app, F(4));
    paint(&mut app, 80, 24);
    click(&mut app, ProfileCommand(C::Field(GROUP)));
    app.input(Event::Paste("Lab/One".into()));
    click(&mut app, ProfileCommand(C::Field(TRUST)));
    click(&mut app, ProfileCommand(C::Advanced));
    let basic = paint(&mut app, 80, 24);
    assert!(basic.contains("Server identity unchecked") && !basic.contains("Lab/One"));
    assert_eq!(panel(&app).form.as_ref().unwrap().field, AUTH);
    key(&mut app, Tab);
    key(&mut app, F(4));
    assert!(paint(&mut app, 80, 24).contains("Lab/One"));
}

#[test]
fn database_picker_filters_selects_or_cancels_without_approving_the_draft() {
    use crate::profiles::{DATABASE, DatabasePicker};
    let mut app = first_launch();
    key(&mut app, Enter);
    let names = (0..15).map(|i| format!("Sample {i}")).collect::<Vec<_>>();
    for choose in [None, Some(false), Some(true)] {
        let Some(Dialog::Profiles(p)) = &mut app.dialog else {
            panic!()
        };
        p.form.as_mut().unwrap().fields[DATABASE] = "Prior".into();
        p.picker = Some(DatabasePicker::new(names.clone(), "Sample 3"));
        assert!(paint(&mut app, 80, 24).contains("› Sample 3"));
        key(&mut app, PageDown);
        assert!(paint(&mut app, 80, 24).contains("› Sample 12"));
        app.input(Event::Paste("password=hidden107".into()));
        assert!(!paint(&mut app, 80, 24).contains("hidden107"));
        key(&mut app, Char('z'));
        key(&mut app, Enter);
        assert!(paint(&mut app, 80, 24).contains("No matches"));
        ctrl(&mut app, 'u');
        app.input(Event::Paste("SAMPLE 11".into()));
        assert!(paint(&mut app, 80, 24).contains("1 / 1"));
        match choose {
            None => key(&mut app, Esc),
            Some(false) => key(&mut app, Enter),
            Some(true) => click(&mut app, ProfileCommand(C::ChooseDatabase(11))),
        }
        let p = panel(&app);
        assert!(p.picker.is_none() && p.review.is_none() && !p.busy());
        assert_eq!(
            p.form.as_ref().unwrap().fields[DATABASE],
            if choose.is_some() {
                "Sample 11"
            } else {
                "Prior"
            }
        );
    }
}

#[test]
fn draft_password_feedback_counts_only_new_text_and_duplicate_starts_clean() {
    let mut app = query_fixture("DEV");
    manager(&mut app);
    key(&mut app, Char('e'));
    let id = panel(&app).profiles[0].id.clone();
    let name = panel(&app).profiles[0].name.clone();
    app.act(ProfileCommand(C::Field(PASSWORD)));
    assert!(!paint(&mut app, 80, 24).contains('•'));
    for (i, c) in "åβ3".chars().enumerate() {
        key(&mut app, Char(c));
        assert_eq!(paint(&mut app, 80, 24).matches('•').count(), i + 1);
    }
    key(&mut app, Backspace);
    assert_eq!(paint(&mut app, 80, 24).matches('•').count(), 2);
    app.input(Event::Paste("ab界".into()));
    let screen = paint(&mut app, 80, 24);
    assert_eq!(screen.matches('•').count(), 5);
    assert!(!screen.contains("ab界"));
    ctrl(&mut app, 'u');
    assert!(!paint(&mut app, 80, 24).contains('•'));
    app.input(Event::Paste("private".into()));
    key(&mut app, F(8));
    let f = panel(&app).form.as_ref().unwrap();
    assert!(f.original.is_none() && f.secret.is_empty());
    assert_eq!(f.fields[crate::profiles::NAME], format!("{name}-2"));
    ctrl(&mut app, 's');
    assert!(panel(&app).error && panel(&app).review.is_none());
    app.act(ProfileCommand(C::Field(PASSWORD)));
    app.input(Event::Paste("replacement".into()));
    ctrl(&mut app, 's');
    let next = panel(&app).review.as_ref().unwrap().next.as_ref().unwrap();
    assert_ne!(next.id, id);
    let s = paint(&mut app, 80, 24);
    assert!(s.contains("No permissions carried over") && !s.contains("replacement"));
}

#[test]
fn settings_review_shows_before_after_and_cannot_approve_an_unpainted_toggle() {
    let mut app = query_fixture("PROD");
    manager(&mut app);
    key(&mut app, Char('e'));
    key(&mut app, Char('2'));
    ctrl(&mut app, 's');
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("fixture → fixture2") && screen.contains("PRODUCTION"));
    assert!(screen.contains("Agents") && screen.contains("F2 All settings"));
    click(&mut app, ProfileCommand(C::ReviewSettings));
    key(&mut app, Char('y'));
    assert!(!panel(&app).busy());
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("Connect 20s") && screen.contains("Query 60s"));
    key(&mut app, F(2));
    assert!(!paint(&mut app, 80, 24).contains("Connect 20s"));
}

#[test]
fn welcome_search_never_opens_a_hidden_profile_or_pastes_credentials() {
    let mut app = returning_user();
    key(&mut app, Char('/'));
    app.input(Event::Paste("UID=hidden".into()));
    assert!(!paint(&mut app, 80, 24).contains("hidden"));
    app.input(Event::Paste("nonsense".into()));
    key(&mut app, Enter);
    assert!(paint(&mut app, 80, 24).contains("No matches") && !app.busy() && !app.quit);
    ctrl(&mut app, 'u');
    app.input(Event::Paste("sample11".into()));
    assert!(paint(&mut app, 80, 24).contains("1 / 1"));
    assert_eq!(panel(&app).selected, 11);
    key(&mut app, Esc);
    assert!(!app.busy() && app.next_launch.is_none());
    key(&mut app, Enter);
    let Some(crate::cli::NextLaunch::Saved(p, crate::cli::OpenMode::Restore)) = app.next_launch
    else {
        panic!()
    };
    assert_eq!(p.name, "lab-11");
}

#[test]
fn import_hides_unknown_parameters_and_resolves_collisions_without_a_login() {
    let mut app = returning_user();
    key(&mut app, Char('i'));
    app.input(Event::Paste("lab-00".into()));
    let ado = "Server=sample;Database=Lab;UID=fixture;Password=secret109";
    app.input(Event::Paste(format!("{ado};HiddenParam=private-value")));
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("Unsupported connection option"));
    for secret in ["HiddenParam", "private-value", "secret109", "UID="] {
        assert!(!screen.contains(secret));
    }
    app.input(Event::Paste(ado.into()));
    let screen = paint(&mut app, 80, 24);
    assert!(
        screen.contains("lab-00-2")
            && screen.contains("Name taken")
            && !screen.contains("secret109")
    );
    assert!(!app.busy() && panel(&app).review.is_none() && !app.live());
    key(&mut app, Esc);
    key(&mut app, Char('c'));
    app.input(Event::Paste("draft".into()));
    key(&mut app, F(8));
    key(&mut app, Esc);
    assert_eq!(
        panel(&app).form.as_ref().unwrap().fields[crate::profiles::NAME],
        "draft"
    );
    ctrl(&mut app, 'u');
    key(&mut app, F(8));
    app.input(Event::Paste(ado.into()));
    assert_eq!(
        panel(&app).form.as_ref().unwrap().fields[crate::profiles::NAME],
        "sample-Lab"
    );
}

#[test]
fn database_picker_searches_hidden_system_names_and_allows_manual_entry() {
    use crate::profiles::{DATABASE, DatabasePicker};
    let mut app = first_launch();
    key(&mut app, Enter);
    for pick in [true, false] {
        let Some(Dialog::Profiles(p)) = &mut app.dialog else {
            panic!()
        };
        p.picker = Some(DatabasePicker::new(
            ["MASTER", "tempdb", "model", "msdb", "Sample"]
                .map(String::from)
                .to_vec(),
            "Sample",
        ));
        assert!(paint(&mut app, 80, 24).contains("1 / 1"));
        key(&mut app, F(4));
        assert!(paint(&mut app, 80, 24).contains("MASTER"));
        key(&mut app, F(4));
        if pick {
            app.input(Event::Paste("mas".into()));
            assert!(paint(&mut app, 80, 24).contains("› MASTER"));
            key(&mut app, Enter);
        } else {
            key(&mut app, Esc);
            ctrl(&mut app, 'u');
            app.input(Event::Paste("Manual".into()));
        }
        assert_eq!(
            panel(&app).form.as_ref().unwrap().fields[DATABASE],
            if pick { "MASTER" } else { "Manual" }
        );
        assert!(!app.busy() && panel(&app).review.is_none());
    }
}

#[test]
fn advanced_errors_remain_visible_and_group_resets_are_independent() {
    use crate::profiles::{COLOR, CONNECT, GROUP, READ_ONLY};
    let mut app = first_launch();
    key(&mut app, Char('i'));
    app.input(Event::Paste(
        "Server=sample;Database=Lab;UID=fixture;Password=secret109;TrustServerCertificate=True"
            .into(),
    ));
    app.act(ProfileCommand(C::Field(GROUP)));
    app.input(Event::Paste("Team".into()));
    app.act(ProfileCommand(C::Field(COLOR)));
    app.input(Event::Paste("invalid".into()));
    key(&mut app, F(7));
    ctrl(&mut app, 't');
    assert!(panel(&app).error && !panel(&app).form.as_ref().unwrap().hide_group);
    let message = panel(&app).message;
    key(&mut app, F(7));
    assert!(paint(&mut app, 80, 24).contains(message));
    key(&mut app, F(10));
    let f = panel(&app).form.as_ref().unwrap();
    assert!(f.fields[GROUP].is_empty() && f.fields[COLOR].is_empty());
    assert_eq!(f.fields[TRUST], "true");
    key(&mut app, F(5));
    app.act(ProfileCommand(C::Field(CONNECT)));
    key(&mut app, Char('0'));
    app.act(ProfileCommand(C::Field(READ_ONLY)));
    key(&mut app, F(5));
    ctrl(&mut app, 't');
    assert!(paint(&mut app, 80, 24).contains("65535") && !app.busy());
    key(&mut app, F(9));
    let f = panel(&app).form.as_ref().unwrap();
    assert!(!f.limits_changed() && f.fields[TRUST] == "true");
    key(&mut app, F(5));
    key(&mut app, F(6));
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("Unchecked") && !screen.contains("Trust certificate"));
    key(&mut app, F(9));
    assert_eq!(panel(&app).form.as_ref().unwrap().fields[TRUST], "false");
}

#[test]
#[ignore = "requires scripts/test-mssql.py"]
fn isolated_session_editor_settings() {
    use radverk::storage::{Secret, session};
    let mut app = isolated_sources();
    let source = &mut app.sources[0];
    let p = &mut source.profile;
    #[cfg(target_os = "macos")]
    {
        p.session_only = true;
    }
    p.server_certificate = Some(
        radverk::storage::ServerCertificate::from_file(
            &std::env::var("RADVERK_TEST_CERT").unwrap(),
        )
        .unwrap(),
    );
    assert!(p.session_password());
    let account = p.account();
    let secret = Secret::new(std::env::var("RADVERK_TEST_PASSWORD").unwrap());
    session::set(&account, &secret).unwrap();
    p.editor.query_seconds = std::num::NonZeroU16::new(1);
    source.login = radverk::db::login;
    app.active().editor = crate::editor::Editor::new("WAITFOR DELAY '00:00:08'; SELECT 2;");
    key(&mut app, F(5));
    settle_with_timeout(&mut app, Duration::from_secs(15));
    assert!(
        app.tab().query.messages.contains("Time limit reached"),
        "{}",
        app.tab().query.messages
    );
    app.sources[0].profile.editor.read_only = true;
    app.sources[0].profile.editor.query_seconds = None;
    app.act(New);
    app.active().editor = crate::editor::Editor::new("SELECT 17 AS n;");
    key(&mut app, F(5));
    settle_with_timeout(&mut app, Duration::from_secs(15));
    if radverk::helper::Helper::Sql.executable().is_some() {
        assert_eq!(app.tab().grid.rows.len(), 1, "{}", app.tab().query.messages);
    } else {
        assert!(app.tab().query.messages.contains("Install or update"));
    }
    app.active().editor = crate::editor::Editor::new("SELECT 1 INTO #blocked;");
    key(&mut app, F(5));
    settle(&mut app);
    assert!(app.tab().query.messages.contains("No SQL sent"));
    session::remove(&account).unwrap();
    assert!(app.sources[0].profile.password().is_err());
}

#[test]
fn profile_security_controls_preserve_unsaved_sql_and_never_request_access() {
    let mut app = query_fixture("DEV");
    app.active().editor.insert("SELECT 17;");
    app.act(Focus(Pane::Connections));
    key(&mut app, F(2));
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("Change SQL password"), "{screen}");
    key(&mut app, F(4));
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("Passwords match") && screen.contains(&"•".repeat(24)));
    key(&mut app, Esc);
    let p = &mut app.sources[0].profile;
    p.host = "sample.database.windows.net".into();
    p.user = "user@example.test".into();
    p.entra = Some(radverk::entra::Entra {
        method: radverk::entra::Method::DeviceCode,
        tenant: uuid::Uuid::new_v4().to_string(),
        client_id: None,
    });
    key(&mut app, F(2));
    let screen = paint(&mut app, 80, 24);
    assert!(
        screen.contains("AzureCloud") && screen.contains("user@example.test"),
        "{screen}"
    );
    key(&mut app, Char('t'));
    assert!(!app.busy());
    key(&mut app, Esc);
    assert_eq!(app.tab().editor.text(), "SELECT 17;");
    assert!(app.history.is_empty() && app.tab().query.session.is_none());
}

#[test]
fn imported_certificate_never_reads_or_approves_a_path_during_paste() {
    let mut app = query_fixture("DEV");
    manager(&mut app);
    app.act(ProfileCommand(C::Import));
    app.input(Event::Paste("Server=sql.example.test;Database=Test;UID=user;Pwd=placeholder;ServerCertificate=/unavailable/test.pem".into()));
    assert_eq!(
        panel(&app).form.as_ref().unwrap().fields[crate::profiles::PIN],
        "/unavailable/test.pem"
    );
    ctrl(&mut app, 't');
    settle(&mut app);
    assert!(matches!(app.dialog, Some(Dialog::Certificate(_))));
    assert!(paint(&mut app, 80, 24).contains("Cannot read server certificate"));
    assert!(app.tab().query.session.is_none());
}

#[test]
fn verified_pin_is_bound_to_the_reviewed_target_and_does_not_save_or_test() {
    use crate::profiles::PIN;
    let mut app = query_fixture("DEV");
    manager(&mut app);
    app.act(ProfileCommand(C::Edit));
    app.act(ProfileCommand(C::Advanced));
    app.act(ProfileCommand(C::Field(PIN)));
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/server.pem");
    app.input(Event::Paste(path.into()));
    ctrl(&mut app, 'k');
    settle(&mut app);
    let digest = radverk::storage::ServerCertificate::from_file(path)
        .unwrap()
        .sha256;
    app.input(Event::Paste(digest));
    key(&mut app, Enter);
    assert!(panel(&app).review.is_none() && !app.busy());
    app.act(ProfileCommand(C::Field(HOST)));
    ctrl(&mut app, 'u');
    app.input(Event::Paste("different.example.test".into()));
    ctrl(&mut app, 't');
    settle(&mut app);
    assert!(matches!(app.dialog, Some(Dialog::Certificate(_))));
    assert!(paint(&mut app, 80, 24).contains("different.example.test"));
    assert!(app.history.is_empty() && app.tab().query.session.is_none());
}

#[test]
fn profile_review_rejects_concurrent_changes_and_never_transfers_grants() {
    use radverk::{
        agent::policy::{self, Access},
        storage::Profiles as Settings,
    };
    use std::{env, fs, process::Command};

    // Both processes use the real settings lock and the same disposable config.
    // Never set environment variables on the parallel test runner.
    const ROLE: &str = "RADVERK_PROFILE_REVIEW_TEST";
    const TEST: &str =
        "tests::profiles::profile_review_rejects_concurrent_changes_and_never_transfers_grants";
    let child = |dir: &std::path::Path, role: &str| {
        let status = Command::new(env::current_exe().unwrap())
            .env(ROLE, role)
            .env("RADVERK_CONFIG_DIR", dir)
            .env("HOME", dir)
            .env_remove("XDG_CONFIG_HOME")
            .args(["--exact", TEST])
            .status()
            .unwrap();
        assert!(status.success());
    };
    let Ok(role) = env::var(ROLE) else {
        let dir = tempfile::Builder::new()
            .prefix("radverk-profile-review-")
            .tempdir()
            .unwrap();
        child(dir.path(), "review");
        assert!(dir.path().join("config.toml").exists());
        return;
    };
    let path = Settings::path().unwrap();
    let dir = path.parent().unwrap();
    assert_eq!(dir, std::path::Path::new(&env::var_os("HOME").unwrap()));
    assert!(
        dir.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("radverk-profile-review-")
    );
    if role == "writer" {
        let _lock = Settings::lock().unwrap();
        let mut settings = Settings::load().unwrap();
        let mut other = settings.profiles[0].clone();
        assert!(other.session_password());
        // A metadata-only edit keeps both the profile ID and the existing grant.
        other.group = "Parallel".into();
        settings.put(Some(0), other, None).unwrap();
        return;
    }
    assert_eq!(role, "review");
    assert!(!path.exists());
    let mut app = query_fixture("DEV");
    #[cfg(target_os = "macos")]
    {
        app.sources[0].profile.session_only = true;
    }
    let old = app.sources[0].profile.clone();
    assert!(old.session_password());
    Settings {
        profiles: vec![old.clone()],
        ..Default::default()
    }
    .save()
    .unwrap();
    let grants = dir.join("agent-access.toml");
    let file = tempfile::NamedTempFile::new_in(dir).unwrap();
    fs::write(
        file.path(),
        format!(
            "[{}]\naccess = 'metadata'\ntarget = '{}'\n",
            old.id,
            policy::target(&old).unwrap()
        ),
    )
    .unwrap();
    file.persist(&grants).unwrap();
    let permissions = fs::read(&grants).unwrap();
    policy::check(&old, Some(&old.database), false).unwrap();
    app.active().editor.insert("SELECT unsaved");
    let review = |app: &mut App| {
        app.act(Profiles);
        settle(app);
        key(app, Char('e'));
        for (field, text) in [
            (crate::profiles::DATABASE, "NextDatabase"),
            (PASSWORD, "temporary-fixture"),
        ] {
            app.act(ProfileCommand(C::Field(field)));
            ctrl(app, 'u');
            app.input(Event::Paste(text.into()));
        }
        ctrl(app, 's');
        settle(app);
        let screen = paint(app, 132, 40);
        assert!(
            screen.contains("NextDatabase")
                && screen.contains("metadata → No permissions carried over.")
                && !screen.contains("temporary-fixture"),
            "{screen}"
        );
        let next = panel(app)
            .review
            .as_ref()
            .unwrap()
            .next
            .as_ref()
            .unwrap()
            .clone();
        assert_ne!(next.id, old.id);
        assert!(next.session_password());
        next
    };
    let stale = review(&mut app);
    child(dir, "writer");
    let concurrent = fs::read(&path).unwrap();
    key(&mut app, Char('y'));
    settle(&mut app);
    let screen = paint(&mut app, 80, 24);
    assert!(
        screen.contains("Profile not saved")
            && screen.contains("Profiles changed elsewhere")
            && !screen.contains("Enter Retry"),
        "{screen}"
    );
    key(&mut app, Enter);
    assert!(panel(&app).save_problem.is_some() && !panel(&app).busy());
    assert_eq!(fs::read(&path).unwrap(), concurrent);
    assert_eq!(fs::read(&grants).unwrap(), permissions);
    let saved = Settings::load().unwrap().profiles.remove(0);
    assert_eq!(saved.group, "Parallel");
    assert_eq!(saved.id, old.id);
    assert_eq!(saved.database, old.database);
    policy::check(&saved, Some(&saved.database), false).unwrap();
    assert!(policy::check(&stale, None, false).is_err());
    assert!(!app.sources[0].retired);
    for _ in 0..3 {
        key(&mut app, Esc);
    }
    assert!(app.dialog.is_none());
    let fresh = review(&mut app);
    assert_eq!(fresh.group, "Parallel");
    assert_eq!(fresh.database, "NextDatabase");
    key(&mut app, Char('y'));
    settle(&mut app);
    assert_eq!(panel(&app).message, "Profile saved.");
    let settings = Settings::load().unwrap();
    assert_eq!(settings.profiles.len(), 1);
    assert!(settings.profiles[0] == fresh);
    assert_eq!(policy::access(&fresh).unwrap(), Access::Off);
    assert!(policy::check(&saved, None, false).is_err());
    assert!(policy::check(&fresh, None, false).is_err());
    assert_eq!(fs::read(grants).unwrap(), permissions);
    assert!(app.sources[0].retired && app.tab().query.lost);
    assert_eq!(app.tab().target, 0);
    assert_eq!(app.tab().editor.text(), "SELECT unsaved");
    assert!(app.history.is_empty() && app.tab().query.session.is_none());
}

#[test]
fn saved_picker_previews_only_workspace_metadata_and_shares_favorites() {
    use crate::restore::Workspace;
    use std::fs;
    with_temporary_config(|dir| {
        let socket = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        socket.set_nonblocking(true).unwrap();
        let mut dev = query_fixture("DEV").sources.remove(0).profile;
        dev.name = "alpha".into();
        dev.group = "Z".into();
        dev.port = Some(socket.local_addr().unwrap().port());
        let mut prod = dev.clone();
        prod.id = uuid::Uuid::new_v4().to_string();
        prod.environment = Environment::Prod;
        prod.name = "Beta".into();
        prod.group = "A".into();
        prod.database = "Orders".into();
        let settings = radverk::storage::Profiles {
            profiles: vec![prod.clone(), dev.clone()],
            ..Default::default()
        };
        settings.save().unwrap();
        fs::write(dir.join("last-profile"), &prod.id).unwrap();
        let path = Workspace::for_profile(&dev.id).unwrap();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let other = serde_json::json!({"profile":prod.id,"database":"Sandbox"});
        let default = serde_json::json!({"profile":dev.id,"database":dev.database});
        let mut tabs = vec![serde_json::json!({"target":default,"file":null}); 10];
        tabs.push(
            serde_json::json!({"target":{"profile":"obsolete","database":"Legacy"},"file":null}),
        );
        tabs.push(serde_json::json!({"target":other,"file":"/private/missing/report.sql"}));
        let snapshot = serde_json::json!({"tree":other,"active":11,"tabs":tabs}).to_string();
        fs::write(&path, &snapshot).unwrap();
        let mut app = App::new();
        app.library_root = Ok(dir.join("library"));
        app.dialog = Some(Dialog::Profiles(Box::new(Panel::welcome(settings))));
        let view = paint(&mut app, 80, 24);
        assert!(view.find("alpha").unwrap() < view.find("Beta").unwrap());
        assert_eq!(panel(&app).selected, 1);
        assert!(view.contains("PRODUCTION"));
        for (filter, index) in [("127.0.0.1", 0), ("PROD", 1), ("Orders", 1), ("ALPHA", 0)] {
            key(&mut app, Char('/'));
            app.input(Event::Paste(filter.into()));
            assert_eq!(panel(&app).selected, index);
            if index != 0 || filter != "ALPHA" {
                key(&mut app, Esc);
            }
        }
        key(&mut app, F(3));
        settle(&mut app);
        app.connections.stars.clear();
        app.load_profile_stars();
        assert!(app.connections.stars.contains(&dev.id));
        assert!(paint(&mut app, 80, 24).contains('★'));
        key(&mut app, F(2));
        settle(&mut app);
        let s = paint(&mut app, 80, 24);
        assert!(
            s.contains("PRODUCTION") && s.contains("Different database") && s.contains("1 / 12"),
            "{s}"
        );
        key(&mut app, End);
        let s = paint(&mut app, 80, 24);
        for label in ["report.sql", "Sandbox", "Beta", "SKIP", "Legacy", "12 / 12"] {
            assert!(s.contains(label), "{s}");
        }
        assert!(!s.contains("/private"));
        app.input(Event::Paste("never".into()));
        key(&mut app, Enter);
        key(&mut app, F(3));
        key(&mut app, Esc);
        assert!(
            paint(&mut app, 80, 24).contains("ALPHA") && app.connections.stars.contains(&dev.id)
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), snapshot);
        key(&mut app, F(2));
        key(&mut app, Esc);
        key(&mut app, Esc);
        key(&mut app, Down);
        key(&mut app, F(2));
        settle(&mut app);
        assert!(paint(&mut app, 80, 24).contains("No saved tabs"));
        key(&mut app, F(2));
        key(&mut app, Up);
        fs::write(&path, "{").unwrap();
        key(&mut app, F(2));
        settle(&mut app);
        assert!(paint(&mut app, 80, 24).contains("Cannot read workspace"));
        assert_eq!(fs::read_to_string(&path).unwrap(), "{");
        key(&mut app, Esc);
        key(&mut app, Char('/'));
        app.input(Event::Paste("no-match".into()));
        for code in [F(2), F(3), F(4), Enter] {
            key(&mut app, code);
        }
        assert!(paint(&mut app, 80, 24).contains("No matches"));
        assert!(matches!(socket.accept(),Err(e) if e.kind()==std::io::ErrorKind::WouldBlock));
        assert!(!app.busy() && !app.live() && app.next_launch.is_none() && !app.quit);
    });
}

#[test]
fn saved_picker_menu_and_keyboard_act_on_the_chosen_profile() {
    use crate::cli::{NextLaunch, OpenMode};
    with_temporary_config(|dir| {
        for pointer in [false, true] {
            for &(cmd, _) in crate::profiles::saved::MENU {
                let mut app = returning_user();
                app.library_root = Ok(dir.join("library"));
                let Some(Dialog::Profiles(p)) = &mut app.dialog else {
                    panic!()
                };
                #[cfg(target_os = "macos")]
                {
                    p.profiles[1].session_only = true;
                }
                let profile = p.profiles[1].clone();
                assert!(profile.session_password());
                radverk::storage::Profiles {
                    profiles: p.profiles.clone(),
                    ..Default::default()
                }
                .save()
                .unwrap();
                paint(&mut app, 80, 24);
                if pointer {
                    let r = find(&app, ProfileCommand(C::Select(1)));
                    mouse(
                        &mut app,
                        Mouse::Down(crossterm::event::MouseButton::Right),
                        r.x,
                        r.y,
                    );
                    assert!(paint(&mut app, 80, 24).contains("Profile actions"));
                    click(&mut app, ProfileCommand(cmd));
                } else {
                    key(&mut app, Down);
                    key(&mut app, F(4));
                    for _ in crate::profiles::saved::MENU
                        .iter()
                        .take_while(|(c, _)| *c != cmd)
                    {
                        key(&mut app, Down);
                    }
                    key(&mut app, Enter);
                }
                settle(&mut app);
                match cmd {
                    C::Edit | C::Test => {
                        let f = panel(&app).form.as_ref().unwrap();
                        assert!(f.original.as_ref() == Some(&profile));
                        assert_eq!(f.field == PASSWORD, cmd == C::Test);
                        assert!(panel(&app).review.is_none());
                        key(&mut app, Esc);
                        assert!(paint(&mut app, 80, 24).contains("Open a saved profile"));
                    }
                    C::Tabs => assert!(paint(&mut app, 80, 24).contains("No saved tabs")),
                    C::Star => assert!(app.connections.stars.contains(&profile.id)),
                    _ => {
                        let Some(NextLaunch::Saved(selected, mode)) = app.next_launch else {
                            panic!()
                        };
                        assert!(*selected == profile);
                        assert!(matches!(
                            (cmd, mode),
                            (C::Open, OpenMode::Restore)
                                | (C::Recover, OpenMode::Recover)
                                | (C::NewQuery, OpenMode::NewQuery)
                                | (C::Browse, OpenMode::Browse)
                        ));
                    }
                }
            }
        }
    });
}

#[test]
fn local_recovery_opens_saved_files_and_drafts_before_sign_in() {
    use crate::{cli, restore::Workspace};
    use std::fs;
    with_temporary_config(|dir| {
        let mut original = query_fixture("DEV");
        #[cfg(target_os = "macos")]
        {
            original.sources[0].profile.session_only = true;
        }
        let profile = original.sources[0].profile.clone();
        assert!(profile.session_password());
        let settings = radverk::storage::Profiles {
            profiles: vec![profile.clone()],
            ..Default::default()
        };
        settings.save().unwrap();
        let file = dir.join("report.sql");
        fs::write(&file, "SELECT 1;").unwrap();
        let workspace = Workspace::for_profile(&profile.id).unwrap();
        Workspace::load(workspace, &mut original).unwrap();
        original.open(file.clone());
        settle(&mut original);
        original
            .workspace
            .as_ref()
            .unwrap()
            .save(&original)
            .unwrap();
        original.init_recovery();
        original.active().editor.insert("-- unsaved\n");
        original.keep_draft(original.current);
        settle(&mut original);

        for entry in ["cli", "key", "click"] {
            let launch = if entry == "cli" {
                let cli::Mode::Launch(launch) =
                    cli::parse(&["--recover".into(), "--profile".into(), profile.name.clone()])
                        .unwrap()
                else {
                    panic!()
                };
                launch
            } else {
                let mut picker = App::new();
                picker.dialog = Some(Dialog::Profiles(Box::new(Panel::welcome(
                    radverk::storage::Profiles::load().unwrap(),
                ))));
                assert!(paint(&mut picker, 80, 24).contains("r Recover"));
                if entry == "key" {
                    key(&mut picker, Char('r'));
                } else {
                    click(&mut picker, ProfileCommand(C::Recover));
                }
                picker.next_launch.take().unwrap().prepare().unwrap()
            };
            let mut app = App::launch(launch);
            assert!(app.sources.iter().all(|s| s.job.is_none()));
            app.init_recovery();
            settle(&mut app);
            assert!(paint(&mut app, 80, 24).contains("Workspace recovery"));
            assert_eq!(app.tab().editor.text(), "SELECT 1;");
            key(&mut app, Char('o'));
            assert!(app.tab().editor.dirty());
            assert_eq!(app.tab().editor.text(), "-- unsaved\nSELECT 1;");
            assert!(app.sources.iter().all(|s| s.job.is_none()));
            key(&mut app, F(5));
            assert!(matches!(app.dialog, Some(Dialog::Password(_))));
            key(&mut app, Esc);
            app.act(Refresh);
            assert!(matches!(app.dialog, Some(Dialog::Password(_))));
            assert!(app.tab().query.session.is_none() && app.history.is_empty());
            assert_eq!(fs::read_to_string(&file).unwrap(), "SELECT 1;");
        }
    });
}

#[test]
fn saved_picker_launch_actions_use_the_opened_profile_even_after_restore() {
    use crate::{
        cli::{Launch, OpenMode},
        restore::Workspace,
    };
    with_temporary_config(|dir| {
        let mut p = query_fixture("DEV").sources.remove(0).profile;
        #[cfg(target_os = "macos")]
        {
            p.session_only = true;
        }
        p.name = "selected".into();
        assert!(p.session_password());
        let target = serde_json::json!({"profile":p.id,"database":"Different"});
        let path = Workspace::for_profile(&p.id).unwrap();
        std::fs::create_dir_all(dir.join("workspaces")).unwrap();
        let launch = |mode| {
            App::launch(Launch {
                mode,
                profiles: vec![p.clone()],
                ..Default::default()
            })
        };
        let mut recovery = launch(OpenMode::Recover);
        recovery.init_recovery();
        settle(&mut recovery);
        assert!(paint(&mut recovery, 80, 24).contains("No pending drafts"));
        assert!(recovery.sources.iter().all(|s| s.job.is_none()));
        let blank = launch(OpenMode::NewQuery);
        assert!(blank.editing && blank.tabs.len() == 1 && blank.tab().target == 0);
        std::fs::write(
            &path,
            serde_json::json!({"tree":target,"active":0,"tabs":[{"target":target,"file":null}]})
                .to_string(),
        )
        .unwrap();
        let new = launch(OpenMode::NewQuery);
        assert!(new.tabs.len() == 2 && new.editing && new.current == 1);
        assert_eq!((new.target, new.tab().target), (0, 0));
        assert_eq!(
            new.sources[new.tabs[0].target].profile.database,
            "Different"
        );
        let browse = launch(OpenMode::Browse);
        assert_eq!((browse.target, browse.tab().target), (0, 1));
        assert!(matches!(browse.dialog,Some(Dialog::Password(ref prompt)) if prompt.target==0));
        assert!(!browse.busy() && browse.history.is_empty());
    });
}

#[test]
fn saved_picker_rechecks_settings_before_testing_and_reviews_existing_edits() {
    with_temporary_config(|_| {
        let mut app = returning_user();
        key(&mut app, Char('t'));
        settle(&mut app);
        assert!(panel(&app).error && panel(&app).form.is_none() && app.next_launch.is_none());
        let settings = radverk::storage::Profiles {
            profiles: panel(&app).profiles.clone(),
            ..Default::default()
        };
        settings.save().unwrap();
        key(&mut app, Char('e'));
        settle(&mut app);
        ctrl(&mut app, 's');
        let s = paint(&mut app, 80, 24);
        assert!(
            s.contains("Save connection profile")
                && s.contains("Agents")
                && !s.contains("Save and open"),
            "{s}"
        );
        key(&mut app, Esc);
        key(&mut app, Esc);
        assert!(panel(&app).form.is_none() && !app.quit && app.next_launch.is_none());
    });
}

#[test]
fn startup_shows_the_config_location_without_the_source() {
    with_temporary_config(|dir| {
        let path = dir.join("config.toml");
        let text = "[[profiles]]\nname = 'private_marker'\nhost =\n";
        std::fs::write(&path, text).unwrap();
        let mut app = App::launch(parse_launch(&[]));
        crate::welcome(&mut app);
        let screen = paint(&mut app, 80, 24);
        assert!(
            screen.contains("config.toml line 3 col 7: Missing value."),
            "{screen}"
        );
        assert!(!screen.contains("private_marker"));
        assert_eq!(std::fs::read_to_string(path).unwrap(), text);
    });
}
