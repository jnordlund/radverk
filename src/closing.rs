//! Closing is a plan over tab IDs and document revisions, never a list of positions.
use crate::app::{Action, App, Dialog, Pane, Tab};
use std::collections::BTreeSet;
use uuid::Uuid;

#[derive(Default)]
pub struct Plan {
    tabs: Vec<(Uuid, Uuid, u64)>,
    pub cursor: usize,
    discard: BTreeSet<Uuid>,
    pub waiting: bool,
    pub message: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmd {
    Move(isize),
    Select(usize),
    Discard,
    Wait,
    Keep,
    Finish,
}
impl From<Cmd> for Action {
    fn from(c: Cmd) -> Action {
        Self::Closing(c)
    }
}
impl Plan {
    pub fn indices(&self, app: &App) -> Vec<usize> {
        self.tabs
            .iter()
            .filter_map(|(id, _, _)| app.tabs.iter().position(|t| t.id == *id))
            .collect()
    }
    pub fn marked(&self, t: &Tab) -> bool {
        self.discard.contains(&t.id)
    }
}
impl App {
    pub fn keeping(&self, t: &Tab) -> bool {
        self.recovery.kept.get(&t.id) == Some(&(t.editor.document_id, t.editor.revision))
    }
    pub fn closing_busy(&self, quit: bool) -> bool {
        self.recovery.job.is_some()
            || self
                .closing
                .indices(self)
                .iter()
                .any(|&i| self.tabs[i].busy())
            || quit
                && (self.clipboard.is_some()
                    || self.result_layouts.busy()
                    || self.comparison.busy()
                    || self.profiler_filters.busy()
                    || self.formats.presets.busy()
                    || self.exporting.is_some()
                    || self.connections.saving_stars.is_some()
                    || self.project.busy())
    }
    pub fn begin_close(&mut self, quit: bool, indices: Vec<usize>) {
        if self.minimized_profiler.is_some() && (quit || indices.len() == self.tabs.len()) {
            self.profiler();
            return;
        }
        if self.bacpac.is_some() && (quit || indices.len() == self.tabs.len()) {
            self.resume_bacpac();
            return;
        }
        if indices.is_empty() {
            return;
        }
        let mut plan = Plan::default();
        for &i in &indices {
            let t = &self.tabs[i];
            plan.tabs
                .push((t.id, t.editor.document_id, t.editor.revision));
        }
        plan.cursor = indices
            .iter()
            .position(|&i| {
                self.tabs[i].query.transaction || self.tabs[i].busy() || self.tabs[i].editor.dirty()
            })
            .unwrap_or(0);
        self.closing = plan;
        if !self.closing_busy(quit)
            && !self.agents.active()
            && indices
                .iter()
                .all(|&i| !self.tabs[i].editor.dirty() && !self.tabs[i].query.transaction)
        {
            self.finish_close(quit);
        } else if !self.too_small {
            self.agents.pause_for_close();
            self.dialog_scroll = 0;
            self.dialog = Some(Dialog::Discard(quit));
        }
    }
    fn finish_close(&mut self, quit: bool) {
        self.dialog = None;
        if quit {
            self.agents = Default::default();
            self.close(true);
            return;
        }
        if self.closing.tabs.len() == 1 && self.tab().id == self.closing.tabs[0].0 {
            self.close(false);
            return;
        }
        let keep = self.tabs[self.tab_cursor].id;
        self.tabs
            .retain(|t| !self.closing.tabs.iter().any(|v| v.0 == t.id));
        if self.tabs.is_empty() {
            self.tabs.push(self.blank(self.target, "untitled", ""))
        }
        self.current = self.tabs.iter().position(|t| t.id == keep).unwrap_or(0);
        self.focus(Pane::Queries)
    }
    pub fn save_all(&mut self, indices: Vec<usize>) {
        let mut unnamed = std::collections::VecDeque::new();
        for i in indices {
            let t = &mut self.tabs[i];
            if t.saving.is_none() && !t.editor.dirty() {
                continue;
            }
            self.closing.discard.remove(&t.id);
            if !t.save_current() {
                unnamed.push_back(t.id)
            }
        }
        if !unnamed.is_empty() {
            self.dialog = None;
            self.next_save_as(unnamed)
        }
    }
    pub(crate) fn finish_waiting_close(&mut self) {
        if let Some(Dialog::Discard(quit)) = self.dialog
            && self.closing.waiting
            && !self.closing_busy(quit)
        {
            self.close_action(Cmd::Finish.into());
        }
    }
    pub fn close_action(&mut self, a: Action) {
        use Action::*;
        let Some(Dialog::Discard(quit)) = self.dialog else {
            return;
        };
        if a == Dismiss {
            self.dialog = None;
            self.closing = Default::default();
            return;
        }
        let ids = self.closing.indices(self);
        if ids.len() != self.closing.tabs.len()
            || quit && ids.len() != self.tabs.len()
            || ids.iter().enumerate().any(|(j, &i)| {
                let t = &self.tabs[i];
                self.closing.tabs[j] != (t.id, t.editor.document_id, t.editor.revision)
            })
        {
            self.dialog = None;
            self.notice = "Documents changed. Review again.".into();
            return;
        }
        let i = ids[self.closing.cursor];
        let t = &self.tabs[i];
        let busy = self.closing_busy(quit);
        match a {
            Closing(Cmd::Select(j)) if j < ids.len() => {
                self.closing.cursor = j;
                self.dialog_scroll = 0
            }
            Closing(Cmd::Move(d)) => {
                self.closing.cursor = self
                    .closing
                    .cursor
                    .saturating_add_signed(d)
                    .min(ids.len() - 1);
                self.dialog_scroll = 0
            }
            Closing(Cmd::Discard) if t.editor.dirty() => {
                if !self.closing.discard.remove(&t.id) {
                    self.closing.discard.insert(t.id);
                }
            }
            Closing(Cmd::Keep) if self.live() && t.editor.dirty() => {
                self.closing.discard.remove(&t.id);
                self.keep_draft(i)
            }
            SaveAll => self.save_all(ids),
            Save if t.editor.dirty() || t.saving.is_some() => {
                self.closing.discard.remove(&t.id);
                if !self.tabs[i].save_current() {
                    self.dialog = None;
                    self.act(Switch(i));
                    self.act(SaveAs)
                }
            }
            Transactions if t.query.transaction => {
                self.dialog = None;
                self.act(Switch(i));
                self.act(Transactions)
            }
            Agents => {
                self.dialog = None;
                self.act(Agents)
            }
            Cancel if t.query_running() => {
                if let Some(run) = &t.query.run {
                    run.cancel();
                    self.tabs[i].status = "Cancelling"
                } else {
                    self.stop_demo(i);
                    // Dropping the last demo job can leave no further tick to finish the plan.
                    self.finish_waiting_close();
                }
            }
            Closing(Cmd::Wait) if busy => self.closing.waiting = !self.closing.waiting,
            Closing(Cmd::Finish) | Confirm => {
                if busy {
                    self.closing.message = "Wait for active jobs to finish.".into();
                    return;
                }
                self.closing.waiting = false;
                if ids.iter().any(|&j| self.tabs[j].query.transaction) {
                    self.closing.message = "Resolve each open transaction with F12.".into();
                    return;
                }
                if a != Confirm && quit && self.agents.active() {
                    self.closing.message =
                        "Review agents with E or confirm disconnect with y.".into();
                    return;
                }
                if a != Confirm
                    && ids.iter().any(|&j| {
                        let tab = &self.tabs[j];
                        tab.editor.dirty() && !self.closing.marked(tab) && !self.keeping(tab)
                    })
                {
                    self.closing.message = "Choose Save, Keep or Discard for each tab.".into();
                    return;
                }
                self.finish_close(quit)
            }
            _ => {}
        }
    }
}
