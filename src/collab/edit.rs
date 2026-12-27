//! Single-use edit IDs bind replacements to the revision the agent read.
//! No editor contents are retained and no input events are synthesized.
use super::{Reply, SHARE, valid_proposal_text};
use crate::{app::Tab, workspace::Source};
use radverk::storage::Profile;
use serde_json::{Value, json};
use std::{ops::Range, time::Instant};
use uuid::Uuid;

pub(super) struct Edit {
    pub client: usize,
    id: Option<String>,
    tab: Uuid,
    target: usize,
    profile: Option<Box<Profile>>,
    database: Option<String>,
    document: Uuid,
    revision: u64,
    range: Range<usize>,
    whole: bool,
    pub(super) redacted: bool,
    pub(super) created: Instant,
}

impl Edit {
    pub fn new(client: usize, sources: &[Source], tab: &Tab) -> Option<Self> {
        if super::selected_sql(&tab.editor).ok()?.is_empty() {
            return None;
        }
        Self::capture(client, sources, tab, false)
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    pub fn whole(client: usize, sources: &[Source], tab: &Tab) -> Option<Self> {
        Self::capture(client, sources, tab, true)
    }

    fn capture(client: usize, sources: &[Source], tab: &Tab, whole: bool) -> Option<Self> {
        let editor = &tab.editor;
        let edit = Self {
            whole,
            redacted: false,
            client,
            id: None,
            tab: tab.id,
            target: tab.target,
            profile: sources.get(tab.target).map(|s| Box::new(s.profile.clone())),
            database: tab.query.database.clone(),
            document: editor.document_id,
            revision: editor.revision,
            range: editor.range(),
            created: Instant::now(),
        };
        edit.current(sources, tab).then_some(edit)
    }

    // Only the most recent read can authorize a replacement. Reading again
    // rotates the ID without extending the operator's five-minute grant.
    pub fn issue_id(&mut self) -> &str {
        self.id.insert(Uuid::new_v4().simple().to_string())
    }

    pub fn current(&self, sources: &[Source], tab: &Tab) -> bool {
        !tab.agent_edits_locked
            && self.created.elapsed() < SHARE
            && self.tab == tab.id
            && self.target == tab.target
            && self.database == tab.query.database
            && match &self.profile {
                Some(p) => sources
                    .get(tab.target)
                    .is_some_and(|s| !s.retired && s.profile == **p),
                None => sources.is_empty(),
            }
            && self.document == tab.editor.document_id
            && self.revision == tab.editor.revision
            && tab.restoring.is_none()
            && tab.saving.is_none()
            && tab.query.run.is_none()
            && tab.job.is_none()
            && tab.read.is_none()
            && tab.cell.pending.is_none()
            && self.range == tab.editor.range()
    }

    pub(super) fn matches_request(&self, client: usize, msg: &Value) -> bool {
        self.client == client && self.id.as_ref().is_some_and(|id| msg["edit_id"] == *id)
    }

    pub fn replace(
        pending: &mut Option<Self>,
        client: usize,
        msg: &Value,
        sources: &[Source],
        tab: &mut Tab,
        can_apply: impl FnOnce() -> Result<(), &'static str>,
    ) -> Reply {
        let edit = pending
            .as_ref()
            .filter(|e| e.matches_request(client, msg) && e.current(sources, tab))
            .ok_or("edit_unavailable")?;
        let sql = msg["sql"]
            .as_str()
            .filter(|s| valid_proposal_text(s, 65536))
            .ok_or(super::INVALID)?;
        // Never try to infer which hidden fragment a question mark meant.
        // Ask for a narrower selection and a fresh read instead.
        if edit.redacted && sql.contains('?') {
            *pending = None;
            return Err("masked_input");
        }
        if let Err(error) = can_apply() {
            *pending = None;
            return Err(error);
        }
        if edit.whole {
            tab.editor.select_all();
        }
        *pending = None;
        tab.editor.insert(sql);
        tab.agent_revision = Some(tab.editor.revision);
        Ok(json!({"applied":true}))
    }
}
