use radverk::{
    db,
    storage::{Profile, Profiles, Result, Secret},
};
use std::path::PathBuf;
use uuid::Uuid;

const HELP: &str = "radverk                         Synthetic demo
radverk --help | -h             Show this help
radverk --version | -V          Show the installed version
radverk [--profile] NAME [-d DATABASE] [--file FILE] [--local-history]
radverk [--file] FILE.sql       Open without execution in the demo
radverk profile list
radverk profile add|edit NAME ENV HOST[,PORT] DATABASE USER [GROUP] [--trust-server-certificate]
radverk profile import NAME ENV [GROUP]
radverk profile color NAME RRGGBB|default
radverk profile test|remove NAME

--local-history reads and saves submitted SQL in plain text for the launch
profile or demo only. Without it, query history stays in memory.

ENV is LOCAL, DEV, STAGE or PROD. SQL passwords and ADO.NET strings are
prompted without echo. TLS is required. Only LOCAL and DEV loopback profiles
can skip certificate verification with TrustServerCertificate=True or the flag.";

pub struct Launch {
    pub local_history: bool,
    pub profiles: Vec<Profile>,
    pub target: usize,
    pub database: Option<String>,
    pub file: Option<PathBuf>,
}

pub fn parse(args: &[String]) -> Result<Option<Launch>> {
    if let Some(cmd) = args.first() {
        match cmd.as_str() {
            "--version" | "-V" => {
                println!("radverk {}", env!("CARGO_PKG_VERSION"));
                return Ok(None);
            }
            "--help" | "-h" => {
                println!("{HELP}");
                #[cfg(target_os = "linux")]
                println!(
                    "Linux saves profile settings only. Enter the password when opening or testing a profile."
                );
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
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--local-history" if !local_history => local_history = true,
            "--profile" if name.is_none() => name = Some(it.next().ok_or(HELP)?),
            "--file" if file.is_none() => file = Some(PathBuf::from(it.next().ok_or(HELP)?)),
            "-d" if database.is_none() => database = Some(it.next().ok_or(HELP)?),
            s if s.starts_with('-') => return Err(HELP),
            s if file.is_none() && s.to_ascii_lowercase().ends_with(".sql") => {
                file = Some(PathBuf::from(s))
            }
            _ if name.is_none() => name = Some(arg),
            _ => return Err(HELP),
        }
    }
    let mut settings = Profiles::default();
    let mut target = 0;
    if let Some(name) = name {
        settings = Profiles::load()?;
        settings
            .profiles
            .sort_by(|a, b| (&a.group, &a.name).cmp(&(&b.group, &b.name)));
        target = settings.find(name)?;
        if let Some(db) = database {
            let mut profile = settings.profiles[target].clone();
            profile.database = db.clone();
            profile.validate()?;
        }
        #[cfg(target_os = "linux")]
        sign_in(&settings.profiles[target])?;
    } else if database.is_some() {
        return Err(HELP);
    }
    Ok(Some(Launch {
        local_history,
        profiles: settings.profiles,
        target,
        database: database.cloned(),
        file,
    }))
}

fn prompt(text: &str) -> Result<Secret> {
    let s = Secret::new(rpassword::prompt_password(text).map_err(|_| "Cannot read hidden input.")?);
    if s.is_empty() {
        return Err("Empty input.");
    }
    Ok(s)
}

#[cfg(target_os = "linux")]
fn sign_in(p: &Profile) -> Result<()> {
    let tls = if p.trust_server_certificate {
        " · certificate NOT verified"
    } else {
        ""
    };
    let password = prompt(&format!(
        "{} · {} · {}@{}:{}{tls}\nSQL password (this session only): ",
        p.environment, p.name, p.user, p.host, p.port
    ))?;
    radverk::storage::vault::set(&p.account(), &password)
}

fn profile(args: &[String]) -> Result<()> {
    let command = args.first().ok_or(HELP)?.as_str();
    if command == "list" && args.len() == 1 {
        for p in Profiles::load()?.profiles {
            println!(
                "{}  {}  {}  {}:{} / {}{}{}",
                p.name,
                p.environment,
                p.group,
                p.host,
                p.port,
                p.database,
                p.color
                    .map_or_else(String::new, |c| format!("  {}", String::from(c))),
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
    if command == "test" && args.len() == 2 {
        let settings = Profiles::load()?;
        let p = &settings.profiles[settings.find(name)?];
        #[cfg(target_os = "linux")]
        sign_in(p)?;
        let count = db::read(p, db::catalog)?.len();
        println!(
            "Connected · {} / {} · {count} visible objects",
            p.environment, p.database
        );
        return Ok(());
    }
    let _lock = Profiles::lock()?;
    let mut settings = Profiles::load()?;
    let existing = settings.find(name).ok();
    if command == "color" {
        if args.len() != 3 {
            return Err(HELP);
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
        ("edit", None) => return Err("Unknown profile."),
        ("add" | "import", Some(_)) => return Err("Profile exists. Use profile edit."),
        _ => {}
    }
    let env = args.get(2).ok_or(HELP)?.to_ascii_uppercase();
    let (p, password) = match command {
        "add" | "edit" => {
            let trust_server_certificate = args
                .last()
                .is_some_and(|s| s == "--trust-server-certificate");
            let args = &args[..args.len() - usize::from(trust_server_certificate)];
            if !(6..=7).contains(&args.len())
                || args.iter().any(|s| s == "--trust-server-certificate")
            {
                return Err(HELP);
            }
            let (host, port) = args[3].split_once(',').unwrap_or((&args[3], "1433"));
            let profile = Profile {
                id: Uuid::new_v4().to_string(),
                name: name.clone(),
                environment: env,
                color: existing.and_then(|i| settings.profiles[i].color),
                group: args.get(6).cloned().unwrap_or_default(),
                host: host.into(),
                port: port.parse().map_err(|_| "Invalid port.")?,
                database: args[4].clone(),
                user: args[5].clone(),
                trust_server_certificate,
            };
            profile.validate()?;
            let password = if cfg!(target_os = "linux") {
                None
            } else {
                Some(prompt("SQL password: ")?)
            };
            (profile, password)
        }
        "import" if args.len() <= 4 => {
            let group = args.get(3).cloned().unwrap_or_default();
            #[cfg(target_os = "linux")]
            {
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
        _ => return Err(HELP),
    };
    if p.trust_server_certificate {
        eprintln!("Local TLS is encrypted but the server certificate will not be verified.");
    }
    if let Some(warning) = settings.put(existing, p, password.as_ref())? {
        return Err(warning);
    }
    #[cfg(target_os = "linux")]
    println!("Password not saved. Enter it when opening or testing this profile.");
    println!("Saved. Test with radverk profile test {name}");
    Ok(())
}
