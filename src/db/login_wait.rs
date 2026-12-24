//! Waiting for an interactive macOS password lookup must not keep the
//! editor or the object tree busy indefinitely.
use super::{Config, Profile, Result};
use crate::storage::Error;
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
pub struct LoginWait(Arc<AtomicBool>);

impl LoginWait {
    pub fn waiting_for_keychain(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    pub fn resolve(
        &self,
        profile: &Profile,
        login: impl FnOnce(&Profile) -> Result<Config> + Send + 'static,
        stop: &CancellationToken,
    ) -> Result<Config> {
        if !cfg!(target_os = "macos") || !profile.uses_password() {
            return login(profile);
        }
        let profile = profile.clone();
        self.wait(stop, Duration::from_secs(60), move || login(&profile))
    }

    fn wait<T: Send + 'static>(
        &self,
        stop: &CancellationToken,
        limit: Duration,
        lookup: impl FnOnce() -> Result<T> + Send + 'static,
    ) -> Result<T> {
        const CANCELLED: Error = Error::Message("Cancelled while waiting for Keychain.");
        const TIMEOUT: Error = Error::Timeout("Keychain timed out. Check the macOS prompt.");
        if stop.is_cancelled() {
            return Err(CANCELLED);
        }
        // Security.framework can keep waiting after cancellation. Only this
        // receiver can proceed to connect. A late reply is dropped without SQL.
        let (tx, rx) = mpsc::sync_channel(1);
        let start = Instant::now();
        let cancelled = stop.clone();
        std::thread::Builder::new()
            .name("radverk-keychain".into())
            .spawn(move || {
                if !cancelled.is_cancelled() && start.elapsed() < limit {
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
                Err(RecvTimeoutError::Timeout) => self.0.store(true, Ordering::Relaxed),
            }
        };
        self.0.store(false, Ordering::Relaxed);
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
