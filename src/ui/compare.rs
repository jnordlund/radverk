use super::*;
use crate::compare::{Command as C, PAGE, Panel};

impl Modal for kind::Compare {
    type State = Box<crate::compare::Panel>;
    type Screen = (bool, bool, bool);
    const SCREEN: ScreenKey<Self> = |p, _| (p.choosing, p.report.is_some(), p.detail.is_some());
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Local(|p| p.busy(), |p| p.tick());
    const KEY: Key<Self> = |p, k, _| p.key(k);
    const PASTE: Paste<Self> = |_, _| {};
    const WHEEL: Wheel<Self> = |_, d, _, _| Some(CompareCommand(C::Step(d)));
    const ACTION: Actions<Self::State> = Actions::Workspace(App::compare_action);
    const DRAW: Draw<Self> = |p, ui, _, r| ui.compare(p, r);
}

impl Canvas<'_, '_> {
    pub(super) fn compare(&mut self, p: &Panel, r: Rect) {
        let w = (r.width - 4).min(116);
        let h = PAGE as u16 + 12;
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(MINT))
                .title(" Compare data · Read only "),
            b,
        );
        let x = b.x + 2;
        let y = b.y + 1;
        let width = w - 4;
        for (offset, side, source) in [(0, "A", &p.a), (2, "B", &p.targets[p.target])] {
            let text = format!("{side}  {}", display_text(&source.label));
            self.put(
                x,
                y + offset,
                width,
                &clip(&text, width),
                ink(if offset == 0 { CYAN } else { MINT }).bold(),
            );
            self.put(x + 3, y + offset + 1, width - 3, &source.scope, ink(GOLD));
        }
        self.put(
            x,
            y + 4,
            width,
            "Loaded rows after filters · Visible columns only · No SQL run",
            ink(DIM),
        );
        let (title, index, count, next) = if let Some(doc) = &p.detail {
            (
                format!(
                    "Row details · Difference {} · {}",
                    p.row + 1,
                    p.report.as_ref().unwrap().label(p.row)
                ),
                p.top,
                doc.lines,
                " Enter List ",
            )
        } else if let Some(report) = &p.report {
            let s = &report.stats;
            (
                format!(
                    "Changed {}   Only A {}   Only B {}   Same {}",
                    s.changed, s.only_a, s.only_b, s.same
                ),
                p.row,
                report.len(),
                " Enter Details ",
            )
        } else if p.choosing {
            (
                "Choose result B".into(),
                p.target,
                p.targets.len(),
                " Enter Keys ",
            )
        } else {
            (
                format!("Match rows by unique key · {} selected", p.keys.len()),
                p.column,
                p.columns.len(),
                " Enter Compare ",
            )
        };
        self.put(x, y + 6, width, &title, ink(FG).bold());
        let line = y + 7;
        if let Some(doc) = &p.detail {
            for (i, (_, text)) in doc.page(p.top, PAGE).enumerate() {
                let color = if text.starts_with("  A ") {
                    CYAN
                } else if text.starts_with("  B ") {
                    MINT
                } else {
                    FG
                };
                self.put(x, line + i as u16, width, text, ink(color));
            }
        } else if count == 0 {
            self.put(
                x,
                line + 1,
                width,
                "No differences in the compared rows.",
                ink(MINT),
            );
        } else {
            let start = (index + 1).saturating_sub(PAGE);
            for i in start..(start + PAGE).min(count) {
                let text = if let Some(report) = &p.report {
                    report.summary(i)
                } else if p.choosing {
                    p.targets[i].label.clone()
                } else {
                    let (id, name, kind) = &p.columns[i];
                    let check = if p.keys.contains(id) { "x" } else { " " };
                    format!("[{check}]  {name}    {kind}")
                };
                self.item(
                    b,
                    line + (i - start) as u16,
                    &display_text(&text),
                    if i == index { selected() } else { ink(FG) },
                    CompareCommand(C::Select(i)),
                );
            }
        }
        let bottom = b.bottom() - 2;
        let message = if p.busy() { "Working…" } else { p.message };
        if message.is_empty() {
            if count > 0 {
                self.put(
                    x,
                    bottom - 2,
                    24,
                    &format!("{} / {}", index + 1, count),
                    ink(DIM),
                );
                self.put(x + 25, bottom - 2, 24, "↑ ↓   PgUp PgDn", ink(DIM));
            }
            if !p.choosing && p.report.is_none() {
                self.button(
                    b.right() - 20,
                    bottom - 2,
                    " Space Toggle ",
                    ink(CYAN),
                    CompareCommand(C::Toggle),
                );
            }
        } else {
            self.put(x, bottom - 2, width, message, ink(GOLD));
        }
        if !p.choosing && !p.busy() {
            self.button(x, bottom, " Esc Back ", ink(CYAN), CompareCommand(C::Back));
        }
        self.button(
            x + 13,
            bottom,
            if p.choosing || p.busy() {
                " Esc Close "
            } else {
                " q Close "
            },
            ink(CYAN),
            Dismiss,
        );
        if !p.busy() {
            for (right, label, offset) in [(false, " a Row A ", 25), (true, " b Row B ", 35)] {
                if p.duplicate.as_ref().is_some_and(|(side, _)| *side == right)
                    || p.report
                        .as_ref()
                        .is_some_and(|r| r.source(p.row, right).is_some())
                {
                    self.button(
                        x + offset,
                        bottom,
                        label,
                        ink(MINT),
                        CompareCommand(C::Original(right)),
                    );
                }
            }
        }
        if !p.busy() && count > 0 {
            self.button(b.right() - 19, bottom, next, selected(), Confirm);
        }
    }
}
