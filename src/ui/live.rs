use super::*;
use radverk::db::live::Monitor;

fn count(value: Option<i64>, width: u16) -> String {
    let mut text = value.map_or_else(|| "—".into(), |n| n.to_string());
    if let Some(n) = value
        && text.len() > width as usize
    {
        text = format!("{:.3e}", n as f64);
    }
    format!("{text:>w$}", w = width as usize)
}

impl Canvas<'_, '_> {
    pub(super) fn live_stats(&mut self, area: Rect, monitor: &Monitor, top: &mut usize, ms: u128) {
        let x = area.x + 1;
        let y = area.y;
        let w = area.width - 2;
        let elapsed = query_time(ms);
        self.put(
            area.right() - 10,
            y - 1,
            9,
            &format!(" {elapsed} "),
            ink(GOLD),
        );
        let caption = monitor.label();
        self.put(x, area.bottom(), w, &caption, ink(GOLD));
        self.button(
            x + 22,
            area.bottom(),
            " f Freeze   ",
            ink(CYAN),
            FreezeStats,
        );
        self.button(x + 34, area.bottom(), " [ ", ink(CYAN), StepStats(false));
        self.button(x + 37, area.bottom(), " ] ", ink(CYAN), StepStats(true));
        self.button(x + 40, area.bottom(), " y Copy ", ink(CYAN), CopyStats);
        let sample = match monitor.displayed() {
            Err(message) => {
                self.put(x, y, w, "Live statistics unavailable", ink(GOLD).bold());
                self.f.render_widget(
                    Paragraph::new(message.to_string())
                        .style(ink(FG))
                        .wrap(Wrap { trim: true }),
                    Rect::new(x, y + 2, w, area.height - 3),
                );
                self.put(
                    x,
                    area.bottom() - 1,
                    w,
                    "Query continues · Esc returns to results",
                    ink(DIM),
                );
                return;
            }
            Ok(None) => {
                self.put(
                    x,
                    y,
                    w,
                    if caption == "Waiting" {
                        "Waiting for a visible request…"
                    } else {
                        "Missing sample · No visible request"
                    },
                    ink(DIM),
                );
                self.put(
                    x,
                    y + 2,
                    w,
                    "No metrics yet · Check server state permissions.",
                    ink(GOLD),
                );
                return;
            }
            Ok(Some(s)) => s,
        };
        let mut title = format!(
            "Session {} · Request {} · {}",
            sample.session, sample.request, sample.status
        );
        if let Some(offset) = sample.offset {
            title.push_str(&format!(" · Byte {offset}"));
        }
        self.put(x, y, w, &clip(&title, w), ink(CYAN).bold());
        self.put(x, y + 1, w, &clip(&sample.statement, w), ink(FG));
        if sample.operators.is_empty() {
            self.put(
                x,
                y + 3,
                w,
                "Operator counts unavailable for this statement.",
                ink(GOLD),
            );
            self.put(
                x,
                y + 4,
                w,
                "Check profiling and database permissions.",
                ink(DIM),
            );
            return;
        }
        let rows = (area.height - 3) as usize;
        let total = sample.operators.len();
        *top = (*top).min(total.saturating_sub(rows));
        let col = ((w - 26) / 3).clamp(10, 20);
        let name = w - col * 3 - 5;
        let headers = ["Observed", "Δ rows", "Estimated"];
        self.put(x, y + 2, w, "Node Operator", ink(DIM).bold());
        for (i, h) in headers.into_iter().enumerate() {
            self.put(
                x + 5 + name + i as u16 * col,
                y + 2,
                col,
                &format!("{h:>n$}", n = col as usize),
                ink(DIM).bold(),
            );
        }
        for (j, op) in sample.operators.iter().skip(*top).take(rows).enumerate() {
            let line = y + 3 + j as u16;
            let active = op.delta.is_some_and(|d| d > 0);
            self.put(x, line, 4, &format!("{:>4}", op.node), ink(DIM));
            self.put(
                x + 5,
                line,
                name,
                &clip(&op.name, name),
                ink(if active { MINT } else { FG }),
            );
            for (i, (value, color)) in [
                (op.observed, FG),
                (op.delta, if active { MINT } else { DIM }),
                (op.estimated, GOLD),
            ]
            .into_iter()
            .enumerate()
            {
                self.put(
                    x + 5 + name + i as u16 * col,
                    line,
                    col,
                    &format!(" {}", count(value, col - 1)),
                    ink(color),
                );
            }
        }
        let suffix = if sample.clipped { "+" } else { "" };
        self.put(
            x + 49,
            area.bottom(),
            w.saturating_sub(49),
            &format!("{}/{total}{suffix}", *top + 1),
            ink(DIM),
        );
    }
}
