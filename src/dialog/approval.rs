//! An approval belongs to a particular page of a particular review. Preparing
//! its contents, or scrolling to where they will appear, never counts as paint.
use super::Dialog;
use crate::query::ReviewBody;

#[cfg(test)]
mod tests;

#[derive(Default)]
pub(crate) enum ApprovalPage {
    #[default]
    Hidden,
    Visible(usize),
}

impl ApprovalPage {
    fn record(&mut self, top: impl Into<usize>, offered: bool) {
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

/// Each modal must explicitly identify its active approval, including panels
/// that temporarily cover a review with another form.
pub(crate) enum Approval<'a> {
    None,
    Review(&'a mut ReviewBody),
    Page {
        approval: &'a mut ApprovalPage,
        can_approve: &'a mut bool,
        // None uses the shared dialog scroll position.
        top: Option<u16>,
    },
}

impl Dialog {
    pub(crate) fn review(&mut self) -> Option<&mut ReviewBody> {
        match self.approval() {
            Approval::Review(review) => Some(review),
            Approval::None | Approval::Page { .. } => None,
        }
    }

    // Consume this frame's offer. Skipping a draw or returning early on
    // the next frame cannot carry a previous offer forward.
    pub(crate) fn finish_frame(&mut self, scroll: u16) {
        match self.approval() {
            Approval::None => {}
            Approval::Page {
                approval,
                can_approve,
                top,
            } => {
                approval.record(top.unwrap_or(scroll), std::mem::take(can_approve));
            }
            Approval::Review(review) => {
                let offered = std::mem::take(&mut review.can_approve);
                review.approval.record(
                    review.top,
                    offered && review.sql.is_some() && review.pending.is_none(),
                );
            }
        }
    }

    pub(crate) fn invalidate_approval(&mut self) {
        match self.approval() {
            Approval::None => {}
            Approval::Page {
                approval,
                can_approve,
                ..
            } => {
                *can_approve = false;
                approval.invalidate();
            }
            Approval::Review(review) => {
                review.can_approve = false;
                review.approval.invalidate();
            }
        }
    }
}
