use super::*;
use crate::{
    app::{Action, Dialog},
    editor::Editor,
};
use crossterm::event::{
    Event,
    KeyCode::{self, *},
    KeyEvent, KeyModifiers as Mods,
};
use radverk::storage::Environment;
use radverk::{
    agent::policy::{self, Access},
    storage::{Profile, Profiles},
};
use ratatui::{Terminal, backend::TestBackend};
use std::{
    env, fs,
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};

fn paint(app: &mut App) -> String {
    let mut term = Terminal::new(TestBackend::new(80, 24)).unwrap();
    term.draw(|f| crate::ui::draw(f, app)).unwrap();
    term.backend()
        .buffer()
        .content
        .iter()
        .map(|cell| cell.symbol())
        .collect()
}
fn key(app: &mut App, key: KeyCode) {
    app.input(Event::Key(KeyEvent::new(key, Mods::NONE)))
}
fn ctrl(app: &mut App, c: char) {
    app.input(Event::Key(KeyEvent::new(Char(c), Mods::CONTROL)))
}
fn until(app: &mut App, mut ready: impl FnMut(&mut App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        app.poll_agents();
        if ready(app) {
            return;
        }
        assert!(Instant::now() < deadline, "timed out waiting for TUI");
        std::thread::sleep(Duration::from_millis(5))
    }
}
fn request(app: &mut App, peer: &Peer, mut msg: Value) -> Value {
    msg["request"] = "rpc".into();
    if msg["type"] == "replace" && msg.get("deadline_ms").is_none() {
        msg["deadline_ms"] = json!(wire::monotonic_ms().unwrap() + 5000);
    }
    peer.send(msg).unwrap();
    let mut reply = None;
    until(app, |_| {
        reply = peer.receive().unwrap();
        reply.is_some()
    });
    let reply = reply.unwrap();
    assert_eq!(reply["request"], "rpc");
    reply
}
fn pair(app: &mut App, name: &str) -> Peer {
    app.agents.invite();
    let peer = wire::connect(app.agents.invite.as_ref().unwrap().1.code()).unwrap();
    assert_eq!(
        request(app, &peer, json!({"type":"pair","origin":name}))["data"]["paired"],
        true
    );
    peer
}

#[test]
fn sharing_is_scoped_revocable_and_visible_at_80x24() {
    let mut app = App::new();
    app.active().editor = Editor::new("SELECT 'secret-marker' FROM dbo.Invoices");
    app.active()
        .editor
        .key(KeyEvent::new(Char('a'), Mods::CONTROL));
    app.act(Action::Agents);
    let first = pair(&mut app, "first");
    let other = pair(&mut app, "other");
    let screen = paint(&mut app);
    assert!(screen.contains("#1 MCP · first") && screen.contains("#2 MCP · other"));
    key(&mut app, Char('s'));
    key(&mut app, Char('1'));
    let preview = paint(&mut app);
    assert!(preview.contains("SELECT ? FROM dbo.Invoices") && !preview.contains("secret-marker"));
    ctrl(&mut app, 's');
    let get = json!({"type":"context"});
    let content = request(&mut app, &first, get.clone());
    assert_eq!(
        content["data"]["text"],
        "Selected SQL (masked)\nSELECT ? FROM dbo.Invoices"
    );
    assert_eq!(
        request(&mut app, &other, get.clone())["error"],
        "not_shared"
    );
    key(&mut app, Char('r'));
    assert_eq!(
        request(&mut app, &first, get.clone())["error"],
        "not_shared"
    );
    app.agents.clients[0].shared = Some(crate::collab::Snapshot::new(
        Instant::now() - SHARE,
        "expired".into(),
    ));
    assert_eq!(request(&mut app, &first, get)["error"], "not_shared");

    first
        .send(json!({"type":"start","operation":"a","tool":"query","sql":"private-marker"}))
        .unwrap();
    until(&mut app, |app| !app.agents.activity.is_empty());
    key(&mut app, Char('2'));
    key(&mut app, Char('c'));
    let screen = paint(&mut app);
    assert!(screen.contains("cancel requested") && !screen.contains("private-marker"));
    until(&mut app, |_| {
        first
            .receive()
            .unwrap()
            .is_some_and(|v| v == json!({"type":"cancel","operation":"a"}))
    });
    first
        .send(json!({"type":"finish","operation":"a","status":"cancelled"}))
        .unwrap();
    until(&mut app, |app| app.agents.activity[0].duration.is_some());
    assert!(paint(&mut app).contains("cancelled"));
    key(&mut app, Char('1'));
    key(&mut app, Char('d'));
    assert_eq!(app.agents.clients.len(), 1);
    drop(first);
    until(&mut app, |app| app.agents.clients.is_empty());
}

static LOGINS: AtomicUsize = AtomicUsize::new(0);

#[test]
fn review_binds_target_and_draft_without_replaying() {
    // Isolate actual config, grant, receipt and audit paths from parallel tests.
    if env::var_os("RADVERK_REVIEW_CHILD").is_none() {
        let dir = tempfile::tempdir().unwrap();
        let status = Command::new(env::current_exe().unwrap())
            .env("RADVERK_REVIEW_CHILD", "yes")
            .env("RADVERK_CONFIG_DIR", dir.path())
            .env("HOME", dir.path())
            .env_remove("XDG_CONFIG_HOME")
            .args([
                "--exact",
                "collab::tests::review_binds_target_and_draft_without_replaying",
            ])
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let profile = Profile::import(
        "billing".into(),
        Environment::Prod,
        String::new(),
        "Server=localhost;Database=Billing;UID=reader;Pwd=placeholder",
    )
    .unwrap()
    .0;
    let settings = Profiles {
        profiles: vec![profile.clone()],
        ..Default::default()
    };
    let path = Profiles::path().unwrap();
    assert!(!path.exists());
    fs::write(&path, toml::to_string(&settings).unwrap()).unwrap();
    let grant = || {
        let grants = path.with_file_name("agent-access.toml");
        let text = format!(
            "[{}]\naccess = 'metadata'\ntarget = '{}'\n",
            profile.id,
            policy::target(&profile).unwrap()
        );
        let file = tempfile::NamedTempFile::new_in(path.parent().unwrap()).unwrap();
        fs::write(file.path(), text).unwrap();
        file.persist(grants).unwrap();
    };
    grant();
    let mut source = Source::new(profile.clone());
    source.login = |_| {
        LOGINS.fetch_add(1, Ordering::SeqCst);
        Err("Offline test login".into())
    };
    let mut app = App::new();
    app.sources = vec![source];
    app.tabs = vec![app.blank(0, "Original", "SELECT 'unrelated'")];
    app.target = 0;
    app.act(Action::Agents);
    let peer = pair(&mut app, "helper");
    let submit = |id: &str| json!({"type":"propose","id":id,"profile":"billing","fingerprint":policy::target(&profile).unwrap(),"sql":"CREATE INDEX IX_Foo ON dbo.T(Id)","explanation":"test reason"});
    let status = |app: &mut App, id: &str| {
        request(app, &peer, json!({"type":"status","id":id}))["data"]["status"].clone()
    };
    key(&mut app, Esc);
    app.act(Action::Editor);
    let original = app.tab().editor.text();
    let original_id = app.tab().id;
    assert_eq!(
        request(&mut app, &peer, submit("reject"))["data"]["status"],
        "pending"
    );
    assert!(app.editing && app.dialog.is_none() && app.tab().id == original_id);
    request(&mut app, &peer, json!({"type":"draft","sql":"SELECT 48"}));
    assert!(app.editing && app.dialog.is_none() && app.tab().editor.text() == original);
    assert_eq!(app.tab().id, original_id);
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.agents.pending_count(), 2);
    app.act(Action::AgentInbox);
    let screen = paint(&mut app);
    assert!(
        screen.contains("Inbox (2 pending)") && screen.contains("Draft ·"),
        "{screen}"
    );
    key(&mut app, Enter);
    assert_eq!(app.tabs.len(), 2);
    assert_eq!(app.tabs[0].editor.text(), original);
    assert!(
        app.tab().editor.dirty()
            && app.tab().file.is_none()
            && app.tab().saving.is_none()
            && app.tab().last_sql.is_empty()
            && app.tab().editor.text() == "SELECT 48"
    );
    assert_eq!(app.agents.pending_count(), 1);
    app.act(Action::Close);
    if app.dialog.is_some() {
        key(&mut app, Char('y'));
    }
    app.act(Action::Agents);
    key(&mut app, Char('3'));
    key(&mut app, Enter);
    let screen = paint(&mut app);
    for expected in [
        "helper",
        "reject",
        "test reason",
        "localhost",
        "Billing",
        "CREATE INDEX",
    ] {
        assert!(screen.contains(expected), "{screen}");
    }
    key(&mut app, Char('x'));
    assert_eq!(
        request(&mut app, &peer, submit("reject"))["data"]["status"],
        "rejected"
    );
    let mut changed = submit("reject");
    changed["sql"] = "other".into();
    assert_eq!(request(&mut app, &peer, changed)["error"], "conflict");
    request(&mut app, &peer, submit("edit"));
    key(&mut app, End);
    key(&mut app, Enter);
    key(&mut app, Char('e'));
    assert!(paint(&mut app).contains("Editing draft"));
    ctrl(&mut app, 'a');
    app.input(Event::Paste("CREATE INDEX IX_Bar ON dbo.T(Id)".into()));
    ctrl(&mut app, 's');
    key(&mut app, F(9));
    assert!(paint(&mut app).contains("Estimated plan"));
    key(&mut app, Esc);
    assert_eq!(status(&mut app, "edit"), "pending");
    app.act(Action::Agents);
    key(&mut app, Enter);
    key(&mut app, F(5));
    let screen = paint(&mut app);
    assert!(screen.contains("PROD") && screen.contains("IX_Bar"));
    app.active().query.database = Some("Elsewhere".into());
    key(&mut app, Char('y'));
    assert_eq!(status(&mut app, "edit"), "pending");
    app.active().query.database = None;
    app.review_proposal(1, radverk::db::execution::Mode::Run)
        .unwrap();
    paint(&mut app);
    app.agents.proposals[1].sql.push(';');
    key(&mut app, Char('y'));
    assert_eq!(status(&mut app, "edit"), "pending");
    app.review_proposal(1, radverk::db::execution::Mode::Run)
        .unwrap();
    paint(&mut app);
    policy::set(&profile, Access::Off).unwrap();
    key(&mut app, Char('y'));
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(LOGINS.load(Ordering::SeqCst), 0);
    grant();
    app.review_proposal(1, radverk::db::execution::Mode::Run)
        .unwrap();
    paint(&mut app);
    key(&mut app, Char('y'));
    assert_eq!(app.tabs.len(), 2);
    assert_eq!(app.tab().last_sql, "CREATE INDEX IX_Bar ON dbo.T(Id);");
    assert_eq!(app.tabs[0].editor.text(), "SELECT 'unrelated'");
    until(&mut app, |app| {
        app.tick();
        app.tab().query.run.is_none()
    });
    assert_eq!(status(&mut app, "edit"), "failed");
    assert!(
        app.review_proposal(1, radverk::db::execution::Mode::Run)
            .is_err()
    );
    request(&mut app, &peer, submit("expire"));
    app.agents.proposals[2].created -= Duration::from_secs(901);
    assert_eq!(status(&mut app, "expire"), "expired");
    let mut long = submit("long");
    long["sql"] = format!("{}DROP TABLE hidden", "-- more\n".repeat(30)).into();
    request(&mut app, &peer, long);
    app.review_proposal(3, radverk::db::execution::Mode::Run)
        .unwrap();
    assert!(!paint(&mut app).contains("DROP TABLE"));
    key(&mut app, Char('y'));
    assert!(matches!(app.dialog, Some(Dialog::Approve(_))));
    key(&mut app, End);
    assert!(paint(&mut app).contains("DROP TABLE"));
    key(&mut app, Esc);
    request(&mut app, &peer, submit("lost"));
    // Simulate the worker after dispatch. Losing the agent is independent
    // of losing the SQL connection and must never retry an approved run.
    request(&mut app, &peer, submit("inflight"));
    app.agents.proposals[5].authorize(false).unwrap();
    let mut result = app.blank(0, "Agent result", "");
    app.agents.proposals[5].run = Some(result.id);
    assert_eq!(status(&mut app, "inflight"), "running");
    drop(peer);
    until(&mut app, |app| app.agents.clients.is_empty());
    assert_eq!(app.agents.proposals[3].state, State::Expired);
    assert_eq!(app.agents.proposals[4].state, State::Expired);
    assert_eq!(app.agents.proposals[5].state, State::Running);
    result.status = crate::app::Status::Disconnected;
    app.agents.finished(&result);
    assert_eq!(app.agents.proposals[5].state, State::Unknown);
    let peer = pair(&mut app, "helper");
    assert_eq!(
        request(&mut app, &peer, submit("edit"))["data"]["status"],
        "failed"
    );
    assert_eq!(
        request(&mut app, &peer, submit("inflight"))["data"]["status"],
        "unknown"
    );
    request(&mut app, &peer, submit("done"));
    app.agents.proposals[6].authorize(false).unwrap();
    app.agents.proposals[6].run = Some(result.id);
    result.status = crate::app::Status::Done;
    app.agents.finished(&result);
    assert_eq!(
        request(&mut app, &peer, submit("done"))["data"]["status"],
        "completed"
    );
    app.agents.proposals.clear();
    assert_eq!(
        request(&mut app, &peer, submit("edit"))["data"]["status"],
        "unknown"
    );
    assert_eq!(LOGINS.load(Ordering::SeqCst), 1);
    let audit = fs::read_to_string(
        Profiles::path()
            .unwrap()
            .with_file_name("agent-audit.jsonl"),
    )
    .unwrap();
    assert!(!audit.contains("IX_") && !audit.contains("test reason"));
    assert!(matches!(app.dialog, None | Some(Dialog::Agents(()))));
}

#[test]
fn live_selection_tracks_the_active_editor_and_only_the_confirmed_peer() {
    let mut app = App::new();
    let sql = "SELECT N'Malmö 🌿';\r\n".repeat(45);
    app.active().editor = Editor::new(&format!("{sql}-- outside"));
    assert!(
        app.active()
            .editor
            .select_statement(0..sql.replace('\r', "").chars().count())
    );
    app.act(Action::Agents);
    let first = pair(&mut app, "Codex");
    let other = pair(&mut app, "Codex");
    let get = |a: &mut App, peer: &Peer| request(a, peer, json!({"type":"selection"}));
    assert_eq!(get(&mut app, &first)["error"], "not_shared");
    key(&mut app, Char('l'));
    assert!(paint(&mut app).contains("unmasked selections"));
    key(&mut app, Esc);
    assert_eq!(get(&mut app, &first)["error"], "not_shared");
    key(&mut app, Char('l'));
    paint(&mut app);
    key(&mut app, Char('y'));
    key(&mut app, Esc);
    assert!(paint(&mut app).contains("LIVE selection → #1 MCP · Codex"));
    app.input(Event::FocusLost);
    assert_eq!(get(&mut app, &first)["data"], json!({"text":sql}));
    assert_eq!(get(&mut app, &other)["error"], "not_shared");
    assert_eq!(
        request(&mut app, &first, json!({"type":"context"}))["error"],
        "not_shared"
    );
    app.act(Action::Switch(1));
    assert_eq!(get(&mut app, &first)["data"], json!({"text":""}));
    app.active().editor = Editor::new("one two");
    app.active().editor.click(7, 0, false);
    app.active().editor.click(4, 0, true);
    assert_eq!(get(&mut app, &first)["data"]["text"], "two");
    app.active().editor.click(0, 0, false);
    assert_eq!(get(&mut app, &first)["data"]["text"], "");
    app.active().editor = Editor::new(&"å".repeat(32769));
    assert!(app.active().editor.select_statement(0..32769));
    assert_eq!(get(&mut app, &first)["error"], "selection_too_large");
    app.act(Action::Agents);
    key(&mut app, Char('r'));
    assert_eq!(get(&mut app, &first)["error"], "not_shared");
    key(&mut app, Char('l'));
    paint(&mut app);
    key(&mut app, Char('y'));
    key(&mut app, Esc);
    drop(first);
    until(&mut app, |a| a.agents.live.is_none());
    assert!(!paint(&mut app).contains("LIVE selection"));
    assert_eq!(get(&mut app, &other)["error"], "not_shared");
}

#[test]
fn draft_requires_local_open_and_leaves_existing_tabs_and_execution_alone() {
    let mut app = App::new();
    let peer = pair(&mut app, "one");
    let original = app.tab().editor.text();
    let target = app.tab().target;
    let tabs = app.tabs.len();
    app.select_target(0);
    let draft = json!({"type":"draft","sql":"SELECT N'å';"});
    let bad = json!({"type":"draft","sql":"SELECT 1\u{202e}"});
    assert_eq!(request(&mut app, &peer, bad)["error"], "invalid_input");
    assert_eq!(
        request(&mut app, &peer, draft.clone())["data"],
        json!({"pending":true})
    );
    assert_eq!(request(&mut app, &peer, draft.clone())["error"], "busy");
    assert_eq!(app.tabs.len(), tabs);
    app.act(Action::Agents);
    assert!(paint(&mut app).contains("Open draft"));
    key(&mut app, Char('x'));
    key(&mut app, Char('o'));
    assert_eq!(app.tabs.len(), tabs);
    request(&mut app, &peer, draft);
    key(&mut app, Char('o'));
    assert_eq!(app.tabs.len(), tabs + 1);
    assert_eq!(app.tabs[0].editor.text(), original);
    assert_eq!(app.tab().target, target);
    assert_eq!(app.tab().editor.text(), "SELECT N'å';");
    assert!(app.tab().editor.dirty());
    assert!(
        app.tab().job.is_none() && app.tab().query.run.is_none() && app.tab().last_sql.is_empty()
    );
    assert!(!app.tab().sqlcmd);
}

fn allow_edit(app: &mut App, peer: &Peer) -> String {
    app.act(Action::Agents);
    key(app, Char('e'));
    assert!(paint(app).contains("Allow one direct edit?"));
    key(app, Char('y'));
    assert!(app.dialog.is_none());
    assert!(paint(app).contains("EDIT once"));
    app.input(Event::FocusLost);
    let response = request(app, peer, json!({"type":"selection"}));
    assert_eq!(
        response["data"]["text"],
        app.tab().editor.selected().unwrap()
    );
    response["data"]["edit_id"].as_str().unwrap().to_string()
}

#[test]
fn one_edit_is_scoped_to_the_selection_and_undoes_in_one_step() {
    let mut app = App::new();
    let first = pair(&mut app, "one");
    let other = pair(&mut app, "one");
    let before = "SELECT old\r\nFROM dbo.Users;";
    app.active().editor = Editor::new(before);
    app.active().editor.click(7, 0, false);
    app.active().editor.click(10, 0, true);
    let last = app.tab().last_sql.clone();
    let id = allow_edit(&mut app, &first);
    let replacement = json!({"type":"replace","edit_id":id,"sql":"N'Å🌿',\n    City"});
    assert_eq!(
        request(&mut app, &other, json!({"type":"selection"}))["error"],
        "not_shared"
    );
    assert_eq!(
        request(&mut app, &other, replacement.clone())["error"],
        "edit_unavailable"
    );
    assert_eq!(
        request(
            &mut app,
            &first,
            json!({"type":"replace","edit_id":id,"sql":"bad\u{202e}"})
        )["error"],
        INVALID
    );
    assert_eq!(
        request(&mut app, &first, replacement.clone())["data"],
        json!({"applied":true})
    );
    assert_eq!(
        app.tab().editor.file_text(),
        "SELECT N'Å🌿',\n    City\r\nFROM dbo.Users;"
    );
    assert!(app.tab().editor.dirty());
    assert_eq!(app.tab().last_sql, last);
    assert!(app.history.is_empty() && app.tab().saving.is_none() && app.tab().query.run.is_none());
    assert_eq!(
        request(&mut app, &first, replacement)["error"],
        "edit_unavailable"
    );
    assert_eq!(
        request(&mut app, &first, json!({"type":"selection"}))["error"],
        "not_shared"
    );
    ctrl(&mut app, 'z');
    assert_eq!(app.tab().editor.file_text(), before);
}

#[test]
fn edit_rejects_stale_requests_after_local_input_tab_switch_or_disconnect() {
    let mut app = App::new();
    let peer = pair(&mut app, "one");
    app.active().editor = Editor::new("SELECT 1");
    app.act(Action::Agents);
    key(&mut app, Char('e'));
    assert!(paint(&mut app).contains("Select SQL"));
    key(&mut app, Esc);
    assert!(app.active().editor.select_statement(0..8));
    let old = allow_edit(&mut app, &peer);
    let change = json!({"type":"replace","sql":"SELECT 2","edit_id":old});
    key(&mut app, Left);
    assert_eq!(
        request(&mut app, &peer, change.clone())["error"],
        "edit_unavailable"
    );
    assert!(app.active().editor.select_statement(0..8));
    let new = allow_edit(&mut app, &peer);
    assert_ne!(old, new);
    assert_eq!(
        request(&mut app, &peer, change)["error"],
        "edit_unavailable"
    );
    app.act(Action::Switch(1));
    let change = json!({"type":"replace","sql":"SELECT 2","edit_id":new});
    assert_eq!(
        request(&mut app, &peer, change)["error"],
        "edit_unavailable"
    );
    app.act(Action::Switch(0));
    assert_eq!(app.tab().editor.text(), "SELECT 1");
    allow_edit(&mut app, &peer);
    drop(peer);
    until(&mut app, |a| a.agents.clients.is_empty());
    assert!(app.agents.edit.is_none());
}

#[test]
fn only_the_latest_read_can_apply_an_approved_edit_and_reads_do_not_extend_it() {
    let mut app = App::new();
    let peer = pair(&mut app, "one");
    app.active().editor = Editor::new("SELECT old");
    app.active().editor.select_all();
    app.act(Action::Agents);
    key(&mut app, Char('e'));
    key(&mut app, Char('y'));
    let replace = |a: &mut App, id: Value| {
        request(
            a,
            &peer,
            json!({"type":"replace","edit_id":id,"sql":"SELECT new"}),
        )
    };
    assert_eq!(replace(&mut app, Value::Null)["error"], "edit_unavailable");
    let read = |a: &mut App| request(a, &peer, json!({"type":"selection"}));
    let first = read(&mut app)["data"]["edit_id"].clone();
    assert!(first.is_string());
    let approved = app.agents.edit.as_ref().unwrap().created;
    let latest = read(&mut app)["data"]["edit_id"].clone();
    assert!(latest.is_string() && latest != first);
    assert_eq!(app.agents.edit.as_ref().unwrap().created, approved);
    assert_eq!(replace(&mut app, first)["error"], "edit_unavailable");
    app.agents.edit.as_mut().unwrap().created = Instant::now() - SHARE;
    assert_eq!(replace(&mut app, latest)["error"], "edit_unavailable");
    assert_eq!(read(&mut app)["error"], "not_shared");
    assert!(!app.tab().editor.dirty());
}

#[test]
fn one_time_edit_rechecks_target_document_revision_and_range() {
    for change in [
        "profile", "retired", "database", "document", "revision", "range", "tab", "revoke",
    ] {
        let mut app = crate::tests::query_fixture("DEV");
        let peer = pair(&mut app, "one");
        app.active().editor = Editor::new("SELECT old");
        app.active().editor.select_all();
        let id = allow_edit(&mut app, &peer);
        match change {
            "profile" => app.sources[0].profile.id = uuid::Uuid::new_v4().to_string(),
            "retired" => app.sources[0].retired = true,
            "database" => app.active().query.database = Some("Other".into()),
            "document" => {
                app.active().editor = Editor::new("SELECT old");
                app.active().editor.select_all();
            }
            "revision" => {
                app.active().editor.insert("SELECT new");
                app.active().editor.select_all();
            }
            "range" => app.active().editor.click(7, 0, true),
            "tab" => {
                let other = app.blank(0, "Other", "SELECT old");
                app.tabs.push(other);
                app.act(Action::Switch(1));
                app.act(Action::Switch(0));
            }
            "revoke" => {
                app.act(Action::Agents);
                key(&mut app, Char('r'));
                key(&mut app, Esc);
            }
            _ => unreachable!(),
        }
        let before = app.tab().editor.file_text();
        let reply = request(
            &mut app,
            &peer,
            json!({"type":"replace","edit_id":id,"sql":"unexpected"}),
        );
        assert_eq!(reply["error"], "edit_unavailable", "{change}");
        assert_eq!(app.tab().editor.file_text(), before);
        assert!(app.agents.edit.is_none());
    }
}

#[test]
fn a_disconnected_client_cannot_apply_a_queued_edit() {
    let mut app = App::new();
    app.active().editor = Editor::new("SELECT old");
    app.active().editor.select_all();
    let (peer, tx, mut rx) = wire::Peer::channels();
    app.agents.add_client(peer, "one".into());
    app.act(Action::Agents);
    key(&mut app, Char('e'));
    key(&mut app, Char('y'));
    tx.try_send(json!({"request":"read","type":"selection"}))
        .unwrap();
    app.poll_agents();
    let reply: Value = serde_json::from_slice(&rx.try_recv().unwrap()).unwrap();
    let id = &reply["data"]["edit_id"];
    assert!(id.is_string());
    tx.try_send(json!({"request":"write","type":"replace","edit_id":id,"sql":"SELECT new"}))
        .unwrap();
    drop(rx);
    drop(tx);
    app.poll_agents();
    assert!(app.agents.clients.is_empty() && app.agents.edit.is_none());
    assert_eq!(app.tab().editor.file_text(), "SELECT old");
}

#[test]
fn reversed_multiline_edit_preserves_file_history_and_execution() {
    static ATTEMPTS: AtomicUsize = AtomicUsize::new(0);
    let mut app = crate::tests::query_fixture("DEV");
    app.sources[0].login = |_| {
        ATTEMPTS.fetch_add(1, Ordering::SeqCst);
        Err("Unexpected connection".into())
    };
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("test.sql");
    let before = "-- do not share\nSELECT Åre,\r\nCity\nFROM Places;\r\n";
    fs::write(&path, before).unwrap();
    app.active().file = Some(crate::files::load(path.clone()).unwrap());
    app.active().editor = Editor::new(before);
    app.active().last_sql = "SELECT previous".into();
    app.remember();
    let history = serde_json::to_vec(&app.history).unwrap();
    let attempts = ATTEMPTS.load(Ordering::SeqCst);
    let unchanged = |app: &App| {
        assert_eq!(fs::read(&path).unwrap(), before.as_bytes());
        assert_eq!(serde_json::to_vec(&app.history).unwrap(), history);
        assert_eq!(ATTEMPTS.load(Ordering::SeqCst), attempts);
        assert_eq!(app.tab().last_sql, "SELECT previous");
        assert!(app.tab().saving.is_none() && app.tab().query.session.is_none());
        assert!(app.tab().query.run.is_none() && app.tab().job.is_none());
    };
    app.active().editor.click(4, 2, false);
    app.active().editor.click(7, 1, true);
    assert_eq!(app.tab().editor.selected().unwrap(), "Åre,\r\nCity");
    let peer = pair(&mut app, "one");
    let id = allow_edit(&mut app, &peer);
    unchanged(&app);
    let result = request(
        &mut app,
        &peer,
        json!({"type":"replace","edit_id":id,"sql":"Region,\nN'🌿'"}),
    );
    assert_eq!(result["data"]["applied"], true);
    assert_eq!(
        app.tab().editor.file_text(),
        "-- do not share\nSELECT Region,\nN'🌿'\nFROM Places;\r\n"
    );
    unchanged(&app);
    ctrl(&mut app, 'z');
    assert_eq!(app.tab().editor.file_text(), before);
    assert!(!app.tab().editor.dirty());
    unchanged(&app);
}

#[test]
fn expired_mcp_request_cannot_spend_a_current_edit_id() {
    let mut app = App::new();
    let peer = pair(&mut app, "one");
    app.active().editor = Editor::new("SELECT old");
    app.active().editor.select_all();
    let id = allow_edit(&mut app, &peer);
    let expired = json!({"type":"replace","edit_id":id,"sql":"SELECT late","deadline_ms":1});
    let reply = request(&mut app, &peer, expired);
    assert_eq!(app.tab().editor.text(), "SELECT old");
    assert_eq!(reply["error"], "cancelled");
    assert!(app.agents.edit.is_none());
}

#[test]
fn exit_review_pauses_requests_and_escape_resumes_the_same_peer() {
    let mut app = App::new();
    let peer = pair(&mut app, "pause");
    let draft = json!({"type":"draft","sql":"SELECT 1;"});
    app.act(Action::Quit);
    assert!(matches!(app.dialog, Some(Dialog::Discard(true))));
    assert_eq!(request(&mut app, &peer, draft.clone())["error"], "busy");
    key(&mut app, Esc);
    assert_eq!(
        request(&mut app, &peer, draft)["data"],
        json!({"pending":true})
    );
    assert!(!app.quit && app.history.is_empty());
}

#[test]
fn local_activity_undo_preserves_newer_edits_and_never_executes() {
    for changed in [false, true] {
        let mut app = App::new();
        let agent = pair(&mut app, "helper");
        app.active().editor = Editor::new("SELECT old");
        app.active().editor.click(7, 0, false);
        app.active().editor.click(10, 0, true);
        let id = allow_edit(&mut app, &agent);
        assert_eq!(
            request(
                &mut app,
                &agent,
                json!({"type":"replace","edit_id":id,"sql":"new"})
            )["data"]["applied"],
            true
        );
        if changed {
            app.input(Event::Paste("er".into()));
        }
        let before = app.tab().editor.text();
        app.act(Action::Agents);
        key(&mut app, Char('1'));
        key(&mut app, Char('a'));
        let list = paint(&mut app);
        assert!(
            list.contains("Session #1 only") && !list.contains("SELECT old"),
            "{list}"
        );
        key(&mut app, Enter);
        let detail = paint(&mut app);
        assert!(
            detail.contains("− old") && detail.contains("+ new"),
            "{detail}"
        );
        key(&mut app, Char('u'));
        if changed {
            assert_eq!(app.tab().editor.text(), before);
            assert!(paint(&mut app).contains("Undo unavailable"));
        } else {
            assert_eq!(app.tab().editor.text(), "SELECT old");
            assert!(paint(&mut app).contains("Undone"));
        }
        key(&mut app, Char('u'));
        assert!(paint(&mut app).contains("Undo unavailable"));
        key(&mut app, Char('o'));
        assert_eq!(app.tab().editor.text(), "new");
        assert!(
            app.tab().editor.dirty()
                && app.tab().query.run.is_none()
                && app.tab().saving.is_none()
                && app.history.is_empty()
        );
    }
}

#[test]
fn an_mcp_label_cannot_claim_rex_transport() {
    let mut app = App::new();
    let _peer = pair(&mut app, "Rex Codex");
    app.act(Action::Agents);
    key(&mut app, Char('1'));
    assert!(paint(&mut app).contains("#1 MCP · Rex Codex"));
    assert_eq!(app.agents.transport(1), "MCP");
}

#[test]
fn locked_tab_cancels_one_shot_edits_and_rejects_reapproval() {
    let mut app = App::new();
    let peer = pair(&mut app, "one");
    app.active().editor = Editor::new("SELECT old");
    app.active().editor.select_all();
    let id = allow_edit(&mut app, &peer);
    let lock = Action::EditorCommand(crate::editor::commands::Command::AgentLock);
    app.act(lock);
    assert!(app.agents.edit.is_none());
    app.act(Action::Agents);
    key(&mut app, Char('e'));
    assert!(paint(&mut app).contains("Agent edits locked"));
    key(&mut app, Esc);
    app.act(lock);
    let change = json!({"type":"replace","edit_id":id,"sql":"SELECT stale"});
    assert_eq!(
        request(&mut app, &peer, change)["error"],
        "edit_unavailable"
    );
    assert_eq!(app.tab().editor.text(), "SELECT old");
    assert_ne!(allow_edit(&mut app, &peer), id);
}

#[test]
fn ask_agent_reviews_only_one_error_for_one_connected_recipient() {
    let mut app = crate::tests::message_fixture();
    let first = pair(&mut app, "first");
    let other = pair(&mut app, "other");
    let get = json!({"type":"context"});
    let revision = app.tab().editor.revision;
    app.active().editor.select_all();
    key(&mut app, Char('.'));
    key(&mut app, Char('a'));
    assert!(paint(&mut app).contains("Enter Review error"));
    key(&mut app, Down);
    key(&mut app, Enter);
    ctrl(&mut app, 's');
    assert_eq!(
        request(&mut app, &other, get.clone())["error"],
        "not_shared"
    );
    let page = paint(&mut app);
    assert!(
        page.contains("#2 MCP · other")
            && page.contains("second-error")
            && !page.contains("submitted-secret")
            && !page.contains("å-first"),
        "{page}"
    );
    key(&mut app, Char('1'));
    ctrl(&mut app, 's');
    assert_eq!(
        request(&mut app, &other, get.clone())["error"],
        "not_shared"
    );
    let page = paint(&mut app);
    assert!(
        page.contains("Submitted SQL (masked)")
            && page.contains("Price2")
            && !page.contains("submitted-secret"),
        "{page}"
    );
    ctrl(&mut app, 's');
    let body = request(&mut app, &other, get.clone());
    let text = body["data"]["text"].as_str().unwrap();
    assert!(text.contains("second-error") && text.contains("Price2"));
    for secret in [
        "submitted-secret",
        "fake-error",
        "å-first",
        "procedure-error",
        "warning-marker",
        "three",
    ] {
        assert!(!text.contains(secret));
    }
    assert_eq!(
        request(&mut app, &first, get.clone())["error"],
        "not_shared"
    );
    key(&mut app, Char('r'));
    assert_eq!(
        request(&mut app, &other, get.clone())["error"],
        "not_shared"
    );
    key(&mut app, Esc);
    key(&mut app, Char('a'));
    key(&mut app, Enter);
    paint(&mut app);
    app.agents.clients[0].paused = true;
    ctrl(&mut app, 's');
    assert!(app.agents.clients[0].shared.is_none());
    assert_eq!(app.tab().editor.revision, revision);
    assert_eq!(app.tabs.len(), 1);
    assert!(app.history.is_empty() && !app.tab().query_running());
}

#[test]
fn jobs_cancel_one_of_two_agents_with_the_same_operation_name() {
    let mut a = App::new();
    let first = pair(&mut a, "one");
    let second = pair(&mut a, "two");
    let start = json!({"type":"start","operation":"same","tool":"query","sql":"private-marker"});
    first.send(start.clone()).unwrap();
    until(&mut a, |a| a.agents.activity.len() == 1);
    second.send(start).unwrap();
    until(&mut a, |a| a.agents.activity.len() == 2);
    a.act(Action::JobFilter(crate::jobs::Filter::Running));
    let frame = paint(&mut a);
    assert!(
        frame.contains("Agent #1")
            && frame.contains("Agent #2")
            && !frame.contains("private-marker")
    );
    key(&mut a, Down);
    paint(&mut a);
    key(&mut a, F(6));
    assert!(paint(&mut a).contains("cancel requested"));
    until(&mut a, |_| {
        first
            .receive()
            .unwrap()
            .is_some_and(|v| v == json!({"type":"cancel","operation":"same"}))
    });
    assert!(second.receive().unwrap().is_none());
    first
        .send(json!({"type":"finish","operation":"same","status":"cancelled"}))
        .unwrap();
    until(&mut a, |a| a.agents.activity[0].duration.is_some());
    paint(&mut a);
    key(&mut a, F(6));
    assert_eq!(a.agents.activity[1].status, "running");
    key(&mut a, Char('a'));
    assert!(paint(&mut a).contains("cancelled"));
}

#[test]
#[ignore = "scripts/manual/check.py runs these in an isolated process"]
fn manual_frames_agents() {
    crate::tests::manual_frames::isolated();

    use crate::tests::manual_frames::{seq, snap};
    let profile = Profile::import(
        "billing".into(),
        Environment::Dev,
        String::new(),
        "Server=localhost;Database=Billing;UID=reader;Pwd=placeholder",
    )
    .unwrap()
    .0;
    let settings = Profiles {
        profiles: vec![profile.clone()],
        ..Default::default()
    };
    let path = Profiles::path().unwrap();
    assert!(!path.exists());
    fs::write(&path, toml::to_string(&settings).unwrap()).unwrap();
    let grant = || {
        let grants = path.with_file_name("agent-access.toml");
        let text = format!(
            "[{}]\naccess = 'metadata'\ntarget = '{}'\n",
            profile.id,
            policy::target(&profile).unwrap()
        );
        let file = tempfile::NamedTempFile::new_in(path.parent().unwrap()).unwrap();
        fs::write(file.path(), text).unwrap();
        file.persist(grants).unwrap();
    };
    grant();
    let mut source = Source::new(profile.clone());
    source.login = |_| {
        LOGINS.fetch_add(1, Ordering::SeqCst);
        Err("Offline test login".into())
    };
    let mut app = App::new();
    app.sources = vec![source];
    app.tabs = vec![app.blank(
        0,
        "Invoices",
        "SELECT * FROM dbo.Invoices WHERE CustomerId = 42;",
    )];
    app.target = 0;
    app.act(Action::Agents);
    let peer = pair(&mut app, "SQL helper");
    key(&mut app, Esc);
    app.focus(crate::app::Pane::Editor);
    key(&mut app, Char('z'));
    key(&mut app, Enter);
    ctrl(&mut app, 'a');
    snap(&mut app, "agent-share-1");
    app.act(Action::Agents);
    seq(&mut app, "agent-share", 2, &["", "s", "1", "^s", "r"]);
    key(&mut app, Esc);
    let response = request(
        &mut app,
        &peer,
        json!({"type":"propose","id":"invoice-lookup-01","profile":"billing","fingerprint":policy::target(&profile).unwrap(),"sql":"CREATE INDEX IX_Invoices_Customer ON dbo.Invoices(CustomerId)","explanation":"Index customer IDs for invoice lookup."}),
    );
    assert_eq!(response["data"]["status"], "pending");
    app.act(Action::Agents);
    seq(&mut app, "agent-review", 1, &["", "3", "enter", "x"]);
}
