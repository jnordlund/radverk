//! A single-thread runtime lets us pause delivery by polling only the TUI.
//! No sleeps or real Rex sessions are needed to order these transitions.
use super::super::{Process, Route, digest, serve};
use super::{CONNECTION, DRAFT, Grant, Scope, tests::key};
use crate::grid::{Column, Grid, Value as Cell};
use crate::{
    app::{Action, App},
    editor::Editor,
};
use crossterm::event::KeyCode::*;
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{UnixListener, UnixStream},
};

struct Fixture {
    app: App,
    dir: tempfile::TempDir,
    pid: u32,
    sender: tokio::sync::mpsc::Sender<Route>,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir_in("/tmp").unwrap();
        let socket = UnixListener::bind(dir.path().join("s")).unwrap();
        let (sender, queue) = tokio::sync::mpsc::channel(2);
        let me = Process::lookup(std::process::id()).unwrap().0;
        let (peer, route) = Route::staged(me, me.path().unwrap());
        let mut app = App::new();
        app.active().editor = Editor::new("SELECT City");
        app.agents.add_rex(peer, "Codex", me);
        app.agents.clients[0].database.link = route.link.clone();
        sender.try_send(route).unwrap();
        tokio::spawn(async move {
            serve(socket, &digest("fixture"), queue).await;
        });
        app.act(Action::Agents);
        key(&mut app, Enter);
        key(&mut app, Char('a'));
        key(&mut app, Enter);
        Self {
            app,
            dir,
            pid: me.pid,
            sender,
        }
    }

    fn connect(&mut self, pid: u32) {
        let agent = Process::lookup(pid).unwrap().0;
        let (peer, route) = Route::staged(agent, agent.path().unwrap());
        self.app.agents.add_rex(peer, "Claude", agent);
        self.app.agents.clients.last_mut().unwrap().database.link = route.link.clone();
        self.sender.try_send(route).unwrap();
    }

    // Wait until dispatch has sent the request, without polling the UI.
    async fn routed(&self, msg: Value) -> UnixStream {
        let stream = self.send(msg).await;
        self.wait_routed().await;
        stream
    }

    async fn wait_routed(&self) {
        let start = Instant::now();
        while !self.app.agents.clients[0].database.link.pending() {
            tokio::task::yield_now().await;
            assert!(start.elapsed() < Duration::from_secs(2));
        }
    }

    async fn one_time_selection(&mut self) -> Value {
        self.app.active().editor.select_all();
        self.app.act(Action::Agents);
        key(&mut self.app, Char('e'));
        key(&mut self.app, Char('y'));
        let selection = self.routed(json!({"type":"selection"})).await;
        self.app.poll_agents();
        receive(selection).await
    }

    async fn disconnect_replacement(&mut self, read: Value, session: bool, keep_copy: bool) {
        assert!(read["edit_id"].is_string());
        let msg = json!({"type":"replace","edit_id":read["edit_id"],"sql":"SELECT Region"});
        let stream = self.routed(msg).await;
        if session {
            self.app.poll_agents();
            let op = self.app.agents.activity.last().unwrap();
            assert!(op.tool == "replace" && op.duration.is_none());
        }
        let revision = self.app.tab().editor.revision;
        let range = self.app.tab().editor.range();
        let stream = stream.into_std().unwrap();
        // Keep a duplicate open through the UI poll, as a concurrent fork can do.
        let duplicate = keep_copy.then(|| stream.try_clone().unwrap());
        stream.shutdown(std::net::Shutdown::Both).unwrap();
        drop(stream);
        self.app.poll_agents();
        if session {
            self.enqueue();
        }
        assert_eq!(self.app.tab().editor.text(), "SELECT City");
        assert_eq!(self.app.tab().editor.revision, revision);
        assert_eq!(self.app.tab().editor.range(), range);
        assert!(self.app.history.is_empty() && self.app.tab().saving.is_none());
        assert!(self.app.agents.edit.is_none());
        drop(duplicate);
    }

    async fn send(&self, mut msg: Value) -> UnixStream {
        msg["key"] = json!("fixture");
        msg["pid"] = json!(self.pid);
        let mut stream = UnixStream::connect(self.dir.path().join("s"))
            .await
            .unwrap();
        stream
            .write_all(format!("{msg}\n").as_bytes())
            .await
            .unwrap();
        stream
    }

    async fn pending(&mut self, msg: Value) -> UnixStream {
        let previous = self.app.agents.activity.len();
        let stream = self.send(msg).await;
        let start = Instant::now();
        while self.app.agents.activity.len() == previous {
            tokio::task::yield_now().await;
            self.app.poll_agents();
            assert!(start.elapsed() < Duration::from_secs(2));
        }
        stream
    }

    fn enqueue(&mut self) {
        let start = Instant::now();
        while self.app.agents.activity.last().unwrap().duration.is_none() {
            self.app.poll_agents();
            assert!(start.elapsed() < Duration::from_secs(2));
        }
    }

    async fn replacement(&mut self) -> UnixStream {
        let stream = self.pending(json!({"type":"current_sql"})).await;
        self.enqueue();
        let response = receive(stream).await;
        assert_eq!(response["text"], "SELECT City");
        self.pending(json!({"type":"replace","edit_id":response["edit_id"].as_str().unwrap(),"sql":"SELECT Region"})).await
    }
}

async fn receive(mut stream: UnixStream) -> Value {
    let mut reply = String::new();
    tokio::time::timeout(Duration::from_secs(2), stream.read_to_string(&mut reply))
        .await
        .unwrap()
        .unwrap();
    if reply.is_empty() {
        return Value::Null;
    }
    serde_json::from_str(&reply).unwrap()
}

#[tokio::test]
async fn revoke_after_queueing_drops_editor_text_at_the_socket() {
    let mut f = Fixture::new();
    let stream = f.pending(json!({"type":"current_sql"})).await;
    f.enqueue();
    f.app.act(Action::Agents);
    key(&mut f.app, Char('r'));
    let reply = receive(stream).await;
    assert!(reply.get("text").is_none(), "queued text was delivered");
    assert_eq!(reply["error"], "cancelled");
}

#[tokio::test]
async fn interrupted_session_replacement_consumes_the_read_id() {
    let mut f = Fixture::new();
    let read = f.pending(json!({"type":"current_sql"})).await;
    f.enqueue();
    let data = receive(read).await;
    let msg = json!({"type":"replace","edit_id":data["edit_id"],"sql":"SELECT Region"});
    let stream = f.pending(msg.clone()).await;
    let id = f.app.agents.activity.last().unwrap().id.clone();
    assert!(f.app.agents.clients[0].database.cancel(&id));
    f.enqueue();
    let reply = receive(stream).await;
    assert!(reply.is_null() || reply["error"] == "cancelled");
    let replay = f.routed(msg).await;
    f.app.poll_agents();
    assert_eq!(receive(replay).await["error"], "edit_unavailable");
    assert_eq!(f.app.tab().editor.text(), "SELECT City");
}

#[tokio::test]
async fn closed_request_socket_prevents_application_even_before_transport_resumes() {
    for keep_copy in [true, false] {
        let mut f = Fixture::new();
        let stream = f.pending(json!({"type":"current_sql"})).await;
        f.enqueue();
        f.disconnect_replacement(receive(stream).await, true, keep_copy)
            .await;
    }
}

fn child() -> tokio::process::Child {
    tokio::process::Command::new("/bin/sleep")
        .arg("60")
        .kill_on_drop(true)
        .spawn()
        .unwrap()
}

#[tokio::test]
async fn invalidate_before_and_after_queueing_and_before_applying() {
    for stage in ["pending", "queued", "edit"] {
        for reason in [
            "revoke",
            "downgrade",
            "cancel",
            "timeout",
            "exit",
            "disconnect",
            "reconnect",
        ] {
            let mut f = Fixture::new();
            let mut caller = (reason == "exit").then(|| {
                std::process::Command::new("/bin/sleep")
                    .arg("60")
                    .spawn()
                    .unwrap()
            });
            if let Some(proc) = &caller {
                f.pid = proc.id();
            }
            let stream = if stage == "edit" {
                f.replacement().await
            } else {
                f.pending(json!({"type":"current_sql"})).await
            };
            if stage == "queued" {
                f.enqueue();
            }
            match reason {
                "downgrade" => {
                    let scope = Scope::current(&f.app.sources, f.app.tab()).unwrap();
                    f.app.agents.clients[0].database.apply(Grant {
                        scope,
                        bits: DRAFT,
                        mask: true,
                    });
                }
                "timeout" => {
                    tokio::time::pause();
                    tokio::time::advance(Duration::from_secs(6)).await;
                    tokio::time::resume();
                }
                "exit" => {
                    // Awaiting Tokio's kill would also poll the transport while
                    // the caller can still be alive. Reap it before yielding.
                    let mut caller = caller.take().unwrap();
                    caller.kill().unwrap();
                    caller.wait().unwrap();
                    assert!(Process::lookup(f.pid).is_none());
                }
                _ => {
                    f.app.act(Action::Agents);
                    match reason {
                        "revoke" => key(&mut f.app, Char('r')),
                        "cancel" => {
                            key(&mut f.app, Char('2'));
                            key(&mut f.app, Char('c'));
                        }
                        "disconnect" | "reconnect" => key(&mut f.app, Char('d')),
                        _ => unreachable!(),
                    }
                    key(&mut f.app, Esc);
                }
            }
            if reason == "reconnect" {
                assert!(f.app.agents.clients.is_empty());
                f.connect(f.pid);
            } else if reason != "disconnect" {
                f.enqueue();
            }
            let reply = receive(stream).await;
            assert!(
                reply.is_null()
                    || reply == json!({"error":"cancelled"})
                    || reply == json!({"error":"timeout"}),
                "{stage} {reason}: unexpected response"
            );
            assert_eq!(f.app.tab().editor.text(), "SELECT City", "{stage} {reason}");
            if reason == "cancel" || reason == "timeout" {
                // A stale frame can still be in the channel. The next read must
                // receive only the new document, even on the same connection.
                f.app.active().editor = Editor::new("SELECT Fresh");
                let next = f.pending(json!({"type":"current_sql"})).await;
                f.enqueue();
                assert_eq!(receive(next).await["text"], "SELECT Fresh");
            }
            if reason == "reconnect" {
                let next = f.routed(json!({"type":"current_sql"})).await;
                f.app.poll_agents();
                assert_eq!(receive(next).await["error"], "not_shared");
            }
        }
    }
}

#[tokio::test]
async fn heartbeat_and_another_session_progress_while_a_call_and_frame_are_held() {
    let mut f = Fixture::new();
    let other = child();
    let pid = other.id().unwrap();
    f.connect(pid);
    let scope = Scope::current(&f.app.sources, f.app.tab()).unwrap();
    f.app.agents.clients[1].database.apply(Grant {
        scope,
        bits: CONNECTION,
        mask: true,
    });
    let first = f.pending(json!({"type":"current_sql"})).await;
    let _partial = UnixStream::connect(f.dir.path().join("s")).await.unwrap();
    let pulse = f.send(json!({"type":"pulse"})).await;
    let reply = tokio::time::timeout(Duration::from_millis(800), receive(pulse))
        .await
        .unwrap();
    assert_eq!(reply["connected"], true);
    assert_eq!(
        receive(f.send(json!({"type":"current_sql"})).await).await["error"],
        "busy"
    );
    f.app.agents.clients[0].database.revoke();
    f.pid = pid;
    let next = f.pending(json!({"type":"connection"})).await;
    f.enqueue();
    assert_eq!(receive(next).await["database"], "Demo");
    assert_eq!(receive(first).await["error"], "cancelled");
}

#[tokio::test]
async fn queued_snapshot_selection_history_and_results_do_not_survive_revocation() {
    for method in ["context", "selection", "history", "results"] {
        let mut f = Fixture::new();
        f.app.active().editor.select_all();
        f.app.active().last_sql = "SELECT City".into();
        f.app.remember();
        f.app.active().grid = Grid::new(
            vec![Column::new("City", "text", 8)],
            vec![vec![Cell::Text("Oslo".into())]],
        );
        f.app.agents.clients[0].shared = Some(crate::collab::Snapshot::new(
            Instant::now(),
            "snapshot".into(),
        ));
        let mut read = async || {
            let msg = json!({"type":method});
            if method == "context" {
                let stream = f.routed(msg).await;
                f.app.poll_agents();
                stream
            } else {
                let stream = f.pending(msg).await;
                f.enqueue();
                stream
            }
        };
        let value = receive(read().await).await;
        assert!(
            value.to_string().contains(match method {
                "context" => "snapshot",
                "results" => "Oslo",
                _ => "City",
            }),
            "{method} {value}"
        );
        let stream = read().await;
        f.app.act(Action::Agents);
        key(&mut f.app, Char('r'));
        assert_eq!(receive(stream).await, json!({"error":"cancelled"}));
    }
}

#[tokio::test]
async fn lost_acknowledgement_does_not_repeat_an_applied_edit() {
    let mut f = Fixture::new();
    let stream = f.replacement().await;
    f.enqueue();
    assert_eq!(f.app.tab().editor.text(), "SELECT Region");
    let revision = f.app.tab().editor.revision;
    drop(stream);
    tokio::task::yield_now().await;
    let next = f.pending(json!({"type":"current_sql"})).await;
    f.enqueue();
    assert_eq!(receive(next).await["text"], "SELECT Region");
    assert_eq!(f.app.tab().editor.revision, revision);
    assert!(f.app.history.is_empty() && f.app.tab().job.is_none() && f.app.tab().saving.is_none());
}

#[tokio::test]
async fn saved_policy_is_checked_again_after_queueing() {
    use crate::workspace::Source;
    use radverk::{
        agent::policy,
        storage::{Environment, Profile, Profiles},
    };
    use std::{env, fs};
    // Keep both the grant file and the default audit location inside the fixture.
    if env::var_os("RADVERK_DELIVERY_FIXTURE").is_none() {
        let dir = tempfile::tempdir().unwrap();
        let status = std::process::Command::new(env::current_exe().unwrap())
            .env("RADVERK_DELIVERY_FIXTURE", "1")
            .env("HOME", dir.path())
            .env_remove("XDG_CONFIG_HOME")
            .env("RADVERK_CONFIG_DIR", dir.path())
            .args([
                "--exact",
                "collab::rex::access::delivery_tests::saved_policy_is_checked_again_after_queueing",
            ])
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let profile = Profile::import(
        "fixture".into(),
        Environment::Dev,
        String::new(),
        "Server=localhost;Database=Billing;UID=reader;Pwd=placeholder",
    )
    .unwrap()
    .0;
    let path = Profiles::path().unwrap();
    let access = path.with_file_name("agent-access.toml");
    let save = |p: &Profile| {
        fs::write(
            &path,
            toml::to_string(&Profiles {
                profiles: vec![p.clone()],
                ..Default::default()
            })
            .unwrap(),
        )
        .unwrap()
    };
    let allow = |mode: &str| {
        let file = tempfile::NamedTempFile::new_in(path.parent().unwrap()).unwrap();
        fs::write(
            file.path(),
            format!(
                "[{}]\naccess='{mode}'\ntarget='{}'\n",
                profile.id,
                policy::target(&profile).unwrap()
            ),
        )
        .unwrap();
        file.persist(&access).unwrap();
    };
    for change in [
        "edit",
        "edit-ok",
        "edit-swap",
        "edit-profile",
        "error-snapshot",
        "off",
        "metadata",
        "rename",
        "replace",
        "retire",
    ] {
        save(&profile);
        allow("read");
        let before = fs::read(&access).unwrap();
        let mut f = Fixture::new();
        f.app.sources = vec![Source::new(profile.clone())];
        f.app.tabs = vec![f.app.blank(0, "Original", "SELECT City")];
        f.app.current = 0;
        f.app.act(Action::Agents);
        key(&mut f.app, Enter);
        key(&mut f.app, Char('a'));
        key(&mut f.app, Enter);
        assert_eq!(fs::read(&access).unwrap(), before);
        if change == "error-snapshot" {
            let mut fixture = crate::tests::message_fixture();
            let tab = fixture.tabs.remove(0);
            f.app.tabs[0] = tab;
            f.app.active().query.database = Some(profile.database.clone());
            f.app.active().query.origin = Some(Box::new(radverk::db::execution::Origin::new(
                &profile,
                &profile.database,
            )));
            f.app.focus(crate::app::Pane::Results);
            key(&mut f.app, Char('a'));
            key(&mut f.app, Enter);
            assert!(crate::tests::paint(&mut f.app, 80, 24).contains("Selected error"));
            crate::tests::ctrl(&mut f.app, 's');
            let first = f.routed(json!({"type":"context"})).await;
            f.app.poll_agents();
            assert!(
                receive(first).await["text"]
                    .as_str()
                    .unwrap()
                    .contains("å-first")
            );
            let second = f.routed(json!({"type":"context"})).await;
            f.app.poll_agents();
            allow("metadata");
            assert_eq!(receive(second).await["error"], "forbidden");
            continue;
        }
        let method = if change == "metadata" {
            "list_databases"
        } else {
            "current_sql"
        };
        let msg = json!({"type":method,"args":{}});
        let first = f.pending(msg.clone()).await;
        f.enqueue();
        let value = receive(first).await;
        if change == "metadata" {
            assert_eq!(value["data"][0]["read"], true);
        } else {
            assert_eq!(value["text"], "SELECT City");
        }
        if change.starts_with("edit") {
            let stream = f
                .pending(json!({"type":"replace","edit_id":value["edit_id"],"sql":"SELECT late"}))
                .await;
            f.app.agents.clients[0].database.pause_before_apply();
            match change {
                "edit-ok" => (),
                "edit-swap" => allow("read"),
                "edit-profile" => save(&profile),
                _ => fs::remove_file(&access).unwrap(),
            }
            f.enqueue();
            let reply = receive(stream).await;
            if change == "edit-ok" {
                assert_eq!(reply["applied"], true);
                assert_eq!(f.app.tab().editor.text(), "SELECT late");
            } else {
                assert_eq!(f.app.tab().editor.text(), "SELECT City", "{change}");
                assert_eq!(reply["error"], "forbidden", "{change}");
            }
            continue;
        }
        let stream = f.pending(msg).await;
        f.enqueue();
        match change {
            "off" => fs::remove_file(&access).unwrap(),
            "metadata" => allow("metadata"),
            "retire" => {
                f.app.sources[0].retired = true;
                f.app.poll_agents();
            }
            _ => {
                let mut other = profile.clone();
                if change == "rename" {
                    other.name = "different".into();
                } else {
                    other.host = "other.example".into();
                }
                save(&other);
            }
        }
        let reply = receive(stream).await;
        let error = if change == "retire" {
            "cancelled"
        } else {
            "forbidden"
        };
        assert_eq!(reply, json!({"error":error}), "{change}");
        if change != "retire" {
            // Advance the policy refresh without waiting for its interval.
            let refresh = |app: &mut App| {
                app.agents.policy_refresh = Default::default();
                app.poll_agents();
                let start = Instant::now();
                while app.agents.policy_refresh.pending.is_some() {
                    app.poll_agents();
                    assert!(start.elapsed() < Duration::from_secs(3));
                    std::thread::yield_now();
                }
            };
            refresh(&mut f.app);
            let scope = Scope::current(&f.app.sources, f.app.tab()).unwrap();
            let expected = if change == "metadata" {
                super::ALL & !super::READ
            } else {
                DRAFT
            };
            let rights = |app: &App| {
                app.agents.clients[0]
                    .database
                    .for_scope(&scope)
                    .unwrap()
                    .bits
            };
            assert_eq!(rights(&f.app), expected);
            assert_eq!(
                f.app.sharing_label().unwrap().contains("EDIT SQL"),
                change == "metadata"
            );
            save(&profile);
            allow("read");
            refresh(&mut f.app);
            assert_eq!(rights(&f.app), expected);
        }
    }
}

#[tokio::test]
async fn disconnected_one_time_replacement_never_changes_the_selection() {
    for keep_copy in [true, false] {
        let mut f = Fixture::new();
        let selection = f.one_time_selection().await;
        f.disconnect_replacement(selection, false, keep_copy).await;
    }
}

#[tokio::test]
async fn cancellation_before_ui_dispatch_only_consumes_the_matching_edit() {
    for stale in [false, true] {
        let mut f = Fixture::new();
        let read = f.one_time_selection().await;
        assert!(read["edit_id"].is_string());
        if stale {
            let next = f.routed(json!({"type":"selection"})).await;
            f.app.poll_agents();
            let latest = receive(next).await;
            assert!(latest["edit_id"].is_string() && latest["edit_id"] != read["edit_id"]);
        }
        let msg = json!({"type":"replace","edit_id":read["edit_id"],"sql":"SELECT Region"});
        let _stream = f.routed(msg).await;
        assert!(f.app.agents.clients[0].database.link.cancel(None));
        f.app.poll_agents();
        assert_eq!(f.app.agents.edit.is_some(), stale);
        assert_eq!(f.app.tab().editor.text(), "SELECT City");
    }
}

#[tokio::test]
async fn half_closed_clients_can_read_but_cannot_apply_an_edit() {
    let mut f = Fixture::new();
    let mut stream = f.routed(json!({"type":"current_sql"})).await;
    stream.shutdown().await.unwrap();
    f.app.poll_agents();
    f.enqueue();
    assert_eq!(receive(stream).await["text"], "SELECT City");
    let selection = f.one_time_selection().await;
    let msg = json!({"type":"replace","edit_id":selection["edit_id"],"sql":"SELECT Region"});
    let mut stream = f.routed(msg.clone()).await;
    stream.shutdown().await.unwrap();
    f.app.poll_agents();
    assert_eq!(receive(stream).await["error"], "cancelled");
    assert!(f.app.agents.edit.is_none());
    let stream = f.routed(msg).await;
    f.app.poll_agents();
    assert_eq!(receive(stream).await["error"], "edit_unavailable");
    assert_eq!(f.app.tab().editor.text(), "SELECT City");
}
