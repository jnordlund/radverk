//! Only fixed guidance and portable I/O categories may cross a worker boundary.
//! Never carry driver text, paths or file contents into diagnostics or agent replies.
use std::{fmt, io};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Message(&'static str),
    Io {
        operation: &'static str,
        kind: io::ErrorKind,
    },
    Timeout(&'static str),
    ComparisonCancelled,
    ViewDefinitionRequired,
    DatabaseBusy,
    DatabaseUnavailable,
    WorkerStopped,
    Password(crate::db::password::Failure),
    Entra(crate::entra::Failure),
    Preview,
    PreviewLimit,
    BackupCancelled,
    ProfilesChanged,
    HistoryWarning,
    SecretServiceUnavailable,
}

/// Retain the OS category, never the source text or failing path.
pub trait IoContext<T> {
    fn io_context(self, operation: &'static str) -> Result<T, Error>;
}

impl<T, E: Into<io::Error>> IoContext<T> for Result<T, E> {
    fn io_context(self, operation: &'static str) -> Result<T, Error> {
        self.map_err(|error| Error::io(operation, error.into()))
    }
}

impl Error {
    pub fn io(operation: &'static str, error: io::Error) -> Self {
        Self::Io {
            operation,
            kind: error.kind(),
        }
    }

    /// Agent replies must retain the original guidance, without local I/O details.
    pub(crate) fn guidance(self) -> &'static str {
        match self {
            Self::Io { operation, .. } => operation,
            _ => self.message(),
        }
    }

    /// Short guidance for UI fields that hold static text.
    pub fn message(self) -> &'static str {
        match self {
            Self::Message(text) | Self::Timeout(text) => text,
            Self::Io { kind, operation } => io_reason(kind).unwrap_or(operation),
            Self::ComparisonCancelled => "cancelled",
            Self::ViewDefinitionRequired => "VIEW DEFINITION required on both databases.",
            Self::DatabaseUnavailable => {
                "Cannot open database. Check its name and your access permissions."
            }
            Self::DatabaseBusy => "Database in use. Close its sessions or review options.",
            Self::WorkerStopped => "Worker stopped.",
            Self::Password(reason) => reason.message(),
            Self::Entra(reason) => reason.message(),
            Self::Preview => "Preview failed. Check SELECT access and refresh Objects.",
            Self::PreviewLimit => "Preview exceeds 64 MiB. No rows retained.",
            Self::BackupCancelled => {
                "Cancellation requested. Check the server for partial files or a database."
            }
            Self::ProfilesChanged => "Profiles changed elsewhere. Close and reopen Profiles.",
            Self::HistoryWarning => {
                "Database deleted. History cleanup unconfirmed. Check msdb permissions and history."
            }
            Self::SecretServiceUnavailable => {
                "Secret Service unavailable. Check your desktop keyring and D-Bus session."
            }
        }
    }
}

fn io_reason(kind: io::ErrorKind) -> Option<&'static str> {
    Some(match kind {
        io::ErrorKind::AlreadyExists => "File already exists.",
        io::ErrorKind::PermissionDenied => "Permission denied.",
        io::ErrorKind::NotFound => "File or directory not found.",
        io::ErrorKind::NotADirectory => "Not a directory.",
        io::ErrorKind::IsADirectory => "Expected a file, found a directory.",
        io::ErrorKind::ReadOnlyFilesystem => "Read-only file system.",
        io::ErrorKind::StorageFull => "Disk full.",
        io::ErrorKind::QuotaExceeded => "Disk quota exceeded.",
        io::ErrorKind::WouldBlock => "File is locked.",
        io::ErrorKind::InvalidData => "Invalid file data.",
        io::ErrorKind::FileTooLarge => "File too large.",
        io::ErrorKind::InvalidFilename => "Invalid file name.",
        io::ErrorKind::WriteZero => "Could not write file data.",
        _ => return None,
    })
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Put the cause first so it stays visible in an 80-column terminal.
        if let Self::Io { operation, kind } = self {
            return match io_reason(*kind) {
                Some(reason) => write!(f, "{reason} {operation}"),
                None => write!(f, "{kind}. {operation}"),
            };
        }
        f.write_str(self.message())
    }
}

impl std::error::Error for Error {}

impl From<Error> for io::Error {
    fn from(error: Error) -> Self {
        // The CLI reports io::Error via Debug. Keep the rendered guidance there too.
        match error {
            Error::Io { kind, .. } => Self::new(kind, error.to_string()),
            _ => Self::other(error.to_string()),
        }
    }
}

impl From<&'static str> for Error {
    fn from(text: &'static str) -> Self {
        Self::Message(text)
    }
}

impl From<Error> for String {
    fn from(error: Error) -> Self {
        error.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_errors_keep_the_category_but_never_the_source_or_path() {
        use io::ErrorKind::*;
        for (kind, detail) in [
            (AlreadyExists, "already exists"),
            (PermissionDenied, "permission denied"),
            (NotFound, "not found"),
            (StorageFull, "disk full"),
        ] {
            let source = io::Error::new(kind, "private.sql SELECT * FROM private_table");
            let error = Err::<(), _>(source)
                .io_context("Cannot create file.")
                .unwrap_err();
            assert!(matches!(error, Error::Io { kind: actual, .. } if actual == kind));
            assert!(error.to_string().to_lowercase().contains(detail));
            assert!(error.message().to_lowercase().contains(detail));
            assert_eq!(error.guidance(), "Cannot create file.");
            assert!(!format!("{error} {error:?}").contains("private"));
        }
    }
}
