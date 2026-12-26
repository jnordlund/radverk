//! MCP stdio. One event loop owns the protocol state and stdout. Blocking
//! input and tool execution must never prevent each other from making progress.
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, Read, Write},
    panic::{self, AssertUnwindSafe},
    sync::{
        Arc,
        mpsc::{self, Receiver, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;

const MAX_FRAME: u64 = 2 * 1024 * 1024;
const MAX_CALLS: usize = 4;
const LATEST: &str = "2025-11-25";

enum Event {
    Frame(Vec<u8>),
    Closed(io::Result<()>),
    Finished(Value, Value),
}

fn read_frames(events: &SyncSender<Event>) -> io::Result<()> {
    let mut input = io::stdin().lock();
    loop {
        let mut frame = Vec::new();
        if input
            .by_ref()
            .take(MAX_FRAME + 1)
            .read_until(b'\n', &mut frame)?
            == 0
        {
            return Ok(());
        }
        // Drain an oversized line without interpreting its suffix as a request.
        if frame.last() == Some(&b'\n') {
            frame.pop();
        } else if frame.len() as u64 > MAX_FRAME {
            input.skip_until(b'\n')?;
        }
        if events.send(Event::Frame(frame)).is_err() {
            return Ok(());
        }
    }
}

#[derive(Default, PartialEq)]
enum Phase {
    #[default]
    New,
    Negotiated,
    Ready,
}

struct Session {
    phase: Phase,
    active: Vec<(Value, CancellationToken)>,
    server: Arc<super::Backend>,
}

pub(super) fn serve(server: super::Backend) -> io::Result<()> {
    // This is a dedicated subprocess. A driver panic could include SQL or data.
    panic::set_hook(Box::new(|_| {
        let _ = writeln!(io::stderr(), "MCP server encountered an internal error.");
    }));
    let (tx, rx) = mpsc::sync_channel(MAX_CALLS);
    let input = tx.clone();
    thread::Builder::new().spawn(move || {
        let status = read_frames(&input);
        let _ = input.send(Event::Closed(status));
    })?;

    let mut session = Session {
        phase: Phase::New,
        active: Vec::new(),
        server: Arc::new(server),
    };
    let result = session.run(&tx, &rx);
    // Allow time for SQL cancellation and connection disposal. A stalled
    // external credential store must not indefinitely delay process exit.
    for (_, stop) in &session.active {
        stop.cancel();
    }
    let deadline = Instant::now() + Duration::from_secs(2);
    while !session.active.is_empty() && Instant::now() < deadline {
        match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(Event::Finished(id, _)) => session.finish(&id),
            Ok(_) => continue,
            Err(_) => break,
        };
    }
    match result {
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        other => other,
    }
}

impl Session {
    fn run(&mut self, tx: &SyncSender<Event>, rx: &Receiver<Event>) -> io::Result<()> {
        let mut output = io::BufWriter::new(io::stdout().lock());
        while let Ok(event) = rx.recv() {
            let reply = match event {
                Event::Closed(status) => return status,
                Event::Finished(id, response) => {
                    if self.finish(&id).is_cancelled() {
                        continue;
                    }
                    response
                }
                Event::Frame(bytes) if bytes.len() as u64 > MAX_FRAME => {
                    error(&Value::Null, -32600, "Message too large")
                }
                Event::Frame(bytes) => match serde_json::from_slice(&bytes) {
                    Err(_) => error(&Value::Null, -32700, "Parse error"),
                    Ok(msg) => match self.receive(msg, tx) {
                        None => continue,
                        Some(reply) => reply,
                    },
                },
            };
            writeln!(output, "{reply}")?;
            output.flush()?;
        }
        Ok(())
    }

    fn finish(&mut self, id: &Value) -> CancellationToken {
        // Each worker sends exactly one completion, even when cancelled.
        let index = self.active.iter().position(|(key, _)| key == id).unwrap();
        self.active.swap_remove(index).1
    }

    fn receive(&mut self, mut msg: Value, tx: &SyncSender<Event>) -> Option<Value> {
        if msg["jsonrpc"] != "2.0" || !msg["method"].is_string() {
            return Some(error(&Value::Null, -32600, "Invalid request"));
        }
        let params = msg
            .get_mut("params")
            .map(Value::take)
            .unwrap_or_else(|| json!({}));
        let method = msg["method"].as_str()?;
        let Some(id) = msg.get("id") else {
            if params.is_object() {
                self.notify(method, &params);
            }
            return None;
        };
        if !(id.is_string() || id.is_i64() || id.is_u64())
            || self.active.iter().any(|(key, _)| key == id)
        {
            return Some(error(&Value::Null, -32600, "Invalid request ID"));
        }
        if !params.is_object() {
            return Some(error(id, -32602, "Invalid params"));
        }
        let result = match method {
            "ping" => json!({}),
            "initialize" if self.phase == Phase::New => {
                if !params["protocolVersion"].is_string()
                    || !params["capabilities"].is_object()
                    || !params["clientInfo"]["name"].is_string()
                    || !params["clientInfo"]["version"].is_string()
                {
                    return Some(error(id, -32602, "Invalid initialization params"));
                }
                self.phase = Phase::Negotiated;
                let version = match params["protocolVersion"].as_str() {
                    Some("2025-06-18") => "2025-06-18",
                    _ => LATEST,
                };
                let (name, instructions) = match &*self.server {
                    super::Backend::Standard(_) => ("radverk", None::<&str>),
                    #[cfg(target_os = "linux")]
                    super::Backend::Rex(_) => (
                        "radverk_rex",
                        Some(
                            "Call guide first. Use only these tools for the connected Radverk block. Stop on errors or missing access. Never retry through the shell or another server.",
                        ),
                    ),
                };
                let mut reply = json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": name, "version": env!("CARGO_PKG_VERSION")}
                });
                if let Some(text) = instructions {
                    reply["instructions"] = json!(text);
                }
                reply
            }
            "initialize" => return Some(error(id, -32600, "Already initialized")),
            _ if self.phase != Phase::Ready => return Some(error(id, -32002, "Not initialized")),
            "tools/list" => json!({"tools": self.server.tools()}),
            "tools/call" => return self.start(id, params, tx.clone()),
            _ => return Some(error(id, -32601, "Method not found")),
        };
        Some(success(id, result))
    }

    fn notify(&mut self, method: &str, params: &Value) {
        match method {
            "notifications/initialized" if self.phase == Phase::Negotiated => {
                self.phase = Phase::Ready;
            }
            "notifications/cancelled" => {
                if let Some((_, stop)) = self
                    .active
                    .iter()
                    .find(|(id, _)| *id == params["requestId"])
                {
                    stop.cancel();
                }
            }
            _ => {}
        }
    }

    fn start(&mut self, id: &Value, mut params: Value, tx: SyncSender<Event>) -> Option<Value> {
        let Some(name) = params["name"].as_str().map(str::to_owned) else {
            return Some(error(id, -32602, "Missing tool name"));
        };
        let args = params
            .get_mut("arguments")
            .map(Value::take)
            .unwrap_or_else(|| json!({}));
        if !args.is_object() {
            return Some(error(id, -32602, "Invalid tool arguments"));
        }
        if self.active.len() == MAX_CALLS {
            return Some(error(id, -32000, "Too many concurrent tool calls"));
        }
        let stop = CancellationToken::new();
        let server = Arc::clone(&self.server);
        let key = id.clone();
        let token = stop.child_token();
        let worker = thread::Builder::new().spawn(move || {
            let result = panic::catch_unwind(AssertUnwindSafe(|| server.call(&name, args, token)));
            drop(server);
            let reply = match result {
                Ok(Some(value)) => success(&key, value),
                Ok(None) => error(&key, -32602, "Unknown tool"),
                Err(_) => error(&key, -32603, "Internal error"),
            };
            let _ = tx.send(Event::Finished(key, reply));
        });
        if worker.is_err() {
            return Some(error(id, -32603, "Cannot start tool call"));
        }
        self.active.push((id.clone(), stop));
        None
    }
}

fn success(id: &Value, result: Value) -> Value {
    let mut reply = json!({"jsonrpc":"2.0", "id":id});
    reply["result"] = result;
    reply
}

fn error(id: &Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0", "id":id, "error":{"code":code, "message":message}})
}
