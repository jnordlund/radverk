//! One explicit pairing per MCP server. Only the reader dispatches TUI replies
//! and cancellation requests. Worker threads never block each other on a reply.
use super::INVALID;
use crate::collab::{
    valid_proposal_text,
    wire::{self, Peer},
};
use radverk::{
    agent::{Error, Result, policy},
    storage::Profile,
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, RwLock, RwLockReadGuard, mpsc},
    thread,
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

const NOT_PAIRED: Error = Error::new("not_paired", "Pair with the local TUI first.");
const FAILED: Error = Error::new("pairing_failed", "Cannot pair with the local TUI.");
const CANCELLED: Error = Error::new("cancelled", "Request cancelled.");
const BUSY: Error = Error::new("busy", "The local TUI is busy.");
const CONFLICT: Error = Error::new("conflict", "Already paired or proposal ID in use.");
const POLL: Duration = Duration::from_millis(20);
pub(super) const STATUSES: &[&str] = &[
    "pending",
    "rejected",
    "expired",
    "running",
    "completed",
    "failed",
    "unknown",
];

fn valid_edit_id(s: &str) -> bool {
    s.len() == 32
        && s.bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

// Nonempty strings and the required fields are checked in Tool::invoke.
pub(super) fn validate(tool: &str, args: &Value) -> Result<()> {
    let text = |key: &str| args[key].as_str().unwrap_or_default();
    if tool == "pair_tui" {
        let code = text("code");
        let origin = text("origin");
        if code.len() != 32
            || !code
                .bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
            || origin.len() > 40
            || !origin.bytes().all(|c| (b' '..=b'~').contains(&c))
        {
            return Err(INVALID);
        }
    }
    if matches!(tool, "propose_change" | "proposal_status") {
        let id = text("id");
        if id.len() > 64
            || !id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        {
            return Err(INVALID);
        }
    }
    if tool == "replace_selection" && !valid_edit_id(text("edit_id")) {
        return Err(INVALID);
    }
    if matches!(
        tool,
        "propose_change" | "send_query_draft" | "replace_selection"
    ) && !valid_proposal_text(text("sql"), 65536)
    {
        return Err(INVALID);
    }
    if tool == "propose_change" && !valid_proposal_text(text("explanation"), 1024) {
        return Err(INVALID);
    }
    Ok(())
}

#[derive(Default)]
pub(super) struct Pairing {
    // None means never paired. A disconnected link stays here until re-paired
    // so disconnecting cannot silently turn monitoring off and leave SQL live.
    current: RwLock<Option<Arc<Link>>>,
}

impl Pairing {
    pub(super) fn activity(
        &self,
        tool: &'static str,
        stop: &CancellationToken,
    ) -> Result<Activity<'_>> {
        // A pairing handshake and ordinary calls are mutually exclusive.
        // Concurrent ordinary calls share the same session until they finish.
        let current = if tool == "pair_tui" {
            None
        } else {
            Some(self.current.try_read().map_err(|_| BUSY)?)
        };
        Ok(Activity {
            id: match &current {
                Some(guard) if guard.is_some() => Uuid::new_v4().to_string(),
                _ => String::new(),
            },
            current,
            tool,
            stop: stop.clone(),
            started: Instant::now(),
            outcome: "internal_error",
        })
    }

    pub(super) fn call(
        &self,
        activity: &Activity<'_>,
        args: &Value,
        profile: Option<&Profile>,
    ) -> Result<Value> {
        let tool = activity.tool;
        let stop = &activity.stop;
        if tool == "pair_tui" {
            let mut current = self.current.try_write().map_err(|_| BUSY)?;
            if current
                .as_ref()
                .is_some_and(|link| link.0.lock().unwrap().is_some())
            {
                return Err(CONFLICT);
            }
            let peer = wire::connect(args["code"].as_str().ok_or(INVALID)?).map_err(|_| FAILED)?;
            let link = Link::new(peer)?;
            let data = link
                .request(json!({"type":"pair","origin":args["origin"]}), stop)
                .map_err(|e| if e.code == "not_paired" { FAILED } else { e })?;
            if data["paired"] != true {
                return Err(FAILED);
            }
            *current = Some(link);
            return Ok(json!({"paired":true}));
        }
        let link = activity.link().ok_or(NOT_PAIRED)?;
        let message = match tool {
            "propose_change" => {
                let profile = profile.ok_or(policy::FORBIDDEN)?;
                policy::check(profile, args["database"].as_str(), false)?;
                json!({"type":"propose","id":args["id"],"profile":profile.name,
                    "fingerprint":policy::target(profile)?,"explanation":args["explanation"],"sql":args["sql"]})
            }
            "proposal_status" => json!({"type":"status","id":args["id"]}),
            "get_live_selection" => json!({"type":"selection"}),
            "replace_selection" => {
                json!({"type":"replace","edit_id":args["edit_id"],"sql":args["sql"]})
            }
            "send_query_draft" => json!({"type":"draft","sql":args["sql"]}),
            "get_shared_context" => json!({"type":"context"}),
            _ => return Err(INVALID),
        };
        let data = link.request(message, stop)?;
        // Project the exact reply schema. No peer diagnostics, SQL or other
        // fields are forwarded, even if a newer TUI starts returning them.
        match tool {
            "get_live_selection" => {
                let text = data["text"].as_str().ok_or(FAILED)?;
                if text.len() > 65536 {
                    return Err(SELECTION_TOO_LARGE);
                }
                let mut selection = json!({"text":text});
                if !text.is_empty()
                    && let Some(id) = data["edit_id"].as_str().filter(|s| valid_edit_id(s))
                {
                    selection["edit_id"] = json!(id);
                }
                Ok(selection)
            }
            "replace_selection" if data["applied"] == true => Ok(json!({"applied":true})),
            "send_query_draft" if data["pending"] == true => Ok(json!({"pending":true})),
            "get_shared_context"
                if data["text"].as_str().is_some_and(|s| s.len() <= 65536)
                    && data["expires_in_seconds"].is_u64() =>
            {
                Ok(json!({"text":data["text"],"expires_in_seconds":data["expires_in_seconds"]}))
            }
            "proposal_status" | "propose_change"
                if data["id"] == args["id"]
                    && data["status"]
                        .as_str()
                        .is_some_and(|s| STATUSES.contains(&s)) =>
            {
                Ok(json!({"id":data["id"],"status":data["status"]}))
            }
            _ => Err(FAILED),
        }
    }
}

struct Link(Mutex<Option<Channel>>);

struct Channel {
    peer: Peer,
    pending: HashMap<String, mpsc::Sender<Value>>,
    active: HashMap<String, CancellationToken>,
}

impl Drop for Channel {
    fn drop(&mut self) {
        for stop in self.active.values() {
            stop.cancel();
        }
    }
}

impl Link {
    fn new(peer: Peer) -> Result<Arc<Self>> {
        let link = Arc::new(Self(Mutex::new(Some(Channel {
            peer,
            pending: HashMap::new(),
            active: HashMap::new(),
        }))));
        let reader = Arc::downgrade(&link);
        thread::Builder::new()
            .spawn(move || {
                while let Some(link) = reader.upgrade() {
                    let mut guard = link.0.lock().unwrap();
                    let Some(channel) = guard.as_mut() else { break };
                    match channel.peer.receive() {
                        Ok(Some(msg)) => channel.dispatch(msg),
                        Ok(None) => {
                            drop(guard);
                            drop(link);
                            thread::sleep(POLL);
                        }
                        Err(_) => {
                            *guard = None;
                            break;
                        }
                    }
                }
            })
            .map_err(|_| FAILED)?;
        Ok(link)
    }

    fn send(&self, msg: Value, register: impl FnOnce(&mut Channel)) -> Result<()> {
        let mut guard = self.0.lock().unwrap();
        let channel = guard.as_mut().ok_or(NOT_PAIRED)?;
        if channel.peer.send(msg).is_err() {
            *guard = None;
            return Err(NOT_PAIRED);
        }
        register(channel);
        Ok(())
    }

    fn request(&self, mut msg: Value, stop: &CancellationToken) -> Result<Value> {
        if stop.is_cancelled() {
            return Err(CANCELLED);
        }
        let editing = msg["type"] == "replace";
        if editing {
            let now = wire::monotonic_ms().ok_or(FAILED)?;
            msg["deadline_ms"] = json!(now + wire::REQUEST_LIMIT.as_millis() as u64);
        }
        let deadline = Instant::now() + wire::REQUEST_LIMIT;
        let request = Uuid::new_v4().to_string();
        msg["request"] = json!(request);
        let (tx, rx) = mpsc::channel();
        self.send(msg, |channel| {
            channel.pending.insert(request.clone(), tx);
        })?;
        let reply = loop {
            if stop.is_cancelled() {
                break Err(CANCELLED);
            }
            match rx.recv_timeout(POLL) {
                Ok(reply) => break decode(reply),
                Err(mpsc::RecvTimeoutError::Disconnected) => break Err(NOT_PAIRED),
                Err(_) if Instant::now() >= deadline => {
                    break Err(Error::new(
                        "timeout",
                        "TUI did not respond. Check the outcome before taking further action.",
                    ));
                }
                Err(_) => continue,
            }
        };
        let mut guard = self.0.lock().unwrap();
        if editing
            && reply
                .as_ref()
                .is_err_and(|e| matches!(e.code, "cancelled" | "timeout"))
        {
            // Closing the pairing invalidates even a replace frame that has
            // already reached the editor queue. Never replay a lost reply.
            *guard = None;
        } else {
            guard.as_mut().ok_or(NOT_PAIRED)?.pending.remove(&request);
        }
        reply
    }
}

impl Channel {
    fn dispatch(&mut self, msg: Value) {
        match msg["type"].as_str() {
            Some("reply") => {
                if let Some(tx) = msg["request"]
                    .as_str()
                    .and_then(|id| self.pending.remove(id))
                {
                    let _ = tx.send(msg);
                }
            }
            Some("cancel") => {
                if let Some(stop) = msg["operation"].as_str().and_then(|id| self.active.get(id)) {
                    stop.cancel();
                }
            }
            _ => {}
        }
    }
}

const SELECTION_TOO_LARGE: Error =
    Error::new("selection_too_large", "Select at most 64 KiB of SQL.");

fn decode(mut msg: Value) -> Result<Value> {
    let Some(error) = msg.get("error") else {
        return Ok(msg["data"].take());
    };
    Err(match error.as_str() {
        Some("cancelled") => CANCELLED,
        Some("invalid_input") => INVALID,
        Some("forbidden") => policy::FORBIDDEN,
        Some("edit_unavailable") => Error::new(
            "edit_unavailable",
            "No matching one-time edit permission. Check the selection in Radverk.",
        ),
        Some("selection_too_large") => SELECTION_TOO_LARGE,
        Some("not_shared") => {
            Error::new("not_shared", "No current context shared with this agent.")
        }
        Some("not_found") => Error::new("not_found", "Proposal not found."),
        Some("conflict") => CONFLICT,
        Some("busy") => BUSY,
        _ => FAILED,
    })
}

pub(super) struct Activity<'a> {
    current: Option<RwLockReadGuard<'a, Option<Arc<Link>>>>,
    tool: &'static str,
    stop: CancellationToken,
    id: String,
    started: Instant,
    outcome: &'static str,
}

impl Activity<'_> {
    fn link(&self) -> Option<&Link> {
        self.current.as_ref().and_then(|current| current.as_deref())
    }

    pub(super) fn start(&self, profile: Option<&Profile>, database: Option<&str>) -> Result<()> {
        let Some(link) = self.link() else {
            return Ok(());
        };
        let read = matches!(self.tool, "query" | "explain");
        let profile = profile
            .filter(|p| policy::check(p, database, read).is_ok())
            .map(|p| &p.name);
        link.send(
            json!({"type":"start","operation":self.id,"tool":self.tool,"profile":profile}),
            |channel| {
                channel.active.insert(self.id.clone(), self.stop.clone());
            },
        )
    }

    pub(super) fn finish(&mut self, result: &Result<Value>) {
        self.outcome = match result {
            Ok(reply) if reply["partial"] == true => "partial",
            Ok(_) => "complete",
            Err(e) => e.code,
        };
    }
}

impl Drop for Activity<'_> {
    fn drop(&mut self) {
        if let Some(link) = self.link() {
            let mut guard = link.0.lock().unwrap();
            if let Some(channel) = guard.as_mut()
                && channel.active.remove(&self.id).is_some()
                && channel
                    .peer
                    .send(json!({"type":"finish","operation":self.id,"status":self.outcome,"elapsed_ms":self.started.elapsed().as_millis()}))
                    .is_err()
            {
                *guard = None;
            }
        }
    }
}

#[test]
fn cancelling_a_pending_replacement_closes_its_pairing() {
    let mut listener = wire::Listener::new().unwrap();
    let link = Link::new(wire::connect(listener.code()).unwrap()).unwrap();
    let stop = CancellationToken::new();
    let until = Instant::now() + Duration::from_secs(3);
    thread::scope(|scope| {
        let task = scope.spawn(|| link.request(json!({"type":"replace"}), &stop));
        let peer = loop {
            if let Some(peer) = listener.accept() {
                break peer;
            }
            assert!(Instant::now() < until);
            thread::yield_now();
        };
        loop {
            if let Some(msg) = peer.receive().unwrap() {
                assert!(msg["deadline_ms"].as_u64().unwrap() > wire::monotonic_ms().unwrap());
                break;
            }
            assert!(Instant::now() < until);
            thread::yield_now();
        }
        stop.cancel();
        assert_eq!(task.join().unwrap().unwrap_err().code, "cancelled");
        while peer.receive().is_ok() {
            assert!(Instant::now() < until);
            thread::yield_now();
        }
    });
}
