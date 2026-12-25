//! Only non-secret connection settings may be serialized.
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{ErrorKind, Write},
    net::IpAddr,
    path::{Path, PathBuf},
};
use uuid::Uuid;
use zeroize::Zeroizing;

/// Keep the returned handle until the atomic replacement completes. A writer
/// that opened the old file before a rename must never validate stale bytes.
pub fn lock_replacement(path: &Path, conflict: &'static str) -> Result<fs::File> {
    let mut options = fs::File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
    }
    let file = options.open(path).map_err(|_| conflict)?;
    match file.try_lock() {
        Ok(()) => (),
        Err(fs::TryLockError::WouldBlock) => return Err(conflict.into()),
        Err(fs::TryLockError::Error(e)) => {
            return Err(Error::io("Cannot lock file for replacement.", e));
        }
    }
    let meta = file.metadata().io_context("Cannot check locked file.")?;
    if !meta.is_file() {
        return Err(conflict.into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let current = fs::symlink_metadata(path).map_err(|_| conflict)?;
        if (current.dev(), current.ino()) != (meta.dev(), meta.ino()) {
            return Err(conflict.into());
        }
    }
    Ok(file)
}

mod certificate;
mod environment;
pub(crate) mod pending;
pub use environment::Environment;
#[cfg(target_os = "linux")]
mod secret_service;
pub use certificate::{CertificateInfo, ServerCertificate};

mod error;
pub use error::{Error, IoContext};
pub type Result<T> = std::result::Result<T, Error>;
pub type Secret = Zeroizing<String>;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ProfileColor(pub u8, pub u8, pub u8);

impl TryFrom<String> for ProfileColor {
    type Error = Error;

    fn try_from(value: String) -> Result<Self> {
        let hex = value.strip_prefix('#').unwrap_or(&value);
        if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Use six hexadecimal digits such as A78BFA, or default.".into());
        }
        let [_, r, g, b] = u32::from_str_radix(hex, 16).unwrap().to_be_bytes();
        Ok(Self(r, g, b))
    }
}

impl From<ProfileColor> for String {
    fn from(ProfileColor(r, g, b): ProfileColor) -> Self {
        format!("#{r:02X}{g:02X}{b:02X}")
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct EditorSettings {
    pub connect_seconds: Option<std::num::NonZeroU16>,
    pub query_seconds: Option<std::num::NonZeroU16>,
    pub read_only: bool,
}
impl EditorSettings {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
    pub fn connect_timeout(self) -> std::time::Duration {
        std::time::Duration::from_secs(self.connect_seconds.map_or(20, |n| u64::from(n.get())))
    }
    pub fn query_timeout(self) -> std::time::Duration {
        std::time::Duration::from_secs(self.query_seconds.map_or(60, |n| u64::from(n.get())))
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    #[serde(default, skip_serializing_if = "EditorSettings::is_default")]
    pub editor: EditorSettings,
    pub id: String,
    pub name: String,
    pub environment: Environment,
    pub color: Option<ProfileColor>,
    pub group: String,
    pub host: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instance: Option<String>,
    pub database: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub user: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub kerberos: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entra: Option<crate::entra::Entra>,
    #[serde(default)]
    pub trust_server_certificate: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_certificate: Option<ServerCertificate>,
    #[cfg(target_os = "linux")]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub secret_service: bool,
    #[cfg(target_os = "macos")]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub session_only: bool,
}

fn fqdn(host: &str) -> bool {
    host.len() <= 253
        && host.contains('.')
        && host.parse::<IpAddr>().is_err()
        && host
            .rsplit('.')
            .next()
            .is_some_and(|label| label.bytes().any(|b| b.is_ascii_alphabetic()))
        && host.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
}

impl Profile {
    pub fn parse_server(
        server: &str,
        port: Option<&str>,
    ) -> Result<(String, Option<u16>, Option<String>)> {
        let (server, port) = match server.split_once(',') {
            Some(_) if port.is_some() => return Err("Specify the TCP port only once.".into()),
            Some((host, value)) => (host.trim(), Some(value.trim())),
            None => (server, port),
        };
        if let Some((host, instance)) = server.split_once('\\') {
            if port.is_some() {
                return Err(
                    "Specify either an instance or a TCP port. Clear Port for a named instance."
                        .into(),
                );
            }
            Ok((host.into(), None, Some(instance.into())))
        } else {
            let port = port
                .unwrap_or("1433")
                .parse()
                .map_err(|_| "Enter a port from 1 to 65535.")?;
            Ok((server.into(), Some(port), None))
        }
    }

    pub fn server(&self) -> String {
        match &self.instance {
            Some(name) => format!(r"{}\{name}", self.host),
            None => self.host.clone(),
        }
    }

    pub fn endpoint(&self) -> String {
        match self.port {
            Some(port) => format!("{}:{port}", self.host),
            None => self.server(),
        }
    }

    pub fn same_server(&self, other: &Self) -> bool {
        self.host.eq_ignore_ascii_case(&other.host)
            && self.port == other.port
            && match (&self.instance, &other.instance) {
                (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
                (None, None) => true,
                _ => false,
            }
    }

    pub fn uses_password(&self) -> bool {
        !self.kerberos && self.entra.is_none()
    }
    pub fn login_label(&self) -> &str {
        if self.kerberos {
            "Kerberos · current ticket"
        } else {
            &self.user
        }
    }

    pub fn uses_secret_service(&self) -> bool {
        #[cfg(target_os = "linux")]
        return self.secret_service;
        #[cfg(not(target_os = "linux"))]
        false
    }

    pub fn session_password(&self) -> bool {
        #[cfg(target_os = "macos")]
        return self.session_only;
        #[cfg(not(target_os = "macos"))]
        {
            self.uses_password() && !self.uses_secret_service()
        }
    }

    pub fn same_connection(&self, other: &Self) -> bool {
        self.editor == other.editor
            && self.environment == other.environment
            && self.host == other.host
            && self.port == other.port
            && self.instance == other.instance
            && self.database == other.database
            && self.user == other.user
            && self.kerberos == other.kerberos
            && self.entra == other.entra
            && self.trust_server_certificate == other.trust_server_certificate
            && self.server_certificate == other.server_certificate
            && self.session_password() == other.session_password()
    }

    pub fn validate(&self) -> Result<()> {
        if self.session_password() && !self.uses_password()
            || Uuid::parse_str(&self.id).is_err()
            || self.port == Some(0)
            || self.port.is_some() == self.instance.is_some()
            || self.name.starts_with('-')
            || self.name == "profile"
            || !self
                .name
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
            || !self
                .host
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
            || self.group.chars().any(char::is_control)
            || (!self.kerberos
                && (self.user.trim().is_empty() || self.user.chars().any(char::is_control)))
            || [&self.name, &self.host, &self.database]
                .iter()
                .any(|s| s.trim().is_empty() || s.chars().any(char::is_control))
        {
            return Err(
                "Invalid profile. Check name, environment, host, port, database and user.".into(),
            );
        }
        if let Some(name) = &self.instance {
            if self.entra.is_some() || crate::entra::Cloud::for_host(&self.host).is_some() {
                return Err(
                    "Entra and Azure SQL require a TCP port instead of an instance name.".into(),
                );
            }
            if name.len() > 16
                || !name.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
                || name.ends_with('_')
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$'))
                || (self.host.contains(':') && self.host.parse::<IpAddr>().is_err())
            {
                return Err("Invalid SQL Server host or instance name.".into());
            }
        }
        if self.kerberos {
            if !cfg!(any(target_os = "macos", target_os = "linux")) {
                return Err("Kerberos profiles require macOS or Linux.".into());
            }
            if self.entra.is_some()
                || !self.user.is_empty()
                || self.trust_server_certificate
                || self.uses_secret_service()
            {
                return Err("Kerberos requires verified TLS and the current ticket only.".into());
            }
            if !fqdn(&self.host) {
                return Err(
                    "Use the fully qualified SQL Server DNS name for Kerberos and TLS.".into(),
                );
            }
        }
        if let Some(auth) = &self.entra {
            if self.trust_server_certificate || self.uses_secret_service() || !fqdn(&self.host) {
                return Err(
                    "Entra requires verified TLS and a fully qualified SQL Server DNS name.".into(),
                );
            }
            if auth.client_id.is_some() && auth.method != crate::entra::Method::DeviceCode {
                return Err("A client ID is only valid for Entra MFA.".into());
            }
            if Uuid::parse_str(&auth.tenant).is_err()
                || !self.user.contains('@')
                || self.user.contains(char::is_whitespace)
            {
                return Err("Enter the Entra account (name@domain) and tenant ID (GUID).".into());
            }
        }
        if let Some(pin) = &self.server_certificate {
            if self.trust_server_certificate {
                return Err(
                    "A pinned certificate cannot be combined with TrustServerCertificate=True."
                        .into(),
                );
            }
            pin.validate()?;
        }
        if self.trust_server_certificate {
            match self.environment {
                Environment::Dev => {}
                Environment::Local if self.is_loopback() => {}
                Environment::Local => {
                    return Err(
                        "LOCAL requires localhost or a loopback IP to skip certificate verification.".into(),
                    );
                }
                Environment::Stage | Environment::Prod => {
                    return Err(
                        "STAGE and PROD require verified TLS. Enable certificate verification."
                            .into(),
                    );
                }
            }
        }
        Ok(())
    }

    fn is_loopback(&self) -> bool {
        self.host.eq_ignore_ascii_case("localhost")
            || self.host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
    }

    // Changing the destination in a config file must never redirect a stored password.
    pub fn account(&self) -> String {
        format!("v2|{}|{}", self.environment, self.legacy_account())
    }

    // Old entries have no trustworthy environment. Only ordinary operator
    // connections may fall back to them. Never migrate on a lookup or a grant.
    fn legacy_account(&self) -> String {
        let destination = match &self.instance {
            Some(name) => format!("instance={name}"),
            None => self.port.unwrap_or_default().to_string(),
        };
        let key = format!("{}|{}|{}|{}", self.id, self.host, destination, self.user);
        // Keep existing Keychain identifiers stable, but never reuse a verified
        // remote login if certificate verification is disabled in the config.
        #[cfg(target_os = "macos")]
        let key = if self.trust_server_certificate && !self.is_loopback() {
            format!("unchecked|{key}")
        } else {
            key
        };
        #[cfg(target_os = "linux")]
        let key = format!("{}|{key}", self.trust_server_certificate);
        if let Some(pin) = &self.server_certificate {
            use sha2::{Digest, Sha256};
            return format!(
                "pin|{}|{:x}|{key}",
                pin.sha256,
                Sha256::digest(pin.path.as_bytes())
            );
        }
        key
    }
    pub fn password(&self) -> Result<Secret> {
        self.validate()?;
        if !self.uses_password() {
            return Err("This operation requires a SQL login with a password.".into());
        }
        if let Ok(value) = session::get(&self.recovery_key()) {
            return Ok(value);
        }
        if !self.needs_keyring() {
            return session::get(&self.account());
        }
        let profile = self.clone();
        pending::read(self.account(), move || {
            #[cfg(target_os = "macos")]
            return vault::get_for_operator(&profile);
            #[cfg(target_os = "linux")]
            return secret_service::get_for_operator(&profile);
            #[cfg(not(any(target_os = "linux", target_os = "macos")))]
            vault::get(&profile.account())
        })
    }

    fn recovery_key(&self) -> String {
        format!("recovery|{}", self.account())
    }

    pub fn use_session_recovery(&self, secret: &Secret) -> Result<()> {
        session::set(&self.recovery_key(), secret)
    }
    pub fn needs_keyring(&self) -> bool {
        self.uses_password()
            && !self.session_password()
            && !session::contains(&self.recovery_key())
            && !(cfg!(target_os = "linux") && session::contains(&self.account()))
    }
    // Agent clients may only use the original saved login. Never consult a
    // temporary workspace override, request an unlock or fall back to a prompt.
    pub(crate) fn saved_password(&self) -> Result<Secret> {
        self.validate()?;
        const UNAVAILABLE: &str = "Saved SQL password unavailable.";
        if !self.uses_password() || self.session_password() {
            return Err(UNAVAILABLE.into());
        }
        #[cfg(target_os = "linux")]
        if self.secret_service {
            return secret_service::get(&self.account());
        }
        #[cfg(target_os = "macos")]
        return vault::get_for_agent(self);
        #[cfg(not(target_os = "macos"))]
        Err(UNAVAILABLE.into())
    }
    // A session override must never overwrite a desktop keyring entry.
    pub(crate) fn replace_password(&self, password: &Secret) -> Result<()> {
        if session::contains(&self.recovery_key()) {
            return self.use_session_recovery(password);
        }
        #[cfg(target_os = "macos")]
        if self.session_only {
            return session::set(&self.account(), password);
        }
        #[cfg(target_os = "linux")]
        if self.secret_service && !vault::contains(&self.account()) {
            return secret_service::replace(self, password);
        }
        vault::set(&self.account(), password)?;
        #[cfg(target_os = "macos")]
        vault::remove(&self.legacy_account())?;
        Ok(())
    }

    fn save_password(&self, password: &Secret) -> Result<()> {
        #[cfg(target_os = "macos")]
        if self.session_only {
            return session::set(&self.account(), password);
        }
        #[cfg(target_os = "linux")]
        if self.secret_service {
            return secret_service::set(&self.account(), password);
        }
        vault::set(&self.account(), password)
    }
    fn remove_password(&self) -> Result<()> {
        if self.kerberos {
            return Ok(());
        }
        if self.entra.is_some() {
            crate::entra::forget(&self.id);
            return Ok(());
        }
        let account = self.account();
        #[cfg(target_os = "macos")]
        if self.session_only {
            return session::remove(&account);
        }
        #[cfg(target_os = "linux")]
        if self.secret_service {
            secret_service::remove(self)?;
        }
        #[cfg(target_os = "macos")]
        vault::remove(&self.legacy_account())?;
        // Also discard any temporary override entered with the u shortcut.
        vault::remove(&account)
    }
    pub fn import(
        name: String,
        environment: Environment,
        group: String,
        input: &str,
    ) -> Result<(Self, Secret)> {
        let (profile, password) = Self::parse_connection(name, environment, group, input, None)?;
        if password.is_empty() {
            return Err("Missing SQL password.".into());
        }
        Ok((profile, password))
    }

    /// Defer certificate file access and independent verification to the UI worker.
    pub fn import_draft(
        name: String,
        environment: Environment,
        group: String,
        input: &str,
    ) -> Result<(Self, Secret, Option<String>)> {
        let mut path = None;
        let (profile, password) =
            Self::parse_connection(name, environment, group, input, Some(&mut path))?;
        if password.is_empty() {
            return Err("Missing SQL password.".into());
        }
        if path.is_some() && profile.trust_server_certificate {
            return Err("Enable certificate verification before pinning.".into());
        }
        Ok((profile, password, path))
    }
    // The Linux CLI imports settings only. A supplied password is discarded.
    #[cfg(target_os = "linux")]
    pub fn import_settings(
        name: String,
        environment: Environment,
        group: String,
        input: &str,
    ) -> Result<Self> {
        Self::parse_connection(name, environment, group, input, None).map(|(profile, _)| profile)
    }

    fn parse_connection(
        name: String,
        environment: Environment,
        group: String,
        input: &str,
        mut deferred_path: Option<&mut Option<String>>,
    ) -> Result<(Self, Secret)> {
        let mut profile = Profile {
            name,
            environment,
            color: None,
            group,
            id: Uuid::new_v4().to_string(),
            host: String::new(),
            port: None,
            instance: None,
            database: String::new(),
            user: String::new(),
            kerberos: false,
            entra: None,
            editor: Default::default(),
            #[cfg(target_os = "macos")]
            session_only: false,
            #[cfg(target_os = "linux")]
            secret_service: false,
            trust_server_certificate: false,
            server_certificate: None,
        };
        let mut password = Secret::default();
        let mut trust = None;
        for (key, value) in fields(input)? {
            let dest = match key.as_str() {
                "data source" | "server" | "address" | "addr" | "network address" => {
                    let host = value
                        .get(..4)
                        .filter(|s| s.eq_ignore_ascii_case("tcp:"))
                        .map_or(value.as_str(), |_| &value[4..]);
                    if !profile.host.is_empty() {
                        return Err(INVALID.into());
                    }
                    (profile.host, profile.port, profile.instance) =
                        Self::parse_server(host.trim(), None)?;
                    if profile.host.is_empty() {
                        return Err(INVALID.into());
                    }
                    continue;
                }
                "initial catalog" | "database" => &mut profile.database,
                "user id" | "uid" | "user" => &mut profile.user,
                "password" | "pwd" => &mut *password,
                "encrypt"
                    if matches!(
                        value.to_ascii_lowercase().as_str(),
                        "true" | "yes" | "mandatory"
                    ) =>
                {
                    continue;
                }
                "servercertificate" | "server certificate" => {
                    if profile.server_certificate.is_some() {
                        return Err(INVALID.into());
                    }
                    if let Some(path) = deferred_path.as_deref_mut() {
                        if value.is_empty() || path.replace(value.to_string()).is_some() {
                            return Err(INVALID.into());
                        }
                    } else {
                        profile.server_certificate = Some(ServerCertificate::from_file(&value)?);
                    }
                    continue;
                }
                "trustservercertificate" | "trust server certificate" => {
                    if trust.is_some() {
                        return Err(INVALID.into());
                    }
                    trust = Some(match value.to_ascii_lowercase().as_str() {
                        "true" | "yes" => true,
                        "false" | "no" => false,
                        _ => return Err(INVALID.into()),
                    });
                    continue;
                }
                "integrated security" | "persist security info"
                    if matches!(value.to_ascii_lowercase().as_str(), "false" | "no") =>
                {
                    continue;
                }
                "multipleactiveresultsets" | "multiple active result sets" => {
                    return Err(
                        "Unsupported connection option: MultipleActiveResultSets. Remove it before importing.".into(),
                    );
                }
                "application name" | "app" => {
                    return Err(
                        "Unsupported connection option: Application Name. Remove it before importing.".into(),
                    );
                }
                "connect timeout" | "connection timeout" | "timeout" => {
                    return Err(
                        "Unsupported connection option: Connect Timeout. Remove it before importing.".into(),
                    );
                }
                "encrypt" => {
                    return Err("TLS is required. Set Encrypt=True before importing.".into());
                }
                "integrated security" => {
                    return Err("Use SQL login for import or set up Kerberos separately.".into());
                }
                "persist security info" => {
                    return Err("Set Persist Security Info=False before importing.".into());
                }
                _ => {
                    return Err(
                        "Unsupported connection option. Check the settings before importing."
                            .into(),
                    );
                }
            };
            if !dest.is_empty() || value.is_empty() {
                return Err(INVALID.into());
            }
            dest.push_str(&value);
        }
        profile.trust_server_certificate = trust.unwrap_or(false);
        profile.validate()?;
        Ok((profile, password))
    }
}

const INVALID: &str = "Invalid or ambiguous connection string.";

// ADO.NET quotes escape by doubling. Keep Unicode and quoted whitespace intact.
fn fields(mut input: &str) -> Result<Vec<(String, Secret)>> {
    let mut out = vec![];
    loop {
        input = input.trim_start_matches(|c: char| c == ';' || c.is_whitespace());
        if input.is_empty() {
            return Ok(out);
        }
        let (key, rest) = input.split_once('=').ok_or(INVALID)?;
        if key.contains(';') {
            return Err(INVALID.into());
        }
        input = rest.trim_start();
        let mut val = Secret::default();
        if let Some(q @ ('\'' | '"')) = input.chars().next() {
            input = &input[1..];
            loop {
                let (s, rest) = input.split_once(q).ok_or(INVALID)?;
                val.push_str(s);
                if let Some(next) = rest.strip_prefix(q) {
                    val.push(q);
                    input = next;
                } else {
                    input = rest.trim_start();
                    if !input.is_empty() && !input.starts_with(';') {
                        return Err(INVALID.into());
                    }
                    break;
                }
            }
        } else {
            let (s, rest) = input.split_once(';').unwrap_or((input, ""));
            val.push_str(s.trim_end());
            input = rest;
        }
        out.push((key.trim().to_ascii_lowercase(), val));
    }
}

pub type GroupColors = std::collections::BTreeMap<String, ProfileColor>;

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profiles {
    #[serde(default, skip_serializing_if = "GroupColors::is_empty")]
    pub group_colors: GroupColors,
    #[serde(default)]
    pub profiles: Vec<Profile>,
}

/// The profile file has not been replaced, or has been restored.
/// A failure cleaning up credentials can still require manual intervention.
#[derive(Clone, Copy, Debug)]
pub enum SaveError {
    Rejected(Error),
    Credential(Error),
    Write(Error),
    Previous(Error),
    Cleanup(Error),
}

impl SaveError {
    pub fn cause(self) -> Error {
        match self {
            Self::Rejected(s)
            | Self::Credential(s)
            | Self::Write(s)
            | Self::Previous(s)
            | Self::Cleanup(s) => s,
        }
    }
}

impl Profiles {
    pub fn path() -> Result<PathBuf> {
        if let Some(dir) = std::env::var_os("RADVERK_CONFIG_DIR") {
            let dir = PathBuf::from(dir);
            if !dir.is_absolute() {
                return Err("RADVERK_CONFIG_DIR must be an absolute path.".into());
            }
            return Ok(dir.join("config.toml"));
        }
        Self::default_path()
    }

    pub(crate) fn default_path() -> Result<PathBuf> {
        #[cfg(target_os = "linux")]
        if let Some(base) = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from)
            && base.is_absolute()
        {
            return Ok(base.join("radverk/config.toml"));
        }
        Ok(
            PathBuf::from(std::env::var_os("HOME").ok_or("Missing home directory.")?)
                .join(".config/radverk/config.toml"),
        )
    }
    pub fn load() -> Result<Self> {
        Self::read_from(&Self::path()?)
    }
    fn read_from(path: &Path) -> Result<Self> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(Error::io("Cannot read Radverk settings.", e)),
        };
        let settings: Self = toml::from_str(&text).map_err(|_| "Invalid Radverk config.toml.")?;
        for (i, p) in settings.profiles.iter().enumerate() {
            p.validate()?;
            if settings.profiles[..i]
                .iter()
                .any(|q| q.id == p.id || q.name == p.name)
            {
                return Err("Duplicate profile.".into());
            }
        }
        Ok(settings)
    }
    pub fn find(&self, name: &str) -> Result<usize> {
        self.profiles
            .iter()
            .position(|p| p.name == name)
            .ok_or("Unknown profile. Use radverk profile list.".into())
    }
    // The caller holds the settings lock. Never replace a credential in place:
    // a failed file write must leave the old profile usable.
    pub fn put(
        &mut self,
        existing: Option<usize>,
        next: Profile,
        password: Option<&Secret>,
    ) -> Result<Option<&'static str>> {
        self.put_checked(existing, next, password)
            .map_err(SaveError::cause)
    }

    pub fn put_checked(
        &mut self,
        existing: Option<usize>,
        next: Profile,
        password: Option<&Secret>,
    ) -> std::result::Result<Option<&'static str>, SaveError> {
        next.validate().map_err(SaveError::Rejected)?;
        let old = existing.map(|i| &self.profiles[i]);
        if self
            .profiles
            .iter()
            .enumerate()
            .any(|(i, p)| p.name == next.name && Some(i) != existing)
        {
            return Err(SaveError::Rejected("Profile name already in use.".into()));
        }
        let new_id = !self.profiles.iter().any(|p| p.id == next.id);
        if let Some(secret) = password {
            if !next.uses_password() || secret.is_empty() || !new_id {
                return Err(SaveError::Rejected("Expected a new credential.".into()));
            }
            next.save_password(secret).map_err(SaveError::Credential)?;
        } else if !old.is_some_and(|p| p.id == next.id && p.same_connection(&next))
            && !(new_id && (!next.uses_password() || next.session_password()))
        {
            // Session profiles can be saved before the first password prompt.
            // Never reuse an existing ID for a different connection.
            return Err(SaveError::Rejected(
                "Enter a password for a new or changed connection.".into(),
            ));
        }
        let next_is_session = next.session_password();
        let old = existing.map(|i| self.profiles.remove(i));
        self.profiles.push(next);
        if let Err(error) = self.save() {
            let next = self.profiles.pop().unwrap();
            if let (Some(i), Some(old)) = (existing, old) {
                self.profiles.insert(i, old);
            }
            if password.is_some() {
                next.remove_password().map_err(|_| {
                    SaveError::Cleanup("Save failed. Could not clean up new credential.".into())
                })?;
            }
            return Err(SaveError::Write(error));
        }
        if let (Some(index), Some(old)) = (existing, old)
            && new_id
            && let Err(error) = old.remove_password()
        {
            // A locked keyring must not leave the user with a session-only
            // profile and no way to delete the old persistent credential.
            if old.uses_secret_service() || next_is_session {
                let next = self.profiles.pop().unwrap();
                self.profiles.insert(index, old);
                if self.save().is_err() {
                    // The initial atomic write is still on disk. Keep the new
                    // credential and report a committed change, never retry it.
                    self.profiles.remove(index);
                    self.profiles.push(next);
                    return Ok(Some(
                        "Profile saved. Could not delete the previous password or restore settings.",
                    ));
                }
                if password.is_some() {
                    next.remove_password().map_err(|_| {
                        SaveError::Cleanup(
                            "Settings restored. Could not clean up new credential.".into(),
                        )
                    })?;
                }
                return Err(SaveError::Previous(error));
            }
            return Ok(Some(
                "Profile updated but the previous credential could not be removed.",
            ));
        }
        Ok(None)
    }

    pub fn remove(&mut self, index: usize) -> Result<()> {
        let p = self.profiles.remove(index);
        if let Err(error) = self.save() {
            self.profiles.insert(index, p);
            return Err(error);
        }
        if let Err(error) = p.remove_password() {
            self.profiles.insert(index, p);
            self.save()
                .map_err(|_| "Could not remove the credential or restore settings.")?;
            return Err(error);
        }
        Ok(())
    }
    pub fn save(&self) -> Result<()> {
        self.write_to(&Self::path()?)
    }
    fn write_to(&self, path: &Path) -> Result<()> {
        let dir = path.parent().unwrap();
        let text = toml::to_string(self).map_err(|_| "Cannot encode settings.")?;
        let err = "Cannot save Radverk settings.";
        let mut file = tempfile::NamedTempFile::new_in(dir).io_context(err)?;
        file.write_all(text.as_bytes()).io_context(err)?;
        file.persist(path).io_context(err)?;
        Ok(())
    }
    pub fn lock() -> Result<fs::File> {
        let path = Self::path()?;
        let err = "Settings locked or unavailable.";
        fs::create_dir_all(path.parent().unwrap()).io_context(err)?;
        let file = fs::File::options()
            .create(true)
            .append(true)
            .open(path.with_extension("lock"))
            .io_context(err)?;
        file.try_lock().io_context(err)?;
        Ok(file)
    }
}

#[cfg(target_os = "macos")]
pub mod vault {
    use super::*;
    use security_framework::{os::macos::keychain::SecKeychain, passwords::*};
    use std::sync::{Mutex, RwLock};
    const SERVICE: &str = "radverk.sql-login";
    const ERROR: &str = "Keychain access denied or password unavailable.";

    // Keychain interaction is process-wide. Operator workers may overlap, but
    // the agent must have exclusive access until the previous mode is restored.
    static INTERACTION: RwLock<()> = RwLock::new(());

    fn operator<T>(operation: impl FnOnce() -> Result<T>) -> Result<T> {
        let _shared = INTERACTION.read().map_err(|_| ERROR)?;
        operation()
    }

    fn non_interactive<T>(operation: impl FnOnce() -> Result<T>) -> Result<T> {
        // Queue agents behind each other, never behind an open system prompt.
        static AGENTS: Mutex<()> = Mutex::new(());
        let _agent = AGENTS.lock().map_err(|_| ERROR)?;
        let _exclusive = INTERACTION.try_write().map_err(|_| ERROR)?;
        // Dropping Security.framework's guard always enables interaction.
        let _restore = SecKeychain::user_interaction_allowed()
            .map_err(|_| ERROR)?
            .then(SecKeychain::disable_user_interaction)
            .transpose()
            .map_err(|_| ERROR)?;
        operation()
    }

    pub(super) fn get_for_agent(profile: &Profile) -> Result<Secret> {
        non_interactive(|| lookup(&profile.account())?.ok_or(ERROR.into()))
    }

    pub fn set(account: &str, secret: &Secret) -> Result<()> {
        operator(|| {
            set_generic_password(SERVICE, account, secret.as_bytes()).map_err(|_| ERROR.into())
        })
    }
    pub(super) fn get_for_operator(profile: &Profile) -> Result<Secret> {
        operator(|| match lookup(&profile.account())? {
            Some(password) => Ok(password),
            None => lookup(&profile.legacy_account())?.ok_or(ERROR.into()),
        })
    }
    pub fn get(account: &str) -> Result<Secret> {
        operator(|| lookup(account)?.ok_or(ERROR.into()))
    }
    fn lookup(account: &str) -> Result<Option<Secret>> {
        let bytes = match get_generic_password(SERVICE, account) {
            Ok(bytes) => bytes,
            Err(e) if e.code() == -25300 => return Ok(None),
            Err(_) => return Err(ERROR.into()),
        };
        String::from_utf8(bytes)
            .map(Secret::new)
            .map(Some)
            .map_err(|_| ERROR.into())
    }
    pub fn remove(account: &str) -> Result<()> {
        operator(|| match delete_generic_password(SERVICE, account) {
            Ok(()) => Ok(()),
            Err(e) if e.code() == -25300 => Ok(()),
            Err(_) => Err(ERROR.into()),
        })
    }

    #[test]
    fn keychain_operator_and_agent_lookups_keep_separate_prompt_modes() {
        use crate::db::{LoginWait, config};
        use std::{sync::mpsc, thread, time::Duration};

        let (profile, password) = Profile::import(
            "fixture".into(),
            Environment::Dev,
            String::new(),
            "Server=fixture.invalid;Database=One;UID=test;Pwd=synthetic",
        )
        .unwrap();
        let allowed = || SecKeychain::user_interaction_allowed().unwrap();
        let initial = allowed();
        let limit = Duration::from_secs(3);
        let (ready, started) = mpsc::channel();
        let (release, blocked) = mpsc::channel();
        let target = profile.clone();
        let schema = thread::spawn(move || {
            LoginWait::default().resolve(
                &target,
                move |p| {
                    operator(|| {
                        ready.send((p.account(), allowed())).unwrap();
                        blocked.recv_timeout(limit).unwrap();
                        assert_eq!(allowed(), initial);
                        config(p, &password)
                    })
                },
                &Default::default(),
            )
        });
        assert_eq!(
            started.recv_timeout(limit).unwrap(),
            (profile.account(), initial)
        );
        let mut editor = profile.clone();
        editor.environment = Environment::Prod;
        let account = editor.account();
        let denied = LoginWait::default().resolve(
            &editor,
            move |p| {
                operator(|| {
                    assert_eq!(allowed(), initial);
                    assert_eq!(p.account(), account);
                    Err("Access denied".into())
                })
            },
            &Default::default(),
        );
        assert!(matches!(denied, Err(Error::Message("Access denied"))));
        assert!(profile.saved_password().is_err());
        assert!(non_interactive::<()>(|| panic!("agent entered during prompt")).is_err());
        release.send(()).unwrap();
        assert!(schema.join().unwrap().is_ok());

        let editor = non_interactive(|| {
            assert!(!allowed());
            let (ready, started) = mpsc::channel();
            let editor = thread::spawn(move || {
                ready.send(()).unwrap();
                operator(|| Ok(allowed()))
            });
            started.recv_timeout(limit).unwrap();
            assert!(INTERACTION.try_read().is_err());
            Ok(editor)
        })
        .unwrap();
        assert_eq!(editor.join().unwrap().unwrap(), initial);
        assert_eq!(allowed(), initial);
        if initial {
            let _silent = SecKeychain::disable_user_interaction().unwrap();
            non_interactive(|| Ok(())).unwrap();
            assert!(!allowed());
        }
    }
}

#[cfg(target_os = "linux")]
pub use session as vault;

pub mod session {
    use super::*;
    use std::{collections::BTreeMap, sync::Mutex};

    // One workspace per process. Workers and alternate databases look up the
    // same account. Never prompt for input on a worker or serialize the cache.
    static PASSWORDS: Mutex<BTreeMap<String, Secret>> = Mutex::new(BTreeMap::new());
    const ERROR: &str = "Session passwords unavailable.";

    // Statics aren't dropped at normal exit. Clear the Zeroizing values even
    // when a CLI operation or terminal initialization returns an error.
    pub struct Session;
    impl Drop for Session {
        fn drop(&mut self) {
            PASSWORDS.lock().unwrap_or_else(|e| e.into_inner()).clear();
        }
    }

    pub fn set(account: &str, secret: &Secret) -> Result<()> {
        if secret.is_empty() {
            return Err("Enter a password.".into());
        }
        PASSWORDS
            .lock()
            .map_err(|_| ERROR)?
            .insert(account.into(), secret.clone());
        Ok(())
    }
    pub fn get(account: &str) -> Result<Secret> {
        PASSWORDS
            .lock()
            .map_err(|_| ERROR)?
            .get(account)
            .cloned()
            .ok_or("Select the profile in Connections and press Enter to sign in.".into())
    }
    pub fn contains(account: &str) -> bool {
        PASSWORDS
            .lock()
            .is_ok_and(|items| items.contains_key(account))
    }
    pub fn remove(account: &str) -> Result<()> {
        PASSWORDS.lock().map_err(|_| ERROR)?.remove(account);
        Ok(())
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub mod vault {
    use super::*;
    const ERROR: &str = "No password storage available on this platform.";
    pub fn get(_: &str) -> Result<Secret> {
        Err(ERROR.into())
    }
    pub fn set(_: &str, _: &Secret) -> Result<()> {
        Err(ERROR.into())
    }
    pub fn remove(_: &str) -> Result<()> {
        Err(ERROR.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn imported(input: &str) -> Result<(Profile, Secret)> {
        Profile::import("fixture".into(), Environment::Dev, "Test".into(), input)
    }

    #[test]
    fn settings_distinguish_missing_files_from_an_invalid_parent() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        assert!(Profiles::read_from(&path).unwrap().profiles.is_empty());
        fs::write(&path, "").unwrap();
        assert!(matches!(
            Profiles::read_from(&path.join("config.toml")),
            Err(Error::Io {
                kind: std::io::ErrorKind::NotADirectory,
                ..
            })
        ));
    }

    #[test]
    fn optional_profile_controls_round_trip_without_changing_legacy_defaults() {
        let (mut profile, _) =
            imported("Server=localhost;Database=One;UID=test;Pwd=placeholder").unwrap();
        let legacy = toml::to_string(&profile).unwrap();
        assert!(!legacy.contains("editor") && !legacy.contains("session_only"));
        let decoded: Profile = toml::from_str(&legacy).unwrap();
        assert_eq!(decoded.session_password(), cfg!(target_os = "linux"));
        assert_eq!(decoded.editor.connect_timeout().as_secs(), 20);
        assert_eq!(decoded.editor.query_timeout().as_secs(), 60);
        profile.editor.read_only = true;
        profile.editor.query_seconds = std::num::NonZeroU16::new(4);
        profile.editor.connect_seconds = std::num::NonZeroU16::new(3);
        #[cfg(target_os = "macos")]
        {
            profile.session_only = true;
        }
        let text = toml::to_string(&profile).unwrap();
        assert!(!text.contains("placeholder"));
        let decoded: Profile = toml::from_str(&text).unwrap();
        assert!(decoded == profile && decoded.session_password());
        assert!(!decoded.needs_keyring());
        assert_eq!(decoded.editor.connect_timeout().as_secs(), 3);
        assert_eq!(decoded.editor.query_timeout().as_secs(), 4);
        assert!(
            toml::from_str::<Profile>(&text.replace("query_seconds = 4", "query_seconds = 0"))
                .is_err()
        );
    }

    #[test]
    fn stored_environments_round_trip_with_exact_uppercase_names() {
        let (mut profile, _) = imported("Server=localhost;Database=One;UID=test;Pwd=test").unwrap();
        for (env, name) in [
            (Environment::Local, "LOCAL"),
            (Environment::Dev, "DEV"),
            (Environment::Stage, "STAGE"),
            (Environment::Prod, "PROD"),
        ] {
            profile.environment = env;
            let text = toml::to_string(&profile).unwrap();
            assert!(text.contains(&format!(r#"environment = "{name}""#)));
            let decoded: Profile = toml::from_str(&text).unwrap();
            assert_eq!(decoded.environment, env);
            assert_eq!(name.parse(), Ok(env));
            assert_eq!(env.to_string(), name);
        }
        let text = toml::to_string(&profile).unwrap();
        for invalid in ["Prod", "QA", ""] {
            assert!(invalid.parse::<Environment>().is_err());
            assert!(toml::from_str::<Profile>(&text.replace("PROD", invalid)).is_err());
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn changed_session_password_does_not_replace_a_persistent_credential() {
        let (mut p, original) =
            imported("Server=localhost;Database=One;UID=test;Pwd=original").unwrap();
        p.secret_service = true;
        let account = p.account();
        assert!(p.needs_keyring());
        vault::set(&account, &original).unwrap();
        assert!(!p.needs_keyring());
        assert!(p.password().is_ok_and(|value| value == original));
        let new = Secret::new("changed".into());
        p.replace_password(&new).unwrap();
        assert!(vault::get(&account).is_ok_and(|value| value == new));
        vault::remove(&account).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires an unlocked private test keyring"]
    fn changed_keyring_password_updates_the_original_item() {
        assert_eq!(
            std::env::var("RADVERK_PRIVATE_KEYRING_TEST").as_deref(),
            Ok("replace")
        );
        let (mut p, original) =
            imported("Server=localhost;Database=One;UID=test;Pwd=original").unwrap();
        p.secret_service = true;
        let new = Secret::new("changed".into());
        p.save_password(&original).unwrap();
        p.replace_password(&new).unwrap();
        assert!(!vault::contains(&p.account()));
        assert!(p.password().is_ok_and(|value| value == new));
        p.remove_password().unwrap();
    }

    #[test]
    fn named_instances_round_trip_without_a_port_or_shared_credentials() {
        for prefix in ["", "tcp:", "TCP:"] {
            let (p, secret) = imported(&format!(
                r"Server={prefix}sql.example.test\SQLEXPRESS;Database=One;UID=test;Pwd=discard"
            ))
            .unwrap();
            assert_eq!(p.host, "sql.example.test");
            assert_eq!(p.port, None);
            assert_eq!(p.instance.as_deref(), Some("SQLEXPRESS"));
            assert_eq!(p.endpoint(), r"sql.example.test\SQLEXPRESS");
            let cfg = crate::db::config(&p, &secret).unwrap();
            assert_eq!(cfg.datasource_string(), r"tcp:sql.example.test\SQLEXPRESS");
            let tls = cfg.to_client_context().encryption_options;
            assert!(matches!(
                tls.mode,
                mssql_tds::core::EncryptionSetting::Required
            ));
            assert!(!tls.trust_server_certificate);
            let text = toml::to_string(&p).unwrap();
            assert!(!text.contains("port") && !text.contains("discard"));
            let mut other: Profile = toml::from_str(&text).unwrap();
            assert!(p == other && other.validate().is_ok());
            other.instance = Some("Warehouse_2".into());
            assert!(other.validate().is_ok());
            assert!(!p.same_server(&other) && !p.same_connection(&other));
            assert_ne!(p.account(), other.account());
            other.port = Some(1433);
            assert!(other.validate().is_err());
            other.instance = None;
            assert!(other.validate().is_ok());
            assert_ne!(p.account(), other.account());
            assert!(other.account().ends_with("|sql.example.test|1433|test"));
            assert!(!toml::to_string(&other).unwrap().contains("instance"));
            other.port = None;
            assert!(other.validate().is_err());
        }
    }

    #[test]
    fn named_instances_reject_malformed_or_ambiguous_destinations() {
        for server in [
            r"db\",
            r"\EXPRESS",
            r"db\\EXPRESS",
            r"db\A\B",
            r"db\EXPRESS,1433",
            r"db,1433\EXPRESS",
            r"db\A:1433",
            r"db:1433\A",
            r"db\A B",
            r"db\123",
            r"db\_A",
            r"db\A_",
            r"db\A-B",
            r"db\ABCDEFGHIJKLMNOPQ",
            r"db\ámber",
            r"db.database.windows.net\SQL",
            r"db.database.usgovcloudapi.net\SQL",
        ] {
            assert!(
                imported(&format!(
                    "Server={server};Database=One;UID=test;Pwd=discard"
                ))
                .is_err(),
                "{server}"
            );
        }
        let (p, secret) =
            imported(r"Server=localhost\DEV;Database=One;UID=a;Pwd=x;TrustServerCertificate=True")
                .unwrap();
        assert_eq!(
            crate::db::config(&p, &secret).unwrap().datasource_string(),
            r"tcp:127.0.0.1\DEV"
        );
    }

    #[test]
    fn entra_requires_verified_dns_for_managed_instances_and_custom_endpoints() {
        let (mut p, _) = imported("Server=db;Database=One;UID=dev@example.test;Pwd=x").unwrap();
        p.entra = Some(crate::entra::Entra {
            method: crate::entra::Method::DeviceCode,
            tenant: p.id.clone(),
            client_id: None,
        });
        for host in [
            "mi.zone.database.windows.net",
            "mi.public.zone.database.windows.net",
            "db.database.usgovcloudapi.net",
            "db.database.chinacloudapi.cn",
            "db.privatelink.database.windows.net",
            "sql-01.corp.example",
        ] {
            p.host = host.into();
            assert!(p.validate().is_ok(), "{host}");
            p.trust_server_certificate = true;
            assert!(p.validate().is_err());
            p.trust_server_certificate = false;
        }
        p.port = None;
        p.instance = Some("SQL".into());
        assert!(p.validate().is_err());
        p.port = Some(1433);
        p.instance = None;
        for host in [
            "127.0.0.1",
            "::1",
            "127.1",
            "localhost",
            ".sql.example",
            "sql.example.",
            "-sql.database.windows.net",
            "sql-.example",
            "db..example",
            "a_b.example",
            &format!("{}.example", "a".repeat(64)),
            &vec!["a".repeat(63); 4].join("."),
        ] {
            p.host = host.into();
            assert!(p.validate().is_err(), "{host}");
        }
    }

    #[test]
    fn dev_trust_is_explicit_and_survives_reload() {
        let token = Uuid::new_v4().to_string();
        let base = format!(
            "Data Source=localhost,1433;Initial Catalog=Sample;User ID=demo;Password={token}"
        );
        let (plain, _) = imported(&base).unwrap();
        assert!(!plain.trust_server_certificate);
        let old = toml::to_string(&plain)
            .unwrap()
            .replace("trust_server_certificate = false", "");
        assert!(
            !toml::from_str::<Profile>(&old)
                .unwrap()
                .trust_server_certificate
        );
        let (p, _) = imported(&format!("{base};TrustServerCertificate=True")).unwrap();
        let loopback_account = p.account();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        Profiles {
            profiles: vec![p],
            ..Default::default()
        }
        .write_to(&path)
        .unwrap();
        assert!(Profiles::read_from(&path).unwrap().profiles[0].trust_server_certificate);
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains(&token));
        let remote = text.replace("localhost", "server.invalid");
        fs::write(&path, &remote).unwrap();
        let profile = Profiles::read_from(&path).unwrap().profiles.remove(0);
        assert!(profile.trust_server_certificate);
        assert_ne!(profile.account(), loopback_account);
        fs::write(&path, remote.replace("DEV", "LOCAL")).unwrap();
        assert!(Profiles::read_from(&path).is_err());
        for opt in [
            "TrustServerCertificate=False",
            "Trust Server Certificate=no",
        ] {
            assert!(
                !imported(&format!("{base};{opt}"))
                    .unwrap()
                    .0
                    .trust_server_certificate
            );
        }
        for opt in [
            "TrustServerCertificate=maybe",
            "TrustServerCertificate=True;Encrypt=False",
            "Trust Server Certificate=no;TrustServerCertificate=true",
        ] {
            assert!(imported(&format!("{base};{opt}")).is_err());
        }
    }

    #[test]
    fn only_dev_can_skip_certificate_verification_off_loopback() {
        let token = Uuid::new_v4().to_string();
        let dev = |host: &str| {
            imported(&format!(
                "Trust Server Certificate=yEs;Server=tcp:{host},1433;Database=Sample;UID=demo;Pwd={token}"
            ))
        };
        for host in ["LOCALHOST", "127.0.0.1", "127.0.0.2", "::1"] {
            let (mut p, _) = dev(host).unwrap();
            assert!(p.trust_server_certificate);
            p.environment = Environment::Local;
            assert!(p.validate().is_ok());
            for env in [Environment::Prod, Environment::Stage] {
                p.environment = env;
                assert!(p.validate().is_err());
            }
        }
        for host in [
            "localhost.invalid",
            "127.0.0.1.invalid",
            "192.168.0.1",
            "0.0.0.0",
            "host.docker.internal",
            "::",
            "2001:db8::1",
            "::ffff:192.0.2.1",
        ] {
            let (mut p, _) = dev(host).unwrap();
            for env in [Environment::Local, Environment::Stage, Environment::Prod] {
                p.environment = env;
                assert!(p.validate().is_err(), "{env} {host}");
            }
        }
    }

    #[test]
    fn remote_dev_preserves_the_server_and_requires_encryption() {
        let (mut p, password) = imported("Server=tcp:sql.example.test,1444;Database=Lab;UID=reader;Pwd=example;TrustServerCertificate=True").unwrap();
        let cfg = crate::db::config(&p, &password).unwrap();
        assert_eq!(cfg.datasource_string(), "tcp:sql.example.test,1444");
        let tls = cfg.to_client_context().encryption_options;
        assert!(matches!(
            tls.mode,
            mssql_tds::core::EncryptionSetting::Required
        ));
        assert!(tls.trust_server_certificate);
        let unchecked = p.account();
        p.trust_server_certificate = false;
        assert_ne!(unchecked, p.account());
    }

    #[test]
    fn import_errors_only_name_known_options_and_never_repeat_input() {
        let base = "Server=tcp:billing.example.invalid,1444;Initial Catalog=Billing;User ID=demo_reader;Password=example;Encrypt=True;TrustServerCertificate=False;";
        assert!(imported(base).is_ok());
        for (option, name) in [
            ("MultipleActiveResultSets=True", "MultipleActiveResultSets"),
            ("Application Name=BillingApp", "Application Name"),
            ("Connect Timeout=30", "Connect Timeout"),
            ("aPp='secret;value'", "Application Name"),
            ("CONNECTION TIMEOUT=secret", "Connect Timeout"),
        ] {
            let error = imported(&format!("{base}{option};")).err().unwrap();
            assert_eq!(
                error.to_string(),
                format!("Unsupported connection option: {name}. Remove it before importing.")
            );
        }
        for option in [
            "SecretKey=secret",
            "Application Name secret=value",
            "SecretKey",
            "App='secret",
        ] {
            let error = imported(&format!("{base}{option};")).err().unwrap();
            assert!(matches!(
                error.message(),
                INVALID | "Unsupported connection option. Check the settings before importing."
            ));
        }
    }

    #[test]
    fn config_round_trip_without_credentials() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let token = Uuid::new_v4().to_string();
        let (p, _) = imported(&format!(
            "Server=sample.invalid;Database=Å;UID=demo;Pwd={token}"
        ))
        .unwrap();
        let account = p.account();
        let mut settings = Profiles::read_from(&path).unwrap();
        settings.profiles.push(p);
        settings.write_to(&path).unwrap();
        assert!(!fs::read_to_string(&path).unwrap().contains(&token));
        let stored = Profiles::read_from(&path).unwrap();
        assert_eq!(
            stored.profiles[stored.find("fixture").unwrap()].account(),
            account
        );
        settings.profiles.clear();
        settings.write_to(&path).unwrap();
        assert!(Profiles::read_from(&path).unwrap().profiles.is_empty());
    }

    #[test]
    fn unicode_import_separates_credentials() {
        let token = Uuid::new_v4().to_string();
        let value = Secret::new(format!("Å;'{token}"));
        let conn = format!(
            "Server=tcp:sample.invalid,1500;Initial Catalog=Å;UID=demo;Pwd='Å;''{token}';Encrypt=True;TrustServerCertificate=False"
        );
        let (mut p, password) = imported(&conn).unwrap();
        assert!(*password == *value);
        assert_eq!(p.port, Some(1500));
        assert_eq!(p.database, "Å");
        let text = toml::to_string(&p).unwrap();
        assert!(!text.contains(&token));
        assert!(!text.contains("password"));
        assert!(toml::from_str::<Profile>(&format!("{text}\npassword='x'")).is_err());
        let key = p.account();
        p.host = "another.invalid".into();
        assert_ne!(p.account(), key);
        for extra in [
            ";Encrypt=False",
            ";TrustServerCertificate=True",
            ";Uid=other",
            ";Server=other",
            ";Pwd='bad",
        ] {
            let error = imported(&format!("{conn}{extra}")).err().unwrap();
            assert!(!error.to_string().contains(&token));
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_credentials_are_bound_to_the_login_and_tls_policy() {
        let (p, secret) = imported("Server=localhost;Database=One;UID=test;Pwd='Å;  '").unwrap();
        assert!(vault::set(&p.account(), &Secret::default()).is_err());
        vault::set(&p.account(), &secret).unwrap();
        assert!(p.password().is_ok_and(|s| *s == *secret));
        assert!(crate::db::login(&p).is_ok());
        let mut alternate = p.clone();
        alternate.database = "Two".into();
        assert!(alternate.password().is_ok_and(|s| *s == *secret));
        assert!(!toml::to_string(&p).unwrap().contains(secret.as_str()));
        let changes: [fn(&mut Profile); 5] = [
            |p| p.id = Uuid::new_v4().to_string(),
            |p| p.host = "other.invalid".into(),
            |p| p.port = Some(1444),
            |p| p.user = "other".into(),
            |p| p.trust_server_certificate = true,
        ];
        for change in changes {
            let mut other = p.clone();
            change(&mut other);
            assert!(other.password().is_err());
        }
        vault::remove(&p.account()).unwrap();
        assert!(alternate.password().is_err());
        vault::remove(&p.account()).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn settings_import_does_not_require_or_cache_a_password() {
        let base = "Server=localhost;Database=One;UID=test";
        assert!(imported(base).is_err());
        for input in [base.to_string(), format!("{base};Pwd=discard-me")] {
            let p = Profile::import_settings("lab".into(), Environment::Dev, String::new(), &input)
                .unwrap();
            assert!(p.password().is_err());
            assert!(!toml::to_string(&p).unwrap().contains("discard-me"));
        }
    }

    #[test]
    fn relabeling_prod_changes_the_credential_key() {
        let (mut p, _) =
            imported("Server=fixture.invalid;Database=One;UID=test;Pwd=discard").unwrap();
        p.environment = Environment::Prod;
        let prod = p.account();
        let legacy = p.legacy_account();
        p.environment = Environment::Dev;
        assert_ne!(p.account(), prod);
        assert_ne!(p.account(), legacy);
        assert_eq!(p.legacy_account(), legacy);
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "creates and removes synthetic Keychain entries"]
    fn keychain_binds_environment_and_keeps_legacy_operator_access() {
        let (mut p, _) =
            imported("Server=fixture.invalid;Database=One;UID=probe;Pwd=discard").unwrap();
        p.environment = Environment::Prod;
        let secret = Secret::new(Uuid::new_v4().to_string());
        let mut dev = p.clone();
        dev.environment = Environment::Dev;
        vault::set(&p.legacy_account(), &secret).unwrap();
        let legacy = p.password();
        let unbound = dev.saved_password();
        p.remove_password().unwrap();
        assert!(legacy.is_ok_and(|s| s == secret));
        assert!(unbound.is_err() && p.password().is_err());

        p.save_password(&secret).unwrap();
        let original = p.saved_password();
        let relabeled = dev.saved_password();
        p.remove_password().unwrap();
        assert!(original.is_ok_and(|s| s == secret));
        assert!(relabeled.is_err() && p.saved_password().is_err());
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "creates and removes one synthetic Keychain item"]
    fn keychain_round_trip() {
        let id = Uuid::new_v4().to_string();
        let account = format!("{id}|fixture.invalid|1433|probe");
        let value = Secret::new(Uuid::new_v4().to_string());
        vault::set(&account, &value).unwrap();
        let read = vault::get(&account);
        vault::remove(&account).unwrap();
        assert!(read.is_ok_and(|s| *s == *value));
        assert!(vault::get(&account).is_err());
    }
}
