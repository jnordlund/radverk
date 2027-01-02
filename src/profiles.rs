//! Manage persisted profiles independently of the active editor and its session.
pub mod certificate;
mod save;
pub mod saved;
pub use save::SaveProblem;

use crate::{
    app::{
        Action::{self, *},
        App, Dialog, Status,
    },
    cli::{Launch, NextLaunch},
    connections::{self, Edit as GroupEdit},
    query::ReviewBody,
    workspace::{Job, Source, poll, start},
};
use crossterm::event::{KeyCode::*, KeyEvent, KeyModifiers as Mods};
use radverk::{
    db::{
        self,
        connection_test::{Failure, Field as TestField},
    },
    entra::{Entra, Method, SignIn},
    storage::{
        Environment, GroupColors, Profile, Profiles, Result, SaveError, Secret, ServerCertificate,
    },
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;
use zeroize::Zeroize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Select(usize),
    Menu(usize),
    Tabs,
    Recover,
    NewQuery,
    Browse,
    Open,
    Step(isize),
    Add,
    Import,
    Edit,
    Test,
    Diagnose,
    Details,
    ReviewSettings,
    InspectPin,
    Advanced,
    ToggleTls,
    ToggleGroup,
    ResetGroup,
    Limits,
    ResetLimits,
    Hint,
    ResetTls,
    Duplicate,
    SystemDatabases,
    Search,
    Guide,
    LocalServer,
    Databases,
    ChooseDatabase(usize),
    Star,
    RetrySave,
    SessionOnly,
    Remove,
    Save,
    Field(usize),
    Cycle(usize, isize),
}

pub const WELCOME: [(&str, &str, Action); 3] = [
    (
        "c     Connect to SQL Server",
        "Enter a server, database and sign-in details.",
        ProfileCommand(Command::Add),
    ),
    (
        "i     Import a connection string",
        "Paste an ADO.NET string into a hidden field.",
        ProfileCommand(Command::Import),
    ),
    (
        "d     Try the demo",
        "Explore sample rows offline. SQL is simulated.",
        Dismiss,
    ),
];

pub const NAME: usize = 0;
pub const ENV: usize = 1;
pub const HOST: usize = 2;
pub const PORT: usize = 3;
pub const DATABASE: usize = 4;
pub const USER: usize = 5;
pub const PASSWORD: usize = 6;
pub const GROUP: usize = 7;
pub const COLOR: usize = 8;
pub const TRUST: usize = 9;
pub const STORAGE: usize = 10;
const SESSION: &str = "Session only";
const KEYRING: &str = if cfg!(target_os = "macos") {
    "macOS Keychain"
} else {
    "Secret Service"
};
const DEFAULT_STORAGE: &str = if cfg!(target_os = "macos") {
    KEYRING
} else {
    SESSION
};
pub const CONNECT: usize = 15;
pub const QUERY: usize = 16;
pub const READ_ONLY: usize = 17;
pub const LABELS: [&str; 18] = [
    "Name",
    "Environment",
    "Server",
    "Port",
    "Database",
    "SQL user",
    "Password",
    "Group",
    "Color",
    "Trust certificate",
    "Password storage",
    "Authentication",
    "Tenant ID",
    "Pin certificate",
    "Client ID",
    "Connect timeout",
    "Query timeout",
    "Read-only editor",
];
pub const AUTH: usize = 11;
pub const TENANT: usize = 12;
pub const PIN: usize = 13;
pub const CLIENT: usize = 14;
const KERBEROS: &str = "Kerberos";
const SQL: &str = "SQL password";

// A single '=' can be part of a SQL login or database name. Keep option
// assignments and multi-part connection strings out of visible fields.
fn looks_like_connection_string(text: &str) -> bool {
    let mut options = text.split(';').filter_map(|part| part.split_once('='));
    let Some((key, _)) = options.next() else {
        return false;
    };
    options.next().is_some()
        || matches!(
            key.trim().to_ascii_lowercase().as_str(),
            "data source"
                | "server"
                | "address"
                | "addr"
                | "network address"
                | "initial catalog"
                | "database"
                | "user id"
                | "uid"
                | "user"
                | "password"
                | "pwd"
                | "access token"
                | "encrypt"
                | "servercertificate"
                | "server certificate"
                | "trustservercertificate"
                | "trust server certificate"
                | "integrated security"
                | "persist security info"
        )
}

pub fn authentication(profile: &Profile) -> &'static str {
    if profile.kerberos {
        KERBEROS
    } else {
        profile.entra.as_ref().map_or(SQL, |a| a.method.label())
    }
}

pub const PAGE: usize = 9;
const CHANGED: radverk::storage::Error = radverk::storage::Error::ProfilesChanged;

pub struct Form {
    pub original: Option<Profile>,
    pub fields: [String; LABELS.len()],
    pub environment: Environment,
    draft: String,
    // USER is shared by the SQL login and the two Entra methods. Keep the
    // inactive value only in this form, never in the saved profile.
    other_user: String,
    pin: Option<ServerCertificate>,
    verified_target: Option<(Environment, String, String)>,
    pub secret: Secret,
    pub field: usize,
    pub import: bool,
    pub advanced: bool,
    pub limits: bool,
    pub hide_group: bool,
    pub hide_tls: bool,
    pub group_path: Option<String>,
}

impl Form {
    fn new(original: Option<Profile>, import: bool) -> Self {
        let mut fields: [String; LABELS.len()] = Default::default();
        if let Some(p) = &original {
            fields = [
                p.name.clone(),
                String::new(), // ENV and PASSWORD have their own typed fields.
                p.server(),
                p.port.map(|port| port.to_string()).unwrap_or_default(),
                p.database.clone(),
                p.user.clone(),
                String::new(),
                p.group.clone(),
                p.color.map(String::from).unwrap_or_default(),
                p.trust_server_certificate.to_string(),
                if !p.uses_password() {
                    DEFAULT_STORAGE
                } else if p.session_password() {
                    SESSION
                } else {
                    KEYRING
                }
                .into(),
                authentication(p).into(),
                p.entra
                    .as_ref()
                    .map_or_else(String::new, |a| a.tenant.clone()),
                p.server_certificate
                    .as_ref()
                    .map(|pin| pin.path.clone())
                    .unwrap_or_default(),
                p.entra
                    .as_ref()
                    .and_then(|a| a.client_id)
                    .map(|id| id.to_string())
                    .unwrap_or_default(),
                p.editor
                    .connect_seconds
                    .map(|v| v.to_string())
                    .unwrap_or_default(),
                p.editor
                    .query_seconds
                    .map(|v| v.to_string())
                    .unwrap_or_default(),
                p.editor.read_only.to_string(),
            ];
        } else {
            fields[READ_ONLY] = "false".into();
            fields[AUTH] = SQL.into();
            fields[TRUST] = "false".into();
            fields[STORAGE] = DEFAULT_STORAGE.into();
        }
        Self {
            environment: original
                .as_ref()
                .map_or(Environment::Dev, |p| p.environment),
            verified_target: original
                .as_ref()
                .filter(|p| p.server_certificate.is_some())
                .map(|p| (p.environment, fields[HOST].clone(), fields[PORT].clone())),
            pin: original.as_ref().and_then(|p| p.server_certificate.clone()),
            advanced: original.as_ref().is_some_and(|p| {
                !p.group.is_empty()
                    || p.color.is_some()
                    || p.trust_server_certificate
                    || p.server_certificate.is_some()
            }),
            limits: false,
            hide_group: false,
            hide_tls: false,
            original,
            draft: Uuid::new_v4().to_string(),
            other_user: String::new(),
            fields,
            secret: Secret::default(),
            field: NAME,
            group_path: None,
            import,
        }
    }

    pub fn connection(&self) -> bool {
        !self.import && self.group_path.is_none()
    }

    pub fn order(&self) -> Vec<usize> {
        let fields: &[usize] = if self.group_path.is_some() {
            &[GROUP, COLOR]
        } else if self.import {
            &[NAME, ENV, GROUP, PASSWORD]
        } else if !self.advanced {
            if self.kerberos() {
                &[NAME, ENV, HOST, PORT, DATABASE, AUTH]
            } else if self.fields[AUTH] == Method::DeviceCode.label() {
                &[NAME, ENV, HOST, PORT, DATABASE, AUTH, USER, TENANT, CLIENT]
            } else if self.entra() {
                &[NAME, ENV, HOST, PORT, DATABASE, AUTH, USER, TENANT]
            } else {
                &[
                    NAME, ENV, HOST, PORT, DATABASE, USER, PASSWORD, STORAGE, AUTH,
                ]
            }
        } else if self.kerberos() {
            &[NAME, ENV, HOST, PORT, DATABASE, AUTH, GROUP, COLOR, PIN]
        } else if self.fields[AUTH] == Method::DeviceCode.label() {
            &[
                NAME, ENV, HOST, PORT, DATABASE, AUTH, USER, TENANT, CLIENT, GROUP, COLOR, PIN,
            ]
        } else if self.entra() {
            &[
                NAME, ENV, HOST, PORT, DATABASE, AUTH, USER, TENANT, GROUP, COLOR, PIN,
            ]
        } else {
            &[
                NAME, ENV, HOST, PORT, DATABASE, USER, PASSWORD, STORAGE, GROUP, COLOR, TRUST, PIN,
                AUTH,
            ]
        };
        let limits = self.advanced && self.limits;
        let mut order: Vec<_> = fields
            .iter()
            .copied()
            .filter(|i| match *i {
                GROUP | COLOR => !limits && !self.hide_group,
                TRUST | PIN => !limits && !self.hide_tls,
                _ => true,
            })
            .collect();
        if limits {
            order.extend([CONNECT, QUERY, READ_ONLY]);
        }
        order
    }

    fn suggest(&mut self, profiles: &[Profile]) {
        let base = if self.fields[NAME].is_empty() {
            if self.fields[HOST].trim().is_empty() || self.fields[DATABASE].trim().is_empty() {
                return;
            }
            format!("{}-{}", self.fields[HOST], self.fields[DATABASE])
                .replace(
                    |c: char| !c.is_alphanumeric() && !matches!(c, '-' | '_' | '.'),
                    "_",
                )
                .trim_start_matches('-')
                .to_owned()
        } else {
            self.fields[NAME].clone()
        };
        let mut candidate = base.clone();
        let mut suffix = 2;
        while profiles.iter().any(|p| p.name == candidate) {
            candidate = format!("{base}-{suffix}");
            suffix += 1;
        }
        self.fields[NAME] = candidate;
    }

    pub fn limits_changed(&self) -> bool {
        !self.fields[CONNECT].is_empty()
            || !self.fields[QUERY].is_empty()
            || self.fields[READ_ONLY] == "true"
    }

    fn editor_settings(&self) -> Result<radverk::storage::EditorSettings> {
        let seconds = |i: usize| {
            let value = &self.fields[i];
            if value.is_empty() {
                Ok(None)
            } else {
                value
                    .parse()
                    .map(Some)
                    .map_err(|_| "Use 1–65535 seconds or clear the timeout for its default.")
            }
        };
        Ok(radverk::storage::EditorSettings {
            connect_seconds: seconds(CONNECT)?,
            query_seconds: seconds(QUERY)?,
            read_only: self.fields[READ_ONLY] == "true",
        })
    }

    pub fn required(&self, field: usize) -> bool {
        matches!(field, NAME | HOST | DATABASE | USER | PASSWORD | TENANT)
            || field == CLIENT && std::env::var_os("RADVERK_ENTRA_CLIENT_ID").is_none()
    }

    fn step(&mut self, delta: isize) {
        let order = self.order();
        let index = order.iter().position(|i| *i == self.field).unwrap();
        self.field = order[(index as isize + delta).rem_euclid(order.len() as isize) as usize];
    }

    pub fn kerberos(&self) -> bool {
        self.fields[AUTH] == KERBEROS
    }
    pub fn entra(&self) -> bool {
        self.fields[AUTH] != SQL && !self.kerberos()
    }
    fn select_field(&mut self, field: usize, delta: isize) {
        if self.order().contains(&field) {
            self.field = field;
            self.cycle(delta);
        }
    }

    fn cycle(&mut self, delta: isize) {
        let next = |i: usize, len: usize| (i as isize + delta).rem_euclid(len as isize) as usize;
        let field = &mut self.fields[self.field];
        let choices: &[&str] = match self.field {
            ENV => {
                let choices = Environment::ALL;
                let i = choices
                    .iter()
                    .position(|&env| env == self.environment)
                    .unwrap();
                self.environment = choices[next(i, choices.len())];
                return;
            }
            TRUST | READ_ONLY => &["false", "true"],
            STORAGE => &[SESSION, KEYRING],
            AUTH => &[
                SQL,
                Method::DeviceCode.label(),
                Method::AzureCli.label(),
                KERBEROS,
            ],
            _ => return,
        };
        let i = choices.iter().position(|v| v == field).unwrap();
        let value = choices[next(i, choices.len())];
        let swap_user = self.field == AUTH && (*field == SQL) != (value == SQL);
        *field = value.into();
        if self.field == AUTH {
            self.secret.zeroize();
            self.fields[TRUST] = "false".into();
            if swap_user {
                std::mem::swap(&mut self.fields[USER], &mut self.other_user);
            }
        }
    }

    fn is_choice(field: usize) -> bool {
        matches!(field, AUTH | ENV | TRUST | STORAGE | READ_ONLY)
    }

    fn input(&mut self) -> Option<&mut String> {
        match self.field {
            PASSWORD => Some(&mut self.secret),
            i if Self::is_choice(i) => None,
            i => Some(&mut self.fields[i]),
        }
    }

    fn unpack(&mut self, profiles: &[Profile]) -> Result<()> {
        let f = &self.fields;
        let (profile, password, path) = Profile::import_draft(
            if f[NAME].is_empty() {
                "import".into()
            } else {
                f[NAME].clone()
            },
            self.environment,
            f[GROUP].clone(),
            &self.secret,
        )?;
        let name = self.fields[NAME].clone();
        *self = Self::new(Some(profile), false);
        if let Some(path) = path {
            self.fields[PIN] = path;
            self.advanced = true;
            self.hide_tls = false;
        }
        self.fields[NAME] = name;
        self.suggest(profiles);
        self.original = None;
        self.secret = password;
        Ok(())
    }

    pub fn persistent(&self) -> bool {
        self.fields[STORAGE] == KEYRING
    }

    fn profile(&self) -> Result<Profile> {
        self.profile_for(&self.fields[DATABASE])
    }

    fn profile_for(&self, database: &str) -> Result<Profile> {
        let f = &self.fields;
        if !f[GROUP].is_empty()
            && !connections::valid(&f[GROUP])
            && self.original.as_ref().is_none_or(|p| p.group != f[GROUP])
        {
            return Err(
                "Use a path like Team/Operations or clear Group to move to the root.".into(),
            );
        }
        let (host, port, instance) =
            Profile::parse_server(&f[HOST], (!f[PORT].is_empty()).then_some(f[PORT].as_str()))?;
        let device = f[AUTH] == Method::DeviceCode.label();
        let client_id = if device && !f[CLIENT].is_empty() {
            Some(Entra::parse_client_id(&f[CLIENT])?)
        } else {
            None
        };
        let mut p = Profile {
            name: f[NAME].clone(),
            environment: self.environment,
            group: f[GROUP].clone(),
            host,
            port,
            instance,
            database: database.into(),
            user: if self.kerberos() {
                String::new()
            } else {
                f[USER].clone()
            },
            kerberos: self.kerberos(),
            id: self.draft.clone(),
            entra: self.entra().then(|| Entra {
                tenant: f[TENANT].clone(),
                client_id,
                method: if device {
                    Method::DeviceCode
                } else {
                    Method::AzureCli
                },
            }),
            color: match f[COLOR].as_str() {
                "" | "default" => None,
                _ => Some(f[COLOR].clone().try_into()?),
            },
            editor: self.editor_settings()?,
            #[cfg(target_os = "macos")]
            session_only: self.fields[AUTH] == SQL && !self.persistent(),
            #[cfg(target_os = "linux")]
            secret_service: self.fields[AUTH] == SQL && self.persistent(),
            trust_server_certificate: f[TRUST] == "true",
            server_certificate: if f[PIN].is_empty() {
                None
            } else if let Some(pin) = self.pin.as_ref().filter(|pin| pin.path == f[PIN]) {
                Some(pin.clone())
            } else {
                return Err("Use Ctrl+K to verify the certificate fingerprint first.".into());
            },
        };
        if p.server_certificate.is_some()
            && self
                .verified_target
                .as_ref()
                .is_some_and(|t| *t != self.pin_target())
        {
            return Err("Target changed. Use Ctrl+K to verify the certificate again.".into());
        }
        p.validate()?;
        if !p.uses_password() {
            if let Some(old) = self.original.as_ref().filter(|o| o.same_connection(&p)) {
                p.id.clone_from(&old.id);
            }
        } else if self.secret.is_empty() {
            let old = self
                .original
                .as_ref()
                .filter(|old| old.same_connection(&p))
                .ok_or("Enter a password for a new or changed connection.")?;
            p.id.clone_from(&old.id);
        }
        Ok(p)
    }
}

type Grants = std::collections::HashMap<String, &'static str>;

pub struct Review {
    pub expanded: bool,
    pub body: ReviewBody,
    pub old: Option<Profile>,
    pub next: Option<Profile>,
    pub group: Option<GroupEdit>,
}
impl Review {
    fn new(
        old: Option<Profile>,
        next: Option<Profile>,
        grants: Option<&Grants>,
        expanded: bool,
    ) -> Self {
        let p = next.as_ref().or(old.as_ref()).unwrap();
        let target = format!(
            "{} · {} · {} / {}",
            p.environment,
            p.name,
            p.endpoint(),
            p.database
        );
        let mut text = format!(
            "{}\nGroup      {}\nColor      {}\nTLS        {}\n\n",
            p.entra.as_ref().map_or_else(
                || if p.kerberos {
                    p.login_label().into()
                } else {
                    format!("SQL user   {}", p.user)
                },
                |a| {
                    let mut login =
                        format!("{}   {}\nTenant     {}", a.method.label(), p.user, a.tenant);
                    if let Some(id) = a.client_id {
                        login.push_str(&format!("\nClient ID  {id}"));
                    }
                    login
                }
            ),
            p.group,
            p.color
                .map(String::from)
                .unwrap_or_else(|| "default".into()),
            if p.server_certificate.is_some() {
                "Encrypted · Exact server certificate"
            } else if p.trust_server_certificate {
                "Encrypted · Server certificate NOT verified"
            } else {
                "Encrypted · Verify server certificate"
            }
        );
        if expanded || p.editor != Default::default() {
            text.push_str(&format!(
                "Editor     {} · Connect {}s · Query {}s\n",
                if p.editor.read_only {
                    "Read-only"
                } else {
                    "Read/write"
                },
                p.editor.connect_timeout().as_secs(),
                p.editor.query_timeout().as_secs()
            ));
        }
        if let Some(pin) = &p.server_certificate {
            text.push_str(&format!(
                "Pinned certificate   {}\nSHA-256   {}\n\n",
                pin.path, pin.sha256
            ));
        }
        let storage = |p: &Profile| {
            if !p.uses_password() {
                "none"
            } else if p.session_password() {
                SESSION
            } else {
                KEYRING
            }
        };
        if expanded {
            text.push_str(&format!(
                "Login      {} · Storage {}\n",
                authentication(p),
                storage(p)
            ));
        }
        if p.environment == Environment::Prod {
            text.push_str("PRODUCTION · Verify this target before confirming.\n");
        }
        if let (Some(a), Some(b)) = (&old, &next) {
            let from = Form::new(Some(a.clone()), false);
            let to = Form::new(Some(b.clone()), false);
            let field = |form: &Form, index| -> String {
                match index {
                    ENV => form.environment.to_string(),
                    STORAGE => storage(form.original.as_ref().unwrap()).to_owned(),
                    PASSWORD => String::new(),
                    _ => form.fields[index].clone(),
                }
            };
            for (i, label) in LABELS.iter().enumerate() {
                let (before, after) = (field(&from, i), field(&to, i));
                if before != after {
                    let display = |s: String| if s.is_empty() { "default".into() } else { s };
                    text.push_str(&format!(
                        "Changed    {label}   {} → {}\n",
                        display(before),
                        display(after)
                    ));
                }
            }
            if a.server_certificate != b.server_certificate
                && let Some(pin) = &a.server_certificate
            {
                text.push_str(&format!("Previous SHA-256   {}\n", pin.sha256));
            }
        }
        let previous = old.as_ref().map_or("off", |o| {
            grants.map_or("unknown", |g| g.get(&o.id).copied().unwrap_or("off"))
        });
        let access = match (&old, &next) {
            (_, None) => "profile removed",
            (Some(a), Some(b)) if a.id == b.id && a.name == b.name => "unchanged",
            _ => "No permissions carried over.",
        };
        text.push_str(&format!("Agents     {previous} → {access}\n"));
        text.push_str(match (&old, &next) {
            (_, None) if p.kerberos => "Remove this profile. Your Kerberos ticket is unchanged.",
            (Some(old), Some(new)) if old.uses_password() && new.kerberos => {
                "Remove the SQL password. Use the current Kerberos ticket."
            }
            (_, Some(new)) if new.kerberos => {
                "Verify TLS and use the current ticket. No password is saved."
            }
            (_, None) if p.entra.is_some() => "Remove this profile and forget its in-memory token.",
            (Some(old), Some(new)) if old.uses_password() && new.entra.is_some() => {
                "Remove the SQL password and start a new workspace. No token is saved."
            }
            (_, Some(new)) if new.entra.is_some() => "Save sign-in settings. No token is saved.",
            (_, None) if p.uses_secret_service() => {
                "Remove this profile and its Secret Service password."
            }
            (_, None) if p.session_password() => {
                "Remove this profile and forget its session password."
            }
            (_, None) => "Remove this profile and its Keychain password.",
            (Some(a), Some(b)) if a.id == b.id => "Keep the current password and workspace.",
            (Some(_), Some(_)) if p.uses_secret_service() => {
                "Save the password in Secret Service and create a new workspace."
            }
            (Some(old), Some(_)) if old.uses_secret_service() => {
                "Delete the saved password. Use session storage and a new workspace."
            }
            (Some(old), Some(_)) if p.session_password() && !old.session_password() => {
                "Delete the saved password. Use session storage and a new workspace."
            }
            (Some(_), Some(_)) if p.session_password() => {
                "Replace the session password and create a new workspace."
            }
            (Some(_), Some(_)) => "Replace the password in Keychain and create a new workspace.",
            _ if p.uses_secret_service() => {
                "Save the password in Secret Service for future sessions."
            }
            _ if p.session_password() => "Save settings. Keep the password in memory until exit.",
            _ => "Store the password in macOS Keychain.",
        });
        if old
            .as_ref()
            .is_some_and(|o| next.as_ref().is_none_or(|n| n.id != o.id))
        {
            text.push_str("\nOld tabs keep their text and results but will disconnect.");
        }
        Self {
            expanded,
            body: ReviewBody::new(&target, &text),
            group: None,
            old,
            next,
        }
    }
}

enum Update {
    Tabs(Vec<crate::restore::PreviewTab>),
    SavedForm(Command, Option<Grants>),
    Loaded(Profiles, Option<Grants>),
    Group(GroupEdit, GroupColors),
    Databases(Vec<String>, Option<String>),
    Connected(Box<Profile>),
    TestFailed(Failure),
    PasswordRequired(Box<Profile>, &'static str),
    SaveFailed(SaveError),
    Changed(Box<Change>),
    Launch(crate::cli::Launch),
}

// Check the local leaf before requesting credentials. The driver still
// verifies a fresh snapshot at login, including changes after this check.
fn pin_failure(p: &Profile) -> Option<Update> {
    let reason = p.server_certificate.as_ref()?.verify_file().err()?;
    Some(Update::TestFailed(Failure {
        reason,
        field: Some(TestField::Certificate),
        stage: "TLS",
        code: "Local certificate file".into(),
    }))
}

fn start_test(test: impl FnOnce() -> Result<Update> + Send + 'static) -> Job<Update> {
    start(move || Ok(test().unwrap_or_else(|reason| Update::TestFailed(Failure::other(reason)))))
}

struct Change {
    old: Option<Profile>,
    next: Option<Profile>,
    warning: Option<&'static str>,
}
fn change(
    old: Option<Profile>,
    next: Option<Profile>,
    secret: Option<Secret>,
    open: bool,
) -> Result<Update> {
    let _lock = Profiles::lock()?;
    let mut settings = Profiles::load()?;
    let index = old
        .as_ref()
        .map(|p| settings.profiles.iter().position(|v| v == p).ok_or(CHANGED))
        .transpose()?;
    let mut warning = if let Some(p) = &next {
        if let Some(pin) = &p.server_certificate {
            pin.verify_file()?;
        }
        match settings.put_checked(index, p.clone(), secret.as_ref()) {
            Ok(warning) => warning,
            Err(error) => return Ok(Update::SaveFailed(error)),
        }
    } else {
        settings.remove(index.ok_or(CHANGED)?)?;
        None
    };
    if open && let Some(p) = &next {
        // Use the settings just saved under the lock, including any concurrent
        // changes to other profiles. Never fall back to a positional selection.
        match Launch::saved(settings, &p.name) {
            Ok(launch) => return Ok(Update::Launch(launch)),
            Err(_) => {
                warning = Some("Cannot open the saved profile. Reopen it from the profile list.")
            }
        }
    }
    Ok(Update::Changed(Box::new(Change { old, next, warning })))
}

fn change_group(
    edit: GroupEdit,
    mut expected: Vec<Profile>,
    colors: GroupColors,
) -> Result<Update> {
    let _lock = Profiles::lock()?;
    let mut settings = Profiles::load()?;
    expected.sort_by(|a, b| a.id.cmp(&b.id));
    let mut actual: Vec<_> = settings.profiles.iter().collect();
    actual.sort_by(|a, b| a.id.cmp(&b.id));
    if colors != settings.group_colors || !actual.into_iter().eq(&expected) {
        return Err(CHANGED);
    }
    edit.apply(&mut settings.profiles, &mut settings.group_colors)?;
    settings.save()?;
    Ok(Update::Group(edit, settings.group_colors))
}

fn navigation(code: crossterm::event::KeyCode) -> Option<Command> {
    use Command as C;
    Some(match code {
        Up => C::Step(-1),
        Down => C::Step(1),
        PageUp => C::Step(-(PAGE as isize)),
        PageDown => C::Step(PAGE as isize),
        Home => C::Step(isize::MIN),
        End => C::Step(isize::MAX),
        _ => return None,
    })
}

pub struct DatabasePicker {
    pub system: bool,
    pub names: Vec<String>,
    pub filter: String,
    pub hits: Vec<usize>,
    pub selected: usize,
}

impl DatabasePicker {
    pub(crate) fn new(names: Vec<String>, current: &str) -> Self {
        let mut picker = Self {
            system: false,
            hits: Vec::new(),
            selected: 0,
            filter: String::new(),
            names,
        };
        picker.filter();
        picker.selected = picker
            .hits
            .iter()
            .position(|&i| picker.names[i] == current)
            .unwrap_or(0);
        picker
    }

    fn filter(&mut self) {
        let term = self.filter.to_lowercase();
        self.hits = self
            .names
            .iter()
            .enumerate()
            .filter_map(|(i, name)| {
                let name = name.to_lowercase();
                let system = matches!(name.as_str(), "master" | "model" | "msdb" | "tempdb");
                (name.contains(&term) && (self.system || !system || !term.is_empty())).then_some(i)
            })
            .collect();
        self.selected = 0;
    }

    fn key(&mut self, k: KeyEvent) -> Option<Command> {
        match k.code {
            F(4) => return Some(Command::SystemDatabases),
            F(5) => return Some(Command::Databases),
            Enter => {
                return self
                    .hits
                    .get(self.selected)
                    .copied()
                    .map(Command::ChooseDatabase);
            }
            Backspace => {
                self.filter.pop();
            }
            Char('u') if k.modifiers == Mods::CONTROL => self.filter.clear(),
            Char(c) if !c.is_control() && (k.modifiers - Mods::SHIFT).is_empty() => {
                self.filter.push(c)
            }
            _ => return navigation(k.code),
        }
        self.filter();
        None
    }
}

pub struct Progress {
    started: Instant,
    stop: CancellationToken,
    credentials: Arc<AtomicBool>,
}

impl Progress {
    pub fn cancelled(&self) -> bool {
        self.stop.is_cancelled()
    }

    pub fn expanded_stage(&self, now: Instant) -> Option<&'static str> {
        if self.cancelled() || now.saturating_duration_since(self.started).as_secs() < 2 {
            return None;
        }
        Some(if self.credentials.load(Ordering::Relaxed) {
            "Waiting for credentials"
        } else {
            "Connecting to SQL Server"
        })
    }

    pub fn label(&self, message: &str) -> String {
        let seconds = self.started.elapsed().as_secs();
        if self.credentials.load(Ordering::Relaxed) {
            format!(
                "{} · {seconds} / 60 s · Esc to cancel",
                crate::query::WAITING_FOR_KEYCHAIN
            )
        } else if seconds < 2 {
            message.to_owned()
        } else {
            format!("{message}  {seconds}s elapsed · Esc to cancel")
        }
    }
}

#[derive(Default)]
pub struct Panel {
    pub overlay: Option<saved::Overlay>,
    pub setup: bool,
    pub search: Option<String>,
    previous: Option<Form>,
    grants: Option<Grants>,
    pub test: Option<Progress>,
    pub colors: GroupColors,
    pub edit_group: Option<String>,
    pub requested: Option<(Profile, Command)>,
    pub profiles: Vec<Profile>,
    pub selected: usize,
    pub form: Option<Form>,
    pub picker: Option<DatabasePicker>,
    pub save_problem: Option<SaveProblem>,
    saving: Option<Profile>,
    pub listing: Option<Progress>,
    pub review: Option<Review>,
    pub message: &'static str,
    pub error: bool,
    pub failure: Option<Failure>,
    pub show_details: bool,
    pub loaded: bool,
    job: Option<Job<Update>>,
    pub sign_in: Option<SignIn>,
    pub diagnostics: radverk::diagnostics::Diagnostics,
}
impl Panel {
    pub fn welcome(settings: Profiles) -> Self {
        let mut panel = Self {
            setup: true,
            loaded: true,
            profiles: settings.profiles,
            colors: settings.group_colors,
            ..Self::default()
        };
        panel.sort(crate::restore::Workspace::last_profile().as_deref());
        panel
    }

    pub fn local(name: String, port: u16, password: Secret) -> Self {
        let mut f = Form::new(None, false);
        f.fields[NAME] = name;
        f.environment = Environment::Local;
        f.fields[HOST] = "127.0.0.1".into();
        f.fields[PORT] = port.to_string();
        f.fields[USER] = "sa".into();
        f.fields[DATABASE] = "master".into();
        f.fields[TRUST] = "true".into();
        f.advanced = true;
        if password.is_empty() {
            f.field = PASSWORD;
        }
        f.secret = password;
        Self {
            form: Some(f),
            ..Self::open()
        }
    }
    pub fn open() -> Self {
        Self {
            message: "Loading profiles…",
            job: Some(start(|| {
                let settings = Profiles::load()?;
                let grants = radverk::agent::policy::visible(&settings.profiles)
                    .ok()
                    .map(|rows| {
                        rows.into_iter()
                            .map(|(profile, level)| (profile.id.clone(), level.label()))
                            .collect()
                    });
                Ok(Update::Loaded(settings, grants))
            })),
            ..Self::default()
        }
    }

    pub fn busy(&self) -> bool {
        self.job.is_some()
            || self
                .review
                .as_ref()
                .is_some_and(|r| r.body.pending.is_some())
    }
    fn sort(&mut self, id: Option<&str>) {
        if self.setup {
            self.profiles.sort_by_cached_key(|p| p.name.to_lowercase());
        } else {
            self.profiles
                .sort_by(|a, b| (&a.group, &a.name).cmp(&(&b.group, &b.name)));
        }
        self.selected = self
            .profiles
            .iter()
            .position(|p| Some(p.id.as_str()) == id)
            .unwrap_or_else(|| self.selected.min(self.profiles.len().saturating_sub(1)));
    }
    fn fail(&mut self, error: &'static str) {
        self.message = error;
        self.error = true;
        self.failure = None;
        self.show_details = false;
    }
    pub fn matches(&self) -> Vec<usize> {
        let term = self.search.as_deref().unwrap_or_default().to_lowercase();
        self.profiles
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                (term.is_empty()
                    || [
                        &p.name,
                        &p.host,
                        &p.database,
                        &p.group,
                        p.environment.as_str(),
                    ]
                    .iter()
                    .any(|v| v.to_lowercase().contains(&term)))
                .then_some(i)
            })
            .collect()
    }

    fn filter_profiles(&mut self) {
        self.selected = self.matches().first().copied().unwrap_or(0);
    }

    fn parse_import(&mut self) -> Result<()> {
        let f = self.form.as_mut().unwrap();
        f.field = PASSWORD;
        let name = f.fields[NAME].clone();
        f.unpack(&self.profiles)?;
        let taken = !name.is_empty() && f.fields[NAME] != name;
        self.previous = None;
        self.clear_feedback();
        self.message = if taken {
            "Name taken. Check the suggested name and TLS before testing."
        } else {
            "Parsed. Check the server and TLS settings, then press Ctrl+T."
        };
        Ok(())
    }

    pub fn paste(&mut self, text: Secret) {
        if text.is_empty()
            || self.overlay.is_some()
            || self.busy()
            || self.review.is_some()
            || self.save_problem.is_some()
        {
            return;
        }
        if let Some(picker) = &mut self.picker {
            if !text.contains('=') && !text.chars().any(char::is_control) {
                picker.filter.push_str(&text);
                picker.filter();
            }
            return;
        }
        if self.form.is_none()
            && let Some(filter) = &mut self.search
        {
            if !text.contains('=') && !text.chars().any(char::is_control) {
                filter.push_str(&text);
                self.filter_profiles();
            }
            return;
        }
        let Some(form) = &mut self.form else { return };
        if text.chars().any(char::is_control) {
            self.fail("Paste one line without control characters.");
            return;
        }
        if form.import && text.contains('=') {
            form.secret = text;
            if let Err(e) = self.parse_import() {
                self.fail(e.message());
            }
            return;
        }
        let use_import = match form.field {
            PASSWORD => false,
            DATABASE => looks_like_connection_string(&text),
            USER if !form.entra() => looks_like_connection_string(&text),
            _ => text.contains('='),
        };
        if use_import {
            self.fail("Use Import for a connection string.");
            return;
        }
        if let Some(field) = form.input() {
            field.push_str(&text);
            self.clear_feedback();
        }
    }
    pub fn key(&mut self, k: KeyEvent) -> Option<Action> {
        use Command as C;
        if let Some(view) = &self.overlay {
            return view.key(k);
        }
        if self.job.is_some() {
            if self.setup && self.loaded && self.form.is_none() && k.code == Esc {
                return Some(Dismiss);
            }
            if self.sign_in.as_ref().and_then(SignIn::challenge).is_some()
                && k.kind == crossterm::event::KeyEventKind::Press
                && k.modifiers.is_empty()
            {
                match k.code {
                    Char('o') => return Some(Identity(crate::identity::Command::Open)),
                    Char('y') => return Some(Identity(crate::identity::Command::Copy)),
                    _ => {}
                }
            }
            if k.code == Esc
                && (self.test.is_some() || self.sign_in.is_some() || self.listing.is_some())
            {
                return Some(Dismiss);
            }
            return None;
        }
        if let Some(problem) = &self.save_problem {
            if k.kind != crossterm::event::KeyEventKind::Press {
                return None;
            }
            return match k.code {
                Esc => Some(Dismiss),
                Enter if problem.retry && k.modifiers.is_empty() => {
                    Some(ProfileCommand(C::RetrySave))
                }
                Char('s' | 'S') if problem.session && (k.modifiers - Mods::SHIFT).is_empty() => {
                    Some(ProfileCommand(C::SessionOnly))
                }
                _ => None,
            };
        }
        if self.setup && self.form.is_none() && !self.profiles.is_empty() {
            match k.code {
                F(2) => return Some(ProfileCommand(C::Tabs)),
                F(4) => return Some(ProfileCommand(C::Menu(self.selected))),
                Char('M') if self.search.is_none() => {
                    return Some(ProfileCommand(C::Menu(self.selected)));
                }
                _ => {}
            }
        }
        if self.failure.is_some() && k.code == F(2) {
            return Some(ProfileCommand(C::Details));
        }
        if self.form.is_none()
            && let Some(filter) = &mut self.search
        {
            match k.code {
                Esc => return Some(Dismiss),
                Enter => return Some(ProfileCommand(C::Open)),
                F(3) => return Some(ProfileCommand(C::Star)),
                Backspace => {
                    filter.pop();
                }
                Char('u') if k.modifiers == Mods::CONTROL => filter.clear(),
                Char(c) if !c.is_control() && (k.modifiers - Mods::SHIFT).is_empty() => {
                    filter.push(c)
                }
                _ => return navigation(k.code).map(ProfileCommand),
            }
            self.filter_profiles();
            return None;
        }
        if k.code == Esc {
            return Some(Dismiss);
        }
        if let Some(picker) = &mut self.picker {
            return picker.key(k).map(ProfileCommand);
        }
        if let Some(review) = &self.review {
            if k.code == F(2) && review.group.is_none() {
                return Some(ProfileCommand(C::ReviewSettings));
            }
            return crate::dialog::input::review_key(k, review.body.page);
        }
        if !self.loaded {
            return None;
        }
        if self.setup && self.form.is_none() {
            if !k.modifiers.is_empty() {
                return None;
            }
            return match k.code {
                Char('n') if !self.profiles.is_empty() => Some(ProfileCommand(C::NewQuery)),
                Char('r') if !self.profiles.is_empty() => Some(ProfileCommand(C::Recover)),
                Char('e') if !self.profiles.is_empty() => Some(ProfileCommand(C::Edit)),
                Char('t') if !self.profiles.is_empty() => Some(ProfileCommand(C::Test)),
                Enter if self.profiles.is_empty() => Some(WELCOME[self.selected].2),
                F(3) if !self.profiles.is_empty() => Some(ProfileCommand(C::Star)),
                Enter => Some(ProfileCommand(C::Open)),
                Char('a') if !self.profiles.is_empty() => Some(ProfileCommand(C::Add)),
                Char('c') => Some(ProfileCommand(C::Add)),
                Char('i') => Some(ProfileCommand(C::Import)),
                Char('/') if !self.profiles.is_empty() => Some(ProfileCommand(C::Search)),
                F(1) => Some(ProfileCommand(C::Guide)),
                Char('l') => Some(ProfileCommand(C::LocalServer)),
                Char('d') => Some(Dismiss),
                Char('q') => Some(Quit),
                _ => navigation(k.code).map(ProfileCommand),
            };
        }
        let cmd = if let Some(form) = &mut self.form {
            match k.code {
                F(1) if form.connection() => C::Hint,
                F(5) if form.advanced => C::Limits,
                F(9) if form.advanced && form.limits => C::ResetLimits,
                F(6) if form.advanced && !form.limits => C::ToggleTls,
                F(7) if form.advanced && !form.limits => C::ToggleGroup,
                F(8) if form.connection() && form.original.is_none() => C::Import,
                F(8) if form.connection() => C::Duplicate,
                F(9) if form.advanced => C::ResetTls,
                F(10) if form.advanced && !form.limits => C::ResetGroup,
                F(3) if form.connection() => C::Databases,
                F(4) if form.connection() => C::Advanced,
                Tab | Down => C::Step(1),
                BackTab | Up => C::Step(-1),
                Enter => C::Step(1),
                Left | Right
                    if k.modifiers.is_empty() && matches!(form.field, AUTH | ENV | STORAGE) =>
                {
                    C::Cycle(form.field, if k.code == Left { -1 } else { 1 })
                }
                Char(' ') if Form::is_choice(form.field) => C::Field(form.field),
                Char('k') if k.modifiers == Mods::CONTROL && form.connection() => C::InspectPin,
                Char('s') if k.modifiers == Mods::CONTROL => C::Save,
                Char('t') if k.modifiers == Mods::CONTROL => C::Test,
                _ => {
                    let pin = form.field == PIN;
                    let input = form.input()?;
                    match k.code {
                        Backspace => {
                            input.pop()?;
                        }
                        Char('u') if k.modifiers == Mods::CONTROL => {
                            if input.is_empty() && !pin {
                                return None;
                            }
                            input.zeroize();
                            if pin {
                                form.pin = None;
                            }
                        }
                        Char(c) if !c.is_control() && (k.modifiers - Mods::SHIFT).is_empty() => {
                            input.push(c)
                        }
                        _ => return None,
                    }
                    self.clear_feedback();
                    return None;
                }
            }
        } else {
            match k.code {
                Char('a') => C::Add,
                Char('i') => C::Import,
                Char('t') => C::Test,
                Char('d')
                    if k.modifiers.is_empty()
                        && k.kind == crossterm::event::KeyEventKind::Press =>
                {
                    C::Diagnose
                }
                Char('e') | Enter => C::Edit,
                Delete => C::Remove,
                _ => navigation(k.code)?,
            }
        };
        Some(ProfileCommand(cmd))
    }
}

impl Panel {
    pub fn certificate_failure(&self) -> bool {
        self.failure
            .as_ref()
            .is_some_and(|e| e.field == Some(TestField::Certificate) || e.stage == "TLS")
    }
    fn clear_feedback(&mut self) {
        self.message = "";
        self.error = false;
        self.failure = None;
        self.show_details = false;
        self.diagnostics = Default::default();
    }

    fn command(&mut self, cmd: Command) -> Result<()> {
        use Command::*;
        if cmd == Databases {
            self.picker = None;
        }
        if let Some(picker) = &mut self.picker {
            match cmd {
                SystemDatabases => {
                    picker.system = !picker.system;
                    picker.filter();
                }
                Step(d) => {
                    picker.selected = picker
                        .selected
                        .saturating_add_signed(d)
                        .min(picker.hits.len().saturating_sub(1))
                }
                ChooseDatabase(i) if picker.hits.contains(&i) => {
                    let form = self.form.as_mut().unwrap();
                    form.fields[DATABASE].clone_from(&picker.names[i]);
                    form.field = DATABASE;
                    if form.fields[NAME].is_empty() {
                        form.suggest(&self.profiles);
                    }
                    self.picker = None;
                    self.message = "Database selected. Press Ctrl+T to test the connection.";
                }
                _ => {}
            }
            return Ok(());
        }
        if let Some(f) = &mut self.form
            && f.connection()
        {
            match cmd {
                Hint => {
                    let hint = match f.field {
                        PIN => {
                            "Ctrl+K compares this file with the saved pin and an independent SHA-256."
                        }
                        TRUST => {
                            "Skip verification only on a trusted DEV network or LOCAL loopback."
                        }
                        AUTH => {
                            "Use ← / → to change login method. Switching clears the draft password."
                        }
                        STORAGE => {
                            "Session only keeps the password in memory. Agents cannot use it."
                        }
                        READ_ONLY => {
                            "Requires the SQL helper. Only SELECT batches can run in the editor."
                        }
                        CONNECT | QUERY => {
                            "Seconds (1–65535). Ctrl+U restores the default for this field."
                        }
                        DATABASE => {
                            "Type a database name or press F3 to list accessible databases."
                        }
                        GROUP | COLOR => {
                            "Use / for subgroups and RRGGBB for color. Ctrl+U clears a field."
                        }
                        _ => "Tab moves forward. Ctrl+U clears a field. Ctrl+T tests the draft.",
                    };
                    if !self.error {
                        self.message = hint;
                    }
                    return Ok(());
                }
                Advanced => f.advanced = !f.advanced,
                Limits if f.advanced => f.limits = !f.limits,
                ResetLimits if f.advanced && f.limits => {
                    f.fields[CONNECT].clear();
                    f.fields[QUERY].clear();
                    f.fields[READ_ONLY] = "false".into();
                    self.clear_feedback();
                    return Ok(());
                }
                ToggleTls if f.advanced => f.hide_tls = !f.hide_tls,
                ToggleGroup if f.advanced => f.hide_group = !f.hide_group,
                ResetTls if f.advanced => {
                    f.fields[TRUST] = "false".into();
                    f.fields[PIN].clear();
                    f.pin = None;
                    self.clear_feedback();
                    return Ok(());
                }
                ResetGroup if f.advanced => {
                    f.fields[GROUP].clear();
                    f.fields[COLOR].clear();
                    self.clear_feedback();
                    return Ok(());
                }
                Duplicate if f.original.is_some() => {
                    f.original = None;
                    f.secret.zeroize();
                    f.suggest(&self.profiles);
                    f.field = NAME;
                    self.clear_feedback();
                    self.message = "Copy settings only. Check the name and sign-in details.";
                    return Ok(());
                }
                Import if f.original.is_none() => {
                    let mut import = Form::new(None, true);
                    import.environment = f.environment;
                    import.fields[NAME].clone_from(&f.fields[NAME]);
                    import.fields[GROUP].clone_from(&f.fields[GROUP]);
                    import.field = PASSWORD;
                    self.previous = self.form.replace(import);
                    self.clear_feedback();
                    return Ok(());
                }
                _ => return self.edit(cmd),
            }
            if !f.order().contains(&f.field) {
                f.field = AUTH;
            }
            return Ok(());
        }
        self.edit(cmd)
    }

    fn edit(&mut self, cmd: Command) -> Result<()> {
        use Command::*;
        if let Some(f) = &mut self.form
            && f.connection()
            && f.fields[NAME].is_empty()
            && (matches!(cmd, Test | Save | Databases)
                || matches!(cmd, Step(_)) && f.field == DATABASE)
        {
            f.suggest(&self.profiles);
        }
        if cmd == Save
            && self
                .form
                .as_ref()
                .is_some_and(|f| f.import && !f.secret.is_empty())
        {
            return self.parse_import();
        }
        let cmd = if cmd == Test
            && self
                .form
                .as_ref()
                .is_some_and(|f| f.connection() && f.fields[DATABASE].trim().is_empty())
        {
            Databases
        } else {
            cmd
        };
        if cmd == Databases && !self.form.as_ref().is_some_and(Form::connection) {
            return Ok(());
        }
        if cmd == Details {
            if self.failure.is_some() {
                self.show_details = !self.show_details;
            }
            return Ok(());
        }
        if self.creating() && cmd == Save && self.form.as_ref().is_some_and(|f| !f.import) {
            return Err("Press Ctrl+T to test before saving.".into());
        }
        let moving_focus = self.form.is_some()
            && (matches!(cmd, Step(_)) || matches!(cmd, Field(i) if !Form::is_choice(i)));
        if self.failure.is_none() || !moving_focus {
            self.clear_feedback();
        }
        if (self.setup && matches!(cmd, Test | Save) || cmd == Databases)
            && let Some(f) = &mut self.form
            && let Some(&field) = f.order().iter().find(|&&i| {
                f.required(i)
                    && !(cmd == Databases && i == DATABASE)
                    && if i == PASSWORD {
                        f.secret.is_empty() && f.original.is_none()
                    } else {
                        f.fields[i].trim().is_empty()
                    }
            })
        {
            f.field = field;
            return Err(if self.setup {
                "Fill in the highlighted field. * marks required fields.".into()
            } else {
                "Fill in the highlighted field to list databases.".into()
            });
        }
        let current = self.profiles.get(self.selected);
        match cmd {
            InspectPin => {}
            Step(d) => {
                if let Some(f) = &mut self.form {
                    f.step(d);
                } else if self.search.is_some() {
                    let hits = self.matches();
                    let pos = hits.iter().position(|&i| i == self.selected).unwrap_or(0);
                    self.selected = hits
                        .get(
                            pos.saturating_add_signed(d)
                                .min(hits.len().saturating_sub(1)),
                        )
                        .copied()
                        .unwrap_or(0);
                } else {
                    let count = if self.setup && self.profiles.is_empty() {
                        WELCOME.len()
                    } else {
                        self.profiles.len()
                    };
                    self.selected = self
                        .selected
                        .saturating_add_signed(d)
                        .min(count.saturating_sub(1));
                }
            }
            Search if self.setup && self.form.is_none() => self.search = Some(String::new()),
            Select(i) if self.form.is_none() && self.matches().contains(&i) => self.selected = i,
            Field(i) if let Some(f) = &mut self.form => f.select_field(i, 1),
            Cycle(i, delta) if let Some(f) = &mut self.form => f.select_field(i, delta),
            Add | Import if self.form.is_none() => self.form = Some(Form::new(None, cmd == Import)),
            Edit if self.form.is_none()
                && let Some(p) = current =>
            {
                self.form = Some(Form::new(Some(p.clone()), false))
            }
            Remove
                if self.form.is_none()
                    && let Some(p) = current =>
            {
                self.review = Some(Review::new(
                    Some(p.clone()),
                    None,
                    self.grants.as_ref(),
                    false,
                ))
            }
            Save if let Some(f) = &mut self.form => {
                if let Some(from) = &f.group_path {
                    let edit = GroupEdit {
                        from: from.clone(),
                        to: f.fields[GROUP].clone(),
                        color: match f.fields[COLOR].as_str() {
                            "" | "default" => None,
                            _ => Some(f.fields[COLOR].clone().try_into()?),
                        },
                    };
                    let count = edit.validate(&self.profiles, &self.colors)?;
                    let color = edit
                        .color
                        .map(String::from)
                        .unwrap_or_else(|| "Inherit".into());
                    let text = format!(
                        "New path   {}\nColor      {color}\nProfiles   {count} (including subgroups)\n\nKeep logins, databases and open tabs.",
                        edit.to
                    );
                    self.review = Some(Review {
                        expanded: false,
                        body: ReviewBody::new(from, &text),
                        old: None,
                        next: None,
                        group: Some(edit),
                    });
                } else if f.import {
                    return self.parse_import();
                } else {
                    let next = f.profile()?;
                    if self
                        .profiles
                        .iter()
                        .any(|p| p.name == next.name && Some(p) != f.original.as_ref())
                    {
                        return Err("Profile name already in use.".into());
                    }
                    self.review = Some(Review::new(
                        f.original.clone(),
                        Some(next),
                        self.grants.as_ref(),
                        false,
                    ));
                }
            }
            Test if self.form.as_ref().is_some_and(|f| f.group_path.is_some()) => {}
            Diagnose if self.form.is_some() => {}
            Test | Diagnose | Databases => {
                let (p, secret) = if let Some(f) = &self.form {
                    if f.import {
                        return Err("Parse the connection string first.".into());
                    }
                    let profile = if cmd == Databases && f.fields[DATABASE].trim().is_empty() {
                        // Check the saved credential binding before switching to master.
                        f.profile_for(f.original.as_ref().map_or("master", |p| &p.database))?
                    } else {
                        f.profile()?
                    };
                    if self.setup
                        && self
                            .profiles
                            .iter()
                            .any(|p| p.name == profile.name && Some(p) != f.original.as_ref())
                    {
                        return Err("Profile name already in use.".into());
                    }
                    (profile, f.secret.clone())
                } else if let Some(p) = current {
                    (p.clone(), Secret::default())
                } else {
                    return Ok(());
                };
                if cmd == Diagnose {
                    if !p.kerberos && p.entra.is_none() {
                        return Ok(());
                    }
                    self.diagnostics = radverk::diagnostics::Diagnostics::new(true);
                }
                if p.session_password()
                    && secret.is_empty()
                    && !radverk::storage::session::contains(&p.account())
                {
                    let form = self.form.get_or_insert_with(|| Form::new(Some(p), false));
                    form.field = PASSWORD;
                    self.message = "Enter the password and press Ctrl+T to test.";
                    return Ok(());
                }
                if cmd == Databases {
                    let prefer_recent = self
                        .form
                        .as_ref()
                        .and_then(|f| {
                            f.original
                                .as_ref()
                                .map(|old| old.id == p.id && old.database == f.fields[DATABASE])
                        })
                        .unwrap_or(false);
                    self.message = "Signing in to master to list databases…";
                    let flow = p.entra.as_ref().map(|_| SignIn::default());
                    self.sign_in = flow.clone();
                    let stop = flow
                        .as_ref()
                        .map(|flow| flow.stop.clone())
                        .unwrap_or_default();
                    let credentials =
                        Arc::new(AtomicBool::new(p.needs_keyring() && secret.is_empty()));
                    self.listing = Some(Progress {
                        started: Instant::now(),
                        stop: stop.clone(),
                        credentials: credentials.clone(),
                    });
                    self.job = Some(start_test(move || {
                        if let Some(flow) = flow {
                            flow.authenticate(&p, |_| {})?;
                        }
                        let cfg = if secret.is_empty() {
                            db::LoginWait::default().resolve(&p, db::login, &stop)?
                        } else {
                            db::config(&p, &secret)?
                        };
                        credentials.store(false, Ordering::Relaxed);
                        Ok(
                            match db::connection_test::databases_until(
                                cfg,
                                stop,
                                p.editor.connect_timeout(),
                            ) {
                                Ok(names) => {
                                    let recent = if prefer_recent {
                                        crate::restore::Workspace::last_database(&p.id)
                                    } else {
                                        None
                                    };
                                    Update::Databases(names, recent)
                                }
                                Err(e) if p.uses_password() && db::password::required(e.reason) => {
                                    Update::PasswordRequired(Box::new(p), e.reason.message())
                                }
                                Err(mut e) => {
                                    if !p.uses_password() && e.field == Some(TestField::Password) {
                                        e.reason = "Login rejected. Check your account and access to master, or enter a database name directly.".into();
                                    }
                                    Update::TestFailed(e)
                                }
                            },
                        )
                    }));
                    return Ok(());
                }
                let progress = Progress {
                    started: Instant::now(),
                    stop: CancellationToken::new(),
                    credentials: Default::default(),
                };
                let stop = progress.stop.clone();
                let credentials = progress.credentials.clone();
                credentials.store(p.needs_keyring() && secret.is_empty(), Ordering::Relaxed);
                self.test = Some(progress);
                if p.kerberos {
                    let diag = self.diagnostics.clone();
                    self.message = "Checking Kerberos ticket and SQL Server login…";
                    self.job = Some(start_test(move || {
                        if let Some(failure) = pin_failure(&p) {
                            return Ok(failure);
                        }
                        db::read_cancellable(
                            &p,
                            |profile| db::profile_test_login(profile, &diag),
                            stop,
                            async |_| Ok(()),
                        )?;
                        Ok(Update::Connected(Box::new(p)))
                    }));
                    return Ok(());
                }
                if p.entra.is_some() {
                    self.message = "Checking Entra account and tenant…";
                    let flow = SignIn::with_diagnostics(self.diagnostics.clone());
                    self.sign_in = Some(flow.clone());
                    self.job = Some(start_test(move || {
                        if let Some(failure) = pin_failure(&p) {
                            return Ok(failure);
                        }
                        flow.authenticate(&p, |_| {})?;
                        db::read_cancellable(&p, db::login, flow.stop.clone(), async |_| Ok(()))?;
                        Ok(Update::Connected(Box::new(p)))
                    }));
                    return Ok(());
                }
                self.message = "Testing connection…";
                self.job = Some(start(move || {
                    if let Some(failure) = pin_failure(&p) {
                        return Ok(failure);
                    }
                    let cfg = if secret.is_empty() {
                        db::LoginWait::default().resolve(&p, db::login, &stop)?
                    } else {
                        db::config(&p, &secret)?
                    };
                    credentials.store(false, Ordering::Relaxed);
                    if stop.is_cancelled() {
                        return Err("Connection cancelled.".into());
                    }
                    Ok(
                        match db::connection_test::run_cancellable(
                            cfg,
                            &p.database,
                            stop,
                            p.editor.connect_timeout(),
                        ) {
                            Err(e) if db::password::required(e.reason) => {
                                Update::PasswordRequired(Box::new(p), e.reason.message())
                            }
                            Err(e) => Update::TestFailed(e),
                            Ok(()) => Update::Connected(Box::new(p)),
                        },
                    )
                }));
            }
            _ => {}
        }
        Ok(())
    }
}

impl App {
    pub fn start_setup(&mut self) {
        if self.live() {
            return;
        }
        if self.tabs.iter().any(|tab| tab.editor.dirty()) {
            self.notice = "Save or close edited SQL tabs first.".into();
        } else if self.busy() || self.agents.active() {
            self.notice = "Finish tasks and disconnect agents first.".into();
        } else {
            let mut panel = Panel::open();
            panel.setup = true;
            self.dialog = Some(Dialog::Profiles(Box::new(panel)));
        }
    }

    pub fn profile_action(&mut self, action: Action) {
        if let Some(Dialog::Profiles(panel)) = &self.dialog
            && !panel.busy()
            && panel.review.is_none()
            && panel.save_problem.is_none()
            && let Some(f) = &panel.form
            && f.connection()
            && (action == ProfileCommand(Command::InspectPin)
                || (matches!(
                    action,
                    ProfileCommand(Command::Test | Command::Save | Command::Databases)
                ) && !f.fields[PIN].is_empty()
                    && f.needs_inspection()))
        {
            self.inspect_pin();
            return;
        }
        let Some(Dialog::Profiles(panel)) = &mut self.dialog else {
            return;
        };
        if panel.overlay_action(action) {
            return;
        }
        if panel.job.is_some() {
            if panel.setup && panel.loaded && panel.form.is_none() && action == Dismiss {
                panel.job = None;
                panel.clear_feedback();
                return;
            }
            if let Identity(cmd) = action
                && let Some(flow) = &panel.sign_in
            {
                let challenge = flow.challenge();
                self.device_code_action(cmd, challenge);
                return;
            }
            if action == Dismiss
                && let Some(progress) = panel.test.take()
            {
                progress.stop.cancel();
                if let Some(flow) = panel.sign_in.take() {
                    flow.cancel();
                }
                // A native credential prompt may outlive us. Discard its receiver
                // so that no late reply can approve a retry or open a review.
                panel.job = None;
                panel.clear_feedback();
                panel.message = if panel.form.is_some() {
                    "Connection test cancelled. Ctrl+T to retry."
                } else {
                    "Connection test cancelled. Press t to retry."
                };
            } else if action == Dismiss
                && let Some(progress) = &panel.listing
            {
                progress.stop.cancel();
                panel.message = "Cancelling database lookup…";
            } else if action == Dismiss
                && let Some(flow) = &panel.sign_in
            {
                flow.cancel();
                panel.message = "Cancelling sign-in…";
            }
            return;
        }
        if let Some(problem) = &panel.save_problem {
            match action {
                Dismiss => {
                    panel.saving = None;
                    panel.save_problem = None;
                    panel.clear_feedback();
                }
                ProfileCommand(Command::RetrySave) if problem.retry => {
                    let old = panel.form.as_ref().and_then(|f| f.original.clone());
                    panel.review = Some(Review::new(
                        old,
                        panel.saving.take(),
                        panel.grants.as_ref(),
                        false,
                    ));
                    panel.save_problem = None;
                    // Reuse the approved snapshot, including the certificate fingerprint.
                    self.profile_action(Confirm);
                }
                ProfileCommand(Command::SessionOnly) if problem.session => {
                    let f = panel.form.as_mut().unwrap();
                    f.fields[STORAGE] = SESSION.into();
                    #[cfg(target_os = "linux")]
                    {
                        panel.saving.as_mut().unwrap().secret_service = false;
                    }
                    let next = panel.saving.take().unwrap();
                    panel.review = Some(Review::new(
                        f.original.clone(),
                        Some(next),
                        panel.grants.as_ref(),
                        false,
                    ));
                    panel.save_problem = None;
                }
                _ => {}
            }
            return;
        }
        if panel.review.is_some() {
            match action {
                Dismiss => panel.review = None,
                ProfileCommand(Command::ReviewSettings) => {
                    let review = panel.review.as_mut().unwrap();
                    if review.group.is_none() {
                        *review = Review::new(
                            review.old.take(),
                            review.next.take(),
                            panel.grants.as_ref(),
                            !review.expanded,
                        );
                    }
                }
                Confirm => {
                    let review = panel.review.take().unwrap();
                    if let Some(edit) = review.group {
                        let profiles = panel.profiles.clone();
                        let colors = panel.colors.clone();
                        panel.message = "Updating group…";
                        panel.job = Some(start(move || change_group(edit, profiles, colors)));
                        return;
                    }
                    if let Some(old) = &review.old
                        && review.next.as_ref().is_none_or(|p| p.id != old.id)
                        && self.tabs.iter().any(|t| {
                            self.sources
                                .get(t.target)
                                .is_some_and(|s| s.profile.id == old.id)
                                && (t.query.transaction
                                    || t.query.run.is_some()
                                    || t.cell.pending.is_some()
                                    || t.read.is_some())
                        })
                    {
                        panel.fail("Finish requests and open transactions for this profile first.");
                        return;
                    }
                    let secret = panel
                        .form
                        .as_ref()
                        .filter(|f| !f.secret.is_empty())
                        .map(|f| f.secret.clone());
                    panel.saving = review.next.clone();
                    panel.message = "Updating profile…";
                    let open = panel.creating();
                    panel.job = Some(start(move || change(review.old, review.next, secret, open)));
                }
                _ => {}
            }
            return;
        }
        match action {
            Quit if panel.setup && panel.form.is_none() => {
                self.dialog = None;
                self.act(Quit);
            }
            Dismiss if panel.picker.is_some() => {
                panel.picker = None;
                panel.form.as_mut().unwrap().field = DATABASE;
            }
            Dismiss if panel.form.is_none() && panel.search.is_some() => panel.search = None,
            ProfileCommand(Command::Guide | Command::LocalServer)
                if panel.setup && panel.form.is_none() =>
            {
                self.dialog = None;
                self.act(if action == ProfileCommand(Command::Guide) {
                    Help
                } else {
                    Docker
                });
            }
            ProfileCommand(Command::Menu(i)) => {
                if panel.setup && panel.form.is_none() && panel.matches().contains(&i) {
                    panel.selected = i;
                    panel.overlay = Some(saved::Overlay::Menu(0));
                }
            }
            ProfileCommand(
                Command::Star
                | Command::Open
                | Command::Recover
                | Command::NewQuery
                | Command::Browse
                | Command::Tabs
                | Command::Edit
                | Command::Test,
            ) if panel.setup
                && panel.form.is_none()
                && !panel.matches().contains(&panel.selected) => {}
            ProfileCommand(Command::Tabs) if panel.setup && panel.form.is_none() => panel.preview(),
            ProfileCommand(cmd @ (Command::Test | Command::Edit))
                if panel.setup && panel.form.is_none() =>
            {
                let profile = panel.profiles[panel.selected].clone();
                panel.clear_feedback();
                panel.message = "Checking saved profile… Esc to cancel";
                panel.job = Some(start(move || {
                    let saved = Profiles::load()?;
                    if !saved.profiles.contains(&profile) {
                        return Err(CHANGED);
                    }
                    let grants =
                        radverk::agent::policy::visible(&saved.profiles)
                            .ok()
                            .map(|rows| {
                                rows.into_iter()
                                    .map(|(p, a)| (p.id.clone(), a.label()))
                                    .collect()
                            });
                    Ok(Update::SavedForm(cmd, grants))
                }));
            }
            Dismiss if panel.show_details => panel.show_details = false,
            Dismiss if panel.edit_group.is_some() => self.dialog = None,
            Dismiss if panel.form.is_some() => {
                panel.form = panel.previous.take();
                panel.clear_feedback();
            }
            Dismiss => self.dialog = None,
            ProfileCommand(Command::Star) if panel.setup && panel.form.is_none() => {
                if let Some(profile) = panel.profiles.get(panel.selected) {
                    let id = profile.id.clone();
                    self.star_profile(id);
                }
            }
            ProfileCommand(
                cmd @ (Command::Open | Command::Recover | Command::NewQuery | Command::Browse),
            ) if panel.setup
                && panel.loaded
                && panel.form.is_none()
                && self.connections.saving_stars.is_none() =>
            {
                if let Some(profile) = panel.profiles.get(panel.selected) {
                    use crate::cli::OpenMode;
                    let mode = match cmd {
                        Command::Recover => OpenMode::Recover,
                        Command::NewQuery => OpenMode::NewQuery,
                        Command::Browse => OpenMode::Browse,
                        _ => OpenMode::Restore,
                    };
                    self.next_launch = Some(NextLaunch::Saved(Box::new(profile.clone()), mode));
                    self.dialog = None;
                    self.quit = true;
                }
            }
            ProfileCommand(cmd) if panel.loaded => {
                if let Err(e) = panel.command(cmd) {
                    if let Some(f) = &mut panel.form
                        && f.connection()
                        && (f.editor_settings().is_err()
                            || f.fields[TRUST] == "true"
                            || [PIN, GROUP, COLOR].iter().any(|&i| !f.fields[i].is_empty()))
                    {
                        f.advanced = true;
                        f.limits = f.editor_settings().is_err();
                        if f.limits {
                            f.field = [CONNECT, QUERY]
                                .into_iter()
                                .find(|&i| {
                                    !f.fields[i].is_empty()
                                        && f.fields[i].parse::<std::num::NonZeroU16>().is_err()
                                })
                                .unwrap_or(CONNECT);
                        } else if !f.order().contains(&f.field) {
                            f.field = AUTH;
                        }
                        f.hide_group = false;
                        f.hide_tls = false;
                    }
                    panel.fail(e.message());
                }
            }
            _ => {}
        }
    }

    pub fn poll_profiles(&mut self) {
        let Some(Dialog::Profiles(panel)) = &mut self.dialog else {
            return;
        };
        let Some(result) = poll(&mut panel.job) else {
            return;
        };
        panel.test = None;
        if panel.listing.take().is_some_and(|p| p.cancelled()) {
            panel.sign_in = None;
            panel.clear_feedback();
            panel.message = "Database lookup cancelled.";
            return;
        }
        if let Some(flow) = panel.sign_in.take()
            && flow.stop.is_cancelled()
        {
            panel.diagnostics = Default::default();
            panel.fail("Entra sign-in cancelled.");
            return;
        }
        match result {
            Ok(Update::Tabs(rows)) => panel.show_tabs(rows),
            Ok(Update::SavedForm(cmd, grants)) => {
                panel.clear_feedback();
                panel.grants = grants;
                panel.form = Some(Form::new(
                    Some(panel.profiles[panel.selected].clone()),
                    false,
                ));
                if cmd == Command::Test {
                    self.profile_action(ProfileCommand(cmd));
                }
            }
            Ok(Update::SaveFailed(error)) => {
                panel.clear_feedback();
                let editing = panel.form.as_ref().is_some_and(|f| f.original.is_some());
                let persistent = panel
                    .saving
                    .as_ref()
                    .is_some_and(Profile::uses_secret_service);
                panel.save_problem = Some(SaveProblem::failed(error, editing, persistent));
            }
            Err(reason) if panel.saving.is_some() => {
                panel.clear_feedback();
                panel.save_problem = Some(SaveProblem::unavailable(reason));
            }
            Ok(Update::Databases(names, recent)) => {
                panel.clear_feedback();
                let f = panel.form.as_ref().unwrap();
                let mut picker = DatabasePicker::new(names, &f.fields[DATABASE]);
                if let Some(recent) = recent
                    && let Some(index) = picker.hits.iter().position(|&i| picker.names[i] == recent)
                {
                    picker.selected = index;
                }
                panel.picker = Some(picker);
            }
            Ok(Update::TestFailed(failure)) => {
                panel.fail(failure.reason.message());
                let tls = failure.field == Some(TestField::Certificate) || failure.stage == "TLS";
                if tls
                    && panel.form.is_none()
                    && let Some(p) = panel.profiles.get(panel.selected)
                {
                    panel.form = Some(Form::new(Some(p.clone()), false));
                }
                if let Some(f) = &mut panel.form {
                    f.field = match failure.field {
                        Some(TestField::Server) => HOST,
                        Some(TestField::Port) if f.fields[HOST].contains('\\') => HOST,
                        Some(TestField::Port) => PORT,
                        _ if tls => {
                            f.advanced = true;
                            f.hide_tls = false;
                            f.limits = false;
                            PIN
                        }
                        Some(TestField::Password) if f.kerberos() || f.entra() => AUTH,
                        Some(TestField::Password) => PASSWORD,
                        Some(TestField::Database) => DATABASE,
                        _ => f.field,
                    };
                }
                // Saved Kerberos and Entra profiles have their own diagnostic view.
                if panel.form.is_some()
                    || panel
                        .profiles
                        .get(panel.selected)
                        .is_some_and(Profile::uses_password)
                {
                    panel.failure = Some(failure);
                }
            }
            Err(e) => panel.fail(e.message()),
            Ok(Update::PasswordRequired(profile, reason)) => {
                panel.fail(reason);
                let Some(Dialog::Profiles(parent)) = self.dialog.take() else {
                    unreachable!()
                };
                self.dialog = Some(Dialog::ChangePassword(Box::new(
                    crate::change_password::Change::new(*profile, reason, Some(parent)),
                )));
            }
            Ok(Update::Connected(profile)) if panel.creating() => {
                panel.clear_feedback();
                panel.review = Some(Review::new(
                    None,
                    Some(*profile),
                    panel.grants.as_ref(),
                    false,
                ));
            }
            Ok(Update::Connected(_)) => {
                panel.error = false;
                panel.message = "Connected. Login and database verified.";
            }
            Ok(Update::Group(edit, colors)) => {
                self.connections.colors = colors;
                self.connections.collapsed = self
                    .connections
                    .collapsed
                    .iter()
                    .map(|p| edit.renamed(p))
                    .collect();
                for s in &mut self.sources {
                    s.profile.group = edit.renamed(&s.profile.group);
                }
                for parent in connections::paths(&edit.to).rev().skip(1) {
                    self.connections.collapsed.remove(parent);
                }
                self.connections.group = Some(edit.to);
                self.dialog = None;
                self.notice = "Group saved.".into();
            }
            Ok(Update::Loaded(settings, grants)) => {
                panel.grants = grants;
                panel.profiles = settings.profiles;
                panel.colors = settings.group_colors;
                if let Some(path) = &panel.edit_group {
                    let matches = |p: &Profile| connections::under(&p.group, path);
                    if !panel.profiles.iter().any(matches)
                        || self
                            .sources
                            .iter()
                            .filter(|s| !s.retired && matches(&s.profile))
                            .any(|s| {
                                !panel
                                    .profiles
                                    .iter()
                                    .any(|p| p.id == s.profile.id && p.group == s.profile.group)
                            })
                    {
                        panel.fail(
                            "Group changed elsewhere. Restart Radverk to reload connections.",
                        );
                        return;
                    }
                    let mut form = Form::new(None, false);
                    form.field = GROUP;
                    form.fields[GROUP] = path.clone();
                    form.fields[COLOR] = panel
                        .colors
                        .get(path)
                        .copied()
                        .map(String::from)
                        .unwrap_or_default();
                    form.group_path = Some(path.clone());
                    panel.form = Some(form);
                }
                panel.loaded = true;
                panel.sort(self.sources.get(self.target).map(|s| s.profile.id.as_str()));
                panel.message = "";
                if let Some((expected, cmd)) = panel.requested.take() {
                    let Some(saved) = panel.profiles.get(panel.selected) else {
                        return panel.fail(CHANGED.message());
                    };
                    let mut original = expected.clone();
                    original.database.clone_from(&saved.database);
                    if *saved != original {
                        return panel.fail(CHANGED.message());
                    }
                    // A database node can override the saved profile's default database.
                    if cmd == Command::InspectPin {
                        panel.form = Some(Form::new(Some(saved.clone()), false));
                    }
                    if cmd == Command::Test && expected.database != saved.database {
                        panel.form = Some(Form::new(Some(expected), false));
                    }
                    self.profile_action(ProfileCommand(cmd));
                }
            }
            Ok(Update::Launch(launch)) => {
                self.next_launch = Some(NextLaunch::Verified(launch));
                self.dialog = None;
                self.quit = true;
            }
            Ok(Update::Changed(change)) => {
                panel.saving = None;
                let Change { old, next, warning } = *change;
                panel.message = if next.is_some() {
                    "Profile saved."
                } else {
                    "Profile removed."
                };
                panel.save_problem = warning.map(SaveProblem::saved);
                panel.error = false;
                panel.form = None;
                if let Some(p) = &old {
                    panel.profiles.retain(|q| q.id != p.id);
                }
                if let Some(p) = &next {
                    panel.profiles.push(p.clone());
                }
                panel.search = None;
                panel.sort(next.as_ref().map(|p| p.id.as_str()));
                self.connections.colors.clone_from(&panel.colors);
                self.update_sources(old.as_ref(), next.as_ref());
            }
        }
    }

    // Preserve source indices used by tabs, history and queued work. An old
    // credential must never be silently replaced under an open SQL editor.
    pub fn update_sources(&mut self, old: Option<&Profile>, next: Option<&Profile>) {
        if !self.live() {
            return;
        }
        if let Some(old) = old {
            if let Some(p) = next {
                self.connections.reveal(&p.group);
            }
            self.connections
                .reveal(&self.sources[self.target].profile.group);
            for (i, s) in self
                .sources
                .iter_mut()
                .enumerate()
                .filter(|(_, s)| s.profile.id == old.id)
            {
                if let Some(p) = next
                    && p.id == old.id
                {
                    s.profile.name.clone_from(&p.name);
                    s.profile.group.clone_from(&p.group);
                    s.profile.color = p.color;
                    continue;
                }
                s.retired = true;
                s.job = None;
                s.install(Default::default());
                s.login = |_| Err("Profile changed. Open a new tab.".into());
                s.status = "Profile changed. Choose another profile.";
                for t in self.tabs.iter_mut().filter(|t| t.target == i) {
                    t.query.session = None;
                    t.query.lost = true;
                    t.cell = Default::default();
                    t.preview = false;
                    t.sync_catalog(s);
                    t.status = Status::ProfileChanged;
                }
            }
        }
        if let Some(p) = next
            && old.is_none_or(|o| o.id != p.id)
        {
            self.sources.push(Source::new(p.clone()));
            self.select_target(self.sources.len() - 1);
        } else if self.sources[self.target].retired {
            self.databases = None;
            self.expanded = None;
            self.table = 0;
            if let Some(i) = self.sources.iter().position(|s| !s.retired) {
                self.select_target(i);
            }
        }
    }
}

#[cfg(test)]
mod properties;

#[cfg(test)]
mod setup_tests {
    use super::*;
    use crate::tests::{key, paint, settle};
    use crossterm::event::Event;

    #[test]
    fn profile_selector_preserves_the_saved_environment_and_cycles_through_all_choices() {
        let original = crate::tests::query_fixture("PROD")
            .sources
            .remove(0)
            .profile;
        let mut form = Form::new(Some(original), false);
        assert_eq!(form.environment, Environment::Prod);
        form.field = ENV;
        form.secret = Secret::new("fixture".into());
        for env in Environment::ALL {
            form.cycle(1);
            assert_eq!(form.profile().unwrap().environment, env);
        }
    }

    #[test]
    fn reopening_a_ticket_or_entra_profile_never_enables_password_storage() {
        for kerberos in [true, false] {
            let mut profile = crate::tests::query_fixture("DEV").sources.remove(0).profile;
            profile.host = "sql.example.test".into();
            profile.kerberos = kerberos;
            if kerberos {
                profile.user.clear();
            } else {
                profile.user = "user@example.test".into();
                profile.entra = Some(Entra {
                    tenant: Uuid::new_v4().to_string(),
                    method: Method::AzureCli,
                    client_id: None,
                });
            }
            profile.validate().unwrap();
            let form = Form::new(Some(profile.clone()), false);
            assert!(!form.order().contains(&STORAGE));
            assert!(form.profile().unwrap() == profile);
        }
    }

    #[test]
    fn denied_database_list_keeps_manual_input_available_without_testing() {
        let mut panel = Panel::welcome(Profiles::default());
        panel.command(Command::Import).unwrap();
        panel.paste(Secret::new(
            "Server=localhost;Database=Lab;UID=fixture;Pwd=placeholder".into(),
        ));
        panel.listing = Some(Progress {
            started: Instant::now(),
            stop: CancellationToken::new(),
            credentials: Default::default(),
        });
        panel.job = Some(start(|| {
            Ok(Update::TestFailed(Failure {
                reason: "Cannot list databases. Enter the database name directly.".into(),
                field: Some(TestField::Database),
                stage: "Databases",
                code: "List unavailable".into(),
            }))
        }));
        let mut app = App::new();
        app.dialog = Some(Dialog::Profiles(Box::new(panel)));
        settle(&mut app);
        assert!(paint(&mut app, 80, 24).contains("Cannot list databases"));
        app.input(Event::Key(KeyEvent::new(Char('u'), Mods::CONTROL)));
        app.input(Event::Paste("Manual".into()));
        let Some(Dialog::Profiles(panel)) = &app.dialog else {
            panic!()
        };
        assert_eq!(panel.form.as_ref().unwrap().fields[DATABASE], "Manual");
        assert!(!panel.busy() && panel.review.is_none() && panel.picker.is_none());
    }

    #[test]
    fn setup_validation_does_not_count_as_a_connection_attempt() {
        let mut app = App::new();
        app.dialog = Some(Dialog::Profiles(Box::new(Panel::welcome(
            Profiles::default(),
        ))));
        key(&mut app, Enter);
        for (shortcut, message) in [
            ('s', "test before saving"),
            ('t', "Fill in the highlighted field"),
        ] {
            app.input(Event::Key(KeyEvent::new(Char(shortcut), Mods::CONTROL)));
            let screen = paint(&mut app, 80, 24);
            assert!(screen.contains(message) && screen.contains("Test connection"));
            assert!(!screen.contains("Retry connection") && !app.busy());
        }
    }

    #[test]
    fn remote_dev_form_shows_the_risk_and_rechecks_when_environment_changes() {
        let mut app = App::new();
        let mut panel = Panel::welcome(Profiles::default());
        panel.command(Command::Add).unwrap();
        let f = panel.form.as_mut().unwrap();
        f.fields[NAME] = "lab".into();
        f.fields[HOST] = "sql.example.test".into();
        f.fields[DATABASE] = "Sample".into();
        f.fields[USER] = "reader".into();
        f.secret = Secret::new("hidden107".into());
        f.advanced = true;
        f.field = TRUST;
        f.cycle(1);
        assert!(f.profile().unwrap().trust_server_certificate);
        app.dialog = Some(Dialog::Profiles(Box::new(panel)));
        let screen = paint(&mut app, 80, 24);
        assert!(screen.contains("Skip verification · Server identity unchecked"));
        assert!(!screen.contains("loopback") && !screen.contains("hidden107"));
        app.act(ProfileCommand(Command::Field(ENV)));
        app.input(Event::Key(KeyEvent::new(Char('t'), Mods::CONTROL)));
        let screen = paint(&mut app, 80, 24);
        assert!(
            screen.contains("Enable certificate verification")
                && screen.contains("Test connection")
        );
        assert!(!app.busy());
    }

    #[test]
    fn cancelled_test_discards_late_success_and_retry_keeps_the_draft() {
        let mut app = App::new();
        let mut panel = Panel::welcome(Profiles::default());
        panel.command(Command::Import).unwrap();
        panel.paste(Secret::new(
            "Server=localhost;Database=Lab;UID=fixture;Pwd=placeholder".into(),
        ));
        let mut profile = panel.form.as_ref().unwrap().profile().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let stop = CancellationToken::new();
        panel.test = Some(Progress {
            started: Instant::now() - std::time::Duration::from_secs(3),
            stop: stop.clone(),
            credentials: Arc::new(AtomicBool::new(true)),
        });
        panel.job = Some(rx);
        app.dialog = Some(Dialog::Profiles(Box::new(panel)));
        let screen = paint(&mut app, 80, 24);
        assert!(screen.contains("Waiting for ") && screen.contains("3 / 60 s"));
        key(&mut app, Esc);
        assert!(stop.is_cancelled() && !app.busy());
        let Some(Dialog::Profiles(panel)) = &mut app.dialog else {
            panic!()
        };
        assert_eq!(panel.form.as_ref().unwrap().secret.as_str(), "placeholder");
        assert!(panel.review.is_none());
        let (retry, rx) = std::sync::mpsc::channel();
        panel.job = Some(rx);
        profile.name = "late".into();
        assert!(tx.send(Ok(Update::Connected(Box::new(profile)))).is_err());
        assert!(
            retry
                .send(Ok(Update::Connected(Box::new(
                    panel.form.as_ref().unwrap().profile().unwrap()
                ))))
                .is_ok()
        );
        settle(&mut app);
        let screen = paint(&mut app, 80, 24);
        assert!(
            screen.contains("localhost-Lab")
                && !screen.contains("late")
                && !screen.contains("placeholder")
        );
    }

    #[test]
    fn progress_expands_at_two_seconds_and_stops_on_cancel() {
        let started = Instant::now();
        let p = Progress {
            started,
            stop: CancellationToken::new(),
            credentials: Arc::new(AtomicBool::new(false)),
        };
        let threshold = started + std::time::Duration::from_secs(2);
        assert_eq!(
            p.expanded_stage(threshold - std::time::Duration::from_millis(1)),
            None
        );
        assert_eq!(
            p.expanded_stage(threshold),
            Some("Connecting to SQL Server")
        );
        p.credentials.store(true, Ordering::Relaxed);
        assert_eq!(p.expanded_stage(threshold), Some("Waiting for credentials"));
        p.stop.cancel();
        assert_eq!(p.expanded_stage(threshold), None);
    }

    #[test]
    fn setup_can_retry_a_timeout_regardless_of_its_wording() {
        let mut app = App::new();
        let mut panel = Panel::welcome(Profiles::default());
        panel.command(Command::Add).unwrap();
        panel.job = Some(start_test(|| {
            Err(radverk::storage::Error::Timeout("Test deadline exceeded."))
        }));
        app.dialog = Some(Dialog::Profiles(Box::new(panel)));
        settle(&mut app);
        let screen = paint(&mut app, 80, 24);
        assert!(screen.contains("Test deadline exceeded.") && screen.contains("Retry connection"));
    }

    #[test]
    fn certificate_failure_opens_one_draft_and_rotation_requires_a_separate_test() {
        let mut app = crate::tests::query_fixture("DEV");
        let mut a = app.sources[0].profile.clone();
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/server.pem");
        let pin = ServerCertificate::from_file(path).unwrap();
        let mut old = pin.clone();
        old.sha256 = "0".repeat(64);
        a.server_certificate = Some(old.clone());
        let mut b = a.clone();
        b.id = Uuid::new_v4().to_string();
        b.name = "Another".into();
        let panel = Panel {
            loaded: true,
            grants: Some(Grants::from([
                (a.id.clone(), "Read"),
                (b.id.clone(), "Metadata"),
            ])),
            profiles: vec![a.clone(), b.clone()],
            job: Some(start(move || Ok(pin_failure(&a).unwrap()))),
            ..Default::default()
        };
        app.dialog = Some(Dialog::Profiles(Box::new(panel)));
        settle(&mut app);
        let s = paint(&mut app, 80, 24);
        assert!(
            s.contains("Manage certificate") && s.contains("F2 Details"),
            "{s}"
        );
        crate::tests::click(&mut app, ProfileCommand(Command::InspectPin));
        settle(&mut app);
        let s = paint(&mut app, 80, 24);
        assert!(
            s.contains("1/2") && s.contains("Agent access Read") && s.contains("do not transfer"),
            "{s}"
        );
        key(&mut app, Right);
        assert!(paint(&mut app, 80, 24).contains("Another · Agent access Metadata"));
        app.input(Event::Paste(pin.sha256.clone()));
        key(&mut app, Enter);
        let s = paint(&mut app, 80, 24);
        assert!(
            s.contains("Ctrl+T Test") && !s.contains("Test failed"),
            "{s}"
        );
        let Some(Dialog::Profiles(p)) = &app.dialog else {
            panic!()
        };
        assert!(p.form.as_ref().unwrap().pin.as_ref() == Some(&pin));
        assert!(p.profiles[0].server_certificate.as_ref() == Some(&old) && p.profiles[1] == b);
        assert!(!p.busy() && p.review.is_none() && app.tab().query.session.is_none());
    }
    #[test]
    fn failed_login_keeps_details_while_navigating_until_the_input_changes() {
        use crate::tests::{click, ctrl};
        for (width, height) in [(80, 24), (120, 34)] {
            let mut app = App::new();
            let mut panel = Panel::welcome(Profiles::default());
            panel.command(Command::Add).unwrap();
            let f = panel.form.as_mut().unwrap();
            f.fields[USER] = "reader".into();
            f.secret = Secret::new("hidden263".into());
            panel.job = Some(start(|| {
                Ok(Update::TestFailed(Failure {
                    reason: "Login rejected.".into(),
                    field: Some(TestField::Password),
                    stage: "Login",
                    code: "18456".into(),
                }))
            }));
            app.dialog = Some(Dialog::Profiles(Box::new(panel)));
            settle(&mut app);
            let screen = paint(&mut app, width, height);
            assert!(screen.contains("Test failed · Stage  Login  "));
            assert!(screen.contains("› Password") && !screen.contains("hidden263"));
            key(&mut app, F(2));
            assert!(paint(&mut app, width, height).contains("Code  18456"));
            key(&mut app, Esc);
            key(&mut app, BackTab);
            let screen = paint(&mut app, width, height);
            assert!(screen.contains("› SQL user") && screen.contains("F2 Details"));
            click(&mut app, ProfileCommand(Command::Field(PASSWORD)));
            let screen = paint(&mut app, width, height);
            assert!(
                screen.contains("› Password") && screen.contains("Test failed · Stage  Login  ")
            );
            click(&mut app, ProfileCommand(Command::Details));
            key(&mut app, Tab);
            let screen = paint(&mut app, width, height);
            assert!(screen.contains("Code  18456") && screen.contains("F2 Hide"));
            key(&mut app, BackTab);
            ctrl(&mut app, 'u');
            let screen = paint(&mut app, width, height);
            assert!(screen.contains("Test connection") && !screen.contains("18456"));
            assert!(!screen.contains("F2 Details") && !screen.contains("Login rejected"));
        }
    }

    #[test]
    fn failed_test_keeps_draft_and_only_a_painted_success_can_be_approved() {
        let mut app = App::new();
        let mut panel = Panel::welcome(Profiles::default());
        panel.command(Command::Add).unwrap();
        let f = panel.form.as_mut().unwrap();
        f.fields[NAME] = "lab".into();
        f.fields[HOST] = "sql.example.test".into();
        f.fields[DATABASE] = "Wrong".into();
        f.fields[USER] = "reader".into();
        f.secret = Secret::new("hidden96".into());
        f.field = PASSWORD;
        panel.job = Some(start(|| {
            Ok(Update::TestFailed(Failure {
                reason: radverk::storage::Error::DatabaseUnavailable,
                field: Some(TestField::Database),
                stage: "Database",
                code: "4060, 18456".into(),
            }))
        }));
        app.dialog = Some(Dialog::Profiles(Box::new(panel)));
        settle(&mut app);
        let screen = paint(&mut app, 80, 24);
        assert!(screen.contains("Cannot open database") && screen.contains("Retry connection"));
        assert!(screen.contains("Test failed · Stage  Database  "));
        assert!(screen.contains("› Database") && screen.contains("F2 Details"));
        assert!(!screen.contains("hidden96") && !screen.contains("4060"));
        key(&mut app, F(2));
        let details = paint(&mut app, 80, 24);
        assert!(details.contains("4060, 18456") && details.contains("Retry connection"));
        assert!(!details.contains("hidden96") && !app.busy());
        key(&mut app, Esc);
        assert!(paint(&mut app, 80, 24).contains("F2 Details"));
        app.input(Event::Key(KeyEvent::new(Char('u'), Mods::CONTROL)));
        app.input(Event::Paste("Sample".into()));
        let Some(Dialog::Profiles(panel)) = &mut app.dialog else {
            panic!()
        };
        let f = panel.form.as_ref().unwrap();
        assert_eq!(f.secret.as_str(), "hidden96");
        let p = f.profile().unwrap();
        panel.job = Some(start(move || Ok(Update::Connected(Box::new(p)))));
        settle(&mut app);
        key(&mut app, Char('y'));
        assert!(!app.busy());
        let review = paint(&mut app, 80, 24);
        assert!(
            review.contains("Save and open") && review.contains("sql.example.test:1433 / Sample")
        );
        assert!(!review.contains("hidden96"));
        key(&mut app, Esc);
        assert!(paint(&mut app, 80, 24).contains("Test connection"));
        assert!(!app.live() && app.next_launch.is_none());
    }
}

#[cfg(test)]
mod manual_frames;
