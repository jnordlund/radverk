//! Per-target grants for non-interactive clients. No credentials or cached decisions.
use super::{Error, Result};
use crate::storage::{Environment, Profile, Profiles, Secret};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{self, ErrorKind, IsTerminal, Read, Write},
    path::{Path, PathBuf},
};

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod watch;
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub use watch::EditWatch;

const CONFIG: Error = Error::new("config_error", "Cannot read or save agent permissions.");
pub const FORBIDDEN: Error = Error::new("forbidden", "Agent access denied for this operation.");
const PASSWORD_UNAVAILABLE: Error = Error::new(
    "authentication",
    "Radverk could not read the saved SQL password without a prompt. \
     No login was sent to SQL Server. An interactive profile test can still succeed. \
     Check that the credential store is unlocked and accessible to this session. \
     Save open SQL first if you need to replace credentials. Replacing them creates \
     a new workspace and profile identity. The operator must grant access again. \
     For older profiles, see “Upgrade a saved password” before editing. \
     https://github.com/jnordlund/radverk/blob/main/docs/manual/agent-permissions.md#upgrade-a-saved-password",
);
const AUDIT: Error = Error::new("audit_error", "Cannot record the agent operation.");
const GRANTS: &str = "agent-access.toml";
const AUDIT_LOG: &str = "agent-audit.jsonl";

#[derive(Debug, Copy, Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Access {
    Off,
    Metadata,
    Read,
}

impl Access {
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Metadata => "metadata",
            Self::Read => "read",
        }
    }

    fn validate(self, profile: &Profile) -> Result<()> {
        if self != Self::Off && !profile.uses_password() {
            return Err(Error::new(
                "authentication",
                "Agent access requires a saved SQL login.",
            ));
        }
        if self == Self::Read
            && (profile.environment == Environment::Prod
                || profile.user.trim().eq_ignore_ascii_case("sa"))
        {
            return Err(Error::new(
                "forbidden",
                "Custom reads are blocked for PROD and sa.",
            ));
        }
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Grant {
    access: Access,
    target: String,
}

// The ID alone cannot detect an in-place edit to config.toml. Bind every
// connection setting and the CLI name without copying the login to a second file.
pub fn target(profile: &Profile) -> Result<String> {
    let mut profile = profile.clone();
    profile.color = None;
    profile.group.clear();
    let bytes = serde_json::to_vec(&profile).map_err(|_| CONFIG)?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}

type Grants = BTreeMap<String, Grant>;

fn settings_file(name: &str) -> Result<PathBuf> {
    Ok(Profiles::path().map_err(|_| CONFIG)?.with_file_name(name))
}

// Access may be revoked and granted again between requests. Even if the
// resulting bytes match, an atomic replacement invalidates the old session.
#[derive(PartialEq, Eq)]
pub(super) struct Revision {
    modified: std::time::SystemTime,
    #[cfg(unix)]
    identity: (u64, u64, i64, i64),
}

impl Revision {
    pub(super) fn of(path: &Path) -> Result<Option<Self>> {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        let metadata = match fs::metadata(path) {
            Ok(metadata) => metadata,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(CONFIG),
        };
        Ok(Some(Self {
            modified: metadata.modified().map_err(|_| CONFIG)?,
            #[cfg(unix)]
            identity: (
                metadata.dev(),
                metadata.ino(),
                metadata.ctime(),
                metadata.ctime_nsec(),
            ),
        }))
    }
}

pub(super) fn revisions() -> Result<[Option<Revision>; 2]> {
    Ok([
        Revision::of(&Profiles::path().map_err(|_| CONFIG)?)?,
        Revision::of(&settings_file(GRANTS)?)?,
    ])
}

fn private_options() -> OpenOptions {
    let mut options = File::options();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    options
}

fn check_private_file(file: &File, error: Error) -> Result<()> {
    let metadata = file.metadata().map_err(|_| error)?;
    if !metadata.is_file() {
        return Err(error);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.mode() & 0o077 != 0 || metadata.nlink() != 1 {
            return Err(error);
        }
    }
    Ok(())
}

fn load(path: &Path) -> Result<Grants> {
    let mut file = match private_options().read(true).open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Grants::new()),
        Err(_) => return Err(CONFIG),
    };
    check_private_file(&file, CONFIG)?;
    let mut text = String::new();
    file.read_to_string(&mut text).map_err(|_| CONFIG)?;
    toml::from_str(&text).map_err(|_| CONFIG)
}

fn update(path: &Path, profile: &Profile, access: Access) -> Result<()> {
    access.validate(profile)?;
    let mut grants = load(path)?;
    if access == Access::Off {
        grants.remove(&profile.id);
    } else {
        grants.insert(
            profile.id.clone(),
            Grant {
                access,
                target: target(profile)?,
            },
        );
    }
    let text = toml::to_string(&grants).map_err(|_| CONFIG)?;
    let mut file =
        tempfile::NamedTempFile::new_in(path.parent().ok_or(CONFIG)?).map_err(|_| CONFIG)?;
    file.write_all(text.as_bytes()).map_err(|_| CONFIG)?;
    file.persist(path).map_err(|_| CONFIG)?;
    Ok(())
}

fn current(profile: &Profile) -> Result<()> {
    if Profiles::load()
        .map_err(|_| CONFIG)?
        .profiles
        .contains(profile)
    {
        Ok(())
    } else {
        Err(FORBIDDEN)
    }
}

fn confirm_grant(profile: &Profile, access: Access) -> Result<()> {
    const INTERACTIVE: Error = Error::new(
        "forbidden",
        "The operator must grant access in an interactive terminal.",
    );
    let (input, mut prompt) = (io::stdin(), io::stderr().lock());
    if !input.is_terminal() || !io::stdout().is_terminal() || !prompt.is_terminal() {
        return Err(INTERACTIVE);
    }
    writeln!(
        prompt,
        "Grant {} access to agents for {} ({})?\nServer: {}  Database: {}  Login: {}",
        access.label(),
        profile.name,
        profile.environment,
        profile.endpoint(),
        profile.database,
        profile.user
    )
    .map_err(|_| INTERACTIVE)?;
    if access == Access::Read {
        writeln!(
            prompt,
            "Confirm only if this is a dedicated, restricted SQL login."
        )
        .map_err(|_| INTERACTIVE)?;
    }
    write!(prompt, "Type the profile name to confirm: ")
        .and_then(|_| prompt.flush())
        .map_err(|_| INTERACTIVE)?;
    let mut reply = String::new();
    input.read_line(&mut reply).map_err(|_| INTERACTIVE)?;
    if !reply.ends_with('\n') || reply.trim_end_matches(['\r', '\n']) != profile.name {
        return Err(Error::new("forbidden", "Grant not confirmed."));
    }
    Ok(())
}

pub fn set(profile: &Profile, access: Access) -> Result<()> {
    if access != Access::Off {
        access.validate(profile)?;
        confirm_grant(profile, access)?;
    }
    // Never hold the settings lock while waiting for input. Recheck the reviewed target.
    let _lock = Profiles::lock().map_err(|_| CONFIG)?;
    current(profile)?;
    update(&settings_file(GRANTS)?, profile, access)
}

fn effective(grants: &Grants, profile: &Profile) -> Result<Access> {
    let Some(grant) = grants.get(&profile.id) else {
        return Ok(Access::Off);
    };
    if grant.target != target(profile)? || grant.access.validate(profile).is_err() {
        return Ok(Access::Off);
    }
    Ok(grant.access)
}

/// Evaluate a newly loaded profile for permission display.
pub fn access(profile: &Profile) -> Result<Access> {
    effective(&load(&settings_file(GRANTS)?)?, profile)
}

/// Filter a list using one consistent snapshot of local grants.
pub fn visible(profiles: &[Profile]) -> Result<Vec<(&Profile, Access)>> {
    let grants = load(&settings_file(GRANTS)?)?;
    let mut visible = Vec::new();
    for profile in profiles {
        let access = effective(&grants, profile)?;
        if access != Access::Off {
            visible.push((profile, access));
        }
    }
    Ok(visible)
}

/// Recheck saved settings and grants, including for a previously opened session.
pub fn check(profile: &Profile, database: Option<&str>, read: bool) -> Result<()> {
    current(profile)?;
    allowed(access(profile)?, profile, database, read)
}

fn allowed(access: Access, profile: &Profile, database: Option<&str>, read: bool) -> Result<()> {
    if access == Access::Off
        || (read && access != Access::Read)
        || database.is_some_and(|db| db != profile.database)
    {
        return Err(FORBIDDEN);
    }
    Ok(())
}

pub fn authorize(profile: &Profile, database: Option<&str>, read: bool) -> Result<Secret> {
    check(profile, database, read)?;
    let password = profile.saved_password().map_err(|_| PASSWORD_UNAVAILABLE)?;
    if password.is_empty() {
        return Err(PASSWORD_UNAVAILABLE);
    }
    Ok(password)
}

/// Only pass fixed operation names and outcome codes. Never log arguments,
/// SQL text, driver errors, credentials or result data.
pub fn audit(operation: &str, profile: Option<&Profile>, outcome: &str) -> Result<()> {
    let config = Profiles::path().map_err(|_| CONFIG)?;
    let default = Profiles::default_path().map_err(|_| AUDIT)?;
    let mut event = event(operation, profile, outcome);
    if config != default {
        event["config_path"] = config.to_string_lossy().as_ref().into();
        append(&default.with_file_name(AUDIT_LOG), &event)?;
    }
    append(&config.with_file_name(AUDIT_LOG), &event)
}

fn event(operation: &str, profile: Option<&Profile>, outcome: &str) -> serde_json::Value {
    serde_json::json!({
        "time": chrono::Utc::now().to_rfc3339(),
        "operation": operation,
        "profile": profile.map(|p| &p.name),
        "database": profile.map(|p| &p.database),
        "environment": profile.map(|p| &p.environment),
        "outcome": outcome,
    })
}

fn append(path: &Path, event: &serde_json::Value) -> Result<()> {
    fs::create_dir_all(path.parent().ok_or(AUDIT)?).map_err(|_| AUDIT)?;
    let mut file = private_options()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|_| AUDIT)?;
    check_private_file(&file, AUDIT)?;
    file.write_all(format!("{event}\n").as_bytes())
        .map_err(|_| AUDIT)
}

#[cfg(test)]
mod tests;
