//! Integrated SQL Server login uses the current Unix credential cache.
//! Run checks on the same connection worker as the driver, never in the UI.
use crate::{diagnostics::Diagnostics, storage::Result};
use mssql_tds::{error::Error, security::SecurityError};
use std::{
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const TICKET: &str = "Kerberos ticket missing or expired. Check klist and run kinit.";
const SPN: &str = "Check DNS and the SQL Server SPN (MSSQLSvc/fqdn:port) with your admin.";
const LIBRARY: &str = "Kerberos needs a working GSSAPI library (libgssapi_krb5).";
const KLIST: &str = "Cannot run klist. Install the Kerberos client tools.";

pub(super) fn config(
    profile: &crate::storage::Profile,
    check: impl FnOnce() -> Result<()>,
) -> Result<crate::db::Config> {
    check()?;
    super::authenticated(profile, mssql_rs::AuthMethod::integrated())
}

pub(super) fn check(diag: &Diagnostics) -> Result<()> {
    #[cfg(target_os = "macos")]
    let (program, flag) = ("/usr/bin/klist", "-t");
    #[cfg(not(target_os = "macos"))]
    let (program, flag) = ("klist", "-s");
    check_ticket(Command::new(program).arg(flag), diag)?;
    #[cfg(unix)]
    mssql_tds::security::GssapiContext::check_availability().map_err(|_| {
        diag.record(
            "Kerberos",
            "GSSAPI initialization",
            "Library unavailable",
            LIBRARY,
        );
        LIBRARY
    })?;
    Ok(())
}

fn check_ticket(cmd: &mut Command, diag: &Diagnostics) -> Result<()> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| {
            diag.record(
                "Kerberos",
                "Ticket cache check",
                "Cannot start klist",
                KLIST,
            );
            KLIST
        })?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                return if status.success() {
                    Ok(())
                } else {
                    if let Some(code) = status.code() {
                        diag.record(
                            "Kerberos",
                            "Ticket cache check",
                            format!("klist · Exit status {code}"),
                            "Run klist here and check the ticket lifetime.",
                        );
                    }
                    Err(TICKET.into())
                };
            }
            Ok(None) if start.elapsed() < Duration::from_secs(5) => {
                thread::sleep(Duration::from_millis(25))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                diag.record(
                    "Kerberos",
                    "Ticket cache check",
                    "klist did not finish",
                    "Run klist in this terminal.",
                );
                return Err("Cannot check the Kerberos ticket. Run klist in this terminal.".into());
            }
        }
    }
}

enum Failure {
    Library,
    Ticket,
    Spn,
    Context,
    Denied,
    Other,
}

// GSS-API major status contains a routine error in bits 16..23.
// The optional provider message is localized and can contain private names.
fn context_failure(major: u32) -> Failure {
    match (major >> 16) & 0xff {
        2 | 3 => Failure::Spn,          // BAD_NAME, BAD_NAMETYPE
        7 | 10..=12 => Failure::Ticket, // NO_CRED, defective or expired credentials/context
        _ => Failure::Context,
    }
}

fn classify(error: &SecurityError) -> Failure {
    use SecurityError::*;
    match error {
        LoadLibraryFailed(_) | NotSupported(_) => Failure::Library,
        CredentialsExpired | NoCredentials | AcquireCredentialsFailed { .. } => Failure::Ticket,
        TargetUnknown(_) | InvalidSpnFormat(_) => Failure::Spn,
        InitContextFailed { code, .. } => context_failure(*code),
        #[cfg(unix)]
        GssapiError { major, .. } => context_failure(*major),
        AuthenticationDenied(_) => Failure::Denied,
        _ => Failure::Other,
    }
}

pub(super) fn tds_error(kerberos: bool, error: &Error, default: &'static str) -> &'static str {
    match error {
        Error::CertificateMismatch => {
            return "Server certificate does not match the profile pin. Verify the server and certificate.";
        }
        Error::CertificateExpired => {
            return "Server certificate expired. Verify the replacement before updating the profile.";
        }
        _ => {}
    }
    if !kerberos {
        return default;
    }
    let Error::Security(error) = error else {
        return default;
    };
    match classify(error) {
        Failure::Library => LIBRARY,
        Failure::Ticket => TICKET,
        Failure::Spn => SPN,
        Failure::Context => {
            "Kerberos failed. Check klist, realm, clock, DNS and MSSQLSvc/fqdn:port SPN."
        }
        Failure::Denied => {
            "Kerberos login denied. Check the current principal and SQL permissions."
        }
        Failure::Other => {
            "Kerberos login failed. Check your ticket, SQL Server SPN and permissions."
        }
    }
}
pub(super) fn diagnose(diag: &Diagnostics, error: &Error) {
    use SecurityError::*;
    let Error::Security(reason) = error else {
        return;
    };
    let (stage, code) = match reason {
        AcquireCredentialsFailed { code, .. } => ("Acquire credentials", format!("GSSAPI {code}")),
        InitContextFailed { code, .. } => ("Initialize context", format!("GSSAPI {code}")),
        #[cfg(unix)]
        GssapiError { major, minor, .. } => (
            "Security context",
            format!("GSSAPI major {major} · minor {minor}"),
        ),
        TargetUnknown(_) | InvalidSpnFormat(_) => {
            ("Resolve service", "Unknown or invalid SPN".into())
        }
        LoadLibraryFailed(_) | NotSupported(_) => {
            ("GSSAPI initialization", "Library unavailable".into())
        }
        CredentialsExpired | NoCredentials => ("Acquire credentials", "No valid ticket".into()),
        _ => ("Authentication", "Security context failed".into()),
    };
    let next = match classify(reason) {
        Failure::Spn => "Verify DNS, realm and MSSQLSvc/fqdn:port with your admin.",
        Failure::Ticket => "Run klist here and check the default principal and expiry.",
        Failure::Library => "Check that libgssapi_krb5 is installed and accessible.",
        _ => "Check the realm, clock, SPN and SQL login permissions.",
    };
    diag.record("Kerberos", stage, code, next);
}

pub(super) fn connection_error(
    kerberos: bool,
    error: mssql_rs::Error,
    default: &'static str,
) -> &'static str {
    match error {
        mssql_rs::Error::Tds(error) => tds_error(kerberos, &error, default),
        _ => default,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::{Profile, Secret};
    use mssql_tds::{connection::client_context::TdsAuthenticationMethod, core::EncryptionSetting};

    fn fixture() -> Profile {
        toml::from_str(
            r#"
id="11111111-2222-4333-8444-555555555555"
name="work"
host="sql.example.test"
environment="DEV"
group=""
port=1433
database="Sample"
kerberos=true
"#,
        )
        .unwrap()
    }

    #[test]
    fn current_credentials_only_with_verified_tls() {
        let mut p = fixture();
        assert!(p.password().is_err());
        assert!(crate::db::config(&p, &Secret::new("unused".into())).is_err());
        assert!(matches!(
            config(&p, || Err(TICKET.into())),
            Err(crate::storage::Error::Message(TICKET))
        ));
        let ctx = config(&p, || Ok(())).unwrap().to_client_context();
        assert!(matches!(
            ctx.tds_authentication_method,
            TdsAuthenticationMethod::SSPI
        ));
        assert!(ctx.user_name.is_empty() && ctx.password.is_empty() && ctx.access_token.is_none());
        assert!(matches!(
            ctx.encryption_options.mode,
            EncryptionSetting::Required
        ));
        assert!(!ctx.encryption_options.trust_server_certificate);
        p.server_certificate = Some(
            crate::storage::ServerCertificate::from_file(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/server.pem"
            ))
            .unwrap(),
        );
        let pinned = config(&p, || Ok(())).unwrap();
        let tls = pinned.to_client_context().encryption_options;
        assert!(tls.server_certificate.unwrap().is_file() && !tls.trust_server_certificate);
        p.trust_server_certificate = true;
        assert!(p.validate().is_err());
        p.trust_server_certificate = false;
        p.user = "forbidden".into();
        assert!(p.validate().is_err());
        p.user.clear();
        p.entra = Some(crate::entra::Entra {
            method: crate::entra::Method::AzureCli,
            tenant: p.id.clone(),
            client_id: None,
        });
        assert!(p.validate().is_err());
        p.entra = None;
        for host in ["localhost", "127.0.0.1", "bad..example.test", "::1"] {
            p.host = host.into();
            assert!(p.validate().is_err());
        }
    }

    #[test]
    fn named_instance_uses_the_fqdn_and_no_explicit_port() {
        let mut p = fixture();
        p.port = None;
        p.instance = Some("ANALYTICS".into());
        let cfg = config(&p, || Ok(())).unwrap();
        assert_eq!(cfg.datasource_string(), r"tcp:sql.example.test\ANALYTICS");
        assert!(
            !cfg.to_client_context()
                .encryption_options
                .trust_server_certificate
        );
    }

    #[test]
    fn driver_errors_have_fixed_guidance_and_do_not_disclose_names() {
        use SecurityError::*;
        for (error, expected) in [
            (NoCredentials, TICKET),
            (CredentialsExpired, TICKET),
            (LoadLibraryFailed("private path".into()), LIBRARY),
            (TargetUnknown("private host".into()), SPN),
            (
                InitContextFailed {
                    code: 2 << 16,
                    message: "private host".into(),
                },
                SPN,
            ),
            (
                InitContextFailed {
                    code: 11 << 16,
                    message: "private user".into(),
                },
                TICKET,
            ),
        ] {
            let err = Error::Security(error);
            assert_eq!(tds_error(false, &err, "original"), "original");
            assert_eq!(tds_error(true, &err, "original"), expected);
            assert_eq!(
                connection_error(true, mssql_rs::Error::Tds(err), "original"),
                expected
            );
        }
    }

    #[test]
    fn only_ticket_and_gssapi_status_are_available_on_request() {
        for enabled in [false, true] {
            let diag = Diagnostics::new(enabled);
            let error = Error::Security(SecurityError::InitContextFailed {
                code: 2 << 16,
                message: "private-host/private-user".into(),
            });
            diagnose(&diag, &error);
            assert_eq!(diag.detail().is_some(), enabled);
            if let Some(detail) = diag.detail() {
                assert_eq!(detail.code, "GSSAPI 131072");
                assert!(detail.next.contains("MSSQLSvc"));
                assert!(!format!("{detail:?}").contains("private"));
            }
            let diag = Diagnostics::new(enabled);
            assert_eq!(
                check_ticket(
                    Command::new("sh").args(["-c", "echo private >&2; exit 7"]),
                    &diag
                ),
                Err(TICKET.into())
            );
            assert_eq!(
                diag.detail().map(|d| d.code.as_str()),
                enabled.then_some("klist · Exit status 7")
            );
        }
    }

    #[test]
    fn unavailable_ticket_tool_and_empty_cache_are_distinct() {
        assert_eq!(
            check_ticket(
                &mut Command::new("/nonexistent/radverk-test/klist"),
                &Diagnostics::default()
            ),
            Err(KLIST.into())
        );
        assert_eq!(
            check_ticket(
                Command::new("sh").args(["-c", "echo private >&2; exit 1"]),
                &Diagnostics::default()
            ),
            Err(TICKET.into())
        );
    }
}
