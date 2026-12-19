//! Only a user confirmation can claim an ID. The receipt is written before
//! dispatch, so a crash after sending SQL never turns into an automatic retry.
use super::{Client, INVALID, Reply};
use crate::{app::App, workspace::Source};
use radverk::{
    agent::policy,
    storage::{Profile, Profiles},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Write},
    path::PathBuf,
    time::{Duration, Instant},
};

const TTL: Duration = Duration::from_secs(900);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum State {
    Pending,
    Rejected,
    Expired,
    Running,
    Completed,
    Failed,
    Unknown,
}
impl State {
    pub fn label(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Rejected => "rejected",
            Self::Expired => "expired",
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Unknown => "unknown",
        }
    }
}

pub(crate) struct Proposal {
    pub id: String,
    pub client: usize,
    pub origin: String,
    pub profile: Profile,
    pub sql: String,
    pub explanation: String,
    pub state: State,
    pub created: Instant,
    pub started: String,
    pub run: Option<uuid::Uuid>,
    pub revision: u64,
    digest: [u8; 32],
}

fn receipt(id: &str) -> Result<PathBuf, &'static str> {
    let hash = Sha256::digest(id.as_bytes());
    Ok(Profiles::path()
        .map_err(|_| "forbidden")?
        .with_file_name(format!("agent-run-{hash:x}")))
}

fn claim(path: &std::path::Path, digest: &[u8; 32]) -> io::Result<()> {
    let mut options = fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.write(true).create_new(true).open(path)?;
    file.write_all(digest)?;
    file.sync_all()?;
    fs::File::open(path.parent().unwrap())?.sync_all()
}

pub(crate) fn clean(text: &str, limit: usize) -> bool {
    let unsafe_char = |c: char| {
        (c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
            || matches!(c,'\u{061c}'|'\u{200b}'..='\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}')
    };
    text.len() <= limit && !text.trim().is_empty() && !text.chars().any(unsafe_char)
}

pub(super) fn receive(
    proposals: &mut Vec<Proposal>,
    client: &Client,
    msg: &Value,
    sources: &[Source],
) -> Reply {
    let field = |key: &str| msg[key].as_str().ok_or(INVALID);
    let id = field("id")?;
    let name = field("profile")?;
    let sql = field("sql")?;
    let explanation = field("explanation")?;
    if id.is_empty()
        || id.len() > 64
        || !id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        || !clean(sql, 65536)
        || !clean(explanation, 1024)
    {
        return Err(INVALID);
    }
    let fingerprint = field("fingerprint")?;
    let profile = &sources
        .iter()
        .find(|s| {
            !s.retired
                && s.profile.name == name
                && policy::target(&s.profile).is_ok_and(|hash| hash == fingerprint)
        })
        .ok_or("forbidden")?
        .profile;
    policy::check(profile, None, false).map_err(|_| "forbidden")?;
    let digest =
        Sha256::digest(json!([client.origin, id, fingerprint, explanation, sql]).to_string())
            .into();
    if let Some(p) = proposals.iter_mut().find(|p| p.id == id) {
        if p.digest != digest || (p.client != client.number && p.state == State::Pending) {
            return Err("conflict");
        }
        p.client = client.number;
        return Ok(p.reply());
    }
    if proposals.len() >= 128 {
        return Err("busy");
    }
    let mut p = Proposal {
        id: id.into(),
        client: client.number,
        origin: client.origin.clone(),
        profile: profile.clone(),
        sql: sql.into(),
        explanation: explanation.into(),
        state: State::Pending,
        created: Instant::now(),
        started: super::clock(),
        run: None,
        revision: 0,
        digest,
    };
    // A restart loses the live outcome. A matching receipt still bars replay.
    let path = receipt(id)?;
    if path.try_exists().map_err(|_| "forbidden")? {
        if fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && m.len() == 32)
            && fs::read(&path).is_ok_and(|v| v == digest)
        {
            p.finish(State::Unknown)
        } else {
            return Err("conflict");
        }
    }
    let reply = p.reply();
    proposals.push(p);
    Ok(reply)
}

impl Proposal {
    pub fn reply(&self) -> Value {
        json!({"id":self.id,"status":self.state.label()})
    }
    pub fn expire(&mut self) {
        if self.state == State::Pending && self.created.elapsed() >= TTL {
            self.finish(State::Expired)
        }
    }
    pub fn finish(&mut self, state: State) {
        self.state = state;
        self.sql = String::new();
        self.explanation = String::new();
        if self.run.is_some() {
            let _ = policy::audit("proposal_run", Some(&self.profile), state.label());
        }
    }
    pub fn target(&self) -> String {
        let p = &self.profile;
        format!(
            "{} · {} · {} / {}",
            p.environment,
            p.name,
            p.endpoint(),
            p.database
        )
    }
    pub fn matches(&self, app: &App) -> bool {
        let t = app.tab();
        self.state == State::Pending
            && self.created.elapsed() < TTL
            && app
                .sources
                .get(t.target)
                .is_some_and(|s| !s.retired && s.profile == self.profile)
            && t.query
                .database
                .as_ref()
                .is_none_or(|db| *db == self.profile.database)
    }

    pub fn authorize(&mut self, estimate: bool) -> Result<(), &'static str> {
        self.expire();
        if self.state != State::Pending || !clean(&self.sql, 65536) {
            return Err("Proposal unavailable. Review again.");
        }
        policy::check(&self.profile, None, false)
            .map_err(|_| "Profile or grant changed. Review access.")?;
        policy::audit(
            if estimate {
                "proposal_estimate"
            } else {
                "proposal_run"
            },
            Some(&self.profile),
            "approved",
        )
        .map_err(|_| "Cannot record approval.")?;
        if !estimate {
            if let Err(e) = claim(&receipt(&self.id)?, &self.digest) {
                if e.kind() == io::ErrorKind::AlreadyExists {
                    self.finish(State::Unknown);
                }
                return Err("Cannot reserve proposal ID. No SQL sent. Check prior execution.");
            }
            self.state = State::Running;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_one_claim_even_after_reconnect() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("receipt");
        claim(&path, &[1; 32]).unwrap();
        for digest in [[1; 32], [2; 32]] {
            assert_eq!(
                claim(&path, &digest).unwrap_err().kind(),
                io::ErrorKind::AlreadyExists
            );
        }
        assert_eq!(fs::read(path).unwrap(), [1; 32]);
    }
    #[test]
    fn review_cannot_hide_terminal_controls() {
        assert!(!clean("select \u{202e}name", 100));
        assert!(!clean("hello\x1b[2J", 100));
        assert!(clean("SELECT\t1;\r\n", 100));
    }
}
