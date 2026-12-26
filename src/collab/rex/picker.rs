//! All Rex subprocesses run off the UI thread, with fixed commands and no shell.
mod codex;
use super::{Endpoint, Hub, Process, Route, start};
use crate::collab::{Client, MAX_CLIENTS, panel::Page, wire::Peer};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use tokio::sync::{
    mpsc::Sender,
    oneshot::{self, error::TryRecvError},
};
use uuid::Uuid;

type Result<T> = std::result::Result<T, &'static str>;
const FAILED: &str = "Rex unavailable. Check your local server and plugin, then press 4.";
const STALE: &str = "The agent changed or exited. Press 4 to refresh.";

#[derive(Clone)]
pub(in crate::collab) struct Candidate {
    pub(super) process: Process,
    path: PathBuf,
    block: String,
    pub(super) name: &'static str,
    location: String,
}

#[derive(Deserialize)]
struct Terminal {
    block: String,
    window: String,
    label: String,
    path: PathBuf,
    pid: u32,
}

#[derive(Deserialize)]
struct Scan {
    agents: Vec<Terminal>,
    occupied: bool,
}

fn block_id(id: &str) -> bool {
    id.strip_prefix("block:")
        .is_some_and(|s| s.len() == 36 && Uuid::parse_str(s).is_ok())
}

fn executable(name: &str) -> Option<PathBuf> {
    env::split_paths(&env::var_os("PATH")?)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(name))
        .find(|path| path.is_file())
}

pub(super) fn agent_binary(path: &Path) -> Option<&'static str> {
    match path.file_name()?.to_str()? {
        "codex" => Some("codex"),
        "claude" => Some("claude"),
        _ if path.parent()?.ends_with("claude/versions") => Some("claude"),
        _ => None,
    }
}

fn identify(terminal: Terminal) -> Option<Candidate> {
    if !block_id(&terminal.block) {
        return None;
    }
    // A block label, process title or executable basename alone is insufficient.
    // Native Claude installations link "claude" to a versioned executable.
    let binary = agent_binary(&terminal.path)?;
    let name = match binary {
        "codex" => "Codex",
        "claude" => "Claude Code",
        _ => return None,
    };
    if fs::canonicalize(executable(binary)?).ok()? != terminal.path {
        return None;
    }
    let (process, _) = Process::lookup(terminal.pid)?;
    if process.path()? != terminal.path || !process.alive() {
        return None;
    }
    let suffix = terminal.block.rsplit('-').next()?;
    let location = format!("Pane {suffix} · {} · {}", terminal.window, terminal.label).replace(
        |c: char| c.is_control() || crate::collab::proposal::hidden(c),
        "�",
    );
    Some(Candidate {
        process,
        path: terminal.path,
        block: terminal.block,
        name,
        location,
    })
}

#[derive(Clone)]
pub(super) struct Destination {
    block: String,
    label: String,
}

pub(super) fn available() -> bool {
    Rex::local().is_ok()
}

#[derive(Clone)]
struct Rex {
    binary: PathBuf,
    anchor: String,
}

impl Rex {
    fn local() -> Result<Self> {
        let anchor = env::var("REX_BLOCK").map_err(|_| FAILED)?;
        let binary = PathBuf::from(env::var_os("REX_BIN_DIR").ok_or(FAILED)?).join("rex");
        let server = env::var("REX_SERVER").unwrap_or_default();
        if !block_id(&anchor)
            || !binary.is_absolute()
            || !(server.is_empty()
                || server.starts_with("unix:///")
                || server
                    .strip_prefix("unix:/")
                    .is_some_and(|s| !s.starts_with('/') && !s.is_empty()))
        {
            return Err(FAILED);
        }
        Ok(Self { binary, anchor })
    }

    fn command(&self) -> Command {
        let mut cmd = Command::new(&self.binary);
        cmd.env_remove("RADVERK_REX_DEMO")
            .args(["--autostart=false", "--timeout", "3s"])
            .stderr(Stdio::null());
        cmd
    }

    fn lua(&self, script: &str, args: &[&str]) -> Result<Value> {
        let output = self
            .command()
            .args(["do", "-s", &self.anchor, "-e", script])
            .args(args)
            .output()
            .map_err(|_| FAILED)?;
        if !output.status.success() {
            return Err(FAILED);
        }
        serde_json::from_slice(&output.stdout).map_err(|_| FAILED)
    }

    fn scan(&self, destination: Option<&Destination>) -> Result<(Vec<Candidate>, bool)> {
        let anchor = format!("anchor={}", self.anchor);
        let mut args = vec![anchor.as_str()];
        let (block, label);
        if let Some(api) = destination {
            block = format!("target={}", api.block);
            label = format!("label={}", api.label);
            args.extend([block.as_str(), label.as_str()]);
        }
        let value = self.lua(include_str!("discover.lua"), &args)?;
        let scan: Scan = serde_json::from_value(value).map_err(|_| FAILED)?;
        Ok((unique_agents(scan.agents), scan.occupied))
    }

    fn new_codex(&self, api: &Destination, profiles: &codex::Profiles) -> Result<Candidate> {
        let codex = executable("codex").ok_or("Put Codex CLI on PATH first.")?;
        let identity = self
            .command()
            .args(["whoami", "--json"])
            .output()
            .map_err(|_| FAILED)?;
        if !identity.status.success() {
            return Err(FAILED);
        }
        let info: Value = serde_json::from_slice(&identity.stdout).map_err(|_| FAILED)?;
        let profile = codex::Profile::new(
            info["endpoint"].as_str().ok_or(FAILED)?,
            &self.binary,
            &api.block,
        )?;
        let mut home = std::ffi::OsString::from("CODEX_HOME=");
        home.push(&profile.home);
        let output = self
            .command()
            .args([
                "split",
                "-b",
                &self.anchor,
                "--focus=false",
                "--shell=none",
                "--env",
                "PATH",
                "--env",
                &format!("RADVERK_BLOCK={}", api.block),
                "--env",
                &format!("REX_SERVER={}", profile.server),
                "--env",
            ])
            .arg(home)
            .args(["--label", "Codex", "--json", "--"])
            .arg(codex)
            .args([
                "--no-daemon",
                "--profile",
                &profile.name,
                #[cfg(target_os = "macos")]
                "--enable",
                #[cfg(target_os = "macos")]
                "network_proxy",
                "--strict-config",
            ])
            .output()
            .map_err(|_| FAILED)?;
        if !output.status.success() {
            return Err(FAILED);
        }
        let reply: Value = serde_json::from_slice(&output.stdout).map_err(|_| FAILED)?;
        let [block] = reply["block_ids"].as_array().ok_or(FAILED)?.as_slice() else {
            return Err(FAILED);
        };
        let block = block.as_str().filter(|id| block_id(id)).ok_or(FAILED)?;
        for _ in 0..10 {
            if let Some(agent) = self
                .scan(Some(api))?
                .0
                .into_iter()
                .find(|a| a.block == block && a.name == "Codex")
            {
                profiles.retain(profile, agent.process);
                return Ok(agent);
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        Err("Codex failed to start. Check its profile and version (0.180.0 tested).")
    }

    fn open(&self, occupied: bool) -> Result<Bridge> {
        let label = if occupied {
            format!("radverk-{}", &Uuid::new_v4().simple().to_string()[..8])
        } else {
            "radverk".to_string()
        };
        let api = self.lua(
            r#"return assert(rex.session.new_block{flavor="dev.radverk.share",label=rex.args.label})"#,
            &[&format!("label={label}")])?;
        let block = api["block_id"]
            .as_str()
            .filter(|id| block_id(id) && *id != self.anchor)
            .ok_or(FAILED)?
            .to_owned();
        let owner = Owner {
            rex: self.clone(),
            block: block.clone(),
        };
        let destination = Destination { block, label };
        self.scan(Some(&destination))?;
        let id = Uuid::new_v4().simple().to_string();
        let key = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        let (sender, endpoint) = start(&id, super::digest(&key)).map_err(|_| FAILED)?;
        let mut command = owner.rex.command();
        let mut child = command
            .args(["block", "call", "-b", &owner.block, "attach", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|_| FAILED)?;
        let sent = child
            .stdin
            .take()
            .unwrap()
            .write_all(json!({"key":key,"id":id}).to_string().as_bytes());
        let output = child.wait_with_output().map_err(|_| FAILED)?;
        if sent.is_err() || !output.status.success() {
            return Err(FAILED);
        }
        let reply: Value = serde_json::from_slice(&output.stdout).map_err(|_| FAILED)?;
        if reply["error"] == "bridge_unavailable" {
            return Err("Rex bridge unavailable. Check the plugin and Radverk executable.");
        }
        if reply["attached"] != true {
            return Err(FAILED);
        }
        Ok(Bridge {
            sender,
            destination,
            _owner: owner,
            _endpoint: endpoint,
        })
    }
}

// Only ever close the detached block created by this workspace.
struct Owner {
    rex: Rex,
    block: String,
}
impl Drop for Owner {
    fn drop(&mut self) {
        let mut command = self.rex.command();
        command
            .args(["block", "close", "-s", &self.rex.anchor, &self.block])
            .stdin(Stdio::null())
            .stdout(Stdio::null());
        let _ = std::thread::Builder::new().spawn(move || command.status());
    }
}

pub(super) struct Bridge {
    pub(super) sender: Sender<Route>,
    pub(super) destination: Destination,
    _owner: Owner,
    _endpoint: Endpoint,
}

enum Update {
    List(Vec<Candidate>),
    Connected(Candidate, Option<Box<Bridge>>),
}

#[derive(Default)]
pub(in crate::collab) struct Picker {
    pub(in crate::collab) agents: Vec<Candidate>,
    pub(super) bridge: Option<Bridge>,
    profiles: codex::Profiles,
    job: Option<oneshot::Receiver<Result<Update>>>,
}

impl Picker {
    pub(in crate::collab) fn cancel(&mut self) {
        self.job = None
    }
    pub(in crate::collab) fn destination(&self) -> Option<(&str, &str)> {
        let api = &self.bridge.as_ref()?.destination;
        Some((&api.label, &api.block))
    }

    pub(in crate::collab) fn release(&mut self) {
        if self.bridge.take().is_some() {
            self.cancel();
        }
    }

    pub(in crate::collab) fn busy(&self) -> bool {
        self.job.is_some()
    }

    fn run(
        &mut self,
        work: impl FnOnce(&oneshot::Sender<Result<Update>>) -> Result<Update> + Send + 'static,
    ) {
        let (tx, rx) = oneshot::channel();
        self.job = Some(rx);
        std::thread::spawn(move || {
            let result = work(&tx);
            let _ = tx.send(result);
        });
    }

    pub(in crate::collab) fn refresh(&mut self) {
        self.agents.clear();
        self.run(|_| Ok(Update::List(Rex::local()?.scan(None)?.0)));
    }

    pub(in crate::collab) fn rows(&self, clients: &[Client]) -> Vec<(String, String)> {
        self.agents
            .iter()
            .map(|agent| {
                let state = match agent.connected(clients) {
                    Some(i) => format!("Connected · #{}", clients[i].number),
                    None if !agent.alive() => "Exited · 4 Refresh".to_string(),
                    None => "Available".to_string(),
                };
                (
                    format!("{} · PID {} · {state}", agent.name, agent.process.pid),
                    agent.location.clone(),
                )
            })
            .collect()
    }
}

// Do not choose an arbitrary pane if Rex reports the same PID twice, or
// choose an arbitrary process if a pane changed during discovery.
fn unique_agents(rows: Vec<Terminal>) -> Vec<Candidate> {
    let mut pids = std::collections::HashMap::new();
    let mut blocks = std::collections::HashMap::new();
    for row in &rows {
        *pids.entry(row.pid).or_insert(0) += 1;
        *blocks.entry(row.block.clone()).or_insert(0) += 1;
    }
    rows.into_iter()
        .filter(|r| pids[&r.pid] == 1 && blocks[&r.block] == 1)
        .filter_map(identify)
        .collect()
}

impl Candidate {
    pub(in crate::collab) fn technical_label(&self) -> String {
        format!("PID {} · Block {}", self.process.pid, self.block)
    }

    #[cfg(test)]
    pub(super) fn fixture(name: &'static str, process: Process) -> Self {
        Self {
            process,
            path: process.path().unwrap(),
            name,
            block: "block:fixture".into(),
            location: "test".into(),
        }
    }

    pub(super) fn alive(&self) -> bool {
        self.process.alive() && self.process.path().as_ref() == Some(&self.path)
    }

    pub(super) fn verify(&self, destination: &Destination) -> bool {
        Rex::local()
            .and_then(|rex| rex.scan(Some(destination)))
            .is_ok_and(|(agents, _)| self.still_present(&agents))
    }

    fn still_present(&self, agents: &[Self]) -> bool {
        agents.iter().any(|other| {
            other.process == self.process
                && other.path == self.path
                && other.block == self.block
                && other.name == self.name
        })
    }

    fn connected(&self, clients: &[Client]) -> Option<usize> {
        clients
            .iter()
            .position(|c| c.rex.as_ref().is_some_and(|a| a.process == self.process))
    }
}

impl Hub {
    pub(super) fn add_candidate(&mut self, peer: Peer, agent: Candidate) {
        let pane = agent.block.rsplit('-').next().unwrap_or(&agent.block);
        self.add_client(
            peer,
            format!(
                "Rex {} · PID {} · Pane {pane}",
                agent.name, agent.process.pid
            ),
        );
        self.clients.last_mut().unwrap().rex = Some(agent);
    }

    pub(in crate::collab) fn choose_rex(
        &mut self,
        index: Option<usize>,
        sources: &[crate::workspace::Source],
        tab: &crate::app::Tab,
    ) {
        if self.access.is_some() || self.rex.busy() {
            return;
        }
        let selected = match index {
            Some(i) => {
                let Some(agent) = self.rex.agents.get(i).cloned() else {
                    return;
                };
                if let Some(i) = agent.connected(&self.clients) {
                    self.panel.page(Page::Sessions, i + 1);
                    self.begin_access(i, sources, tab, false);
                    return;
                }
                Some(agent)
            }
            None => None,
        };
        if self.clients.len() >= MAX_CLIENTS {
            self.panel.message = "Disconnect a session first.".into();
            return;
        }
        let current = self
            .rex
            .bridge
            .as_ref()
            .filter(|b| !b.sender.is_closed())
            .map(|b| b.destination.clone());
        let profiles = self.rex.profiles.clone();
        self.rex.run(move |job| {
            let rex = Rex::local()?;
            let (agents, occupied) = rex.scan(current.as_ref())?;
            if let Some(agent) = &selected
                && !agent.still_present(&agents)
            {
                return Err(STALE);
            }
            if job.is_closed() {
                return Err(STALE);
            }
            let mut created = None;
            let destination = match current {
                Some(link) => link,
                None => {
                    let bridge = rex.open(occupied)?;
                    let link = bridge.destination.clone();
                    created = Some(Box::new(bridge));
                    link
                }
            };
            if job.is_closed() {
                return Err(STALE);
            }
            let agent = match selected {
                Some(agent) => agent,
                None => rex.new_codex(&destination, &profiles)?,
            };
            Ok(Update::Connected(agent, created))
        });
    }

    pub(in crate::collab) fn resume_rex(&mut self, i: usize) {
        let client = &mut self.clients[i];
        let Some(agent) = client.rex.clone() else {
            return;
        };
        if client.resuming.is_some() {
            return;
        }
        let destination = self.rex.bridge.as_ref().map(|b| b.destination.clone());
        self.panel.message = "Checking the original process and pane…".into();
        client.resuming = Some(crate::workspace::start(move || {
            Ok(agent.alive() && destination.as_ref().is_some_and(|d| agent.verify(d)))
        }));
    }
    pub(in crate::collab) fn poll_resumes(&mut self) {
        for client in &mut self.clients {
            let Some(result) = crate::workspace::poll(&mut client.resuming) else {
                continue;
            };
            if matches!(result, Ok(true))
                && client.rex.as_ref().is_some_and(|a| a.alive())
                && !client.peer.closed()
            {
                client.database.invalidate();
                client.paused = false;
                self.panel.message = format!("Resumed #{} · same process", client.number);
            } else {
                self.panel.message =
                    "Process or pane changed. Still paused. Disconnect and pair again.".into();
            }
        }
    }

    pub(in crate::collab) fn poll_rex(&mut self, app: &crate::app::App) {
        if self
            .rex
            .bridge
            .as_ref()
            .is_some_and(|b| b.sender.is_closed())
        {
            self.rex.release();
            for i in (0..self.clients.len()).rev() {
                if self.clients[i].rex.is_some() {
                    self.disconnect(i);
                }
            }
            self.panel.message = "Rex link lost. Press 4 to reconnect.".into();
        }
        let Some(job) = &mut self.rex.job else { return };
        let result = match job.try_recv() {
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Closed) => Err(FAILED),
            Ok(result) => result,
        };
        self.rex.job = None;
        match result {
            Err(message) => self.panel.message = message.into(),
            Ok(Update::List(list)) => self.rex.agents = list,
            Ok(Update::Connected(agent, created)) => {
                if self.clients.len() >= MAX_CLIENTS
                    || !agent.alive()
                    || agent.connected(&self.clients).is_some()
                    || !matches!(app.dialog, Some(crate::app::Dialog::Agents(())))
                {
                    self.panel.message = STALE.into();
                    return;
                }
                if let Some(bridge) = created {
                    self.rex.bridge = Some(*bridge)
                }
                // Keep both channel ends local until the operator confirms.
                let (peer, route) = Route::staged(agent.process, agent.path.clone());
                self.add_candidate(peer, agent);
                self.clients.last_mut().unwrap().database.link = route.link.clone();
                self.panel.page(Page::Sessions, self.clients.len());
                self.begin_access(self.clients.len() - 1, &app.sources, app.tab(), true);
                if let Some(access) = &mut self.access {
                    access.pending = Some(route);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate() -> Candidate {
        Candidate::fixture("Codex", Process::lookup(std::process::id()).unwrap().0)
    }

    #[test]
    fn changing_the_process_or_block_invalidates_a_picker_row() {
        let old = candidate();
        let mut current = old.clone();
        current.location = "new title".into();
        assert!(old.still_present(std::slice::from_ref(&current)));
        current.process.start = (0, 0);
        assert!(!old.still_present(std::slice::from_ref(&current)));
        current.process = old.process;
        current.block = "block:other".into();
        assert!(!old.still_present(&[current]));
    }

    #[test]
    fn connecting_and_reselecting_does_not_authorize_reads_or_create_duplicates() {
        let mut hub = Hub::default();
        let agent = candidate();

        hub.rex.agents.push(agent.clone());
        let (tx, rx) = oneshot::channel();
        hub.rex.job = Some(rx);
        assert!(hub.active());
        assert!(tx.send(Ok(Update::Connected(agent, None))).is_ok());
        let mut app = crate::app::App::new();
        app.dialog = Some(crate::app::Dialog::Agents(()));
        hub.poll_rex(&app);
        assert!(hub.access.as_ref().unwrap().pending.is_some());
        assert!(
            hub.clients[0]
                .database
                .draft_scope(&app.sources, app.tab())
                .is_none()
        );
        assert_eq!(hub.clients.len(), 1);
        assert_eq!(hub.clients[0].context(), Err("not_shared"));
        assert!(hub.live.is_none() && hub.edit.is_none());
        let app = crate::app::App::new();
        hub.choose_rex(Some(0), &app.sources, app.tab());
        assert_eq!(hub.clients.len(), 1);
        assert!(!hub.rex.busy());
        assert!(hub.rex.rows(&hub.clients)[0].0.contains("Connected"));
        hub.disconnect(0);
        assert!(hub.rex.rows(&hub.clients)[0].0.contains("Available"));
    }

    #[test]
    fn cancellation_discards_a_finished_connection_before_review() {
        let mut hub = Hub::default();
        let (tx, rx) = oneshot::channel();
        hub.rex.job = Some(rx);
        assert!(tx.send(Ok(Update::Connected(candidate(), None))).is_ok());
        hub.rex.cancel();
        hub.poll_rex(&crate::app::App::new());

        assert!(hub.clients.is_empty() && !hub.active());
    }
}
