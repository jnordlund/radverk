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
