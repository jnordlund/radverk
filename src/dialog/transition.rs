//! A click belongs to the controls that were drawn. An action or a background
//! job can replace those controls before the next frame, even within a panel.
use super::{Approval, Screen};
use crate::app::App;

#[derive(PartialEq, Eq)]
struct Controls {
    screen: Screen,
    busy: bool,
    approval_top: Option<usize>,
}

impl App {
    fn controls(&mut self) -> Option<Controls> {
        let dialog = self.dialog.as_ref()?;
        let screen = dialog.screen(self);
        let busy = dialog.busy();
        // Even scrolling away and back before a redraw revokes approval.
        let approval_top = match self.dialog.as_mut()?.approval() {
            Approval::None => None,
            Approval::Review(review) => Some(review.top),
            Approval::Page { top, .. } => Some(top.unwrap_or(self.dialog_scroll).into()),
        };
        Some(Controls {
            screen,
            busy,
            approval_top,
        })
    }

    pub(crate) fn update_dialog(&mut self, update: impl FnOnce(&mut Self)) {
        let before = self.controls();
        update(self);
        if self.controls() != before {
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
