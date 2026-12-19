use super::*;

impl Modal for kind::Metadata {
    type State = Box<crate::metadata::Panel>;
    type Screen = ();
    const SCREEN: ScreenKey<Self> = |_, _| ();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Local(|p| p.job.is_some(), |p| p.tick());
    const KEY: Key<Self> = |p, k, scroll| p.key(k, scroll);
    const PASTE: Paste<Self> = |p, text| p.paste(&text);
    const WHEEL: Wheel<Self> = |_, d, _, _| Some(ScrollMetadata(2 * d));
    const ACTION: Actions<Self::State> = Actions::Local(|p, action| {
        match action {
            Action::Clear => {
                p.filter.clear();
                p.top = 0;
            }
            ScrollMetadata(d) => p.top = p.top.saturating_add_signed(d),
            _ => return ModalOutcome::prompt(action),
        }
        ModalOutcome::Keep
    });
    const DRAW: Draw<Self> = |p, ui, _, r| ui.metadata(p, r);
}

impl Canvas<'_, '_> {
    pub(super) fn metadata(&mut self, panel: &mut crate::metadata::Panel, r: Rect) {
        use crate::metadata::WIDTH;
        let title = match panel.section {
            Section::Keys => " Table keys ",
            Section::Indexes => " Indexes ",
            Section::Triggers => " Triggers ",
        };
        let status = panel.status();
        let count = panel.matches().count();
        let total = panel.target.lines
            + 1
            + if status.is_some() {
                1
            } else {
                panel
                    .matches()
                    .map(|d| d.lines + 1)
                    .sum::<usize>()
                    .saturating_sub(1)
            };
        let w = WIDTH + 6;
        let h = (total + 7).min(usize::from(r.height - 2)) as u16;
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(CYAN))
                .title(title),
            b,
        );
        let x = b.x + 3;
        let filter = if panel.filter.is_empty() {
            "Filter  Type to filter…".into()
        } else {
            format!("Filter  {}▏", panel.filter)
        };
        self.put(x, b.y + 1, 50, &clip(&filter, 50), ink(CYAN));
        if status.is_none() {
            self.put(
                x + 51,
                b.y + 1,
                17,
                &format!("{count} / {}", panel.entries.len()),
                ink(DIM),
            );
        }
        panel.page = (h - 7) as usize;
        panel.top = panel.top.min(total.saturating_sub(panel.page));
        let y = b.y + 3;
        let mut line = 0;
        for doc in std::iter::once(&panel.target).chain(panel.matches()) {
            if line >= panel.top + panel.page {
                break;
            }
            if line + doc.lines > panel.top {
                let skip = panel.top.saturating_sub(line);
                let row = line.saturating_sub(panel.top);
                for (n, (_, text)) in doc.page(skip, panel.page - row).enumerate() {
                    let style = if line == 0 {
                        ink(GOLD)
                    } else if n + skip == 0 {
                        ink(CYAN).bold()
                    } else {
                        ink(FG)
                    };
                    self.put(x, y + (row + n) as u16, WIDTH, text, style);
                }
            }
            line += doc.lines + 1;
        }
        if let Some(message) = status
            && total - 1 < panel.top + panel.page
        {
            self.put(
                x,
                y + (total - 1 - panel.top) as u16,
                WIDTH,
                message,
                ink(DIM),
            );
        }
        let bottom = b.bottom() - 2;
        if total > panel.page {
            self.button(
                x,
                bottom,
                " PgUp ",
                ink(CYAN),
                ScrollMetadata(-(panel.page as isize)),
            );
            self.button(
                x + 7,
                bottom,
                " PgDn ",
                ink(CYAN),
                ScrollMetadata(panel.page as isize),
            );
            self.put(
                x + 15,
                bottom,
                22,
                &format!("{}–{} / {total}", panel.top + 1, panel.top + panel.page),
                ink(DIM),
            );
        }
        if !panel.filter.is_empty() {
            self.button(x + 38, bottom, " Ctrl+U Clear ", ink(CYAN), Action::Clear);
        }
        self.button(x + 54, bottom, " Enter  Close ", selected(), Dismiss);
    }
}
