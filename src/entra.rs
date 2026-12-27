//! Acquire Azure SQL tokens on worker threads. Never send raw provider diagnostics to the UI.
mod diagnose;
use crate::diagnostics::Diagnostics;
use crate::storage::{Error as AppError, Profile, Result, Secret};
use serde::{Deserialize, Serialize};
use std::{
    io::{BufRead, BufReader, Read},
    process::{Command, Stdio},
    sync::{Arc, LazyLock, Mutex, mpsc},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

mod device;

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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_id: Option<Uuid>,
}
impl Entra {
    pub fn parse_client_id(value: &str) -> Result<Uuid> {
        Uuid::parse_str(value).map_err(|_| "Enter a public application client ID (GUID).".into())
    }
}

// A SQL host may select a known cloud, never an arbitrary authority or resource.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Cloud {
    name: &'static str,
    suffix: &'static str,
    authority: &'static str,
    issuer: &'static str,
    resource: &'static str,
    verification: &'static str,
}

const CLOUDS: [Cloud; 3] = [
    Cloud {
        name: "AzureCloud",
        suffix: ".database.windows.net",
        authority: "https://login.microsoftonline.com",
        issuer: "https://login.microsoftonline.com/{tenantid}/v2.0",
        resource: "https://database.windows.net/",
        verification: "https://microsoft.com/devicelogin",
    },
    Cloud {
        name: "AzureUSGovernment",
        suffix: ".database.usgovcloudapi.net",
        authority: "https://login.microsoftonline.us",
        issuer: "https://login.microsoftonline.us/{tenantid}/v2.0",
        resource: "https://database.usgovcloudapi.net/",
        verification: "https://login.microsoftonline.us/common/oauth2/deviceauth",
    },
    Cloud {
        name: "AzureChinaCloud",
        suffix: ".database.chinacloudapi.cn",
        authority: "https://login.chinacloudapi.cn",
        issuer: "https://login.partner.microsoftonline.cn/{tenantid}/v2.0",
        resource: "https://database.chinacloudapi.cn/",
        verification: "https://login.chinacloudapi.cn/common/oauth2/deviceauth",
    },
];

const UNTRUSTED: &str = "Custom Entra host. Verify ownership and set RADVERK_ENTRA_HOSTS=host=AzureCloud or the matching cloud.";

impl Cloud {
    pub(crate) fn for_host(host: &str) -> Option<Self> {
        let host = host.to_ascii_lowercase();
        CLOUDS.into_iter().find(|c| host.ends_with(c.suffix))
    }

    fn resolve(host: &str, trusted: &str) -> Result<Self> {
        if let Some(cloud) = Self::for_host(host) {
            return Ok(cloud);
        }
        // Keep consent outside the profile so editing its host cannot redirect a token.
        let mut matches = trusted
            .split(',')
            .filter_map(|entry| entry.trim().split_once('='))
            .filter(|(name, _)| host.eq_ignore_ascii_case(name));
        let (_, name) = matches.next().ok_or(UNTRUSTED)?;
        if matches.next().is_some() {
            return Err(UNTRUSTED.into());
        }
        CLOUDS
            .into_iter()
            .find(|c| c.name == name)
            .ok_or(UNTRUSTED.into())
    }

    fn for_profile(p: &Profile) -> Result<Self> {
        Self::resolve(
            &p.host,
            &std::env::var("RADVERK_ENTRA_HOSTS").unwrap_or_default(),
        )
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Failure {
    Identity,
    Expired,
    AzureCli,
    Device,
    AzureCliMissing,
    DeviceCodeExpired,
    Denied,
    Cancelled,
}

impl Failure {
    pub(crate) fn message(self) -> &'static str {
        match self {
            Self::Identity => {
                "Entra account or tenant differs from the profile. Check your sign-in."
            }
            Self::Expired => "Entra token expired. Test the profile again to sign in.",
            Self::AzureCli => {
                "Azure CLI sign-in failed. Check az login and the active subscription."
            }
            Self::Device => {
                "Device sign-in failed. Check the tenant, client ID and Azure SQL consent."
            }
            Self::AzureCliMissing => "Install Azure CLI 2.54+ and run az login for this profile.",
            Self::DeviceCodeExpired => "Entra device code expired. Start sign-in again.",
            Self::Denied => "Entra sign-in denied. Check device sign-in policy and consent.",
            Self::Cancelled => "Entra sign-in cancelled or timed out.",
        }
    }
}

const WRONG: AppError = AppError::Entra(Failure::Identity);
const EXPIRED: AppError = AppError::Entra(Failure::Expired);
const CANCELLED: AppError = AppError::Entra(Failure::Cancelled);
const CLI: AppError = AppError::Entra(Failure::AzureCli);
const DEVICE: AppError = AppError::Entra(Failure::Device);
const MISSING: AppError = AppError::Entra(Failure::AzureCliMissing);

#[derive(Clone, Default)]
pub struct SignIn {
    pub diagnostics: Diagnostics,
    pub stop: CancellationToken,
    code: Arc<Mutex<Option<Challenge>>>,
    observed: Arc<Mutex<Option<String>>>,
}
#[derive(Clone)]
pub struct Challenge {
    pub url: &'static str,
    pub code: Secret,
    pub deadline: Instant,
}

impl SignIn {
    pub fn with_diagnostics(diagnostics: Diagnostics) -> Self {
        Self {
            diagnostics,
            ..Self::default()
        }
    }
    pub fn challenge(&self) -> Option<Challenge> {
        let slot = self.code.lock().ok()?;
        slot.as_ref()
            .filter(|c| !self.stop.is_cancelled() && c.deadline > Instant::now())
            .cloned()
    }
    pub fn observed(&self) -> Option<String> {
        self.observed.lock().ok()?.clone()
    }
    pub fn cancel(&self) {
        let _guard = self.code.lock();
        self.stop.cancel();
    }
    // Explicit tests always verify the provider's current identity.
    pub fn authenticate(&self, p: &Profile, show: impl Fn(&Challenge)) -> Result<()> {
        self.sign_in(p, show, true)
            .inspect_err(|error| diagnose::fallback(&self.diagnostics, error))
    }
    fn sign_in(&self, p: &Profile, show: impl Fn(&Challenge), explicit: bool) -> Result<()> {
        p.validate()?;
        let Some(a) = &p.entra else { return Ok(()) };
        let cloud = Cloud::for_profile(p)?;
        if let Ok(mut cache) = CACHE.lock() {
            cache.retain(|entry| !entry.matches(p, cloud));
        }
        let result = match a.method {
            Method::AzureCli => cli(p, cloud, self),
            Method::DeviceCode => {
                device::sign_in(a, cloud, &self.stop, &self.diagnostics, |code, deadline| {
                    let challenge = Challenge {
                        url: cloud.verification,
                        deadline,
                        code,
                    };
                    if let Ok(mut slot) = self.code.lock() {
                        *slot = Some(challenge.clone());
                    }
                    show(&challenge);
                })
            }
        };
        // Serialize final publication with cancellation and replacement codes.
        let mut code = self.code.lock().map_err(|_| CANCELLED)?;
        *code = None;
        let token = result?;
        if a.method == Method::DeviceCode
            && let Ok(mut seen) = self.observed.lock()
        {
            *seen = token
                .account
                .as_ref()
                .map(|name| format!("{} · {}", name, token.tenant));
        }
        if self.stop.is_cancelled() {
            return Err(CANCELLED);
        }
        let mut signed_out = SIGNED_OUT.lock().map_err(|_| CANCELLED)?;
        if !explicit && signed_out.contains(&p.id) {
            return Err(CANCELLED);
        }
        save(p, cloud, token)?;
        signed_out.remove(&p.id);
        Ok(())
    }
}

#[derive(Deserialize)]
struct Token {
    #[serde(rename = "accessToken")]
    value: Secret,
    expires_on: u64,
    tenant: String,
    account: Option<String>,
}
struct Entry {
    cloud: Cloud,
    profile: Profile,
    secret: Secret,
    expires: u64,
}
impl Entry {
    fn matches(&self, p: &Profile, cloud: Cloud) -> bool {
        // A tab may change databases on the same Azure SQL server.
        self.cloud == cloud
            && self.profile.id == p.id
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
fn save(p: &Profile, cloud: Cloud, token: Token) -> Result<()> {
    let secret = token.value;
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
    cache.retain(|v| v.expires > cutoff() && !v.matches(p, cloud));
    cache.push(Entry {
        cloud,
        profile: p.clone(),
        secret,
        expires: token.expires_on,
    });
    Ok(())
}
pub fn cloud_name(p: &Profile) -> Result<&'static str> {
    Ok(Cloud::for_profile(p)?.name)
}
pub fn signed_in(p: &Profile) -> bool {
    Cloud::for_profile(p).is_ok_and(|cloud| {
        CACHE.lock().is_ok_and(|cache| {
            cache
                .iter()
                .any(|e| e.matches(p, cloud) && e.expires > cutoff())
        })
    })
}
// Explicit sign-out must also suppress automatic Azure CLI acquisition.
static SIGNED_OUT: LazyLock<Mutex<std::collections::HashSet<String>>> =
    LazyLock::new(Default::default);
pub fn sign_out(id: &str) {
    let mut guard = SIGNED_OUT.lock().unwrap_or_else(|e| e.into_inner());
    guard.insert(id.into());
    forget(id);
}
pub(crate) fn forget(id: &str) {
    if let Ok(mut cache) = CACHE.lock() {
        cache.retain(|e| e.profile.id != id);
    }
}
pub(crate) fn token(p: &Profile) -> Result<Secret> {
    let auth = p.entra.as_ref().ok_or(WRONG)?;
    let cloud = Cloud::for_profile(p)?;
    let cached = || {
        let mut cache = CACHE.lock().ok()?;
        cache.retain(|v| v.expires > cutoff());
        cache
            .iter()
            .find(|e| e.matches(p, cloud))
            .map(|e| e.secret.clone())
    };
    if let Some(secret) = cached() {
        return Ok(secret);
    }
    if auth.method == Method::DeviceCode
        || SIGNED_OUT.lock().map_err(|_| CANCELLED)?.contains(&p.id)
    {
        return Err(
            "Entra sign-in needed or expired. Open Profiles and press t to sign in.".into(),
        );
    }
    SignIn::default().sign_in(p, |_| {}, false)?;
    cached().ok_or(EXPIRED)
}

// Drain Azure CLI output concurrently so a large response cannot block cancellation.
fn run_cli(mut cmd: Command, flow: &SignIn) -> Result<Secret> {
    if flow.stop.is_cancelled() {
        return Err(CANCELLED);
    }
    let azure = flow.diagnostics.enabled();
    let token = cmd.get_args().any(|arg| arg == "get-access-token");
    let mut child = cmd
        .stdin(Stdio::null())
        .stderr(if azure { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| MISSING)?;
    let errors = child.stderr.take().map(diagnose::azure_reader);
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
    let timeout = Duration::from_secs(30);
    let status = loop {
        if flow.stop.is_cancelled() || start.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Err(CANCELLED);
        }
        match rx.recv_timeout(Duration::from_millis(60)) {
            Ok(line) => {
                data.push_str(&line);
                data.push('\n');
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => std::thread::sleep(Duration::from_millis(30)),
                Err(_) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(CLI);
                }
            },
        }
    };
    if status.success() {
        Ok(data)
    } else {
        if let Some(rx) = errors {
            diagnose::azure(&flow.diagnostics, token, rx);
        }
        Err(CLI)
    }
}

#[derive(Deserialize, PartialEq, Eq)]
struct Account {
    #[serde(rename = "environmentName")]
    environment: String,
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
fn cli(p: &Profile, cloud: Cloud, flow: &SignIn) -> Result<Token> {
    acquire_cli(p, cloud, |args| {
        let mut cmd = Command::new("az");
        cmd.arg("account")
            .args(args)
            .args(["--output", "json", "--only-show-errors"]);
        let json = run_cli(cmd, flow)?;
        if args == ["show"]
            && let Ok(a) = serde_json::from_str::<Account>(&json)
            && let Ok(mut seen) = flow.observed.lock()
        {
            *seen = Some(format!(
                "{} · {} · subscription {}",
                a.user.name, a.tenant, a.id
            ));
        }
        Ok(json)
    })
}
fn acquire_cli(
    p: &Profile,
    cloud: Cloud,
    call: impl Fn(&[&str]) -> Result<Secret>,
) -> Result<Token> {
    let current = || -> Result<Account> {
        let a: Account = serde_json::from_str(&call(&["show"])?).map_err(|_| CLI)?;
        if a.environment != cloud.name {
            return Err(
                "Azure CLI cloud differs from the profile. Check az cloud show and az login."
                    .into(),
            );
        }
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
        cloud.resource,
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
    use crate::storage::Environment;
    use std::cell::Cell;
    pub(super) const TENANT: &str = "11111111-2222-4333-8444-555555555555";
    pub(super) const USER: &str = "dev@example.test";
    pub(super) const SUB: &str = "22222222-2222-4333-8444-555555555555";
    pub(super) fn profile(method: Method) -> Profile {
        Profile {
            id: Uuid::new_v4().to_string(),
            name: "test".into(),
            group: String::new(),
            environment: Environment::Dev,
            host: "example.database.windows.net".into(),
            port: Some(1433),
            instance: None,
            database: "Sample".into(),
            user: USER.into(),
            kerberos: false,
            entra: Some(Entra {
                method,
                tenant: TENANT.into(),
                client_id: None,
            }),
            color: None,
            trust_server_certificate: false,
            server_certificate: None,
            editor: Default::default(),
            #[cfg(target_os = "macos")]
            session_only: false,
            #[cfg(target_os = "linux")]
            secret_service: false,
        }
    }
    fn fake_account(user: &str) -> Secret {
        Secret::new(
            serde_json::json!({"environmentName":"AzureCloud","id":SUB,"tenantId":TENANT,"user":{"name":user,"type":"user"}})
                .to_string(),
        )
    }
    fn fake_token(tenant: &str, expires: u64) -> Secret {
        Secret::new(serde_json::json!({"tenant":tenant,"expires_on":expires,"accessToken":"fake-access-token"}).to_string())
    }

    #[test]
    fn cloud_selection_pins_the_authority_and_sql_audience() {
        for (host, name, authority, resource) in [
            (
                "mi.public.zone.database.windows.net",
                "AzureCloud",
                "https://login.microsoftonline.com",
                "https://database.windows.net/",
            ),
            (
                "sql.DATABASE.USGOVCLOUDAPI.NET",
                "AzureUSGovernment",
                "https://login.microsoftonline.us",
                "https://database.usgovcloudapi.net/",
            ),
            (
                "sql.database.chinacloudapi.cn",
                "AzureChinaCloud",
                "https://login.chinacloudapi.cn",
                "https://database.chinacloudapi.cn/",
            ),
        ] {
            let mut p = profile(Method::AzureCli);
            p.host = host.into();
            let cloud = Cloud::resolve(host, &format!("{host}=WrongCloud")).unwrap();
            assert_eq!(cloud.name, name);
            assert_eq!(cloud.authority, authority);
            assert_eq!(cloud.resource, resource);
            let acquired = Cell::new(false);
            acquire_cli(&p, cloud, |args| {
                if args == ["show"] {
                    return Ok(Secret::new(fake_account(USER).replace("AzureCloud", name)));
                }
                assert_eq!(
                    args,
                    [
                        "get-access-token",
                        "--resource",
                        resource,
                        "--subscription",
                        SUB
                    ]
                );
                acquired.set(true);
                Ok(fake_token(TENANT, cutoff() + 600))
            })
            .unwrap();
            assert!(acquired.get());
            if name != "AzureCloud" {
                assert!(
                    acquire_cli(&p, cloud, |args| {
                        assert_eq!(args, ["show"]);
                        Ok(fake_account(USER))
                    })
                    .is_err()
                );
            }
        }
    }

    #[test]
    fn custom_hosts_require_an_exact_and_unambiguous_cloud_mapping() {
        let trusted = "sql.corp.test=AzureChinaCloud, other.corp.test=AzureCloud";
        assert_eq!(
            Cloud::resolve("SQL.corp.test", trusted).unwrap().name,
            "AzureChinaCloud"
        );
        assert_eq!(
            Cloud::resolve("other.corp.test", trusted).unwrap().name,
            "AzureCloud"
        );
        for host in [
            "corp.test",
            "sub.sql.corp.test",
            "sql.database.windows.net.example",
            "notdatabase.windows.net",
        ] {
            assert_eq!(Cloud::resolve(host, trusted), Err(UNTRUSTED.into()));
        }
        for invalid in [
            "",
            "*.corp.test=AzureCloud",
            "sql.corp.test=https://example.test",
            "sql.corp.test=AzureCloud,SQL.corp.test=AzureChinaCloud",
        ] {
            assert_eq!(
                Cloud::resolve("sql.corp.test", invalid),
                Err(UNTRUSTED.into())
            );
        }
    }

    #[test]
    fn cached_tokens_are_isolated_by_cloud_endpoint_and_identity() {
        let p = profile(Method::DeviceCode);
        let entry = Entry {
            profile: p.clone(),
            cloud: CLOUDS[0],
            secret: Secret::default(),
            expires: cutoff() + 600,
        };
        assert!(entry.matches(&p, CLOUDS[0]));
        assert!(!entry.matches(&p, CLOUDS[1]));
        let changes: &[fn(&mut Profile)] = &[
            |p| p.port = Some(3342),
            |p| p.host = "other.database.windows.net".into(),
            |p| p.user = "other@example.test".into(),
            |p| p.entra.as_mut().unwrap().tenant = SUB.into(),
            |p| p.entra.as_mut().unwrap().client_id = Some(Uuid::new_v4()),
            |p| p.entra.as_mut().unwrap().method = Method::AzureCli,
        ];
        for change in changes {
            let mut other = p.clone();
            change(&mut other);
            assert!(!entry.matches(&other, CLOUDS[0]));
        }
    }

    #[test]
    fn cli_checks_both_sides_of_acquisition_and_pins_the_subscription() {
        let p = profile(Method::AzureCli);
        let acquired = Cell::new(false);
        let token = acquire_cli(&p, CLOUDS[0], |args| {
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
        save(&p, CLOUDS[0], token).unwrap();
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
        assert!(
            !CACHE
                .lock()
                .unwrap()
                .iter()
                .any(|e| e.matches(&other_db, CLOUDS[0]))
        );
        save(
            &other_db,
            CLOUDS[0],
            Token {
                value: Secret::new("fake-access-token".into()),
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
            acquire_cli(&p, CLOUDS[0], |args| {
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
            let token = acquire_cli(&p, CLOUDS[0], |args| {
                Ok(if args == ["show"] {
                    fake_account(USER)
                } else {
                    fake_token(tenant, expires)
                })
            })
            .unwrap();
            assert_eq!(save(&p, CLOUDS[0], token), Err(error));
        }
    }

    #[test]
    fn device_token_is_bound_to_login_and_expires_without_a_fallback() {
        let p = profile(Method::DeviceCode);
        let result = |user: &str| Token {
            value: Secret::new("device-token".into()),
            expires_on: cutoff() + 3600,
            tenant: TENANT.into(),
            account: Some(user.into()),
        };
        assert_eq!(
            save(&p, CLOUDS[0], result("other@example.test")),
            Err(WRONG)
        );
        save(&p, CLOUDS[0], result(USER)).unwrap();
        let mut changed = p.clone();
        changed.host = "another.database.windows.net".into();
        assert!(token(&changed).is_err());
        changed.host = "outside.example.test".into();
        assert!(changed.validate().is_ok());
        assert!(token(&changed).is_err());
        assert!(crate::db::login(&p).is_ok());
        CACHE
            .lock()
            .unwrap()
            .iter_mut()
            .find(|e| e.matches(&p, CLOUDS[0]))
            .unwrap()
            .expires = 1;
        assert!(crate::db::login(&p).is_err());
    }

    #[test]
    fn expired_and_cancelled_challenges_cannot_be_displayed_or_copied() {
        let flow = SignIn::default();
        let install = |deadline| {
            *flow.code.lock().unwrap() = Some(Challenge {
                url: CLOUDS[0].verification,
                code: Secret::new("temporary".into()),
                deadline,
            });
        };
        install(Instant::now());
        assert!(flow.challenge().is_none());
        install(Instant::now() + std::time::Duration::from_secs(60));
        assert!(flow.challenge().is_some());
        flow.cancel();
        assert!(flow.challenge().is_none());
    }

    #[test]
    fn sign_out_does_not_fall_back_to_cli_or_affect_another_profile() {
        let p = profile(Method::AzureCli);
        let mut other = p.clone();
        other.id = Uuid::new_v4().to_string();
        for v in [&p, &other] {
            save(
                v,
                CLOUDS[0],
                Token {
                    value: Secret::new("temporary".into()),
                    expires_on: cutoff() + 600,
                    tenant: TENANT.into(),
                    account: Some(USER.into()),
                },
            )
            .unwrap();
        }
        sign_out(&p.id);
        assert!(!signed_in(&p) && token(&p).is_err());
        assert!(signed_in(&other));
        forget(&other.id);
    }

    #[test]
    fn missing_cli_cancellation_and_provider_errors_are_redacted() {
        let sign_in = SignIn::default();
        assert!(matches!(
            run_cli(Command::new("/nonexistent/radverk-test/az"), &sign_in),
            Err(MISSING)
        ));
        sign_in.stop.cancel();
        assert!(matches!(
            run_cli(Command::new("az"), &sign_in),
            Err(CANCELLED)
        ));
        let mut failure = Command::new("sh");
        failure.args(["-c", "echo private >&2; echo private; exit 1"]);
        assert!(matches!(run_cli(failure, &SignIn::default()), Err(CLI)));
    }
}
