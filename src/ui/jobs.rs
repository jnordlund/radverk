use super::*;
use crate::jobs::{Command as C, Filter, Panel};
impl Modal for kind::Jobs {
    type State = Box<Panel>;
    type Screen = (bool, Filter);
    const SCREEN: ScreenKey<Self> = |p, _| (p.preview.is_some(), p.filter);
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Local(|p| p.job.is_some(), |p| p.tick());
    const KEY: Key<Self> = |p, k, _| p.key(k);
    const PASTE: Paste<Self> = |_, _| {};
    const WHEEL: Wheel<Self> = |_, d, _, _| Some(JobCommand(C::Move(d)));
    const ACTION: Actions<Self::State> = Actions::Workspace(App::job_action);
    const DRAW: Draw<Self> = |p, ui, app, r| ui.jobs(p, app, r);
}
impl Canvas<'_, '_> {
    pub(super) fn job_counters(&mut self, app: &App, mut x: u16, y: u16, compact: bool) {
        let [run, attention, unread] = app.job_counts();
        for (filter, label, tiny, n, color) in [
            (Filter::Running, "Run", "R", run, CYAN),
            (Filter::Attention, "!", "!", attention, GOLD),
            (Filter::Unread, "New", "N", unread, MINT),
        ] {
            let count = if n > 99 { "99+".into() } else { n.to_string() };
            let text = if compact {
                format!(" {tiny}{count}")
            } else {
                format!(" {label} {count} ")
            };
            self.button(
                x,
                y,
                &text,
                ink(if n > 0 { color } else { DIM }),
                JobFilter(filter),
            );
            x += text.len() as u16;
        }
    }
    fn jobs(&mut self, p: &mut Panel, app: &App, r: Rect) {
        let w = (r.width - 4).min(98);
        let h = (r.height - 2).min(36);
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        let (x, y, end, width) = (b.x + 2, b.y + 1, b.bottom() - 2, w - 4);
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(MINT))
                .title(" Jobs and notifications "),
            b,
        );
        self.button(x, end, " Esc Back ", ink(CYAN), JobCommand(C::Back));
        if let Some(preview) = &p.preview {
            self.put(
                x,
                y,
                width,
                "Support report · exact copy preview",
                ink(MINT),
            );
            for (i, line) in preview.lines().enumerate() {
                self.put(x, y + 2 + i as u16, width, line, ink(FG));
            }
            self.put(
                x,
                end - 2,
                width,
                "Local detection only · no login, network or connection tests",
                ink(DIM),
            );
            self.button(
                x + 16,
                end,
                " y Copy report ",
                selected(),
                JobCommand(C::Copy),
            );
            self.button(
                x + 34,
                end,
                if p.hide_system {
                    " s +System "
                } else {
                    " s −System "
                },
                ink(CYAN),
                JobCommand(C::System),
            );
            self.button(
                x + 48,
                end,
                if p.hide_tools {
                    " t +Tools "
                } else {
                    " t −Tools "
                },
                ink(CYAN),
                JobCommand(C::Tools),
            );
            return;
        }
        if p.job.is_some() {
            self.put(x, y, width, "Checking local tools…", ink(GOLD));
            return;
        }
        let [running, attention, unread] = app.job_counts();
        for (dx, label, filter) in [
            (0, " a All ".to_owned(), Filter::All),
            (9, format!(" r Running {running} "), Filter::Running),
            (27, format!(" ! Attention {attention} "), Filter::Attention),
            (48, format!(" u Unread {unread} "), Filter::Unread),
        ] {
            self.button(
                x + dx,
                y,
                &label,
                if filter == p.filter {
                    selected()
                } else {
                    ink(CYAN)
                },
                JobCommand(C::Filter(filter)),
            )
        }
        let previous = p.rows.get(p.selected).map(|r| r.source);
        p.rows = app.job_rows(p.filter);
        p.page = (end - y - 4) as usize;
        if let Some(source) = previous {
            if let Some(i) = p.rows.iter().position(|r| r.source == source) {
                p.selected = i
            } else {
                p.message = "Job left this list · Select a row before acting.";
                p.selected = usize::MAX;
            }
        }
        let current = p.rows.get(p.selected);
        if let Some(row) = current {
            if row.unread {
                self.button(
                    x + 50,
                    end,
                    " m Read ",
                    ink(CYAN),
                    JobCommand(C::Mark(row.source)),
                )
            }
            if row.cancel {
                self.button(
                    x + 59,
                    end,
                    " F6 Stop ",
                    ink(GOLD),
                    JobCommand(C::Cancel(row.source)),
                )
            }
        }
        self.put(
            x,
            end - 1,
            width,
            if p.message.is_empty() {
                "Enter opens source · Read status does not clear errors."
            } else {
                p.message
            },
            ink(DIM),
        );
        if p.rows.is_empty() {
            self.put(x, y + 3, width, "No recent jobs.", ink(DIM))
        }
        let top = p
            .selected
            .saturating_sub(p.page / 2)
            .min(p.rows.len().saturating_sub(p.page));
        for (i, row) in p.rows.iter().enumerate().skip(top).take(p.page) {
            self.item(
                b,
                y + 2 + (i - top) as u16,
                &display_text(&row.text),
                if i == p.selected { selected() } else { ink(FG) },
                JobCommand(C::Open(row.source)),
            );
        }
        self.button(
            x + 13,
            end,
            " M Mark all read ",
            ink(CYAN),
            JobCommand(C::Read),
        );
        self.button(x + 33, end, " d Doctor ", ink(CYAN), JobCommand(C::Doctor));
    }
}
