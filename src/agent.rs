//! Shared operations for non-interactive clients.
pub mod metadata;
pub mod policy;
pub mod query;

#[derive(Debug)]
pub struct Output {
    pub data: serde_json::Value,
    pub partial: bool,
}

#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct Error {
    pub code: &'static str,
    pub message: &'static str,
}

impl Error {
    pub const fn new(code: &'static str, message: &'static str) -> Self {
        Self { code, message }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

use crate::storage::Profile;
use std::time::Duration;

/// A fresh, short-lived connection, with the password obtained by policy.
/// Preserve operation errors separately from the adapter's connection errors.
pub fn discover(
    profile: &Profile,
    database: Option<&str>,
    request: metadata::Request<'_>,
) -> Result<Output> {
    const TIMED_OUT: &str = "Metadata request timed out.";
    let password = policy::authorize(profile, database, false)?;
    crate::db::with_connection_until(
        profile,
        |profile| crate::db::config(profile, &password),
        tokio_util::sync::CancellationToken::new(),
        Duration::from_secs(20),
        TIMED_OUT,
        async |client| {
            if client.inner_mut().database() != profile.database {
                return Ok(Err(policy::FORBIDDEN));
            }
            Ok(metadata::run(client, request).await)
        },
    )
    .map_err(|message| match message {
        TIMED_OUT => Error::new("timeout", TIMED_OUT),
        message if crate::db::password::required(message) => Error::new("authentication", message),
        _ => Error::new("connection_failed", "Check the target, TLS and SQL login."),
    })?
}
