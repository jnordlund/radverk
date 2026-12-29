use super::*;
use crate::settings::{Command as C, Mode, Panel};
impl Modal for kind::Settings {
    type State = Box<Panel>;
    type Screen = (Mode, usize);
    const SCREEN: ScreenKey<Self> = |p, _| (p.mode, p.scope);
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Workspace(|p| p.busy(), App::poll_settings);
    const KEY: Key<Self> = |p, k, _| p.key(k);
    const PASTE: Paste<Self> = |p, s| p.paste(&s);
    const WHEEL: Wheel<Self> = |_, d, _, _| Some(Preference(C::Move(d)));
    const ACTION: Actions<Self::State> = Actions::Workspace(App::preference);
    const DRAW: Draw<Self> = |p, ui, _, r| ui.preferences(p, r);
}
impl Canvas<'_, '_> {
    fn preferences(&mut self, p: &Panel, r: Rect) {
        let w = (r.width - 4).min(96);
        let b = Rect::new((r.width - w) / 2, (r.height - 19) / 2, w, 19);
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(MINT))
                .title(" Settings "),
            b,
        );
        let (x, y, width) = (b.x + 2, b.y + 1, w - 4);
        self.put(
            x,
            y,
            width,
            &clip(
                &format!(
                    "{} · Session overrides Profile overrides Global",
                    display_text(&p.name)
                ),
                width,
            ),
            ink(MINT),
        );
        if p.busy() {
            self.put(x, y + 3, width, "Updating settings…", ink(GOLD));
            return;
        }
        if p.mode == Mode::Bind {
            self.put(
                x,
                y + 2,
                width,
                "F1 Ctrl+B/O/E swap first four · Alt+A–L add · Backspace clears extras",
                ink(CYAN),
            );
            for (i, name) in crate::settings::NAMES.iter().enumerate() {
                self.item(
                    b,
                    y + 4 + i as u16,
                    &clip(&format!("{name:<16} {}", p.names_for(i)), width),
                    if i == p.command { selected() } else { ink(FG) },
                    Preference(C::Choose(i)),
                );
            }
            self.put(x, y + 14, width, &p.text, ink(GOLD));
            self.button(x, y + 16, " Esc Back ", ink(CYAN), Preference(C::Close));
            self.button(
                x + 20,
                y + 16,
                " Enter Confirm ",
                selected(),
                Preference(C::Accept),
            );
            return;
        }
        if p.mode != Mode::List {
            self.put(
                x,
                y + 3,
                width,
                match p.mode {
                    Mode::Test => "Press a key to inspect it without activation · Esc Back",
                    Mode::Import => "Import JSON into selected layer · review before saving",
                    Mode::Export => "Export selected layer · new JSON file",
                    _ => "Search settings · clear to show all",
                },
                ink(CYAN),
            );
            self.put(
                x,
                y + 5,
                width,
                &clip(&format!("{}▏", p.text), width),
                selected(),
            );
            self.button(x, y + 16, " Esc Cancel ", ink(CYAN), Preference(C::Close));
            if p.mode == Mode::Test {
                return;
            }
            self.button(
                x + 20,
                y + 16,
                " Enter Continue ",
                selected(),
                Preference(C::Accept),
            );
            return;
        }
        self.button(
            x,
            y + 2,
            &format!(" Tab {} ", ["Global", "Profile", "Session"][p.scope]),
            selected(),
            Preference(C::Scope),
        );
        self.button(
            x + 18,
            y + 2,
            &clip(&format!(" / Search  {}", p.search), width - 18),
            ink(CYAN),
            Preference(C::Input(Mode::Search)),
        );
        self.put(
            x,
            y + 4,
            width,
            "Setting                      Layer     Effective · source",
            ink(DIM),
        );
        let items = p.visible();
        if items.is_empty() {
            self.put(x, y + 5, width, "No matches", ink(GOLD))
        }
        for (row, i) in items.into_iter().enumerate() {
            self.item(
                b,
                y + 5 + row as u16,
                &p.value(i),
                if i == p.item { selected() } else { ink(FG) },
                Preference(C::Select(i)),
            );
        }
        self.put(x, y + 13, width, &p.message, ink(GOLD));
        if p.visible().contains(&crate::settings::Item::Bindings) {
            self.button(
                x + 43,
                y + 16,
                " k Edit keys ",
                ink(CYAN),
                Preference(C::Input(Mode::Bind)),
            );
        }
        for (offset, label, cmd) in [
            (0, " Enter Change ", C::Next),
            (16, " r Reset ", C::Reset),
            (28, " i Import ", C::Input(Mode::Import)),
            (40, " x Export ", C::Input(Mode::Export)),
            (52, " t Test key ", C::Input(Mode::Test)),
        ] {
            self.button(x + offset, y + 14, label, ink(CYAN), Preference(cmd))
        }
        self.button(x, y + 16, " Esc Discard ", ink(CYAN), Preference(C::Close));
        self.button(
            x + 22,
            y + 16,
            " Ctrl+S Apply ",
            selected(),
            Preference(C::Save),
        );
    }
}
