//! Only simultaneous operator reads may share a secret. The registry holds
//! neither passwords nor login configurations. Agent reads bypass it entirely.
use super::{Error, Result, Secret};
use std::{
    cell::OnceCell,
    collections::HashMap,
    sync::{LazyLock, Mutex, mpsc},
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;

pub const LIMIT: Duration = Duration::from_secs(60);
pub const TIMEOUT: Error = if cfg!(target_os = "macos") {
    Error::Timeout("Keychain timed out after 60s. Check the macOS prompt.")
} else {
    Error::Timeout("Secret Service timed out after 60s. Check your desktop keyring.")
};
pub const CANCELLED: Error = if cfg!(target_os = "macos") {
    Error::Message("Cancelled while waiting for Keychain.")
} else {
    Error::Message("Cancelled while waiting for Secret Service.")
};

#[derive(Clone)]
pub(crate) struct Request {
    pub stop: CancellationToken,
    pub deadline: Instant,
}
impl Request {
    fn check(&self) -> Result<()> {
        if self.stop.is_cancelled() {
            Err(CANCELLED)
        } else if Instant::now() >= self.deadline {
            Err(TIMEOUT)
        } else {
            Ok(())
        }
    }
}

// Login callbacks take just a profile. Bind the request on the one-shot
// login thread, never the UI, SQL session thread or a reusable pool thread.
thread_local! {
    static LOGIN: OnceCell<Request> = const { OnceCell::new() };
}
pub(crate) fn bind(request: Request) {
    LOGIN.with(|cell| assert!(cell.set(request).is_ok()));
}

type Waiter = (Request, mpsc::Sender<Result<Secret>>);
struct Flight {
    id: u64,
    waiters: Vec<Waiter>,
}
#[derive(Default)]
struct Registry {
    next: u64,
    reads: HashMap<String, Flight>,
}
static PENDING: LazyLock<Mutex<Registry>> = LazyLock::new(Default::default);

fn lock_registry() -> std::sync::MutexGuard<'static, Registry> {
    PENDING.lock().unwrap_or_else(|e| e.into_inner())
}

impl Registry {
    fn prune(&mut self, account: &str) {
        if let Some(flight) = self.reads.get_mut(account) {
            flight.waiters.retain(|(r, _)| r.check().is_ok());
            if flight.waiters.is_empty() {
                self.reads.remove(account);
            }
        }
    }

    fn active(&mut self, account: &str, id: u64) -> bool {
        self.prune(account);
        self.reads
            .get(account)
            .is_some_and(|flight| flight.id == id)
    }
}

pub(super) fn read(
    account: String,
    lookup: impl FnOnce() -> Result<Secret> + Send + 'static,
) -> Result<Secret> {
    let request = LOGIN
        .with(|cell| cell.get().cloned())
        .unwrap_or_else(|| Request {
            stop: CancellationToken::new(),
            deadline: Instant::now() + LIMIT,
        });
    read_for(account, request, lookup)
}

fn read_for(
    account: String,
    request: Request,
    lookup: impl FnOnce() -> Result<Secret> + Send + 'static,
) -> Result<Secret> {
    request.check()?;
    let (tx, rx) = mpsc::channel();
    let mut registry = lock_registry();
    registry.prune(&account);
    if let Some(flight) = registry.reads.get_mut(&account) {
        flight.waiters.push((request.clone(), tx));
    } else {
        registry.next += 1;
        let id = registry.next;
        registry.reads.insert(
            account.clone(),
            Flight {
                id,
                waiters: vec![(request.clone(), tx)],
            },
        );
        let key = account.clone();
        let spawned = std::thread::Builder::new()
            .name("radverk-credential".into())
            .spawn(move || {
                if !lock_registry().active(&key, id) {
                    return;
                }
                // The native prompt can outlive every subscriber.
                let reply = std::panic::catch_unwind(std::panic::AssertUnwindSafe(lookup))
                    .unwrap_or(Err(Error::WorkerStopped));
                let waiters = {
                    let mut reads = lock_registry();
                    if !reads.active(&key, id) {
                        return;
                    }
                    reads.reads.remove(&key).unwrap().waiters
                };
                for (r, tx) in waiters {
                    if r.check().is_ok() {
                        let _ = tx.send(reply.clone());
                    }
                }
            });
        if spawned.is_err() {
            registry.reads.remove(&account);
            return Err(Error::WorkerStopped);
        }
    }
    drop(registry);
    loop {
        let remaining = request.deadline.saturating_duration_since(Instant::now());
        let reply = rx.recv_timeout(remaining.min(Duration::from_millis(50)));
        if let Err(error) = request.check() {
            lock_registry().prune(&account);
            return Err(error);
        }
        match reply {
            Ok(result) => return result,
            Err(mpsc::RecvTimeoutError::Disconnected) => return Err(Error::WorkerStopped),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    const LIMIT_TEST: Duration = Duration::from_secs(5);

    fn request() -> Request {
        Request {
            stop: CancellationToken::new(),
            deadline: Instant::now() + LIMIT_TEST,
        }
    }

    fn delayed(
        account: &'static str,
        request: Request,
    ) -> (mpsc::Sender<()>, thread::JoinHandle<Result<Secret>>) {
        let (entered, started) = mpsc::channel();
        let (release, blocked) = mpsc::channel();
        let handle = thread::spawn(move || {
            read_for(account.into(), request, move || {
                entered.send(()).unwrap();
                blocked.recv_timeout(LIMIT_TEST).unwrap();
                Ok(Secret::new("first".into()))
            })
        });
        started.recv_timeout(LIMIT_TEST).unwrap();
        (release, handle)
    }

    #[test]
    fn concurrent_reads_share_only_the_lookup_and_cancel_independently() {
        let account = "shared-login";
        let first = request();
        let (release, worker) = delayed(account, first.clone());
        let next = thread::spawn(move || {
            read_for(account.into(), request(), || Err(Error::WorkerStopped))
        });
        while lock_registry().reads[account].waiters.len() != 2 {
            assert!(Instant::now() < first.deadline);
            thread::sleep(Duration::from_millis(1));
        }
        let other = read_for("another-login".into(), request(), || {
            Ok(Secret::new("other".into()))
        })
        .unwrap();
        assert_eq!(other.as_str(), "other");
        first.stop.cancel();
        assert!(matches!(worker.join().unwrap(), Err(Error::Message(_))));
        release.send(()).unwrap();
        assert_eq!(next.join().unwrap().unwrap().as_str(), "first");
        assert!(read_for(account.into(), request(), || Err(Error::WorkerStopped)).is_err());
    }

    #[test]
    fn one_waiter_timing_out_does_not_cancel_a_shared_lookup() {
        let account = "shared-timeout";
        let (release, worker) = delayed(account, request());
        let mut shorter = request();
        shorter.deadline = Instant::now() + Duration::from_millis(250);
        let result = read_for(account.into(), shorter, || Err(Error::WorkerStopped));
        assert!(matches!(result, Err(Error::Timeout(_))));
        assert_eq!(lock_registry().reads[account].waiters.len(), 1);
        release.send(()).unwrap();
        assert_eq!(worker.join().unwrap().unwrap().as_str(), "first");
        assert!(!lock_registry().reads.contains_key(account));
    }

    #[test]
    fn expired_lookup_cannot_supply_a_retry() {
        let account = "expired-login";
        let mut first = request();
        first.deadline = Instant::now() + Duration::from_millis(250);
        let (release, worker) = delayed(account, first);
        assert!(matches!(worker.join().unwrap(), Err(Error::Timeout(_))));
        assert!(!lock_registry().reads.contains_key(account));
        let retry = read_for(account.into(), request(), move || {
            release.send(()).unwrap();
            Ok(Secret::new("fresh".into()))
        });
        assert_eq!(retry.unwrap().as_str(), "fresh");
    }
}
