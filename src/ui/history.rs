use super::*;
use crate::history::Command::*;
use crate::history::{PAGE, Panel};

impl Modal for kind::History {
    type State = crate::history::Panel;
    type Screen = (bool, bool);
    const SCREEN: ScreenKey<Self> = |p, _| (p.clearing, p.comparison.is_some());
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Local(|p| p.busy(), |p| p.tick());
    const KEY: Key<Self> = |p, k, _| p.key(k);
    const PASTE: Paste<Self> = |p, text| p.paste(&text);
    const WHEEL: Wheel<Self> = |p, d, _, _| {
        p.step(d);
        None
    };
    const ACTION: Actions<Self::State> = Actions::Workspace(App::history_action);
    const DRAW: Draw<Self> = |p, ui, app, r| ui.history(app, r, p);
}

impl Canvas<'_, '_> {
    pub(super) fn history(&mut self, app: &App, r: Rect, panel: &Panel) {
        let w = (r.width - 4).min(106);
        let h = if panel.clearing {
            10
        } else {
            9 + 2 * PAGE as u16
        };
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        let x = b.x + 3;
        let y = b.y + 1;
        let width = w - 6;
        let bottom = b.bottom() - 2;
        let scope = app.history_store.as_ref().map_or_else(
            || "This session".into(),
            |store| format!("Local · {} only", store.label(app)),
        );
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(CYAN))
                .title(format!(" Query history · {} ", clip(&scope, width - 18))),
            b,
        );
        if let (Some(a), Some((c, scroll))) = (panel.base, panel.comparison) {
            let left = &app.history[a];
            let right = &app.history[c];
            self.put(
                x,
                y,
                width,
                &format!(
                    "− {} · {} ms   + {} · {} ms",
                    left.started(),
                    left.elapsed_ms.map_or("…".into(), |ms| ms.to_string()),
                    right.started(),
                    right.elapsed_ms.map_or("…".into(), |ms| ms.to_string())
                ),
                ink(FG),
            );
            self.file_diff(
                Rect::new(x, b.y, width, b.height),
                &left.sql,
                &right.sql,
                scroll,
            );
            self.button(x, bottom, " Esc Back ", ink(CYAN), Dismiss);
            self.put(
                x + 14,
                bottom,
                width - 14,
                "↑ ↓ Scroll · SQL by line",
                ink(DIM),
            );
            return;
        }
        if panel.clearing {
            self.put(
                x,
                y + 1,
                width,
                "Clear all query history, including hidden entries?",
                ink(GOLD).bold(),
            );
            self.put(
                x,
                y + 3,
                width,
                "Open tabs and running queries will stay open.",
                ink(FG),
            );
            if app.history_store.is_some() {
                self.put(
                    x,
                    y + 4,
                    width,
                    "Local history will be replaced on normal exit.",
                    ink(FG),
                );
            }
            self.button(x, bottom, " Esc  Cancel ", ink(CYAN), Dismiss);
            self.button(
                b.right() - 20,
                bottom,
                " y  Clear all ",
                ink(RED).bold(),
                Confirm,
            );
            return;
        }

        let text = format!(
            "Search   {}▏",
            input_tail(&panel.query, (width - 26) as usize)
        );
        self.put(x, y, width - 15, &text, ink(FG).bold());
        self.button(
            b.right() - 17,
            y,
            " Ctrl+U Clear ",
            ink(CYAN),
            Action::Clear,
        );
        let count = panel.matches.len();
        let position = if count == 0 { 0 } else { panel.selected + 1 };
        self.put(x + 2, y + 2, 19, "Local time", ink(DIM));
        self.put(x + 25, y + 2, 8, "Duration", ink(DIM));
        self.put(
            x + 35,
            y + 2,
            width - 35,
            "Environment · Profile / Database",
            ink(DIM),
        );
        let first = (panel.selected + 1).saturating_sub(PAGE);
        for (i, hit) in panel.matches.iter().enumerate().skip(first).take(PAGE) {
            let entry = &app.history[hit.index];
            let row = y + 3 + 2 * (i - first) as u16;
            let area = Rect::new(x - 1, row, width + 2, 2);
            let active = panel.selected == i;
            let style = if active { selected() } else { ink(FG) };
            self.f.buffer_mut().set_style(area, style);
            let duration = entry
                .elapsed_ms
                .map_or_else(|| "Running".into(), |ms| query_time(ms.into()));
            let meta = format!(
                "{} {}  {:>10}",
                if active { "›" } else { " " },
                entry.started(),
                duration
            );
            self.put(x, row, 34, &meta, style.bold());
            self.put(
                x + 35,
                row,
                width - 35,
                &clip(&display_text(&entry.label(app)), width - 35),
                style.fg(env_color(entry.environment)).bold(),
            );
            let sql = &entry.sql[hit.start..];
            let mut summary = sql[..sql.floor_char_boundary(512)]
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            if hit.start > 0 {
                summary.insert(0, '…');
            }
            let repeats = panel.counts[hit.index];
            let outcome = if panel.grouped && panel.query.trim().is_empty() && repeats > 1 {
                format!("×{repeats} {}", clip(&entry.outcome, 13))
            } else {
                clip(&entry.outcome, 19)
            };
            let offset = width - outcome.width() as u16;
            self.put(
                x + 2,
                row + 1,
                offset - 4,
                &clip(&display_text(&summary), offset - 4),
                style,
            );
            self.put(
                x + offset,
                row + 1,
                width - offset,
                &outcome,
                style.fg(if active { MINT } else { DIM }),
            );
            self.hits.push((area, PickHistory(hit.index)));
        }
        if count == 0 {
            let message = panel.error.unwrap_or(if app.history.is_empty() {
                "No queries yet. Run SQL in the editor to add an entry."
            } else if panel.busy() {
                "Searching…"
            } else {
                "No matching queries"
            });
            self.put(x, y + 4, width, message, ink(DIM));
        }
        self.put(
            x,
            bottom - 2,
            width,
            &format!("{position} / {count}    ↑ ↓ Select    Open without running"),
            ink(DIM),
        );
        if count > 0 {
            self.button(
                b.right() - 20,
                bottom - 2,
                if panel.base.is_some() {
                    " F3 Compare B "
                } else {
                    " F3 Mark A "
                },
                ink(CYAN),
                CompareRuns,
            );
        }
        self.button(x, bottom, " Esc  Close ", ink(CYAN), Dismiss);
        if !app.history.is_empty() {
            self.button(
                x + 16,
                bottom,
                " Ctrl+X Clear all ",
                ink(CYAN),
                ClearHistory,
            );
        }
        self.button(
            x + 36,
            bottom,
            if panel.grouped {
                " F2 Expand "
            } else {
                " F2 Group "
            },
            ink(CYAN),
            ToggleGrouping,
        );
        if let Some(hit) = panel.matches.get(panel.selected) {
            self.button(
                b.right() - 17,
                bottom,
                " Enter  Open ",
                selected(),
                PickHistory(hit.index),
            );
        }
    }
}
