//! An approval belongs to a particular page of a particular review. Preparing
//! its contents, or scrolling to where they will appear, never counts as paint.
use super::Dialog;

#[cfg(test)]
mod tests;

#[derive(Default)]
pub(crate) enum ApprovalPage {
    #[default]
    Hidden,
    Visible(usize),
}

impl ApprovalPage {
    pub(crate) fn record(&mut self, top: impl Into<usize>, offered: bool) {
        *self = if offered {
            Self::Visible(top.into())
        } else {
            Self::Hidden
        };
    }

    pub(crate) fn allows(&self, top: impl Into<usize>) -> bool {
        matches!(self, Self::Visible(painted) if *painted == top.into())
    }

    pub(crate) fn invalidate(&mut self) {
        *self = Self::Hidden;
    }
}

impl Dialog {
    // The renderer reports whether the required content fit on this frame.
    // Consume its flag so an early return on the next frame fails closed.
    pub(crate) fn finish_frame(&mut self, scroll: u16) {
        if let Self::Database(form) = self {
            form.approval
                .record(scroll, std::mem::take(&mut form.can_approve));
        } else if let Some(review) = self.review() {
            let offered = std::mem::take(&mut review.can_approve);
            review.approval.record(
                review.top,
                offered && review.sql.is_some() && review.pending.is_none(),
            );
        }
    }

    pub(crate) fn invalidate_approval(&mut self) {
        match self {
            Self::Database(form) => form.approval.invalidate(),
            Self::NewCsv(panel) => panel.approval.invalidate(),
            _ => {
                if let Some(review) = self.review() {
                    review.approval.invalidate();
                }
            }
        }
    }
}
