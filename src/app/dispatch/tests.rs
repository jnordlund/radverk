use crate::{
    app::{Action::*, App, Dialog},
    browse::Command::RemoveRule,
    history::Command::PickHistory,
    object_search::Command::SearchType,
    provision::Command::PreviewDrop,
    relations::Command::FollowRelation,
    rows::Command::ToggleNull,
    syntax::Command::ToggleSyntax,
    tests::query_fixture,
};

#[test]
fn commands_from_other_panels_cannot_reach_the_workspace_or_bypass_review() {
    let mut app = query_fixture("PROD");
    app.active().editor.insert("SELECT 1;");
    app.act(Run);
    let id = app.tab().id;
    let count = app.tabs.len();

    // A queued click may still refer to the panel that was just replaced.
    for action in [
        PreviewDrop.into(),
        RemoveRule.into(),
        FollowRelation(0).into(),
        ToggleNull.into(),
        PickHistory(0).into(),
        SearchType(1).into(),
        ToggleSyntax.into(),
        New,
        Quit,
        Confirm,
    ] {
        app.act(action);
        assert!(matches!(app.dialog, Some(Dialog::Approve(_))));
    }
    assert_eq!(app.tabs.len(), count);
    assert_eq!(app.tab().id, id);
    assert!(!app.quit && !app.syntax.disabled);
    assert!(app.tab().query.session.is_none() && app.history.is_empty());

    app.act(Dismiss);
    app.act(PreviewDrop);
    app.act(RemoveRule);
    app.act(ToggleNull);
    assert!(app.dialog.is_none() && app.tab().editor.text() == "SELECT 1;");
}

#[test]
fn help_only_forwards_its_workspace_buttons_and_resets_the_scroll_position() {
    let mut app = App::new();
    app.act(Help);
    app.dialog_scroll = 5;
    app.act(New);
    assert!(matches!(app.dialog, Some(Dialog::Help(_))));
    assert_eq!(app.dialog_scroll, 5);
    app.act(Open);
    assert!(matches!(app.dialog, Some(Dialog::Path((false, _)))));
    assert_eq!(app.dialog_scroll, 0);
    app.act(Confirm);
    assert_eq!(app.notice, "A file path is required");
    assert!(app.dialog.is_none());
}

#[test]
fn panel_commands_keep_their_own_confirm_and_dismiss_rules() {
    let mut app = App::new();
    app.act(Layout);
    app.act(Confirm);
    app.act(New);
    assert!(matches!(app.dialog, Some(Dialog::Layout(_))));
    app.act(Dismiss);
    app.act(New);
    assert!(app.dialog.is_none() && app.editing);
    assert_eq!(app.tab().name, "untitled");
}

#[test]
fn a_stale_confirm_does_not_close_the_agent_panel() {
    let mut app = App::new();
    app.act(Agents);
    app.act(Confirm);
    assert!(matches!(app.dialog, Some(Dialog::Agents(()))));
}
