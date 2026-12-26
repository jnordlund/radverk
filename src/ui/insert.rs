use super::*;
use crate::rows::Form;
use radverk::db::edit::Input;

impl Modal for kind::Insert {
    type State = Box<crate::rows::Form>;
    // Row hit targets are offsets from the active field.
    type Screen = usize;
    const SCREEN: ScreenKey<Self> = |p, _| p.index;
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Idle;
    const KEY: Key<Self> = |p, k, scroll| p.key(k, scroll);
    const PASTE: Paste<Self> = |p, text| p.paste(&text);
    const WHEEL: Wheel<Self> = |_, d, _, _| Some(RowField(d).into());
    const ACTION: Actions<Self::State> = Actions::Local(|p, action| match action {
        Dismiss if p.warn_discard() => ModalOutcome::Keep,
        RowCommand(cmd) => {
            p.command(cmd);
            ModalOutcome::Keep
        }
        _ => ModalOutcome::prompt(action),
    });
    const SUBMIT: fn(&mut App, Self::State) = App::review_insert;
    const DRAW: Draw<Self> = |p, ui, _, r| ui.insert_form(p, r);
}

impl Canvas<'_, '_> {
    pub(super) fn insert_form(&mut self, form: &Form, r: Rect) {
        if form
            .fields
            .get(form.index)
            .is_some_and(|f| f.label.ends_with(" · bit"))
        {
            self.button(
                3,
                r.bottom() - 1,
                " F2 Toggle bit ",
                ink(CYAN),
                RowCommand(crate::rows::Command::ToggleBit),
            )
        }
        self.button(
            22,
            r.bottom() - 1,
            " F3 Reset all ",
            ink(CYAN),
            RowCommand(crate::rows::Command::ResetAll),
        );
        let w = 74;
        let count = form.fields.len();
        let h = (r.height - 2).min(13 + count.clamp(3, 15) as u16);
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(CYAN))
                .title(" Insert row "),
            b,
        );
        let x = b.x + 3;
        let y = b.y + 1;
        self.put(
            x,
            y,
            68,
            &clip(&form.target.label(), 68),
            ink(env_color(form.target.environment())).bold(),
        );
        let page = (h - 12) as usize;
        if count == 0 {
            self.put(
                x,
                y + 3,
                68,
                "SQL Server will supply all column values.",
                ink(GOLD),
            );
        } else {
            let start = (form.index + 1).saturating_sub(page);
            self.put(
                x,
                y + 2,
                68,
                "Column                           Value",
                ink(DIM),
            );
            for (i, field) in form.fields.iter().enumerate().skip(start).take(page) {
                let line = y + 3 + (i - start) as u16;
                let active = form.index == i;
                let rect = Rect::new(x, line, 68, 1);
                let style = if active { selected() } else { ink(FG) };
                self.f.buffer_mut().set_style(rect, style);
                self.put(x, line, 31, &clip(&field.label, 31), style);
                let value = match &field.value {
                    Input::Default if !field.optional => "Required".to_owned(),
                    Input::Default => "DEFAULT".to_owned(),
                    Input::Null => "NULL".to_owned(),
                    Input::Text(s) if active => format!("\"{}▏\"", input_tail(s, 31)),
                    Input::Text(s) => clip(&format!("{s:?}"), 35),
                };
                self.put(x + 33, line, 35, &value, style);
                self.hits
                    .push((rect, RowField(i as isize - form.index as isize)));
            }
            let line = b.bottom() - 8;
            let f = &form.fields[form.index];
            self.put(
                x,
                line,
                68,
                &clip(&format!("{}/{}  {}", form.index + 1, count, f.label), 68),
                ink(CYAN),
            );
            self.button(x, line + 2, " ↑ Prev ", ink(CYAN), RowField(-1));
            self.button(x + 9, line + 2, " ↓ Next ", ink(CYAN), RowField(1));
            self.button(x + 18, line + 2, " Ctrl+U Empty ", ink(CYAN), ClearValue);
            if f.nullable {
                self.button(x + 33, line + 2, " Ctrl+N NULL ", ink(GOLD), ToggleNull);
            }
            if f.optional {
                self.button(
                    x + 47,
                    line + 2,
                    " Ctrl+D Default ",
                    ink(CYAN),
                    DefaultValue,
                );
            }
        }
        if form.error.is_empty() {
            self.put(
                x,
                b.bottom() - 5,
                68,
                "Tab changes field. Generated columns are filled by SQL Server.",
                ink(DIM),
            );
        } else {
            self.put(x, b.bottom() - 5, 68, form.error, ink(RED));
        }
        self.button(x, b.bottom() - 3, " Esc  Cancel ", selected(), Dismiss);
        // Keep Review far from the confirmation button, including on double click.
        self.button(
            x + 20,
            b.bottom() - 3,
            " Enter  Review ",
            ink(CYAN).bold(),
            Confirm,
        );
    }
}
