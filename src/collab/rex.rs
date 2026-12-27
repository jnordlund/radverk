//! Transport for the local Rex block. The plugin authenticates each short-lived
//! Rex CLI process. Route calls to the closest approved process in its ancestry.
mod access;
pub(super) mod bridge;
mod workspace;
pub(super) use access::{Access, PolicyRefresh, Scope, SnapshotAccess};
mod database;
mod delivery;
pub(super) use database::Permissions;
pub(super) fn tracked_method(name: &str) -> bool {
    database::method(name) || workspace::right(name).is_some()
}
mod picker;
use super::{Hub, wire::Peer};
pub(super) use picker::{Candidate, Picker};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs, io,
    os::unix::{fs::DirBuilderExt, net::UnixListener as StdListener},
    path::PathBuf,
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{UnixListener, UnixStream},
    sync::{Mutex, mpsc},
    time::{Instant, timeout},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Process {
    pid: u32,
    start: (u64, u64),
}

#[cfg(target_os = "linux")]
mod linux;

#[cfg(target_os = "macos")]
impl Process {
    fn lookup(pid: u32) -> Option<(Self, u32)> {
        let pid = i32::try_from(pid).ok().filter(|n| *n > 1)?;
        let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::uninit();
        let size = size_of::<libc::proc_bsdinfo>() as i32;
        // SAFETY: proc_pidinfo writes at most size bytes. Only access the
        // structure on a complete read. geteuid has no preconditions.
        let info = unsafe {
            if libc::proc_pidinfo(
                pid,
                libc::PROC_PIDTBSDINFO,
                0,
                info.as_mut_ptr().cast(),
                size,
            ) != size
            {
                return None;
            }
            let info = info.assume_init();
            if info.pbi_uid != libc::geteuid() || info.pbi_status == libc::SZOMB {
                return None;
            }
            info
        };
        Some((
            Self {
                pid: info.pbi_pid,
                start: (info.pbi_start_tvsec, info.pbi_start_tvusec),
            },
            info.pbi_ppid,
        ))
    }

    fn path(self) -> Option<PathBuf> {
        use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
        let mut bytes = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
        // SAFETY: proc_pidpath receives the full writable buffer and its size.
        let len = unsafe {
            libc::proc_pidpath(
                self.pid as i32,
                bytes.as_mut_ptr().cast(),
                bytes.len() as u32,
            )
        };
        let path = bytes.get(..usize::try_from(len).ok()?)?;
        (!path.is_empty()).then(|| PathBuf::from(OsStr::from_bytes(path)))
    }
}

impl Process {
    fn alive(self) -> bool {
        Self::lookup(self.pid).is_some_and(|(current, _)| current == self)
    }
}

const REQUEST_BYTES: u64 = 512 * 1024;

fn directory(id: &str) -> PathBuf {
    PathBuf::from(format!("/tmp/radverk-rex-{id}"))
}

struct Endpoint(PathBuf);
impl Drop for Endpoint {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.0.join("s"));
        let _ = fs::remove_dir(&self.0);
    }
}

#[cfg(test)]
impl Hub {
    fn add_rex(&mut self, peer: Peer, name: &'static str, agent: Process) {
        self.add_candidate(peer, Candidate::fixture(name, agent));
    }
}

struct Route {
    link: delivery::Link,
    agent: Process,
    path: PathBuf,
    incoming: mpsc::Sender<Value>,
    outgoing: Arc<Mutex<mpsc::Receiver<Vec<u8>>>>,
}

impl Route {
    fn staged(agent: Process, path: PathBuf) -> (Peer, Self) {
        let (peer, incoming, outgoing) = Peer::channels();
        (
            peer,
            Self {
                link: delivery::Link::default(),
                agent,
                path,
                incoming,
                outgoing: Arc::new(Mutex::new(outgoing)),
            },
        )
    }

    #[cfg(test)]
    fn connect(sender: &mpsc::Sender<Self>, agent: Process) -> io::Result<Peer> {
        let (peer, route) = Self::staged(agent, agent.path().unwrap());
        sender
            .try_send(route)
            .map_err(|_| io::ErrorKind::BrokenPipe)?;
        Ok(peer)
    }
}

fn digest(key: &str) -> String {
    format!("{:x}", Sha256::digest(key))
}

fn start(id: &str, hash: String) -> io::Result<(mpsc::Sender<Route>, Endpoint)> {
    let dir = directory(id);
    fs::DirBuilder::new().mode(0o700).create(&dir)?;
    let endpoint = Endpoint(dir);
    let socket = StdListener::bind(endpoint.0.join("s"))?;
    socket.set_nonblocking(true)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let (tx, rx) = mpsc::channel(super::MAX_CLIENTS);
    std::thread::Builder::new()
        .name("rex-block".into())
        .spawn(move || {
            runtime.block_on(async move {
                if let Ok(socket) = UnixListener::from_std(socket) {
                    serve(socket, &hash, rx).await;
                }
            })
        })?;
    Ok((tx, endpoint))
}

async fn serve(socket: UnixListener, hash: &str, mut pending: mpsc::Receiver<Route>) {
    use futures_util::{StreamExt, stream::FuturesUnordered};
    let mut reads = FuturesUnordered::new();
    let mut routes = Vec::<Route>::new();
    let lease = Duration::from_secs(8);
    let mut deadline = Instant::now() + lease;
    let mut tick = tokio::time::interval(Duration::from_millis(250));
    loop {
        let (stream, msg, until) = tokio::select! {
            Some(route) = pending.recv() => {
                routes.push(route);
                continue;
            }
            _ = tick.tick() => {
                routes.retain(|r| !r.incoming.is_closed() && r.agent.alive() && r.agent.path().as_ref() == Some(&r.path) &&
                    !r.outgoing.try_lock().is_ok_and(|rx| rx.is_closed()));
                if (routes.is_empty() && pending.is_closed() && pending.is_empty()) || Instant::now() >= deadline { break }
                continue;
            }
            result = socket.accept(), if reads.len() < 2 * super::MAX_CLIENTS => {
                let Ok((mut stream,_)) = result else {break};
                let until = deadline.min(Instant::now() + delivery::LIMIT);
                reads.push(async move {
                    let msg = timeout(Duration::from_secs(1), read(&mut stream)).await.ok()?.ok()?;
                    Some((stream, msg, until))
                });
                continue;
            }
            Some(result) = reads.next(), if !reads.is_empty() => {
                let Some(request) = result else {continue};
                request
            }
        };
        let Some(key) = msg["key"].as_str() else {
            continue;
        };
        if digest(key) != hash {
            continue;
        }
        if Instant::now() >= deadline {
            break;
        }
        if msg["type"] == "pulse" {
            deadline = Instant::now() + lease;
            tokio::spawn(write(stream, json!({"connected":true})));
            continue;
        }
        let Some((route, caller, request)) = route_request(&mut routes, &msg) else {
            tokio::spawn(write(stream, json!({"error":"forbidden"})));
            continue;
        };
        // Only a bound agent may ask. Static instructions never touch the TUI.
        if request["type"] == "guide" {
            tokio::spawn(write(
                stream,
                json!({"version":env!("CARGO_PKG_VERSION"),"guide":crate::cli::REX_GUIDE}),
            ));
            continue;
        }
        route.dispatch(stream, caller, until, request);
    }
}

// Rows contain scalar values, never objects. Only Radverk owns object keys.
fn encode_for_lua(v: &mut Value) {
    match v {
        Value::Null => *v = json!({"$radverk":"null"}),
        Value::Array(items) if items.is_empty() => *v = json!({"$radverk":"array"}),
        Value::Array(items) => items.iter_mut().for_each(encode_for_lua),
        Value::Object(map) => map.values_mut().for_each(encode_for_lua),
        _ => (),
    }
}

async fn write(mut stream: UnixStream, reply: Value) {
    let _ = timeout(
        Duration::from_secs(1),
        stream.write_all(reply.to_string().as_bytes()),
    )
    .await;
}

async fn read(stream: &mut UnixStream) -> io::Result<Value> {
    let mut bytes = vec![];
    BufReader::new(stream.take(REQUEST_BYTES))
        .read_until(b'\n', &mut bytes)
        .await?;
    if bytes.last() != Some(&b'\n') {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(serde_json::from_slice(&bytes)?)
}

fn route_request<'a>(
    routes: &'a mut [Route],
    msg: &Value,
) -> Option<(&'a mut Route, Process, Value)> {
    let mut pid = u32::try_from(msg["pid"].as_u64()?).ok()?;
    let mut caller = None;
    for _ in 0..32 {
        let (current, parent) = Process::lookup(pid)?;
        let caller = *caller.get_or_insert(current);
        let path = current.path()?;
        let mut matches = routes
            .iter()
            .enumerate()
            .filter(|(_, r)| r.agent.pid == pid && !r.incoming.is_closed());
        if let Some((index, route)) = matches.next() {
            if matches.next().is_some() || route.agent != current || route.path != path {
                return None;
            }
            return Some((&mut routes[index], caller, request(msg)?));
        }
        // A nested agent needs its own review. Never fall back to a parent
        // agent's rights after disconnecting or while awaiting approval.
        if picker::agent_binary(&path).is_some() {
            return None;
        }
        pid = parent;
    }
    None
}

fn request(msg: &Value) -> Option<Value> {
    let kind = msg["type"].as_str()?;
    if kind == "guide" {
        return Some(json!({"type":kind}));
    }
    if tracked_method(kind) && !matches!(kind, "selection" | "replace") {
        return Some(json!({"type":kind, "args":msg["args"]}));
    }
    if !matches!(kind, "selection" | "context" | "draft" | "replace") {
        return None;
    }
    Some(json!({"type":kind, "sql":msg["sql"], "edit_id":msg["edit_id"]}))
}

pub(super) fn available() -> bool {
    picker::available()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[tokio::test]
    async fn private_link_authenticates_and_forwards_only_the_current_reply() {
        let dir = tempfile::Builder::new().tempdir_in("/tmp").unwrap();
        let path = dir.path().join("s");
        let socket = UnixListener::bind(&path).unwrap();
        let (tx, rx) = mpsc::channel(8);
        let (agent, _) = Process::lookup(std::process::id()).unwrap();
        let peer = Route::connect(&tx, agent).unwrap();
        drop(tx);
        let worker = tokio::spawn(async move { serve(socket, &digest("test"), rx).await });
        let call = |msg: Value| {
            let path = path.clone();
            async move {
                let mut stream = UnixStream::connect(path).await.unwrap();
                stream
                    .write_all(format!("{msg}\n").as_bytes())
                    .await
                    .unwrap();
                let mut text = String::new();
                stream.read_to_string(&mut text).await.unwrap();
                text
            }
        };
        let mut msg = json!({"pid":agent.pid, "key":"wrong", "type":"selection"});
        assert_eq!(call(msg.clone()).await, "");
        assert!(peer.receive().unwrap().is_none());
        msg["key"] = "test".into();
        let mut guide = json!({"pid":1,"key":"test","type":"guide"});
        assert_eq!(call(guide.clone()).await, r#"{"error":"forbidden"}"#);
        guide["pid"] = agent.pid.into();
        let reply: Value = serde_json::from_str(&call(guide).await).unwrap();
        assert_eq!(
            reply,
            json!({"version":env!("CARGO_PKG_VERSION"),"guide":crate::cli::REX_GUIDE})
        );
        assert!(peer.receive().unwrap().is_none());
        for response in [json!({"text":"Åre\n🌿"}), json!({"text":""})] {
            let pending = tokio::spawn(call(msg.clone()));
            let request = timeout(Duration::from_secs(2), async {
                loop {
                    if let Some(request) = peer.receive().unwrap() {
                        break request;
                    }
                    tokio::task::yield_now().await;
                }
            })
            .await
            .unwrap();
            assert_eq!(request["type"], "selection");
            peer.send(json!({"request":request["request"],"data":response}))
                .unwrap();
            assert_eq!(
                serde_json::from_str::<Value>(&pending.await.unwrap()).unwrap(),
                response
            );
        }
        drop(peer);
        timeout(Duration::from_secs(2), worker)
            .await
            .unwrap()
            .unwrap();
    }

    #[test]
    fn ambiguous_or_replaced_routes_do_not_receive_calls() {
        let me = Process::lookup(std::process::id()).unwrap().0;
        let (tx, mut rx) = mpsc::channel(2);
        let _first = Route::connect(&tx, me).unwrap();
        let _second = Route::connect(&tx, me).unwrap();
        let mut routes = [rx.try_recv().unwrap(), rx.try_recv().unwrap()];
        let msg = json!({"pid":me.pid,"type":"selection"});
        assert!(route_request(&mut routes, &msg).is_none());
        routes[0].path = PathBuf::from("/other");
        assert!(route_request(&mut routes[..1], &msg).is_none());
    }

    #[test]
    fn caller_must_be_in_the_bound_process_tree_and_method_allowlist() {
        let (me, parent) = Process::lookup(std::process::id()).unwrap();
        let mut child = Command::new("/bin/sleep").arg("5").spawn().unwrap();
        let pid = child.id();
        let (other, _) = Process::lookup(pid).unwrap();
        let (tx, mut rx) = mpsc::channel(2);
        let _first = Route::connect(&tx, me).unwrap();
        let _second = Route::connect(&tx, other).unwrap();
        let mut routes = [rx.try_recv().unwrap(), rx.try_recv().unwrap()];
        let msg = json!({"pid":pid,"type":"selection","key":"private"});
        let (route, caller, forwarded) = route_request(&mut routes, &msg).unwrap();
        assert!(caller == other && route.agent == other && forwarded.get("key").is_none());
        assert!(route_request(&mut routes, &json!({"pid":parent,"type":"selection"})).is_none());
        assert!(route_request(&mut routes[..1], &msg).unwrap().0.agent == me);
        for method in ["pair", "start", "propose", "status", "execute", "pulse"] {
            assert!(request(&json!({"pid":pid,"type":method})).is_none());
        }
        routes[0].agent.start = (0, 0);
        assert!(!routes[0].agent.alive() && route_request(&mut routes[..1], &msg).is_none());
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(route_request(&mut routes, &msg).is_none());
    }
}
