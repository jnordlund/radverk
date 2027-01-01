use super::{Action, App, Dialog, OpenedFile, Pane};
use crate::workspace::poll;

const OPEN_FAILED: &str = "Open failed · ";

#[cfg(test)]
mod tests;

impl App {
    pub fn busy(&self) -> bool {
        self.bacpac.as_ref().is_some_and(|f| f.running())
            || self.dialog.as_ref().is_some_and(Dialog::busy)
            || self.recovery.job.is_some()
            || self.recovery.preferences.is_some()
            || self.completion.is_some()
            || self
                .tabs
                .get(self.current)
                .is_some_and(|t| t.editor.due.is_some())
            || self.inspector.busy()
            || self.project.busy()
            || self.databases.as_ref().is_some_and(|dbs| dbs.job.is_some())
            || self.sources.iter().any(|source| source.job.is_some())
            || self.tabs.iter().any(|t| {
                t.busy() || t.grid.pending_filter().is_some() || self.recovery.needs_cleanup(t)
            })
            || self.opening.is_some()
            || self.connections.saving_stars.is_some()
            || self.clipboard.is_some()
            || self.result_layouts.busy()
            || self.comparison.busy()
            || self.profiler_filters.busy()
            || self
                .minimized_profiler
                .as_ref()
                .is_some_and(|p| p.running())
            || self.formats.presets.busy()
            || self.exporting.is_some()
    }

    pub fn tick(&mut self) {
        self.update_dialog(Self::poll_jobs);
    }

    fn poll_jobs(&mut self) {
        self.recovery_tick(std::time::Instant::now());
        self.project.tick();
        self.poll_bacpac();
        if let Some(result) = poll(&mut self.connections.saving_stars) {
            match result {
                Ok(stars) => self.connections.stars = stars,
                Err(reason) => self.notice = reason.into(),
            }
        }
        self.inspector.tick();
        self.poll_dialog_jobs();
        self.tick_sources();
        // Search needs the newly installed catalog even if no more ticks are due.
        self.dialog_after_sources();
        self.tick_tabs();
        self.poll_opening();
        self.poll_completions();
        self.result_layouts.tick();
        self.comparison.tick();
        self.profiler_filters.tick();
        if let Some(p) = &mut self.minimized_profiler {
            p.tick();
        }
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
            } else if source.recovered_until.is_none() && !source.retry_credentials() {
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
        let mut conflict = None;
        let mut save_finished = false;
        for (i, tab) in self.tabs.iter_mut().enumerate() {
            let running = tab.query_running();
            let first_page =
                tab.read.is_some() && tab.cell.table.is_none() && tab.query.origin.is_none();
            if tab.grid.poll_filter() && i == self.current {
                self.drag = None;
                self.last_click = None;
                self.hits.clear();
            }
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
            if (running && !tab.query_running() || first_page && tab.read.is_none())
                && !self.result_layouts.data.is_empty()
            {
                crate::columns::recall(tab, &self.sources, &self.result_layouts.data);
            }
            if running && !tab.query_running() {
                self.inbox.finished(tab.id, tab.status, tab.ms);
                if tab.query.outcome.is_some() && {
                    let seconds = self.settings.seconds(
                        self.sources.get(tab.target).map_or("", |s| &s.profile.id),
                        crate::settings::Item::Notify,
                    );
                    seconds > 0 && tab.start.elapsed().as_secs() >= seconds
                } {
                    self.inbox.alert(self.settings.alerts());
                    self.notice = format!("Tab {} · {} · {} ms", i + 1, tab.status, tab.ms);
                }
                if let Some(file) = tab.query.quick.take() {
                    let u = self.usage.entry(file).or_default();
                    u.count += 1;
                    u.ms = tab.ms;
                    u.rows = tab.grid.rows.len()
                        + tab.query.sets.iter().map(|g| g.rows.len()).sum::<usize>();
                    u.last = Some(std::time::Instant::now());
                }
                self.agents.finished(tab);
                crate::history::finish(&mut self.history, tab);
                if let Some(Dialog::History(panel)) = &mut self.dialog {
                    panel.refresh_outcomes(&self.history);
                }
            }
            if let Some(message) = tab.poll_save(&mut self.recovery) {
                save_finished = true;
                if let Some(error) = tab.save_error {
                    if crate::files::conflict(error) {
                        if i == self.current && self.dialog.is_none() {
                            conflict = tab.saving_path.take();
                        }
                    } else if let Some(doc) = &tab.file
                        && tab.saving_path.as_ref() != Some(&doc.path)
                    {
                        // Ctrl+S would write the original, not retry this Save As.
                        tab.saving_path = None;
                    }
                    if matches!(self.dialog, Some(Dialog::Discard(_))) {
                        self.closing.waiting = false;
                        self.closing.message =
                            format!("Save failed · {} · Esc to review with Ctrl+S", tab.name);
                    }
                } else {
                    tab.saving_path = None;
                    if let Some(d) = &tab.file {
                        self.places.remember(
                            self.sources
                                .get(tab.target)
                                .map_or_else(|| "demo".into(), |s| s.profile.id.clone()),
                            &d.path,
                        )
                    }
                }
                self.notice = message;
            }
        }
        if save_finished {
            self.report_unsaved_tabs();
        }
        if let Some(path) = conflict {
            self.review_conflict(path);
        }
    }

    // Save All can finish in any order, even while the next path is being entered.
    fn report_unsaved_tabs(&mut self) {
        let mut pending = Vec::new();
        let mut failure = None;
        for (i, tab) in self.tabs.iter().enumerate() {
            if let Some(error) = tab.save_error
                && tab.saving_path.is_some()
            {
                if !crate::files::conflict(error) {
                    if !tab.editor.dirty() {
                        continue;
                    }
                    failure.get_or_insert(error);
                }
                pending.push((i + 1).to_string());
            }
        }
        if pending.is_empty() {
            return;
        }
        let tabs = if pending.len() == 1 { "tab" } else { "tabs" };
        let status = if let Some(error) = failure {
            if pending.len() == 1 {
                self.notice = error.into();
            }
            "Save failed"
        } else {
            "Save conflict"
        };
        self.notice = format!(
            "{status} · Ctrl+S on {tabs} {} · {}",
            pending.join(", "),
            self.notice
        );
    }

    fn poll_opening(&mut self) {
        // Never change the active tab underneath a confirmation dialog.
        if self.dialog.is_some() {
            return;
        }
        let Some(result) = poll(&mut self.opening) else {
            return;
        };
        let OpenedFile {
            jump,
            target,
            started,
            doc,
            placeholder,
        } = match result {
            Ok(file) => file,
            Err(e) => {
                self.notice = format!("{OPEN_FAILED}{e}");
                return;
            }
        };
        if jump.is_some_and(|j| j.version.is_some())
            && self.tabs.iter().any(|t| {
                t.target == target
                    && t.file.as_ref().is_some_and(|f| {
                        f.path == doc.path
                            && (f.original != doc.original
                                || t.editor.dirty()
                                || t.saving.is_some())
                    })
            })
        {
            self.notice =
                "Script changed. Save edits or reopen the file, then repeat the search.".into();
            return;
        }
        self.places.remember(self.place_key(target), &doc.path);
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
        self.activate_file(target, doc, started);
        self.focus(Pane::Editor);
        if let Some(jump) = jump {
            self.active()
                .editor
                .jump_to_location(jump.line, jump.column);
            self.act(Action::Editor);
        }
    }

    pub(crate) fn activate_file(
        &mut self,
        target: usize,
        doc: crate::files::Document,
        started: std::time::Instant,
    ) {
        self.current = if let Some(i) = self.tabs.iter().position(|tab| {
            tab.target == target
                && tab.document_path() == Some(&doc.path)
                && (tab.file.is_some()
                    || (tab.editor.revision == 0 && !tab.editor.dirty() && tab.saving.is_none()))
        }) {
            let tab = &mut self.tabs[i];
            if tab.missing_file.is_some() {
                tab.finish_restore(Ok(doc));
            } else if tab
                .file
                .as_ref()
                .is_some_and(|f| f.original != doc.original)
            {
                // A write may have finished while the read was waiting for a dialog.
                if tab.saving.is_some() || tab.saved_at.is_some_and(|saved| saved >= started) {
                    self.notice = "Save overlapped open. Reopen to refresh.".into();
                } else if tab.editor.dirty() {
                    self.notice = "Disk changed · Edits kept · Ctrl+S to review".into();
                } else {
                    tab.reload(doc, tab.editor.position());
                    self.notice = "Reloaded from disk".into();
                }
            }
            i
        } else {
            self.tabs.push(self.file_tab(target, doc));
            self.tabs.len() - 1
        };
        self.tab_cursor = self.current;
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
