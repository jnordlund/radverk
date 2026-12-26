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

    pub(crate) fn new_tab(&mut self) {
        self.tabs.push(self.blank(self.target, "untitled", ""));
        self.current = self.tabs.len() - 1;
        self.tab_cursor = self.current;
        self.act(Editor)
    }

    pub(super) fn open_project(&mut self) {
        if self.project.files.is_some() {
            self.dialog = Some(Dialog::Project(None))
        } else {
            self.picker(false, false, None)
        }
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
            self.picker(true, false, None)
        }
    }

    pub(super) fn request_close(&mut self, quit: bool) {
        let indices = if quit {
            (0..self.tabs.len()).collect()
        } else {
            vec![self.current]
        };
        self.begin_close(quit, indices)
    }
}
