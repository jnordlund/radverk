//! Non-interactive commands. Keep profile launches and the TUI parser separate.
use radverk::{
    agent::{
        self, Error, Output, Result,
        metadata::Request,
        policy::{self, Access},
        query,
    },
    storage::{Profile, Profiles},
};
use serde_json::{Value, json};
use std::{
    io::{self, IsTerminal, Read, Write},
    time::Duration,
};

const USAGE: Error = Error::new(
    "invalid_input",
    "Check arguments with radverk --help. Database commands require --profile NAME.",
);
const MAX_SQL: usize = 1024 * 1024;

enum Operation<'a> {
    List,
    Access(Option<Access>),
    Discover(Request<'a>),
    Sql {
        source: Input<'a>,
        estimate: bool,
        limits: query::Limits,
    },
}

enum Input<'a> {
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

struct Command<'a> {
    name: &'static str,
    profile: Option<&'a str>,
    database: Option<&'a str>,
    op: Operation<'a>,
}

fn select(args: &[String]) -> Option<(&'static str, &[String])> {
    let (cmd, rest) = args.split_first()?;
    if cmd == "profile" {
        return match rest.split_first()? {
            (sub, tail) if sub == "list" && tail.iter().any(|a| a == "--json") => {
                Some(("list", tail))
            }
            (sub, tail) if sub == "access" => Some(("access", tail)),
            _ => None,
        };
    }
    // A profile may itself be named "query" etc. Preserve positional launches,
    // including the existing -d, --file and --local-history forms.
    if rest.is_empty()
        || (!rest
            .iter()
            .any(|s| matches!(s.as_str(), "--profile" | "--json"))
            && (matches!(
                rest[0].as_str(),
                "-d" | "--local-history" | "--session-only" | "--file"
            ) || crate::cli::is_document(&rest[0])))
    {
        return None;
    }
    Some((
        match cmd.as_str() {
            "schema" => "schema",
            "describe" => "describe",
            "relations" => "relations",
            "context" => "context",
            "query" => "query",
            "explain" => "explain",
            _ => return None,
        },
        rest,
    ))
}

fn parse<'a>(name: &'static str, args: &'a [String]) -> Result<Command<'a>> {
    let mut profile = None;
    let mut database = None;
    let mut json = false;
    let mut budget = None;
    let mut between = None;
    let mut rows = None;
    let mut bytes = None;
    let mut seconds = None;
    let mut summary = false;
    let mut source = None;
    let mut dedicated = false;
    let mut positional = vec![];
    let sql = matches!(name, "query" | "explain");
    let db = !matches!(name, "list" | "access");
    let mut args = args.iter().map(String::as_str);
    while let Some(arg) = args.next() {
        let mut value = || {
            args.next()
                .filter(|s| !s.is_empty() && !s.starts_with('-'))
                .ok_or(USAGE)
        };
        let mut number = |min, max| {
            value()?
                .parse::<usize>()
                .ok()
                .filter(|n| (min..=max).contains(n))
                .ok_or(USAGE)
        };
        match arg {
            "--profile" if db && profile.is_none() => profile = Some(value()?),
            "-d" | "--database" if db && database.is_none() => database = Some(value()?),
            "--json" if !json => json = true,
            "--between" if name == "context" && between.is_none() => {
                between = Some((value()?, value()?))
            }
            "--budget" if name == "context" && budget.is_none() => {
                budget = Some(number(2, 1_048_576)?)
            }
            "--file" if sql && source.is_none() => source = Some(Input::File(value()?)),
            "--stdin" if sql && source.is_none() => source = Some(Input::Stdin),
            "--limit" if sql && rows.is_none() => rows = Some(number(1, 10_000)?),
            "--max-bytes" if sql && bytes.is_none() => bytes = Some(number(1, 16_777_216)?),
            "--timeout" if sql && seconds.is_none() => seconds = Some(number(1, 120)?),
            "--summary" if sql && !summary => summary = true,
            "--dedicated-reader" if name == "access" && !dedicated => dedicated = true,
            _ if arg.starts_with('-') || arg.trim().is_empty() => return Err(USAGE),
            _ => positional.push(arg),
        }
    }
    if db && profile.is_none() {
        return Err(USAGE);
    }
    let op = match (name, positional.as_slice()) {
        ("list", []) => Operation::List,
        ("access", [p, mode @ ..]) => {
            profile = Some(*p);
            Operation::Access(match (mode, dedicated) {
                ([], false) => None,
                (["off"], false) => Some(Access::Off),
                (["metadata"], false) => Some(Access::Metadata),
                (["read"], true) => Some(Access::Read),
                (["read"], false) => {
                    return Err(Error::new(
                        "invalid_input",
                        "Confirm a dedicated, restricted SQL login with --dedicated-reader.",
                    ));
                }
                _ => return Err(USAGE),
            })
        }
        ("schema", ["search", term]) => Operation::Discover(Request::Search(term)),
        ("describe", [object]) => Operation::Discover(Request::Describe(object)),
        ("relations", [object]) => Operation::Discover(Request::Relations(object)),
        ("context", terms) if terms.len() == 1 || (terms.is_empty() && between.is_some()) => {
            Operation::Discover(Request::Context {
                terms: terms.first().copied().unwrap_or_default(),
                between,
                budget: budget.unwrap_or(4096),
                text: !json,
            })
        }
        (_, args) if sql => Operation::Sql {
            source: match (source, args) {
                (Some(s), []) => s,
                (None, [s]) => Input::Inline(s),
                _ => return Err(USAGE),
            },
            estimate: name == "explain",
            limits: query::Limits {
                rows: rows.unwrap_or(100),
                bytes: bytes.unwrap_or(1_048_576),
                timeout: Duration::from_secs(seconds.unwrap_or(15) as u64),
                summary,
            },
        },
        _ => return Err(USAGE),
    };
    Ok(Command {
        name,
        profile,
        database,
        op,
    })
}

fn target(p: &Profile) -> Value {
    json!({"profile":p.name,"database":p.database,"environment":p.environment})
}

fn execute(cmd: Command<'_>, profiles: &Profiles, selected: Option<&Profile>) -> Result<Output> {
    let complete = |data| {
        Ok(Output {
            data,
            partial: false,
        })
    };
    match cmd.op {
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
            agent::discover(p, cmd.database, request)
        }
        Operation::Sql {
            source,
            estimate,
            limits,
        } => {
            let p = selected.ok_or(policy::FORBIDDEN)?;
            policy::check(p, cmd.database, true)?;
            let sql = source.sql()?;
            query::run(p, cmd.database, sql, estimate, limits)
        }
    }
}

fn run(cmd: Command<'_>) -> Result<(Option<Value>, Output)> {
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
            | Operation::Sql { .. }
            | Operation::Discover(_)
    ) {
        policy::audit(name, profile, "requested")?;
    }
    let result = execute(cmd, &profiles, profile);
    let status = match &result {
        Ok(out) if out.partial => "partial",
        Ok(_) => "complete",
        Err(e) => e.code,
    };
    policy::audit(name, profile, status)?;
    Ok((profile.map(target), result?))
}

fn exit_code(code: &str) -> i32 {
    match code {
        "invalid_input" | "ambiguous" | "not_found" => 2,
        "authentication" | "forbidden" | "permission_denied" => 3,
        "timeout" => 4,
        "cancelled" => 130,
        _ => 1,
    }
}

pub fn dispatch(args: &[String]) -> io::Result<Option<i32>> {
    let Some((name, tail)) = select(args) else {
        return Ok(None);
    };
    let result = parse(name, tail).and_then(run);
    let mut writer = io::stdout().lock();
    let (code, response) = match result {
        Ok((target, Output { data, partial })) => {
            if let Value::String(text) = &data
                && name == "context"
            {
                let status = if partial { "partial" } else { "complete" };
                writeln!(writer, "{} · {status}\n{text}", target.unwrap_or_default())?;
                return Ok(Some(0));
            }
            let mut response = json!({"version":1,"ok":true,"target":target,"partial":partial});
            response["data"] = data;
            (0, response)
        }
        Err(error) => (
            exit_code(error.code),
            json!({"version":1,"ok":false,"error":error}),
        ),
    };
    let mut buffer = io::BufWriter::new(writer);
    serde_json::to_writer(&mut buffer, &response)?;
    writeln!(buffer)?;
    buffer.flush()?;
    Ok(Some(code))
}

#[cfg(test)]
mod tests {
    use super::*;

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
            assert!(select(&args).is_none());
        }
        let args = ["query", "--file", "report.sql", "--profile", "query"].map(String::from);
        assert_eq!(select(&args).unwrap().0, "query");
    }
}
