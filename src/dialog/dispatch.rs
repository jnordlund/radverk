use super::{Dialog, Modal, kind};
use crate::app::{
    Action::{self, *},
    App,
};

pub(crate) enum Actions<T> {
    Local(fn(&mut T, Action) -> ModalOutcome),
    Workspace(fn(&mut App, Action)),
}

pub(crate) enum ModalOutcome {
    Keep,
    Close,
    Submit,
    Handoff(Action),
}

impl ModalOutcome {
    pub(crate) fn prompt(action: Action) -> Self {
        match action {
            Dismiss => Self::Close,
            Confirm => Self::Submit,
            _ => Self::Keep,
        }
    }
}

impl App {
    // An open dialog owns even an ignored action. Check the shared review
    // before allowing either a local or a workspace handler to see Confirm.
    pub(crate) fn dispatch_dialog(&mut self, action: Action) -> bool {
        let Some(dialog) = &mut self.dialog else {
            return false;
        };
        if let Some(review) = dialog.review() {
            match action {
                ScrollReview(delta) => {
                    review.top = review.top.saturating_add_signed(delta);
                    return true;
                }
                Confirm if !review.allows_approval() => return true,
                _ => {}
            }
        }
        let outcome = route!(dialog, |M, p| match M::ACTION {
            Actions::Local(handle) => handle(p, action),
            Actions::Workspace(handle) => {
                handle(self, action);
                ModalOutcome::Keep
            }
        });
        self.apply_outcome(outcome);
        true
    }

    pub(crate) fn prompt_action(&mut self, action: Action) {
        self.apply_outcome(ModalOutcome::prompt(action));
    }

    fn apply_outcome(&mut self, outcome: ModalOutcome) {
        match outcome {
            ModalOutcome::Keep => {}
            ModalOutcome::Close => self.dialog = None,
            ModalOutcome::Submit => {
                if let Some(dialog) = self.dialog.take() {
                    dialog.submit(self)
                }
            }
            ModalOutcome::Handoff(action) => {
                self.dialog = None;
                self.act(action);
            }
        }
    }
}
