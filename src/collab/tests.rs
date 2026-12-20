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
    assert!(screen.contains("#1 first") && screen.contains("#2 other"));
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
    app.agents.clients[0].shared = Some((Instant::now() - SHARE, "expired".into()));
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
    assert_eq!(
        request(&mut app, &peer, submit("reject"))["data"]["status"],
        "pending"
    );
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
    result.status = "Disconnected";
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
    result.status = "Done";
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
