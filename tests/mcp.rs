//! Exercise the real stdio server with isolated settings and no SQL server.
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

const WAIT: Duration = Duration::from_secs(8);

struct Client {
    config: TempDir,
    child: Child,
    replies: Receiver<String>,
}

fn binary(config: &TempDir) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_radverk"));
    cmd.env("RADVERK_CONFIG_DIR", config.path());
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

#[test]
fn discovery_and_policy_match_the_cli() {
    let mut mcp = Client::new();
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
    mcp.initialize("2025-06-18", "2025-06-18");
    let list = mcp.request(1, "tools/list", json!({}));
    let tools = list["result"]["tools"].as_array().unwrap();
    for name in [
        "list_profiles",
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
    ] {
        let tool = tools.iter().find(|t| t["name"] == name).unwrap();
        assert_eq!(tool["inputSchema"]["type"], "object");
        assert_eq!(tool["outputSchema"]["type"], "object");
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

    mcp.cli(&["profile", "access", "billing", "metadata"], 0);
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
