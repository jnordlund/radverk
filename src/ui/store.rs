use super::*;
use crate::store::{Command as C, Panel, number};
use radverk::db::store::Metric::*;

impl Modal for kind::Store {
    type State = Box<crate::store::Panel>;
    type Screen = (bool, bool);
    const SCREEN: ScreenKey<Self> = |p, _| (p.board.is_some(), p.detail.is_some());
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Local(|p| p.busy(), |p| p.tick());
    const KEY: Key<Self> = |p, k, _| p.key(k.code);
    const PASTE: Paste<Self> = |_, _| {};
    const WHEEL: Wheel<Self> = |_, d, _, _| Some(StoreCommand(crate::store::Command::Move(d)));
    const ACTION: Actions<Self::State> = Actions::Local(|p, action| match action {
        StoreCommand(cmd) if p.command(cmd) => ModalOutcome::Close,
        _ => ModalOutcome::Keep,
    });
    const DRAW: Draw<Self> = |p, ui, _, r| ui.store(p, r);
}

impl Canvas<'_, '_> {
    pub(super) fn store(&mut self, p: &mut Panel, r: Rect) {
        let w = (r.width - 4).min(120);
        let h = (r.height - 2).min(40);
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        let x = b.x + 2;
        let y = b.y + 1;
        let width = w - 4;
        let bottom = b.bottom() - 2;
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(MINT))
                .title(" Query Store "),
            b,
        );
        let target = if let Some(item) = &p.procedure {
            format!(
                "Statements · {} / {} · not procedure calls",
                p.profile.database,
                item.label()
            )
        } else {
            format!(
                "{} · {} / {}",
                p.profile.environment, p.profile.name, p.profile.database
            )
        };
        self.put(
            x,
            y,
            width,
            &clip(&display_text(&target), width),
            ink(FG).bold(),
        );
        self.button(
            x,
            bottom,
            if p.detail.is_some() {
                "Esc Back"
            } else {
                "Esc Close"
            },
            ink(CYAN),
            StoreCommand(C::Back),
        );
        if p.busy() {
            self.button(
                x + 13,
                bottom,
                "F6 Cancel",
                ink(GOLD),
                StoreCommand(C::Cancel),
            );
        } else if p.detail.is_none() {
            self.button(
                x + 13,
                bottom,
                "r Latest",
                ink(CYAN),
                StoreCommand(C::Refresh),
            );
        }
        if !p.message.is_empty() {
            self.put(x, y + 1, width, p.message, ink(GOLD));
        }
        let Some(board) = &p.board else {
            self.put(
                x,
                y + 3,
                width,
                &format!("Requested windows · {}h each · UTC", p.filter.hours),
                ink(DIM),
            );
            return;
        };
        if p.message.is_empty() {
            self.put(x, y + 1, width, &board.state, ink(MINT));
        }
        let windows = board.windows;
        let stamp = |t: chrono::DateTime<chrono::Utc>| t.format("%F %R").to_string();
        let a = format!(
            "A   {} → {} UTC{}",
            stamp(windows.split),
            stamp(windows.end),
            if windows.partial {
                " · in progress"
            } else {
                ""
            }
        );
        let older = format!(
            "B   {} → {} UTC",
            stamp(windows.start),
            stamp(windows.split)
        );
        self.put(x, y + 2, width, &a, ink(FG));
        self.put(x, y + 3, width, &older, ink(DIM));
        if let Some(detail) = &p.detail {
            let doc = detail.document();
            let (index, count) = detail.position();
            let id = board.queries[p.selected].id;
            self.put(
                x,
                y + 5,
                width,
                &if index == 0 {
                    format!("Query {id} · Plans, waits and SQL · End for SQL")
                } else {
                    format!("Query {id} · Selection {index} / {count} · UTC")
                },
                ink(MINT).bold(),
            );
            if p.procedure.is_some() && !p.busy() {
                self.button(
                    x,
                    y + 4,
                    "p Compare plans",
                    ink(CYAN),
                    StoreCommand(C::Plans),
                );
            }
            if count > 0 {
                self.button(
                    x + width - 36,
                    y + 4,
                    "Shift+Tab Previous",
                    ink(CYAN),
                    StoreCommand(C::Plan(-1)),
                );
                self.button(
                    x + width - 14,
                    y + 4,
                    "Tab Next plan",
                    ink(CYAN),
                    StoreCommand(C::Plan(1)),
                );
            }
            p.page = (bottom - y - 8) as usize;
            p.scroll = p.scroll.min(doc.lines.saturating_sub(p.page));
            for (i, (_, line)) in doc.page(p.scroll, p.page).enumerate() {
                self.put(x, y + 6 + i as u16, width, line, ink(FG));
            }
            self.button(x + 12, bottom, "↑ Up", ink(CYAN), StoreCommand(C::Move(-1)));
            self.button(
                x + 20,
                bottom,
                "↓ Down",
                ink(CYAN),
                StoreCommand(C::Move(1)),
            );
            self.put(
                x + 30,
                bottom,
                width - 30,
                &format!("PgUp PgDn   {} / {}", p.scroll + 1, doc.lines),
                ink(DIM),
            );
            return;
        }
        let f = p.filter;
        let active = if f.older { "B" } else { "A" };
        let average = f.average && f.metric != Runs;
        let unit = match f.metric {
            Duration | Cpu => "ms",
            Reads => "8 KiB pages",
            Runs => "runs",
        };
        let aggregation = if average { "avg/run" } else { "total" };
        let mut col = x;
        for (label, metric) in [
            ("d Duration", Duration),
            ("c CPU", Cpu),
            ("l Reads", Reads),
            ("e Runs", Runs),
        ] {
            self.button(
                col,
                y + 5,
                label,
                if f.metric == metric {
                    selected().bold()
                } else {
                    ink(CYAN)
                },
                StoreCommand(C::Sort(metric)),
            );
            col += label.len() as u16 + 3;
        }
        if f.metric != Runs {
            self.button(
                col,
                y + 5,
                "a Avg/total",
                ink(CYAN),
                StoreCommand(C::Average),
            );
        }
        let summary = format!("Top 50 by {active} · {aggregation} · {unit}     Δ = A vs B");
        self.put(x, y + 6, width, &summary, ink(GOLD));
        self.button(
            x + 55,
            y + 5,
            "Tab Rank A/B",
            ink(CYAN),
            StoreCommand(C::Period),
        );
        self.button(
            x + 24,
            bottom,
            &format!("w {}h", (windows.end - windows.split).num_hours()),
            ink(CYAN),
            StoreCommand(C::Span),
        );
        self.button(
            x + 33,
            bottom,
            "← Older",
            ink(CYAN),
            StoreCommand(C::Shift(-1)),
        );
        if !windows.partial {
            self.button(
                x + 43,
                bottom,
                "→ Newer",
                ink(CYAN),
                StoreCommand(C::Shift(1)),
            );
        }
        let line = |id: String, a: String, b: String, d: String, sql: &str| {
            format!("{id:>8} {a:>10} {b:>10} {d:>8}   {sql}")
        };
        self.put(
            x,
            y + 8,
            width,
            &line("Query".into(), "A".into(), "B".into(), "Δ".into(), "SQL"),
            ink(DIM).bold(),
        );
        p.page = (bottom - y - 10) as usize;
        let start = (p.selected + 1).saturating_sub(p.page);
        for (i, q) in board.queries.iter().enumerate().skip(start).take(p.page) {
            let [a, prev] = q.periods.map(|v| v.value(f.metric, average));
            let delta = match (a, prev) {
                (Some(a), Some(b)) if b > 0. => format!("{:+.1}%", (a / b - 1.) * 100.),
                _ => "—".into(),
            };
            let text = line(
                clip(&q.id.to_string(), 8),
                number(a),
                number(prev),
                clip(&delta, 8),
                &display_text(&q.preview),
            );
            self.item(
                b,
                y + 9 + (i - start) as u16,
                &text,
                if i == p.selected { selected() } else { ink(FG) },
                StoreCommand(C::Open(i)),
            );
        }
        if board.queries.is_empty() {
            self.put(
                x,
                y + 10,
                width,
                &format!("No executions in {active}. Try Tab to rank the other window."),
                ink(DIM),
            );
        } else {
            self.button(
                x + 54,
                bottom,
                "Enter Details",
                ink(CYAN),
                StoreCommand(C::Open(p.selected)),
            );
            self.put(
                x,
                bottom - 1,
                width,
                &format!(
                    "{} / {}   ↑ ↓   PgUp PgDn",
                    p.selected + 1,
                    board.queries.len()
                ),
                ink(DIM),
            );
        }
    }
}
