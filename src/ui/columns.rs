use super::*;
use crate::columns::{Command as C, PAGE, Panel};

impl Modal for kind::Columns {
    type State = crate::columns::Panel;
    type Screen = ();
    const SCREEN: ScreenKey<Self> = |_, _| ();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Idle;
    const KEY: Key<Self> = |p, k, _| p.key(k);
    const PASTE: Paste<Self> = |_, _| {};
    const WHEEL: Wheel<Self> = |_, d, _, _| Some(ColumnCommand(C::Step(d)));
    const ACTION: Actions<Self::State> = Actions::Workspace(App::column_action);
    const DRAW: Draw<Self> = |p, ui, app, r| ui.columns(&app.tab().grid, p, r);
}

impl Canvas<'_, '_> {
    pub(super) fn columns(&mut self, grid: &Grid, panel: &Panel, r: Rect) {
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
        let order = grid.columns();
        let index = order.iter().position(|&c| c == panel.column).unwrap();
        let visible = order.iter().filter(|&&c| !grid.cols[c].hidden).count();
        self.put(
            x,
            y,
            width,
            &format!(
                "{} / {}    {visible} visible    Hidden columns are excluded from export",
                index + 1,
                order.len()
            ),
            ink(DIM),
        );
        self.put(x, y + 2, width, "      Show   Column", ink(CYAN));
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
                &format!("{} {:>4}", if active { "›" } else { " " }, i + 1),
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
        let hint = if panel.message.is_empty() {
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
        self.button(x, bottom, " Esc Close ", ink(CYAN), Dismiss);
        self.put(x + 15, bottom, 24, "↑ ↓ Select   PgUp PgDn", ink(DIM));
        self.button(b.right() - 18, bottom, " Enter Done ", selected(), Confirm);
    }
}
