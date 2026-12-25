use super::*;
use crate::jobs::{Command as C, Panel};
impl Modal for kind::Jobs {
    type State = Box<Panel>;
    type Screen = bool;
    const SCREEN: ScreenKey<Self> = |p, _| p.preview.is_some();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Local(|p| p.job.is_some(), |p| p.tick());
    const KEY: Key<Self> = |p, k, _| p.key(k);
    const PASTE: Paste<Self> = |_, _| {};
    const WHEEL: Wheel<Self> = |_, d, _, _| Some(JobCommand(C::Move(d)));
    const ACTION: Actions<Self::State> = Actions::Workspace(App::job_action);
    const DRAW: Draw<Self> = |p, ui, app, r| ui.jobs(p, app, r);
}
impl Canvas<'_, '_> {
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
        self.put(
            x,
            y,
            width,
            &format!(
                "{} unread · Enter opens the source · pending reviews stay visible",
                app.inbox.unread
            ),
            ink(MINT),
        );
        p.rows = app.job_rows();
        p.page = (end - y - 3) as usize;
        p.selected = p.selected.min(p.rows.len().saturating_sub(1));
        if p.rows.is_empty() {
            self.put(x, y + 3, width, "No recent jobs.", ink(DIM))
        }
        let top = p
            .selected
            .saturating_sub(p.page / 2)
            .min(p.rows.len().saturating_sub(p.page));
        for (i, (label, source)) in p.rows.iter().enumerate().skip(top).take(p.page) {
            self.item(
                b,
                y + 2 + (i - top) as u16,
                label,
                if i == p.selected { selected() } else { ink(FG) },
                JobCommand(C::Open(*source)),
            );
        }
        self.button(
            x + 13,
            end,
            " m Mark all read ",
            ink(CYAN),
            JobCommand(C::Read),
        );
        self.button(
            x + 33,
            end,
            " d Doctor · report ",
            ink(CYAN),
            JobCommand(C::Doctor),
        );
    }
}
