use crate::{
    app::{Action, App, Dialog},
    document::{Document, Format},
    query::{REVIEW_WIDTH, ReviewBody},
    workspace::{Job, poll, start},
};
use radverk::{
    db::{Database, profiler::Trace},
    storage::Profile,
};
use std::sync::mpsc::{self, Receiver};
use std::time::Instant;
use tokio_util::sync::CancellationToken;

pub struct Panel {
    pub review: Option<ReviewBody>,
    pub name: String,
    profile: Profile,
    database: Database,
    trace: Option<Trace>,
    job: Option<Job<()>>,
    pub stop: CancellationToken,
    updates: Option<Receiver<Document>>,
    pub events: Document,
    start: Instant,
    elapsed: Option<u64>,
    pub status: &'static str,
}

impl Panel {
    pub fn seconds(&self) -> u64 {
        self.elapsed
            .unwrap_or_else(|| self.start.elapsed().as_secs())
    }
    pub fn running(&self) -> bool {
        self.job.is_some()
    }
    pub fn tick(&mut self) {
        if let Some(rx) = &self.updates
            && let Ok(events) = rx.try_recv()
        {
            self.events = events;
            self.status = "Live · UTC · Latest 100 · SQL clipped at 400";
        }
        if let Some(result) = poll(&mut self.job) {
            self.elapsed = Some(self.seconds());
            self.status = result.err().unwrap_or("Stopped · Session removed");
            self.updates = None;
        }
    }
    pub fn target(&self) -> String {
        format!(
            "{} · {} · {}",
            self.profile.environment, self.profile.name, self.database.name
        )
    }
}

impl App {
    pub fn profiler(&mut self) {
        let Some(db) = self
            .databases
            .as_ref()
            .and_then(|d| d.entries.get(self.table))
        else {
            self.notice = "Select a database first.".into();
            return;
        };
        let trace = match Trace::new(db) {
            Ok(t) => t,
            Err(e) => {
                self.notice = e.into();
                return;
            }
        };
        let p = &self.sources[self.target].profile;
        let target = format!(
            "{} · {} · {}:{} / {}",
            p.environment, p.name, p.host, p.port, db.name
        );
        let name = trace.name().to_owned();
        let body = format!(
            "Create a server Extended Events session for this database.\n{name}\n\nOther sessions may include sensitive SQL and literals.\nOnly start with permission to capture batches and RPCs.\n\nRolling memory buffer. Events can be lost. F6 stops capture.\nRadverk requests removal after 60 seconds or on stop.\nIf disconnected, check the session on the server."
        );
        self.dialog = Some(Dialog::Profiler(Box::new(Panel {
            review: Some(ReviewBody::new(&target, &body)),
            name,
            profile: p.clone(),
            database: db.clone(),
            trace: Some(trace),
            job: None,
            stop: Default::default(),
            updates: None,
            events: Default::default(),
            start: Instant::now(),
            elapsed: None,
            status: "Starting…",
        })));
    }

    pub fn profiler_action(&mut self, action: Action) {
        let Some(Dialog::Profiler(panel)) = &mut self.dialog else {
            return;
        };
        if panel.running() {
            if matches!(action, Action::Dismiss | Action::Cancel) {
                panel.stop.cancel();
            }
            return;
        }
        if action == Action::Dismiss || (action == Action::Confirm && panel.review.is_none()) {
            self.dialog = None;
            return;
        }
        let Some(review) = &mut panel.review else {
            return;
        };
        if let Action::ScrollReview(delta) = action {
            review.top = review.top.saturating_add_signed(delta);
            return;
        }
        if action != Action::Confirm || !review.can_approve {
            return;
        }
        let source = &self.sources[self.target];
        if source.profile != panel.profile
            || self
                .databases
                .as_ref()
                .and_then(|d| d.entries.get(self.table))
                != Some(&panel.database)
        {
            self.dialog = None;
            self.notice = "Target changed. Nothing sent.".into();
            return;
        }
        panel.review = None;
        panel.start = Instant::now();
        self.dialog_scroll = 0;
        let (tx, rx) = mpsc::sync_channel(1);
        panel.updates = Some(rx);
        let trace = panel.trace.take().unwrap();
        let profile = panel.profile.clone();
        let login = source.login;
        let stop = panel.stop.clone();
        panel.job = Some(start(move || {
            trace.run(profile, login, stop, |text| {
                let body = if text.is_empty() {
                    "Waiting for completed statements…"
                } else {
                    &text
                };
                let doc = Document::plain(body, REVIEW_WIDTH, Format::Value);
                !matches!(tx.try_send(doc), Err(mpsc::TrySendError::Disconnected(_)))
            })
        }));
    }
}
