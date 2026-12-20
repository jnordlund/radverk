//! Only fixed guidance and numeric SQL Server codes cross the worker boundary.
use super::{Config, execution, kerberos, password};
use mssql_rs::{ColumnValues, TdsClient};
use mssql_tds::{
    connection::tds_client::{ExecuteOptions, ResultSet, StatementResult},
    error::Error,
};
use std::{io::ErrorKind, time::Duration};
use tokio_util::sync::CancellationToken;

#[derive(Debug, PartialEq, Eq)]
pub enum Field {
    Server,
    Port,
    Certificate,
    Password,
    Database,
}

#[derive(Debug)]
pub struct Failure {
    pub message: &'static str,
    pub field: Option<Field>,
    pub stage: &'static str,
    pub code: String,
}

impl Failure {
    pub fn other(message: &'static str) -> Self {
        Self::new(message, None, "Connection", "No specific code")
    }

    fn new(message: &'static str, field: Option<Field>, stage: &'static str, code: &str) -> Self {
        Self {
            message,
            field,
            stage,
            code: code.into(),
        }
    }

    fn timeout() -> Self {
        Self::new(
            "Connection timed out. Check the server, network and firewall.",
            None,
            "Connection",
            "Timeout",
        )
    }

    fn classify(error: &Error) -> Self {
        use Field::*;
        match error {
            Error::SqlServerError { diagnostics } => {
                let errors = &diagnostics.errors;
                let has = |number| errors.iter().any(|e| e.number == number);
                // A failed database selection can also emit the general login error.
                let (message, field, stage) = if let Some(reason) = password::reason(error) {
                    (reason, Some(Password), "Login")
                } else if has(4060) || has(916) {
                    (
                        "Cannot open database. Check its name and your access permissions.",
                        Some(Database),
                        "Database",
                    )
                } else if has(18456) {
                    (
                        "Login rejected. Check the SQL user, password and login access.",
                        Some(Password),
                        "Login",
                    )
                } else {
                    (
                        "SQL Server rejected the connection. Check the login and database.",
                        None,
                        "Login",
                    )
                };
                let code = errors
                    .iter()
                    .take(4)
                    .map(|e| e.number.to_string())
                    .collect::<Vec<_>>()
                    .join(", ");
                Self {
                    message,
                    field,
                    stage,
                    code,
                }
            }
            Error::Io(e) if e.kind() == ErrorKind::ConnectionRefused => Self::new(
                "Connection refused. Check the server, port and SQL Server service.",
                Some(Port),
                "TCP",
                "Connection refused",
            ),
            Error::Io(e) if e.kind() == ErrorKind::TimedOut => Self::timeout(),
            Error::TimeoutError(_) => Self::timeout(),
            // The resolver and native TLS engines wrap these causes in opaque errors.
            // Match only known signals. Never render the source or the server name.
            Error::Io(e)
                if e.to_string()
                    .starts_with("failed to lookup address information") =>
            {
                Self::new(
                    "Cannot resolve server name. Check the spelling and DNS.",
                    Some(Server),
                    "DNS",
                    "Name resolution failed",
                )
            }
            Error::CertificateExpired | Error::CertificateMismatch => Self::new(
                kerberos::tds_error(false, error, ""),
                Some(Certificate),
                "TLS",
                "Certificate pin check failed",
            ),
            Error::TlsHandshakeError { source, .. } if certificate_failure(&source.to_string()) => {
                Self::new(
                    "TLS certificate verification failed. Check the server name and trusted issuer.",
                    Some(Certificate),
                    "TLS",
                    "Certificate verification failed",
                )
            }
            Error::NoServerCertificate => Self::new(
                "No server certificate received. Check SQL Server TLS settings.",
                Some(Certificate),
                "TLS",
                "Missing certificate",
            ),
            Error::TlsHandshakeError { .. } | Error::TlsError(_) => Self::new(
                "TLS handshake failed. Check the server's TLS configuration.",
                None,
                "TLS",
                "Handshake failed",
            ),
            _ => Self::other("Connection failed. Check the server, port, TLS, database and login."),
        }
    }
}

fn certificate_failure(source: &str) -> bool {
    let source = source.to_ascii_lowercase();
    [
        "certificate verify failed",
        "certificate verification failed",
        "certificate is not trusted",
        "certificate has expired",
        "hostname mismatch",
        "errsectrustnotavailable",
        "errsecnottrusted",
        "errsechostnamemismatch",
    ]
    .iter()
    .any(|marker| source.contains(marker))
}

// A manual test is one login. The driver's normal reconnect delay can hide
// an immediate database rejection for ten seconds.
pub fn run(config: Config, database: &str) -> Result<(), Failure> {
    with_login(config, database, CancellationToken::new(), async |_| Ok(()))
}

/// Discover targets without changing the draft or treating master as a tested target.
pub fn databases(mut config: Config, stop: CancellationToken) -> Result<Vec<String>, Failure> {
    config.database("master");
    with_login(config, "master", stop, async |db| {
        let unavailable = || {
            Failure::new(
                "Cannot list databases. Enter the database name directly.",
                Some(Field::Database),
                "Databases",
                "List unavailable",
            )
        };
        let sql = "SELECT name FROM sys.databases WHERE HAS_DBACCESS(name) = 1 ORDER BY name;";
        let result = db
            .execute(sql.into(), ExecuteOptions::new())
            .await
            .map_err(|_| unavailable())?;
        if !matches!(result, StatementResult::Rows) {
            return Err(unavailable());
        }
        let mut names = Vec::new();
        while let Some(row) = db.next_row().await.map_err(|_| unavailable())? {
            if let [ColumnValues::String(name)] = row.as_slice() {
                let name = name.to_string();
                if !name.trim().is_empty() && !name.chars().any(char::is_control) {
                    names.push(name);
                }
            }
        }
        if !matches!(db.advance().await, Ok(StatementResult::End)) || names.is_empty() {
            return Err(unavailable());
        }
        Ok(names)
    })
    .map_err(|mut failure| {
        if failure.stage == "Database" {
            failure.message = "Cannot open master. Enter the database name directly.";
        } else if failure.field == Some(Field::Password) && !password::required(failure.message) {
            failure.message =
                "Login to master rejected. Check your login or enter the database name directly.";
        }
        failure
    })
}

fn with_login<T>(
    config: Config,
    database: &str,
    stop: CancellationToken,
    action: impl AsyncFnOnce(&mut TdsClient) -> Result<T, Failure>,
) -> Result<T, Failure> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| Failure::other("Cannot start SQL worker."))?
        .block_on(async {
            let work = async {
                let mut client = execution::connect_once(config, None)
                    .await.map_err(|error| Failure::classify(&error))?;
                if !client.database().eq_ignore_ascii_case(database) {
                    return Err(Failure::new(
                        "Unexpected database after login. Check the database name.",
                        Some(Field::Database),
                        "Database",
                        "Unexpected database",
                    ));
                }
                action(&mut client).await
            };
            tokio::select! {
                biased;
                _ = stop.cancelled() => Err(Failure::other("Connection cancelled.")),
                result = tokio::time::timeout(Duration::from_secs(20), work) => result.map_err(|_| Failure::timeout())?,
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mssql_tds::error::SqlErrorInfo;
    use std::io;

    #[test]
    fn database_selection_and_password_change_take_priority_over_login_rejection() {
        for (numbers, field, code) in [
            (vec![18456], Some(Field::Password), "18456"),
            (vec![916, 18456], Some(Field::Database), "916, 18456"),
            (vec![18456, 4060], Some(Field::Database), "18456, 4060"),
            (vec![4060, 18456], Some(Field::Database), "4060, 18456"),
            (vec![18456, 18488], Some(Field::Password), "18456, 18488"),
            (vec![50001], None, "50001"),
        ] {
            let error = Error::from_sql_errors(
                numbers
                    .into_iter()
                    .map(|number| SqlErrorInfo {
                        number,
                        message: "private text".into(),
                        server_name: Some("private host".into()),
                        ..Default::default()
                    })
                    .collect(),
            );
            let failure = Failure::classify(&error);
            assert_eq!(failure.field, field);
            assert_eq!(failure.code, code);
            assert_eq!(password::required(failure.message), code.ends_with("18488"));
            assert!(!format!("{failure:?}").contains("private"));
        }
    }

    #[test]
    fn only_known_network_and_tls_signals_are_classified() {
        let tls = |message: &'static str| Error::TlsHandshakeError {
            source: message.into(),
            expected_host: "private host".into(),
        };
        for (error, stage, field) in [
            (
                Error::Io(io::Error::other(
                    "failed to lookup address information: private",
                )),
                "DNS",
                Some(Field::Server),
            ),
            (
                Error::Io(io::Error::new(ErrorKind::ConnectionRefused, "private")),
                "TCP",
                Some(Field::Port),
            ),
            (
                Error::Io(io::Error::new(ErrorKind::TimedOut, "private")),
                "Connection",
                None,
            ),
            (
                tls("certificate verify failed: private"),
                "TLS",
                Some(Field::Certificate),
            ),
            (tls("private"), "TLS", None),
            (Error::CertificateMismatch, "TLS", Some(Field::Certificate)),
            (
                Error::ConnectionError("private 4060".into()),
                "Connection",
                None,
            ),
        ] {
            let failure = Failure::classify(&error);
            assert_eq!(failure.stage, stage);
            assert_eq!(failure.field, field);
            assert!(!format!("{failure:?}").contains("private"));
        }
    }
}
