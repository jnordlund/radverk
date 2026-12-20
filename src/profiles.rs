//! Manage persisted profiles independently of the active editor and its session.
mod save;
pub use save::SaveProblem;

use crate::{
    app::{
        Action::{self, *},
        App, Dialog,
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
use uuid::Uuid;
use zeroize::Zeroize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Select(usize),
    Open,
    Step(isize),
    Add,
    Import,
    Edit,
    Test,
    Diagnose,
    Details,
    Advanced,
    Databases,
    ChooseDatabase(usize),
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
const KEYRING: &str = "Secret Service";
pub const LABELS: [&str; 15] = [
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
];
pub const AUTH: usize = 11;
pub const TENANT: usize = 12;
pub const PIN: usize = 13;
pub const CLIENT: usize = 14;
const KERBEROS: &str = "Kerberos";
const SQL: &str = "SQL password";
pub const PAGE: usize = 9;
const CHANGED: radverk::storage::Error = radverk::storage::Error::ProfilesChanged;

pub struct Form {
    pub original: Option<Profile>,
    pub fields: [String; LABELS.len()],
    pub environment: Environment,
    draft: String,
    pin: Option<ServerCertificate>,
    pub secret: Secret,
    pub field: usize,
    pub import: bool,
    pub advanced: bool,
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
                if p.uses_secret_service() {
                    KEYRING
                } else {
                    SESSION
                }
                .into(),
                if p.kerberos {
                    KERBEROS
                } else {
                    p.entra.as_ref().map_or(SQL, |a| a.method.label())
                }
                .into(),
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
            ];
        } else {
            fields[AUTH] = SQL.into();
            fields[TRUST] = "false".into();
            fields[STORAGE] = SESSION.into();
        }
        Self {
            environment: original
                .as_ref()
                .map_or(Environment::Dev, |p| p.environment),
            pin: original.as_ref().and_then(|p| p.server_certificate.clone()),
            advanced: original.as_ref().is_some_and(|p| {
                !p.group.is_empty()
                    || p.color.is_some()
                    || p.trust_server_certificate
                    || p.server_certificate.is_some()
            }),
            original,
            draft: Uuid::new_v4().to_string(),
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

    pub fn order(&self) -> &'static [usize] {
        if self.group_path.is_some() {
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
            } else if cfg!(target_os = "linux") {
                &[
                    NAME, ENV, HOST, PORT, DATABASE, USER, PASSWORD, STORAGE, AUTH,
                ]
            } else {
                &[NAME, ENV, HOST, PORT, DATABASE, USER, PASSWORD, AUTH]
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
        } else if cfg!(target_os = "linux") {
            &[
                NAME, ENV, HOST, PORT, DATABASE, USER, PASSWORD, STORAGE, GROUP, COLOR, TRUST, PIN,
                AUTH,
            ]
        } else {
            &[
                NAME, ENV, HOST, PORT, DATABASE, USER, PASSWORD, GROUP, COLOR, TRUST, PIN, AUTH,
            ]
        }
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
        if self.field == AUTH {
            self.secret.zeroize();
            self.fields[TRUST] = "false".into();
            self.fields[STORAGE] = SESSION.into();
        }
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
            TRUST => &["false", "true"],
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
        *field = choices[next(i, choices.len())].into();
    }

    fn input(&mut self) -> Option<&mut String> {
        match self.field {
            PASSWORD => Some(&mut self.secret),
            AUTH | ENV | TRUST | STORAGE => None,
            i => Some(&mut self.fields[i]),
        }
    }

    fn unpack(&mut self) -> Result<()> {
        let f = &self.fields;
        let (profile, password) = Profile::import(
            f[NAME].clone(),
            self.environment,
            f[GROUP].clone(),
            &self.secret,
        )?;
        *self = Self::new(Some(profile), false);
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
            #[cfg(target_os = "linux")]
            secret_service: self.persistent(),
            trust_server_certificate: f[TRUST] == "true",
            server_certificate: if f[PIN].is_empty() {
                None
            } else if let Some(pin) = self.pin.as_ref().filter(|pin| pin.path == f[PIN]) {
                Some(pin.clone())
            } else {
                Some(ServerCertificate::from_file(&f[PIN])?)
            },
        };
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

pub struct Review {
    pub body: ReviewBody,
    old: Option<Profile>,
    pub next: Option<Profile>,
    pub group: Option<GroupEdit>,
}
impl Review {
    fn new(old: Option<Profile>, next: Option<Profile>) -> Self {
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
        if let Some(pin) = &p.server_certificate {
            text.push_str(&format!(
                "Pinned certificate   {}\nSHA-256   {}\n\n",
                pin.path, pin.sha256
            ));
        }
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
            (_, None) if cfg!(target_os = "linux") => {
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
            (Some(_), Some(_)) if cfg!(target_os = "linux") => {
                "Replace the session password and create a new workspace."
            }
            (Some(_), Some(_)) => "Replace the password and create a new workspace.",
            _ if p.uses_secret_service() => {
                "Save the password in Secret Service for future sessions."
            }
            _ if cfg!(target_os = "linux") => {
                "Save settings. Keep the password in memory until exit."
            }
            _ => "Store the password in macOS Keychain.",
        });
        if old
            .as_ref()
            .is_some_and(|o| next.as_ref().is_none_or(|n| n.id != o.id))
        {
            text.push_str("\nOld tabs keep their text and results but will disconnect.");
        }
        Self {
            body: ReviewBody::new(&target, &text),
            group: None,
            old,
            next,
        }
    }
}

enum Update {
    Loaded(Profiles),
    Group(GroupEdit, GroupColors),
    Databases(Vec<String>),
    Connected(Box<Profile>),
    TestFailed(Failure),
    PasswordRequired(Box<Profile>, &'static str),
    SaveFailed(SaveError),
    Changed(Box<Change>),
    Launch(crate::cli::Launch),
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
    pub names: Vec<String>,
    pub filter: String,
    pub hits: Vec<usize>,
    pub selected: usize,
}

impl DatabasePicker {
    pub(crate) fn new(names: Vec<String>, current: &str) -> Self {
        Self {
            hits: (0..names.len()).collect(),
            selected: names.iter().position(|name| name == current).unwrap_or(0),
            filter: String::new(),
            names,
        }
    }

    fn filter(&mut self) {
        let term = self.filter.to_lowercase();
        self.hits = self
            .names
            .iter()
            .enumerate()
            .filter_map(|(i, name)| name.to_lowercase().contains(&term).then_some(i))
            .collect();
        self.selected = 0;
    }

    fn key(&mut self, k: KeyEvent) -> Option<Command> {
        match k.code {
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

#[derive(Default)]
pub struct Panel {
    pub setup: bool,
    pub colors: GroupColors,
    pub edit_group: Option<String>,
    pub profiles: Vec<Profile>,
    pub selected: usize,
    pub form: Option<Form>,
    pub picker: Option<DatabasePicker>,
    pub save_problem: Option<SaveProblem>,
    saving: Option<Profile>,
    pub listing: Option<tokio_util::sync::CancellationToken>,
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
        panel.sort(None);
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
            job: Some(start(|| Profiles::load().map(Update::Loaded))),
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
        self.profiles
            .sort_by(|a, b| (&a.group, &a.name).cmp(&(&b.group, &b.name)));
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
    pub fn paste(&mut self, text: Secret) {
        if self.busy() || self.review.is_some() || self.save_problem.is_some() {
            return;
        }
        if let Some(picker) = &mut self.picker {
            if !text.contains('=') && !text.chars().any(char::is_control) {
                picker.filter.push_str(&text);
                picker.filter();
            }
            return;
        }
        let Some(form) = &mut self.form else { return };
        if text.chars().any(char::is_control) {
            self.fail("Paste one line without control characters.");
            return;
        }
        if form.field != PASSWORD && text.contains('=') {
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
        if self.job.is_some() {
            if k.code == Esc && (self.sign_in.is_some() || self.listing.is_some()) {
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
        if self.failure.is_some() && k.code == F(2) {
            return Some(ProfileCommand(C::Details));
        }
        if k.code == Esc {
            return Some(Dismiss);
        }
        if let Some(picker) = &mut self.picker {
            return picker.key(k).map(ProfileCommand);
        }
        if let Some(review) = &self.review {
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
                Enter if self.profiles.is_empty() => Some(WELCOME[self.selected].2),
                Enter => Some(ProfileCommand(C::Open)),
                Char('a') if !self.profiles.is_empty() => Some(ProfileCommand(C::Add)),
                Char('c') => Some(ProfileCommand(C::Add)),
                Char('i') => Some(ProfileCommand(C::Import)),
                Char('d') => Some(Dismiss),
                Char('q') => Some(Quit),
                _ => navigation(k.code).map(ProfileCommand),
            };
        }
        let cmd = if let Some(form) = &mut self.form {
            match k.code {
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
                Char(' ') if matches!(form.field, AUTH | ENV | TRUST | STORAGE) => {
                    C::Field(form.field)
                }
                Char('s') if k.modifiers == Mods::CONTROL => C::Save,
                Char('t') if k.modifiers == Mods::CONTROL => C::Test,
                _ => {
                    let input = form.input()?;
                    match k.code {
                        Backspace => {
                            input.pop();
                        }
                        Char('u') if k.modifiers == Mods::CONTROL => {
                            input.zeroize();
                            if form.field == PIN {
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
    fn clear_feedback(&mut self) {
        self.message = "";
        self.error = false;
        self.failure = None;
        self.show_details = false;
        self.diagnostics = Default::default();
    }

    fn command(&mut self, cmd: Command) -> Result<()> {
        use Command::*;
        if let Some(picker) = &mut self.picker {
            match cmd {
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
                    self.picker = None;
                    self.message = "Database selected. Press Ctrl+T to test the connection.";
                }
                _ => {}
            }
            return Ok(());
        }
        if cmd == Advanced
            && let Some(f) = &mut self.form
            && f.connection()
        {
            f.advanced = !f.advanced;
            if !f.order().contains(&f.field) {
                f.field = AUTH;
            }
            return Ok(());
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
        if self.setup && cmd == Save && self.form.as_ref().is_some_and(|f| !f.import) {
            return Err("Press Ctrl+T to test before saving.".into());
        }
        self.clear_feedback();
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
            Step(d) => {
                if let Some(f) = &mut self.form {
                    f.step(d);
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
            Select(i) if self.form.is_none() && i < self.profiles.len() => self.selected = i,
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
                self.review = Some(Review::new(Some(p.clone()), None))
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
                        body: ReviewBody::new(from, &text),
                        old: None,
                        next: None,
                        group: Some(edit),
                    });
                } else if f.import {
                    f.field = PASSWORD;
                    f.unpack()?;
                    self.message = if self.setup {
                        "Parsed. Check the server and TLS settings, then press Ctrl+T."
                    } else {
                        "Parsed. Check settings before testing or saving."
                    };
                } else {
                    let next = f.profile()?;
                    if self
                        .profiles
                        .iter()
                        .any(|p| p.name == next.name && Some(p) != f.original.as_ref())
                    {
                        return Err("Profile name already in use.".into());
                    }
                    self.review = Some(Review::new(f.original.clone(), Some(next)));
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
                    if self.setup && self.profiles.iter().any(|p| p.name == profile.name) {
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
                #[cfg(target_os = "linux")]
                if p.uses_password()
                    && secret.is_empty()
                    && !p.secret_service
                    && !radverk::storage::vault::contains(&p.account())
                {
                    let form = self.form.get_or_insert_with(|| Form::new(Some(p), false));
                    form.field = PASSWORD;
                    self.message = "Enter the password and press Ctrl+T to test.";
                    return Ok(());
                }
                if cmd == Databases {
                    self.message = "Signing in to master to list databases…";
                    let flow = p.entra.as_ref().map(|_| SignIn::default());
                    self.sign_in = flow.clone();
                    let stop = flow
                        .as_ref()
                        .map(|flow| flow.stop.clone())
                        .unwrap_or_default();
                    self.listing = Some(stop.clone());
                    self.job = Some(start_test(move || {
                        if let Some(flow) = flow {
                            flow.authenticate(&p, |_| {})?;
                        }
                        let cfg = if secret.is_empty() {
                            db::login(&p)?
                        } else {
                            db::config(&p, &secret)?
                        };
                        Ok(match db::connection_test::databases(cfg, stop) {
                            Ok(names) => Update::Databases(names),
                            Err(e) if p.uses_password() && db::password::required(e.reason) => {
                                Update::PasswordRequired(Box::new(p), e.reason.message())
                            }
                            Err(mut e) => {
                                if !p.uses_password() && e.field == Some(TestField::Password) {
                                    e.reason = "Login rejected. Check your account and access to master, or enter a database name directly.".into();
                                }
                                Update::TestFailed(e)
                            }
                        })
                    }));
                    return Ok(());
                }
                if p.kerberos {
                    let diag = self.diagnostics.clone();
                    self.message = "Checking Kerberos ticket and SQL Server login…";
                    self.job = Some(start_test(move || {
                        db::read_cancellable(
                            &p,
                            |profile| db::profile_test_login(profile, &diag),
                            Default::default(),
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
                        flow.authenticate(&p, |_| {})?;
                        db::read_cancellable(&p, db::login, flow.stop.clone(), async |_| Ok(()))?;
                        Ok(Update::Connected(Box::new(p)))
                    }));
                    return Ok(());
                }
                self.message = "Testing connection…";
                self.job = Some(start(move || {
                    let password = if secret.is_empty() {
                        p.password()?
                    } else {
                        secret
                    };
                    let cfg = db::config(&p, &password)?;
                    Ok(match db::connection_test::run(cfg, &p.database) {
                        Err(e) if db::password::required(e.reason) => {
                            Update::PasswordRequired(Box::new(p), e.reason.message())
                        }
                        Err(e) => Update::TestFailed(e),
                        Ok(()) => Update::Connected(Box::new(p)),
                    })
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
        let Some(Dialog::Profiles(panel)) = &mut self.dialog else {
            return;
        };
        if panel.job.is_some() {
            if action == Dismiss
                && let Some(stop) = &panel.listing
            {
                stop.cancel();
                panel.message = "Cancelling database lookup…";
            } else if action == Dismiss
                && let Some(flow) = &panel.sign_in
            {
                flow.stop.cancel();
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
                    panel.review = Some(Review::new(old, panel.saving.take()));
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
                    panel.review = Some(Review::new(f.original.clone(), Some(next)));
                    panel.save_problem = None;
                }
                _ => {}
            }
            return;
        }
        if panel.review.is_some() {
            match action {
                Dismiss => panel.review = None,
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
                    let open = panel.setup;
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
            Dismiss if panel.picker.is_some() => panel.picker = None,
            Dismiss if panel.show_details => panel.show_details = false,
            Dismiss if panel.edit_group.is_some() => self.dialog = None,
            Dismiss if panel.form.is_some() => {
                panel.form = None;
                panel.clear_feedback();
            }
            Dismiss => self.dialog = None,
            ProfileCommand(Command::Open)
                if panel.setup && panel.loaded && panel.form.is_none() =>
            {
                if let Some(profile) = panel.profiles.get(panel.selected) {
                    self.next_launch = Some(NextLaunch::Saved(Box::new(profile.clone())));
                    self.dialog = None;
                    self.quit = true;
                }
            }
            ProfileCommand(cmd) if panel.loaded => {
                if let Err(e) = panel.command(cmd) {
                    if let Some(f) = &mut panel.form
                        && f.connection()
                        && (f.fields[TRUST] == "true"
                            || [PIN, GROUP, COLOR].iter().any(|&i| !f.fields[i].is_empty()))
                    {
                        f.advanced = true;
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
        if panel.listing.take().is_some_and(|stop| stop.is_cancelled()) {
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
            Ok(Update::Databases(names)) => {
                panel.clear_feedback();
                let f = panel.form.as_ref().unwrap();
                panel.picker = Some(DatabasePicker::new(names, &f.fields[DATABASE]));
            }
            Ok(Update::TestFailed(failure)) => {
                panel.fail(failure.reason.message());
                if let Some(f) = &mut panel.form {
                    f.field = match failure.field {
                        Some(TestField::Server) => HOST,
                        Some(TestField::Port) if f.fields[HOST].contains('\\') => HOST,
                        Some(TestField::Port) => PORT,
                        Some(TestField::Certificate) => {
                            f.advanced = true;
                            PIN
                        }
                        Some(TestField::Password) if f.kerberos() || f.entra() => AUTH,
                        Some(TestField::Password) => PASSWORD,
                        Some(TestField::Database) => DATABASE,
                        None => f.field,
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
            Ok(Update::Connected(profile)) if panel.setup => {
                panel.clear_feedback();
                panel.review = Some(Review::new(None, Some(*profile)));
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
            Ok(Update::Loaded(settings)) => {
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
                    t.status = "Profile changed";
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
