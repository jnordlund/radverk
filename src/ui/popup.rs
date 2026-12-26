mod files;
mod query;
mod rows;

use super::*;
use crate::scripting;
use radverk::db::{execution::Transaction, script::Script};

impl Modal for kind::Agents {
    type State = ();
    type Screen = crate::collab::PanelScreen;
    const SCREEN: ScreenKey<Self> = |_, app| app.agents.screen();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Idle;
    const KEY: Key<Self> = |_, _, _| None;
    const PASTE: Paste<Self> = |_, _| {};
    const ACTION: Actions<Self::State> = Actions::Local(|_, action| match action {
        Dismiss => ModalOutcome::Close,
        _ => ModalOutcome::Keep,
    });
    const INPUT: Option<fn(&mut App, crossterm::event::Event)> = Some(App::agent_input);
    const DRAW: Draw<Self> = |_, ui, app, r| app.agents.draw(ui.f, r);
}

impl Canvas<'_, '_> {
    pub(super) fn popup(&mut self, app: &mut App, r: Rect) {
        // Completions share the editor's mouse targets. A modal replaces them all.
        let Some(mut dialog) = app.dialog.take() else {
            return self.completions(app, r);
        };
        self.hits.clear();
        dialog.draw(self, app, r);
        dialog.finish_frame(app.dialog_scroll);
        app.dialog = Some(dialog);
    }
}

struct Message {
    title: &'static str,
    body: String,
    action: &'static str,
    color: Color,
    buttons: Buttons,
}

enum Buttons {
    Cancel,
    Close,
    // Keep Review and the following confirmation at different click positions.
    OffsetConfirm,
    Append {
        mapped: bool,
        errors: bool,
        swedish: bool,
    },
    Cell {
        null: bool,
    },
    Transactions(&'static [Transaction]),
    Scripts(&'static [Script]),
}

impl Message {
    fn new(title: &'static str, body: String, action: &'static str, color: Color) -> Self {
        Self {
            title,
            body,
            action,
            color,
            buttons: Buttons::Cancel,
        }
    }

    fn with_buttons(mut self, buttons: Buttons) -> Self {
        self.buttons = buttons;
        self
    }
}

impl Canvas<'_, '_> {
    fn message(&mut self, r: Rect, scroll: &mut u16, message: Message) {
        let Message {
            title,
            body,
            action,
            color,
            buttons,
        } = message;
        let w = (r.width - 6).min(76);
        let p = Paragraph::new(body)
            .wrap(Wrap { trim: false })
            .style(ink(FG));
        let lines = p.line_count(w - 6);
        let h = (lines + 6).min((r.height - 2) as usize) as u16;
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(color))
                .title(title),
            b,
        );
        *scroll = (*scroll).min(lines.saturating_sub((h - 6) as usize) as u16);
        self.f.render_widget(
            p.scroll((*scroll, 0)),
            Rect::new(b.x + 3, b.y + 2, w - 6, h - 6),
        );
        let y = b.bottom() - 3;
        let x = if matches!(buttons, Buttons::OffsetConfirm | Buttons::Append { .. }) {
            b.x + 26
        } else {
            b.right() - 3 - action.width() as u16
        };
        if !action.is_empty() {
            self.button(x, y, action, ink(color).bold(), Confirm);
        }
        self.message_buttons(b.x + 3, y, buttons);
    }

    fn message_buttons(&mut self, mut x: u16, y: u16, buttons: Buttons) {
        match buttons {
            Buttons::Transactions(actions) => {
                for &action in actions {
                    let label = match action {
                        Transaction::Begin => " b Begin ",
                        Transaction::Commit => " c Commit ",
                        Transaction::Rollback => " r Rollback ",
                    };
                    self.button(x, y, label, ink(CYAN).bold(), ReviewTransaction(action));
                    x += label.len() as u16 + 2;
                }
            }
            Buttons::Scripts(actions) => {
                for &action in actions {
                    let label = format!(
                        " {}  {} ",
                        scripting::Menu::shortcut(action),
                        action.label()
                    );
                    let color = if action == Script::Drop { RED } else { CYAN };
                    self.button(x, y, &label, ink(color).bold(), Generate(action));
                    x += label.len() as u16 + 2;
                }
            }
            Buttons::Append {
                mapped,
                errors,
                swedish,
            } => {
                use crate::csv_create::Command as C;
                self.button(x, y, " Esc Cancel ", selected(), Dismiss);
                self.button(
                    x + 13,
                    y,
                    if mapped { " F2 File " } else { " F2 Map " },
                    ink(CYAN),
                    CsvCommand(C::Map),
                );
                self.button(
                    x + 39,
                    y,
                    if swedish {
                        " F6 Swedish "
                    } else {
                        " F6 Standard "
                    },
                    ink(CYAN),
                    CsvCommand(C::Swedish),
                );
                if mapped {
                    for (offset, label, cmd) in [
                        (0, " ↑ ", C::Move(-1)),
                        (4, " ↓ ", C::Move(1)),
                        (9, " ← ", C::Destination(false)),
                        (13, " → ", C::Destination(true)),
                        (18, " x Skip ", C::Toggle),
                        (28, " F3 Save template ", C::Template(true)),
                        (47, " F4 Load template ", C::Template(false)),
                    ] {
                        self.button(x + offset, y - 1, label, ink(CYAN), CsvCommand(cmd))
                    }
                }
                if errors {
                    self.button(
                        x + 52,
                        y,
                        " F8 Copy report ",
                        ink(GOLD),
                        CsvCommand(C::CopyErrors),
                    )
                }
            }
            Buttons::Close => self.button(x, y, " Esc Close ", selected(), Dismiss),
            Buttons::Cancel | Buttons::OffsetConfirm | Buttons::Cell { .. } => {
                self.button(x, y, " Esc  Cancel ", selected(), Dismiss);
                if let Buttons::Cell { null } = buttons {
                    self.button(x + 13, y, " Clear ", ink(CYAN), ClearValue);
                    self.button(
                        x + 32,
                        y,
                        " Next ",
                        ink(CYAN),
                        crate::rows::Command::RowField(1),
                    );
                    self.button(
                        x + 38,
                        y,
                        " Reset ",
                        ink(CYAN),
                        crate::rows::Command::DefaultValue,
                    );
                    self.button(
                        x + 45,
                        y,
                        " FK ",
                        ink(CYAN),
                        crate::rows::Command::UseRelated,
                    );
                    self.button(
                        x + 20,
                        y,
                        if null { " Use value " } else { " Set NULL " },
                        ink(CYAN),
                        ToggleNull,
                    );
                }
            }
        }
    }
}
