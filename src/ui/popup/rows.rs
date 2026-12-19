use super::*;
use crate::{cell, rows::CsvForm};

impl Message {
    pub(super) fn summary(text: &str) -> Self {
        Self::new(" Selection summary ", text.into(), " Enter Close ", MINT)
            .with_buttons(Buttons::Close)
    }

    pub(super) fn csv(form: &CsvForm) -> Self {
        let prompt = if form.job.is_some() {
            Self::new(
                " Import CSV ",
                "Validating file… No SQL sent.".into(),
                " Cancel ",
                CYAN,
            )
        } else {
            Self::new(
                " Import CSV ",
                format!(
                    "{}\n\nPath   {}▏\n\nUTF-8 · comma or semicolon · exact column names in the header.\nUse NULL for SQL NULL. Empty fields are empty text.\nOmit generated columns. Missing optional fields use defaults.\n\n{}",
                    form.target.label(),
                    input_tail(&form.path, 58),
                    if form.error.is_empty() {
                        "Append rows after review. Ctrl+U clears the path."
                    } else {
                        &form.error
                    }
                ),
                " Enter  Review ",
                if form.error.is_empty() { CYAN } else { GOLD },
            )
        };
        prompt.with_buttons(Buttons::OffsetConfirm)
    }

    pub(super) fn preparing_delete() -> Self {
        Self::new(
            " Delete row ",
            "Preparing row review…".into(),
            " Cancel ",
            CYAN,
        )
    }

    pub(super) fn cell(d: &cell::Draft) -> Self {
        Self::new(
            " Edit cell ",
            format!(
                "{}\n{}\n\nOld   {}\nNew   {}\n\n{}",
                d.destination(),
                d.label,
                d.old(),
                if d.null {
                    "NULL".into()
                } else {
                    format!("{}▏", d.text)
                },
                if d.error.is_empty() {
                    "Ctrl+U clears the value. Ctrl+N toggles SQL NULL."
                } else {
                    d.error
                }
            ),
            " Enter  Review ",
            if d.error.is_empty() { CYAN } else { GOLD },
        )
        .with_buttons(Buttons::Cell { null: d.null })
    }

    pub(super) fn write(change: &cell::Review) -> Self {
        Self::new(
            " Confirm cell update ",
            format!(
                "{}\n{}\n\nEnter or Esc cancels. Scroll with ↑ ↓.",
                change.draft.destination(),
                change.plan.review
            ),
            " y  Update ",
            RED,
        )
        .with_buttons(Buttons::OffsetConfirm)
    }

    pub(super) fn filter(s: &str) -> Self {
        Self::new(
            " Filter loaded rows ",
            format!("Contains    {s}▏\n\nCtrl+U clears the filter."),
            " Enter  Apply ",
            CYAN,
        )
    }
}
