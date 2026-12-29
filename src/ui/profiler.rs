use super::*;
use crate::{
    profiler::{Command as C, Form, Panel},
    query::REVIEW_WIDTH as WIDTH,
};
use radverk::db::profiler::Template;

#[derive(PartialEq, Eq)]
pub(crate) enum Screen {
    Form(std::mem::Discriminant<Form>, bool),
    Review(Template, u64, i32),
    Capture {
        selected: usize,
        running: bool,
        exportable: bool,
    },
}

impl Modal for kind::Profiler {
    type State = Box<crate::profiler::Panel>;
    type Screen = Screen;
    const SCREEN: ScreenKey<Self> = |p, _| {
        if let Some(form) = &p.form {
            Screen::Form(std::mem::discriminant(form), p.io())
        } else if p.review.is_some() {
            let s = p.settings;
            Screen::Review(s.template, s.seconds, s.limit)
        } else {
            let capture = p.captures.get(p.selected);
            Screen::Capture {
                selected: p.selected,
                running: capture.is_some_and(|c| c.running()),
                exportable: capture.is_some_and(|c| c.view.is_some()),
            }
        }
    };
    const APPROVAL: ApprovalHook<Self> = |p| {
        if p.form.is_some() {
            Approval::None
        } else {
            p.review.as_mut().map_or(Approval::None, Approval::Review)
        }
    };
    const JOBS: Jobs<Self::State> = Jobs::Local(
        |p| {
            p.running()
                || (p.form.is_none() && p.review.as_ref().is_some_and(|r| r.pending.is_some()))
        },
        |p| p.tick(),
    );
    const KEY: Key<Self> = |p, k, scroll| p.key(k, scroll);
    const PASTE: Paste<Self> = |p, text| p.paste(&text);
    const WHEEL: Wheel<Self> = |_, d, _, _| Some(ProfilerCommand(C::Scroll(2 * d)));
    const ACTION: Actions<Self::State> = Actions::Workspace(App::profiler_action);
    const DRAW: Draw<Self> = |p, ui, app, r| ui.profiler(r, p, &app.profiler_filters.status);
}

impl Canvas<'_, '_> {
    pub(super) fn profiler(&mut self, r: Rect, p: &mut Panel, status: &str) {
        if p.form.is_none()
            && let Some(review) = &mut p.review
        {
            let total = review.target.lines + review.sql.as_ref().map_or(1, |sql| sql.lines);
            let h = (total + 7).min(usize::from(r.height - 2)) as u16;
            let x = (r.width - WIDTH - 6) / 2 + 3;
            let y = (r.height - h) / 2 + 1;
            self.review_sql(review, r, " Live Query Profiler ", "", " y  Start ");
            for (dx, label, cmd) in [
                (0, "t Template", C::Template),
                (15, "d Duration", C::Duration),
                (30, "b Buffer", C::Limit),
                (
                    43,
                    if p.filter.active() {
                        "f Filters ON"
                    } else {
                        "f Filters"
                    },
                    C::Filter,
                ),
            ] {
                self.button(x + dx, y, label, ink(CYAN), ProfilerCommand(cmd));
            }
            return;
        }
        let b = Rect::new((r.width - WIDTH - 6) / 2, 1, WIDTH + 6, r.height - 2);
        let x = b.x + 3;
        let y = b.y + 1;
        let bottom = b.bottom() - 2;
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(GOLD))
                .title(if p.offline {
                    " Offline XEL "
                } else {
                    " Live Query Profiler "
                }),
            b,
        );
        self.put(
            x,
            y,
            WIDTH,
            &clip(&display_text(&p.target), WIDTH),
            ink(GOLD).bold(),
        );
        self.put(x, bottom - 1, WIDTH, p.message, ink(GOLD));
        if let Some(form) = &p.form {
            let submit = match form {
                Form::Filter(filter, index) => {
                    self.put(
                        x,
                        y + 2,
                        WIDTH,
                        "Filter retained events · blank matches all",
                        ink(MINT),
                    );
                    for (i, (label, value)) in [
                        "Session ID",
                        "Application contains",
                        "Minimum duration (ms)",
                        "SQL contains",
                    ]
                    .iter()
                    .zip(&filter.0)
                    .enumerate()
                    {
                        let row = y + 4 + i as u16 * 2;
                        let style = if *index == i { selected() } else { ink(FG) };
                        self.item(
                            b,
                            row,
                            &format!(
                                "{label:<24}{}{}",
                                input_tail(value, 40),
                                if *index == i { "▏" } else { "" }
                            ),
                            style,
                            ProfilerCommand(C::Field(i)),
                        );
                    }
                    self.put(
                        x,
                        y + 13,
                        WIDTH,
                        "Tab  Next field    Ctrl+U  Clear    Text ignores case",
                        ink(DIM),
                    );
                    self.button(x, y + 12, "F2 ≥1s", ink(CYAN), ProfilerCommand(C::Slow));
                    self.button(
                        x + 9,
                        y + 12,
                        "F3 Radverk",
                        ink(CYAN),
                        ProfilerCommand(C::Radverk),
                    );
                    self.button(
                        x + 22,
                        y + 12,
                        &format!("F7 Slot {}", p.slot + 1),
                        ink(CYAN),
                        ProfilerCommand(C::Slot),
                    );
                    self.button(
                        x + 34,
                        y + 12,
                        "F8 Save",
                        ink(CYAN),
                        ProfilerCommand(C::Save),
                    );
                    self.button(
                        x + 44,
                        y + 12,
                        "F9 Load",
                        ink(CYAN),
                        ProfilerCommand(C::Load),
                    );
                    self.put(x, y + 14, WIDTH, status, ink(GOLD));
                    " Enter  Apply "
                }
                Form::Open(path) | Form::Export(path, _) => {
                    let open = matches!(form, Form::Open(_));
                    self.put(
                        x,
                        y + 2,
                        WIDTH,
                        if open {
                            "Open local .xel · 64 MiB each · multi:a.xel|b.xel"
                        } else {
                            "Export filtered events · new JSON file · no overwrite"
                        },
                        ink(MINT),
                    );
                    self.put(
                        x,
                        y + 4,
                        WIDTH,
                        "May contain sensitive SQL, literals and application names.",
                        ink(GOLD),
                    );
                    self.put(
                        x,
                        y + 6,
                        WIDTH,
                        &format!("{}▏", input_tail(path, 66)),
                        selected(),
                    );
                    if open {
                        " Enter  Open "
                    } else {
                        " Enter  Save "
                    }
                }
            };
            if !p.io() {
                self.button(x, bottom, " Esc  Cancel ", ink(CYAN), Dismiss);
                self.button(x + 23, bottom, submit, selected(), Confirm);
            } else if p.offline && p.captures.is_empty() {
                self.button(x, bottom, " F6  Cancel ", ink(RED), Cancel);
            }
            return;
        }
        for (i, c) in p.captures.iter().enumerate() {
            let status = if c.stop.is_cancelled() && c.running() {
                "Stopping"
            } else if c.running() {
                "Live"
            } else if c.status.starts_with("Stopped") {
                "Done"
            } else if p.offline {
                "File"
            } else {
                "Check"
            };
            self.button(
                x + i as u16 * 13,
                y + 1,
                &format!(" {} {status} ", i + 1),
                if i == p.selected {
                    selected()
                } else {
                    ink(CYAN)
                },
                ProfilerCommand(C::Select(i)),
            );
        }
        if !p.offline && p.captures.len() < 4 {
            self.button(x + 54, y + 1, "n New", ink(CYAN), ProfilerCommand(C::New));
        }
        let c = &mut p.captures[p.selected];
        if !p.offline {
            self.button(
                x + 60,
                y + 1,
                "m Hide",
                ink(CYAN),
                ProfilerCommand(C::Minimize),
            );
        }
        let o = c.options;
        self.button(
            x,
            y + 6,
            if o.hide_sql {
                "F4 Show SQL"
            } else {
                "F4 Hide SQL"
            },
            ink(CYAN),
            ProfilerCommand(C::ToggleSql),
        );
        self.button(
            x + 14,
            y + 6,
            &format!("s {}", crate::profiler::ORDERS[o.order]),
            ink(CYAN),
            ProfilerCommand(C::Sort),
        );
        self.button(
            x + 27,
            y + 6,
            if o.summary { "h Events" } else { "h Summary" },
            ink(CYAN),
            ProfilerCommand(C::Summary),
        );
        self.button(
            x + 39,
            y + 6,
            &format!("t Slow ≥{}ms", crate::profiler::THRESHOLDS[o.threshold]),
            ink(GOLD),
            ProfilerCommand(C::Threshold),
        );
        self.put(x, y + 2, WIDTH, &c.name, ink(DIM));
        if !p.offline {
            self.put(
                x + 43,
                y + 2,
                25,
                &format!("{} / {}s", elapsed(c.seconds()), c.settings.seconds),
                ink(DIM),
            );
        }
        self.put(
            x,
            y + 3,
            WIDTH,
            if c.stop.is_cancelled() && c.running() {
                "Stopping and removing session…"
            } else {
                c.status
            },
            ink(CYAN),
        );
        if !p.offline && (c.paused() || c.running() && c.view.is_some()) {
            self.button(
                x + 51,
                y + 3,
                if c.paused() {
                    "Paused · p Resume"
                } else {
                    "p Pause view"
                },
                ink(GOLD),
                ProfilerCommand(C::Pause),
            );
        }
        if let Some(v) = &c.view {
            let data = &v.data;
            let label = if p.offline {
                "File".to_string()
            } else {
                format!("{} · max {}", c.settings.template.label(), c.settings.limit)
            };
            self.put(
                x,
                y + 4,
                WIDTH,
                &format!(
                    "{label} · {}/{} shown · {} clipped",
                    v.count,
                    data.events.len(),
                    v.clipped
                ),
                ink(FG),
            );
            let loss = if p.offline {
                if data.truncated {
                    "At least one file truncated or incomplete"
                } else {
                    "File · server loss unknown"
                }
                .to_string()
            } else {
                format!(
                    "Dropped {} · buffers {} · omitted {}{}",
                    data.dropped,
                    data.dropped_buffers,
                    data.omitted,
                    if data.truncated {
                        " · XML truncated"
                    } else {
                        ""
                    }
                )
            };
            self.put(x, y + 5, WIDTH, &loss, ink(GOLD));
            c.page = (bottom - y - 9) as usize;
            c.scroll = c.scroll.min(v.document.lines.saturating_sub(c.page));
            for (i, (_, line)) in v.document.page(c.scroll, c.page).enumerate() {
                self.put(
                    x,
                    y + 7 + i as u16,
                    WIDTH,
                    line,
                    ink(if line.starts_with("Slow · ") {
                        GOLD
                    } else {
                        FG
                    }),
                );
            }
            self.button(
                x + 37,
                bottom,
                "x Export",
                ink(CYAN),
                ProfilerCommand(C::Export),
            );
            self.button(
                x + 48,
                bottom,
                "↑",
                ink(CYAN),
                ProfilerCommand(C::Scroll(-1)),
            );
            self.button(
                x + 51,
                bottom,
                "↓",
                ink(CYAN),
                ProfilerCommand(C::Scroll(1)),
            );
            self.put(
                x + 54,
                bottom,
                14,
                &format!("{}/{}", c.scroll + 1, v.document.lines),
                ink(DIM),
            );
        }
        self.button(
            x + 18,
            bottom,
            if c.filter.active() {
                "f Filters ON"
            } else {
                "f Filters"
            },
            ink(CYAN),
            ProfilerCommand(C::Filter),
        );
        if c.running() {
            self.button(x, bottom, " F6  Stop ", ink(RED).bold(), Cancel);
        } else {
            self.button(x, bottom, " Enter  Close ", selected(), Dismiss);
        }
    }
}
