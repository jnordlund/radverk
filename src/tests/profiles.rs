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
    click(&mut app, ProfileCommand(C::Import));
    let input = "Server=localhost,1444;Database=Lab;UID=probe;Password='secret;710';TrustServerCertificate=True";
    app.input(Event::Paste(input.into()));
    let s = paint(&mut app, 80, 24);
    assert!(s.contains("Use Import") && !s.contains("secret;710"));
    app.input(Event::Paste("new710".into()));
    click(&mut app, ProfileCommand(C::Field(PASSWORD)));
    app.input(Event::Paste(input.into()));
    let s = paint(&mut app, 80, 24);
    assert!(s.contains("••••••••") && !s.contains("secret;710"));
    ctrl(&mut app, 's');
    let s = paint(&mut app, 80, 24);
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
fn changed_destination_never_uses_the_saved_password_and_tls_stays_guarded() {
    let mut app = query_fixture("PROD");
    manager(&mut app);
    key(&mut app, Char('e'));
    paint(&mut app, 80, 24);
    click(&mut app, ProfileCommand(C::Field(HOST)));
    ctrl(&mut app, 'u');
    app.input(Event::Paste("example.invalid".into()));
    for cmd in ['s', 't'] {
        ctrl(&mut app, cmd);
        assert!(panel(&app).message.contains("Enter a password"));
        assert!(!panel(&app).busy() && panel(&app).review.is_none());
    }
    paint(&mut app, 80, 24);
    click(&mut app, ProfileCommand(C::Field(TRUST)));
    ctrl(&mut app, 's');
    assert!(panel(&app).message.contains("requires LOCAL or DEV"));
    key(&mut app, Esc);
    key(&mut app, Char('a'));
    app.input(Event::Paste("5".into()));
    assert_eq!(app.focus, 3);
    ctrl(&mut app, 's');
    assert!(panel(&app).error && panel(&app).review.is_none());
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
    next.environment = "PROD".into();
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
            Err("Got second password")
        } else {
            Err("Wrong password")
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
    app.act(Focus(0));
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
    app.sources[0].login = |_| Err("Synthetic connection");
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
