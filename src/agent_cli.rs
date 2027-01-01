//! Agent commands. Only grants are interactive. Keep profile launches and the TUI parser separate.
mod args;
pub(crate) use args::Database;
use clap::Subcommand;
use radverk::{
    agent::{
        self, Error, Output, Result,
        cache::Cache,
        metadata::Request,
        modules,
        policy::{self, Access},
        query,
    },
    storage::{Profile, Profiles},
};
use serde_json::{Value, json};
use std::io::{self, IsTerminal, Read, Write};
use tokio_util::sync::CancellationToken;

const USAGE: Error = Error::new(
    "invalid_input",
    "Check arguments with radverk --help. Database commands require --profile NAME.",
);
const MAX_SQL: usize = 1024 * 1024;

pub(crate) enum Operation<'a> {
    // MCP-only local collaboration. No SQL connection or CLI parser path.
    Collaborate(&'a dyn Fn(Option<&Profile>) -> Result<Value>),
    List,
    Access(Option<Access>),
    Discover(Request<'a>),
    Inspect(modules::Request<'a>),
    Compare {
        target: &'a str,
        budget: usize,
    },
    Sql {
        source: Input<'a>,
        estimate: bool,
        limits: query::Limits,
    },
}

pub(crate) enum Input<'a> {
    Stdin,
    File(&'a str),
    Inline(&'a str),
}

impl Input<'_> {
    fn sql(self) -> Result<String> {
        const INVALID: Error = Error::new(
            "invalid_input",
            "Supply nonempty UTF-8 SQL up to 1 MiB via --stdin, --file FILE or a single argument.",
        );
        let mut sql = String::new();
        let mut read = |r: &mut dyn Read| {
            (&mut *r)
                .take(MAX_SQL as u64 + 1)
                .read_to_string(&mut sql)
                .map_err(|_| INVALID)
        };
        match self {
            Self::Inline(s) => sql.push_str(s),
            Self::File(path) => {
                let mut options = std::fs::File::options();
                options.read(true);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::OpenOptionsExt;
                    options.custom_flags(libc::O_NONBLOCK);
                }
                let mut file = options
                    .open(radverk::expand_home(path.into()).map_err(|_| INVALID)?)
                    .map_err(|_| INVALID)?;
                if !file.metadata().is_ok_and(|m| m.is_file()) {
                    return Err(INVALID);
                }
                read(&mut file)?;
                if sql.len() <= MAX_SQL {
                    crate::files::strip_bom(&mut sql);
                }
            }
            Self::Stdin if io::stdin().is_terminal() => return Err(INVALID),
            Self::Stdin => {
                read(&mut io::stdin().lock())?;
            }
        }
        if sql.len() > MAX_SQL || sql.trim().is_empty() || sql.contains('\0') {
            return Err(INVALID);
        }
        Ok(sql)
    }
}

pub(crate) struct Command<'a> {
    pub name: &'static str,
    pub profile: Option<&'a str>,
    pub database: Option<&'a str>,
    pub op: Operation<'a>,
}

// Keep positional launches available for profiles named "query", etc.
// Only the routing decision precedes clap. Never expose its diagnostics to agents.
pub(crate) fn legacy_launch(args: &[String]) -> bool {
    let Some((cmd, rest)) = args.split_first() else {
        return false;
    };
    Database::has_subcommand(cmd)
        && (rest.is_empty()
            || (!rest.iter().any(|s| {
                matches!(s.as_str(), "--profile" | "--json" | "--help" | "-h")
                    || s.starts_with("--profile=")
            }) && (matches!(
                rest[0].as_str(),
                "-d" | "--local-history" | "--session-only" | "--file" | "--recover"
            ) || crate::cli::is_document(&rest[0]))))
}

pub(crate) fn is_agent(args: &[String]) -> bool {
    match args {
        [cmd, sub, tail @ ..] if cmd == "profile" => {
            sub == "access" || (sub == "list" && tail.iter().any(|a| a == "--json"))
        }
        [cmd, ..] => Database::has_subcommand(cmd) && !legacy_launch(args),
        _ => false,
    }
}

pub(crate) enum Agent<'a> {
    Invalid,
    Database(&'a Database),
    List,
    Access {
        name: &'a str,
        mode: Option<&'a str>,
        dedicated: bool,
    },
}

impl<'a> Agent<'a> {
    fn command(self) -> Result<Command<'a>> {
        match self {
            Self::Invalid => Err(USAGE),
            Self::Database(db) => db.command(),
            Self::List => Ok(Command {
                name: "list",
                profile: None,
                database: None,
                op: Operation::List,
            }),
            Self::Access {
                name,
                mode,
                dedicated,
            } => {
                let access = match (mode, dedicated) {
                    (None, false) => None,
                    (Some("off"), false) => Some(Access::Off),
                    (Some("metadata"), false) => Some(Access::Metadata),
                    // The legacy flag never substitutes for terminal confirmation.
                    (Some("read"), _) => Some(Access::Read),
                    _ => return Err(USAGE),
                };
                if name.trim().is_empty() || name.starts_with('-') {
                    return Err(USAGE);
                }
                Ok(Command {
                    name: "access",
                    profile: Some(name),
                    database: None,
                    op: Operation::Access(access),
                })
            }
        }
    }
}

fn target(p: &Profile) -> Value {
    json!({"profile":p.name,"database":p.database,"environment":p.environment})
}

type OnStart<'a> = &'a mut dyn FnMut(Option<&Profile>) -> Result<()>;

#[derive(Default)]
pub(crate) struct Session<'a> {
    pub on_start: Option<OnStart<'a>>,
    pub cache: Option<&'a Cache>,
    pub refresh: bool,
    pub stop: CancellationToken,
    pub metrics: Option<Value>,
}

fn execute(
    cmd: Command<'_>,
    profiles: &Profiles,
    selected: Option<&Profile>,
    session: &mut Session<'_>,
) -> Result<Output> {
    if session.stop.is_cancelled() {
        return Err(Error::new("cancelled", "Request cancelled."));
    }
    let complete = |data| {
        Ok(Output {
            data,
            partial: false,
        })
    };
    match cmd.op {
        Operation::Collaborate(call) => complete(call(selected)?),
        Operation::List => {
            let mut visible = vec![];
            for (p, access) in policy::visible(&profiles.profiles)? {
                let mut entry = target(p);
                entry["access"] = access.label().into();
                visible.push(entry);
            }
            complete(Value::Array(visible))
        }
        Operation::Access(change) => {
            let p = selected.ok_or(policy::FORBIDDEN)?;
            if let Some(access) = change {
                policy::set(p, access)?;
            }
            complete(json!({"access":policy::access(p)?.label()}))
        }
        Operation::Discover(request) => {
            let p = selected.ok_or(policy::FORBIDDEN)?;
            if let Some(cache) = session.cache {
                let (out, stats) = cache.discover(
                    p,
                    cmd.database,
                    request,
                    session.refresh,
                    session.stop.clone(),
                )?;
                session.metrics = Some(stats);
                Ok(out)
            } else {
                agent::discover(p, cmd.database, request)
            }
        }
        Operation::Inspect(request) => agent::inspect(
            selected.ok_or(policy::FORBIDDEN)?,
            cmd.database,
            request,
            session.stop.clone(),
        ),
        Operation::Compare {
            target: other,
            budget,
        } => {
            let from = selected.ok_or(policy::FORBIDDEN)?;
            let to = profiles
                .profiles
                .iter()
                .find(|p| p.name == other)
                .ok_or(policy::FORBIDDEN)?;
            policy::audit("compare_target", Some(to), "requested")?;
            let result = agent::compare::run(from, cmd.database, to, budget, &session.stop);
            policy::audit("compare_target", Some(to), status(&result))?;
            let out = result?;
            let mut data = json!({"source":target(from),"target":target(to)});
            data["difference"] = out.data;
            Ok(Output {
                data,
                partial: out.partial,
            })
        }
        Operation::Sql {
            source,
            estimate,
            limits,
        } => {
            let p = selected.ok_or(policy::FORBIDDEN)?;
            policy::check(p, cmd.database, true)?;
            let sql = source.sql()?;
            query::run_cancellable(
                p,
                cmd.database,
                sql,
                estimate,
                limits,
                session.cache.map(|_| session.stop.clone()),
            )
        }
    }
}

fn status(result: &Result<Output>) -> &'static str {
    match result {
        Ok(out) if out.partial => "partial",
        Ok(_) => "complete",
        Err(e) => e.code,
    }
}

pub(crate) fn run(cmd: Command<'_>, mut session: Session<'_>) -> Result<Value> {
    let profiles = Profiles::load()
        .map_err(|_| Error::new("config_error", "Cannot load Radverk profiles."))?;
    let profile = cmd
        .profile
        .and_then(|name| profiles.profiles.iter().find(|p| p.name == name));
    let name = match cmd.op {
        Operation::Access(Some(Access::Read)) => "grant_read",
        Operation::Access(Some(Access::Metadata)) => "grant_metadata",
        Operation::Access(Some(Access::Off)) => "revoke",
        _ => cmd.name,
    };
    // Verify the audit destination before granting access or opening SQL.
    // Revocation must still work when the log is unavailable.
    if matches!(
        cmd.op,
        Operation::Access(Some(Access::Read | Access::Metadata))
            | Operation::Collaborate(_)
            | Operation::Sql { .. }
            | Operation::Discover(_)
            | Operation::Inspect(_)
            | Operation::Compare { .. }
    ) {
        policy::audit(name, profile, "requested")?;
    }
    let result = session
        .on_start
        .take()
        .map_or(Ok(()), |start| start(profile))
        .and_then(|()| execute(cmd, &profiles, profile, &mut session));
    policy::audit(name, profile, status(&result))?;
    let out = result?;
    let mut response =
        json!({"version":1,"ok":true,"target":profile.map(target),"partial":out.partial});
    response["data"] = out.data;
    if let Some(metrics) = session.metrics {
        response["cache"] = metrics;
    }
    Ok(response)
}

pub(crate) fn error_response(error: Error) -> Value {
    json!({"version":1,"ok":false,"error":error})
}

fn exit_code(code: &str) -> u8 {
    match code {
        "invalid_input" | "ambiguous" | "not_found" => 2,
        "authentication" | "forbidden" | "permission_denied" => 3,
        "timeout" => 4,
        "cancelled" => 130,
        _ => 1,
    }
}

pub(crate) fn dispatch(agent: Agent<'_>) -> io::Result<u8> {
    let profile = matches!(agent, Agent::List | Agent::Access { .. });
    let command = agent.command();
    let context = matches!(&command, Ok(cmd) if cmd.name == "context");
    let result = command.and_then(|cmd| run(cmd, Session::default()));
    let mut writer = crate::cli::command_output()?;
    let (code, response) = match result {
        Ok(response) => {
            if context && let Some(text) = response["data"].as_str() {
                let status = if response["partial"] == true {
                    "partial"
                } else {
                    "complete"
                };
                writeln!(writer, "{} · {status}\n{text}", response["target"])?;
                return Ok(0);
            }
            (0, response)
        }
        Err(error) => (exit_code(error.code), error_response(error)),
    };
    let write = || -> io::Result<()> {
        let mut buffer = io::BufWriter::new(writer);
        serde_json::to_writer(&mut buffer, &response)?;
        writeln!(buffer)?;
        buffer.flush()
    };
    if let Err(error) = write()
        && !(profile && error.kind() == io::ErrorKind::BrokenPipe)
    {
        return Err(error);
    }
    Ok(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_input_removes_one_leading_mark_before_sql_validation() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("input.sql");
        let read = || Input::File(path.to_str().unwrap()).sql();
        let sql = "SELECT N'\u{feff}' AS v;\r\n";
        std::fs::write(&path, format!("\u{feff}{sql}")).unwrap();
        assert_eq!(read().unwrap(), sql);
        std::fs::write(&path, "\u{feff}  ").unwrap();
        assert!(read().is_err());
        std::fs::write(&path, format!("\u{feff}{}", "x".repeat(MAX_SQL))).unwrap();
        assert!(read().is_err());
    }

    #[test]
    fn legacy_launch_syntax_stays_in_the_tui_parser() {
        for args in [
            &["profile", "list"][..],
            &["query"],
            &["query", "report.SQL", "--local-history"],
            &["context", "-d", "Billing"],
            &["explain", "--file", "report.sql"],
            &["describe", "lab.sqlproj"],
            &["--profile", "query", "--file", "report.sql"],
        ] {
            let args = args.iter().map(|s| s.to_string()).collect::<Vec<_>>();
            assert!(!is_agent(&args));
        }
        let args = ["query", "--file", "report.sql", "--profile", "query"].map(String::from);
        assert!(is_agent(&args));
    }
}
