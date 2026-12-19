//! Local, opt-in TUI collaboration. Only this process can open a review.
//! Messages from MCP are untrusted data and never synthesize UI input.
mod panel;
pub(crate) use panel::PanelScreen;
mod proposal;
pub(crate) use proposal::clean as valid_proposal_text;
mod share;
pub mod wire;

use crate::{app::App, workspace::Source};
use chrono::Local;
use proposal::{Proposal, State};
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use wire::{Listener, Peer};

const INVITE: Duration = Duration::from_secs(120);
const SHARE: Duration = Duration::from_secs(300);
const MAX_CLIENTS: usize = 8;
const INVALID: &str = "invalid_input";
type Reply = Result<Value, &'static str>;

struct Client {
    number: usize,
    origin: String,
    peer: Peer,
    since: Instant,
    started: String,
    shared: Option<(Instant, String)>,
}

impl Client {
    fn label(&self) -> String {
        format!("#{} {}", self.number, self.origin)
    }
    fn context(&mut self) -> Reply {
        if let Some((at, text)) = &self.shared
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
    invite: Option<(Instant, Listener)>,
    serial: usize,
    clients: Vec<Client>,
    activity: Vec<Operation>,
    pub(crate) proposals: Vec<Proposal>,
    panel: panel::Panel,
}

impl Hub {
    pub fn active(&self) -> bool {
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
        let Some(tool) = msg["tool"]
            .as_str()
            .filter(|name| crate::mcp::known_tool(name))
        else {
            return;
        };
        if self
            .activity
            .iter()
            .any(|o| o.client == client && o.id == id)
        {
            return;
        }
        if self.activity.len() >= 128 {
            let Some(i) = self.activity.iter().position(|o| o.duration.is_some()) else {
                return;
            };
            self.activity.remove(i);
        }
        // Never render agent-supplied arguments, SQL, errors or row data in this log.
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

    fn request(&mut self, i: usize, msg: &Value, sources: &[Source]) -> Reply {
        let client = &mut self.clients[i];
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

    fn read_client(&mut self, i: usize, sources: &[Source]) -> std::io::Result<()> {
        for _ in 0..16 {
            let Some(msg) = self.clients[i].peer.receive()? else {
                break;
            };
            if matches!(msg["type"].as_str(), Some("start" | "finish"))
                && !self.clients[i].origin.is_empty()
            {
                self.telemetry(self.clients[i].number, &msg, sources);
                continue;
            }
            let Some(request) = msg["request"].as_str().filter(|s| s.len() <= 64) else {
                continue;
            };
            let mut reply = json!({"type":"reply","request":request});
            match self.request(i, &msg, sources) {
                Ok(data) => reply["data"] = data,
                Err(code) => reply["error"] = code.into(),
            }
            self.clients[i].peer.send(reply)?;
        }
        Ok(())
    }

    fn poll(&mut self, sources: &[Source]) {
        if let Some((created, listener)) = &mut self.invite {
            if created.elapsed() >= INVITE {
                self.invite = None;
                self.panel.message = "Invitation expired.".into();
            } else if let Some(peer) = listener.accept() {
                self.invite = None;
                self.serial += 1;
                self.clients.push(Client {
                    number: self.serial,
                    origin: String::new(),
                    peer,
                    since: Instant::now(),
                    started: clock(),
                    shared: None,
                });
            }
        }
        for p in &mut self.proposals {
            p.expire();
        }
        for i in (0..self.clients.len()).rev() {
            let c = &mut self.clients[i];
            if c.shared
                .as_ref()
                .is_some_and(|(at, _)| at.elapsed() >= SHARE)
            {
                c.shared = None
            }
            if (c.origin.is_empty() && c.since.elapsed() > Duration::from_secs(10))
                || self.read_client(i, sources).is_err()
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
                "Done" | "Partial" if !tab.query.transaction => State::Completed,
                "Failed" => State::Failed,
                _ => State::Unknown,
            });
        }
    }
}

impl App {
    pub fn poll_agents(&mut self) -> bool {
        let previous = self.agents.proposals.len();
        self.agents.poll(&self.sources);
        let new = self.agents.proposals.len() > previous;
        if new {
            self.notice = "Agent proposal pending · Ctrl+P → Agents".into();
        }
        new || matches!(self.dialog, Some(crate::app::Dialog::Agents(())))
    }
}

#[cfg(test)]
mod tests;
