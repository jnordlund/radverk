use crate::app::{Action::Editor, App, Dialog, Pane};

impl App {
    pub(super) fn scroll_tabs(&mut self, delta: isize) {
        self.tab_cursor = self
            .tab_cursor
            .saturating_add_signed(delta)
            .min(self.tabs.len() - 1);
        self.focus = Pane::Queries;
        self.editing = false;
    }

    pub(super) fn new_tab(&mut self) {
        self.tabs.push(self.blank(self.target, "untitled", ""));
        self.current = self.tabs.len() - 1;
        self.tab_cursor = self.current;
        self.act(Editor)
    }

    pub(super) fn open_project(&mut self) {
        self.dialog = Some(if self.project.files.is_some() {
            Dialog::Project(())
        } else {
            Dialog::Path((false, Default::default()))
        });
    }

    pub(super) fn save_document(&mut self, save_as: bool) {
        if self.tab().saving.is_some() {
            return;
        }
        if !save_as && let Some(doc) = &self.tab().file {
            let path = doc.path.clone();
            let original = doc.original.clone();
            self.active().save(path, Some(original))
        } else {
            self.dialog = Some(Dialog::Path((true, Default::default())))
        }
    }

    pub(crate) fn submit_path(&mut self, save: bool, path: String) {
        if path.is_empty() {
            self.notice = "A file path is required".into()
        } else if save {
            self.active().save(path.into(), None);
        } else {
            self.open(path.into());
        }
    }

    pub(super) fn request_close(&mut self, quit: bool) {
        let closing = if quit {
            self.tabs.as_slice()
        } else {
            std::slice::from_ref(self.tab())
        };
        if closing.iter().any(|t| t.cell.pending.is_some()) {
            self.notice = "Wait for the write to finish.".into();
            return;
        }
        if quit && (self.exporting.is_some() || self.clipboard.is_some()) {
            self.notice = "Wait for the export or copy to finish".into();
            return;
        }
        if closing.iter().any(|t| t.query.run.is_some()) {
            self.notice = "Query running. Cancel with F6 before closing.".into();
            return;
        }
        if closing.iter().any(|t| t.saving.is_some()) {
            self.notice = "Saving file. Wait before closing.".into();
            return;
        }
        if closing
            .iter()
            .any(|t| t.editor.dirty() || t.query.transaction)
        {
            if !self.too_small {
                self.dialog = Some(Dialog::Discard(quit));
            }
        } else {
            self.close(quit)
        }
    }
}
