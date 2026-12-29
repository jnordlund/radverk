use super::*;
use crate::columns::{Command as C, PAGE, Panel};

impl Modal for kind::Columns {
    type State = crate::columns::Panel;
    type Screen = ();
    const SCREEN: ScreenKey<Self> = |_, _| ();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Idle;
    const KEY: Key<Self> = |p, k, _| p.key(k);
    const PASTE: Paste<Self> = |p, s| {
        if p.field.is_some() {
            input::paste_text(&mut p.value, &s)
        }
    };
    const WHEEL: Wheel<Self> = |_, d, _, _| Some(ColumnCommand(C::Step(d)));
    const ACTION: Actions<Self::State> = Actions::Workspace(App::column_action);
    const DRAW: Draw<Self> =
        |p, ui, app, r| ui.columns(&app.tab().grid, p, r, &app.result_layouts.status);
}

impl Canvas<'_, '_> {
    pub(super) fn columns(&mut self, grid: &Grid, panel: &Panel, r: Rect, saved: &str) {
        let w = (r.width - 4).min(94);
        let h = PAGE as u16 + 10;
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(MINT))
                .title(" Result columns "),
            b,
        );
        let x = b.x + 3;
        let y = b.y + 1;
        let width = w - 6;
        if panel.field.is_none() {
            self.button(
                x,
                b.bottom() - 1,
                " F4 Remember ",
                ink(CYAN),
                ColumnCommand(C::Remember),
            );
            self.button(
                x + 15,
                b.bottom() - 1,
                " F5 Forget ",
                ink(CYAN),
                ColumnCommand(C::Forget),
            );
            self.put(x + 28, b.bottom() - 1, width - 28, saved, ink(GOLD));
        }
        let order = panel.visible(grid);
        let index = order.iter().position(|&c| c == panel.column).unwrap_or(0);
        let visible = order.iter().filter(|&&c| !grid.cols[c].hidden).count();
        self.put(
            x,
            y,
            width,
            &format!(
                "{} / {}    {visible} visible    Hidden columns are excluded from export",
                if order.is_empty() { 0 } else { index + 1 },
                order.len()
            ),
            ink(DIM),
        );
        self.button(
            x,
            y + 1,
            [" F2 All ", " F2 Hidden ", " F2 Pinned "][panel.view],
            ink(CYAN),
            ColumnCommand(C::View),
        );
        self.button(
            x + 12,
            y + 1,
            " / Search ",
            ink(CYAN),
            ColumnCommand(C::Field(crate::columns::Input::Search)),
        );
        self.put(
            x + 23,
            y + 1,
            width - 23,
            &clip(
                &format!("{} marked · {}", panel.marked.len(), panel.search),
                width - 23,
            ),
            ink(DIM),
        );
        if order.is_empty() {
            self.put(
                x,
                y + 4,
                width,
                "No matches. Use F2 to change the view.",
                ink(GOLD),
            )
        }
        self.put(x, y + 2, width, "      Show   Column · source #", ink(CYAN));
        self.put(b.right() - 25, y + 2, 22, "Type", ink(CYAN));
        let first = (index + 1).saturating_sub(PAGE);
        for (i, &id) in order.iter().enumerate().skip(first).take(PAGE) {
            let c = &grid.cols[id];
            let row = y + 3 + (i - first) as u16;
            let active = index == i;
            let style = if active {
                selected()
            } else if c.hidden {
                ink(DIM)
            } else {
                ink(FG)
            };
            let name = if c.name.is_empty() {
                "(unnamed)"
            } else {
                &c.name
            };
            self.item(
                b,
                row,
                &format!(
                    "{} {:>4}",
                    if panel.marked.contains(&id) {
                        "+"
                    } else if active {
                        "›"
                    } else {
                        " "
                    },
                    id + 1
                ),
                style,
                ColumnCommand(C::Select(id)),
            );
            self.button(
                x + 6,
                row,
                if c.hidden { "[ ]" } else { "[x]" },
                style.fg(CYAN),
                ColumnCommand(C::Toggle(id)),
            );
            if c.pinned {
                self.put(x + 10, row, 1, "◆", style.fg(GOLD));
            }
            self.put(
                x + 13,
                row,
                width - 36,
                &clip(&display_text(name), width - 36),
                style,
            );
            self.put(
                b.right() - 25,
                row,
                22,
                &clip(&display_text(&c.kind), 22),
                style.fg(DIM),
            );
        }
        let bottom = b.bottom() - 2;
        let col = &grid.cols[panel.column];
        let hint = if panel.message.is_empty()
            && grid
                .cols
                .iter()
                .filter(|c| c.pinned && !c.hidden)
                .map(|c| c.width as usize)
                .sum::<usize>()
                > r.width as usize / 2
        {
            "Pinned columns use over half the terminal."
        } else if panel.message.is_empty() {
            "Reset restores automatic widths, order and visibility. Pins stay."
        } else {
            panel.message
        };
        self.put(
            x,
            bottom - 3,
            width,
            hint,
            ink(if panel.message.is_empty() { DIM } else { GOLD }),
        );
        for (offset, label, cmd) in [
            (
                0,
                if col.hidden {
                    " Space Show "
                } else {
                    " Space Hide "
                },
                C::Toggle(panel.column),
            ),
            (14, " ← Left ", C::Move(false)),
            (24, " → Right ", C::Move(true)),
            (35, if col.pinned { " p Unpin " } else { " p Pin " }, C::Pin),
            (46, " r Reset ", C::Reset),
        ] {
            self.button(x + offset, bottom - 2, label, ink(CYAN), ColumnCommand(cmd));
        }
        for (off, name, cmd) in [
            (0, " m Mark ", C::Mark),
            (8, " o Only ", C::Only),
            (16, " w Width ", C::Field(crate::columns::Input::Width)),
            (25, " a Fit ", C::Fit),
            (32, " F3 All ", C::FitAll),
            (40, " u Undo ", C::Undo),
            (48, " s Save ", C::Field(crate::columns::Input::Save)),
            (56, " l Load ", C::Field(crate::columns::Input::Load)),
        ] {
            self.button(x + off, bottom - 1, name, ink(CYAN), ColumnCommand(cmd))
        }
        if let Some(field) = panel.field {
            self.hits.clear();
            self.put(x, bottom - 2, width, &" ".repeat(width as usize), ink(FG));
            let label = format!("{field:?}  {}▏", input_tail(&panel.value, 40));
            self.put(x, bottom - 2, width, &label, selected());
            self.button(x, bottom, " Esc Cancel ", ink(CYAN), Dismiss);
            self.button(
                b.right() - 20,
                bottom,
                " Enter Apply ",
                selected(),
                ColumnCommand(C::Apply),
            );
            return;
        }
        self.button(x, bottom, " Esc Close ", ink(CYAN), Dismiss);
        self.put(x + 15, bottom, 24, "↑ ↓ Select   PgUp PgDn", ink(DIM));
        self.button(b.right() - 18, bottom, " Enter Done ", selected(), Confirm);
    }
}
