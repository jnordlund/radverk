use super::*;
use crate::schema_compare::{Command, Stage};

fn fixture() -> App {
    let mut app = query_fixture("DEV");
    app.sources[0].login = |_| Err("Fixture only".into());
    app.act(ListDatabases);
    settle(&mut app);
    app.databases
        .as_mut()
        .unwrap()
        .entries
        .push(radverk::db::Database {
            name: "sample".into(),
            accessible: true,
            change_key: None,
            owner: "test_owner".into(),
            status: "Normal".into(),
        });
    paint(&mut app, 80, 24);
    app
}

#[test]
fn comparison_only_offers_confirmation_while_the_end_of_the_review_is_visible() {
    let mut app = fixture();
    app.act(CompareSchema(0));
    app.input(Event::Paste(format!(
        "/tmp/{}schema.dacpac",
        "subfolder/".repeat(80)
    )));
    paint(&mut app, 80, 24);
    let review = find(&app, Confirm);
    click(&mut app, Confirm);
    assert!(paint(&mut app, 80, 24).contains("Scroll to the end"));
    assert!(!app.hits.iter().any(|(_, action)| *action == Confirm));

    for _ in 0..20 {
        key(&mut app, Down);
    }
    assert!(paint(&mut app, 80, 24).contains("y  Compare"));
    let approve = find(&app, Confirm);
    assert!(approve.right() <= review.x);
    key(&mut app, Up);
    paint(&mut app, 80, 24);
    assert!(!app.hits.iter().any(|(_, action)| *action == Confirm));
    mouse(&mut app, Mouse::Down(L), approve.x, approve.y);
    key(&mut app, Char('y'));
    assert!(!app.busy());
    assert!(paint(&mut app, 80, 24).contains("Scroll to the end"));
}

#[test]
fn live_comparison_uses_selected_database_and_keeps_profile_input_local() {
    let mut app = fixture();
    click(&mut app, CompareDatabases);
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("sample") && screen.contains("b Target"));
    key(&mut app, Char('b'));
    app.input(Event::Paste("fixture 1".into()));
    assert!(paint(&mut app, 80, 24).contains("No matches"));
    ctrl(&mut app, 'u');
    assert!(paint(&mut app, 80, 24).contains("DEV · fixture"));
    key(&mut app, Esc);
    key(&mut app, Esc);
    assert!(app.dialog.is_none());
    assert_eq!(app.sources[0].profile.database, "radverk_test");
    assert_eq!(app.table, 0);
}

#[test]
fn swap_preserves_endpoints_and_save_navigation_keeps_the_review_selection() {
    let mut app = fixture();
    key(&mut app, Char('l'));
    let Some(Dialog::Schema(p)) = &mut app.dialog else {
        panic!("Expected comparison")
    };
    let mut target = p.source.clone();
    target.host = "other".into();
    target.database = "green".into();
    target.environment = Environment::Prod;
    p.target = Some(target);
    p.command(Command::Swap);
    assert_eq!(p.source.database, "green");
    assert_eq!(p.source.host, "other");
    assert_eq!(p.source.environment, Environment::Prod);
    assert_eq!(p.target.as_ref().unwrap().database, "sample");
    p.stage = Stage::Script;
    p.selected = 2;
    p.command(Command::Save);
    p.command(Command::Move(isize::MIN));
    p.command(Command::Back);
    p.command(Command::Back);
    assert!(p.stage == Stage::Changes);
    assert_eq!(p.selected, 2);
    p.command(Command::Generate);
    assert_eq!(p.message, "No included changes.");
}

#[test]
fn publish_distinguishes_new_from_existing_and_rejects_protected_targets() {
    let mut app = fixture();
    click(&mut app, PublishDacpac);
    assert!(paint(&mut app, 80, 24).contains("Create new database"));
    key(&mut app, F(3));
    assert!(paint(&mut app, 80, 24).contains("Select an accessible user database"));
    key(&mut app, Esc);
    app.databases.as_mut().unwrap().entries[0].change_key = Some("A".repeat(64));
    key(&mut app, Char('a'));
    app.input(Event::Paste("orders.dacpac".into()));
    key(&mut app, Tab);
    app.input(Event::Paste("fresh".into()));
    paint(&mut app, 80, 24);
    click(&mut app, TogglePublishMode);
    key(&mut app, Tab);
    app.input(Event::Paste("2".into()));
    let screen = paint(&mut app, 80, 24);
    assert!(screen.contains("Update existing database") && screen.contains("orders.dacpac2"));
    let Some(Dialog::Database(form)) = &app.dialog else {
        panic!()
    };
    assert_eq!(form.name, "sample");
    key(&mut app, Enter);
    assert!(paint(&mut app, 80, 24).contains("ending in .dacpac"));
    key(&mut app, F(3));
    key(&mut app, Enter);
    assert!(paint(&mut app, 80, 24).contains("Enter a new database name"));
    assert!(!app.busy());
}

#[test]
fn publish_cannot_start_review_for_a_changed_profile_or_database() {
    for profile_changed in [false, true] {
        let mut app = fixture();
        app.databases.as_mut().unwrap().entries[0].change_key = Some("A".repeat(64));
        key(&mut app, Char('a'));
        key(&mut app, F(3));
        app.input(Event::Paste("orders.dacpac".into()));
        if profile_changed {
            app.sources[0].profile.environment = Environment::Prod;
        } else {
            app.databases.as_mut().unwrap().entries[0].change_key = Some("B".repeat(64));
        }
        key(&mut app, Enter);
        assert!(paint(&mut app, 80, 24).contains("Target changed. Start again."));
        assert!(!app.busy());
    }
}

#[test]
fn diagnostics_toggle_is_local_to_each_package_or_live_comparison() {
    let mut app = fixture();
    for action in [
        CompareSchema(0),
        ImportBacpac,
        ExportBacpac(0),
        ExtractDacpac(0),
        PublishDacpac,
    ] {
        app.act(action);
        assert!(paint(&mut app, 80, 24).contains("[ ] Diagnostics"));
        click(&mut app, ToggleDiagnostics);
        assert!(paint(&mut app, 80, 24).contains("[x] Diagnostics"));
        key(&mut app, F(2));
        assert!(paint(&mut app, 80, 24).contains("[ ] Diagnostics"));
        key(&mut app, F(2));
        key(&mut app, Esc);
    }
    app.act(CompareDatabases);
    assert!(paint(&mut app, 80, 24).contains("[ ] Diagnostics"));
    key(&mut app, F(2));
    assert!(paint(&mut app, 80, 24).contains("[x] Diagnostics"));
    click(&mut app, SchemaCommand(Command::Diagnostics));
    assert!(paint(&mut app, 80, 24).contains("[ ] Diagnostics"));
}

#[test]
fn filters_keep_worker_indices_and_cannot_hide_included_changes_from_review() {
    let mut app = fixture();
    key(&mut app, Char('l'));
    let Some(Dialog::Schema(p)) = &mut app.dialog else {
        panic!()
    };
    p.stage = Stage::Changes;
    p.changes = ["Add", "Delete"]
        .into_iter()
        .map(|action| radverk::db::provision::compare::Change {
            action: action.into(),
            name: format!("dbo.{action}"),
            kind: "Table".into(),
            included: true,
            selectable: true,
        })
        .collect();
    p.command(Command::Risk);
    assert_eq!(p.selected, 1);
    assert_eq!(p.visible, [1]);
    p.command(Command::Generate);
    assert!(p.message.contains("F4 Clear"));
    p.command(Command::Filter);
    p.paste("missing");
    p.command(Command::Accept);
    assert!(paint(&mut app, 80, 24).contains("No matches"));
    key(&mut app, Esc);
    key(&mut app, End);
    let Some(Dialog::Schema(p)) = &app.dialog else {
        panic!()
    };
    assert_eq!(p.visible, [0, 1]);
    assert_eq!(p.selected, 1);
}

#[test]
fn publish_history_and_preflight_never_apply_a_change() {
    let mut a = fixture();
    a.databases.as_mut().unwrap().entries[0].change_key = Some("A".repeat(64));
    for (keycode, op) in [
        (F(7), crate::provision::Operation::Backup),
        (F(8), crate::provision::Operation::Compare),
    ] {
        a.act(PublishDacpac);
        key(&mut a, F(3));
        a.input(Event::Paste("/private/test.dacpac".into()));
        let Some(Dialog::Database(f)) = &a.dialog else {
            panic!()
        };
        a.inbox.record_publish(f, false);
        assert!(paint(&mut a, 80, 24).contains("F4 History"));
        click(&mut a, PublicationHistory);
        let screen = paint(&mut a, 80, 24);
        assert!(
            screen.contains("test.dacpac")
                && screen.contains("Not confirmed")
                && !screen.contains("/private"),
            "{screen}"
        );
        key(&mut a, Enter);
        key(&mut a, Esc);
        key(&mut a, keycode);
        assert!(
            matches!(&a.dialog,Some(Dialog::Database(f)) if f.operation==op && f.selected.is_some() && !f.running() && (if keycode==F(8){f.file=="/private/test.dacpac"}else{f.file.is_empty()}))
        );
        key(&mut a, Esc);
    }
}

#[test]
fn interactive_package_setup_is_directional_and_requires_current_target() {
    let mut a = fixture();
    a.act(CompareSchema(0));
    a.input(Event::Paste("source.dacpac".into()));
    let prior = a.databases.as_ref().unwrap().entries[0].clone();
    a.databases.as_mut().unwrap().entries[0].name = "elsewhere".into();
    key(&mut a, F(4));
    assert!(paint(&mut a, 80, 24).contains("Target changed"));
    a.databases.as_mut().unwrap().entries[0] = prior;
    assert!(paint(&mut a, 80, 24).contains("F4 Select objects"));
    click(&mut a, InteractiveCompare);
    for c in ['a', 'b', 'w'] {
        key(&mut a, Char(c));
    }
    let screen = paint(&mut a, 80, 24);
    assert!(
        screen.contains("source.dacpac")
            && screen.contains("sample")
            && screen.contains("Enter Compare")
            && !screen.contains("Swap")
            && !a.busy(),
        "{screen}"
    );
}
