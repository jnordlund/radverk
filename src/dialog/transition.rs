//! A click belongs to the controls that were drawn. An action or a background
//! job can replace those controls before the next frame, even within a panel.
use super::Dialog;
use crate::{app::App, csv_create, provision};
use std::mem::{Discriminant, discriminant};

#[derive(PartialEq, Eq)]
enum Controls {
    Dialog(Discriminant<Dialog>),
    Review(Discriminant<Dialog>),
    Database(Discriminant<provision::State>),
    Csv(csv_create::Stage),
}

impl Dialog {
    fn controls(&mut self) -> Controls {
        let kind = discriminant(self);
        if self.review().is_some() {
            return Controls::Review(kind);
        }
        match self {
            Self::Database(form) => Controls::Database(discriminant(&form.state)),
            Self::NewCsv(panel) => Controls::Csv(panel.stage),
            Self::History(panel) if panel.clearing => Controls::Review(kind),
            Self::Docker(panel) if panel.removal.is_some() => Controls::Review(kind),
            _ => Controls::Dialog(kind),
        }
    }
}

impl App {
    pub(crate) fn update_dialog(&mut self, update: impl FnOnce(&mut Self)) {
        let before = self.dialog.as_mut().map(Dialog::controls);
        update(self);
        if self.dialog.as_mut().map(Dialog::controls) != before {
            self.invalidate_controls();
        }
    }

    pub(crate) fn invalidate_controls(&mut self) {
        if let Some(dialog) = &mut self.dialog {
            dialog.invalidate_approval();
        }
        self.hits.clear();
        self.drag = None;
        self.last_click = None;
    }
}
