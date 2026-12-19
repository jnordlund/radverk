//! Acquire Azure SQL tokens on worker threads. Never send provider diagnostics to the UI.
use crate::storage::{Profile, Result, Secret};
use serde::{Deserialize, Serialize};
use std::{
    io::{BufRead, BufReader, Read},
    process::{Command, Stdio},
    sync::{Arc, LazyLock, Mutex, mpsc},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Method {
    DeviceCode,
    AzureCli,
}
impl Method {
    pub fn label(self) -> &'static str {
        match self {
            Self::DeviceCode => "Entra MFA",
            Self::AzureCli => "Azure CLI",
        }
    }
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entra {
    pub method: Method,
    pub tenant: String,
}

const WRONG: &str = "Entra account or tenant differs from the profile. Check your sign-in.";
const EXPIRED: &str = "Entra token expired. Test the profile again to sign in.";
const CANCELLED: &str = "Entra sign-in cancelled or timed out.";
const CLI: &str = "Azure CLI sign-in failed. Check az login and the active subscription.";
const DEVICE: &str = "Device sign-in failed. Check the tenant, client ID and Azure SQL consent.";
const MISSING: &str = "Install Azure CLI 2.54+ and run az login for this profile.";
const PYTHON: &str = "Install Python 3 and the msal package in the active environment.";

#[derive(Clone, Default)]
pub struct SignIn {
    pub stop: CancellationToken,
    code: Arc<Mutex<Option<Secret>>>,
}
impl SignIn {
    pub fn code(&self) -> Option<Secret> {
        self.code.lock().ok()?.clone()
    }
    // Explicit tests always verify the provider's current identity.
    pub fn authenticate(&self, p: &Profile, show: impl Fn(&str)) -> Result<()> {
        p.validate()?;
        let Some(a) = &p.entra else { return Ok(()) };
        if let Ok(mut cache) = CACHE.lock() {
            cache.retain(|entry| !entry.matches(p));
        }
        let result = match a.method {
            Method::AzureCli => cli(p, self),
            Method::DeviceCode => device(a, self, show),
        };
        if let Ok(mut code) = self.code.lock() {
            *code = None;
        }
        let token = result?;
        if self.stop.is_cancelled() {
            return Err(CANCELLED);
        }
        save(p, token)
    }
}

#[derive(Deserialize)]
struct Token {
    #[serde(rename = "accessToken")]
    value: String,
    expires_on: u64,
    tenant: String,
    account: Option<String>,
}
struct Entry {
    profile: Profile,
    secret: Secret,
    expires: u64,
}
impl Entry {
    fn matches(&self, p: &Profile) -> bool {
        // A tab may change databases on the same Azure SQL server.
        self.profile.id == p.id
            && self.profile.entra == p.entra
            && self.profile.user == p.user
            && self.profile.host == p.host
            && self.profile.port == p.port
            && self.profile.server_certificate == p.server_certificate
    }
}
static CACHE: LazyLock<Mutex<Vec<Entry>>> = LazyLock::new(Default::default);
fn cutoff() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        + 120
}
fn save(p: &Profile, token: Token) -> Result<()> {
    let secret = Secret::new(token.value);
    let auth = p.entra.as_ref().ok_or(WRONG)?;
    if !auth.tenant.eq_ignore_ascii_case(&token.tenant)
        || !token
            .account
            .is_some_and(|s| p.user.eq_ignore_ascii_case(&s))
    {
        return Err(WRONG);
    }
    if token.expires_on <= cutoff() || secret.is_empty() {
        return Err(EXPIRED);
    }
    let mut cache = CACHE.lock().map_err(|_| EXPIRED)?;
    cache.retain(|v| v.expires > cutoff() && !v.matches(p));
    cache.push(Entry {
        profile: p.clone(),
        secret,
        expires: token.expires_on,
    });
    Ok(())
}
pub(crate) fn forget(id: &str) {
    if let Ok(mut cache) = CACHE.lock() {
        cache.retain(|e| e.profile.id != id);
    }
}
pub(crate) fn token(p: &Profile) -> Result<Secret> {
    let auth = p.entra.as_ref().ok_or(WRONG)?;
    let cached = || {
        let mut cache = CACHE.lock().ok()?;
        cache.retain(|v| v.expires > cutoff());
        cache
            .iter()
            .find(|e| e.matches(p))
            .map(|e| e.secret.clone())
    };
    if let Some(secret) = cached() {
        return Ok(secret);
    }
    if auth.method == Method::DeviceCode {
        return Err("Entra sign-in needed or expired. Open Profiles and press t to sign in.");
    }
    SignIn::default().authenticate(p, |_| {})?;
    cached().ok_or(EXPIRED)
}

// stdout stays on a private pipe. Drain it concurrently so neither a large response
// nor a device flow waiting for the user can block cancellation.
fn run(
    mut cmd: Command,
    flow: &SignIn,
    missing: &'static str,
    failure: &'static str,
    challenge: Option<&dyn Fn(&str)>,
) -> Result<Secret> {
    if flow.stop.is_cancelled() {
        return Err(CANCELLED);
    }
    let mut child = cmd
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| missing)?;
    let out = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let reader = BufReader::new(out.take(256 * 1024));
        for line in reader.lines() {
            let Ok(line) = line else { break };
            if tx.send(Secret::new(line)).is_err() {
                break;
            }
        }
    });
    let mut data = Secret::default();
    let start = Instant::now();
    let timeout = Duration::from_secs(if challenge.is_some() { 960 } else { 30 });
    let status = loop {
        if flow.stop.is_cancelled() || start.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Err(CANCELLED);
        }
        match rx.recv_timeout(Duration::from_millis(60)) {
            Ok(line) => {
                if let Some(show) = challenge
                    && let Some(code) = line.strip_prefix("CODE ")
                    && (4..=24).contains(&code.len())
                    && code.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
                {
                    if let Ok(mut slot) = flow.code.lock() {
                        *slot = Some(Secret::new(code.into()));
                    }
                    show(code);
                } else {
                    data.push_str(&line);
                    data.push('\n');
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => std::thread::sleep(Duration::from_millis(30)),
                Err(_) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(failure);
                }
            },
        }
    };
    match status.code() {
        Some(0) => Ok(data),
        Some(12) if challenge.is_some() => Err(PYTHON),
        Some(13) if challenge.is_some() => Err(CANCELLED),
        _ => Err(failure),
    }
}
fn device(a: &Entra, flow: &SignIn, show: impl Fn(&str)) -> Result<Token> {
    let client = std::env::var("RADVERK_ENTRA_CLIENT_ID")
        .ok()
        .and_then(|s| Uuid::parse_str(&s).ok())
        .ok_or("Set RADVERK_ENTRA_CLIENT_ID to your public application's client ID.")?;
    let mut cmd = Command::new("python3");
    cmd.args([
        "-I",
        "-c",
        include_str!("entra/device.py"),
        &a.tenant,
        &client.to_string(),
    ]);
    let data = run(cmd, flow, PYTHON, DEVICE, Some(&show))?;
    serde_json::from_str(&data).map_err(|_| DEVICE)
}

#[derive(Deserialize, PartialEq, Eq)]
struct Account {
    id: String,
    #[serde(rename = "tenantId")]
    tenant: String,
    user: User,
}
#[derive(Deserialize, PartialEq, Eq)]
struct User {
    name: String,
    #[serde(rename = "type")]
    kind: String,
}
fn cli(p: &Profile, flow: &SignIn) -> Result<Token> {
    acquire_cli(p, |args| {
        let mut cmd = Command::new("az");
        cmd.arg("account")
            .args(args)
            .args(["--output", "json", "--only-show-errors"]);
        run(cmd, flow, MISSING, CLI, None)
    })
}
fn acquire_cli(p: &Profile, call: impl Fn(&[&str]) -> Result<Secret>) -> Result<Token> {
    let current = || -> Result<Account> {
        let a: Account = serde_json::from_str(&call(&["show"])?).map_err(|_| CLI)?;
        if a.user.kind != "user"
            || !a.user.name.eq_ignore_ascii_case(&p.user)
            || !a
                .tenant
                .eq_ignore_ascii_case(&p.entra.as_ref().ok_or(WRONG)?.tenant)
            || Uuid::parse_str(&a.id).is_err()
        {
            return Err(WRONG);
        }
        Ok(a)
    };
    let account = current()?;
    // Pin the subscription, then recheck the active account to catch concurrent az login/set.
    let json = call(&[
        "get-access-token",
        "--resource",
        "https://database.windows.net/",
        "--subscription",
        &account.id,
    ])?;
    if current()? != account {
        return Err(WRONG);
    }
    let mut token: Token = serde_json::from_str(&json).map_err(|_| CLI)?;
    token.account = Some(account.user.name);
    Ok(token)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    const TENANT: &str = "11111111-2222-4333-8444-555555555555";
    const USER: &str = "dev@example.test";
    const SUB: &str = "22222222-2222-4333-8444-555555555555";
    fn profile(method: Method) -> Profile {
        Profile {
            id: Uuid::new_v4().to_string(),
            name: "test".into(),
            group: String::new(),
            environment: "DEV".into(),
            host: "example.database.windows.net".into(),
            port: 1433,
            database: "Sample".into(),
            user: USER.into(),
            kerberos: false,
            entra: Some(Entra {
                method,
                tenant: TENANT.into(),
            }),
            color: None,
            trust_server_certificate: false,
            server_certificate: None,
            #[cfg(target_os = "linux")]
            secret_service: false,
        }
    }
    fn fake_account(user: &str) -> Secret {
        Secret::new(
            serde_json::json!({"id":SUB,"tenantId":TENANT,"user":{"name":user,"type":"user"}})
                .to_string(),
        )
    }
    fn fake_token(tenant: &str, expires: u64) -> Secret {
        Secret::new(serde_json::json!({"tenant":tenant,"expires_on":expires,"accessToken":"fake-access-token"}).to_string())
    }

    #[test]
    fn cli_checks_both_sides_of_acquisition_and_pins_the_subscription() {
        let p = profile(Method::AzureCli);
        let acquired = Cell::new(false);
        let token = acquire_cli(&p, |args| {
            if args == ["show"] {
                return Ok(fake_account(USER));
            }
            assert_eq!(
                args,
                [
                    "get-access-token",
                    "--resource",
                    "https://database.windows.net/",
                    "--subscription",
                    SUB
                ]
            );
            acquired.set(true);
            Ok(fake_token(TENANT, cutoff() + 600))
        })
        .unwrap();
        assert!(acquired.get());
        save(&p, token).unwrap();
        let mut other_db = p.clone();
        other_db.database = "Other".into();
        let cfg = crate::db::login(&other_db).unwrap();
        assert_eq!(
            cfg.to_client_context().access_token.as_deref(),
            Some("fake-access-token")
        );
        other_db.server_certificate = Some(
            crate::storage::ServerCertificate::from_file(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/server.pem"
            ))
            .unwrap(),
        );
        assert!(!CACHE.lock().unwrap().iter().any(|e| e.matches(&other_db)));
        save(
            &other_db,
            Token {
                value: "fake-access-token".into(),
                tenant: TENANT.into(),
                expires_on: cutoff() + 600,
                account: Some(USER.into()),
            },
        )
        .unwrap();
        let cfg = crate::db::login(&other_db).unwrap();
        let tls = cfg.to_client_context().encryption_options;
        assert!(tls.server_certificate.unwrap().is_file() && !tls.trust_server_certificate);
        assert!(!toml::to_string(&p).unwrap().contains("fake-access-token"));
        assert!(p.password().is_err());
        assert!(crate::db::config(&p, &Secret::default()).is_err());
        forget(&p.id);

        let switched = Cell::new(false);
        assert!(matches!(
            acquire_cli(&p, |args| {
                if args == ["show"] {
                    return Ok(fake_account(if switched.get() {
                        "other@example.test"
                    } else {
                        USER
                    }));
                }
                switched.set(true);
                Ok(fake_token(TENANT, cutoff() + 600))
            }),
            Err(WRONG)
        ));
        for (tenant, expires, error) in [(SUB, cutoff() + 600, WRONG), (TENANT, 1, EXPIRED)] {
            let token = acquire_cli(&p, |args| {
                Ok(if args == ["show"] {
                    fake_account(USER)
                } else {
                    fake_token(tenant, expires)
                })
            })
            .unwrap();
            assert_eq!(save(&p, token), Err(error));
        }
    }

    #[test]
    fn device_token_is_bound_to_login_and_expires_without_a_fallback() {
        let p = profile(Method::DeviceCode);
        let result = |user: &str| Token {
            value: "device-token".into(),
            expires_on: cutoff() + 3600,
            tenant: TENANT.into(),
            account: Some(user.into()),
        };
        assert_eq!(save(&p, result("other@example.test")), Err(WRONG));
        save(&p, result(USER)).unwrap();
        let mut changed = p.clone();
        changed.host = "another.database.windows.net".into();
        assert!(token(&changed).is_err());
        changed.host = "outside.example.test".into();
        assert!(changed.validate().is_err());
        assert!(crate::db::login(&p).is_ok());
        CACHE
            .lock()
            .unwrap()
            .iter_mut()
            .find(|e| e.matches(&p))
            .unwrap()
            .expires = 1;
        assert!(crate::db::login(&p).is_err());
    }

    #[test]
    fn missing_cli_cancellation_and_provider_errors_are_redacted() {
        let sign_in = SignIn::default();
        assert!(matches!(
            run(
                Command::new("/nonexistent/radverk-test/az"),
                &sign_in,
                MISSING,
                CLI,
                None
            ),
            Err(MISSING)
        ));
        let mut fake = Command::new("sh");
        fake.args(["-c", "echo CODE DEMO123; exec sleep 15"]);
        let cancel = |code: &str| {
            assert_eq!(code, "DEMO123");
            sign_in.stop.cancel();
        };
        let start = Instant::now();
        assert!(matches!(
            run(fake, &sign_in, PYTHON, DEVICE, Some(&cancel)),
            Err(CANCELLED)
        ));
        assert!(start.elapsed() < Duration::from_secs(5));
        let mut failure = Command::new("sh");
        failure.args(["-c", "echo private >&2; echo private; exit 1"]);
        assert!(matches!(
            run(failure, &SignIn::default(), MISSING, CLI, None),
            Err(CLI)
        ));
    }
}
