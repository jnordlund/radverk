//! One local socket and one I/O worker per invitation. The TUI only polls
//! channels. Dropping the invitation or either peer cancels outstanding I/O.
use futures_util::{StreamExt, stream::FuturesUnordered};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, ErrorKind},
    os::unix::{
        fs::{DirBuilderExt, FileTypeExt, MetadataExt},
        net::UnixListener as StdListener,
    },
    path::{Path, PathBuf},
    thread,
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{UnixListener, UnixStream},
    sync::{Mutex, mpsc, oneshot},
    time::timeout,
};
use uuid::Uuid;
use zeroize::Zeroizing;

pub(crate) const REQUEST_LIMIT: Duration = Duration::from_secs(5);

// Both ends of the pairing are on this host. Unlike a Rust Instant, the
// kernel monotonic clock has a common origin across processes.
pub(crate) fn monotonic_ms() -> Option<u64> {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: time is valid writable storage for one timespec.
    if unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut time) } != 0 {
        return None;
    }
    Some(time.tv_sec as u64 * 1000 + time.tv_nsec as u64 / 1_000_000)
}

const MAX_FRAME: usize = 1024 * 1024;
const QUEUE: usize = 16;
const HANDSHAKE: Duration = Duration::from_secs(5);

fn uid() -> u32 {
    // SAFETY: geteuid has no preconditions.
    unsafe { libc::geteuid() }
}

fn denied() -> io::Error {
    ErrorKind::PermissionDenied.into()
}

fn directory(code: &str) -> PathBuf {
    // macOS /tmp itself is a symlink. Stay below sockaddr_un's path limit.
    let root = if cfg!(target_os = "macos") {
        "/private/tmp"
    } else {
        "/tmp"
    };
    let digest = Sha256::digest(code.as_bytes());
    Path::new(root).join(format!("radverk-{}-{digest:x}", uid()))
}

fn check_directory(dir: &Path) -> io::Result<()> {
    let meta = dir.symlink_metadata()?;
    if !meta.is_dir() || meta.uid() != uid() || meta.mode() & 0o777 != 0o700 {
        return Err(denied());
    }
    Ok(())
}

struct Endpoint(PathBuf);

impl Drop for Endpoint {
    fn drop(&mut self) {
        if check_directory(&self.0).is_ok() {
            let _ = fs::remove_file(self.0.join("s"));
            let _ = fs::remove_dir(&self.0);
        }
    }
}

pub struct Listener {
    code: Zeroizing<String>,
    endpoint: Option<Endpoint>,
    pending: oneshot::Receiver<io::Result<Peer>>,
}

impl Listener {
    pub fn new() -> io::Result<Self> {
        let code = Zeroizing::new(Uuid::new_v4().simple().to_string());
        let dir = directory(&code);
        fs::DirBuilder::new().mode(0o700).create(&dir)?;
        let endpoint = Endpoint(dir);
        check_directory(&endpoint.0)?;
        let socket = StdListener::bind(endpoint.0.join("s"))?;
        socket.set_nonblocking(true)?;
        let pending = start(listen(socket, code.clone()))?;
        Ok(Self {
            code,
            endpoint: Some(endpoint),
            pending,
        })
    }

    pub fn code(&self) -> &str {
        &self.code
    }

    pub fn accept(&mut self) -> Option<Peer> {
        let peer = self.pending.try_recv().ok()?;
        self.endpoint.take();
        peer.ok()
    }
}

async fn listen(socket: StdListener, code: Zeroizing<String>) -> io::Result<UnixStream> {
    let listener = UnixListener::from_std(socket)?;
    let mut pending = FuturesUnordered::new();
    loop {
        tokio::select! {
            result = listener.accept(), if pending.len() < 8 => {
                let (stream, _) = result?;
                pending.push(timeout(HANDSHAKE, authenticate(stream, &code, false)));
            }
            result = pending.next(), if !pending.is_empty() => {
                if let Some(Ok(Ok(stream))) = result {
                    return Ok(stream);
                }
            }
        }
    }
}

/// Called on the MCP tool worker. Only the handshake waits for the other end.
pub fn connect(code: &str) -> io::Result<Peer> {
    if code.len() != 32 || !code.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(ErrorKind::InvalidInput.into());
    }
    let code = Zeroizing::new(code.to_ascii_lowercase());
    let dir = directory(&code);
    check_directory(&dir)?;
    let path = dir.join("s");
    let meta = path.symlink_metadata()?;
    if !meta.file_type().is_socket() || meta.uid() != uid() {
        return Err(denied());
    }
    start(async move {
        timeout(HANDSHAKE, async {
            let stream = UnixStream::connect(path).await?;
            authenticate(stream, &code, true).await
        })
        .await?
    })?
    .blocking_recv()
    .map_err(|_| ErrorKind::BrokenPipe)?
}

// Socket names may be visible to local processes. Prove knowledge of the
// code in both directions using distinct roles and fresh challenges. Bind
// responses to OS-reported process IDs so a third process can't relay them.
async fn authenticate(mut stream: UnixStream, code: &str, client: bool) -> io::Result<UnixStream> {
    let peer = stream.peer_cred()?;
    if peer.uid() != uid() {
        return Err(denied());
    }
    let pid = peer.pid().ok_or_else(denied)? as u32;
    let own = Uuid::new_v4();
    let mut other = [0; 16];
    stream.write_all(own.as_bytes()).await?;
    stream.read_exact(&mut other).await?;
    let proof = |role: bool, sender: u32, challenge: &[u8]| {
        Sha256::new()
            .chain_update([role as u8])
            .chain_update(sender.to_be_bytes())
            .chain_update(challenge)
            .chain_update(code)
            .finalize()
    };
    let response = proof(client, std::process::id(), &other);
    if client {
        stream.write_all(&response).await?;
    }
    let mut received = [0; 32];
    stream.read_exact(&mut received).await?;
    if received[..] != proof(!client, pid, own.as_bytes())[..] {
        return Err(denied());
    }
    if !client {
        stream.write_all(&response).await?;
    }
    Ok(stream)
}

pub struct Peer {
    outgoing: mpsc::Sender<Vec<u8>>,
    incoming: Mutex<mpsc::Receiver<Value>>,
}

impl Peer {
    pub(super) fn channels() -> (Self, mpsc::Sender<Value>, mpsc::Receiver<Vec<u8>>) {
        let (outgoing, rx) = mpsc::channel::<Vec<u8>>(QUEUE);
        let (tx, incoming) = mpsc::channel(QUEUE);
        let peer = Peer {
            outgoing,
            incoming: Mutex::new(incoming),
        };
        (peer, tx, rx)
    }

    pub(super) fn closed(&self) -> bool {
        self.outgoing.is_closed()
    }

    pub fn send(&self, msg: Value) -> io::Result<()> {
        let slot = self.outgoing.try_reserve().map_err(|err| match err {
            mpsc::error::TrySendError::Full(_) => ErrorKind::WouldBlock,
            mpsc::error::TrySendError::Closed(_) => ErrorKind::BrokenPipe,
        })?;
        let frame = serde_json::to_vec(&msg)?;
        if frame.len() > MAX_FRAME {
            return Err(ErrorKind::InvalidInput.into());
        }
        slot.send(frame);
        Ok(())
    }

    pub fn receive(&self) -> io::Result<Option<Value>> {
        let Ok(mut incoming) = self.incoming.try_lock() else {
            return Ok(None);
        };
        match incoming.try_recv() {
            Ok(msg) => Ok(Some(msg)),
            Err(mpsc::error::TryRecvError::Empty) => Ok(None),
            Err(mpsc::error::TryRecvError::Disconnected) => Err(ErrorKind::BrokenPipe.into()),
        }
    }
}

fn start(
    handshake: impl Future<Output = io::Result<UnixStream>> + Send + 'static,
) -> io::Result<oneshot::Receiver<io::Result<Peer>>> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let (mut ready, pending) = oneshot::channel();
    thread::Builder::new().spawn(move || {
        runtime.block_on(async move {
            let mut stream = tokio::select! {
                _ = ready.closed() => return,
                result = handshake => match result {
                    Ok(stream) => stream,
                    Err(err) => {
                        let _ = ready.send(Err(err));
                        return;
                    }
                }
            };

            let (peer, tx, rx) = Peer::channels();
            if ready.send(Ok(peer)).is_err() {
                return;
            }

            // Closing either half tears down both, including blocked reads,
            // writes and channel sends.
            let (reader, writer) = stream.split();
            tokio::select! {
                _ = tx.closed() => {}
                _ = read_frames(reader, &tx) => {}
                _ = write_frames(writer, rx) => {}
            }
        })
    })?;
    Ok(pending)
}

async fn read_frames(
    mut reader: impl AsyncReadExt + Unpin,
    tx: &mpsc::Sender<Value>,
) -> io::Result<()> {
    loop {
        let size = reader.read_u32().await? as usize;
        if size > MAX_FRAME {
            return Err(ErrorKind::InvalidData.into());
        }
        let mut frame = vec![0; size];
        reader.read_exact(&mut frame).await?;
        let msg = serde_json::from_slice(&frame)?;
        tx.send(msg).await.map_err(|_| ErrorKind::BrokenPipe)?;
    }
}

async fn write_frames(
    mut writer: impl AsyncWriteExt + Unpin,
    mut rx: mpsc::Receiver<Vec<u8>>,
) -> io::Result<()> {
    while let Some(frame) = rx.recv().await {
        writer.write_u32(frame.len() as u32).await?;
        writer.write_all(&frame).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{
        io::{Read, Write},
        os::unix::{fs::symlink, net::UnixStream as StdStream},
        time::Instant,
    };

    fn wait<T>(mut poll: impl FnMut() -> Option<T>) -> T {
        let end = Instant::now() + HANDSHAKE;
        loop {
            if let Some(value) = poll() {
                return value;
            }
            assert!(Instant::now() < end, "pairing timed out");
            thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn invite_survives_stalled_and_unauthenticated_clients_then_pairs_once() {
        let mut listener = Listener::new().unwrap();
        let code = listener.code().to_owned();
        assert_eq!(code.len(), 32);
        let dir = directory(&code);
        assert!(!dir.to_str().unwrap().contains(&code));
        check_directory(&dir).unwrap();
        let path = dir.join("s");
        let _stalled = StdStream::connect(&path).unwrap();
        let mut wrong = StdStream::connect(&path).unwrap();
        wrong.set_read_timeout(Some(HANDSHAKE)).unwrap();
        wrong.write_all(&[0; 48]).unwrap();
        wrong.read_exact(&mut [0; 16]).unwrap();
        assert_eq!(wrong.read(&mut [0]).unwrap(), 0);
        assert!(listener.accept().is_none());

        let client = connect(&code).unwrap();
        let tui = wait(|| listener.accept());
        assert!(!dir.exists());
        assert!(connect(&code).is_err());
        assert!(listener.accept().is_none());

        assert!(tui.receive().unwrap().is_none());
        let sql = json!({"sql":"SELECT N'å'\nGO"});
        client.send(sql.clone()).unwrap();
        assert_eq!(wait(|| tui.receive().unwrap()), sql);
        assert_eq!(
            tui.send(json!("x".repeat(MAX_FRAME))).unwrap_err().kind(),
            ErrorKind::InvalidInput
        );
        let exact = json!("x".repeat(MAX_FRAME - 2));
        tui.send(exact.clone()).unwrap();
        assert_eq!(wait(|| client.receive().unwrap()), exact);
        drop(client);
        assert_eq!(wait(|| tui.receive().err()).kind(), ErrorKind::BrokenPipe);
    }

    #[test]
    fn dropping_an_invitation_cancels_the_handshake_and_removes_the_socket() {
        let listener = Listener::new().unwrap();
        let dir = directory(listener.code());
        let mut stream = StdStream::connect(dir.join("s")).unwrap();
        stream.set_read_timeout(Some(HANDSHAKE)).unwrap();
        stream.read_exact(&mut [0; 16]).unwrap();
        drop(listener);
        assert!(!dir.exists());
        assert_eq!(stream.read(&mut [0]).unwrap(), 0);
    }

    #[test]
    fn refuses_symlinks_and_an_impostor_server() {
        let listener = Listener::new().unwrap();
        let code = Uuid::new_v4().simple().to_string();
        let dir = directory(&code);
        symlink(directory(listener.code()), &dir).unwrap();
        assert!(matches!(connect(&code), Err(err) if err.kind() == ErrorKind::PermissionDenied));
        fs::remove_file(&dir).unwrap();
        fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let path = dir.join("s");
        let _cleanup = Endpoint(dir);
        symlink(directory(listener.code()).join("s"), &path).unwrap();
        assert!(matches!(connect(&code), Err(err) if err.kind() == ErrorKind::PermissionDenied));
        fs::remove_file(&path).unwrap();
        let fake = StdListener::bind(path).unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = fake.accept().unwrap();
            stream.set_read_timeout(Some(HANDSHAKE)).unwrap();
            stream.write_all(&[0; 16]).unwrap();
            stream.read_exact(&mut [0; 48]).unwrap();
            stream.write_all(&[0; 32]).unwrap();
        });
        assert!(matches!(connect(&code), Err(err) if err.kind() == ErrorKind::PermissionDenied));
        server.join().unwrap();
    }

    #[test]
    fn oversized_header_disconnects_before_body_and_a_slow_peer_cannot_block_send() {
        let (local, mut remote) = StdStream::pair().unwrap();
        local.set_nonblocking(true).unwrap();
        let peer = start(async move { UnixStream::from_std(local) })
            .unwrap()
            .blocking_recv()
            .unwrap()
            .unwrap();
        let large = json!("x".repeat(MAX_FRAME - 2));
        let frame = serde_json::to_vec(&large).unwrap();
        for _ in 0..QUEUE {
            peer.outgoing.try_send(frame.clone()).unwrap();
        }
        let full = (0..5).find_map(|_| peer.send(large.clone()).err());
        assert_eq!(full.unwrap().kind(), ErrorKind::WouldBlock);
        remote.write_all(&u32::MAX.to_be_bytes()).unwrap();
        assert_eq!(wait(|| peer.receive().err()).kind(), ErrorKind::BrokenPipe);
    }
}
