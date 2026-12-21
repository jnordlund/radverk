use super::{Action, App, Dialog, OpenedFile, Pane, Tab};
use crate::workspace::poll;

const OPEN_FAILED: &str = "Open failed · ";

#[cfg(test)]
mod tests;

impl App {
    pub fn busy(&self) -> bool {
        self.dialog.as_ref().is_some_and(Dialog::busy)
            || self.inspector.busy()
            || self.project.busy()
            || self.databases.as_ref().is_some_and(|dbs| dbs.job.is_some())
            || self.sources.iter().any(|source| source.job.is_some())
            || self.tabs.iter().any(Tab::busy)
            || self.opening.is_some()
            || self.clipboard.is_some()
            || self.exporting.is_some()
    }

    pub fn tick(&mut self) {
        self.update_dialog(Self::poll_jobs);
    }

    fn poll_jobs(&mut self) {
        self.project.tick();
        self.inspector.tick();
        self.poll_dialog_jobs();
        self.tick_sources();
        // Search needs the newly installed catalog even if no more ticks are due.
        self.dialog_after_sources();
        self.tick_tabs();
        self.poll_opening();
        self.poll_transfer();
        self.dialog_after_tabs();
    }

    fn tick_sources(&mut self) {
        if let Some(dbs) = &mut self.databases {
            dbs.tick();
        }
        for (i, source) in self.sources.iter_mut().enumerate() {
            if !source.tick() {
                continue;
            }
            for tab in self.tabs.iter_mut().filter(|t| t.target == i) {
                tab.sync_catalog(source);
            }
            if i != self.target || self.databases.is_some() {
                continue;
            }
            self.last_click = None;
            if self.notice.starts_with(OPEN_FAILED)
                || self.notice == crate::change_password::SUCCESS
                || self.notice == "Restored"
                || self.notice.ends_with(" unavailable files")
            {
                self.notice.push(' ');
                self.notice.push_str(source.status);
            } else {
                self.notice = source.status.into();
            }
            if self.dialog.is_none()
                && !source.retired
                && source.profile.uses_password()
                && source.password_required
            {
                let change = crate::change_password::Change::new(
                    source.profile.clone(),
                    source.status,
                    None,
                );
                self.dialog = Some(Dialog::ChangePassword(Box::new(change)));
            }
        }
    }

    fn tick_tabs(&mut self) {
        for (i, tab) in self.tabs.iter_mut().enumerate() {
            let running = tab.query_running();
            tab.tick_demo();
            if let Some(message) = tab.poll_page()
                && i == self.current
            {
                self.notice = message.into();
            }
            if tab.cell.pending.is_some()
                && let Some(message) = tab.poll_cell(&self.sources[tab.target])
                && i == self.current
            {
                self.notice = message.into();
            }
            if tab.query.run.is_some() && tab.poll_query(&self.sources[tab.target]) {
                let source = &mut self.sources[tab.target];
                source.job = None;
                source.refresh();
                if self.target == tab.target && self.databases.is_none() {
                    self.table = 0;
                    self.expanded = None;
                    self.last_click = None;
                }
            }
            if i != self.current
                || tab.query.run.is_none()
                || self.maximized && self.focus != Pane::Results
            {
                tab.query.stats = None;
            } else if let Some(stats) = &mut tab.query.stats {
                stats.poll();
            }
            if running && !tab.query_running() {
                self.agents.finished(tab);
                crate::history::finish(&mut self.history, tab);
            }
            if let Some(message) = tab.poll_save() {
                self.notice = message;
            }
        }
    }

    fn poll_opening(&mut self) {
        // Never change the active tab underneath a confirmation dialog.
        if self.dialog.is_some() {
            return;
        }
        let Some(result) = poll(&mut self.opening) else {
            return;
        };
        let jump = self.project.jump.take();
        let OpenedFile {
            target,
            doc,
            placeholder,
        } = match result {
            Ok(file) => file,
            Err(e) => {
                self.notice = format!("{OPEN_FAILED}{e}");
                return;
            }
        };
        // Discard only the untouched tab created for this launch. A user can
        // edit, save, run or close it while the file is still being read.
        if let Some(id) = placeholder
            && let Some(index) = self.tabs.iter().position(|tab| tab.id == id)
        {
            let tab = &self.tabs[index];
            if tab.editor.revision == 0
                && !tab.editor.dirty()
                && tab.file.is_none()
                && !tab.busy()
                && tab.query.session.is_none()
                && !tab.sqlcmd
            {
                self.tabs.remove(index);
            }
        }
        self.drag = None;
        self.last_click = None;
        self.current = self
            .tabs
            .iter()
            .position(|tab| {
                tab.target == target && tab.file.as_ref().is_some_and(|f| f.path == doc.path)
            })
            .unwrap_or_else(|| {
                self.tabs.push(self.file_tab(target, doc));
                self.tabs.len() - 1
            });
        self.tab_cursor = self.current;
        self.focus(Pane::Editor);
        if let Some((line, column)) = jump {
            self.active().editor.jump_to_location(line, column);
            self.act(Action::Editor);
        }
    }

    // Restores run on a slower timer so a stalled filesystem does not force redraws.
    pub fn restoring(&self) -> bool {
        self.dialog.is_none()
            && self
                .tabs
                .iter()
                .enumerate()
                .any(|(i, t)| t.restoring.is_some() && !(self.editing && i == self.current))
    }

    pub fn poll_restores(&mut self) -> bool {
        if self.dialog.is_some() {
            return false;
        }
        let mut changed = false;
        for (i, tab) in self.tabs.iter_mut().enumerate() {
            if !(self.editing && i == self.current)
                && let Some(result) = poll(&mut tab.restoring)
            {
                tab.finish_restore(result);
                changed = true;
            }
        }
        changed
    }
}
