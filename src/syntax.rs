//! Debounced local diagnostics. One helper at a time, independent of SQL sessions.
use crate::{
    app::{
        Action::{self, Editor},
        App, Dialog,
    },
    sql_tools::{Job, Operation, Output, poll},
};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    ToggleSyntax,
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

#[derive(Debug, serde::Deserialize, PartialEq)]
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
    pub errors: Vec<Diagnostic>,
    pub selected: Option<usize>,
    pub status: Option<Pause>,
    document: Option<(uuid::Uuid, u64)>,
    due: Option<Instant>,
    job: Option<Job>,
}

impl Live {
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
        if live.document != document {
            live.errors.clear();
            live.selected = None;
            live.document = document;
            // An absent or incompatible helper shouldn't be started after each pause.
            // Toggling checks back on explicitly retries discovery.
            if live.status != Some(Pause::Unavailable) {
                live.status = None;
                live.due = document.map(|_| now + PAUSE);
            }
            changed = true;
        }

        // A new deadline invalidates a running job, even when the user
        // switches away and back to the same unchanged document.
        if let Some(result) = live.job.as_mut().and_then(poll) {
            live.job = None;
            match result {
                Ok(Output::Diagnostics(errors)) if live.due.is_none() && document.is_some() => {
                    live.errors = errors;
                    changed = true;
                }
                // A failed helper affects all tabs, even if the request became
                // stale during startup. Don't respawn on every editing pause.
                Err(_) => {
                    live.status = Some(Pause::Unavailable);
                    live.due = None;
                    changed = true;
                }
                _ => {}
            }
        }
        if live.job.is_none() && live.due.is_some_and(|due| now >= due) {
            live.due = None;
            let sql = tab.editor.text();
            if sql.len() > MAX_BYTES {
                live.status = Some(Pause::TooLarge);
                changed = true;
            } else if !sql.trim().is_empty() {
                live.job = Some(self.sql_worker.submit(Operation::Diagnostics, sql, 0..0));
            }
        }
        changed
    }

    pub fn syntax_action(&mut self, action: Command) {
        let live = &mut self.syntax;
        match action {
            ToggleSyntax => {
                live.disabled = !live.disabled;
                live.job = None;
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
                let body = if let Some((i, error)) = live.current() {
                    format!(
                        "Error {} of {} · Line {}, column {}\n\n{}",
                        i + 1,
                        live.errors.len(),
                        error.line,
                        error.column,
                        error.message.replace(char::is_control, " ")
                    )
                } else if live.status == Some(Pause::Unavailable) {
                    "Install or update the SQL helper, then toggle live syntax checks off and on. See README.".into()
                } else {
                    return;
                };
                self.dialog_scroll = 0;
                self.dialog = Some(Dialog::Syntax(body));
            }
            SyntaxJump(_) | SyntaxStep(_) => {
                let count = live.errors.len();
                if count == 0 {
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
        for change in 0..3 {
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
                _ => app.act(ToggleSyntax),
            }
            let sent = tx.send(Ok(Output::Diagnostics(vec![Diagnostic {
                line: 1,
                column: 1,
                message: "stale".into(),
            }])));
            assert_eq!(sent.is_err(), app.syntax.disabled);
            app.poll_syntax(start + Duration::from_millis(200));
            assert!(app.syntax.errors.is_empty() && app.syntax.job.is_none());
        }
        assert_eq!(app.syntax.timeout(now), Duration::MAX);
        app.act(ToggleSyntax);
        app.poll_syntax(now);
        assert_eq!(app.syntax.timeout(now), PAUSE);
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
