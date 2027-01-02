//! Local, opt-in TUI collaboration. Only this process can open a review.
//! Messages from clients are untrusted data and never synthesize UI input.
mod activity;
mod edit;
mod panel;
pub(crate) use panel::PanelScreen;
mod proposal;
pub(crate) use proposal::clean as valid_proposal_text;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod rex;
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(crate) fn rex_available() -> bool {
    rex::available()
}
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(crate) use rex::bridge::run as rex_bridge;
mod share;
pub mod wire;

use crate::{
    app::{App, Status, Tab},
    workspace::Source,
};
use chrono::Local;
use edit::Edit;
use proposal::{Proposal, State};
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use wire::{Listener, Peer};

const INVITE: Duration = Duration::from_secs(120);
const SHARE: Duration = Duration::from_secs(300);
const MAX_CLIENTS: usize = 8;
const INVALID: &str = "invalid_input";
type Reply = Result<Value, &'static str>;

fn selected_sql(editor: &crate::editor::Editor) -> Result<String, &'static str> {
    if editor.range().len() > 65536 {
        return Err("selection_too_large");
    }
    let text = editor.selected().unwrap_or_default();
    if text.len() > 65536 {
        return Err("selection_too_large");
    }
    Ok(text)
}

struct Draft {
    sql: String,
    // MCP drafts are intentionally untargeted. A Rex approval belongs to
    // the profile and database in the active tab when the draft arrived.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    scope: Option<rex::Scope>,
}

struct Snapshot {
    at: Instant,
    text: String,
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    access: Option<rex::SnapshotAccess>,
}

impl Snapshot {
    fn new(at: Instant, text: String) -> Self {
        Self {
            at,
            text,
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            access: None,
        }
    }
}

struct Client {
    paused: bool,
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    resuming: Option<crate::workspace::Job<bool>>,
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    rex: Option<rex::Candidate>,
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    database: rex::Permissions,
    number: usize,
    origin: String,
    peer: Peer,
    since: Instant,
    started: String,
    shared: Option<Snapshot>,
    draft: Option<Draft>,
}

impl Client {
    fn accepts_pair(&self) -> bool {
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        {
            self.rex.is_some() && !self.paused && !self.origin.is_empty() && !self.peer.closed()
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        {
            false
        }
    }
    fn transport(&self) -> &'static str {
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if self.rex.is_some() {
            return "Rex Block API";
        }
        "MCP"
    }
    fn label(&self) -> String {
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if self.rex.is_some() {
            return format!("#{} {}", self.number, self.origin);
        }
        format!("#{} MCP · {}", self.number, self.origin)
    }
    fn context(&mut self) -> Reply {
        if let Some(Snapshot { at, text, .. }) = &self.shared
            && let Some(left) = SHARE.checked_sub(at.elapsed())
            && !left.is_zero()
        {
            return Ok(json!({"text":text,"expires_in_seconds":left.as_secs()}));
        }
        self.shared = None;
        Err("not_shared")
    }
}

struct Operation {
    job_id: uuid::Uuid,
    detail: Option<activity::Detail>,
    transport: &'static str,
    client: usize,
    id: String,
    tool: String,
    target: String,
    start: Instant,
    started: String,
    duration: Option<Duration>,
    status: String,
}

fn clock() -> String {
    Local::now().format("%H:%M:%S").to_string()
}

#[derive(Default)]
pub struct Hub {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    rex: rex::Picker,
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    access: Option<rex::Access>,
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    policy_refresh: rex::PolicyRefresh,
    invite: Option<(Instant, Listener)>,
    serial: usize,
    live: Option<usize>,
    edit: Option<Edit>,
    clients: Vec<Client>,
    activity: Vec<Operation>,
    pub(crate) proposals: Vec<Proposal>,
    panel: panel::Panel,
}

impl Hub {
    pub fn pending_count(&self) -> usize {
        self.proposals
            .iter()
            .filter(|p| p.state == State::Pending)
            .count()
            + self.clients.iter().filter(|c| c.draft.is_some()).count()
    }
    pub fn pause_for_close(&mut self) {
        self.cancel_edit();
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        for c in &mut self.clients {
            c.database.invalidate();
        }
    }
    pub fn closing_status(&self) -> String {
        let running = self
            .activity
            .iter()
            .filter(|o| o.duration.is_none())
            .count();
        let pending = self
            .proposals
            .iter()
            .filter(|p| p.state == State::Pending)
            .count();
        let drafts = self.clients.iter().filter(|c| c.draft.is_some()).count();
        format!("Agents paused · {running} running · {pending} proposals · {drafts} drafts")
    }
    pub fn cancel_edit(&mut self) {
        self.edit = None;
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        for client in &mut self.clients {
            client.database.cancel_edit();
        }
    }

    pub fn live_recipient(&self) -> Option<String> {
        let number = self.live?;
        self.clients
            .iter()
            .find(|c| c.number == number && !c.paused)
            .map(Client::label)
    }

    pub fn active(&self) -> bool {
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if self.rex.busy() {
            return true;
        }
        self.invite.is_some()
            || !self.clients.is_empty()
            || self.proposals.iter().any(|p| p.state == State::Running)
    }

    fn invite(&mut self) -> &'static str {
        if self.invite.take().is_some() {
            return "Invitation cancelled.";
        }
        if self.clients.len() >= MAX_CLIENTS {
            return "Disconnect a session first.";
        }
        match Listener::new() {
            Ok(listener) => {
                self.invite = Some((Instant::now(), listener));
                "Give the code only to the intended local MCP client."
            }
            Err(_) => "Cannot create a private local pairing socket.",
        }
    }

    fn disconnect(&mut self, i: usize) {
        let number = self.clients.remove(i).number;
        if self.edit.as_ref().is_some_and(|edit| edit.client == number) {
            self.cancel_edit();
        }
        if self.live == Some(number) {
            self.live = None;
        }
        for op in &mut self.activity {
            if op.client == number && op.duration.is_none() {
                op.duration = Some(op.start.elapsed());
                op.status = "unknown".into();
            }
        }
        for proposal in &mut self.proposals {
            if proposal.client == number && proposal.state == State::Pending {
                proposal.finish(State::Expired);
            }
        }
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if self.access.as_ref().is_some_and(|a| a.client == number) {
            self.access = None;
        }
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if !self.clients.iter().any(|c| c.rex.is_some()) {
            self.rex.release();
        }
        self.panel.disconnected(number);
    }

    fn telemetry(&mut self, client: usize, msg: &Value, sources: &[Source]) {
        let Some(id) = msg["operation"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 64)
        else {
            return;
        };
        if msg["type"] == "finish" {
            if let Some(op) = self
                .activity
                .iter_mut()
                .find(|o| o.client == client && o.id == id && o.duration.is_none())
            {
                op.duration = Some(
                    msg["elapsed_ms"]
                        .as_u64()
                        .map(Duration::from_millis)
                        .unwrap_or_else(|| op.start.elapsed()),
                );
                op.status = msg["status"]
                    .as_str()
                    .filter(|s| {
                        matches!(
                            *s,
                            "complete"
                                | "partial"
                                | "cancelled"
                                | "timeout"
                                | "forbidden"
                                | "disconnected"
                                | "unknown"
                                | "permission_denied"
                        )
                    })
                    .unwrap_or("failed")
                    .into();
            }
            return;
        }
        let Some(tool) = msg["tool"].as_str().filter(|name| {
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            if rex::tracked_method(name)
                && self
                    .clients
                    .iter()
                    .any(|c| c.number == client && c.rex.is_some())
            {
                return true;
            }
            crate::mcp::known_tool(name)
        }) else {
            return;
        };
        if self
            .activity
            .iter()
            .any(|o| o.client == client && o.id == id)
        {
            return;
        }
        if !self.make_room() {
            return;
        }
        // Telemetry is untrusted. Only the local executor may attach a detail.
        let target = sources
            .iter()
            .find(|s| !s.retired && Some(s.profile.name.as_str()) == msg["profile"].as_str())
            .map(|s| {
                format!(
                    "{} · {} / {}",
                    s.profile.environment, s.profile.name, s.profile.database
                )
            })
            .unwrap_or_else(|| "—".into());
        self.activity.push(Operation {
            job_id: uuid::Uuid::new_v4(),
            detail: None,
            transport: self.transport(client),
            client,
            id: id.into(),
            tool: tool.into(),
            target,
            start: Instant::now(),
            started: clock(),
            duration: None,
            status: "running".into(),
        });
    }

    fn request(&mut self, i: usize, msg: &Value, sources: &[Source], tab: &mut Tab) -> Reply {
        let client = &mut self.clients[i];
        if client.paused {
            return Err("forbidden");
        }
        if client.origin.is_empty() {
            if msg["type"] != "pair" {
                return Err("forbidden");
            }
            let origin = msg["origin"]
                .as_str()
                .filter(|s| {
                    !s.trim().is_empty()
                        && s.len() <= 40
                        && s.bytes().all(|b| (32..=126).contains(&b))
                })
                .ok_or(INVALID)?;
            client.origin = origin.into();
            self.panel.message = "Paired. The client label is self-reported.".into();
            return Ok(json!({"paired":true}));
        }
        match msg["type"].as_str() {
            Some("context") => client.context(),
            Some("selection") => {
                let editor = &tab.editor;
                let edit = self
                    .edit
                    .as_mut()
                    .filter(|e| e.client == client.number && e.current(sources, tab));
                if self.live != Some(client.number) && edit.is_none() {
                    return Err("not_shared");
                }
                let text = selected_sql(editor)?;
                let mut data = json!({"text":text});
                #[cfg(any(target_os = "macos", target_os = "linux"))]
                if client.rex.is_some() {
                    data["masked"] = false.into();
                }
                if !text.is_empty()
                    && let Some(edit) = edit
                {
                    data["edit_id"] = edit.issue_id().into();
                }
                Ok(data)
            }
            Some("replace") => {
                Edit::replace(&mut self.edit, client.number, msg, sources, tab, || {
                    #[cfg(any(target_os = "macos", target_os = "linux"))]
                    if client.rex.is_some() {
                        return client
                            .database
                            .can_apply_edit(msg)
                            .then_some(())
                            .ok_or("cancelled");
                    }
                    (!client.peer.closed()
                        && wire::monotonic_ms()
                            .zip(msg["deadline_ms"].as_u64())
                            .is_some_and(|(now, deadline)| now < deadline))
                    .then_some(())
                    .ok_or("cancelled")
                })
            }
            Some("draft") => {
                #[cfg(any(target_os = "macos", target_os = "linux"))]
                let scope = if client.rex.is_some() {
                    Some(
                        client
                            .database
                            .draft_scope(sources, tab)
                            .ok_or("forbidden")?,
                    )
                } else {
                    None
                };
                let sql = msg["sql"]
                    .as_str()
                    .filter(|s| valid_proposal_text(s, 65536))
                    .ok_or(INVALID)?;
                if client.draft.is_some() {
                    return Err("busy");
                }
                client.draft = Some(Draft {
                    sql: sql.to_owned(),
                    #[cfg(any(target_os = "macos", target_os = "linux"))]
                    scope,
                });
                Ok(json!({"pending":true}))
            }
            Some("propose") => proposal::receive(&mut self.proposals, client, msg, sources),
            Some("status") => self
                .proposals
                .iter()
                .find(|p| p.client == client.number && msg["id"] == p.id)
                .map(Proposal::reply)
                .ok_or("not_found"),
            _ => Err(INVALID),
        }
    }

    fn read_client(&mut self, i: usize, app: &mut App) -> std::io::Result<()> {
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        self.finish_database(i, app)?;
        let sources = &app.sources;
        for _ in 0..16 {
            let Some(msg) = self.clients[i].peer.receive()? else {
                break;
            };
            // A channel can still contain a queued edit after its peer left.
            if self.clients[i].peer.closed() {
                return Err(std::io::ErrorKind::BrokenPipe.into());
            }
            if matches!(msg["type"].as_str(), Some("start" | "finish"))
                && !self.clients[i].origin.is_empty()
            {
                self.telemetry(self.clients[i].number, &msg, sources);
                continue;
            }
            let Some(request) = msg["request"].as_str().filter(|s| s.len() <= 64) else {
                continue;
            };
            if matches!(app.dialog, Some(crate::app::Dialog::Discard(_))) {
                self.clients[i]
                    .peer
                    .send(json!({"type":"reply","request":request,"error":"busy"}))?;
                continue;
            }
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            if self.start_database(i, &msg, app)? {
                continue;
            }
            let mut reply = json!({"type":"reply","request":request});
            let revision = app.tab().editor.revision;
            match self.request(i, &msg, sources, &mut app.tabs[app.current]) {
                Ok(data) => reply["data"] = data,
                Err(code) => reply["error"] = code.into(),
            }
            if msg["type"] == "replace" && app.tab().editor.revision != revision {
                self.record_replacement(self.clients[i].number, app.tab(), sources);
            }
            self.clients[i].peer.send(reply)?;
        }
        Ok(())
    }

    fn add_client(&mut self, peer: Peer, origin: String) {
        self.serial += 1;
        self.clients.push(Client {
            paused: false,
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            resuming: None,
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            rex: None,
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            database: rex::Permissions::default(),
            number: self.serial,
            origin,
            peer,
            since: Instant::now(),
            started: clock(),
            shared: None,
            draft: None,
        });
    }

    fn poll(&mut self, app: &mut App) {
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        {
            if matches!(app.dialog, Some(crate::app::Dialog::Discard(_))) {
                self.pause_for_close();
            }
            self.poll_rex(app);
            self.poll_resumes();
            self.poll_access(app);
            self.poll_policy();
        }
        if let Some((created, listener)) = &mut self.invite {
            if created.elapsed() >= INVITE {
                self.invite = None;
                self.panel.message = "Invitation expired.".into();
            } else if let Some(peer) = listener.accept() {
                self.invite = None;
                self.add_client(peer, String::new());
            }
        }
        for p in &mut self.proposals {
            p.expire();
        }
        for i in (0..self.clients.len()).rev() {
            let c = &mut self.clients[i];
            if c.shared.as_ref().is_some_and(|s| s.at.elapsed() >= SHARE) {
                c.shared = None
            }
            if (c.origin.is_empty() && c.since.elapsed() > Duration::from_secs(10))
                || self.read_client(i, app).is_err()
            {
                self.disconnect(i)
            }
        }
    }

    pub fn submitted(&mut self, index: usize, tab: &crate::app::Tab) {
        let p = &mut self.proposals[index];
        p.run = Some(tab.id);
        if tab.query.run.is_none() {
            p.finish(State::Failed);
        }
    }

    pub fn finished(&mut self, tab: &crate::app::Tab) {
        if let Some(p) = self
            .proposals
            .iter_mut()
            .find(|p| p.run == Some(tab.id) && p.state == State::Running)
        {
            p.finish(match tab.status {
                Status::Done | Status::Partial if !tab.query.transaction => State::Completed,
                Status::Failed => State::Failed,
                _ => State::Unknown,
            });
        }
    }
}

impl App {
    pub(crate) fn sharing_label(&self) -> Option<String> {
        let hub = &self.agents;
        if let Some(edit) = &hub.edit {
            let client = hub.clients.iter().find(|c| c.number == edit.client)?;
            let mode = if hub.live.is_some() {
                "LIVE + EDIT"
            } else {
                "EDIT once"
            };
            return Some(format!("{mode} → {}", client.label()));
        }
        if let Some(name) = hub.live_recipient() {
            return Some(format!("LIVE selection → {name}"));
        }
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if let Some(indicator) = hub.sharing_rex(&self.sources, self.tab()) {
            return Some(indicator.label);
        }
        None
    }

    pub fn poll_agents(&mut self) -> bool {
        let previous = self.agents.proposals.len();
        let live = self.agents.live;
        let drafts = |hub: &Hub| hub.clients.iter().filter(|c| c.draft.is_some()).count();
        let before = drafts(&self.agents);
        let editing = self.agents.edit.is_some();
        let tab = &mut self.tabs[self.current];
        if self.dialog.is_some()
            || self.too_small
            || self
                .agents
                .edit
                .as_ref()
                .is_some_and(|e| !e.current(&self.sources, tab))
        {
            self.agents.cancel_edit();
        }
        let revision = tab.editor.revision;
        let previous_label = self.sharing_label();
        let was_open = matches!(self.dialog, Some(crate::app::Dialog::Agents(())));
        let mut hub = std::mem::take(&mut self.agents);
        hub.poll(self);
        self.agents = hub;
        let edited = revision != self.tab().editor.revision;
        let draft = drafts(&self.agents) > before;
        let new = self.agents.proposals.len() > previous;
        if new || draft {
            self.notice = format!(
                "Inbox · {} pending · {} then 3",
                self.agents.pending_count(),
                self.assigned_keys()[3]
            );
        }
        if edited {
            self.notice = if self.editing {
                "Agent edit · Ctrl+Z undo"
            } else {
                "Agent edit · Undo in editor"
            }
            .into();
            self.invalidate_controls();
        } else if editing && self.agents.edit.is_none() {
            self.notice = "Edit permission ended · SQL unchanged".into();
        }
        was_open
            || edited
            || previous_label != self.sharing_label()
            || new
            || draft
            || editing != self.agents.edit.is_some()
            || live != self.agents.live
            || matches!(self.dialog, Some(crate::app::Dialog::Agents(())))
    }
}

#[cfg(test)]
mod tests;
