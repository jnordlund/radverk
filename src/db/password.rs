//! SQL Server password changes are LOGIN7 operations, never SQL batches.
use crate::storage::{Error as AppError, Profile, Result, Secret};
use mssql_tds::{
    connection_provider::tds_connection_provider::TdsConnectionProvider, error::Error,
};
use std::time::Duration;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Failure {
    Expired,
    Required,
    Reused,
    Policy,
    Unknown,
}

impl Failure {
    pub(crate) fn message(self) -> &'static str {
        match self {
            Self::Expired => "Your SQL password has expired (18487).",
            Self::Required => "SQL Server requires a password change before sign-in (18488).",
            Self::Reused => "Choose a password different from your current one.",
            Self::Policy => "SQL Server rejected the new password. Check the password policy.",
            Self::Unknown => "Password change unconfirmed. Verify the login before trying again.",
        }
    }
}

pub const EXPIRED: AppError = AppError::Password(Failure::Expired);
pub const REQUIRED: AppError = AppError::Password(Failure::Required);
pub const UNKNOWN: AppError = AppError::Password(Failure::Unknown);
pub const SAVE_FAILED: &str = "Password changed on the server. Update the local password manually.";
pub const REUSED: AppError = AppError::Password(Failure::Reused);
pub const POLICY: AppError = AppError::Password(Failure::Policy);

pub fn required(reason: AppError) -> bool {
    matches!(reason, EXPIRED | REQUIRED)
}

pub(crate) fn reason(error: &Error) -> Option<AppError> {
    let Error::SqlServerError { diagnostics } = error else {
        return None;
    };
    diagnostics.errors.iter().find_map(|e| match e.number {
        18487 => Some(EXPIRED),
        18488 => Some(REQUIRED),
        _ => None,
    })
}

pub fn validate(new: &str, confirm: &str) -> Result<()> {
    if confirm.is_empty() || new.is_empty() {
        return Err("Enter the new password twice.".into());
    }
    if new != confirm {
        return Err("Passwords do not match.".into());
    }
    validate_value(new)
}

fn validate_value(new: &str) -> Result<()> {
    if new.is_empty() || new.chars().any(char::is_control) || new.encode_utf16().count() > 128 {
        return Err("Use at most 128 UTF-16 units without control characters.".into());
    }
    Ok(())
}

fn rejection(error: &Error) -> AppError {
    let Error::SqlServerError { diagnostics } = error else {
        return UNKNOWN;
    };
    for e in &diagnostics.errors {
        match e.number {
            15114..=15119 | 18462..=18468 => return POLICY,
            18471 => {
                return "This login cannot change its password. Contact your administrator.".into();
            }
            18456 => return "Login failed. Check the current password.".into(),
            _ => {}
        }
    }
    UNKNOWN
}

/// An explicit draft password belongs to the unsaved form. Its caller owns
/// the replacement too. Otherwise update the credential used by this profile.
pub fn change(profile: &Profile, draft: Option<&Secret>, new: &Secret) -> Result<()> {
    let matches = change_server(profile, draft, new)?;
    if draft.is_none() {
        store_changed(profile, new)?;
    }
    if !matches {
        return Err("Password changed. Unexpected database after login.".into());
    }
    Ok(())
}

pub fn store_changed(profile: &Profile, new: &Secret) -> Result<()> {
    profile
        .replace_password(new)
        .map_err(|_| SAVE_FAILED.into())
}

/// LOGIN7 reports both the server change and the initial sign-in. Never retry
/// this operation just because the local credential store failed.
pub fn change_server(profile: &Profile, draft: Option<&Secret>, new: &Secret) -> Result<bool> {
    validate_value(new)?;
    let saved;
    let current = match draft {
        Some(value) => value,
        None => {
            saved = profile.password()?;
            &saved
        }
    };
    if new == current {
        return Err(REUSED);
    }
    let cfg = super::config(profile, current)?;
    let mut ctx = cfg.to_client_context();
    ctx.connect_retry_count = 0;
    ctx.change_password = new.to_string();
    let database_matches = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| "Cannot start SQL worker.")?
        .block_on(async {
            let provider = TdsConnectionProvider::new();
            let address = cfg.datasource_string();
            let connect = provider.create_client(ctx, &address, None);
            let client = tokio::time::timeout(Duration::from_secs(20), connect)
                .await
                .map_err(|_| UNKNOWN)?
                .map_err(|e| rejection(&e))?;
            Ok::<_, AppError>(client.database().eq_ignore_ascii_case(&profile.database))
        })?;
    Ok(database_matches)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mssql_tds::error::SqlErrorInfo;

    fn error(numbers: &[u32]) -> Error {
        Error::from_sql_errors(
            numbers
                .iter()
                .map(|&number| SqlErrorInfo {
                    number,
                    message: "private login detail".into(),
                    ..Default::default()
                })
                .collect(),
        )
    }

    #[test]
    fn password_diagnostics_are_numeric_and_redacted() {
        assert_eq!(reason(&error(&[18487])), Some(EXPIRED));
        assert_eq!(reason(&error(&[18456, 18488])), Some(REQUIRED));
        assert_eq!(reason(&error(&[18456])), None);
        assert_eq!(reason(&Error::UsageError("18487".into())), None);
        assert_eq!(rejection(&error(&[18466])), POLICY);
        assert_eq!(rejection(&error(&[15116])), POLICY);
        assert_eq!(
            rejection(&Error::ConnectionClosed("private".into())),
            UNKNOWN
        );
        assert_eq!(rejection(&error(&[4060])), UNKNOWN);
        assert!(!rejection(&error(&[18471])).message().contains("private"));
    }

    #[test]
    fn password_confirmation_preserves_spaces_and_unicode() {
        assert!(validate(" Å🦀 ", " Å🦀 ").is_ok());
        assert!(validate("a ", "a").is_err());
        assert!(validate("", "").is_err());
        assert!(validate("\n", "\n").is_err());
        assert!(validate_value(&"🦀".repeat(65)).is_err());
    }
}
