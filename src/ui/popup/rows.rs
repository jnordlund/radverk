use super::*;
use crate::{cell, rows::CsvForm};

impl Modal for kind::Summary {
    type State = (Option<crate::workspace::Job<String>>, String);
    type Screen = ();
    const SCREEN: ScreenKey<Self> = |_, _| ();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Local(
        |p| p.0.is_some(),
        |(job, text)| {
            if let Some(result) = crate::workspace::poll(job) {
                *text = result.unwrap_or_else(String::from);
            }
        },
    );
    const KEY: Key<Self> = |_, k, scroll| input::message_key(k, scroll);
    const PASTE: Paste<Self> = |_, _| {};
    const DRAW: Draw<Self> = |p, ui, app, r| {
        let message = Message::summary(&p.1);
        ui.message(r, &mut app.dialog_scroll, message);
    };
}

impl Modal for kind::Cell {
    type State = Box<crate::cell::Draft>;
    type Screen = ();
    const SCREEN: ScreenKey<Self> = |_, _| ();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Idle;
    const KEY: Key<Self> = |p, k, scroll| p.key(k, scroll);
    const PASTE: Paste<Self> = |p, text| p.paste(&text);
    const ACTION: Actions<Self::State> = Actions::Local(|p, action| match action {
        Dismiss if p.warn_discard() => ModalOutcome::Keep,
        RowCommand(cmd) => {
            p.command(cmd);
            ModalOutcome::Keep
        }
        _ => ModalOutcome::prompt(action),
    });
    const SUBMIT: fn(&mut App, Self::State) = App::review_cell;
    const DRAW: Draw<Self> = |p, ui, app, r| {
        if p.bit() {
            ui.button(
                3,
                r.bottom() - 1,
                " F2 Toggle bit ",
                ink(CYAN),
                RowCommand(crate::rows::Command::ToggleBit),
            )
        }
        ui.button(
            22,
            r.bottom() - 1,
            " F3 Reset all ",
            ink(CYAN),
            RowCommand(crate::rows::Command::ResetAll),
        );
        let message = Message::cell(p);
        ui.message(r, &mut app.dialog_scroll, message);
    };
}

impl Modal for kind::Csv {
    type State = Box<crate::rows::CsvForm>;
    type Screen = ();
    const SCREEN: ScreenKey<Self> = |_, _| ();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Workspace(|p| p.job.is_some(), App::poll_row_review);
    const KEY: Key<Self> = |p, k, scroll| p.key(k, scroll);
    const PASTE: Paste<Self> = |p, text| p.paste(&text);
    const ACTION: Actions<Self::State> = Actions::Workspace(App::append_action);
    const SUBMIT: fn(&mut App, Self::State) = App::prepare_csv;
    const DRAW: Draw<Self> = |p, ui, app, r| {
        let message = Message::csv(p);
        ui.message(r, &mut app.dialog_scroll, message);
    };
}

impl Modal for kind::PreparingDelete {
    type State = Option<crate::workspace::Job<crate::rows::Review>>;
    type Screen = ();
    const SCREEN: ScreenKey<Self> = |_, _| ();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Workspace(|_| true, App::poll_row_review);
    const KEY: Key<Self> = |_, k, scroll| input::message_key(k, scroll);
    const PASTE: Paste<Self> = |_, _| {};
    const DRAW: Draw<Self> = |_, ui, app, r| {
        let message = Message::preparing_delete();
        ui.message(r, &mut app.dialog_scroll, message);
    };
}

impl Modal for kind::Write {
    type State = Box<crate::cell::Review>;
    type Screen = ();
    const SCREEN: ScreenKey<Self> = |_, _| ();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Idle;
    const KEY: Key<Self> = |_, k, scroll| {
        if k.code == crossterm::event::KeyCode::F(6) {
            Some(RowTemplate)
        } else {
            input::confirmation_key(k, scroll)
        }
    };
    const ACTION: Actions<Self::State> = Actions::Workspace(App::template_action);
    const PASTE: Paste<Self> = |_, _| {};
    const SUBMIT: fn(&mut App, Self::State) = |app, review| app.write_cell(*review);
    const DRAW: Draw<Self> = |p, ui, app, r| {
        ui.button(
            3,
            r.bottom() - 1,
            " F6 SQL template ",
            ink(CYAN),
            RowTemplate,
        );
        let message = Message::write(p);
        ui.message(r, &mut app.dialog_scroll, message);
    };
}

impl Modal for kind::Filter {
    type State = crate::columns::FilterPanel;
    type Screen = bool;
    const SCREEN: ScreenKey<Self> = |p, _| p.name.is_some();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Idle;
    const KEY: Key<Self> = |p, k, scroll| {
        if let crossterm::event::KeyCode::F(n @ 2..=6) = k.code {
            return Some(LocalFilter(n));
        }
        input::text_key(k, scroll, || Some(p.input()))
    };
    const PASTE: Paste<Self> = |p, s| input::paste_text(p.input(), &s);
    const ACTION: Actions<Self::State> = Actions::Workspace(App::local_filter_action);
    const DRAW: Draw<Self> = |p, ui, app, r| {
        let mut message = Message::filter(&p.order.text);
        let keys = p
            .order
            .keys
            .iter()
            .map(|(i, d)| format!("{}{}", i + 1, if *d { "↓" } else { "↑" }))
            .collect::<Vec<_>>()
            .join(" ");
        message
            .body
            .push_str(&format!("\nSort · {keys}\n{}", p.status));
        if let Some(name) = &p.name {
            message.title = " Save filter in this result ";
            message.body = format!("Name    {name}▏\n{}\n\n{}", p.status, p.order.text);
            message.action = " Enter Save ";
        } else {
            for (i, text) in ["F2 Save", "F3 Load", "F4 Recent", "F5 Undo", "F6 Copy SQL"]
                .into_iter()
                .enumerate()
            {
                ui.button(
                    (r.width - 68) / 2 + 14 * i as u16,
                    r.bottom() - 1,
                    text,
                    ink(CYAN),
                    LocalFilter(i as u8 + 2),
                )
            }
        }
        ui.message(r, &mut app.dialog_scroll, message);
    };
}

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
        } else if let Some(m) = &form.mapping {
            let i = form.index;
            let name = m.choices[i].map_or("Skip", |j| m.destinations[j].as_str());
            Self::new(
                " Map CSV ",
                format!(
                    "{}\n\nSource {} / {}   {:?}\nSample   {:?}\nTarget   {:?}\n\n↑↓ Source   ←→ Target   x Skip\n{}",
                    form.target.label(),
                    i + 1,
                    m.headers.len(),
                    m.headers[i],
                    input_tail(m.sample[i].as_deref().unwrap_or("NULL"), 40),
                    name,
                    form.error
                ),
                " Enter  Review ",
                CYAN,
            )
        } else {
            Self::new(
                " Import CSV ",
                format!(
                    "{}\n\nPath   {}▏\n\nUTF-8 · comma or semicolon · exact headers or F2 Map columns.\nUse NULL for SQL NULL. Empty fields are empty text.\nOmit generated columns. Missing optional fields use defaults.\n\n{}",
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
        if form.job.is_some() {
            prompt.with_buttons(Buttons::OffsetConfirm)
        } else {
            prompt.with_buttons(Buttons::Append {
                mapped: form.mapping.is_some(),
                swedish: form.swedish,
                errors: !form.errors.is_empty(),
            })
        }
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
                "{}\n{}\n\nOld   {}\nNew   {}\n\n{}\n{}",
                d.destination(),
                d.label,
                d.old(),
                if d.null {
                    "NULL".into()
                } else {
                    format!("{}▏", d.text)
                },
                d.summary(),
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
            format!(
                "Contains    {s}▏\n\nCtrl+U clears the filter.  :2 starts A && 3 null\nUse source column numbers · || for OR · :! for case-sensitive."
            ),
            " Enter  Apply ",
            CYAN,
        )
    }
}

impl Modal for kind::FindField {
    type State = crate::inspector::Search;
    type Screen = bool;
    const SCREEN: ScreenKey<Self> = |p, _| p.job.is_some();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::AfterTabs(|p| p.job.is_some(), App::poll_field);
    const KEY: Key<Self> = |p, k, scroll| input::text_key(k, scroll, || Some(&mut p.text));
    const PASTE: Paste<Self> = |p, s| input::paste_text(&mut p.text, &s);
    const SUBMIT: fn(&mut App, Self::State) = App::find_field;
    const DRAW: Draw<Self> = |p, ui, app, r| {
        let message = Message::new(
            " Find field or value ",
            format!("Visible fields · Ctrl+U Clear\n{}▏\n{}", p.text, p.error),
            " Enter Next ",
            CYAN,
        );
        ui.message(r, &mut app.dialog_scroll, message);
    };
}
