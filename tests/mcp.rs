//! Exercise the real stdio server with isolated settings and no SQL server.
#[path = "support/grant.rs"]
mod grant;
use grant::grant;
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};
use tempfile::TempDir;

#[allow(dead_code)]
#[path = "../src/collab/wire.rs"]
mod wire;

const WAIT: Duration = Duration::from_secs(8);

struct Client {
    config: TempDir,
    child: Child,
    replies: Receiver<String>,
}

fn binary(config: &TempDir) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_radverk"));
    cmd.env("RADVERK_CONFIG_DIR", config.path())
        .env("HOME", config.path())
        .env_remove("XDG_CONFIG_HOME");
    cmd
}

impl Client {
    fn new() -> Self {
        let config = tempfile::tempdir().unwrap();
        let mut child = binary(&config)
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, replies) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                if tx.send(line.unwrap()).is_err() {
                    break;
                }
            }
        });
        Self {
            config,
            child,
            replies,
        }
    }

    fn send(&mut self, msg: impl std::fmt::Display) {
        writeln!(self.child.stdin.as_mut().unwrap(), "{msg}").unwrap();
    }

    fn receive(&self) -> Value {
        let line = self.replies.recv_timeout(WAIT).unwrap();
        assert!(
            !line.contains("private") && !line.contains("marker"),
            "{line}"
        );
        let msg: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(msg["jsonrpc"], "2.0");
        assert_ne!(msg.get("result").is_some(), msg.get("error").is_some());
        msg
    }

    fn request(&mut self, id: u32, method: &str, params: Value) -> Value {
        self.send(json!({"jsonrpc":"2.0", "id":id, "method":method, "params":params}));
        let msg = self.receive();
        assert_eq!(msg["id"], id, "{msg}");
        msg
    }

    fn initialize(&mut self, version: &str, expected: &str) {
        self.send(json!({"jsonrpc":"2.0", "id":"init", "method":"initialize", "params":{
            "protocolVersion":version, "capabilities":{}, "clientInfo":{"name":"tester","version":"1"}
        }}));
        let reply = self.receive();
        assert_eq!(reply["id"], "init");
        assert_eq!(reply["result"]["protocolVersion"], expected);
        assert!(reply["result"]["capabilities"]["tools"].is_object());
        self.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
    }

    fn call(&mut self, id: u32, name: &str, arguments: Value) -> Value {
        let mut reply = self.request(
            id,
            "tools/call",
            json!({"name":name, "arguments":arguments}),
        );
        assert!(reply["result"]["content"].is_array(), "{reply}");
        let body = reply["result"]["structuredContent"].take();
        assert_eq!(body["version"], 1);
        assert_eq!(reply["result"]["isError"] == true, body["ok"] == false);
        body
    }

    fn cli(&self, args: &[&str], code: i32) -> Value {
        let output = binary(&self.config).args(args).output().unwrap();
        assert_eq!(output.status.code(), Some(code));
        assert!(output.stderr.is_empty());
        serde_json::from_slice(&output.stdout).unwrap()
    }

    fn shutdown(&mut self) {
        drop(self.child.stdin.take());
        let deadline = Instant::now() + WAIT;
        while self.child.try_wait().unwrap().is_none() {
            assert!(Instant::now() < deadline, "MCP did not exit on EOF");
            thread::sleep(Duration::from_millis(10));
        }
        let mut stderr = String::new();
        self.child
            .stderr
            .take()
            .unwrap()
            .read_to_string(&mut stderr)
            .unwrap();
        assert!(stderr.is_empty(), "{stderr}");
        assert!(self.child.wait().unwrap().success());
        assert_eq!(
            self.replies.recv_timeout(WAIT),
            Err(mpsc::RecvTimeoutError::Disconnected)
        );
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn billing_profile(mcp: &Client) {
    fs::write(
        mcp.config.path().join("config.toml"),
        r#"
[[profiles]]
id = "20000000-0000-4000-8000-000000000001"
name = "billing"
environment = "DEV"
database = "Billing"
host = "private.invalid"
port = 1433
user = "private_login"
group = "private_group"
"#,
    )
    .unwrap();
}

#[test]
fn missing_password_explains_local_access_in_both_transports() {
    let mut mcp = Client::new();
    billing_profile(&mcp);
    mcp.initialize("2025-06-18", "2025-06-18");
    let args = json!({"profile":"billing","terms":"invoice"});
    let denied = mcp.call(1, "get_context", args.clone());
    assert_eq!(denied["error"]["code"], "forbidden");

    grant(mcp.config.path(), "billing", "metadata");
    let reply = mcp.call(2, "get_context", args);
    assert_eq!(
        reply,
        mcp.cli(&["context", "invoice", "--profile", "billing", "--json"], 3)
    );
    let message = reply["error"]["message"].as_str().unwrap();
    assert_eq!(
        reply,
        json!({"version":1,"ok":false,"error":{"code":"authentication","message":message}})
    );
    assert!(message.contains("without a prompt"));
    assert!(message.contains("No login was sent to SQL Server"));
    assert!(message.contains("profile test"));
    assert!(message.contains("unlocked"));
    assert!(message.contains("Save open SQL"));
    assert!(message.contains("grant access again"));
    assert!(message.contains(concat!(
        "https://github.com/jnordlund/radverk/blob/main/docs/manual/",
        "agent-permissions.md#upgrade-a-saved-password"
    )));
    mcp.shutdown();
}

#[test]
fn discovery_and_policy_match_the_cli() {
    let mut mcp = Client::new();
    billing_profile(&mcp);
    mcp.initialize("2025-06-18", "2025-06-18");
    let list = mcp.request(1, "tools/list", json!({}));
    let tools = list["result"]["tools"].as_array().unwrap();
    for name in [
        "list_profiles",
        "overview",
        "search_schema",
        "describe_object",
        "get_context",
        "find_join_path",
        "query",
        "explain",
        "describe_objects",
        "relations",
        "get_definition",
        "search_modules",
        "dependencies",
        "compare_schema",
        "pair_tui",
        "propose_change",
        "proposal_status",
        "get_shared_context",
        "get_live_selection",
        "send_query_draft",
        "replace_selection",
    ] {
        let tool = tools.iter().find(|t| t["name"] == name).unwrap();
        assert_eq!(tool["inputSchema"]["type"], "object");
        assert_eq!(tool["outputSchema"]["type"], "object");
        if matches!(name, "query" | "explain") {
            let error = &tool["outputSchema"]["properties"]["error"];
            assert_eq!(error["required"], json!(["code", "message"]));
            for field in ["sql_number", "batch_line"] {
                assert_eq!(
                    error["properties"][field],
                    json!({"type":"integer","minimum":1})
                );
            }
        }
    }

    assert_eq!(mcp.call(2, "list_profiles", json!({}))["data"], json!([]));
    let denied = mcp.call(
        3,
        "get_context",
        json!({"profile":"billing","terms":"invoice"}),
    );
    assert_eq!(denied["error"]["code"], "forbidden");
    assert_eq!(
        denied,
        mcp.call(
            4,
            "get_context",
            json!({"profile":"unknown","terms":"invoice"})
        )
    );

    grant(mcp.config.path(), "billing", "metadata");
    assert_eq!(
        mcp.call(5, "list_profiles", json!({})),
        mcp.cli(&["profile", "list", "--json"], 0)
    );
    let sql = "SELECT 'marker'";
    let query = mcp.call(6, "query", json!({"profile":"billing","sql":sql,"limit":1}));
    assert_eq!(
        query,
        mcp.cli(
            &[
                "query",
                "--profile",
                "billing",
                "--limit",
                "1",
                "--json",
                sql
            ],
            3
        )
    );
    assert_eq!(query["error"]["code"], "forbidden");
    let invalid = mcp.call(7, "query", json!({"profile":"billing","sql":sql,"limit":0}));
    assert_eq!(invalid["error"]["code"], "invalid_input");
    assert!(
        !fs::read_to_string(mcp.config.path().join("agent-audit.jsonl"))
            .unwrap()
            .contains("marker")
    );
    mcp.shutdown();
}

#[test]
fn malformed_messages_are_isolated_and_notifications_get_no_reply() {
    let mut mcp = Client::new();
    mcp.send("{marker");
    assert_eq!(mcp.receive()["error"]["code"], -32700);
    mcp.send("x".repeat(2 * 1024 * 1024 + 128));
    assert_eq!(mcp.receive()["error"]["code"], -32600);
    assert_eq!(
        mcp.request(1, "tools/list", json!({}))["error"]["code"],
        -32002
    );
    assert_eq!(
        mcp.request(2, "initialize", json!({}))["error"]["code"],
        -32602
    );
    mcp.initialize("unsupported", "2025-11-25");
    mcp.send(json!({"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":42}}));
    mcp.send(json!({"jsonrpc":"2.0","method":"tools/call","params":{"name":"list_profiles"}}));
    assert_eq!(
        mcp.request(3, "unknown", json!({}))["error"]["code"],
        -32601
    );
    assert_eq!(
        mcp.request(4, "tools/call", json!({"name":"marker"}))["error"]["code"],
        -32602
    );
    assert_eq!(
        mcp.request(5, "tools/call", json!({"name":"query","arguments":42}))["error"]["code"],
        -32602
    );
    assert_eq!(mcp.request(6, "ping", json!({}))["result"], json!({}));
    assert_eq!(mcp.call(7, "list_profiles", json!({}))["data"], json!([]));
    mcp.shutdown();
}

// Block profile loading with one named pipe per request. Opening each writer
// proves the worker is in flight before cancellation, without relying on timing.
#[cfg(unix)]
fn block_call(mcp: &mut Client, id: u32) -> fs::File {
    use std::os::unix::fs::OpenOptionsExt;
    let path = mcp.config.path().join("config.toml");
    assert!(
        Command::new("mkfifo")
            .arg(&path)
            .status()
            .unwrap()
            .success()
    );
    mcp.send(
        json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":"list_profiles"}}),
    );
    let deadline = Instant::now() + WAIT;
    loop {
        match fs::File::options()
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(&path)
        {
            Ok(writer) => {
                fs::remove_file(path).unwrap();
                return writer;
            }
            Err(e) if e.raw_os_error() == Some(libc::ENXIO) && Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(10))
            }
            Err(e) => panic!("Failed to block request: {e}"),
        }
    }
}

#[cfg(unix)]
#[test]
fn cancellation_frees_capacity_and_eof_bounds_shutdown() {
    let mut mcp = Client::new();
    mcp.initialize("2025-11-25", "2025-11-25");
    let writers: Vec<_> = (1..=4).map(|id| block_call(&mut mcp, id)).collect();
    let call = json!({"name":"list_profiles"});
    assert_eq!(
        mcp.request(5, "tools/call", call.clone())["error"]["code"],
        -32000
    );
    for id in 1..=4 {
        mcp.send(json!({"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":id, "reason":"marker"}}));
    }
    assert_eq!(mcp.request(6, "ping", json!({}))["result"], json!({}));
    drop(writers);
    let deadline = Instant::now() + WAIT;
    for id in 7.. {
        let reply = mcp.request(id, "tools/call", call.clone());
        if reply["error"]["code"] != -32000 {
            assert_eq!(reply["result"]["structuredContent"]["ok"], true);
            break;
        }
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(10));
    }
    let _stalled = block_call(&mut mcp, 100_000);
    mcp.shutdown();
    let log = fs::read_to_string(mcp.config.path().join("agent-audit.jsonl")).unwrap();
    assert!(!log.contains("marker"));
    let cancellations = log
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter(|entry| entry["outcome"] == "cancelled")
        .count();
    assert_eq!(cancellations, 4);
}

#[test]
fn tool_inputs_reject_unsupported_options_before_database_access() {
    let mut client = Client::new();
    client.initialize("2025-11-25", "2025-11-25");
    for (id, (tool, args)) in [
        ("list_profiles", json!({"include_private":true})),
        ("compare_schema", json!({"profile":"billing","target":"alt","diagnostics":true})),
        ("query", json!({"profile":"billing","sql":"SELECT 1","diagnostics":true})),
        ("propose_change", json!({"profile":"billing","id":"p","sql":"SELECT \u{202e}name","explanation":"test"})),
        ("pair_tui", json!({"code":"marker","origin":"tester"})),
        ("pair_tui", json!({"code":"a".repeat(32),"origin":"tester\n"})),
        ("proposal_status", json!({"id":"a".repeat(65)})),
        ("proposal_status", json!({"id":"foo bar"})),
        ("get_shared_context", json!({"session":2})),
        ("get_live_selection", json!({"session":2})),
        ("replace_selection", json!({"edit_id":"invalid","sql":"SELECT 1"})),
        ("replace_selection", json!({"edit_id":"a".repeat(32),"sql":"SELECT 1","run":true})),
        ("replace_selection", json!({"edit_id":"a".repeat(32),"sql":"bad\u{202e}"})),
        ("send_query_draft", json!({"sql":"SELECT 1","run":true})),
        ("send_query_draft", json!({"sql":"SELECT 1\u{202e}"})),
        ("propose_change", json!({"profile":"billing","id":"p","sql":"marker","explanation":"test","approve":true})),
        ("propose_change", json!({"profile":"billing","id":"p","sql":"ø".repeat(32769),"explanation":"test"})),
        ("propose_change", json!({"profile":"billing","id":"p","sql":"SELECT 1","explanation":"x".repeat(1025)})),
        (
            "query",
            json!({"profile":"billing","sql":"SELECT 1","file":"marker"}),
        ),
        (
            "query",
            json!({"profile":"billing","sql":"SELECT 1","timeout":false}),
        ),
        ("get_definition", json!({"name":"marker"})),
        (
            "compare_schema",
            json!({"profile":"billing","target":"alt","deploy":true}),
        ),
        ("overview", json!({"profile":"billing","budget":1})),
        ("overview", json!({"profile":"billing","budget":1048577})),
        ("overview", json!({"profile":"billing","sql":"SELECT 1"})),
        ("describe_objects", json!({"profile":"billing","names":[]})),
        (
            "describe_objects",
            json!({"profile":"billing","names":["a"],"fields":["sql"]}),
        ),
        (
            "describe_objects",
            json!({"profile":"billing","names":["a"],"fields":["columns","columns"]}),
        ),
        (
            "describe_objects",
            json!({"profile":"billing","names":["a"],"budget":65537}),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(
            client.call(id as u32, tool, args)["error"]["code"],
            "invalid_input"
        );
    }
    client.shutdown();
}

// Act as the local TUI while driving an actual stdio MCP subprocess.
fn poll_until<T>(mut poll: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + WAIT;
    loop {
        if let Some(value) = poll() {
            return value;
        }
        assert!(Instant::now() < deadline, "Timed out waiting for the peer");
        thread::sleep(Duration::from_millis(5));
    }
}

fn message(peer: &wire::Peer) -> Value {
    poll_until(|| peer.receive().unwrap())
}

fn start(peer: &wire::Peer, tool: &str, profile: Option<&str>) -> Value {
    let msg = message(peer);
    let id = &msg["operation"];
    uuid::Uuid::parse_str(id.as_str().unwrap()).unwrap();
    assert_eq!(
        msg,
        json!({"type":"start","operation":id,"tool":tool,"profile":profile})
    );
    id.clone()
}

fn finish(peer: &wire::Peer, operation: &Value, status: &str) {
    let mut msg = message(peer);
    assert!(
        msg.as_object_mut()
            .unwrap()
            .remove("elapsed_ms")
            .unwrap()
            .is_u64()
    );
    assert_eq!(
        msg,
        json!({"type":"finish","operation":operation,"status":status})
    );
}

fn begin(mcp: &mut Client, id: u32, name: &str, args: Value) {
    mcp.send(json!({"jsonrpc":"2.0","id":id,"method":"tools/call",
        "params":{"name":name,"arguments":args}}));
}

fn pair(mcp: &mut Client, id: u32) -> wire::Peer {
    let mut listener = wire::Listener::new().unwrap();
    begin(
        mcp,
        id,
        "pair_tui",
        json!({"origin":"tester","code":listener.code()}),
    );
    let peer = poll_until(|| listener.accept());
    let msg = message(&peer);
    assert_eq!(
        mcp.call(900, "list_profiles", json!({}))["error"]["code"],
        "busy"
    );
    assert_eq!(
        msg,
        json!({"type":"pair","request":msg["request"],"origin":"tester"})
    );
    peer.send(
        json!({"type":"reply","request":msg["request"],"data":{"paired":true,"private":"marker"}}),
    )
    .unwrap();
    let reply = mcp.receive();
    assert_eq!(reply["id"], id);
    assert_eq!(
        reply["result"]["structuredContent"]["data"],
        json!({"paired":true})
    );
    let log = fs::read_to_string(mcp.config.path().join("agent-audit.jsonl")).unwrap();
    assert!(!log.contains(listener.code()));
    assert!(!reply.to_string().contains(listener.code()));
    peer
}

#[test]
fn proposals_are_audited_and_forwarded_only_with_a_grant_and_an_explicit_pair() {
    let mut mcp = Client::new();
    mcp.initialize("2025-11-25", "2025-11-25");
    billing_profile(&mcp);
    let sql = " CREATE INDEX marker ON dbo.Invoices(Id);\r\n";
    let args = json!({"profile":"billing","database":"Billing","id":"index.1","explanation":"marker","sql":sql});
    assert_eq!(
        mcp.call(1, "propose_change", args.clone())["error"]["code"],
        "not_paired"
    );
    let pair_args = json!({"code":uuid::Uuid::new_v4().simple().to_string(),"origin":"tester"});
    assert_eq!(
        mcp.call(2, "pair_tui", pair_args.clone())["error"]["code"],
        "pairing_failed"
    );
    let peer = pair(&mut mcp, 3);
    assert_eq!(
        mcp.call(4, "pair_tui", pair_args)["error"]["code"],
        "conflict"
    );
    assert_eq!(
        mcp.call(5, "propose_change", args.clone())["error"]["code"],
        "forbidden"
    );
    let denied = start(&peer, "propose_change", None);
    finish(&peer, &denied, "forbidden");

    grant(mcp.config.path(), "billing", "metadata");
    let mut mismatch = args.clone();
    mismatch["database"] = json!("elsewhere");
    assert_eq!(
        mcp.call(6, "propose_change", mismatch)["error"]["code"],
        "forbidden"
    );
    let denied = start(&peer, "propose_change", None);
    finish(&peer, &denied, "forbidden");
    begin(&mut mcp, 7, "propose_change", args);
    let operation = start(&peer, "propose_change", Some("billing"));
    let msg = message(&peer);
    assert_eq!(msg["type"], "propose");
    assert_eq!(msg["id"], "index.1");
    assert_eq!(msg["sql"], sql);
    assert_eq!(msg["profile"], "billing");
    assert_eq!(msg["explanation"], "marker");
    assert_eq!(msg["fingerprint"].as_str().unwrap().len(), 64);
    assert!(!msg.to_string().contains("private"));
    peer.send(json!({"type":"reply","request":msg["request"],
        "data":{"id":"index.1","status":"pending","sql":sql,"host":"private.invalid"}}))
        .unwrap();
    let reply = mcp.receive();
    assert_eq!(
        reply["result"]["structuredContent"]["data"],
        json!({"id":"index.1","status":"pending"})
    );
    finish(&peer, &operation, "complete");
    assert_eq!(
        mcp.call(
            8,
            "query",
            json!({"profile":"billing","sql":"SELECT 'marker'"})
        )["error"]["code"],
        "forbidden"
    );
    let op = start(&peer, "query", None);
    finish(&peer, &op, "forbidden");
    assert_eq!(mcp.call(9, "list_profiles", json!({}))["ok"], true);
    let op = start(&peer, "list_profiles", None);
    finish(&peer, &op, "complete");
    mcp.shutdown();
    let log = fs::read_to_string(mcp.config.path().join("agent-audit.jsonl")).unwrap();
    assert!(
        log.lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .any(|event| event["operation"] == "propose_change" && event["outcome"] == "complete")
    );
    for secret in ["index.1", "private", "marker", "tester"] {
        assert!(!log.contains(secret));
    }
}

#[test]
fn paired_calls_route_by_request_and_only_tui_cancellation_returns_a_reply() {
    let mut mcp = Client::new();
    mcp.initialize("2025-11-25", "2025-11-25");
    let peer = pair(&mut mcp, 1);
    begin(&mut mcp, 2, "get_shared_context", json!({}));
    let context = start(&peer, "get_shared_context", None);
    let first = message(&peer);
    assert_eq!(first["type"], "context");
    begin(&mut mcp, 3, "proposal_status", json!({"id":"p"}));
    let status = start(&peer, "proposal_status", None);
    let second = message(&peer);
    assert_eq!(second["type"], "status");
    assert_ne!(first["request"], second["request"]);
    peer.send(json!({"type":"reply","request":second["request"],"data":{"id":"p","status":"rejected","result":"private"}})).unwrap();
    let reply = mcp.receive();
    assert_eq!(reply["id"], 3);
    assert_eq!(
        reply["result"]["structuredContent"]["data"],
        json!({"id":"p","status":"rejected"})
    );
    finish(&peer, &status, "complete");
    peer.send(json!({"type":"reply","request":first["request"],"data":{"text":"selected","expires_in_seconds":90,"extra":"private"}})).unwrap();
    let reply = mcp.receive();
    assert_eq!(reply["id"], 2);
    assert_eq!(
        reply["result"]["structuredContent"]["data"],
        json!({"text":"selected","expires_in_seconds":90})
    );
    finish(&peer, &context, "complete");
    begin(&mut mcp, 4, "get_shared_context", json!({}));
    let op = start(&peer, "get_shared_context", None);
    assert_eq!(message(&peer)["type"], "context");
    peer.send(json!({"type":"cancel","operation":op})).unwrap();
    assert_eq!(
        mcp.receive()["result"]["structuredContent"]["error"]["code"],
        "cancelled"
    );
    finish(&peer, &op, "cancelled");

    begin(&mut mcp, 5, "get_shared_context", json!({}));
    start(&peer, "get_shared_context", None);
    assert_eq!(message(&peer)["type"], "context");
    drop(peer);
    assert_eq!(
        mcp.receive()["result"]["structuredContent"]["error"]["code"],
        "not_paired"
    );
    assert_eq!(
        mcp.call(6, "list_profiles", json!({}))["error"]["code"],
        "not_paired"
    );
    let _peer = pair(&mut mcp, 7);
    assert_eq!(mcp.call(8, "list_profiles", json!({}))["ok"], true);
    mcp.shutdown();
}

#[test]
fn paired_selection_and_draft_have_no_database_target_or_audited_payload() {
    let mut mcp = Client::new();
    mcp.initialize("2025-11-25", "2025-11-25");
    assert_eq!(
        mcp.call(1, "get_live_selection", json!({}))["error"]["code"],
        "not_paired"
    );
    let peer = pair(&mut mcp, 2);
    for (id, name, args, kind, expected) in [
        (
            3,
            "get_live_selection",
            json!({}),
            "selection",
            json!({"text":"selected-sample","edit_id":"a".repeat(32)}),
        ),
        (
            4,
            "send_query_draft",
            json!({"sql":"SELECT 'draft-marker'"}),
            "draft",
            json!({"pending":true}),
        ),
        (
            5,
            "replace_selection",
            json!({"edit_id":"a".repeat(32),"sql":"SELECT 'edit-marker'"}),
            "replace",
            json!({"applied":true}),
        ),
    ] {
        begin(&mut mcp, id, name, args.clone());
        let op = start(&peer, name, None);
        let msg = message(&peer);
        assert_eq!(msg["type"], kind);
        assert_eq!(msg["sql"], args["sql"]);
        assert_eq!(msg["edit_id"], args["edit_id"]);
        let mut data = expected.clone();
        data["extra"] = "private".into();
        peer.send(json!({"type":"reply","request":msg["request"],"data":data}))
            .unwrap();
        let reply = mcp.receive();
        let result = &reply["result"]["structuredContent"];
        assert_eq!(result["data"], expected);
        assert!(result["target"].is_null());
        finish(&peer, &op, "complete");
    }
    mcp.shutdown();
    let log = fs::read_to_string(mcp.config.path().join("agent-audit.jsonl")).unwrap();
    assert!(
        !log.contains("marker")
            && !log.contains("private")
            && !log.contains("selected-sample")
            && !log.contains(&"a".repeat(32))
    );
}

#[test]
fn live_selection_never_forwards_an_empty_edit_or_an_oversized_reply() {
    let mut mcp = Client::new();
    mcp.initialize("2025-11-25", "2025-11-25");
    let peer = pair(&mut mcp, 1);
    for (id, text) in [(2, String::new()), (3, "å".repeat(32769))] {
        begin(&mut mcp, id, "get_live_selection", json!({}));
        let op = start(&peer, "get_live_selection", None);
        let msg = message(&peer);
        peer.send(json!({"type":"reply","request":msg["request"],
                        "data":{"text":text,"edit_id":"b".repeat(32)}}))
            .unwrap();
        let reply = mcp.receive();
        let result = &reply["result"]["structuredContent"];
        if text.is_empty() {
            assert_eq!(result["data"], json!({"text":""}));
            finish(&peer, &op, "complete");
        } else {
            assert_eq!(result["error"]["code"], "selection_too_large");
            assert!(result.get("data").is_none());
            finish(&peer, &op, "selection_too_large");
        }
    }
    mcp.shutdown();
}
