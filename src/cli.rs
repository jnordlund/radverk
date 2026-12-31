mod args;
pub(crate) use args::VERSION;
mod skill;
use crate::agent_cli::{self, Agent};
use args::{Action, Cli, Connection, LaunchArgs, ProfileCommand};
use clap::{CommandFactory, Parser, error::ErrorKind};
use radverk::{
    db,
    diagnostics::Diagnostics,
    entra::{Entra, Method, SignIn},
    storage::{Environment, Profile, Profiles, Result, Secret},
};
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(crate) use skill::REX_GUIDE;
use std::{
    io::{self, IsTerminal, Write},
    path::PathBuf,
};
use uuid::Uuid;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum OpenMode {
    #[default]
    Restore,
    Recover,
    NewQuery,
    Browse,
}

pub enum NextLaunch {
    Saved(Box<Profile>, OpenMode),
    Verified(Launch),
}

#[derive(Default)]
pub struct Launch {
    pub mode: OpenMode,
    pub local_history: bool,
    pub profiles: Vec<Profile>,
    pub group_colors: radverk::storage::GroupColors,
    pub target: usize,
    pub database: Option<String>,
    pub file: Option<PathBuf>,
}

impl Launch {
    pub fn saved(mut settings: Profiles, name: &str) -> Result<Self> {
        settings
            .profiles
            .sort_by(|a, b| (&a.group, &a.name).cmp(&(&b.group, &b.name)));
        let target = settings.find(name)?;
        Ok(Self {
            profiles: settings.profiles,
            group_colors: settings.group_colors,
            target,
            ..Self::default()
        })
    }
}

impl NextLaunch {
    // Interactive sign-in needs the normal terminal back. Setup has already
    // authenticated a newly saved profile, so never prompt for it again.
    pub fn prepare(self) -> Result<Launch> {
        match self {
            Self::Verified(launch) => Ok(launch),
            Self::Saved(selected, mode) => {
                let mut launch = Launch::saved(Profiles::load()?, &selected.name)?;
                if launch.profiles[launch.target] != *selected {
                    return Err(
                        "The selected profile changed. Restart Radverk to review it.".into(),
                    );
                }
                launch.mode = mode;
                if mode != OpenMode::Recover {
                    authenticate(&selected, &Diagnostics::default(), false)?;
                }
                Ok(launch)
            }
        }
    }
}

// Stdout silently discards EBADF on Unix, including output redirected to
// a read-only descriptor. A File reports that error to the command.
pub(crate) fn command_output() -> io::Result<impl Write> {
    #[cfg(unix)]
    {
        use std::os::fd::AsFd;
        Ok(std::fs::File::from(
            io::stdout().as_fd().try_clone_to_owned()?,
        ))
    }
    #[cfg(not(unix))]
    Ok(io::stdout().lock())
}

fn print_info(text: impl std::fmt::Display) -> Result<()> {
    match command_output().and_then(|mut out| writeln!(out, "{text}")) {
        Ok(()) => Ok(()),
        // A reader such as grep -q may have already found its match.
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        Err(_) => Err("Cannot write to standard output.".into()),
    }
}

pub(crate) fn is_document(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    path.ends_with(".sql") || path.ends_with(".sqlproj")
}

pub enum Mode {
    Launch(Launch),
    Exit(u8),
    Mcp,
    #[cfg(target_os = "linux")]
    RexMcp(crate::mcp::rex::Target),
}

fn usage(command: &str, message: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("{message} Run `{command} --help`."),
    )
}

fn suggestion<'a>(word: &str, commands: &'a clap::Command) -> Option<&'a str> {
    if word.len() > 32 || !word.is_ascii() {
        return None;
    }
    commands
        .get_subcommands()
        .map(|c| c.get_name())
        .map(|name| (strsim::osa_distance(word, name), name))
        .filter(|(d, name)| *d > 0 && *d <= if name.len() > 6 { 2 } else { 1 })
        .min()
        .map(|(_, name)| name)
}

// Build hints from known command names only. Parser diagnostics can contain
// connection strings, SQL or other arguments that must stay out of logs.
fn argument_error(args: &[String], kind: ErrorKind) -> io::Error {
    let root = Cli::command();
    let mut command = &root;
    let mut path = String::from("radverk");
    for word in args {
        let Some(next) = command.find_subcommand(word) else {
            if !word.starts_with('-')
                && let Some(name) = suggestion(word, command)
            {
                return usage(&path, &format!("Unknown command. Did you mean '{name}'?"));
            }
            break;
        };
        path.push(' ');
        path.push_str(next.get_name());
        command = next;
    }
    let message = match kind {
        ErrorKind::MissingRequiredArgument | ErrorKind::MissingSubcommand => {
            "Missing required arguments."
        }
        ErrorKind::ArgumentConflict => "Conflicting or repeated arguments.",
        ErrorKind::UnknownArgument | ErrorKind::InvalidSubcommand => "Unknown command or argument.",
        _ => "Invalid arguments.",
    };
    usage(&path, message)
}

pub fn parse(args: &[String]) -> io::Result<Mode> {
    let legacy = agent_cli::legacy_launch(args);
    let argv = std::iter::once("radverk")
        .chain(legacy.then_some("--profile"))
        .chain(args.iter().map(String::as_str));
    let cli = match Cli::try_parse_from(argv) {
        Ok(cli) => cli,
        Err(e) if matches!(e.kind(), ErrorKind::DisplayHelp | ErrorKind::DisplayVersion) => {
            print_info(e.to_string().trim_end())?;
            return Ok(Mode::Exit(0));
        }
        Err(_) if agent_cli::is_agent(args) => {
            return agent_cli::dispatch(Agent::Invalid).map(Mode::Exit);
        }
        Err(e) => return Err(argument_error(args, e.kind())),
    };
    let agent = match cli.command {
        Some(Action::Doctor { json }) => {
            print_info(crate::jobs::report(json))?;
            return Ok(Mode::Exit(0));
        }
        Some(Action::Skill(cmd)) => return skill::run(cmd).map(Mode::Exit),
        #[cfg(target_os = "linux")]
        Some(Action::RexMcp(target)) => return Ok(Mode::RexMcp(target)),
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        Some(Action::RexBridge { id }) => {
            return crate::collab::rex_bridge(&id).map(|()| Mode::Exit(0));
        }
        Some(Action::Mcp) => return Ok(Mode::Mcp),
        Some(Action::Database(ref db)) => Agent::Database(db),
        Some(Action::Profile(ProfileCommand::List { json: true })) => Agent::List,
        Some(Action::Profile(ProfileCommand::Access {
            ref name,
            ref mode,
            dedicated_reader,
            ..
        })) => Agent::Access {
            name,
            mode: mode.as_deref(),
            dedicated: dedicated_reader,
        },
        Some(Action::Profile(cmd)) => {
            profile(cmd)?;
            return Ok(Mode::Exit(0));
        }
        None => return launch(cli.launch).map(Mode::Launch),
    };
    agent_cli::dispatch(agent).map(Mode::Exit)
}

fn launch(args: LaunchArgs) -> io::Result<Launch> {
    let explicit = args.profile.is_some();
    let mut name = args.profile;
    let mut file = args.file;
    for value in args.positional {
        if file.is_none() && is_document(&value) {
            file = Some(value.into());
        } else if name.is_none() {
            name = Some(value);
        } else {
            return Err(usage(
                "radverk",
                "Specify one profile and one file at most.",
            ));
        }
    }
    if args.recover && (name.is_none() || file.is_some()) {
        return Err(usage(
            "radverk",
            "Use --recover with one saved profile and no file.",
        ));
    }
    let mut launch = if let Some(name) = name {
        let settings = Profiles::load()?;
        if !explicit
            && settings.find(&name).is_err()
            && let Some(cmd) = suggestion(&name, &Cli::command())
        {
            return Err(usage(
                &format!("radverk {cmd}"),
                &format!("Unknown profile or command. Did you mean '{cmd}'?"),
            ));
        }
        let mut launch = Launch::saved(settings, &name)?;
        if let Some(db) = &args.database {
            let mut profile = launch.profiles[launch.target].clone();
            profile.database = db.clone();
            profile.validate()?;
        }
        #[cfg(target_os = "linux")]
        let session_only = args.session_only;
        #[cfg(not(target_os = "linux"))]
        let session_only = false;
        if args.recover {
            launch.mode = OpenMode::Recover;
        } else {
            authenticate(
                &launch.profiles[launch.target],
                &Diagnostics::default(),
                session_only,
            )?;
        }
        launch
    } else if args.database.is_some() {
        return Err(usage("radverk", "A database override requires a profile."));
    } else {
        Launch::default()
    };
    launch.local_history = args.local_history;
    launch.database = args.database;
    launch.file = file;
    Ok(launch)
}

fn hidden(text: &str) -> Result<Secret> {
    rpassword::prompt_password(text)
        .map(Secret::new)
        .map_err(|_| "Cannot read hidden input.".into())
}

fn prompt(text: &str) -> Result<Secret> {
    let s = hidden(text)?;
    if s.is_empty() {
        return Err("Empty input.".into());
    }
    Ok(s)
}

fn sign_in(p: &Profile, session_only: bool) -> Result<()> {
    if !p.uses_password() || (!p.session_password() && !session_only) {
        return Ok(());
    }
    let tls = if p.trust_server_certificate {
        " · certificate NOT verified"
    } else {
        ""
    };
    let password = prompt(&format!(
        "{} · {} · {}@{}{tls}\nSQL password (this session only): ",
        p.environment,
        p.name,
        p.user,
        p.endpoint()
    ))?;
    radverk::storage::session::set(&p.account(), &password)
}

fn change_password(p: &Profile, reason: &str) -> Result<()> {
    use db::password;
    eprintln!(
        "{reason}\n{} · {} · {}@{}",
        p.environment,
        p.name,
        p.user,
        p.endpoint()
    );
    if p.trust_server_certificate {
        eprintln!("TLS · Server certificate NOT verified");
    }
    loop {
        let new = hidden("New password (empty to cancel): ")?;
        if new.is_empty() {
            return Err("Password change cancelled.".into());
        }
        let confirm = hidden("Confirm new password: ")?;
        if let Err(message) = password::validate(&new, &confirm) {
            eprintln!("{message}");
            continue;
        }
        eprint!("Change password and sign in? [y/N] ");
        let mut answer = String::new();
        io::stdin()
            .read_line(&mut answer)
            .map_err(|_| "Cannot read confirmation.")?;
        if !answer.trim().eq_ignore_ascii_case("y") {
            return Err("Password change cancelled.".into());
        }
        match password::change(p, None, &new) {
            Err(message @ (password::POLICY | password::REUSED)) => eprintln!("{message}"),
            Err(message) => return Err(message),
            Ok(()) => {
                eprintln!("Password changed. Testing connection…");
                return Ok(());
            }
        }
    }
}

fn prepare_identity(p: &Profile, diagnostics: &Diagnostics) -> Result<()> {
    if let Some(pin) = &p.server_certificate {
        eprintln!("TLS pin · {} · SHA-256 {}", pin.path, pin.sha256);
    }
    if p.kerberos {
        eprintln!(
            "Kerberos · {} · Use trusted servers only. The driver requests ticket delegation.",
            p.endpoint()
        );
        return Ok(());
    }
    let Some(a) = &p.entra else { return Ok(()) };
    if a.method == Method::DeviceCode && !io::stderr().is_terminal() {
        return Err("Use an interactive terminal to keep the device code out of logs.".into());
    }
    eprintln!(
        "{} · {} · tenant {} · {}",
        a.method.label(),
        p.user,
        a.tenant,
        p.endpoint()
    );
    SignIn::with_diagnostics(diagnostics.clone()).authenticate(p, |challenge| {
        eprintln!(
            "Visit {} and enter {} · Ctrl+C cancels.",
            challenge.url,
            challenge.code.as_str()
        );
    })
}

fn authenticate(p: &Profile, diag: &Diagnostics, session_only: bool) -> Result<()> {
    prepare_identity(p, diag)?;
    sign_in(p, session_only)?;
    Ok(())
}

fn test_profile(p: &Profile, diag: &Diagnostics, session_only: bool) -> Result<()> {
    authenticate(p, diag, session_only)?;
    let count = match db::read_cancellable(
        p,
        |profile| db::profile_test_login(profile, diag),
        Default::default(),
        db::catalog,
    ) {
        Err(reason)
            if p.uses_password()
                && db::password::required(reason)
                && io::stdin().is_terminal()
                && io::stderr().is_terminal() =>
        {
            change_password(p, reason.message())?;
            db::read(p, db::catalog)?.len()
        }
        result => result?.len(),
    };
    print_info(format_args!(
        "Connected · {} / {} · {count} visible objects",
        p.environment, p.database
    ))?;
    Ok(())
}

fn new_profile_password(profile: &Profile) -> Result<Option<Secret>> {
    if !profile.uses_password() {
        Ok(None)
    } else if profile.uses_secret_service() {
        prompt("SQL password (save in Secret Service): ").map(Some)
    } else if profile.session_password() {
        Ok(None)
    } else {
        prompt("SQL password: ").map(Some)
    }
}

fn list() -> Result<()> {
    for p in Profiles::load()?.profiles {
        let pin = p
            .server_certificate
            .as_ref()
            .map_or_else(String::new, |cert| {
                format!("  [TLS pin {} SHA-256 {}]", cert.path, cert.sha256)
            });
        if let Some(a) = &p.entra {
            let client = a
                .client_id
                .map(|id| format!(" · client {id}"))
                .unwrap_or_default();
            print_info(format_args!(
                "{}  {}  {}  {} / {}  {} · {} · tenant {}{client}{pin}",
                p.name,
                p.environment,
                p.group,
                p.endpoint(),
                p.database,
                a.method.label(),
                p.user,
                a.tenant
            ))?;
            continue;
        }
        print_info(format_args!(
            "{}  {}  {}  {} / {}{}{}{}{pin}",
            p.name,
            p.environment,
            p.group,
            p.endpoint(),
            p.database,
            p.color
                .map_or_else(String::new, |c| format!("  {}", String::from(c))),
            if p.kerberos {
                "  [Kerberos]"
            } else if p.uses_secret_service() {
                "  [Secret Service]"
            } else if p.session_password() && cfg!(target_os = "macos") {
                "  [Session only]"
            } else {
                ""
            },
            if p.trust_server_certificate {
                "  [TLS certificate unchecked]"
            } else {
                ""
            }
        ))?;
    }
    Ok(())
}

fn test(name: &str, diagnostic: bool, session_only: bool) -> Result<()> {
    if diagnostic
        && !(io::stdin().is_terminal() && io::stdout().is_terminal() && io::stderr().is_terminal())
    {
        return Err("Diagnostics require an interactive terminal without redirection.".into());
    }
    let settings = Profiles::load()?;
    let p = &settings.profiles[settings.find(name)?];
    let diag = Diagnostics::new(diagnostic);
    test_profile(p, &diag, session_only).inspect_err(|_| {
        if let Some(detail) = diag.detail() {
            eprintln!(
                "Diagnostics · {} · This test only\nStage   {}\nCode    {}\nNext    {}",
                detail.provider, detail.stage, detail.code, detail.next
            );
        }
    })
}

fn profile(command: ProfileCommand) -> io::Result<()> {
    use ProfileCommand::*;
    match command {
        List { .. } => list()?,
        Access { .. } => unreachable!("agent access handled by agent_cli"),
        Test {
            name,
            diagnostics,
            #[cfg(target_os = "linux")]
            session_only,
        } => {
            #[cfg(not(target_os = "linux"))]
            let session_only = false;
            test(&name, diagnostics, session_only)?;
        }
        Add {
            name,
            env,
            connection,
        } => save_connection(name, Some(env), connection, false)?,
        Edit {
            name,
            env,
            connection,
        } => save_connection(name, env, connection, true)?,
        Import {
            name,
            env,
            group,
            options,
        } => {
            let env = environment(&env, "radverk profile import")?;
            let _lock = Profiles::lock()?;
            let mut settings = Profiles::load()?;
            if settings.find(&name).is_ok() {
                return Err(io::Error::other("Profile exists. Use profile edit."));
            }
            let certificate = options.certificate()?;
            let group = group.unwrap_or_default();
            #[cfg(target_os = "linux")]
            let (mut profile, password) = if options.secret_service {
                let input =
                    prompt("ADO.NET connection string (save password in Secret Service): ")?;
                let (mut p, secret) = Profile::import(name, env, group, &input)?;
                p.secret_service = true;
                (p, Some(secret))
            } else {
                let input = prompt("ADO.NET connection string (password optional, not saved): ")?;
                (Profile::import_settings(name, env, group, &input)?, None)
            };
            #[cfg(not(target_os = "linux"))]
            let (mut profile, password) = {
                let input = prompt("ADO.NET connection string: ")?;
                let (p, secret) = Profile::import(name, env, group, &input)?;
                (p, Some(secret))
            };
            if let Some(pin) = certificate {
                if profile.server_certificate.is_some() {
                    return Err(io::Error::other(
                        "Specify the server certificate only once.",
                    ));
                }
                profile.server_certificate = Some(pin);
                profile.validate()?;
            }
            save(&mut settings, None, profile, password)?;
        }
        Repin { name, path, sha256 } => {
            let _lock = Profiles::lock()?;
            let mut settings = Profiles::load()?;
            let index = settings.find(&name)?;
            let next = settings.profiles[index].repin(&path, &sha256)?;
            eprintln!(
                "Rotating the certificate for {name} on {} starts a new workspace.",
                next.endpoint()
            );
            let password = new_profile_password(&next)?;
            if let Some(warning) = settings.put(Some(index), next, password.as_ref())? {
                return Err(io::Error::other(warning));
            }
            print_info(format_args!(
                "Pinned SHA-256 {sha256}. Review agent grants and test with radverk profile test {name}"
            ))?;
        }
        Color { name, color } => {
            let _lock = Profiles::lock()?;
            let mut settings = Profiles::load()?;
            let index = settings.find(&name)?;
            settings.profiles[index].color = match color.as_str() {
                "default" => None,
                _ => Some(color.try_into()?),
            };
            settings.save()?;
            print_info("Profile color updated.")?;
        }
        Remove { name } => {
            let _lock = Profiles::lock()?;
            let mut settings = Profiles::load()?;
            settings.remove(settings.find(&name)?)?;
            print_info("Profile removed.")?;
        }
    }
    Ok(())
}

fn environment(value: &str, command: &str) -> io::Result<Environment> {
    value
        .to_ascii_uppercase()
        .parse()
        .map_err(|_| usage(command, "Use LOCAL, DEV, STAGE or PROD."))
}

fn save_connection(
    name: String,
    env: Option<String>,
    mut c: Connection,
    edit: bool,
) -> io::Result<()> {
    let command = if edit {
        "radverk profile edit"
    } else {
        "radverk profile add"
    };
    #[cfg(target_os = "linux")]
    if c.options.storage().is_some()
        && (c.kerberos || c.entra_mfa.is_some() || c.azure_cli.is_some())
    {
        return Err(usage(command, "Only SQL logins use password storage."));
    }
    #[cfg(target_os = "linux")]
    if edit
        && env.is_none()
        && let Some(persistent) = c.options.storage()
        && c.host.is_none()
        && c.port.is_none()
        && c.database.is_none()
        && c.user.is_none()
        && c.group.is_none()
        && c.legacy.is_empty()
        && !c.trust_server_certificate
        && c.options.server_certificate.is_none()
    {
        return change_storage(&name, persistent).map_err(Into::into);
    }
    let environment = environment(
        env.as_deref()
            .ok_or_else(|| usage(command, "Specify the environment."))?,
        command,
    )?;
    if !c.legacy.is_empty() {
        let required = if c.kerberos { 2 } else { 3 };
        if !(required..=required + 1).contains(&c.legacy.len()) {
            return Err(usage(
                command,
                "Check the host, database and login arguments.",
            ));
        }
        let mut values = c.legacy.into_iter();
        c.host = values.next();
        c.database = values.next();
        if !c.kerberos {
            c.user = values.next();
        }
        c.group = values.next();
        eprintln!(
            "Warning: positional connection arguments are deprecated. Run `{command} --help` for named options."
        );
    }
    let host = c.host.ok_or_else(|| usage(command, "Specify --host."))?;
    let database = c
        .database
        .ok_or_else(|| usage(command, "Specify --database."))?;
    let user = if c.kerberos {
        String::new()
    } else {
        c.user
            .ok_or_else(|| usage(command, "Specify --user or use --kerberos."))?
    };
    let port = c.port.map(|p| p.to_string());
    let (host, port, instance) =
        Profile::parse_server(&host, port.as_deref()).map_err(|e| usage(command, e.message()))?;
    let entra = if let Some(tenant) = c.entra_mfa {
        Some(Entra {
            method: Method::DeviceCode,
            tenant,
            client_id: c.client_id,
        })
    } else {
        c.azure_cli.map(|tenant| Entra {
            method: Method::AzureCli,
            tenant,
            client_id: None,
        })
    };
    let _lock = Profiles::lock()?;
    let mut settings = Profiles::load()?;
    let existing = settings.find(&name).ok();
    match (edit, existing) {
        (true, None) => return Err(io::Error::other("Unknown profile.")),
        (false, Some(_)) => return Err(io::Error::other("Profile exists. Use profile edit.")),
        (true, Some(i))
            if !settings.profiles[i].uses_password() && entra.is_none() && !c.kerberos =>
        {
            return Err(usage(
                command,
                "Specify --kerberos or an Entra method. Use Profiles to switch to SQL login.",
            ));
        }
        _ => {}
    }
    let profile = Profile {
        id: Uuid::new_v4().to_string(),
        name,
        environment,
        color: existing.and_then(|i| settings.profiles[i].color),
        group: c.group.unwrap_or_default(),
        host,
        port,
        instance,
        database,
        user,
        kerberos: c.kerberos,
        editor: existing
            .map(|i| settings.profiles[i].editor)
            .unwrap_or_default(),
        #[cfg(target_os = "macos")]
        session_only: !c.kerberos
            && entra.is_none()
            && existing.is_some_and(|i| settings.profiles[i].session_only),
        #[cfg(target_os = "linux")]
        secret_service: !c.kerberos
            && entra.is_none()
            && c.options
                .storage()
                .unwrap_or_else(|| existing.is_some_and(|i| settings.profiles[i].secret_service)),
        entra,
        trust_server_certificate: c.trust_server_certificate,
        server_certificate: c.options.certificate()?,
    };
    profile
        .validate()
        .map_err(|e| usage(command, e.message()))?;
    let password = new_profile_password(&profile)?;
    save(&mut settings, existing, profile, password)?;
    Ok(())
}

#[cfg(target_os = "linux")]
fn change_storage(name: &str, persistent: bool) -> Result<()> {
    let _lock = Profiles::lock()?;
    let mut settings = Profiles::load()?;
    let index = settings.find(name)?;
    let mut profile = settings.profiles[index].clone();
    if !profile.uses_password() {
        return Err("Only SQL logins use password storage.".into());
    }
    if !persistent && !profile.secret_service {
        return Err("This profile already uses session passwords.".into());
    }
    profile.id = Uuid::new_v4().to_string();
    profile.secret_service = persistent;
    eprintln!(
        "Editing starts a new workspace for {} on {}.",
        profile.name,
        profile.endpoint()
    );
    let password = new_profile_password(&profile)?;
    save(&mut settings, Some(index), profile, password)
}

fn save(
    settings: &mut Profiles,
    existing: Option<usize>,
    p: Profile,
    password: Option<Secret>,
) -> Result<()> {
    let name = p.name.clone();
    #[cfg(target_os = "linux")]
    let storage = (p.uses_password(), p.secret_service);
    if let Some(pin) = &p.server_certificate {
        eprintln!(
            "Pinned TLS certificate {} · SHA-256 {}",
            pin.path, pin.sha256
        );
    }
    if p.trust_server_certificate {
        eprintln!("TLS encryption is required. The server certificate will NOT be verified.");
    }
    if let Some(warning) = settings.put(existing, p, password.as_ref())? {
        return Err(warning.into());
    }
    #[cfg(target_os = "linux")]
    if !storage.0 {
        print_info("Profile saved without credentials.")?;
    } else if storage.1 {
        print_info("Password saved in Secret Service.")?;
    } else {
        print_info("Password not saved. Enter it when opening or testing this profile.")?;
    }
    print_info(format_args!("Saved. Test with radverk profile test {name}"))?;
    Ok(())
}
