//! Local evidence comes only from the editor and the in-process query worker.
//! Keep it out of telemetry, persistent audit records and agent replies.
use super::{Hub, Operation, Source, Tab, clock};
use std::time::{Duration, Instant};
use uuid::Uuid;

pub(super) enum Detail {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    Query { sql: String, rows: Option<u64> },
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    Metadata(String),
    Edit {
        tab: Uuid,
        document: Uuid,
        revision: u64,
        target: usize,
        database: Option<String>,
        before: String,
        after: String,
    },
}

impl Detail {
    pub(super) fn edit(t: &Tab) -> Option<Self> {
        let (before, after) = t.editor.latest_change()?;
        Some(Self::Edit {
            tab: t.id,
            document: t.editor.document_id,
            revision: t.editor.revision,
            target: t.target,
            database: t.query.database.clone(),
            before,
            after,
        })
    }
    pub(super) fn undo(&self, t: &mut Tab) -> bool {
        match self {
            Self::Edit {
                tab,
                document,
                revision,
                target,
                database,
                ..
            } if *tab == t.id
                && *document == t.editor.document_id
                && *revision == t.editor.revision
                && *target == t.target
                && *database == t.query.database
                && t.saving.is_none()
                && t.restoring.is_none()
                && t.job.is_none()
                && t.read.is_none()
                && t.query.run.is_none()
                && t.cell.pending.is_none() =>
            {
                t.editor.undo_change()
            }
            _ => false,
        }
    }
    pub(super) fn sql(&self) -> Option<&str> {
        match self {
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            Self::Query { sql, .. } => Some(sql),
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            Self::Metadata(_) => None,
            Self::Edit { after, .. } => Some(after),
        }
    }
}

impl Operation {
    pub(super) fn body(&self) -> String {
        match &self.detail {
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            Some(Detail::Query { sql, rows }) if self.duration.is_some() => format!(
                "SQL · {} rows · local session only\n\n{sql}",
                rows.map_or("—".into(), |n| n.to_string())
            ),
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            Some(Detail::Metadata(names)) => {
                format!("Returned metadata · local session only\n\n{names}")
            }
            Some(Detail::Edit { before, after, .. }) => format!(
                "Before / after · local session only\n\n− {}\n+ {}",
                before.replace('\n', "\n− "),
                after.replace('\n', "\n+ ")
            ),
            _ => "No local SQL for this operation. Object details unavailable.".into(),
        }
    }
}

impl Hub {
    pub(super) fn last_edit(&self, t: &Tab) -> Option<usize> {
        self.activity.iter().rposition(|op| matches!(&op.detail,Some(Detail::Edit{tab,document,revision,..}) if *tab==t.id && *document==t.editor.document_id && Some(*revision)==t.agent_revision))
    }
    pub(crate) fn edit_label(&self, t: &Tab) -> Option<String> {
        let client = self.activity[self.last_edit(t)?].client;
        Some(
            self.clients
                .iter()
                .find(|c| c.number == client)
                .map_or_else(|| format!("#{client} disconnected"), |c| c.label()),
        )
    }
    pub(super) fn transport(&self, number: usize) -> &'static str {
        self.clients
            .iter()
            .find(|c| c.number == number)
            .map_or("Disconnected", |c| c.transport())
    }
    pub(super) fn make_room(&mut self) -> bool {
        if self.activity.len() >= 128 {
            let Some(i) = self.activity.iter().position(|o| o.duration.is_some()) else {
                return false;
            };
            self.panel.hits.clear();
            self.activity.remove(i);
        }
        true
    }
    pub(super) fn record_replacement(&mut self, client: usize, t: &Tab, sources: &[Source]) {
        if !self.make_room() {
            return;
        }
        let target = sources.get(t.target).map_or_else(
            || "Demo".into(),
            |s| {
                format!(
                    "{} · {} / {}",
                    s.profile.environment, s.profile.name, s.profile.database
                )
            },
        );
        self.activity.push(Operation {
            job_id: uuid::Uuid::new_v4(),
            client,
            id: Uuid::new_v4().to_string(),
            tool: "replace".into(),
            target,
            start: Instant::now(),
            started: clock(),
            duration: Some(Duration::ZERO),
            status: "applied".into(),
            detail: Detail::edit(t),
            transport: self.transport(client),
        });
    }
}
