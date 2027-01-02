use super::super::{Peer, Process};
use super::*;
use crate::{
    app::Action,
    editor::Editor,
    grid::{Column, Grid, Value as Cell},
};
use crossterm::event::{
    Event,
    KeyCode::{self, *},
    KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::{Terminal, backend::TestBackend};
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use tokio::sync::mpsc::{Receiver, Sender};

struct Agent(Sender<Value>, Receiver<Vec<u8>>);

impl Agent {
    fn connect(app: &mut App) -> Self {
        let (peer, tx, rx) = Peer::channels();
        app.agents.add_rex(
            peer,
            "Codex",
            Process::lookup(std::process::id()).unwrap().0,
        );
        Self(tx, rx)
    }
    fn call(&mut self, app: &mut App, name: &str) -> Value {
        self.request(app, json!({"type":name,"args":{}}))
    }

    fn replace(&mut self, app: &mut App, id: &Value, sql: &str) -> Value {
        self.request(app, json!({"type":"replace","edit_id":id,"sql":sql}))
    }

    fn request(&mut self, app: &mut App, mut msg: Value) -> Value {
        msg["request"] = json!(format!("test-{}", uuid::Uuid::new_v4()));
        self.0.try_send(msg).unwrap();
        self.receive(app)
    }

    fn receive(&mut self, app: &mut App) -> Value {
        let start = Instant::now();
        loop {
            app.poll_agents();
            if let Ok(data) = self.1.try_recv() {
                return serde_json::from_slice(&data).unwrap();
            }
            assert!(start.elapsed() < Duration::from_secs(3));
            std::thread::yield_now();
        }
    }
}

fn settle(app: &mut App) {
    let start = Instant::now();
    while app.agents.access.as_ref().is_some_and(Access::busy) {
        app.poll_agents();
        assert!(start.elapsed() < Duration::from_secs(3));
        std::thread::yield_now();
    }
}

pub(super) fn key(app: &mut App, code: KeyCode) {
    app.input(Event::Key(KeyEvent::new(code, KeyModifiers::NONE)));
    settle(app);
}
fn click(app: &mut App, column: u16, row: u16) {
    let mut term = Terminal::new(TestBackend::new(80, 24)).unwrap();
    term.draw(|f| crate::ui::draw(f, app)).unwrap();
    app.input(Event::Mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column,
        row,
        modifiers: KeyModifiers::NONE,
    }));
    settle(app);
}

#[test]
fn allow_all_enables_masked_session_edits_only_after_confirmation() {
    let mut app = App::new();
    let mut agent = Agent::connect(&mut app);
    app.active().editor = Editor::new("SELECT 'private'");
    assert!(app.active().editor.select_statement(0..16));
    app.act(Action::Agents);
    app.agents
        .begin_access(0, &app.sources, &app.tabs[app.current], true);
    settle(&mut app);
    key(&mut app, Char('e'));
    assert!(app.agents.access.as_ref().unwrap().grant.allows(EDIT | SQL));
    key(&mut app, Char('r'));
    click(&mut app, 58, 4);
    assert_eq!(agent.call(&mut app, "current_sql")["error"], "not_shared");
    click(&mut app, 50, 22);
    assert!(app.dialog.is_none() && app.agents.edit.is_none());
    let data = agent.call(&mut app, "selection");
    assert_eq!(data["data"]["text"], "SELECT ?");
    assert_eq!(data["data"]["masked"], true);
    assert!(data["data"]["edit_id"].is_string());
    assert!(app.sharing_label().unwrap().contains("EDIT SQL"));
    app.active().editor = Editor::new("SELECT other FROM sample");
    assert_eq!(
        agent.call(&mut app, "current_sql")["data"]["text"],
        "SELECT other FROM sample"
    );
    assert!(
        app.agents
            .activity
            .iter()
            .any(|op| op.tool == "current_sql" && op.duration.is_some())
    );
    app.act(Action::ManageAgent(None));
    settle(&mut app);
    click(&mut app, 26, 4);
    assert_eq!(app.agents.access.as_ref().unwrap().grant.bits, DRAFT);
    click(&mut app, 73, 4);
    assert_eq!(app.agents.access.as_ref().unwrap().grant.bits, 0);
    click(&mut app, 33, 22);
    assert_eq!(agent.call(&mut app, "current_sql")["data"]["masked"], true);
    key(&mut app, Enter);
    key(&mut app, Char('N'));
    key(&mut app, Enter);
    assert!(app.sharing_label().is_none());
    assert_eq!(agent.call(&mut app, "current_sql")["error"], "not_shared");
    assert_eq!(agent.call(&mut app, "draft")["error"], "forbidden");
}

#[test]
fn live_results_are_bounded_to_the_recipient_target_and_visible_columns() {
    let mut app = App::new();
    let mut agent = Agent::connect(&mut app);
    let mut other = Agent::connect(&mut app);
    let mut grid = Grid::new(
        vec![Column::new("A", "int", 6), Column::new("B", "text", 8)],
        (0..101)
            .map(|_| vec![Cell::Null, Cell::Text("private".into())])
            .collect(),
    );
    grid.toggle_column(1).unwrap();
    app.active().grid = grid;
    app.act(Action::Agents);
    key(&mut app, Home);
    key(&mut app, Enter);
    key(&mut app, Char('5'));
    key(&mut app, Enter);
    assert_eq!(other.call(&mut app, "results")["error"], "not_shared");
    assert_eq!(agent.call(&mut app, "current_sql")["error"], "not_shared");
    let data = agent.call(&mut app, "results");
    assert_eq!(data["data"]["columns"], json!(["A"]));
    assert_eq!(data["data"]["partial"], true);
    assert_eq!(data["data"]["rows"], json!(vec![vec![Value::Null]; 100]));
    app.active().target += 1;
    assert_eq!(agent.call(&mut app, "results")["error"], "not_shared");
}

#[test]
fn cancelling_a_pending_connection_removes_the_peer() {
    let mut app = App::new();
    let _agent = Agent::connect(&mut app);
    app.act(Action::Agents);
    app.agents
        .begin_access(0, &app.sources, &app.tabs[app.current], true);
    key(&mut app, Esc);
    assert!(app.agents.clients.is_empty() && app.agents.access.is_none());
}

fn allow_all(app: &mut App) -> Agent {
    let agent = Agent::connect(app);
    app.act(Action::Agents);
    key(app, Enter);
    key(app, Char('a'));
    key(app, Enter);
    assert!(app.dialog.is_none());
    agent
}

#[test]
fn repeated_edits_can_fill_an_empty_editor_and_replace_only_a_selection() {
    let mut app = App::new();
    app.active().editor = Editor::new("");
    let mut agent = allow_all(&mut app);
    let id = app.tab().id;
    let history = app.history.len();
    assert!(
        agent.call(&mut app, "selection")["data"]
            .get("edit_id")
            .is_none()
    );
    let first = agent.call(&mut app, "current_sql")["data"]["edit_id"].clone();
    assert!(first.is_string());
    assert_eq!(
        agent.replace(&mut app, &first, "SELECT City FROM Places;")["data"]["applied"],
        true
    );
    assert_eq!(
        agent.replace(&mut app, &first, "oops")["error"],
        "edit_unavailable"
    );
    app.active().editor.click(7, 0, false);
    app.active().editor.click(11, 0, true);
    let selection = agent.call(&mut app, "selection");
    assert_eq!(selection["data"]["text"], "City");
    let second = &selection["data"]["edit_id"];
    assert_ne!(*second, first);
    assert_eq!(
        agent.replace(&mut app, second, "City, Region")["data"]["applied"],
        true
    );
    assert_eq!(app.tab().editor.text(), "SELECT City, Region FROM Places;");
    let third = agent.call(&mut app, "current_sql");
    assert_eq!(
        agent.replace(
            &mut app,
            &third["data"]["edit_id"],
            "SELECT Name\nFROM Places;"
        )["data"]["applied"],
        true
    );
    assert_eq!(app.tab().editor.text(), "SELECT Name\nFROM Places;");
    assert_eq!(app.tab().id, id);
    assert!(
        app.tab().query.run.is_none() && app.tab().saving.is_none() && app.tab().editor.dirty()
    );
    assert_eq!(app.history.len(), history);
    app.act(Action::Editor);
    app.input(Event::Key(KeyEvent::new(Char('z'), KeyModifiers::CONTROL)));
    assert_eq!(app.tab().editor.text(), "SELECT City, Region FROM Places;");
}

#[test]
fn session_edits_cannot_cross_peers_revisions_targets_or_revocation() {
    let mut app = App::new();
    app.active().editor = Editor::new("SELECT City");
    let mut agent = allow_all(&mut app);
    let mut other = Agent::connect(&mut app);
    let get = |a: &mut Agent, app: &mut App| {
        let id = a.call(app, "current_sql")["data"]["edit_id"].clone();
        assert!(id.is_string());
        id
    };
    let first = get(&mut agent, &mut app);
    assert_eq!(
        other.replace(&mut app, &first, "oops")["error"],
        "edit_unavailable"
    );
    let fresh = get(&mut agent, &mut app);
    assert_eq!(
        agent.replace(&mut app, &first, "oops")["error"],
        "edit_unavailable"
    );
    app.active().editor.insert("new");
    let before = app.tab().editor.text();
    assert_eq!(
        agent.replace(&mut app, &fresh, "oops")["error"],
        "edit_unavailable"
    );
    let id = get(&mut agent, &mut app);
    app.active().target += 1;
    assert_eq!(
        agent.replace(&mut app, &id, "oops")["error"],
        "edit_unavailable"
    );
    app.active().target -= 1;
    let id = get(&mut agent, &mut app);
    agent
        .0
        .try_send(json!({"request":"test-rex","type":"replace","edit_id":id,"sql":"oops"}))
        .unwrap();
    app.poll_agents();
    app.agents.clients[0].database.revoke();
    assert_eq!(agent.receive(&mut app)["error"], "cancelled");
    assert_eq!(app.tab().editor.text(), before);
}

#[test]
fn edits_can_be_switched_off_without_losing_sql_reads_or_one_time_edits() {
    let mut app = App::new();
    app.active().editor = Editor::new("SELECT City");
    let mut agent = allow_all(&mut app);
    app.act(Action::ManageAgent(None));
    settle(&mut app);
    click(&mut app, 9, 18);
    key(&mut app, Enter);
    let read = agent.call(&mut app, "current_sql");
    assert_eq!(read["data"]["text"], "SELECT City");
    assert!(read["data"].get("edit_id").is_none());
    assert!(app.active().editor.select_statement(0..11));
    app.act(Action::Agents);
    key(&mut app, Char('e'));
    key(&mut app, Char('y'));
    let id = agent.call(&mut app, "selection")["data"]["edit_id"].clone();
    assert_eq!(
        agent.replace(&mut app, &id, "SELECT State")["data"]["applied"],
        true
    );
    assert!(
        agent.call(&mut app, "current_sql")["data"]
            .get("edit_id")
            .is_none()
    );
    app.act(Action::ManageAgent(None));
    settle(&mut app);
    key(&mut app, Char('a'));
    key(&mut app, Char('4'));
    let grant = &app.agents.access.as_ref().unwrap().grant;
    assert!(!grant.allows(EDIT) && !grant.allows(SQL));
}

#[test]
fn selection_only_is_local_to_one_target_and_one_recipient() {
    let mut app = App::new();
    let mut agent = Agent::connect(&mut app);
    let mut other = Agent::connect(&mut app);
    let sql = "SELECT N'Åre';\r\n";
    app.active().editor = Editor::new(&format!("{sql}-- outside"));
    assert!(
        app.active()
            .editor
            .select_statement(0..sql.chars().count() - 1)
    );
    app.act(Action::Agents);
    key(&mut app, Home);
    key(&mut app, Enter);
    click(&mut app, 46, 19);
    assert_eq!(app.agents.access.as_ref().unwrap().grant.bits, SELECTION);
    assert_eq!(agent.call(&mut app, "selection")["error"], "not_shared");
    key(&mut app, Enter);
    assert_eq!(
        agent.call(&mut app, "selection")["data"],
        json!({"text":"SELECT N?;\r\n","masked":true})
    );
    // Measure UTF-8 bytes before a comment can collapse to one mask.
    let original = std::mem::replace(
        &mut app.active().editor,
        Editor::new(&format!("--{}", "å".repeat(32768))),
    );
    app.active().editor.select_all();
    assert_eq!(
        agent.call(&mut app, "selection")["error"],
        "selection_too_large"
    );
    app.active().editor = original;
    assert_eq!(other.call(&mut app, "selection")["error"], "not_shared");
    assert_eq!(agent.call(&mut app, "current_sql")["error"], "not_shared");
    assert_eq!(agent.call(&mut app, "draft")["error"], "forbidden");
    assert_eq!(
        agent.replace(&mut app, &Value::Null, "oops")["error"],
        "edit_unavailable"
    );
    assert!(app.sharing_label().unwrap().contains("Selection · masked"));
    app.act(Action::Agents);
    key(&mut app, End);
    key(&mut app, Enter);
    key(&mut app, Char('a'));
    assert_eq!(
        app.agents.access.as_ref().unwrap().grant.bits & (SQL | SELECTION | EDIT),
        0
    );
    key(&mut app, Esc);
    key(&mut app, Home);
    key(&mut app, Enter);
    key(&mut app, Char('n'));
    key(&mut app, Char('l'));
    assert_eq!(app.agents.access.as_ref().unwrap().grant.bits, SELECTION);
    key(&mut app, Char('r'));
    key(&mut app, Enter);
    app.input(Event::FocusLost);
    assert_eq!(
        agent.call(&mut app, "selection")["data"],
        json!({"text":sql,"masked":false})
    );
    app.active().target += 1;
    assert_eq!(agent.call(&mut app, "selection")["error"], "not_shared");
    app.active().target -= 1;
    app.active().editor.click(0, 0, false);
    assert_eq!(
        agent.call(&mut app, "selection")["data"],
        json!({"text":"","masked":false})
    );
    app.act(Action::Agents);
    key(&mut app, Char('r'));
    assert_eq!(agent.call(&mut app, "selection")["error"], "not_shared");
}

#[test]
fn one_time_read_discloses_unmasked_text_only_for_the_approved_range() {
    let mut app = App::new();
    let mut agent = Agent::connect(&mut app);
    app.active().editor = Editor::new("SELECT 'private' -- outside");
    assert!(app.active().editor.select_statement(0..16));
    app.act(Action::Agents);
    key(&mut app, Char('e'));
    key(&mut app, Char('y'));
    let selection = agent.call(&mut app, "selection");
    assert_eq!(selection["data"]["masked"], false);
    assert_eq!(selection["data"]["text"], "SELECT 'private'");
    assert_eq!(agent.call(&mut app, "current_sql")["error"], "not_shared");
    let id = &selection["data"]["edit_id"];
    assert_eq!(
        agent.replace(&mut app, id, "SELECT City")["data"]["applied"],
        true
    );
    assert_eq!(app.tab().editor.text(), "SELECT City -- outside");
    assert_eq!(agent.call(&mut app, "selection")["error"], "not_shared");
    assert!(app.history.is_empty() && app.tab().job.is_none() && app.tab().saving.is_none());
}

#[test]
fn queued_one_time_edit_is_discarded_when_the_approved_process_exits() {
    let mut app = App::new();
    let mut agent = Agent::connect(&mut app);
    app.active().editor = Editor::new("SELECT City");
    app.active().editor.select_all();
    app.act(Action::Agents);
    key(&mut app, Char('e'));
    key(&mut app, Char('y'));
    let selection = agent.call(&mut app, "selection");
    let id = selection["data"]["edit_id"].as_str().unwrap();
    agent
        .0
        .try_send(json!({
            "request":"test-rex", "type":"replace", "edit_id":id, "sql":"SELECT Region"
        }))
        .unwrap();
    // Simulate PID reuse while the channel itself is still open.
    app.agents.clients[0].rex.as_mut().unwrap().process.start.0 ^= 1;
    app.poll_agents();
    assert!(app.agents.clients.is_empty() && app.agents.edit.is_none());
    assert_eq!(app.tab().editor.text(), "SELECT City");
    assert!(app.history.is_empty() && app.tab().job.is_none() && app.tab().saving.is_none());
}

fn click_indicator(app: &mut App) {
    let r = app
        .hits
        .iter()
        .find(|(_, action)| matches!(action, Action::ManageAgent(_)))
        .unwrap()
        .0;
    app.input(Event::Mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: r.x + 1,
        row: r.y,
        modifiers: KeyModifiers::NONE,
    }));
    settle(app);
}

#[test]
fn target_footer_and_management_follow_the_current_tab() {
    for (width, height) in [(80, 24), (132, 40)] {
        let mut app = App::new();
        let _first = allow_all(&mut app);
        let original = app.tab().target;
        app.tabs[1].target = original + 1;
        app.act(Action::Switch(1));
        let screen = crate::tests::paint(&mut app, width, height);
        assert!(!screen.contains("EDIT SQL"), "Edit on an unapproved tab");
        assert!(screen.contains("#1 Codex") && screen.contains("Other target"));
        click_indicator(&mut app);
        assert!(app.agents.access.is_none());
        assert!(crate::tests::paint(&mut app, width, height).contains("1 Sessions"));
        key(&mut app, Esc);
        let (peer, _tx, _rx) = Peer::channels();
        app.agents.add_rex(
            peer,
            "Claude Code",
            Process::lookup(std::process::id()).unwrap().0,
        );
        app.act(Action::Agents);
        key(&mut app, End);
        key(&mut app, Enter);
        key(&mut app, Char('5'));
        key(&mut app, Enter);
        let screen = crate::tests::paint(&mut app, width, height);
        assert!(
            screen.contains("#2 Claude Code")
                && screen.contains("Results")
                && screen.contains("other")
        );
        assert!(!screen.contains("EDIT SQL"));
        click_indicator(&mut app);
        assert_eq!(app.agents.access.as_ref().unwrap().client, 2);
        key(&mut app, Esc);
        key(&mut app, Esc);
        app.input(Event::Key(KeyEvent::new(Char('p'), KeyModifiers::CONTROL)));
        app.input(Event::Paste("Manage agent access".into()));
        key(&mut app, Enter);
        assert_eq!(app.agents.access.as_ref().unwrap().client, 2);
        key(&mut app, Esc);
        key(&mut app, Esc);
        app.act(Action::Switch(0));
        let screen = crate::tests::paint(&mut app, width, height);
        assert!(screen.contains("#1 Codex") && screen.contains("EDIT SQL"));
        click_indicator(&mut app);
        assert_eq!(app.agents.access.as_ref().unwrap().client, 1);
    }
}

#[test]
fn target_draft_stays_pending_until_opened_on_its_approved_target() {
    for (width, height) in [(80, 24), (132, 40)] {
        let mut app = App::new();
        let mut agent = allow_all(&mut app);
        let original = app.tab().target;
        let tabs = app.tabs.len();
        let history = app.history.len();
        let draft = json!({"type":"draft","sql":"SELECT City FROM Places;"});
        assert_eq!(
            agent.request(&mut app, draft.clone())["data"]["pending"],
            true
        );
        app.tabs[1].target = original + 1;
        app.act(Action::Switch(1));
        app.act(Action::Agents);
        key(&mut app, Enter);
        key(&mut app, Char('d'));
        key(&mut app, Enter);
        app.act(Action::Agents);
        key(&mut app, Char('o'));
        assert_eq!(app.tabs.len(), tabs);
        assert!(crate::tests::paint(&mut app, width, height).contains("Draft belongs to"));
        key(&mut app, Esc);
        app.act(Action::Switch(0));
        app.active().query.transaction = true;
        app.act(Action::Agents);
        key(&mut app, Char('o'));
        assert_eq!(app.tabs.len(), tabs + 1);
        assert_eq!(app.tab().target, original);
        assert!(app.tabs[0].query.transaction);
        assert!(!app.tab().query.transaction && app.tab().query.session.is_none());
        assert_eq!(app.tab().editor.text(), "SELECT City FROM Places;");
        assert!(app.tab().editor.dirty() && app.tab().file.is_none());
        assert!(app.tab().last_sql.is_empty() && app.tab().query.run.is_none());
        assert_eq!(app.history.len(), history);
        assert_eq!(agent.request(&mut app, draft)["data"]["pending"], true);
        app.act(Action::Agents);
        key(&mut app, Char('r'));
        key(&mut app, Char('o'));
        assert_eq!(app.tabs.len(), tabs + 1);
    }
}

#[test]
fn target_masked_placeholders_cannot_replace_hidden_values() {
    let mut app = App::new();
    let mut agent = allow_all(&mut app);
    let text = "SELECT City FROM Places WHERE Id = 42;";
    app.active().editor = Editor::new(text);
    let data = agent.call(&mut app, "current_sql");
    let id = &data["data"]["edit_id"];
    let copied = data["data"]["text"]
        .as_str()
        .unwrap()
        .replace("City", "Region");
    assert_eq!(
        agent.replace(&mut app, id, &copied)["error"],
        "masked_input"
    );
    assert_eq!(app.tab().editor.text(), text);
    assert!(!app.tab().editor.can_undo());
    assert_eq!(
        agent.replace(&mut app, id, "SELECT Other")["error"],
        "edit_unavailable"
    );
}

#[test]
fn file_edits_are_individually_undoable_without_saving_or_submitting() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("blank.sql");
    std::fs::write(&path, "").unwrap();
    let mut app = App::new();
    let target = app.tab().target;
    app.tabs[0] = app.file_tab(target, crate::files::load(path.clone()).unwrap());
    let mut agent = allow_all(&mut app);
    let unchanged = |app: &App| {
        assert_eq!(std::fs::read(&path).unwrap(), Vec::<u8>::new());
        assert_eq!(app.tabs.len(), 3);
        assert!(app.history.is_empty() && app.tab().last_sql.is_empty());
        assert!(app.tab().query.session.is_none() && app.tab().query.run.is_none());
        assert!(app.tab().job.is_none() && app.tab().saving.is_none());
        assert_eq!(app.tab().status, crate::app::Status::Ready);
    };
    let first = "SELECT City FROM Places WHERE Id = 42;";
    let blank = agent.call(&mut app, "current_sql");
    let empty = agent.call(&mut app, "selection");
    assert!(empty["data"].get("edit_id").is_none());
    assert_eq!(
        agent.replace(&mut app, &blank["data"]["edit_id"], first)["error"],
        "edit_unavailable"
    );
    let read = agent.call(&mut app, "current_sql");
    assert_eq!(
        agent.replace(&mut app, &read["data"]["edit_id"], first)["data"]["applied"],
        true
    );
    unchanged(&app);
    app.active().editor.click(7, 0, false);
    app.active().editor.click(11, 0, true);
    let read = agent.call(&mut app, "selection");
    assert_eq!(read["data"]["text"], "City");
    assert_eq!(
        agent.replace(&mut app, &read["data"]["edit_id"], "Region")["data"]["applied"],
        true
    );
    assert_eq!(app.tab().editor.text(), first.replace("City", "Region"));
    unchanged(&app);
    app.act(Action::Editor);
    for expected in [first, ""] {
        app.input(Event::Key(KeyEvent::new(Char('z'), KeyModifiers::CONTROL)));
        assert_eq!(app.tab().editor.text(), expected);
        unchanged(&app);
    }
    assert!(!app.tab().editor.can_undo() && !app.tab().editor.dirty());
}

#[test]
fn busy_tabs_local_input_and_round_trip_switches_cancel_edit_ids() {
    let mut app = App::new();
    let mut agent = allow_all(&mut app);
    let text = app.tab().editor.text();
    for reason in ["switch", "job", "input"] {
        let read = agent.call(&mut app, "current_sql");
        let id = &read["data"]["edit_id"];
        assert!(id.is_string());
        match reason {
            "switch" => {
                app.act(Action::Switch(1));
                app.act(Action::Switch(0));
            }
            "job" => {
                let (_tx, rx) = std::sync::mpsc::channel();
                app.active().job = Some(rx);
                assert!(
                    agent.call(&mut app, "current_sql")["data"]
                        .get("edit_id")
                        .is_none()
                );
                app.active().job = None;
            }
            _ => {
                agent.0.try_send(json!({"request":"test-local","type":"replace","edit_id":id,"sql":"SELECT Region"})).unwrap();
                app.poll_agents();
                key(&mut app, Left);
                assert_eq!(agent.receive(&mut app)["error"], "edit_unavailable");
            }
        }
        assert_eq!(
            agent.replace(&mut app, id, "SELECT Region")["error"],
            "edit_unavailable"
        );
        assert_eq!(app.tab().editor.text(), text);
    }
}

#[test]
fn drafts_check_the_full_profile_and_the_database_even_with_the_same_name() {
    let mut app = crate::tests::query_fixture("DEV");
    let mut agent = Agent::connect(&mut app);
    let mut other = app.sources[0].profile.clone();
    other.host = "other.example".into();
    app.sources.push(crate::workspace::Source::new(other));
    app.tabs.push(app.blank(1, "Other", ""));
    for i in [0, 1] {
        let scope = Scope::current(&app.sources, &app.tabs[i]).unwrap();
        app.agents.clients[0].database.apply(Grant {
            scope,
            bits: DRAFT,
            mask: true,
        });
    }
    let draft = json!({"type":"draft","sql":"SELECT City"});
    assert_eq!(
        agent.request(&mut app, draft.clone())["data"]["pending"],
        true
    );
    app.act(Action::Switch(1));
    app.act(Action::Agents);
    key(&mut app, Char('o'));
    assert_eq!(app.tabs.len(), 2);
    key(&mut app, Esc);
    app.act(Action::Switch(0));
    app.active().query.database = Some("radverk_alt".into());
    app.act(Action::Agents);
    key(&mut app, Char('o'));
    assert_eq!(app.tabs.len(), 2);
    key(&mut app, Esc);
    app.active().query.database = None;
    assert_eq!(agent.request(&mut app, draft)["error"], "busy");
    app.sources[0].retired = true;
    app.poll_agents();
    assert!(app.agents.clients[0].draft.is_none());
}

#[test]
fn clipped_target_blocks_confirmation_until_the_full_name_is_visible() {
    let mut app = crate::tests::query_fixture("DEV");
    let _peer = Agent::connect(&mut app);
    let name = "Long".repeat(21);
    app.sources[0].profile.name.clone_from(&name);
    app.act(Action::Agents);
    key(&mut app, Enter);
    let screen = crate::tests::paint(&mut app, 80, 24);
    assert!(screen.contains("Widen the terminal"));
    key(&mut app, Enter);
    assert!(app.agents.access.is_some());
    let screen = crate::tests::paint(&mut app, 132, 40);
    assert!(screen.contains(&name) && screen.contains("Database "));
    key(&mut app, Enter);
    assert!(app.agents.access.is_none());
}

#[test]
fn session_details_follow_the_requested_session_without_granting_access() {
    let mut app = App::new();
    let _a = Agent::connect(&mut app);
    let mut b = Agent::connect(&mut app);
    app.act(Action::Agents);
    key(&mut app, Home);
    key(&mut app, Char('i'));
    let text = crate::tests::paint(&mut app, 80, 24);
    assert!(
        text.contains("#1 · Rex Block API") && text.contains("Block block:fixture"),
        "{text}"
    );
    assert!(!text.contains("#2 · Rex Block API"));
    click(&mut app, 36, 2);
    assert!(!crate::tests::paint(&mut app, 80, 24).contains("Block block:fixture"));
    assert_eq!(b.call(&mut app, "current_sql")["error"], "not_shared");
}

#[test]
fn click_session_row_then_revoke_and_disconnect_only_that_recipient() {
    let mut app = App::new();
    let mut first = allow_all(&mut app);
    let _second = Agent::connect(&mut app);
    app.act(Action::Agents);
    click(&mut app, 5, 8);
    click(&mut app, 47, 21);
    assert!(first.call(&mut app, "current_sql")["data"]["text"].is_string());
    click(&mut app, 6, 6);
    click(&mut app, 47, 21);
    assert_eq!(first.call(&mut app, "current_sql")["error"], "not_shared");
    click(&mut app, 59, 21);
    assert_eq!(app.agents.clients.len(), 1);
    assert_eq!(app.agents.clients[0].number, 2);
}

#[test]
fn target_width_includes_replacements_for_hidden_characters() {
    let mut app = crate::tests::query_fixture("DEV");
    let _peer = Agent::connect(&mut app);
    app.sources[0].profile.database = format!("{}\u{200b}\u{200b}X", "a".repeat(67));
    app.active().query.database = None;
    app.act(Action::Agents);
    key(&mut app, Enter);
    assert!(crate::tests::paint(&mut app, 80, 24).contains("Widen the terminal"));
    key(&mut app, Enter);
    assert!(app.agents.access.is_some());
    assert!(crate::tests::paint(&mut app, 100, 24).contains("��X"));
}

#[test]
fn presets_never_grant_before_enter_and_cancel_preserves_original_scope() {
    let mut app = App::new();
    let tab_count = app.tabs.len();
    let mut agent = Agent::connect(&mut app);
    app.act(Action::Agents);
    key(&mut app, Enter);
    for (column, rights) in [
        (7, DRAFT),
        (25, DRAFT),
        (43, RESULTS | MESSAGES | PLAN),
        (58, ALL & !(META | QUERY | EXPLAIN)),
    ] {
        click(&mut app, column, 4);
        let access = app.agents.access.as_ref().unwrap();
        assert_eq!(access.grant.bits, rights);
        assert!(access.grant.mask);
    }
    key(&mut app, Char('v'));
    assert!(!app.agents.access.as_ref().unwrap().details);
    key(&mut app, Esc);
    assert_eq!(agent.call(&mut app, "current_sql")["error"], "not_shared");
    assert_eq!(
        agent.request(&mut app, json!({"type":"draft","sql":"SELECT 1"}))["error"],
        "forbidden"
    );
    assert!(app.agents.clients[0].draft.is_none());
    assert_eq!(app.tabs.len(), tab_count);
}

#[test]
fn pause_only_blocks_one_recipient_and_cancels_pending_edits() {
    let mut app = App::new();
    let mut first = allow_all(&mut app);
    let mut second = Agent::connect(&mut app);
    app.act(Action::Agents);
    key(&mut app, End);
    key(&mut app, Enter);
    key(&mut app, Char('t'));
    key(&mut app, Enter);
    let id = first.call(&mut app, "current_sql")["data"]["edit_id"].clone();
    app.act(Action::Agents);
    key(&mut app, Home);
    app.input(Event::Key(KeyEvent::new(Char('P'), KeyModifiers::SHIFT)));
    assert!(app.agents.clients[0].paused);
    assert_eq!(first.call(&mut app, "current_sql")["error"], "forbidden");
    assert_eq!(
        first.replace(&mut app, &id, "SELECT 0")["error"],
        "forbidden"
    );
    assert_eq!(
        second.request(&mut app, json!({"type":"draft","sql":"SELECT 1"}))["data"]["pending"],
        true
    );
    key(&mut app, Char('r'));
    key(&mut app, Char('d'));
    let mut replacement = Agent::connect(&mut app);
    assert_eq!(
        replacement.call(&mut app, "current_sql")["error"],
        "not_shared"
    );
}

#[test]
fn activity_retains_only_the_applied_editor_change() {
    let mut app = App::new();
    let mut agent = allow_all(&mut app);
    app.active().editor = Editor::new("SELECT City");
    let id = agent.call(&mut app, "current_sql")["data"]["edit_id"].clone();
    assert_eq!(
        agent.replace(&mut app, &id, "SELECT Region")["data"]["applied"],
        true
    );
    let op = app.agents.activity.last().unwrap();
    assert!(op.body().contains("− SELECT City") && op.body().contains("+ SELECT Region"));

    assert!(app.agents.edit_label(app.tab()).is_some());
    app.act(Action::ReviewAgentChange);
    key(&mut app, Char('u'));
    assert_eq!(app.tab().editor.text(), "SELECT City");
    key(&mut app, Esc);
    key(&mut app, Esc);
    assert!(app.dialog.is_none());
    let id = agent.call(&mut app, "current_sql")["data"]["edit_id"].clone();
    assert_eq!(
        agent.replace(&mut app, &id, "SELECT State")["data"]["applied"],
        true
    );
    app.active().editor.insert(" local");
    let edited = app.tab().editor.text();
    app.act(Action::ReviewAgentChange);
    key(&mut app, Char('u'));
    assert_eq!(app.tab().editor.text(), edited);
}

#[test]
fn tab_lock_blocks_even_allow_all_and_undo_stays_in_the_other_document() {
    let mut app = App::new();
    let mut agent = allow_all(&mut app);
    let history = app.history.len();
    let locked = app.current;
    app.active().editor = Editor::new("SELECT City");
    app.active().editor.select_all();
    let old = agent.call(&mut app, "current_sql")["data"]["edit_id"].clone();
    assert!(old.is_string());
    app.act(Action::Editor);
    key(&mut app, F(2));
    for _ in 0..3 {
        key(&mut app, Up);
    }
    key(&mut app, Enter);
    assert!(app.tab().agent_edits_locked);
    assert!(app.sharing_label().unwrap().contains("Edits locked"));
    for method in ["current_sql", "selection"] {
        let data = agent.call(&mut app, method);
        assert_eq!(data["data"]["text"], "SELECT City");
        assert!(data["data"].get("edit_id").is_none());
    }
    assert_eq!(
        agent.replace(&mut app, &old, "SELECT blocked")["error"],
        "edit_unavailable"
    );
    app.act(Action::New);
    app.active().editor = Editor::new("SELECT Other");
    let id = agent.call(&mut app, "current_sql")["data"]["edit_id"].clone();
    assert!(id.is_string());
    assert_eq!(
        agent.replace(&mut app, &id, "SELECT Region")["data"]["applied"],
        true
    );
    assert_eq!(app.tab().editor.text(), "SELECT Region");
    app.act(Action::Editor);
    app.input(Event::Key(KeyEvent::new(Char('z'), KeyModifiers::CONTROL)));
    assert_eq!(app.tab().editor.text(), "SELECT Other");
    assert!(!app.tab().editor.dirty());
    app.act(Action::Switch(locked));
    assert_eq!(app.tab().editor.text(), "SELECT City");
    assert!(app.tab().agent_edits_locked && !app.tab().editor.dirty());
    app.act(Action::EditorCommand(
        crate::editor::commands::Command::AgentLock,
    ));
    assert_eq!(
        agent.replace(&mut app, &old, "SELECT stale")["error"],
        "edit_unavailable"
    );
    let new = agent.call(&mut app, "current_sql")["data"]["edit_id"].clone();
    assert!(new.is_string() && new != old);
    assert_eq!(history, app.history.len());
    assert!(
        app.tabs
            .iter()
            .all(|t| t.query.run.is_none() && t.saving.is_none())
    );
}

#[test]
fn editing_one_word_preserves_file_endings_and_undo() {
    for mode in ["crlf", "mixed", "lf"] {
        for method in ["current_sql", "selection"] {
            for mask in [true, false] {
                for literal in [false, true] {
                    if mask && literal {
                        continue;
                    }
                    let dir = tempfile::tempdir().unwrap();
                    let path = dir.path().join("probe.sql");
                    let mut sql = String::new();
                    for (i, s) in [
                        "SELECT City,",
                        if literal { " N'Hello" } else { " County," },
                        if literal { "World' AS Val" } else { " Region" },
                        "FROM Places",
                        "WHERE City",
                        "IS NOT NULL",
                        ";",
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        if i != 0 {
                            sql.push_str(if mode == "lf" || (mode == "mixed" && i % 3 == 0) {
                                "\n"
                            } else {
                                "\r\n"
                            });
                        }
                        sql.push_str(s);
                    }
                    std::fs::write(&path, &sql).unwrap();
                    let mut app = App::new();
                    app.tabs[0] =
                        app.file_tab(app.tab().target, crate::files::load(path.clone()).unwrap());
                    assert_eq!(app.tab().editor.file_text(), sql);
                    let mut agent = Agent::connect(&mut app);
                    app.act(Action::Agents);
                    key(&mut app, Enter);
                    key(&mut app, Char('a'));
                    if !mask {
                        key(&mut app, Char('r'));
                    }
                    key(&mut app, Enter);
                    if method == "selection" {
                        app.active().editor.select_all();
                    }
                    let d = agent.call(&mut app, method);
                    let raw = d["data"]["text"].as_str().unwrap();
                    assert_eq!(raw, sql);
                    let changed = raw.replacen("City", "Town", 1);
                    let result = agent.replace(&mut app, &d["data"]["edit_id"], &changed);
                    assert_eq!(result["data"]["applied"], true);
                    let after = app.tab().editor.file_text();
                    assert_eq!(after, sql.replacen("City", "Town", 1));
                    assert_eq!(std::fs::read_to_string(path).unwrap(), sql);
                    assert!(app.history.is_empty() && app.tab().query.run.is_none());
                    app.act(Action::Editor);
                    app.input(Event::Key(KeyEvent::new(Char('z'), KeyModifiers::CONTROL)));
                    assert_eq!(app.tab().editor.file_text(), sql);
                }
            }
        }
    }
}

#[test]
fn masking_only_rejects_question_marks_that_could_stand_for_hidden_text() {
    // Hidden text was read, but the replacement contains no placeholder.
    let mut app = App::new();
    let mut agent = allow_all(&mut app);
    app.active().editor = Editor::new("SELECT City FROM Places WHERE Id = 42;");
    let read = agent.call(&mut app, "current_sql");
    let reply = agent.replace(
        &mut app,
        &read["data"]["edit_id"],
        "SELECT Region FROM Places;",
    );
    assert_eq!(reply["data"]["applied"], true);
    // Nothing was hidden, so a question mark is ordinary text.
    app.active().editor = Editor::new("SELECT City FROM Places;");
    let read = agent.call(&mut app, "current_sql");
    let reply = agent.replace(&mut app, &read["data"]["edit_id"], "SELECT 'Why?';");
    assert_eq!(reply["data"]["applied"], true);
}

#[test]
fn a_live_selection_blocks_editor_sql_for_other_sessions_only() {
    let mut app = App::new();
    let _agents = [Agent::connect(&mut app), Agent::connect(&mut app)];
    let live = app.agents.clients[0].number;
    app.agents.live = Some(live);
    for (i, sql, after) in [(1, false, Some(live)), (0, true, None)] {
        app.act(Action::Agents);
        app.agents
            .begin_access(i, &app.sources, &app.tabs[app.current], false);
        settle(&mut app);
        key(&mut app, Char('a'));
        let grant = &app.agents.access.as_ref().unwrap().grant;
        assert_eq!(grant.bits & (SQL | EDIT | SELECTION) != 0, sql);
        assert!(grant.allows(RESULTS));
        key(&mut app, Enter);
        // A session grant replaces that recipient's own live selection.
        assert_eq!(app.agents.live, after);
    }
}

#[test]
fn removing_all_access_also_withdraws_the_shared_snapshot() {
    let mut app = App::new();
    let _agent = allow_all(&mut app);
    for (choice, kept) in [('a', true), ('N', false)] {
        app.agents.clients[0].shared = Some(crate::collab::Snapshot::new(
            Instant::now(),
            "snapshot".into(),
        ));
        app.act(Action::Agents);
        app.agents
            .begin_access(0, &app.sources, &app.tabs[app.current], false);
        settle(&mut app);
        key(&mut app, Char(choice));
        key(&mut app, Enter);
        assert!(app.agents.access.is_none());
        assert_eq!(app.agents.clients[0].shared.is_some(), kept, "{choice}");
    }
}

#[test]
fn error_sharing_checks_the_run_recipient_scope_and_mask_through_delivery() {
    use crate::tests::{message_fixture, paint};
    let mut app = message_fixture();
    let mut agent = Agent::connect(&mut app);
    let scope = Scope::current(&app.sources, app.tab()).unwrap();
    let grant = |bits| Grant {
        scope: scope.clone(),
        bits,
        mask: true,
    };
    app.agents.clients[0].database.apply(grant(SQL));
    key(&mut app, Char('a'));
    key(&mut app, Enter);
    assert!(paint(&mut app, 80, 24).contains("No access to this run"));
    app.agents.clients[0].database.apply(grant(MESSAGES));
    key(&mut app, Enter);
    assert!(paint(&mut app, 80, 24).contains("No access to this run"));
    let p = &app.sources[0].profile;
    let origin = radverk::db::execution::Origin::new(p, &p.database);
    app.active().query.origin = Some(Box::new(origin));
    key(&mut app, Enter);
    key(&mut app, Char('1'));
    assert!(paint(&mut app, 80, 24).contains("Submitted SQL unavailable"));
    key(&mut app, Esc);
    key(&mut app, Esc);
    app.agents.clients[0].database.apply(grant(MESSAGES | SQL));
    key(&mut app, Char('a'));
    key(&mut app, Enter);
    key(&mut app, Char('1'));
    key(&mut app, Char('r'));
    let page = paint(&mut app, 80, 24);
    assert!(
        page.contains("Masking required") && !page.contains("submitted-secret"),
        "{page}"
    );
    app.input(Event::Key(KeyEvent::new(Char('s'), KeyModifiers::CONTROL)));
    assert!(app.agents.clients[0].shared.is_some());
    app.active().query.database = Some("different".into());
    assert_eq!(agent.call(&mut app, "context")["error"], "not_shared");
    assert!(app.agents.clients[0].shared.is_none());
}

#[test]
fn plan_pair_requires_preview_and_only_reaches_one_rex_session() {
    use crate::tests::{message_fixture, paint};
    let mut app = message_fixture();
    let mut first = Agent::connect(&mut app);
    let mut other = Agent::connect(&mut app);
    app.share_pair("Plan A and B".into());
    key(&mut app, Down);
    key(&mut app, Enter);
    let share = Event::Key(KeyEvent::new(Char('s'), KeyModifiers::CONTROL));
    app.input(share.clone());
    assert_eq!(other.call(&mut app, "context")["error"], "not_shared");
    key(&mut app, Char('1'));
    key(&mut app, Char('3'));
    let page = paint(&mut app, 80, 24);
    assert!(
        page.contains("Plan A and B") && !page.contains("submitted-secret"),
        "{page}"
    );
    app.input(share);
    assert_eq!(first.call(&mut app, "context")["error"], "not_shared");
    assert_eq!(
        other.call(&mut app, "context")["data"]["text"],
        "Plan A and B"
    );
    key(&mut app, Char('r'));
    assert_eq!(other.call(&mut app, "context")["error"], "not_shared");
}

#[test]
fn selected_operator_requires_plan_access_through_delivery() {
    let mut app = App::new();
    let mut agent = Agent::connect(&mut app);
    let mut other = Agent::connect(&mut app);
    app.share_plan("Selected operator: Sort".into(), true);
    key(&mut app, Enter);
    assert!(crate::tests::paint(&mut app, 80, 24).contains("Plan access required"));
    let scope = Scope::current(&app.sources, app.tab()).unwrap();
    app.agents.clients[0].database.apply(Grant {
        scope,
        bits: PLAN,
        mask: true,
    });
    key(&mut app, Enter);
    assert!(crate::tests::paint(&mut app, 80, 24).contains("Selected operator only"));
    app.input(Event::Key(KeyEvent::new(Char('s'), KeyModifiers::CONTROL)));
    assert_eq!(other.call(&mut app, "context")["error"], "not_shared");
    assert_eq!(
        agent.call(&mut app, "context")["data"]["text"],
        "Selected operator: Sort"
    );
    app.agents.clients[0].database.revoke();
    assert_eq!(agent.call(&mut app, "context")["error"], "not_shared");
}

#[test]
fn one_time_footer_opens_the_displayed_session_even_with_another_draft_grant() {
    for (width, height, keyboard) in [
        (80, 24, false),
        (132, 40, false),
        (80, 24, true),
        (132, 40, true),
    ] {
        let mut app = App::new();
        let _drafts = Agent::connect(&mut app);
        let mut editor = Agent::connect(&mut app);
        app.active().editor = Editor::new("SELECT City");
        app.active().editor.select_all();
        app.act(Action::Agents);
        key(&mut app, Home);
        key(&mut app, Enter);
        key(&mut app, Char('n'));
        key(&mut app, Char('d'));
        key(&mut app, Enter);
        assert!(app.sharing_label().unwrap().contains("#1 Codex"));
        app.act(Action::Agents);
        key(&mut app, End);
        key(&mut app, Char('e'));
        key(&mut app, Char('y'));
        let id = editor.call(&mut app, "selection")["data"]["edit_id"].clone();
        assert!(id.is_string());
        let screen = crate::tests::paint(&mut app, width, height);
        assert!(screen.contains("EDIT once → #2 Rex Codex"), "{screen}");
        let indicator = app.manage_agent_action();
        if keyboard {
            app.input(Event::Key(KeyEvent::new(Char('e'), KeyModifiers::CONTROL)));
            key(&mut app, Char('1'));
            key(&mut app, End);
            key(&mut app, Enter);
        } else {
            click_indicator(&mut app);
        }
        assert!(app.agents.edit.is_none());
        assert_eq!(app.agents.access.as_ref().map(|a| a.client), Some(2));
        key(&mut app, Esc);
        assert!(editor.replace(&mut app, &id, "SELECT Name")["error"].is_string());
        assert_eq!(app.tab().editor.text(), "SELECT City");

        key(&mut app, Esc);
        // A click already queued when the editor leaves must not select the other agent.
        app.agents.disconnect(1);
        app.act(indicator);
        assert!(app.agents.access.is_none());
        assert_eq!(app.agents.panel.message, "Session disconnected.");
    }
}

#[test]
#[ignore = "scripts/manual/check.py runs these in an isolated process"]
fn manual_frames_once() {
    crate::tests::manual_frames::isolated();

    use crate::tests::manual_frames::snap;
    let mut app = App::new();
    app.input(Event::Resize(120, 40));
    app.focus(crate::app::Pane::Editor);
    let _drafts = Agent::connect(&mut app);
    let mut editor = Agent::connect(&mut app);
    app.active().editor = Editor::new("SELECT City FROM dbo.Users;");
    app.active().editor.select_all();
    app.act(Action::Agents);
    key(&mut app, Home);
    key(&mut app, Enter);
    key(&mut app, Char('n'));
    key(&mut app, Char('d'));
    key(&mut app, Enter);
    assert!(app.sharing_label().unwrap().contains("#1 Codex"));
    app.act(Action::Agents);
    key(&mut app, End);
    snap(&mut app, "once-1");
    key(&mut app, Char('e'));
    snap(&mut app, "once-2");
    key(&mut app, Char('y'));
    let id = editor.call(&mut app, "selection")["data"]["edit_id"].clone();
    assert!(id.is_string());

    snap(&mut app, "once-3");
    click_indicator(&mut app);
    assert_eq!(app.agents.access.as_ref().map(|a| a.client), Some(2));
    assert!(app.agents.edit.is_none());
    snap(&mut app, "once-4");
}
