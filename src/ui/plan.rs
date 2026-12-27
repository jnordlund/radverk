mod comparison;
use super::*;
use crate::plan::{Command as C, Panel};

fn metric(value: Option<f64>) -> String {
    match value {
        None => "—".into(),
        Some(0.0) => "0".into(),
        Some(v) if !(0.001..1e8).contains(&v) => format!("{v:.2e}"),
        Some(v) if v >= 1000.0 => format!("{v:.0}"),
        Some(v) => format!("{v:.4}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned(),
    }
}

impl Modal for kind::Plan {
    type State = Box<crate::plan::Panel>;
    type Screen = (Option<crate::plan::comparison::Stage>, bool, usize);
    const SCREEN: ScreenKey<Self> = |p, _| {
        (
            p.comparison.as_ref().map(|c| c.stage),
            p.detail.is_some() || p.comparison.as_ref().is_some_and(|c| c.path.is_some()),
            p.current,
        )
    };
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Local(|p| p.busy(), |p| p.tick());
    const KEY: Key<Self> = |p, k, scroll| {
        if let Some(path) = p.comparison.as_mut().and_then(|c| c.path.as_mut()) {
            return match input::text_key(k, scroll, || Some(path))? {
                Confirm => Some(PlanCommand(C::Details)),
                Dismiss => Some(PlanCommand(C::Back)),
                _ => None,
            };
        }
        p.key(k.code)
    };
    const PASTE: Paste<Self> = |p, text| {
        if let Some(path) = p.comparison.as_mut().and_then(|c| c.path.as_mut()) {
            input::paste_text(path, &text)
        }
    };
    const WHEEL: Wheel<Self> = |_, d, _, _| Some(PlanCommand(crate::plan::Command::Move(d)));
    const ACTION: Actions<Self::State> = Actions::Workspace(|app, action| {
        if let PlanCommand(C::ShareOperator) = action
            && let Some(Dialog::Plan(p)) = &app.dialog
            && p.comparison.is_none()
        {
            if let Some(report) = p.operator_report() {
                app.share_plan(report, true);
            }
            return;
        }
        if let PlanCommand(cmd @ (C::SharePair | C::CopyPair)) = action
            && let Some(Dialog::Plan(p)) = &mut app.dialog
            && let Some(c) = &mut p.comparison
        {
            if let Some(report) = c.report() {
                if cmd == C::SharePair {
                    app.share_pair(report);
                } else {
                    app.copy_name(report);
                }
            } else {
                c.notice = "Report unavailable or larger than 64 KiB."
            }
            return;
        }
        if let PlanCommand(cmd) = action
            && let Some(Dialog::Plan(p)) = &mut app.dialog
            && p.command(cmd, &app.tabs, app.current)
        {
            if let Some(position) = p.position() {
                app.tabs[app.current].query.plan_position = Some(position);
            }
            app.dialog = None;
        }
    });
    const DRAW: Draw<Self> = |p, ui, app, r| ui.plan_tree(p, app.tab().query.mode, r);
}

impl Canvas<'_, '_> {
    pub(super) fn plan_tree(&mut self, panel: &mut Panel, mode: Mode, r: Rect) {
        let w = (r.width - 4).min(120);
        let h = (r.height - 2).min(40);
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        let x = b.x + 2;
        let y = b.y + 1;
        let bottom = b.bottom() - 2;
        let width = w - 4;
        if let Some(c) = &mut panel.comparison {
            self.compare_plans(c, b, &mut panel.page);
            return;
        }
        let title = if mode == Mode::Estimate {
            " Estimated plan · Tree "
        } else {
            " Actual plan · Tree "
        };
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(MINT))
                .title(title),
            b,
        );
        self.button(x, bottom, " Esc Grid ", ink(CYAN), PlanCommand(C::Back));
        if !panel.message.is_empty() {
            self.put(x, y, width, panel.message, ink(GOLD));
            return;
        }
        let stmt = &panel.statements[panel.current];
        let op = &stmt.operators[panel.visible[panel.selected]];
        if let Some(doc) = &panel.detail {
            let heading = format!("Operator details · {}", display_text(&op.name));
            self.put(x, y, width, &clip(&heading, width), ink(MINT).bold());
            panel.page = (h - 6) as usize;
            panel.scroll = panel.scroll.min(doc.lines.saturating_sub(panel.page));
            for (i, (heading, line)) in doc.page(panel.scroll, panel.page).enumerate() {
                self.put(
                    x,
                    y + 2 + i as u16,
                    width,
                    line,
                    if heading.is_some() {
                        ink(CYAN).bold()
                    } else {
                        ink(FG)
                    },
                );
            }
            self.button(x, bottom, " Esc Tree ", ink(CYAN), PlanCommand(C::Back));
            self.button(
                x + 14,
                bottom,
                " ↑ Up ",
                ink(CYAN),
                PlanCommand(C::Move(-1)),
            );
            self.button(
                x + 22,
                bottom,
                " ↓ Down ",
                ink(CYAN),
                PlanCommand(C::Move(1)),
            );
            self.put(
                x + 33,
                bottom,
                width - 33,
                &format!("PgUp PgDn   {} / {}", panel.scroll + 1, doc.lines),
                ink(DIM),
            );
            return;
        }
        if panel.busy() {
            self.put(x, y, width, "Reading operator details…", ink(DIM));
            return;
        }
        let info = format!(
            "Statement {}/{} · Result {}{}",
            panel.current + 1,
            panel.statements.len(),
            stmt.result + 1,
            if stmt.partial { " · Partial" } else { "" }
        );
        self.put(
            x,
            y,
            width - 23,
            &info,
            if stmt.partial {
                ink(GOLD)
            } else {
                ink(MINT).bold()
            },
        );
        if panel.statements.len() > 1 {
            self.button(
                b.right() - 24,
                y,
                " [ Prev ",
                ink(CYAN),
                PlanCommand(C::Statement(-1)),
            );
            self.button(
                b.right() - 14,
                y,
                " ] Next ",
                ink(CYAN),
                PlanCommand(C::Statement(1)),
            );
        }
        self.put(
            x,
            y + 1,
            width,
            &clip(&display_text(&stmt.sql), width),
            ink(DIM),
        );
        self.button(
            x,
            y + 2,
            " h Highest cost ",
            ink(CYAN),
            PlanCommand(C::Hottest),
        );
        self.button(
            x + 18,
            y + 2,
            " a Share operator ",
            ink(CYAN),
            PlanCommand(C::ShareOperator),
        );
        let name_width = width - 33;
        self.put(
            x,
            y + 3,
            name_width,
            "   Operator / object",
            ink(CYAN).bold(),
        );
        self.put(
            x + name_width,
            y + 3,
            33,
            "  Est. rows     Actual  Est. cost",
            ink(CYAN).bold(),
        );
        panel.page = (h - 12) as usize;
        let start = panel
            .selected
            .saturating_sub(panel.page / 2)
            .min(panel.visible.len().saturating_sub(panel.page));
        for (row, &i) in panel
            .visible
            .iter()
            .enumerate()
            .skip(start)
            .take(panel.page)
        {
            let node = &stmt.operators[i];
            let line = y + 4 + (row - start) as u16;
            let active = row == panel.selected;
            let style = if active { selected() } else { ink(FG) };
            let flags = format!(
                "{}{}",
                if node.expensive { "!" } else { " " },
                if node.skew { "~" } else { " " }
            );
            self.item(b, line, &flags, style, PlanCommand(C::Select(row)));
            if node.expensive || node.skew {
                self.put(x, line, 2, &flags, style.fg(GOLD).bold());
            }
            let depth = node.depth.min((name_width as usize - 22) / 2);
            let pos = x + 3 + depth as u16 * 2;
            if depth < node.depth {
                self.put(x + 3, line, 1, "…", style.fg(DIM));
            }
            let arrow = if !node.branch {
                "·"
            } else if panel.collapsed.contains(&(panel.current, i)) {
                "▸"
            } else {
                "▾"
            };
            self.put(pos, line, 1, arrow, style.fg(CYAN));
            if node.branch {
                self.hits.push((
                    Rect::new(pos, line, 2, 1),
                    PlanCommand(C::SelectBranch(row)),
                ));
            }
            let mut label = display_text(&node.name);
            if !node.object.is_empty() {
                label.push_str(" · ");
                label.push_str(&display_text(&node.object));
            }
            let space = x + name_width - pos - 2;
            self.put(pos + 2, line, space, &clip(&label, space), style);
            let values = format!(
                "{:>11}{:>11}{:>11}",
                metric(node.estimate),
                metric(node.actual),
                metric(node.cost)
            );
            self.put(x + name_width, line, 33, &values, style);
        }
        let label = format!(
            "{}  {}{}",
            if op.object.is_empty() {
                "Operator"
            } else {
                "Object"
            },
            display_text(if op.object.is_empty() {
                &op.name
            } else {
                &op.object
            }),
            if op.skew { " · Row mismatch" } else { "" }
        );
        self.put(x, bottom - 5, width, &clip(&label, width), ink(FG).bold());
        let info = format!(
            "Depth {}   Est. subtree cost {}   Row {}/{}",
            op.depth,
            metric(op.subtree),
            panel.selected + 1,
            panel.visible.len()
        );
        self.put(
            x,
            bottom - 4,
            width,
            if panel.share_notice.is_empty() {
                &info
            } else {
                panel.share_notice
            },
            ink(DIM),
        );
        self.put(
            x,
            bottom - 2,
            width,
            "! ≥20% of known local costs   ~ ≥10× row gap   — unavailable",
            ink(GOLD),
        );
        self.button(
            x + 12,
            bottom,
            " ← Fold ",
            ink(CYAN),
            PlanCommand(C::Branch(false)),
        );
        self.button(
            x + 22,
            bottom,
            " → Expand ",
            ink(CYAN),
            PlanCommand(C::Branch(true)),
        );
        self.button(
            x + 34,
            bottom,
            " c Compare ",
            ink(CYAN).bold(),
            PlanCommand(C::Compare),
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
