use super::*;
use crate::library::{
    Command as C, Panel,
    Section::{self, *},
};

impl Canvas<'_, '_> {
    pub(super) fn library(&mut self, app: &App, panel: &Panel, r: Rect) {
        let w = if r.width <= 84 {
            r.width
        } else {
            (r.width - 4).min(94)
        };
        let h = 22;
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(MINT))
                .title(" SQL library "),
            b,
        );
        let x = b.x + 3;
        let y = b.y + 1;
        let width = w - 6;
        let mut left = x;
        for section in Section::ALL {
            let label = format!(" {} ", section.label());
            let style = if panel.section == section {
                selected()
            } else {
                ink(CYAN)
            };
            if panel.name.is_some() {
                self.put(left, y, label.width() as u16, &label, style.fg(DIM));
            } else {
                self.button(left, y, &label, style, LibraryCommand(C::Section(section)));
            }
            left += label.width() as u16 + 2;
        }
        if panel.name.is_none() {
            self.put(b.right() - 18, y, 16, "Tab / Shift+Tab", ink(DIM));
        }
        let t = app.tab();
        let target = if panel.section == Snippets {
            t.target
        } else {
            app.target
        };
        let (destination, color) = match app.sources.get(target) {
            Some(s) => {
                let p = &s.profile;
                let database = if panel.section == Snippets {
                    t.query.database.as_ref().unwrap_or(&p.database)
                } else {
                    &p.database
                };
                (
                    format!("{} · {} / {}", p.environment, p.name, database),
                    env_color(&p.environment),
                )
            }
            None => ("Demo".into(), MINT),
        };
        let context = match panel.section {
            Favorites => format!("Objects   {destination}"),
            Queries => format!("Open on   {destination}"),
            Snippets => format!("Insert in   {destination} · {}", t.name),
        };
        self.put(x, y + 2, width, &clip(&context, width), ink(color).bold());
        let (description, new, primary) = match panel.section {
            Favorites => (
                match &panel.candidate {
                    Some(f) => format!("Selected in Objects   {}", f.label()),
                    None if !app.live() => "Connect to a database to save favorite objects.".into(),
                    None => "Select a table, view, procedure or function in Objects.".into(),
                },
                " Ctrl+N Add favorite ",
                " Enter Show in Objects ",
            ),
            Queries => (
                format!("Save a copy of the entire editor · {}", t.name),
                " Ctrl+N Save query ",
                " Enter Open query ",
            ),
            Snippets => (
                format!(
                    "Save {} · Insert replaces any selection",
                    if t.editor.has_selection() {
                        "selected SQL"
                    } else {
                        "entire editor"
                    }
                ),
                " Ctrl+N Save snippet ",
                " Enter Insert ",
            ),
        };
        self.put(x, y + 3, width, &clip(&description, width), ink(DIM));
        let naming = panel.name.is_some();
        let (prefix, field) = match &panel.name {
            Some(name) => ("Name     ", name),
            None => ("Search   ", &panel.search),
        };
        let text = format!("{prefix}{}▏", input_tail(field, (width - 26) as usize));
        self.put(x, y + 5, width - 15, &text, ink(FG).bold());
        self.button(
            b.right() - 17,
            y + 5,
            " Ctrl+U Clear ",
            ink(CYAN),
            LibraryCommand(C::Clear),
        );
        if naming {
            let dir = if panel.section == Queries {
                "queries"
            } else {
                "snippets"
            };
            self.put(
                x,
                y + 7,
                width,
                &format!("A new .sql file will be created in library/{dir}/."),
                ink(FG),
            );
            self.put(
                x,
                y + 8,
                width,
                "Existing files and the current tab stay unchanged.",
                ink(DIM),
            );
        } else {
            let entries = panel.matches();
            let first = panel.selected.saturating_sub(7);
            for (i, entry) in entries.iter().enumerate().skip(first).take(8) {
                let active = i == panel.selected;
                let label = format!("{} {}", if active { "›" } else { " " }, entry.label);
                self.item(
                    b,
                    y + 7 + (i - first) as u16,
                    &label,
                    if active { selected() } else { ink(FG) },
                    LibraryCommand(C::Pick(i)),
                );
            }
            if entries.is_empty() && !panel.busy() {
                self.put(
                    x,
                    y + 7,
                    width,
                    if panel.search.is_empty() {
                        "No entries yet"
                    } else {
                        "No matching entries"
                    },
                    ink(DIM),
                );
            } else if !entries.is_empty() {
                self.put(
                    x,
                    y + 15,
                    width,
                    &format!("{} / {}   ↑ ↓ Select", panel.selected + 1, entries.len()),
                    ink(DIM),
                );
            }
            if panel.section != Favorites || panel.candidate.is_some() {
                self.button(x + 18, y + 18, new, ink(CYAN), LibraryCommand(C::Save));
            }
            match panel.section {
                Favorites if !entries.is_empty() => self.button(
                    x + 23,
                    y + 15,
                    " Ctrl+R Remove favorite ",
                    ink(CYAN),
                    LibraryCommand(C::Remove),
                ),
                Snippets if !entries.is_empty() => {
                    self.button(
                        x + 23,
                        y + 15,
                        " Ctrl+O Edit snippet file ",
                        ink(CYAN),
                        LibraryCommand(C::Edit),
                    );
                    if let Some(source) = app.sources.get(app.target) {
                        let p = &source.profile;
                        let label = format!("{} / {}", p.environment, p.database);
                        self.put(
                            x + 49,
                            y + 15,
                            width - 49,
                            &clip(&label, width - 49),
                            ink(env_color(&p.environment)),
                        );
                    }
                }
                _ => {}
            }
        }
        let status = if panel.busy() {
            "Working…"
        } else {
            panel.message
        };
        self.put(x, y + 16, width, &clip(status, width), ink(GOLD));
        self.button(
            x,
            y + 18,
            if naming {
                " Esc Cancel "
            } else {
                " Esc Close "
            },
            ink(CYAN),
            Dismiss,
        );
        let action = if naming { " Enter Save copy " } else { primary };
        self.button(
            b.right() - 3 - action.width() as u16,
            y + 18,
            action,
            selected(),
            Confirm,
        );
    }
}
