use super::*;
use crate::help::{Category, Command::*, Panel};

impl Modal for kind::Help {
    type State = crate::help::Panel;
    type Screen = (Category, bool, bool);
    const SCREEN: ScreenKey<Self> = |p, _| (p.category, p.query.is_some(), p.example);
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Idle;
    const KEY: Key<Self> = |p, k, _| p.key(k);
    const PASTE: Paste<Self> = |p, text| p.paste(&text);
    const WHEEL: Wheel<Self> = |panel, delta, hit, _| {
        let category = matches!(hit, Some(Shortcuts(Choose(_)))) && panel.query.is_none();
        Some(Shortcuts(if category {
            crate::help::Command::Move(delta)
        } else {
            Scroll(2 * delta)
        }))
    };
    const ACTION: Actions<Self::State> = Actions::Local(|panel, action| match action {
        Shortcuts(cmd) => {
            panel.apply(cmd);
            ModalOutcome::Keep
        }
        Open | OpenXel | Docker | Project | Save | SaveAs | Quit | History | Export | Library
        | Profiles | Connect | Agents => ModalOutcome::Handoff(action),
        _ => ModalOutcome::prompt(action),
    });
    const DRAW: Draw<Self> = |p, ui, _, r| ui.help(p, r);
}

impl Canvas<'_, '_> {
    pub(super) fn help(&mut self, panel: &mut Panel, r: Rect) {
        // Avoid exposing narrow strips of the underlying panels on small screens.
        let w = if r.width <= 98 {
            r.width
        } else {
            (r.width - 4).min(98)
        };
        let h = if r.height <= 26 {
            r.height
        } else {
            (r.height - 2).min(31)
        };
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        let x = b.x + 2;
        let right = b.right() - 2;
        let search = b.y + 2;
        let header = search + 2;
        let first = header + 2;
        let footer = b.bottom() - 2;
        let split = x + if w >= 88 { 19 } else { 15 };
        let keys = split + 2;
        let text = keys + if w >= 88 { 18 } else { 15 };
        let searching = panel.query.is_some();
        let sidebar = !searching && !panel.list_focus;
        let note = match (panel.live, panel.category, searching) {
            (true, Category::Editor, false) => Some([
                "F5 can write data. PROD requires confirmation.",
                "Results from your SQL are read-only.",
            ]),
            (true, Category::Rows, false) => Some([
                "Only editable table previews allow changes.",
                "Review and confirm each write.",
            ]),
            _ => None,
        };
        let end = footer
            - if note.is_some() || panel.example {
                5
            } else {
                2
            };
        panel.page = (end - first) as usize;
        let entries = panel.entries();
        panel.top = panel.top.min(entries.len().saturating_sub(panel.page));
        self.dialog_frame(b, " Keyboard shortcuts ");

        let mode = if panel.live {
            " Help · SQL Server "
        } else {
            " Help · Demo "
        };
        self.put(right - mode.width() as u16, b.y, w, mode, ink(MINT));
        let col = (right - x) / 3;
        for (i, e) in panel.tips.iter().enumerate() {
            let text = format!("{} {}", e.key, e.label);
            self.put(
                x + col * i as u16,
                b.y + 1,
                col - 1,
                &clip(&text, col - 1),
                ink(if e.consequence(panel.live).1 {
                    CAUTION
                } else {
                    SHORTCUT
                }),
            );
        }
        if !searching {
            self.button(
                x,
                search + 1,
                if panel.example {
                    " Enter Hide example "
                } else {
                    " Enter Example "
                },
                ink(SHORTCUT),
                Shortcuts(Example),
            );
        }
        let field = Rect::new(x, search, right - x, 1);
        let style = ink(FG).bg(ROW);
        self.f.buffer_mut().set_style(field, style);
        self.put(x + 1, search, 2, "/", style.fg(CYAN).bold());
        if let Some(q) = &panel.query {
            let tail = input_tail(q, (field.width - 6) as usize);
            self.put(x + 4, search, field.width - 4, &format!("{tail}▏"), style);
        } else {
            self.put(
                x + 4,
                search,
                field.width - 4,
                "Search all shortcuts…",
                style.fg(DIM),
            );
        }
        self.hits.push((field, Shortcuts(Search)));

        self.put(
            x,
            header,
            split - x,
            "Category",
            ink(if sidebar { MINT } else { DIM }).bold(),
        );
        let title = if searching {
            "Matches"
        } else {
            panel.category.label()
        };
        self.put(
            keys,
            header,
            20,
            title,
            ink(if sidebar { FG } else { MINT }).bold(),
        );
        let range = if entries.len() > panel.page {
            format!(
                "{}–{} of {}",
                panel.top + 1,
                panel.top + panel.page,
                entries.len()
            )
        } else {
            format!("{}", entries.len())
        };
        self.put(right - range.width() as u16, header, 16, &range, ink(DIM));
        self.put(
            x,
            header + 1,
            field.width,
            &"─".repeat(field.width as usize),
            ink(LINE),
        );
        for row in first..end {
            self.put(split, row, 1, "│", ink(LINE));
        }
        if !searching {
            for (index, category) in panel.categories().enumerate() {
                let row = first + index as u16;
                let active = category == panel.category;
                let style = if active { selected() } else { ink(FG) };
                let area = Rect::new(x, row, split - x - 1, 1);
                self.f.buffer_mut().set_style(area, style);
                if active {
                    self.put(x, row, 1, "›", style);
                }
                let label = if category == Category::Troubleshooting && area.width < 17 {
                    "Troubleshoot"
                } else {
                    category.label()
                };
                self.put(x + 2, row, area.width - 2, label, style);
                self.hits.push((area, Shortcuts(Choose(category))));
            }
        }
        if entries.is_empty() {
            self.put(keys, first, right - keys, "No matching shortcuts", ink(FG));
            self.button(
                keys,
                first + 2,
                " Clear search ",
                ink(CYAN),
                Shortcuts(ClearSearch),
            );
        }
        for (i, entry) in entries.iter().skip(panel.top).take(panel.page).enumerate() {
            let row = first + i as u16;
            if searching {
                self.button(
                    x,
                    row,
                    &clip(entry.category.label(), split - x - 1),
                    ink(DIM),
                    Shortcuts(Choose(entry.category)),
                );
            }
            self.put(keys, row, text - keys - 1, entry.key, ink(CYAN).bold());
            self.put(text, row, right - text, entry.label, ink(FG));
            if let Some((button, action)) = entry.button {
                let label = format!(" {button} ›");
                self.button(right - label.width() as u16, row, &label, ink(MINT), action);
            }
        }
        if panel.example {
            let (example, section) = panel.guidance();
            self.put(keys, end + 1, right - keys, example, ink(CAUTION));
            self.put(
                keys,
                end + 2,
                right - keys,
                &format!("https://radverk.dev/docs/{section}/"),
                ink(SHORTCUT),
            );
        } else if let Some([one, two]) = note {
            self.put(keys, end + 1, right - keys, one, ink(GOLD));
            self.put(keys, end + 2, right - keys, two, ink(DIM));
        }
        self.put(
            x,
            footer - 1,
            field.width,
            &"─".repeat(field.width as usize),
            ink(LINE),
        );
        if searching {
            self.button(
                x,
                footer,
                " Ctrl+U  Clear ",
                ink(CYAN),
                Shortcuts(ClearSearch),
            );
            self.button(
                right - 12,
                footer,
                " Esc  Back ",
                selected(),
                Shortcuts(Back),
            );
        } else {
            self.button(x, footer, " Tab  Switch ", ink(CYAN), Shortcuts(SwitchPane));
            self.put(x + 13, footer, 3, "← →", ink(DIM));
            self.button(right - 12, footer, " Esc  Close ", selected(), Dismiss);
        }
        self.put(
            x + 18,
            footer,
            16,
            if sidebar {
                "↑ ↓  Category"
            } else {
                "↑ ↓  Scroll"
            },
            ink(DIM),
        );
        if entries.len() > panel.page {
            self.button(
                x + 34,
                footer,
                " PgUp ",
                ink(CYAN),
                Shortcuts(Scroll(-(panel.page as isize))),
            );
            self.button(
                x + 42,
                footer,
                " PgDn ",
                ink(CYAN),
                Shortcuts(Scroll(panel.page as isize)),
            );
        }
    }
}
