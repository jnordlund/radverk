use super::*;
use crate::sidebar::{Command as C, Mode, Panel};
impl Modal for kind::Sidebar {
    type State = Box<Panel>;
    type Screen = (std::mem::Discriminant<Mode>, usize);
    const SCREEN: ScreenKey<Self> = |p, _| (std::mem::discriminant(&p.mode), p.selected);
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Idle;
    const KEY: Key<Self> = |p, k, _| p.key(k);
    const PASTE: Paste<Self> = |p, text| p.paste(&text);
    const WHEEL: Wheel<Self> = |_, d, _, _| Some(Sidebar(C::Step(d)));
    const ACTION: Actions<Self::State> = Actions::Workspace(App::sidebar_modal);
    const DRAW: Draw<Self> = |p, ui, _, r| ui.sidebar_panel(p, r);
}

impl Canvas<'_, '_> {
    fn sidebar_panel(&mut self, p: &Panel, r: Rect) {
        let w = (r.width - 4).min(118);
        let h = (r.height - 4).min((p.lines.len().min(20) as u16 + 7).max(10));
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        let x = b.x + 2;
        let y = b.y + 2;
        self.dialog_frame(b, " Sidebar ");
        let pan = |line: &str| {
            let text = display_text(line);
            if p.offset == 0 || text.width() <= usize::from(w - 4) {
                text
            } else {
                format!(
                    "…{}",
                    text.graphemes(true).skip(p.offset).collect::<String>()
                )
            }
        };
        self.put(
            x,
            y - 1,
            w - 4,
            &clip(&pan(&p.title), w - 4),
            ink(MINT).bold(),
        );
        let height = (h - 6) as usize;
        let start = (p.selected + 1).saturating_sub(height);
        for (i, s) in p.lines.iter().enumerate().skip(start).take(height) {
            let style = if i == p.selected { selected() } else { ink(FG) };
            self.item(
                b,
                y + (i - start) as u16,
                &if i == p.selected {
                    pan(s)
                } else {
                    display_text(s)
                },
                style,
                Sidebar(C::Pick(i)),
            );
        }
        let bottom = b.bottom() - 2;
        let label = match p.mode {
            Mode::Rename => {
                self.put(
                    x,
                    y + 2,
                    w - 4,
                    &format!("Name  {}▏", input_tail(&p.input, (w - 12) as usize)),
                    ink(GOLD),
                );
                " Enter Rename "
            }
            Mode::Columns(_) => {
                if !p.lines.is_empty() {
                    self.button(
                        x + 16,
                        bottom,
                        " i Insert ",
                        ink(CYAN),
                        Sidebar(C::InsertColumn),
                    );
                    self.button(
                        x + 28,
                        bottom,
                        " y Copy name ",
                        ink(CYAN),
                        Sidebar(C::CopyColumn),
                    );
                } else {
                    self.put(x, y, w - 4, "No visible columns or parameters", ink(DIM));
                }
                " Enter Done "
            }
            Mode::Join(_) => " Enter Create JOIN draft ",
            Mode::Reveal => " Enter Reveal ",
            Mode::Targets => " Enter Review ",
            Mode::Change(_) => " Enter Open copy ",
            Mode::Close => " Enter Close listed tabs ",
            Mode::Compare => " Enter Compare ",
            Mode::Read => " Enter Done ",
        };
        if p.title.width() > usize::from(w - 4)
            || p.lines
                .get(p.selected)
                .is_some_and(|s| s.width() > usize::from(w - 4))
        {
            self.button(
                b.right() - 20,
                bottom - 1,
                " ← ",
                ink(CYAN),
                Sidebar(C::Pan(-16)),
            );
            self.put(b.right() - 17, bottom - 1, 8, " Scroll ", ink(DIM));
            self.button(
                b.right() - 9,
                bottom - 1,
                " → ",
                ink(CYAN),
                Sidebar(C::Pan(16)),
            );
        }
        if p.lines.len() > height {
            self.put(
                x,
                bottom - 1,
                w - 24,
                &format!("↑ ↓ Select · {} / {}", p.selected + 1, p.lines.len()),
                ink(DIM),
            );
        }
        self.button(
            x,
            bottom,
            label,
            ink(if matches!(p.mode, Mode::Close) {
                GOLD
            } else {
                MINT
            })
            .bold(),
            Confirm,
        );
        self.button(b.right() - 14, bottom, " Esc Close ", ink(CYAN), Dismiss);
    }
}
