//! Waiting for a desktop credential lookup must not keep the
//! editor or the object tree busy indefinitely.
use super::{Config, Profile, Result};
use crate::storage::{
    Error,
    pending::{self, CANCELLED, TIMEOUT},
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;

#[derive(Clone, Default)]
pub struct LoginWait {
    waiting: Arc<AtomicBool>,
    started: Arc<std::sync::OnceLock<Instant>>,
    failed: Arc<AtomicBool>,
}

impl LoginWait {
    pub fn waiting_for_keychain(&self) -> bool {
        self.waiting.load(Ordering::Relaxed)
    }

    pub fn elapsed(&self) -> Option<Duration> {
        self.started
            .get()
            .filter(|_| self.waiting_for_keychain())
            .map(Instant::elapsed)
    }

    pub fn failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
    }

    pub fn resolve(
        &self,
        profile: &Profile,
        login: impl FnOnce(&Profile) -> Result<Config> + Send + 'static,
        stop: &CancellationToken,
    ) -> Result<Config> {
        if !profile.needs_keyring() {
            return login(profile);
        }
        let profile = profile.clone();
        let result = self.wait(stop, pending::LIMIT, move || login(&profile));
        self.failed.store(result.is_err(), Ordering::Relaxed);
        result
    }

    fn wait<T: Send + 'static>(
        &self,
        stop: &CancellationToken,
        limit: Duration,
        lookup: impl FnOnce() -> Result<T> + Send + 'static,
    ) -> Result<T> {
        if stop.is_cancelled() {
            return Err(CANCELLED);
        }
        // The native keyring can keep waiting after cancellation. Only this
        // receiver can proceed to connect. A late reply is dropped without SQL.
        let (tx, rx) = mpsc::sync_channel(1);
        let start = Instant::now();
        let _ = self.started.set(start);
        let cancelled = stop.clone();
        std::thread::Builder::new()
            .name("radverk-login".into())
            .spawn(move || {
                if !cancelled.is_cancelled() && start.elapsed() < limit {
                    pending::bind(pending::Request {
                        stop: cancelled,
                        deadline: start + limit,
                    });
                    let _ = tx.send(lookup());
                }
            })
            .map_err(|_| Error::WorkerStopped)?;
        let result = loop {
            let remaining = limit.saturating_sub(start.elapsed());
            let reply = rx.recv_timeout(remaining.min(Duration::from_millis(50)));
            if stop.is_cancelled() {
                break Err(CANCELLED);
            }
            if start.elapsed() >= limit {
                break Err(TIMEOUT);
            }
            match reply {
                Ok(result) => break result,
                Err(RecvTimeoutError::Disconnected) => break Err(Error::WorkerStopped),
                Err(RecvTimeoutError::Timeout) => self.waiting.store(true, Ordering::Relaxed),
            }
        };
        self.waiting.store(false, Ordering::Relaxed);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_keychain_reply_is_discarded_after_timeout() {
        let wait = LoginWait::default();
        let (release, blocked) = mpsc::channel();
        let (dropped, observed) = mpsc::channel();
        struct Reply(mpsc::Sender<()>);
        impl Drop for Reply {
            fn drop(&mut self) {
                let _ = self.0.send(());
            }
        }
        let result = wait.wait(
            &CancellationToken::new(),
            Duration::from_millis(100),
            move || {
                blocked.recv_timeout(Duration::from_secs(3)).unwrap();
                Ok(Reply(dropped))
            },
        );
        assert!(matches!(result, Err(Error::Timeout(_))));
        assert!(!wait.waiting_for_keychain());
        release.send(()).unwrap();
        observed.recv_timeout(Duration::from_secs(2)).unwrap();
    }

    #[test]
    fn cancelled_request_never_starts_keychain_lookup() {
        let stop = CancellationToken::new();
        stop.cancel();
        let result = LoginWait::default().wait::<()>(&stop, Duration::from_secs(1), || {
            panic!("unexpected lookup")
        });
        assert!(matches!(result, Err(Error::Message(_))));
    }
}
