//! Per-request lifetime. Only the transport owns the socket. The UI can
//! invalidate a queued reply even after the database job has been removed.
use super::{Process, Route, access::Grant, encode_for_lua, tracked_method};
use serde_json::{Value, json};
use std::{
    io,
    os::fd::AsRawFd,
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock, Weak},
    time::Duration,
};
use tokio::{
    net::UnixStream,
    sync::mpsc,
    time::{Instant, interval},
};
use tokio_util::sync::CancellationToken;

pub(super) const LIMIT: Duration = Duration::from_secs(5);

#[derive(Clone, Default)]
pub(super) struct Link(Arc<Mutex<Weak<Call>>>);

impl Link {
    #[cfg(test)]
    pub(super) fn pending(&self) -> bool {
        self.0.lock().unwrap().upgrade().is_some()
    }

    pub(super) fn delivering(&self, id: &str) -> bool {
        self.0
            .lock()
            .unwrap()
            .upgrade()
            .is_some_and(|call| call.id == id && !call.permit.stop.is_cancelled())
    }
    pub(super) fn valid(&self, id: &str) -> bool {
        self.admit(id).is_some()
    }

    pub(super) fn can_apply_edit(&self, id: &str) -> bool {
        self.checked(id, Call::ready_for_edit).is_some()
    }

    // The worker gets the call's deadline and cancellation state but never
    // owns the socket. Dropping the worker must not cancel a queued reply.
    pub(super) fn admit(&self, id: &str) -> Option<Permit> {
        self.checked(id, |_| true)
    }

    fn checked(&self, id: &str, extra: impl FnOnce(&Call) -> bool) -> Option<Permit> {
        #[cfg(test)]
        if id.starts_with("test-") {
            // Channel-only unit fixtures have no transport.
            return Some(Permit::new(Instant::now() + LIMIT));
        }
        let call = self.0.lock().unwrap().upgrade()?;
        (call.id == id && call.valid() && extra(&call)).then(|| call.permit.clone())
    }

    pub(super) fn cancel(&self, id: Option<&str>) -> bool {
        let slot = self.0.lock().unwrap();
        if let Some(call) = slot.upgrade()
            && id.is_none_or(|id| id == call.id)
        {
            call.permit.stop.cancel();
            return true;
        }
        false
    }
}

#[derive(Clone)]
pub(super) struct Permit {
    pub(super) until: Instant,
    pub(super) stop: CancellationToken,
    pub(super) policy: Arc<OnceLock<Vec<(Grant, u16)>>>,
}

impl Permit {
    fn new(until: Instant) -> Self {
        Self {
            until,
            stop: CancellationToken::new(),
            policy: Arc::default(),
        }
    }
}

struct Call {
    id: String,
    stream: UnixStream,
    agent: Process,
    path: PathBuf,
    caller: Process,
    incoming: mpsc::Sender<Value>,
    permit: Permit,
}

impl Call {
    // Older clients may half-close after sending a read request.
    fn connected(&self) -> bool {
        // SAFETY: stream owns the fd throughout this nonblocking call. No
        // bytes are read from the buffer and a broken pipe cannot signal us.
        let rc = unsafe {
            libc::send(
                self.stream.as_raw_fd(),
                b"".as_ptr().cast(),
                0,
                libc::MSG_DONTWAIT | libc::MSG_NOSIGNAL,
            )
        };
        (rc == 0 || io::Error::last_os_error().kind() == io::ErrorKind::WouldBlock)
            && !self.incoming.is_closed()
            && self.caller.alive()
            && self.agent.alive()
            && self.agent.path().as_ref() == Some(&self.path)
    }

    fn valid(&self) -> bool {
        !self.permit.stop.is_cancelled() && Instant::now() < self.permit.until && self.connected()
    }

    fn ready_for_edit(&self) -> bool {
        // On macOS a zero-byte send can succeed after shutdown while another
        // descriptor is open. The bridge sends one request and waits with both
        // halves open. Require a writable socket with no EOF, extra input or error.
        let mut fd = libc::pollfd {
            fd: self.stream.as_raw_fd(),
            events: libc::POLLIN | libc::POLLOUT,
            revents: 0,
        };
        // SAFETY: one initialized descriptor borrowed for this nonblocking poll.
        let ready = unsafe { libc::poll(&mut fd, 1, 0) };
        ready == 1 && fd.revents == libc::POLLOUT
    }

    async fn response(
        &self,
        outgoing: &mut mpsc::Receiver<Vec<u8>>,
        tracked: bool,
    ) -> Option<Vec<u8>> {
        loop {
            let frame = outgoing.recv().await?;
            let mut reply: Value = serde_json::from_slice(&frame).ok()?;
            // A timeout can leave a late reply in this session's queue.
            if reply["request"] != self.id {
                continue;
            }
            let mut data = if reply.get("error").is_some() {
                json!({"error":reply["error"]})
            } else {
                reply["data"].take()
            };
            if tracked {
                encode_for_lua(&mut data);
            }
            return serde_json::to_vec(&data).ok();
        }
    }

    async fn allowed(&self) -> bool {
        let Some(checks) = self.permit.policy.get().filter(|checks| !checks.is_empty()) else {
            return true;
        };
        let checks = checks.clone();
        tokio::task::spawn_blocking(move || checks.iter().all(|(g, right)| g.check(*right).is_ok()))
            .await
            .unwrap_or(false)
    }

    async fn deliver(&self, link: &Link, mut bytes: &[u8]) {
        let mut started = false;
        while !bytes.is_empty() {
            if self.stream.writable().await.is_err() {
                return;
            }
            // Backpressure can separate writes by seconds. Recheck the
            // saved grant after each wait, off the runtime and UI threads.
            if !self.allowed().await {
                if started {
                    return;
                }
                bytes = br#"{"error":"forbidden"}"#;
            }
            if !self.connected() {
                return;
            }
            // Order revoke against each nonblocking write. Never hold the
            // gate while awaiting capacity, checking files or encoding SQL.
            let _slot = link.0.lock().unwrap();
            if self.permit.stop.is_cancelled() || Instant::now() >= self.permit.until {
                return;
            }
            match self.stream.try_write(bytes) {
                Ok(0) => return,
                Ok(n) => {
                    started = true;
                    bytes = &bytes[n..];
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => continue,
                Err(_) => return,
            }
        }
    }

    async fn run(&self, link: &Link, outgoing: &mut mpsc::Receiver<Vec<u8>>, tracked: bool) {
        let _cancel_on_exit = self.permit.stop.clone().drop_guard();
        let mut tick = interval(Duration::from_millis(40));
        let response = self.response(outgoing, tracked);
        tokio::pin!(response);
        loop {
            tokio::select! {
                biased;
                _ = self.permit.stop.cancelled() => break,
                _ = tokio::time::sleep_until(self.permit.until) => break,
                _ = tick.tick() => if !self.connected() { return },
                reply = &mut response => {
                    if let Some(bytes) = reply && self.valid() {
                        tokio::select! {
                            biased;
                            _ = self.permit.stop.cancelled() => (),
                            _ = tokio::time::sleep_until(self.permit.until) => (),
                            _ = self.deliver(link, &bytes) => (),
                        }
                        return;
                    }
                    break;
                }
            }
        }
        self.permit.stop.cancel();
        let reason = if Instant::now() >= self.permit.until {
            "timeout"
        } else {
            "cancelled"
        };
        let _ = self
            .stream
            .try_write(json!({"error":reason}).to_string().as_bytes());
    }
}

impl Route {
    pub(super) fn dispatch(
        &self,
        stream: UnixStream,
        caller: Process,
        until: Instant,
        mut request: Value,
    ) {
        let Ok(mut outgoing) = self.outgoing.clone().try_lock_owned() else {
            tokio::spawn(super::write(stream, json!({"error":"busy"})));
            return;
        };
        let call = Arc::new(Call {
            id: uuid::Uuid::new_v4().simple().to_string(),
            stream,
            agent: self.agent,
            path: self.path.clone(),
            incoming: self.incoming.clone(),
            caller,
            permit: Permit::new(until),
        });
        let tracked = request["type"].as_str().is_some_and(tracked_method);
        request["request"] = json!(call.id);
        let link = self.link.clone();
        *link.0.lock().unwrap() = Arc::downgrade(&call);
        if !call.valid() || outgoing.is_closed() || self.incoming.try_send(request).is_err() {
            return;
        }
        tokio::spawn(async move {
            call.run(&link, &mut outgoing, tracked).await;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncReadExt;

    #[tokio::test]
    async fn revoke_while_the_socket_is_full_discards_the_remaining_bytes() {
        let (stream, mut reader) = UnixStream::pair().unwrap();
        let me = Process::lookup(std::process::id()).unwrap().0;
        let (incoming, _rx) = mpsc::channel(1);
        let link = Link::default();
        let call = Arc::new(Call {
            stream,
            agent: me,
            path: me.path().unwrap(),
            caller: me,
            incoming,
            id: "large".into(),
            permit: Permit::new(Instant::now() + LIMIT),
        });
        *link.0.lock().unwrap() = Arc::downgrade(&call);
        call.stream.writable().await.unwrap();
        // Fill the kernel buffer, then stop polling the writer until revoked.
        let payload = vec![b'x'; 1024 * 1024];
        let mut delivery = Box::pin(call.deliver(&link, &payload));
        assert!(futures_util::poll!(&mut delivery).is_pending());
        assert!(link.cancel(None));
        let mut received = vec![0; payload.len()];
        tokio::time::timeout(Duration::from_secs(2), reader.readable())
            .await
            .unwrap()
            .unwrap();
        let mut delivered = 0;
        while let Ok(n) = reader.try_read(&mut received) {
            assert_ne!(n, 0);
            delivered += n;
        }
        assert!(delivered > 0 && delivered < payload.len());
        tokio::time::timeout(Duration::from_secs(2), delivery)
            .await
            .unwrap();
        drop(call);
        received.clear();
        reader.read_to_end(&mut received).await.unwrap();
        assert!(received.is_empty());
    }
}
