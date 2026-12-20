//! Shared operations for non-interactive clients.
pub mod cache;
pub mod compare;
pub mod metadata;
pub mod modules;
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
    #[serde(skip_serializing_if = "Option::is_none")]
    sql_number: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    batch_line: Option<u32>,
}

impl Error {
    pub const fn new(code: &'static str, message: &'static str) -> Self {
        Self {
            code,
            message,
            sql_number: None,
            batch_line: None,
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

use crate::storage::Profile;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// A fresh, short-lived connection, with the password obtained by policy.
/// Preserve operation errors separately from the adapter's connection errors.
pub fn discover(
    profile: &Profile,
    database: Option<&str>,
    request: metadata::Request<'_>,
) -> Result<Output> {
    read(
        profile,
        database,
        CancellationToken::new(),
        async |client| metadata::run(client, request).await,
    )
}

pub fn inspect(
    profile: &Profile,
    database: Option<&str>,
    request: modules::Request<'_>,
    stop: CancellationToken,
) -> Result<Output> {
    read(profile, database, stop, async |client| {
        modules::run(client, request).await
    })
}

fn read(
    profile: &Profile,
    database: Option<&str>,
    stop: CancellationToken,
    action: impl AsyncFnOnce(&mut mssql_rs::Client) -> Result<Output>,
) -> Result<Output> {
    const TIMED_OUT: &str = "Metadata request timed out.";
    let password = policy::authorize(profile, database, false)?;
    let output = crate::db::with_connection_until(
        profile,
        |profile| crate::db::config(profile, &password),
        stop.clone(),
        Duration::from_secs(20),
        TIMED_OUT,
        async |client| {
            if client.inner_mut().database() != profile.database {
                return Ok(Err(policy::FORBIDDEN));
            }
            Ok(action(client).await)
        },
    )
    .map_err(|message| match message {
        _ if stop.is_cancelled() => Error::new("cancelled", "Metadata request cancelled."),
        crate::storage::Error::Timeout(_) => Error::new("timeout", TIMED_OUT),
        message if crate::db::password::required(message) => {
            Error::new("authentication", message.message())
        }
        _ => Error::new("connection_failed", "Check the target, TLS and SQL login."),
    })??;
    policy::check(profile, database, false)?;
    Ok(output)
}
