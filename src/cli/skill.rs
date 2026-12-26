//! Manage only bundled files. Never take paths from an installed manifest.
use super::{args::VERSION, print_info};
use clap::{Args, Subcommand, ValueEnum};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    env, fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

const INSTRUCTIONS: &str = include_str!("../../.agents/skills/radverk/SKILL.md");
pub(crate) const REX_GUIDE: &str = include_str!("../../.agents/skills/radverk/references/rex.md");
const MCP_CLI_GUIDE: &str = include_str!("../../.agents/skills/radverk/references/mcp-cli.md");
// Earlier installations managed just the entry point and Codex metadata.
const LEGACY_COUNT: usize = 2;
const FILES: [(&str, &str); 4] = [
    ("SKILL.md", INSTRUCTIONS),
    (
        "agents/openai.yaml",
        include_str!("../../.agents/skills/radverk/agents/openai.yaml"),
    ),
    ("references/mcp-cli.md", MCP_CLI_GUIDE),
    ("references/rex.md", REX_GUIDE),
];
const MANIFEST: &str = ".radverk-skill.json";

#[derive(Subcommand)]
pub(super) enum Command {
    /// Install or update one copy (default: ~/.agents/skills/radverk)
    Install(Target),
    /// Update existing copies in both user and project locations, or select one target
    Upgrade {
        #[command(flatten)]
        target: Target,
        /// Replace local edits to managed files
        #[arg(long)]
        force: bool,
    },
    /// Compare all standard locations or one target with this executable
    Status(Target),
    /// Remove one unmodified managed copy (default: ~/.agents/skills/radverk)
    Remove(Target),
    /// Write the matching Rex Lua plugin to stdout without changing Rex settings
    RexPlugin {
        /// Use this executable's absolute path instead of the Rex server's PATH
        #[arg(long)]
        pin_executable: bool,
    },
    /// Write the bundled SKILL.md to stdout
    Print {
        #[arg(long)]
        json: bool,
    },
    /// Show the MCP and CLI guide for this version without connecting
    Guide {
        /// Show the guide for an active Rex or compatible block session instead
        #[arg(long)]
        blocks: bool,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum Harness {
    Agents,
    Claude,
}

#[derive(Args)]
pub(super) struct Target {
    /// Use your home directory (default for install and remove)
    #[arg(long, conflicts_with = "project")]
    user: bool,
    /// Use the current directory
    #[arg(long)]
    project: bool,
    /// Choose .agents/skills (default) or .claude/skills
    #[arg(long)]
    harness: Option<Harness>,
    /// Use PATH/radverk instead of a standard location
    #[arg(long, value_name = "PATH", conflicts_with_all = ["user", "project", "harness"])]
    dir: Option<PathBuf>,
    /// Report results as JSON
    #[arg(long)]
    json: bool,
}

impl Target {
    fn paths(&self, scan: bool) -> io::Result<Vec<PathBuf>> {
        if let Some(dir) = &self.dir {
            let parent = radverk::expand_home(dir.clone())?;
            return Ok(vec![std::path::absolute(parent)?.join("radverk")]);
        }
        let all = scan && !self.user && !self.project && self.harness.is_none();
        let mut roots = vec![];
        if !self.project {
            roots.push(radverk::expand_home("~".into())?);
        }
        if all || self.project {
            roots.push(env::current_dir()?);
        }
        roots.dedup();
        let mut paths = Vec::new();
        for root in roots {
            if all || !matches!(self.harness, Some(Harness::Claude)) {
                paths.push(root.join(".agents/skills/radverk"));
            }
            if all || matches!(self.harness, Some(Harness::Claude)) {
                paths.push(root.join(".claude/skills/radverk"));
            }
        }
        Ok(paths)
    }
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Manifest {
    version: String,
    files: BTreeMap<String, String>,
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

impl Manifest {
    fn bundled() -> Self {
        Self {
            version: VERSION.into(),
            files: FILES
                .iter()
                .map(|(name, body)| (name.to_string(), digest(body.as_bytes())))
                .collect(),
        }
    }

    fn read(path: &Path) -> io::Result<Self> {
        // The current project may contain an arbitrary file at this location.
        let mut bytes = Vec::new();
        fs::File::open(path)?.take(8193).read_to_end(&mut bytes)?;
        if bytes.len() > 8192 {
            return Err(io::Error::other("Oversized Radverk skill manifest."));
        }
        let manifest: Self = serde_json::from_slice(&bytes)
            .map_err(|_| io::Error::other("Invalid Radverk skill manifest."))?;
        if manifest.version.is_empty()
            || manifest.version.chars().any(char::is_control)
            || ![LEGACY_COUNT, FILES.len()].contains(&manifest.files.len())
            || !FILES[..manifest.files.len()].iter().all(|(name, _)| {
                manifest.files.get(*name).is_some_and(|hash| {
                    hash.len() == 64 && hash.bytes().all(|c| c.is_ascii_hexdigit())
                })
            })
        {
            return Err(io::Error::other("Invalid Radverk skill manifest."));
        }
        Ok(manifest)
    }
}

#[derive(Serialize)]
struct Report {
    path: String,
    status: &'static str,
    installed_version: Option<String>,
    modified: Vec<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

fn print_document(text: &str, json: bool) -> io::Result<u8> {
    if json {
        print_info(&serde_json::json!({"version": VERSION, "instructions": text}).to_string())?;
    } else {
        print_info(text.strip_suffix('\n').unwrap_or(text))?;
    }
    Ok(0)
}

pub(super) fn run(command: Command) -> io::Result<u8> {
    let target = match &command {
        Command::RexPlugin { pin_executable } => {
            let plugin = include_str!("../../scripts/rex/radverk.lua");
            if !pin_executable {
                return print_document(plugin, false);
            }
            let path = env::current_exe()?;
            let path = path
                .to_str()
                .filter(|s| !s.contains(char::is_control))
                .ok_or_else(|| io::Error::other("Expected a printable UTF-8 executable path."))?;
            let escaped = path.replace('\\', "\\\\").replace('"', "\\\"");
            let plugin = plugin.replacen(
                r#"local executable = "radverk""#,
                &format!(r#"local executable = "{escaped}""#),
                1,
            );
            return print_document(&plugin, false);
        }
        Command::Print { json } => return print_document(INSTRUCTIONS, *json),
        Command::Guide { blocks, json } => {
            return print_document(if *blocks { REX_GUIDE } else { MCP_CLI_GUIDE }, *json);
        }
        Command::Install(t)
        | Command::Upgrade { target: t, .. }
        | Command::Status(t)
        | Command::Remove(t) => t,
    };
    let paths = target.paths(matches!(
        command,
        Command::Upgrade { .. } | Command::Status(_)
    ))?;
    let multiple = paths.len() > 1;
    let bundle = Manifest::bundled();
    let mut reports = Vec::new();
    for path in paths {
        let mut report = Report {
            path: path.display().to_string(),
            status: "error",
            installed_version: None,
            modified: vec![],
            error: None,
        };
        match manage(
            &command,
            &path,
            &mut report,
            &bundle,
            multiple,
            target.dir.is_some(),
        ) {
            Ok(status) => report.status = status,
            Err(e) => report.error = Some(e.to_string()),
        }
        reports.push(report);
    }
    let failed = reports.iter().any(|r| r.error.is_some());
    if target.json {
        print_info(
            &serde_json::json!({"bundled_version": VERSION, "installations": reports}).to_string(),
        )?;
    } else {
        if matches!(command, Command::Status(_)) {
            print_info(&format!("Bundled skill {VERSION}"))?;
        }
        let upgrading = matches!(command, Command::Upgrade { .. });
        if upgrading && !failed && reports.iter().all(|r| r.installed_version.is_none()) {
            print_info("No managed skill found. Run `radverk skill install` to install one.")?;
        }
        for report in reports {
            let path = report.path.escape_debug();
            if let Some(error) = report.error {
                eprintln!("{path}: {error}");
                continue;
            }
            if upgrading && multiple && report.status == "not installed" {
                continue;
            }
            let mut line = format!("{path}: {}", report.status);
            if let Some(version) = report.installed_version {
                line.push_str(&format!(" {version}"));
            }
            if !report.modified.is_empty() {
                line.push_str(&format!(" [{}]", report.modified.join(", ")));
            }
            print_info(&line)?;
        }
    }
    Ok(u8::from(failed))
}

// symlink_metadata also sees dangling links. Reject special files before opening them.
fn exists(path: &Path, directory: bool) -> io::Result<bool> {
    match path.symlink_metadata() {
        Ok(meta) if (directory && meta.is_dir()) || (!directory && meta.is_file()) => Ok(true),
        Ok(_) => Err(io::Error::other(format!(
            "Refusing linked or unexpected file type at {path:?}."
        ))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

fn manage(
    command: &Command,
    path: &Path,
    report: &mut Report,
    bundle: &Manifest,
    multiple: bool,
    custom: bool,
) -> io::Result<&'static str> {
    let parent = path.parent().unwrap();
    if !custom {
        exists(parent.parent().unwrap(), true)?;
    }
    exists(parent, true)?;
    if !exists(path, true)? {
        if !matches!(command, Command::Install(_)) {
            return Ok("not installed");
        }
        fs::create_dir_all(parent)?;
        let stage = tempfile::tempdir_in(parent)?;
        write_bundle(stage.path(), bundle)?;
        fs::rename(stage.path(), path)?;
        report.installed_version = Some(VERSION.into());
        return Ok("installed");
    }

    let manifest = path.join(MANIFEST);
    if !exists(&manifest, false)? {
        if multiple || matches!(command, Command::Status(_)) {
            return Ok("unmanaged");
        }
        return Err(io::Error::other(
            "Unmanaged directory. Move it aside before installing.",
        ));
    }
    let _lock = if matches!(command, Command::Status(_)) {
        None
    } else {
        Some(radverk::storage::lock_replacement(
            &manifest,
            "Skill installation changed or is busy.",
        )?)
    };
    let installed = Manifest::read(&manifest)?;
    report.installed_version = Some(installed.version.clone());
    exists(&path.join("agents"), true)?;
    let legacy = installed.files.len() == LEGACY_COUNT;
    if !legacy || !matches!(command, Command::Remove(_)) {
        exists(&path.join("references"), true)?;
    }
    for &(name, _) in &FILES[..installed.files.len()] {
        let file = path.join(name);
        let mut hash = Sha256::new();
        let present = exists(&file, false)?;
        if present {
            io::copy(&mut fs::File::open(file)?, &mut hash)?;
        }
        if !present || format!("{:x}", hash.finalize()) != installed.files[name] {
            report.modified.push(name);
        }
    }
    if !report.modified.is_empty() {
        if matches!(command, Command::Status(_)) {
            return Ok("modified");
        }
        if !matches!(command, Command::Upgrade { force: true, .. }) {
            return Err(io::Error::other(format!(
                "Modified or missing: {}. Back up edits before using upgrade --force.",
                report.modified.join(", ")
            )));
        }
    }
    if matches!(command, Command::Remove(_)) {
        for &(name, _) in &FILES[..installed.files.len()] {
            fs::remove_file(path.join(name))?;
        }
        fs::remove_file(manifest)?;
        let mut dirs = vec![path.join("agents")];
        if !legacy {
            dirs.push(path.join("references"));
        }
        dirs.push(path.to_owned());
        for dir in dirs {
            if let Err(e) = fs::remove_dir(dir)
                && e.kind() != io::ErrorKind::DirectoryNotEmpty
            {
                return Err(e);
            }
        }
        report.installed_version = None;
        return Ok("removed");
    }
    if installed == *bundle && report.modified.is_empty() {
        return Ok("current");
    }
    if matches!(command, Command::Status(_)) {
        return Ok("outdated");
    }
    if legacy {
        // Even --force only replaces files owned by this installation.
        for &(name, _) in &FILES[LEGACY_COUNT..] {
            if exists(&path.join(name), false)? {
                return Err(io::Error::other(format!(
                    "Unmanaged {name}. Move it aside before upgrading."
                )));
            }
        }
    }
    write_bundle(path, bundle)?;
    report.installed_version = Some(VERSION.into());
    Ok("updated")
}

fn write_bundle(path: &Path, bundle: &Manifest) -> io::Result<()> {
    fs::create_dir_all(path.join("agents"))?;
    fs::create_dir_all(path.join("references"))?;
    let manifest = serde_json::to_string_pretty(bundle)?;
    // Prepare all files before replacing any. Publish the manifest last.
    let mut staged = Vec::new();
    for (name, body) in FILES.into_iter().chain([(MANIFEST, manifest.as_str())]) {
        let destination = path.join(name);
        let mut temp = tempfile::NamedTempFile::new_in(destination.parent().unwrap())?;
        temp.write_all(body.as_bytes())?;
        staged.push((temp, destination));
    }
    for (temp, destination) in staged {
        temp.persist(destination)?;
    }
    Ok(())
}
