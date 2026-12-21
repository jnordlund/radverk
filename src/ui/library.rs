use super::*;
use crate::library::{
    Command as C, Panel,
    Section::{self, *},
};

impl Modal for kind::Library {
    type State = Box<crate::library::Panel>;
    type Screen = (Section, bool, bool);
    const SCREEN: ScreenKey<Self> = |p, _| (p.section, p.name.is_some(), p.slot.is_some());
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Workspace(|p| p.busy(), App::poll_library);
    const KEY: Key<Self> = |p, k, _| p.key(k);
    const PASTE: Paste<Self> = |p, text| p.paste(&text);
    const WHEEL: Wheel<Self> = |_, d, _, _| Some(LibraryCommand(C::Move(d)));
    const ACTION: Actions<Self::State> = Actions::Workspace(App::library_action);
    const DRAW: Draw<Self> = |p, ui, app, r| ui.library(app, p, r);
}

impl Modal for kind::QuickMenu {
    type State = crate::library::quick::Menu;
    type Screen = ();
    const SCREEN: ScreenKey<Self> = |_, _| ();
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Idle;
    const KEY: Key<Self> = |p, k, _| p.key(k);
    const PASTE: Paste<Self> = |_, _| {};
    const WHEEL: Wheel<Self> = |p, d, _, _| {
        p.step(d);
        None
    };
    const ACTION: Actions<Self::State> = Actions::Workspace(App::quick_menu_action);
    const DRAW: Draw<Self> = |p, ui, app, r| ui.quick_menu(app, p, r);
}

impl Canvas<'_, '_> {
    pub(super) fn library(&mut self, app: &App, panel: &Panel, r: Rect) {
        let w = if r.width <= 84 {
            r.width
        } else {
            (r.width - 4).min(94)
        };
        let h = 22;
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        if let Some(slot) = panel.slot {
            return self.quick_shortcuts(app, panel, b, slot);
        }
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
            self.put(b.right() - 24, y, 22, "Tab / Shift+Tab / ← →", ink(DIM));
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
                    env_color(p.environment),
                )
            }
            None => ("Demo".into(), MINT),
        };
        let context = match panel.section {
            Favorites => format!("Objects   {destination}"),
            Queries => format!("Open on   {destination}"),
            Snippets => format!("Insert in   {destination} · {}", app.tab_label(app.current)),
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
                format!(
                    "Save a copy of the entire editor · {}",
                    app.tab_label(app.current)
                ),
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
                let binding = app
                    .quick
                    .as_ref()
                    .ok()
                    .filter(|_| panel.section == Queries)
                    .and_then(|bindings| bindings.assigned(&entry.label));
                let room = if binding.is_some() { width - 10 } else { width };
                let label = format!(
                    "{} {}",
                    if active { "›" } else { " " },
                    clip(&entry.label, room)
                );
                self.item(
                    b,
                    y + 7 + (i - first) as u16,
                    &label,
                    if active { selected() } else { ink(FG) },
                    LibraryCommand(C::Pick(i)),
                );
                if let Some(slot) = binding {
                    self.put(
                        b.right() - 12,
                        y + 7 + (i - first) as u16,
                        8,
                        crate::library::quick::KEYS[slot],
                        if active { selected() } else { ink(CYAN).bold() },
                    );
                }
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
                Queries => self.button(
                    x + 23,
                    y + 15,
                    " Ctrl+K Quick Queries ",
                    ink(CYAN),
                    LibraryCommand(C::Shortcuts),
                ),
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
                            ink(env_color(p.environment)),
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

impl Canvas<'_, '_> {
    fn quick_shortcuts(&mut self, app: &App, panel: &Panel, b: Rect, slot: usize) {
        use crate::library::quick::KEYS;
        let Ok(bindings) = &app.quick else { return };
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(MINT))
                .title(" Quick Queries "),
            b,
        );
        let x = b.x + 3;
        let y = b.y + 1;
        let width = b.width - 6;
        let name = panel.query_name();
        let query = name.unwrap_or("No saved query selected");
        self.put(x, y, 12, "Query", ink(DIM));
        self.put(
            x + 12,
            y,
            width - 12,
            &clip(query, width - 12),
            ink(FG).bold(),
        );
        self.put(x, y + 1, 12, "Run on", ink(DIM));
        if let Some(s) = app
            .sources
            .get(app.target)
            .filter(|s| !s.retired && app.databases.is_none())
        {
            let p = &s.profile;
            let target = format!("{} · {} / {}", p.environment, p.name, p.database);
            self.put(
                x + 12,
                y + 1,
                width - 12,
                &clip(&display_text(&target), width - 12),
                ink(env_color(p.environment)).bold(),
            );
        } else {
            self.put(
                x + 12,
                y + 1,
                width - 12,
                "Select a live database in Objects before running.",
                ink(GOLD),
            );
        }
        self.put(
            x,
            y + 3,
            width,
            "Choose 1–9 or ↑ ↓. Run with Space, then the number.",
            ink(DIM),
        );
        self.put(x + 2, y + 5, 10, "Shortcut", ink(CYAN).bold());
        self.put(x + 12, y + 5, width - 28, "Saved query", ink(CYAN).bold());
        self.put(b.right() - 18, y + 5, 14, "Status", ink(CYAN).bold());
        for (i, key) in KEYS.into_iter().enumerate() {
            let line = y + 6 + i as u16;
            let active = i == slot;
            let file = bindings.file(i);
            let (status, color) = match file {
                None => ("Available", DIM),
                Some(f) if panel.missing(f) => ("Missing file", RED),
                Some(f) if name == Some(f) => ("Current", MINT),
                Some(_) => ("Assigned", FG),
            };
            let style = if active { selected() } else { ink(FG) };
            self.item(
                b,
                line,
                if active { " ›" } else { "" },
                style,
                LibraryCommand(C::Slot(i)),
            );
            self.put(x + 2, line, 9, key, if active { style } else { ink(CYAN) });
            self.put(
                x + 12,
                line,
                width - 29,
                &clip(file.unwrap_or("—"), width - 29),
                if file.is_some() || active {
                    style
                } else {
                    ink(DIM)
                },
            );
            self.put(
                b.right() - 18,
                line,
                14,
                status,
                if active { style } else { ink(color) },
            );
        }
        let occupied = bindings.file(slot).is_some();
        let can_save = !panel.rejected_key && name.is_some() && !panel.conflict(bindings, slot);
        let (msg, color) = if panel.busy() {
            ("Saving…".into(), GOLD)
        } else if !panel.message.is_empty() {
            (panel.message.to_owned(), GOLD)
        } else if can_save {
            (format!("{}  →  {}", KEYS[slot], query), MINT)
        } else {
            (
                "Remove a shortcut without deleting its SQL file.".into(),
                DIM,
            )
        };
        self.put(x, y + 16, width, &clip(&msg, width), ink(color));
        self.button(x, y + 18, " Esc Back ", ink(CYAN), Dismiss);
        if occupied && !panel.rejected_key {
            self.button(
                x + 16,
                y + 18,
                " Ctrl+R Remove ",
                ink(CYAN),
                LibraryCommand(C::Remove),
            );
        }
        if can_save {
            self.button(b.right() - 20, y + 18, " Enter Save ", selected(), Confirm);
        }
    }
}

impl Canvas<'_, '_> {
    pub(super) fn quick_menu(&mut self, app: &App, menu: &crate::library::quick::Menu, r: Rect) {
        let w = (r.width - 8).min(74);
        let h = menu.slots.len().max(1) as u16 + 7;
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(MINT))
                .title(" Quick Queries "),
            b,
        );
        let x = b.x + 3;
        let y = b.y + 1;
        let width = w - 6;
        let target = app
            .sources
            .get(app.target)
            .filter(|s| !s.retired && app.databases.is_none());
        if let Some(source) = target {
            let p = &source.profile;
            let label = format!("Run on   {} · {} / {}", p.environment, p.name, p.database);
            self.put(
                x,
                y,
                width,
                &clip(&display_text(&label), width),
                ink(env_color(p.environment)).bold(),
            );
        } else {
            self.put(
                x,
                y,
                width,
                "Select a live database in Objects before running.",
                ink(GOLD),
            );
        }
        if menu.slots.is_empty() {
            self.put(
                x,
                y + 2,
                width,
                "No shortcuts yet. Choose a query in F3 and press Ctrl+K.",
                ink(DIM),
            );
        }
        for (row, &slot) in menu.slots.iter().enumerate() {
            let active = row == menu.selected;
            let file = app
                .quick
                .as_ref()
                .ok()
                .and_then(|q| q.file(slot))
                .unwrap_or_default();
            let label = format!(" {}  {}   {file}", if active { "›" } else { " " }, slot + 1);
            self.item(
                b,
                y + 2 + row as u16,
                &label,
                if active { selected() } else { ink(FG) },
                QuickQuery(slot),
            );
        }
        let bottom = b.bottom() - 2;
        self.button(x, bottom, " Esc Cancel ", ink(CYAN), Dismiss);
        self.button(x + 15, bottom, " F3 Library ", ink(CYAN), Library);
        if let Some(&slot) = menu.slots.get(menu.selected)
            && target.is_some()
        {
            self.put(x + 30, bottom, 20, "↑ ↓ Move   1–9 Run", ink(DIM));
            self.button(
                b.right() - 15,
                bottom,
                " Enter Run ",
                selected(),
                QuickQuery(slot),
            );
        }
    }
}
