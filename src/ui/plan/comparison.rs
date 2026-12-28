use super::*;
use crate::plan::comparison::{Comparison, Stage};
use radverk::db::plan::Operator;

fn label(op: Option<&Operator>) -> String {
    let Some(op) = op else {
        return "—".into();
    };
    let mut name = display_text(&op.name);
    if !op.logical.is_empty() && op.logical != op.name {
        name.push_str(" · ");
        name.push_str(&display_text(&op.logical));
    }
    name
}

fn delta(a: Option<f64>, b: Option<f64>) -> String {
    match a.zip(b).map(|(a, b)| b - a) {
        None => "—".into(),
        Some(0.) => "0".into(),
        Some(n) => format!(
            "{}{}",
            if n > 0. { "+" } else { "−" },
            metric(Some(n.abs()))
        ),
    }
}

impl Canvas<'_, '_> {
    pub(super) fn compare_plans(&mut self, c: &mut Comparison, b: Rect, page: &mut usize) {
        use Stage::*;
        let x = b.x + 2;
        let y = b.y + 1;
        let w = b.width - 4;
        let bottom = b.bottom() - 2;
        let title = match c.stage {
            _ if c.operator.is_some() => " Query Store · Plan operators ",
            Baseline => " Compare plans · Choose baseline A ",
            Candidate => " Compare plans · Choose comparison B ",
            Changes => " Compare plans · Differences ",
            Fields if c.changes.is_empty() => " Compare plans · Parameters · Local only ",
            Fields => " Compare plans · Operator details ",
        };
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(MINT))
                .title(title),
            b,
        );
        if let Some(index) = c.operator {
            let choice = &c.choices[c.selected];
            self.put(x, y, w, &choice.label, ink(CYAN).bold());
            self.put(
                x,
                y + 1,
                w,
                "Estimated rows   Operator and object",
                ink(DIM),
            );
            let ops = &choice.statement.operators;
            *page = (b.height - 9) as usize;
            let first = index
                .saturating_sub(*page / 2)
                .min(ops.len().saturating_sub(*page));
            for (i, op) in ops.iter().enumerate().skip(first).take(*page) {
                let text = format!(
                    "{:>14}   {}{}  {}",
                    metric(op.estimate),
                    "  ".repeat(op.depth.min(12)),
                    op.name,
                    op.object
                );
                self.item(
                    b,
                    y + 2 + (i - first) as u16,
                    &display_text(&text),
                    if index == i { selected() } else { ink(FG) },
                    PlanCommand(C::Select(i)),
                );
            }
            if let Some(op) = ops.get(index) {
                self.put(x, bottom - 2, w, &label(Some(op)), ink(MINT));
                self.put(x, bottom - 1, w, &display_text(&op.object), ink(FG));
            }
            self.button(x, bottom, " Esc Plans ", ink(CYAN), PlanCommand(C::Back));
            return;
        }
        let back = match c.stage {
            Baseline => " Esc Back ",
            Candidate => " Esc Baseline ",
            Changes => " Esc Plans ",
            Fields => " Esc Differences ",
        };
        self.button(x, bottom, back, ink(CYAN), PlanCommand(C::Back));
        if c.busy() || c.error.is_some() {
            self.put(
                x,
                y,
                w,
                c.error.unwrap_or("Reading captured plans…"),
                ink(GOLD),
            );
            return;
        }
        if let Some(path) = &c.path {
            self.put(
                x,
                y,
                w,
                "Import .sqlplan · local path · Ctrl+U clear",
                ink(MINT),
            );
            self.put(
                x,
                y + 2,
                w,
                &input_tail(&display_text(path), w as usize - 1),
                ink(FG),
            );
            self.put(x, y + 4, w, c.notice, ink(GOLD));
            self.button(
                x + 20,
                bottom,
                " Enter Import ",
                selected(),
                PlanCommand(C::Details),
            );
            return;
        }
        if c.stage == Changes {
            if !c.history {
                self.button(
                    x,
                    bottom - 1,
                    " m Markdown ",
                    ink(CYAN),
                    PlanCommand(C::CopyPair),
                );
                self.button(
                    x + 13,
                    bottom - 1,
                    " a Share pair ",
                    ink(CYAN),
                    PlanCommand(C::SharePair),
                );
            }
            self.button(x + 35, bottom, " s Swap ", ink(CYAN), PlanCommand(C::Swap));
        }
        if matches!(c.stage, Baseline | Candidate) {
            if c.history {
                self.button(
                    x,
                    bottom - 1,
                    "Space Operators",
                    ink(CYAN),
                    PlanCommand(C::Toggle),
                );
                self.put(x + 17, bottom - 1, w - 17, c.notice, ink(GOLD));
            } else {
                self.button(
                    x,
                    bottom - 1,
                    " i Import .sqlplan ",
                    ink(CYAN),
                    PlanCommand(C::Import),
                );
            }
            if c.choices.is_empty() {
                self.put(x, y, w, "Import saved plans · No SQL runs", ink(FG));
                return;
            }
            let info = if c.stage == Baseline {
                "Captured statements · R result · S statement".into()
            } else {
                format!("A  {}", c.choices[c.pair[0]].label)
            };
            self.put(x, y, w, &clip(&display_text(&info), w), ink(CYAN).bold());
            *page = (b.height - 10) as usize;
            let start = c
                .selected
                .saturating_sub(*page / 2)
                .min(c.choices.len().saturating_sub(*page));
            for (i, choice) in c.choices.iter().enumerate().skip(start).take(*page) {
                let style = if i == c.selected { selected() } else { ink(FG) };
                self.item(
                    b,
                    y + 2 + (i - start) as u16,
                    &display_text(&choice.label),
                    style,
                    PlanCommand(C::Select(i)),
                );
            }
            let stmt = &c.choices[c.selected].statement;
            let summary = format!(
                "Statement {} / {} · {} operators",
                c.selected + 1,
                c.choices.len(),
                stmt.operators.len()
            );
            self.put(x, bottom - 4, w, &summary, ink(MINT).bold());
            self.put(
                x,
                bottom - 3,
                w,
                &clip(&display_text(&stmt.sql), w),
                ink(FG),
            );
            let action = if c.stage == Baseline {
                " Enter Set baseline "
            } else {
                " Enter Compare "
            };
            self.button(
                b.right() - 23,
                bottom,
                action,
                selected(),
                PlanCommand(C::Details),
            );
            self.put(x + 17, bottom, 26, "↑ ↓ Select · No SQL runs", ink(DIM));
            return;
        }
        let [a, d] = c.pair.map(|i| &c.choices[i]);
        for (i, (side, choice)) in [("A", a), ("B", d)].into_iter().enumerate() {
            self.put(
                x,
                y + i as u16,
                w,
                &clip(&format!("{side}  {}", display_text(&choice.label)), w),
                ink(if i == 0 { CYAN } else { MINT }).bold(),
            );
        }
        self.put(
            x,
            y + 2,
            w,
            if c.notice.is_empty() {
                c.warning()
            } else {
                c.notice
            },
            ink(GOLD),
        );
        if c.changes.is_empty() && c.detail.is_none() {
            self.put(
                x,
                y + 4,
                w,
                if c.includes_file() {
                    "No operator differences in imported fields. Check seek predicates in XML."
                } else {
                    "No operator differences in captured data."
                },
                ink(MINT).bold(),
            );
            if c.has_parameters() {
                self.button(
                    b.right() - 21,
                    bottom,
                    " Enter Parameters ",
                    selected(),
                    PlanCommand(C::Details),
                );
            }
            return;
        }
        let ops = |change: &radverk::db::plan::diff::Change| {
            [
                change.left.map(|i| &a.statement.operators[i]),
                change.right.map(|i| &d.statement.operators[i]),
            ]
        };
        let change = c.changes.get(c.selected);
        if let Some(doc) = &c.detail {
            let side = if c.side == 0 { "A" } else { "B" };
            let heading = format!(
                "{side} · {} · Line {} / {}",
                change.map_or_else(|| "Parameters".into(), |item| label(ops(item)[c.side])),
                c.scroll + 1,
                doc.lines
            );
            self.put(x, y + 3, w, &clip(&heading, w), ink(GOLD).bold());
            *page = (b.height - 9) as usize;
            c.scroll = c.scroll.min(doc.lines.saturating_sub(*page));
            for (i, (_, line)) in doc.page(c.scroll, *page).enumerate() {
                self.put(x, y + 5 + i as u16, w, line, ink(FG));
            }
            for (i, text) in [" ← A Baseline ", " → B Comparison "].iter().enumerate() {
                if change.is_none_or(|item| ops(item)[i].is_some()) {
                    self.button(
                        x + 19 + 16 * i as u16,
                        bottom,
                        text,
                        if c.side == i { selected() } else { ink(CYAN) },
                        PlanCommand(C::Branch(i == 1)),
                    );
                }
            }
            self.put(x + 54, bottom, w - 54, "↑ ↓ Scroll", ink(DIM));
            return;
        }
        let Some(change) = change else { return };
        let pair = ops(change);
        let half = (w - 12) / 2;
        self.put(x, y + 3, 11, "Change", ink(DIM).bold());
        self.put(x + 12, y + 3, half, "A · Baseline", ink(CYAN).bold());
        self.put(
            x + 12 + half,
            y + 3,
            half,
            "B · Comparison",
            ink(MINT).bold(),
        );
        *page = (b.height - 18) as usize;
        let start = c
            .selected
            .saturating_sub(*page / 2)
            .min(c.changes.len().saturating_sub(*page));
        for (i, item) in c.changes.iter().enumerate().skip(start).take(*page) {
            let line = y + 4 + (i - start) as u16;
            let style = if i == c.selected { selected() } else { ink(FG) };
            let tag = format!(
                "{} {}",
                if item.ambiguous { "?" } else { " " },
                item.label()
            );
            self.item(b, line, &tag, style, PlanCommand(C::Select(i)));
            for (side, op) in ops(item).into_iter().enumerate() {
                self.put(
                    x + 12 + side as u16 * half,
                    line,
                    half,
                    &clip(&label(op), half - 1),
                    style,
                );
            }
        }
        let info = format!(
            "{} / {} · {}{}",
            c.selected + 1,
            c.changes.len(),
            change.reason,
            if change.ambiguous {
                " · ? Ambiguous match"
            } else {
                ""
            }
        );
        self.put(x, bottom - 11, w, &info, ink(GOLD).bold());
        for (i, op) in pair.iter().enumerate() {
            let object = op
                .filter(|o| !o.object.is_empty())
                .map_or("—", |o| o.object.as_str());
            self.put(
                x,
                bottom - 10 + i as u16,
                w,
                &clip(
                    &format!(
                        "{}  {}",
                        if i == 0 { "A" } else { "B" },
                        display_text(object)
                    ),
                    w,
                ),
                ink(FG),
            );
        }
        self.put(
            x,
            bottom - 8,
            w,
            &format!("{:<20}{:>16}{:>16}{:>16}", "Metric", "A", "B", "Δ B − A"),
            ink(CYAN).bold(),
        );
        let values = |op: Option<&Operator>| {
            [
                op.and_then(|o| o.cost),
                op.and_then(|o| o.subtree),
                op.and_then(|o| o.estimate),
                op.and_then(|o| o.actual),
                op.and_then(|o| o.executes),
            ]
        };
        let [left, right] = pair.map(values);
        for (i, name) in [
            "Est. local cost",
            "Est. subtree cost",
            "Estimated rows",
            "Actual rows",
            "Executions",
        ]
        .into_iter()
        .enumerate()
        {
            let line = bottom - 7 + i as u16;
            let (a, b) = (left[i], right[i]);
            self.put(
                x,
                line,
                w,
                &format!(
                    "{name:<20}{:>16}{:>16}{:>16}",
                    metric(a),
                    metric(b),
                    delta(a, b)
                ),
                ink(if a == b { DIM } else { FG }),
            );
        }
        self.put(
            x + 29,
            bottom - 1,
            w - 29,
            "— unknown   ? ambiguous   Cost in optimizer units",
            ink(DIM),
        );
        self.button(
            x + 15,
            bottom,
            " ↑ Prev ",
            ink(CYAN),
            PlanCommand(C::Move(-1)),
        );
        self.button(
            x + 25,
            bottom,
            " ↓ Next ",
            ink(CYAN),
            PlanCommand(C::Move(1)),
        );
        self.button(
            b.right() - 19,
            bottom,
            " Enter Details ",
            selected(),
            PlanCommand(C::Details),
        );
    }
}

#[test]
fn absolute_changes_preserve_unknowns_and_zero() {
    assert_eq!(delta(None, Some(12.)), "—");
    assert_eq!(delta(Some(0.), None), "—");
    assert_eq!(delta(Some(0.), Some(0.)), "0");
    assert_eq!(delta(Some(0.), Some(12.)), "+12");
    assert_eq!(delta(Some(0.5), Some(0.)), "−0.5");
}
