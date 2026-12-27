use super::*;
use crossterm::event::{KeyCode::*, KeyModifiers};
impl Modal for kind::About {
    type State = Box<crate::about::Panel>;
    type Screen = bool;
    const SCREEN: ScreenKey<Self> = |p, _| p.job.is_some();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Local(|p| p.job.is_some(), |p| p.tick());
    const KEY: Key<Self> = |p, k, _| match k.code {
        Esc => Some(Dismiss),
        Char('c')
            if k.modifiers == KeyModifiers::NONE
                && k.kind == crossterm::event::KeyEventKind::Press =>
        {
            Some(CheckVersion)
        }
        _ => input::scroll_delta(k.code, p.page).map(ReleaseScroll),
    };
    const WHEEL: Wheel<Self> = |_, d, _, _| Some(ReleaseScroll(2 * d));
    const PASTE: Paste<Self> = |_, _| {};
    const ACTION: Actions<Self::State> = Actions::Local(|p, a| {
        match a {
            Dismiss => return ModalOutcome::Close,
            CheckVersion => p.request(),
            ReleaseScroll(d) => p.top = p.top.saturating_add_signed(d),
            _ => {}
        }
        ModalOutcome::Keep
    });
    const DRAW: Draw<Self> = |p, ui, _, r| {
        let w = (r.width - 4).min(88);
        let h = (r.height - 2).min(42);
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        let (x, y, end, width) = (b.x + 2, b.y + 1, b.bottom() - 2, w - 4);
        ui.f.render_widget(Clear, b);
        ui.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(MINT))
                .title(" About and updates "),
            b,
        );
        ui.put(x, y, width, &p.title, ink(MINT).bold());
        ui.f.render_widget(
            Paragraph::new(p.message.as_str())
                .wrap(Wrap { trim: false })
                .style(ink(GOLD)),
            Rect::new(x, y + 2, width, 3),
        );
        ui.put(
            x,
            y + 5,
            width,
            "Offline release notes · ↑ ↓ PgUp PgDn",
            ink(CYAN),
        );
        p.page = (end - y - 9) as usize;
        p.top = p.top.min(p.history.lines.saturating_sub(p.page));
        for (i, (_, line)) in p.history.page(p.top, p.page).enumerate() {
            ui.put(
                x,
                y + 6 + i as u16,
                width,
                line,
                if line.starts_with('#') {
                    ink(MINT)
                } else {
                    ink(FG)
                },
            )
        }
        ui.put(
            x,
            end - 1,
            width,
            "Check contacts GitHub · no automatic checks or installation",
            ink(DIM),
        );
        ui.button(x, end, " Esc Close ", ink(CYAN), Dismiss);
        if p.job.is_none() {
            ui.button(
                x + 16,
                end,
                " c Check stable version ",
                selected(),
                CheckVersion,
            )
        }
    };
}
