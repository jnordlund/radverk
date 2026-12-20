use radverk::{
    db,
    diagnostics::Diagnostics,
    entra::{Entra, Method, SignIn},
    storage::{Profile, Profiles, Result, Secret, ServerCertificate},
};
use std::{
    io::{self, IsTerminal, Write},
    path::PathBuf,
};
use uuid::Uuid;

const HELP: &str = "radverk                         Choose a profile, connect or try the demo
radverk --help | -h             Show this help
radverk --version | -V          Show the installed version
radverk [--profile] NAME [-d DATABASE] [--file FILE] [--local-history]
radverk [--file] FILE.sql       Open without execution in the demo
radverk [--file] FILE.sqlproj   Browse a SQL project without building
radverk profile list
radverk mcp                     Run the MCP server over stdio
radverk profile list --json     List agent-enabled targets only
radverk profile access NAME [off|metadata|read --dedicated-reader]
radverk schema search TERM --profile NAME [--budget BYTES] [--json]
radverk describe|relations OBJECT --profile NAME [--json]
radverk context TERM --profile NAME [--budget BYTES] [--json]
radverk context --between FROM TO --profile NAME [--budget BYTES] [--json]
radverk definition|dependencies OBJECT --profile NAME [--budget BYTES] [--json]
radverk modules search TERM --profile NAME [--snippets] [--budget BYTES] [--json]
radverk compare-schema --profile SOURCE --target TARGET [--budget BYTES] [--json]
radverk query|explain --profile NAME (--stdin|--file FILE|SQL) [--json]
    [--limit ROWS] [--max-bytes BYTES] [--timeout SECONDS] [--summary]
radverk profile add|edit NAME ENV HOST[,PORT] DATABASE USER [GROUP] [--trust-server-certificate]
radverk profile add|edit NAME ENV FQDN[,PORT] DATABASE [GROUP] --kerberos
radverk profile add|edit NAME ENV HOST[,PORT] DATABASE ACCOUNT [GROUP] --entra-mfa TENANT_ID [--client-id GUID]
radverk profile add|edit NAME ENV HOST[,PORT] DATABASE ACCOUNT [GROUP] --azure-cli TENANT_ID
radverk profile import NAME ENV [GROUP]
radverk profile repin NAME /absolute/server.pem SHA256
radverk profile color NAME RRGGBB|default
radverk profile test NAME [--diagnostics]    Interactive diagnostics for one test
radverk profile remove NAME

Append --server-certificate /absolute/server.pem to profile add, edit or import
to pin one verified server certificate (PEM or DER) for any login method.

--local-history reads and saves submitted SQL in plain text for the launch
profile or demo only. Without it, query history stays in memory.

SQL and Kerberos also accept 'HOST\\INSTANCE' instead of HOST[,PORT].
ENV is LOCAL, DEV, STAGE or PROD. SQL passwords and ADO.NET strings are
prompted without echo. TLS is required. SQL password profiles can skip certificate
verification in DEV or on LOCAL loopback servers with TrustServerCertificate=True
or --trust-server-certificate. This leaves the server identity unchecked.";

pub enum NextLaunch {
    Saved(Box<Profile>),
    Verified(Launch),
}

#[derive(Default)]
pub struct Launch {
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
            Self::Saved(selected) => {
                let launch = Launch::saved(Profiles::load()?, &selected.name)?;
                if launch.profiles[launch.target] != *selected {
                    return Err(
                        "The selected profile changed. Restart Radverk to review it.".into(),
                    );
                }
                authenticate(&selected, &Diagnostics::default(), false)?;
                Ok(launch)
            }
        }
    }
}

fn print_info(text: &str) -> Result<()> {
    match writeln!(io::stdout().lock(), "{text}") {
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

pub fn parse(args: &[String]) -> Result<Option<Launch>> {
    if let Some(cmd) = args.first() {
        match cmd.as_str() {
            "--version" | "-V" => {
                let version = env!("CARGO_PKG_VERSION");
                #[cfg(target_os = "linux")]
                let version = option_env!("RADVERK_LINUX_VERSION").unwrap_or(version);
                print_info(&format!("radverk {version}"))?;
                return Ok(None);
            }
            "--help" | "-h" => {
                print_info(HELP)?;
                #[cfg(target_os = "linux")]
                print_info(
                    "Linux defaults to session passwords. Append --secret-service to profile add, edit or import
to save a password in your desktop keyring. Edit keeps the previous storage choice.
radverk profile edit NAME --secret-service|--session-only   Change storage and reset workspace
Use --session-only on launch or profile test for a temporary override."
                )?;
                return Ok(None);
            }
            "profile" => {
                profile(&args[1..])?;
                return Ok(None);
            }
            _ => {}
        }
    }
    let (mut name, mut file, mut database) = (None, None, None);
    let mut local_history = false;
    let mut session_only = false;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--session-only" if cfg!(target_os = "linux") && !session_only => session_only = true,
            "--local-history" if !local_history => local_history = true,
            "--profile" if name.is_none() => name = Some(it.next().ok_or(HELP)?),
            "--file" if file.is_none() => file = Some(PathBuf::from(it.next().ok_or(HELP)?)),
            "-d" if database.is_none() => database = Some(it.next().ok_or(HELP)?),
            s if s.starts_with('-') => return Err(HELP.into()),
            s if file.is_none() && is_document(s) => file = Some(PathBuf::from(s)),
            _ if name.is_none() => name = Some(arg),
            _ => return Err(HELP.into()),
        }
    }
    let mut launch = if let Some(name) = name {
        let launch = Launch::saved(Profiles::load()?, name)?;
        if let Some(db) = database {
            let mut profile = launch.profiles[launch.target].clone();
            profile.database = db.clone();
            profile.validate()?;
        }
        authenticate(
            &launch.profiles[launch.target],
            &Diagnostics::default(),
            session_only,
        )?;
        launch
    } else if database.is_some() {
        return Err(HELP.into());
    } else {
        Launch::default()
    };
    launch.local_history = local_history;
    launch.database = database.cloned();
    launch.file = file;
    Ok(Some(launch))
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

#[cfg(target_os = "linux")]
fn sign_in(p: &Profile, session_only: bool) -> Result<()> {
    if !p.uses_password() || (p.secret_service && !session_only) {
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
    radverk::storage::vault::set(&p.account(), &password)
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
    #[cfg(not(target_os = "linux"))]
    let _ = session_only;
    prepare_identity(p, diag)?;
    #[cfg(target_os = "linux")]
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
    println!(
        "Connected · {} / {} · {count} visible objects",
        p.environment, p.database
    );
    Ok(())
}

fn new_profile_password(profile: &Profile) -> Result<Option<Secret>> {
    if !profile.uses_password() {
        Ok(None)
    } else if profile.uses_secret_service() {
        prompt("SQL password (save in Secret Service): ").map(Some)
    } else if cfg!(target_os = "linux") {
        Ok(None)
    } else {
        prompt("SQL password: ").map(Some)
    }
}

fn profile(args: &[String]) -> Result<()> {
    let command = args.first().ok_or(HELP)?.as_str();
    if command == "list" && args.len() == 1 {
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
                println!(
                    "{}  {}  {}  {} / {}  {} · {} · tenant {}{client}{pin}",
                    p.name,
                    p.environment,
                    p.group,
                    p.endpoint(),
                    p.database,
                    a.method.label(),
                    p.user,
                    a.tenant
                );
                continue;
            }
            println!(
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
                } else {
                    ""
                },
                if p.trust_server_certificate {
                    "  [TLS certificate unchecked]"
                } else {
                    ""
                }
            );
        }
        return Ok(());
    }
    let name = args.get(1).ok_or(HELP)?;
    if command == "test" {
        let mut diagnostic = false;
        let mut session_only = false;
        for flag in &args[2..] {
            match flag.as_str() {
                "--diagnostics" if !diagnostic => diagnostic = true,
                "--session-only" if cfg!(target_os = "linux") && !session_only => {
                    session_only = true
                }
                _ => return Err(HELP.into()),
            }
        }
        if diagnostic
            && !(io::stdin().is_terminal()
                && io::stdout().is_terminal()
                && io::stderr().is_terminal())
        {
            return Err("Diagnostics require an interactive terminal without redirection.".into());
        }
        let settings = Profiles::load()?;
        let p = &settings.profiles[settings.find(name)?];
        let diag = Diagnostics::new(diagnostic);
        return test_profile(p, &diag, session_only).inspect_err(|_| {
            if let Some(detail) = diag.detail() {
                eprintln!(
                    "Diagnostics · {} · This test only\nStage   {}\nCode    {}\nNext    {}",
                    detail.provider, detail.stage, detail.code, detail.next
                );
            }
        });
    }
    let _lock = Profiles::lock()?;
    let mut settings = Profiles::load()?;
    let existing = settings.find(name).ok();
    if command == "repin" {
        let [path, expected] = &args[2..] else {
            return Err(HELP.into());
        };
        let current = &settings.profiles[existing.ok_or("Unknown profile.")?];
        let next = current.repin(path, expected)?;
        eprintln!(
            "Rotating the certificate for {name} on {} starts a new workspace.",
            next.endpoint()
        );
        let password = new_profile_password(&next)?;
        if let Some(warning) = settings.put(existing, next, password.as_ref())? {
            return Err(warning.into());
        }
        println!(
            "Pinned SHA-256 {expected}. Review agent grants and test with radverk profile test {name}"
        );
        return Ok(());
    }
    if command == "color" {
        if args.len() != 3 {
            return Err(HELP.into());
        }
        let p = &mut settings.profiles[existing.ok_or("Unknown profile.")?];
        p.color = match args[2].as_str() {
            "default" => None,
            hex => Some(hex.to_owned().try_into()?),
        };
        settings.save()?;
        println!("Profile color updated.");
        return Ok(());
    }
    if command == "remove" && args.len() == 2 {
        let index = existing.ok_or("Unknown profile.")?;
        settings.remove(index)?;
        println!("Profile removed.");
        return Ok(());
    }
    match (command, existing) {
        ("edit", None) => return Err("Unknown profile.".into()),
        ("add" | "import", Some(_)) => return Err("Profile exists. Use profile edit.".into()),
        _ => {}
    }
    let mut trust_server_certificate = false;
    let mut storage = None;
    let mut args = args;
    let mut certificate = None;
    let mut kerberos = false;
    let mut entra = None;
    let mut client_id = None;
    while args.len() > 2 {
        if args.len() >= 4 {
            let option = args[args.len() - 2].as_str();
            let value = args.last().unwrap();
            match option {
                "--server-certificate" if certificate.is_none() && !value.starts_with("--") => {
                    certificate = Some(ServerCertificate::from_file(value)?);
                    args = &args[..args.len() - 2];
                    continue;
                }
                "--client-id" if client_id.is_none() => {
                    client_id = Some(Entra::parse_client_id(value)?);
                    args = &args[..args.len() - 2];
                    continue;
                }
                "--entra-mfa" | "--azure-cli"
                    if matches!(command, "add" | "edit") && entra.is_none() =>
                {
                    let method = if option == "--entra-mfa" {
                        Method::DeviceCode
                    } else {
                        Method::AzureCli
                    };
                    entra = Some(Entra {
                        method,
                        tenant: value.clone(),
                        client_id: None,
                    });
                    args = &args[..args.len() - 2];
                    continue;
                }
                _ => {}
            }
        }
        let flag = args.last().unwrap();
        if !flag.starts_with("--") {
            break;
        }
        match flag.as_str() {
            "--kerberos" if matches!(command, "add" | "edit") && !kerberos => kerberos = true,
            "--trust-server-certificate" if command != "import" && !trust_server_certificate => {
                trust_server_certificate = true;
            }
            "--secret-service" | "--session-only"
                if cfg!(target_os = "linux") && storage.is_none() =>
            {
                storage = Some(flag == "--secret-service");
            }
            _ => return Err(HELP.into()),
        }
        args = &args[..args.len() - 1];
    }
    if let Some(id) = client_id {
        entra.as_mut().ok_or(HELP)?.client_id = Some(id);
    }
    if args.iter().any(|arg| {
        matches!(
            arg.as_str(),
            "--trust-server-certificate"
                | "--server-certificate"
                | "--secret-service"
                | "--session-only"
                | "--client-id"
                | "--entra-mfa"
                | "--azure-cli"
                | "--kerberos"
        )
    }) {
        return Err(HELP.into());
    }
    #[cfg(target_os = "linux")]
    let persistent =
        storage.unwrap_or_else(|| existing.is_some_and(|i| settings.profiles[i].secret_service));
    if (kerberos && entra.is_some())
        || ((kerberos || entra.is_some()) && (storage.is_some() || trust_server_certificate))
    {
        return Err(HELP.into());
    }
    let env = args
        .get(2)
        .map(|s| s.to_ascii_uppercase().parse())
        .transpose()?;
    if command == "edit"
        && existing.is_some_and(|i| !settings.profiles[i].uses_password())
        && entra.is_none()
        && !kerberos
    {
        return Err(
            "Specify --kerberos or an Entra method. Use Profiles to switch to SQL login.".into(),
        );
    }
    let group_index = if kerberos { 5 } else { 6 };
    let (mut p, password) = match command {
        #[cfg(target_os = "linux")]
        "edit"
            if args.len() == 2
                && storage.is_some()
                && !trust_server_certificate
                && certificate.is_none() =>
        {
            let mut profile = settings.profiles[existing.unwrap()].clone();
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
            let password = if persistent {
                Some(prompt("SQL password (save in Secret Service): ")?)
            } else {
                None
            };
            (profile, password)
        }
        "add" | "edit" if (group_index..=group_index + 1).contains(&args.len()) => {
            let (host, port, instance) = Profile::parse_server(&args[3], None)?;
            let profile = Profile {
                id: Uuid::new_v4().to_string(),
                name: name.clone(),
                environment: env.ok_or(HELP)?,
                color: existing.and_then(|i| settings.profiles[i].color),
                group: args.get(group_index).cloned().unwrap_or_default(),
                host,
                port,
                instance,
                database: args[4].clone(),
                user: if kerberos {
                    String::new()
                } else {
                    args[5].clone()
                },
                kerberos,
                entra: entra.clone(),
                trust_server_certificate,
                server_certificate: certificate.take(),
                #[cfg(target_os = "linux")]
                secret_service: !kerberos && entra.is_none() && persistent,
            };
            profile.validate()?;
            let password = new_profile_password(&profile)?;
            (profile, password)
        }
        "import" if (3..=4).contains(&args.len()) => {
            let env = env.ok_or(HELP)?;
            let group = args.get(3).cloned().unwrap_or_default();
            #[cfg(target_os = "linux")]
            if persistent {
                let input =
                    prompt("ADO.NET connection string (save password in Secret Service): ")?;
                let (mut p, secret) = Profile::import(name.clone(), env, group, &input)?;
                p.secret_service = true;
                (p, Some(secret))
            } else {
                let input = prompt("ADO.NET connection string (password optional, not saved): ")?;
                (
                    Profile::import_settings(name.clone(), env, group, &input)?,
                    None,
                )
            }
            #[cfg(not(target_os = "linux"))]
            {
                let input = prompt("ADO.NET connection string: ")?;
                let (p, secret) = Profile::import(name.clone(), env, group, &input)?;
                (p, Some(secret))
            }
        }
        _ => return Err(HELP.into()),
    };
    if let Some(pin) = certificate {
        if p.server_certificate.is_some() {
            return Err("Specify the server certificate only once.".into());
        }
        p.server_certificate = Some(pin);
        p.validate()?;
    }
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
    if kerberos || entra.is_some() {
        println!("Profile saved without credentials.");
    } else if persistent {
        println!("Password saved in Secret Service.");
    } else {
        println!("Password not saved. Enter it when opening or testing this profile.");
    }
    println!("Saved. Test with radverk profile test {name}");
    Ok(())
}
