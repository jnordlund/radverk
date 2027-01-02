//! Live editor execution. Preview jobs and demo jobs never use this path.
pub mod messages;
use crate::{
    app::{App, Dialog, Pane, Status, Tab},
    document::{Document, Format},
    grid::{Column, Grid},
    workspace::{Job, Source, poll, start},
};
use radverk::db::execution::{Event, Mode, Outcome, RowLimit, Run, Session, Transaction};
use radverk::db::sqlcmd::{self, Script, Sources};
use radverk::storage::Environment;
use std::time::Instant;
use tokio::sync::mpsc::error::TryRecvError;

#[derive(PartialEq)]
pub struct Approval {
    pub proposal: Option<(usize, u64)>,
    pub control: Option<Transaction>,
    pub limit: RowLimit,
    pub mode: Mode,
    pub sql: String,
    pub target: String,
    pub selection: Option<(usize, usize)>,
    tab: uuid::Uuid,
    session: Option<uuid::Uuid>,
    profile_id: String,
    document: Option<(uuid::Uuid, u64)>,
    sqlcmd: Option<Option<std::path::PathBuf>>,
}

// Fit the smallest supported terminal. Resizing changes only the page height.
pub const REVIEW_WIDTH: u16 = 68;

pub(crate) const WAITING_FOR_KEYCHAIN: &str = if cfg!(target_os = "macos") {
    "Waiting for Keychain"
} else {
    "Waiting for Secret Service"
};

pub struct Review {
    pub quick: Option<crate::library::quick::Proof>,
    pub mismatch: bool,
    pub warnings: radverk::db::execution::WriteWarnings,
    verified: bool,
    pub rerun: bool,
    pub inspector: crate::script_review::Inspector,
    pub snapshot: Approval,
    pub body: ReviewBody,
    pub script: Option<Script>,
}

pub struct ReviewBody {
    pub target: Document,
    pub sql: Option<Document>,
    pub pending: Option<Job<Document>>,
    pub top: usize,
    pub page: usize,
    // Frame-local output, consumed by Dialog::finish_frame.
    pub can_approve: bool,
    pub(crate) approval: crate::dialog::ApprovalPage,
    pub sql_start: usize,
}

impl Review {
    fn new(snapshot: Approval) -> Self {
        let body = ReviewBody::new(&snapshot.target, &snapshot.sql);
        let warnings = radverk::db::execution::write_warnings(&snapshot.sql);
        Self {
            snapshot,
            body,
            script: None,
            quick: None,
            mismatch: false,
            warnings,
            verified: false,
            rerun: false,
            inspector: Default::default(),
        }
    }

    // This runs entirely on the preparation worker, including wrapping long scripts.
    pub fn sqlcmd(
        snapshot: Approval,
        mut inspector: crate::script_review::Inspector,
    ) -> Result<Self, String> {
        let path = snapshot.sqlcmd.as_ref().unwrap();
        let base = std::env::current_dir().map_err(|_| "Cannot resolve working directory")?;
        let script = sqlcmd::expand_with(
            &snapshot.sql,
            path.as_deref(),
            &base,
            snapshot.selection.map_or(1, |(line, _)| line),
            inspector.overrides.clone(),
        )?;
        let body = inspector.document(&snapshot, &script);
        Ok(Self {
            snapshot,
            body,
            warnings: radverk::db::execution::write_warnings(&script.sql),
            script: Some(script),
            inspector,
            quick: None,
            mismatch: false,
            verified: false,
            rerun: false,
        })
    }
}

impl ReviewBody {
    pub fn new(destination: &str, text: &str) -> Self {
        let target = Document::plain(destination, REVIEW_WIDTH, Format::Heading);
        let (sql, pending) = if text.len() > 8192 {
            let text = text.to_owned();
            (
                None,
                Some(start(move || {
                    Ok(Document::plain(&text, REVIEW_WIDTH, Format::Sql))
                })),
            )
        } else {
            (Some(Document::plain(text, REVIEW_WIDTH, Format::Sql)), None)
        };
        Self {
            target,
            sql,
            pending,
            top: 0,
            page: 0,
            can_approve: false,
            approval: Default::default(),
            sql_start: 0,
        }
    }

    pub(crate) fn allows_approval(&self) -> bool {
        self.approval.allows(self.top)
    }

    pub fn tick(&mut self) {
        if let Some(result) = poll(&mut self.pending) {
            self.approval.invalidate();
            self.sql = result.ok();
        }
    }
}

pub struct Submission {
    pub summary: String,
    pub sql: Option<String>,
}
#[derive(Default)]
pub struct Query {
    pub tx_since: Option<Instant>,
    pub tx_cursor: usize,
    private_sql: bool,
    pub(crate) plain_run: bool,
    pub mode: Mode,
    pub session: Option<Session>,
    pub lost: bool,
    pub credential_failed: bool,
    pub run: Option<Run>,
    // Captured at submission. The editor selection can change while SQL runs.
    pub quick: Option<String>,
    pub submitted_scope: &'static str,
    pub stats: Option<radverk::db::live::Monitor>,
    pub stats_top: usize,
    pub transaction: bool,
    control: Option<Transaction>,
    pub database: Option<String>,
    pub messages: String,
    // Exclude the locally generated target header from shared diagnostics.
    message_start: usize,
    pub errors: Vec<(usize, usize)>,
    pub review: messages::Review,
    pub sources: Option<Sources>,
    pub revision: u64,
    pub document: Option<uuid::Uuid>,
    pub origin: Option<Box<radverk::db::execution::Origin>>,
    pub outcome: Option<Outcome>,
    // Plan tabs contain only the selected source.
    source_offset: usize,
    pub scroll: u16,
    pub wrapped: crate::document::Wrapped,
    pub current: usize,
    pub plan_position: Option<crate::plan::Position>,
    // The displayed grid lives in Tab.grid. Its slot here is empty.
    pub sets: Vec<Grid>,
}

/// Recorded session context for one row set, including table pages and plans.
/// This identifies the connection, not every object read by the batch.
pub(crate) struct ResultContext<'a> {
    pub profile: &'a radverk::storage::Profile,
    pub database: &'a str,
    pub mixed: bool,
}

impl Query {
    pub(crate) fn result_context(&self, set: usize) -> Option<ResultContext<'_>> {
        let origin = self.origin.as_deref()?;
        let database = origin.sets.get(set).filter(|db| !db.is_empty())?;
        Some(ResultContext {
            profile: origin.profile(),
            database,
            mixed: origin.mixed || *database != origin.database,
        })
    }

    pub(crate) fn result_label(&self, set: usize) -> String {
        let Some(context) = self.result_context(set) else {
            return "Source unconfirmed".into();
        };
        let p = context.profile;
        let suffix = if context.mixed { " · Mixed" } else { "" };
        format!(
            "{} · {} / {}{suffix}",
            p.environment, p.name, context.database
        )
    }

    pub(crate) fn diagnostics(&self) -> &str {
        self.messages.get(self.message_start..).unwrap_or_default()
    }

    pub fn can_monitor(&self) -> bool {
        self.run
            .as_ref()
            .is_some_and(|run| !run.waiting_for_keychain())
            && self.mode != Mode::Estimate
            && self.control.is_none()
    }
    pub fn has_output(&self) -> bool {
        self.session.is_some() || self.mode != Mode::Run
    }
}

impl App {
    pub fn query_target(&self) -> String {
        self.tab_target(self.current)
    }
    fn snapshot(&self, mode: Mode, limit: RowLimit, control: Option<Transaction>) -> Approval {
        let t = self.tab();
        let mut target = self.query_target();
        let (sql, selection) = match control {
            Some(action) => {
                target.push_str(&format!(
                    "\nTab {} · {}",
                    self.current + 1,
                    self.tab_label(self.current)
                ));
                (action.sql().to_owned(), None)
            }
            None => (t.editor.sql_input(), t.editor.selection_start()),
        };
        Approval {
            proposal: None,
            control,
            mode,
            limit,
            sql,
            selection,
            target,
            tab: t.id,
            session: t.query.session.as_ref().map(Session::id),
            profile_id: self.sources[t.target].profile.id.clone(),
            document: control
                .is_none()
                .then_some((t.editor.document_id, t.editor.revision)),
            sqlcmd: (t.sqlcmd && control.is_none())
                .then(|| t.file.as_ref().map(|d| d.path.clone())),
        }
    }
    pub(crate) fn can_rerun(&self) -> bool {
        let t = self.tab();
        let q = &t.query;
        q.plain_run
            && !t.busy()
            && !t.preview
            && !t.sqlcmd
            && !q.lost
            && !q.transaction
            && q.outcome == Some(Outcome::Complete)
            && t.status == Status::Done
            && t.submitted_sql().is_some()
            && self.sources.get(t.target).is_some_and(|s| {
                !s.retired
                    && q.database.as_ref() == Some(&s.profile.database)
                    && q.origin
                        .as_ref()
                        .is_some_and(|o| o.matches(&s.profile, q.sets.len()))
            })
    }
    fn rerun_snapshot(&self) -> Option<Approval> {
        if !self.can_rerun() {
            return None;
        }
        let t = self.tab();
        Some(Approval {
            proposal: None,
            control: None,
            mode: Mode::Run,
            limit: RowLimit::Standard,
            sql: t.submitted_sql()?.to_owned(),
            selection: None,
            target: self.query_target(),
            tab: t.id,
            session: t.query.session.as_ref().map(Session::id),
            profile_id: self.sources[t.target].profile.id.clone(),
            document: Some((t.editor.document_id, t.editor.revision)),
            sqlcmd: None,
        })
    }
    pub fn review_rerun(&mut self) {
        let Some(snapshot) = self.rerun_snapshot() else {
            self.notice =
                "Cannot repeat this submission safely. Check the target, outcome and transaction."
                    .into();
            return;
        };
        if self.prompt_password(self.tab().target, None) {
            return;
        }
        let mut review = Review::new(snapshot);
        review.rerun = true;
        self.dialog = Some(Dialog::Approve(Box::new(review)));
    }
    pub fn review_transaction(&mut self, action: Transaction) {
        if !self.live() || !self.tab().transaction_state().actions().contains(&action) {
            self.notice = "Transaction action unavailable in this tab.".into();
            return;
        }
        if self.prompt_query_password() {
            return;
        }
        self.active().editor.cancel_choices();
        let snapshot = self.snapshot(Mode::Run, RowLimit::Standard, Some(action));
        self.dialog = Some(Dialog::Approve(Box::new(Review::new(snapshot))));
    }
    pub fn run_editor(&mut self, mode: Mode) {
        self.request_sql(mode, RowLimit::Standard);
    }
    pub fn run_large(&mut self) {
        self.request_sql(Mode::Run, RowLimit::Large);
    }
    fn request_sql(&mut self, mode: Mode, limit: RowLimit) {
        if self.tab().query.lost {
            self.notice = "Session closed. Open a new tab.".into();
            return;
        }
        if self.tab().query.run.is_some()
            || self.tab().read.is_some()
            || self.tab().cell.pending.is_some()
        {
            self.notice = "A request is still running".into();
            return;
        }
        self.active().editor.cancel_choices();
        let snapshot = self.snapshot(mode, limit, None);
        if snapshot.sql.trim().is_empty() {
            self.notice = "No SQL to run".into();
            return;
        }
        if self.prompt_query_password() {
            return;
        }
        if snapshot.sqlcmd.is_some() {
            self.dialog = Some(Dialog::Sqlcmd(Some(start(move || {
                Ok(Review::sqlcmd(snapshot, Default::default()))
            }))));
        } else if limit == RowLimit::Large
            || mode == Mode::Profile
            || (mode == Mode::Run && radverk::db::execution::broad_write(&snapshot.sql))
            || self.environment(self.tab().target) == Environment::Prod
        {
            self.dialog = Some(Dialog::Approve(Box::new(Review::new(snapshot))));
        } else {
            self.submit(snapshot, None, None)
        }
    }
    pub fn run_quick(
        &mut self,
        proof: crate::library::quick::Proof,
        review: bool,
        summary: String,
        different: bool,
    ) {
        let snapshot = self.snapshot(Mode::Run, RowLimit::Standard, None);
        if !review && !radverk::db::execution::broad_write(&snapshot.sql) {
            self.submit(snapshot, None, Some(proof));
            return;
        }
        let mut r = Review::new(snapshot);
        if !summary.is_empty() {
            let text = format!("{summary}── SQL · bound parameters ──\n{}", r.snapshot.sql);
            r.body = ReviewBody::new(&r.snapshot.target, &text);
            r.body.sql_start =
                Document::plain(summary.trim_end(), REVIEW_WIDTH, Format::Sql).lines + 1;
        }
        r.quick = Some(proof);
        r.mismatch = different;
        self.dialog = Some(Dialog::Approve(Box::new(r)));
    }
    pub fn poll_sqlcmd(&mut self) {
        let Some(Dialog::Sqlcmd(job)) = &mut self.dialog else {
            return;
        };
        let Some(result) = poll(job) else { return };
        let result = result.unwrap_or_else(|error| Err(error.into()));
        self.dialog_scroll = 0;
        self.dialog = Some(match result {
            Ok(review) if review.verified => {
                self.dialog = None;
                self.approve(review);
                return;
            }
            Ok(review) => Dialog::Approve(Box::new(review)),
            Err(error) => Dialog::SqlcmdError(error),
        });
    }
    fn proposal_snapshot(&self, index: usize, mode: Mode) -> Option<Approval> {
        let p = self.agents.proposals.get(index)?;
        if !p.matches(self) {
            return None;
        }
        let tab = self.tab();
        Some(Approval {
            proposal: Some((index, p.revision)),
            control: None,
            mode,
            limit: RowLimit::Standard,
            sql: p.sql.clone(),
            target: format!(
                "Agent #{} {} · {} · revision {} · {}",
                p.client,
                p.origin,
                p.id,
                p.revision,
                p.target()
            ),
            selection: None,
            tab: tab.id,
            session: tab.query.session.as_ref().map(Session::id),
            profile_id: p.profile.id.clone(),
            document: None,
            sqlcmd: None,
        })
    }

    pub fn review_proposal(&mut self, index: usize, mode: Mode) -> Result<(), &'static str> {
        let snapshot = self
            .proposal_snapshot(index, mode)
            .ok_or("Select a tab on this proposal’s exact profile and database first.")?;
        if self.prompt_password(self.tab().target, None) {
            return Ok(());
        }
        self.dialog = Some(Dialog::Approve(Box::new(Review::new(snapshot))));
        Ok(())
    }

    pub fn approve(&mut self, review: Review) {
        if review.inspector.masked
            || review.inspector.view != crate::script_review::View::Sql
            || !review.body.allows_approval()
        {
            self.notice = "Display the SQL before approving.".into();
            return;
        }
        if (review.quick.is_some() || review.script.is_some())
            && (self.sources[self.tab().target].retired
                || self.tab().query.lost
                || self.tab().busy()
                || self.snapshot(
                    review.snapshot.mode,
                    review.snapshot.limit,
                    review.snapshot.control,
                ) != review.snapshot
                || review.quick.as_ref().is_some_and(|p| !p.matches(self)))
        {
            self.notice = "Target or SQL changed. Run again to review.".into();
            return;
        }
        if !review.verified
            && (review.quick.is_some()
                || review
                    .script
                    .as_ref()
                    .is_some_and(|s| !s.sources.includes.is_empty()))
        {
            let mut r = review;
            self.dialog = Some(Dialog::Sqlcmd(Some(start(move || {
                if let Some(q) = &r.quick
                    && let Err(e) = q.verify()
                {
                    return Ok(Err(format!("Quick Query · {e}")));
                }
                if r.script.as_ref().is_some_and(|s| !s.sources.unchanged()) {
                    return Ok(Err(
                        "Included file changed or unavailable. Press Esc and run again to review."
                            .into(),
                    ));
                }
                r.verified = true;
                Ok(Ok(r))
            }))));
            return;
        }
        let approval = review.snapshot;
        if review.rerun {
            if self.rerun_snapshot().as_ref() != Some(&approval) {
                self.notice = "Previous SQL or target changed. Review again.".into();
                return;
            }
            // Never replace edits or inherit temporary objects and session settings.
            let tab = self.blank(self.tab().target, "Rerun", &approval.sql);
            if tab.editor.file_text() != approval.sql {
                self.notice = "Cannot reproduce submitted SQL exactly.".into();
                return;
            }
            self.tabs.push(tab);
            self.current = self.tabs.len() - 1;
            self.tab_cursor = self.current;
            self.focus(Pane::Results);
            let fresh = self.snapshot(Mode::Run, RowLimit::Standard, None);
            self.submit(fresh, None, None);
            return;
        }
        if let Some((index, _)) = approval.proposal {
            self.poll_agents();
            if self.proposal_snapshot(index, approval.mode).as_ref() != Some(&approval) {
                self.notice = "Proposal, session or target changed. Review again.".into();
                return;
            }
            let estimate = approval.mode == Mode::Estimate;
            let target = self.tab().target;
            if let Err(message) = self.agents.proposals[index].authorize(estimate) {
                self.notice = message.into();
                return;
            }
            // Never reuse a tab's open transaction or preload runnable editor text.
            if !estimate {
                let tab = self.blank(target, "Agent result", "");
                self.tabs.push(tab);
                self.current = self.tabs.len() - 1;
                self.tab_cursor = self.current;
                self.focus(Pane::Results);
            }
            self.submit(approval, None, None);
            if !estimate {
                let tab = &self.tabs[self.current];
                self.agents.submitted(index, tab);
            }
            return;
        }
        if let Some(action) = approval.control
            && !self.tab().transaction_state().actions().contains(&action)
        {
            self.notice = "Transaction state changed. Review again.".into();
            return;
        }
        if self.tab().query.lost
            || self.snapshot(approval.mode, approval.limit, approval.control) != approval
        {
            self.notice = "Target or SQL changed. Run again to review.".into();
            return;
        }
        self.submit(approval, review.script, review.quick);
    }
    fn submit(
        &mut self,
        approval: Approval,
        script: Option<Script>,
        quick: Option<crate::library::quick::Proof>,
    ) {
        let quick_file = quick.as_ref().map(|q| q.file().to_string());
        let params = quick.map(|q| q.params).unwrap_or_default();
        self.submit_params(approval, script, quick_file, params);
    }
    pub(crate) fn run_procedure(
        &mut self,
        target: usize,
        name: &str,
        call: radverk::db::procedure::Call,
    ) {
        self.agents.cancel_edit();
        self.tabs.push(self.blank(target, name, ""));
        self.current = self.tabs.len() - 1;
        self.tab_cursor = self.current;
        self.focus(Pane::Results);
        let mut approval = self.snapshot(Mode::Run, RowLimit::Standard, None);
        approval.sql = call.sql;
        self.submit_params(approval, None, None, call.params);
    }
    fn submit_params(
        &mut self,
        mut approval: Approval,
        script: Option<Script>,
        quick_file: Option<String>,
        params: Vec<radverk::db::parameters::Parameter>,
    ) {
        let bound = !params.is_empty();
        let procedure = bound && quick_file.is_none();
        let sources = script.map(|script| {
            approval.sql = script.sql;
            script.sources
        });
        let mode = approval.mode;
        if mode != Mode::Run {
            let previous = self.tab();
            let name = if mode == Mode::Estimate {
                "Estimated plan"
            } else {
                "Query Profiler"
            };
            let mut next = self.blank(
                previous.target,
                name,
                if approval.proposal.is_some() {
                    ""
                } else {
                    &approval.sql
                },
            );
            next.query.database = previous.query.database.clone();
            next.sync_catalog(&self.sources[next.target]);
            self.tabs.push(next);
            self.current = self.tabs.len() - 1;
            self.tab_cursor = self.current;
            self.focus(Pane::Results);
        }
        let source = &self.sources[self.tabs[self.current].target];
        let profile = &source.profile;
        let tab = &mut self.tabs[self.current];
        let login_profile = || {
            let mut login = profile.clone();
            if let Some(database) = &tab.query.database {
                login.database.clone_from(database);
            }
            login
        };
        let first_line = if sources.is_some() {
            1
        } else {
            approval.selection.map_or(1, |(line, _)| line)
        };
        let run = match mode {
            Mode::Run => {
                let session = match approval.control {
                    Some(Transaction::Commit | Transaction::Rollback) => {
                        let Some(session) = &tab.query.session else {
                            self.notice = "No active session.".into();
                            return;
                        };
                        session
                    }
                    _ => tab
                        .query
                        .session
                        .get_or_insert_with(|| Session::with_config(login_profile(), source.login)),
                };
                if bound {
                    session.submit_bound(
                        approval.sql.clone(),
                        params,
                        profile.editor.query_timeout(),
                    )
                } else {
                    session.submit_with_limit(
                        approval.sql.clone(),
                        first_line,
                        profile.editor.query_timeout(),
                        approval.limit,
                    )
                }
            }
            _ => Session::analyze(
                login_profile(),
                source.login,
                mode,
                approval.sql.clone(),
                first_line,
            ),
        };
        match run {
            Err(message) => self.notice = message.into(),
            Ok(run) => {
                self.drag = None;
                self.last_click = None;
                tab.query.plain_run = mode == Mode::Run
                    && !tab.query.transaction
                    && quick_file.is_none()
                    && approval.control.is_none()
                    && approval.proposal.is_none()
                    && sources.is_none()
                    && !bound;
                tab.query.quick = quick_file;
                tab.query.private_sql = bound || sources.is_some() || approval.proposal.is_some();
                tab.last_sql = approval.sql;
                tab.start = Instant::now();
                tab.ms = 0;
                tab.status = Status::Running;
                tab.preview = false;
                tab.cell = Default::default();
                tab.grid = Grid::new(vec![Column::new("Result", "", 16)], vec![]);
                tab.query.mode = mode;
                tab.query.control = approval.control;
                tab.query.credential_failed = false;
                tab.query.run = Some(run);
                tab.query.sets.clear();
                tab.query.plan_position = None;
                tab.query.current = 0;
                tab.query.scroll = 0;
                tab.query.errors.clear();
                tab.query.review = Default::default();
                tab.query.sources = sources;
                tab.query.revision = tab.editor.revision;
                tab.query.document = Some(tab.editor.document_id);
                tab.query.origin = None;
                tab.query.outcome = None;
                tab.query.source_offset = if mode == Mode::Run { 0 } else { first_line - 1 };
                tab.query.submitted_scope = if procedure {
                    "Stored procedure"
                } else if approval.control.is_some() {
                    "Transaction control"
                } else if approval.proposal.is_some() {
                    "Agent proposal"
                } else if approval.selection.is_some() {
                    "Selection"
                } else {
                    "Script"
                };
                tab.query.messages =
                    format!("{} · {}\n", approval.target, tab.query.submitted_scope);
                tab.query.message_start = tab.query.messages.len();
                match mode {
                    Mode::Estimate => tab
                        .query
                        .messages
                        .push_str("Estimated plan · Separate session · No execution\n"),
                    Mode::Profile => tab.query.messages.push_str(
                        "Query Profiler · Separate session · IO, time and actual plans\n",
                    ),
                    Mode::Run if approval.limit == RowLimit::Large => tab
                        .query
                        .messages
                        .push_str("Large result · Up to 100,000 rows per result · 64 MiB total\n"),
                    Mode::Run => {}
                }
                // Expanded SQL can contain values and file contents never typed in this tab.
                if approval.proposal.is_none()
                    && mode != Mode::Estimate
                    && approval.control.is_none()
                    && !bound
                    && tab.query.sources.is_none()
                {
                    self.remember();
                }
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TransactionState {
    Ready,
    Open,
    Busy,
    Unavailable,
    Closed,
    Unknown,
}

impl TransactionState {
    pub fn actions(self) -> &'static [Transaction] {
        match self {
            Self::Ready => &[Transaction::Begin],
            Self::Open => &[Transaction::Commit, Transaction::Rollback],
            _ => &[],
        }
    }
}

impl Tab {
    pub fn editor_changed_since_run(&self) -> bool {
        self.query
            .document
            .map_or(self.preview, |id| id != self.editor.document_id)
            || self.query.revision != self.editor.revision
    }

    pub fn transaction_state(&self) -> TransactionState {
        use TransactionState::*;
        // The status changes with the profile and database. Only the session
        // knows whether it ended before the server confirmed the last request.
        let unconfirmed = self.query.outcome == Some(Outcome::Disconnected);
        if self.query.lost && !unconfirmed {
            Closed
        } else if self.query.lost || (self.query.transaction && self.query.session.is_none()) {
            Unknown
        } else if self.query.run.is_some() || self.read.is_some() || self.cell.pending.is_some() {
            Busy
        } else if self.preview || self.query.mode != Mode::Run {
            Unavailable
        } else if self.query.transaction {
            Open
        } else {
            Ready
        }
    }
    pub fn sync_catalog(&mut self, source: &Source) {
        let same = self
            .query
            .database
            .as_ref()
            .is_none_or(|db| db == &source.profile.database);
        self.editor.catalog = Some(if same {
            source.catalog.clone()
        } else {
            Default::default()
        });
        self.editor.cancel_choices()
    }
    pub fn change_result(&mut self, delta: isize) {
        let q = &mut self.query;
        if q.sets.is_empty() {
            return;
        }
        let next = q.current.saturating_add_signed(delta).min(q.sets.len() - 1);
        self.grid.messages = false;
        if next != q.current {
            q.sets[q.current] = std::mem::take(&mut self.grid);
            self.grid = std::mem::take(&mut q.sets[next]);
            q.current = next;
            q.plan_position = None;
        }
    }
    fn receiving_grid(&mut self) -> &mut Grid {
        if self.query.current + 1 == self.query.sets.len() {
            &mut self.grid
        } else {
            self.query.sets.last_mut().expect("metadata before rows")
        }
    }
    pub fn tx_overdue(&self, threshold: u64) -> bool {
        self.query.transaction
            && self
                .query
                .tx_since
                .is_some_and(|start| threshold > 0 && start.elapsed().as_secs() >= threshold)
    }

    fn record_submission(&mut self, status: &str, messages: &str, control: Option<Transaction>) {
        let now = chrono::Local::now().format("%H:%M:%S").to_string();
        let mut summary = format!("{now} · {status} · {} ms", self.ms);
        for rows in messages
            .lines()
            .filter(|l| l.ends_with(" affected"))
            .take(4)
        {
            summary.push_str(" · ");
            summary.extend(rows.chars().take(64));
        }
        let mut sql = None;
        summary.push_str(" · ");
        if let Some(action) = control {
            summary.push_str(match action {
                Transaction::Begin => "Begin",
                Transaction::Commit => "Commit",
                Transaction::Rollback => "Rollback",
            });
        } else if self.query.private_sql {
            summary.push_str("Protected SQL omitted");
        } else {
            summary.extend(
                self.last_sql
                    .chars()
                    .take(160)
                    .map(|c| if c.is_control() { ' ' } else { c }),
            );
            if self.last_sql.chars().nth(160).is_some() {
                summary.push('…')
            }
            if self.last_sql.len() <= 65536 && !self.last_sql.is_empty() {
                sql = Some(self.last_sql.clone())
            }
        }
        self.tx_log.push_back(Submission { summary, sql });
        if self.tx_log.len() > 50 {
            self.tx_log.pop_front();
        }
        self.query.tx_cursor = 0;
    }
    fn session_lost(&mut self, messages: &str) {
        if self.query.transaction || self.query.control.is_some() {
            self.record_submission("Outcome unknown", messages, self.query.control);
        }
        self.query.run = None;
        self.query.control = None;
        self.query.origin = None;
        self.query.outcome = Some(Outcome::Disconnected);
        self.query.lost = true;
        self.query.transaction = false;
        self.query.tx_since = None;
        self.query.scroll = 0;
        let start = self.query.messages.len();
        self.query.messages.push_str(messages);
        self.query.review.events = vec![radverk::db::execution::Diagnostic {
            range: start..self.query.messages.len(),
            warning: false,
        }];
        self.status = Status::Disconnected;
        self.grid.messages = true;
        if !self.query.sets.is_empty() {
            self.receiving_grid().partial = true;
        }
    }
    pub fn apply_event(&mut self, event: Event) {
        match event {
            Event::Columns(cols) => {
                let mut grid = Grid::new(cols, vec![]);
                grid.col = grid.cols.iter().position(|c| c.pinned).unwrap_or(0);
                if self.query.sets.is_empty() {
                    grid.messages = self.grid.messages;
                    self.grid = std::mem::take(&mut grid);
                }
                self.query.sets.push(grid);
            }
            Event::Rows(rows) => self.receiving_grid().append(rows),
            Event::Partial => self.receiving_grid().partial = true,
            Event::Finished(mut r) => {
                if r.outcome == Outcome::Disconnected {
                    let offset = self.query.messages.len();
                    self.session_lost(&r.messages);
                    for d in &mut r.diagnostics {
                        d.range.start += offset;
                        d.range.end += offset;
                    }
                    if !r.diagnostics.is_empty() {
                        self.query.review.events = r.diagnostics;
                    }
                    return;
                }
                let control = self.query.control.take();
                if let Some(action) = control {
                    // Transaction SQL has no corresponding editor lines.
                    r.errors.clear();
                    if r.outcome == Outcome::Complete
                        && (r.transaction != (action == Transaction::Begin)
                            || !self.query.sets.is_empty())
                    {
                        r.outcome = Outcome::Failed;
                        r.messages.push_str(
                            "Transaction change not confirmed. Check session settings.\n",
                        );
                    }
                }
                let complete = r.outcome == Outcome::Complete;

                self.query.origin = r.origin.take();
                if let Some(origin) = self.query.origin.as_mut() {
                    origin.mixed |= origin.database != r.database
                        || self
                            .query
                            .database
                            .as_ref()
                            .is_some_and(|db| *db != origin.database)
                        || r.login_failed;
                }
                self.status = match r.outcome {
                    Outcome::Complete if let Some(action) = control => match action {
                        Transaction::Begin => Status::TransactionStarted,
                        Transaction::Commit => Status::Committed,
                        Transaction::Rollback => Status::RolledBack,
                    },
                    Outcome::Complete if r.partial => Status::Partial,
                    Outcome::Complete => match self.query.mode {
                        Mode::Run => Status::Done,
                        Mode::Estimate => Status::EstimatedPlan,
                        Mode::Profile => Status::Profiled,
                    },
                    Outcome::Failed => Status::Failed,
                    Outcome::Cancelled => Status::Cancelled,
                    Outcome::TimedOut => Status::TimedOut,
                    Outcome::Disconnected => unreachable!(),
                };
                self.query.credential_failed =
                    r.login_failed && self.query.run.as_ref().is_some_and(Run::credential_failed);
                self.query.run = None;
                self.query.outcome = Some(r.outcome);
                self.query.lost = r.login_failed;
                if !r.transaction || !self.query.transaction {
                    self.tx_log.clear();
                    self.query.tx_since = r.transaction.then(Instant::now);
                }
                if r.transaction {
                    self.record_submission(self.status.label(), &r.messages, control);
                }
                if !complete && !r.login_failed && self.query.mode != Mode::Estimate {
                    r.messages.push_str("\nResults may be incomplete. Earlier writes may have taken effect. Check F12 before retrying.\n");
                }
                self.query.transaction = r.transaction;
                self.query.database = Some(r.database);
                self.query
                    .append_messages(&r.messages, r.errors, r.diagnostics);
                if !complete && !self.query.sets.is_empty() {
                    self.receiving_grid().partial = true;
                }
                self.grid.messages = !complete || self.query.sets.is_empty();
            }
        }
    }
    // Only refresh committed changes. A rollback, failed query or plan estimate
    // must not replace the object tree.
    pub fn poll_query(&mut self, source: &Source) -> bool {
        let Some(run) = &mut self.query.run else {
            return false;
        };
        if matches!(self.status, Status::Running | Status::WaitingForCredentials) {
            self.status = if run.waiting_for_keychain() {
                Status::WaitingForCredentials
            } else {
                Status::Running
            };
        }
        let mut refresh = false;
        let (events, disconnected) = receive_tick(&mut run.events);
        self.ms = run
            .finished_at()
            .unwrap_or_else(Instant::now)
            .saturating_duration_since(self.start)
            .as_millis();
        for event in events {
            if let Event::Finished(result) = &event {
                refresh = self.designed
                    && result.outcome == Outcome::Complete
                    && !result.transaction
                    && self.query.mode == Mode::Run
                    && matches!(self.query.control, None | Some(Transaction::Commit));
            }
            self.apply_event(event);
        }
        if disconnected && self.query.run.is_some() {
            self.session_lost("Session lost · Outcome unknown. Open a new tab.\n");
        }
        if self.query.run.is_none() {
            self.sync_catalog(source)
        }
        refresh
    }
}

// One append per result per tick keeps sorting and filtering out of the
// per-batch loop. Never move rows across a result or status boundary.
fn receive_tick(receiver: &mut tokio::sync::mpsc::Receiver<Event>) -> (Vec<Event>, bool) {
    let mut events = Vec::new();
    // Bound both tiny events and the amount of grid work. A batch that
    // crosses the cell budget stays intact, and even a wide batch progresses.
    let mut cells = 0;
    for _ in 0..receiver.max_capacity() {
        match receiver.try_recv() {
            Ok(Event::Rows(rows)) => {
                cells += rows.len() * rows.first().map_or(0, Vec::len);
                if let Some(Event::Rows(pending)) = events.last_mut() {
                    pending.extend(rows);
                } else {
                    events.push(Event::Rows(rows));
                }
                if cells >= 16 * 1024 {
                    break;
                }
            }
            Ok(event) => events.push(event),
            Err(TryRecvError::Empty) => break,
            Err(TryRecvError::Disconnected) => return (events, true),
        }
    }
    (events, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use radverk::grid::Value::Number;

    #[test]
    fn tick_drains_more_than_eight_batches_but_leaves_excess_work_queued() {
        let (tx, mut rx) = tokio::sync::mpsc::channel(24);
        for n in 0..24 {
            tx.try_send(Event::Rows((0..1024).map(|_| vec![Number(n)]).collect()))
                .unwrap();
        }
        let (events, closed) = receive_tick(&mut rx);
        assert!(!closed);
        assert!(
            matches!(events.as_slice(), [Event::Rows(rows)] if rows.len()==16384 && rows.last().unwrap()[0]==Number(15))
        );
        assert_eq!(rx.len(), 8);
        let (events, _) = receive_tick(&mut rx);
        assert!(
            matches!(events.as_slice(), [Event::Rows(rows)] if rows.len()==8192 && rows[0][0]==Number(16))
        );
        assert!(rx.is_empty());
    }

    #[test]
    fn one_append_per_result_keeps_filter_selection_and_partial_boundary() {
        let mut app = crate::tests::query_fixture("DEV");
        let tab = app.active();
        let columns = || Event::Columns(vec![Column::new("id", "int", 8)]);
        let row = |n| Event::Rows(vec![vec![Number(n)]]);
        tab.apply_event(columns());
        tab.apply_event(Event::Rows(vec![vec![Number(4)], vec![Number(2)]]));
        tab.grid.filter = ":1 > 0".into();
        tab.grid.sort_by(0);
        tab.grid.select(0, 0, false);
        tab.grid.select(1, 0, true);
        let (tx, mut rx) = tokio::sync::mpsc::channel(8);
        for e in [
            row(3),
            row(0),
            row(1),
            Event::Partial,
            columns(),
            row(7),
            row(6),
        ] {
            tx.try_send(e).unwrap();
        }
        let (events, closed) = receive_tick(&mut rx);
        assert!(!closed);
        assert!(
            matches!(events.as_slice(),[Event::Rows(a),Event::Partial,Event::Columns(_),Event::Rows(b)] if a.len()==3 && b.len()==2)
        );
        for e in events {
            tab.apply_event(e);
        }
        assert!(tab.grid.partial);
        assert_eq!(tab.grid.visible, [4, 1, 2, 0]);
        assert_eq!(tab.grid.selection().0, 1..=3);
        assert_eq!(tab.grid.row, 3);
        tab.change_result(1);
        assert!(!tab.grid.partial);
        assert_eq!(tab.grid.rows[0][0], Number(7));
        assert_eq!(tab.grid.rows[1][0], Number(6));
    }
}
