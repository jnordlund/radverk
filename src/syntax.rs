//! Debounced local diagnostics. One helper at a time, independent of SQL sessions.
use crate::{
    app::{
        Action::{self, Editor},
        App, Dialog,
    },
    editor::highlight::Span,
    sql_tools::{Job, Output, poll},
};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    ToggleSyntax,
    SyntaxDelay,
    SyntaxStep(bool),
    SyntaxJump(usize),
    SyntaxDetails,
}

impl From<Command> for Action {
    fn from(command: Command) -> Self {
        Self::SyntaxCommand(command)
    }
}

use Command::*;

const PAUSE: Duration = Duration::from_millis(400);
const MAX_BYTES: usize = 1024 * 1024;

#[derive(Clone, Debug, serde::Deserialize, PartialEq)]
pub struct Diagnostic {
    pub line: usize,
    pub column: usize,
    pub message: String,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Pause {
    Unavailable,
    TooLarge,
}

#[derive(Default)]
pub struct Live {
    pub disabled: bool,
    delay: usize,
    counts: std::collections::HashMap<uuid::Uuid, (u64, usize)>,
    pub errors: Vec<Diagnostic>,
    highlights: Vec<Span>,
    catalog: Option<crate::workspace::Catalog>,
    pub selected: Option<usize>,
    pub status: Option<Pause>,
    document: Option<(uuid::Uuid, u64)>,
    due: Option<Instant>,
    job: Option<Job>,
}

impl Live {
    pub fn delay(&self) -> Duration {
        [
            PAUSE,
            Duration::from_millis(800),
            Duration::from_millis(1500),
            Duration::from_millis(200),
        ][self.delay]
    }
    pub fn checking(&self) -> bool {
        self.job.is_some() || self.due.is_some()
    }
    pub fn matches(&self, t: &crate::app::Tab) -> bool {
        !self.disabled
            && !t.sqlcmd
            && self.document == Some((t.editor.document_id, t.editor.revision))
    }
    fn same_catalog(&self, t: &crate::app::Tab) -> bool {
        match (&self.catalog, &t.editor.catalog) {
            (Some(a), Some(b)) => std::sync::Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }
    pub fn highlights(&self, t: &crate::app::Tab) -> &[Span] {
        if self.matches(t) && self.same_catalog(t) {
            &self.highlights
        } else {
            &[]
        }
    }
    pub fn count(&self, t: &crate::app::Tab) -> usize {
        if self.disabled || t.sqlcmd {
            return 0;
        }
        if self.matches(t) && !self.errors.is_empty() {
            return self.errors.len();
        }
        self.counts
            .get(&t.editor.document_id)
            .filter(|(rev, _)| *rev == t.editor.revision)
            .map_or(0, |(_, n)| *n)
    }
    pub fn timeout(&self, now: Instant) -> Duration {
        if self.job.is_some() {
            Duration::from_millis(40)
        } else {
            self.due
                .map_or(Duration::MAX, |due| due.saturating_duration_since(now))
        }
    }
    pub fn current(&self) -> Option<(usize, &Diagnostic)> {
        let index = self.selected.unwrap_or(0);
        self.errors.get(index).map(|error| (index, error))
    }
}

impl App {
    // Called after input, restores and background changes, before drawing. Do
    // not use App::busy: a typing pause shouldn't redraw the editor at 50 Hz.
    pub fn poll_syntax(&mut self, now: Instant) -> bool {
        let tab = &self.tabs[self.current];
        let live = &mut self.syntax;
        let document = (!live.disabled && !tab.sqlcmd && tab.restoring.is_none())
            .then_some((tab.editor.document_id, tab.editor.revision));
        let mut changed = false;
        if live.document != document || (document.is_some() && !live.same_catalog(tab)) {
            live.highlights.clear();
            live.catalog = document.and(tab.editor.catalog.clone());
            live.counts
                .retain(|id, _| self.tabs.iter().any(|t| t.editor.document_id == *id));
            live.errors.clear();
            live.selected = None;
            live.document = document;
            // An absent or incompatible helper shouldn't be started after each pause.
            // Toggling checks back on explicitly retries discovery.
            if live.status != Some(Pause::Unavailable) {
                live.status = None;
                live.due = document.map(|_| now + live.delay());
            }
            changed = true;
        }

        // A new deadline invalidates a running job, even when the user
        // switches away and back to the same unchanged document.
        if let Some(result) = live.job.as_mut().and_then(poll) {
            live.job = None;
            match result {
                Ok(output) if live.due.is_none() && document.is_some() => {
                    let errors = match output {
                        Output::Analysis {
                            diagnostics,
                            highlights,
                        } => {
                            live.highlights = highlights;
                            diagnostics
                        }
                        // Older helpers and incomplete scripts still provide diagnostics.
                        Output::Diagnostics(errors) => errors,
                        _ => unreachable!("worker validates the operation"),
                    };
                    live.counts
                        .insert(tab.editor.document_id, (tab.editor.revision, errors.len()));
                    live.errors = errors;
                    changed = true;
                }
                // A failed helper affects all tabs, even if the request became
                // stale during startup. Don't respawn on every editing pause.
                Err(_) => {
                    live.counts.clear();
                    live.status = Some(Pause::Unavailable);
                    live.due = None;
                    changed = true;
                }
                _ => {}
            }
        }
        if live.job.is_none() && live.due.is_some_and(|due| now >= due) {
            changed = true;
            live.due = None;
            let sql = tab.editor.text();
            if sql.len() > MAX_BYTES {
                live.status = Some(Pause::TooLarge);
                changed = true;
            } else if !sql.trim().is_empty() {
                live.job = Some(
                    self.sql_worker
                        .analyze(sql, live.catalog.clone().unwrap_or_default()),
                );
            }
        }
        let caret = tab.editor.caret();
        if let Some(i) = live
            .errors
            .iter()
            .position(|e| e.line == caret.row + 1 && e.column == caret.col + 1)
            && live.selected != Some(i)
        {
            live.selected = Some(i);
            changed = true;
        }
        changed
    }

    pub fn syntax_action(&mut self, action: Command) {
        let live = &mut self.syntax;
        match action {
            SyntaxDelay => {
                live.delay = (live.delay + 1) % 4;
                if live.due.is_some() {
                    live.due = Some(Instant::now() + live.delay())
                }
                self.notice = format!("Local syntax delay · {} ms", live.delay().as_millis());
            }
            ToggleSyntax => {
                live.counts.clear();
                live.disabled = !live.disabled;
                live.job = None;
                live.highlights.clear();
                live.catalog = None;
                live.errors.clear();
                live.selected = None;
                live.status = None;
                live.document = None;
                live.due = None;
                self.notice = if live.disabled {
                    "Live syntax checks off"
                } else {
                    "Live syntax checks on"
                }
                .into();
            }
            SyntaxDetails => {
                if live.status == Some(Pause::Unavailable) {
                    self.dialog_scroll = 0;
                    self.dialog = Some(Dialog::Syntax("Install or update the SQL helper, then toggle live syntax checks off and on. See README.".into()));
                } else {
                    self.open_sql_review(true)
                }
            }
            SyntaxJump(_) | SyntaxStep(_) => {
                let count = live.errors.len();
                if count == 0 || !live.matches(&self.tabs[self.current]) {
                    self.notice = "No local syntax errors to navigate.".into();
                    return;
                }
                let index = match action {
                    SyntaxJump(i) => i,
                    SyntaxStep(true) => live.selected.map_or(0, |i| (i + 1) % count),
                    _ => (live.selected.unwrap_or(0) + count - 1) % count,
                };
                if let Some(error) = live.errors.get(index) {
                    live.selected = Some(index);
                    self.tabs[self.current].editor.jump_to_syntax(error);
                    self.act(Editor);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::highlight::Role;
    use tokio::sync::oneshot;

    fn stale_job(app: &mut App) -> oneshot::Sender<radverk::storage::Result<Output>> {
        let (tx, rx) = oneshot::channel();
        app.syntax.due = None;
        app.syntax.job = Some(rx);
        tx
    }

    #[test]
    fn coalesces_edits_and_rejects_late_replies_after_tab_round_trip_or_disable() {
        let mut app = App::new();
        let now = Instant::now();
        app.poll_syntax(now);
        for change in 0..4 {
            let tx = stale_job(&mut app);
            let start = now + Duration::from_secs(change);
            match change {
                0 => {
                    for i in 0..4 {
                        app.active().editor.insert("x");
                        app.poll_syntax(start + Duration::from_millis(i * 50));
                    }
                    assert_eq!(
                        app.syntax.due,
                        Some(start + Duration::from_millis(150) + PAUSE)
                    );
                }
                1 => {
                    app.act(Action::Switch(1));
                    app.poll_syntax(start);
                    app.act(Action::Switch(0));
                    app.poll_syntax(start);
                }
                2 => {
                    app.active().editor.catalog = Some(Default::default());
                    app.poll_syntax(start);
                }
                _ => app.act(ToggleSyntax),
            }
            let sent = tx.send(Ok(Output::Analysis {
                highlights: vec![Span(0, 0, 1, Role::Function)],
                diagnostics: vec![Diagnostic {
                    line: 1,
                    column: 1,
                    message: "stale".into(),
                }],
            }));
            assert_eq!(sent.is_err(), app.syntax.disabled);
            app.poll_syntax(start + Duration::from_millis(200));
            assert!(app.syntax.errors.is_empty() && app.syntax.job.is_none());
            assert!(app.syntax.highlights.is_empty());
        }
        assert_eq!(app.syntax.timeout(now), Duration::MAX);
        app.act(ToggleSyntax);
        app.poll_syntax(now);
        assert_eq!(app.syntax.timeout(now), PAUSE);
    }

    #[test]
    fn only_current_colors_reach_the_editor_and_large_scripts_fall_back() {
        let mut app = App::new();
        let now = Instant::now();
        app.poll_syntax(now);
        stale_job(&mut app)
            .send(Ok(Output::Analysis {
                diagnostics: vec![],
                highlights: vec![Span(0, 0, 6, Role::Keyword)],
            }))
            .unwrap();
        app.poll_syntax(now);
        assert_eq!(app.syntax.highlights(app.tab()).len(), 1);
        app.active().editor.insert("x");
        assert!(app.syntax.highlights(app.tab()).is_empty());
        app.active().editor = crate::editor::Editor::new(&"x".repeat(MAX_BYTES + 1));
        app.poll_syntax(now);
        app.poll_syntax(now + PAUSE);
        assert_eq!(app.syntax.status, Some(Pause::TooLarge));
        assert!(app.syntax.highlights.is_empty() && app.syntax.job.is_none());
    }

    #[test]
    fn unavailable_helper_is_non_modal_and_editing_stays_available() {
        let mut app = App::new();
        let now = Instant::now();
        app.poll_syntax(now);
        let tx = stale_job(&mut app);
        app.active().editor.insert("x");
        app.poll_syntax(now);
        tx.send(Err("No helper".into())).unwrap();
        assert!(app.poll_syntax(now));
        assert!(app.syntax.status.is_some() && app.dialog.is_none());
        app.act(Editor);
        app.input(crossterm::event::Event::Paste("SELECT 1".into()));
        assert!(app.tab().editor.text().contains("SELECT 1"));
        app.poll_syntax(now);
        assert_eq!(app.syntax.timeout(now), Duration::MAX);
    }
}
