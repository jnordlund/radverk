use super::*;
use crate::library::{
    Command as C, Panel,
    Section::{self, *},
};

impl Modal for kind::Library {
    type State = Box<crate::library::Panel>;
    type Screen = (Section, bool, bool, Option<usize>, bool, usize, bool);
    const SCREEN: ScreenKey<Self> = |p, _| {
        (
            p.section,
            p.name.is_some(),
            p.slot.is_some(),
            p.menu,
            p.edit.is_some(),
            p.selected,
            p.preview,
        )
    };
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Workspace(|p| p.busy(), App::poll_library);
    const KEY: Key<Self> = |p, k, _| p.key(k);
    const PASTE: Paste<Self> = |p, text| p.paste(&text);
    const WHEEL: Wheel<Self> = |_, d, _, _| Some(LibraryCommand(C::Move(d)));
    const ACTION: Actions<Self::State> = Actions::Workspace(App::library_action);
    const DRAW: Draw<Self> = |p, ui, app, r| ui.library(app, p, r);
}

impl Modal for kind::QuickMenu {
    type State = Box<crate::library::quick::Menu>;
    type Screen = (usize, bool, usize, usize);
    const SCREEN: ScreenKey<Self> = |p, _| (p.selected, p.searching, p.slots.len(), p.sort);
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Local(|m| m.job.is_some(), |m| m.tick());
    const KEY: Key<Self> = |p, k, _| p.key(k);
    const PASTE: Paste<Self> = |p, s| p.paste(&s);
    const WHEEL: Wheel<Self> = |p, d, _, _| {
        p.step(d);
        None
    };
    const ACTION: Actions<Self::State> = Actions::Workspace(App::quick_menu_action);
    const DRAW: Draw<Self> = |p, ui, app, r| ui.quick_menu(app, p, r);
}

impl Canvas<'_, '_> {
    pub(super) fn library(&mut self, app: &App, panel: &mut Panel, r: Rect) {
        if let Some(i) = panel.menu {
            return self.library_menu(app, panel, r, i);
        }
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
                    format!(
                        "{} · {} / {} · {}",
                        p.environment,
                        p.name,
                        database,
                        p.endpoint()
                    ),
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
                if panel.history_sql.is_some() {
                    "Save a copy of the selected history run".into()
                } else {
                    format!(
                        "Save a copy of {} · {}",
                        if t.editor.has_selection() {
                            "selected SQL"
                        } else {
                            "the entire editor"
                        },
                        app.tab_label(app.current)
                    )
                },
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
            let preview = panel.section != Favorites && panel.preview;
            let col = if preview { w / 2 } else { w };
            let first = panel.selected.saturating_sub(7);
            for (i, entry) in entries.iter().enumerate().skip(first).take(8) {
                let active = i == panel.selected;
                let binding = app
                    .quick
                    .as_ref()
                    .ok()
                    .filter(|_| panel.section == Queries)
                    .and_then(|bindings| bindings.assigned(&entry.label));
                let room = col - if binding.is_some() { 16 } else { 6 };
                let label = format!(
                    "{} {}",
                    if active { "›" } else { " " },
                    clip(
                        &format!(
                            "{}{}",
                            entry.label,
                            if entry.details.star { " ★" } else { "" }
                        ),
                        room
                    )
                );
                self.item(
                    Rect { width: col, ..b },
                    y + 7 + (i - first) as u16,
                    &label,
                    if active { selected() } else { ink(FG) },
                    LibraryCommand(C::Pick(i)),
                );
                if let Some(slot) = binding {
                    self.put(
                        b.x + col - 12,
                        y + 7 + (i - first) as u16,
                        8,
                        crate::library::quick::KEYS[slot],
                        if active { selected() } else { ink(CYAN).bold() },
                    );
                }
            }
            if panel.section != Favorites {
                self.button(
                    x,
                    y + 4,
                    if panel.preview {
                        " F2 Hide preview "
                    } else {
                        " F2 Preview "
                    },
                    ink(CYAN),
                    LibraryCommand(C::Preview),
                );
                self.button(
                    x + 18,
                    y + 4,
                    if panel.recent {
                        " F4 By name "
                    } else {
                        " F4 Recent "
                    },
                    ink(CYAN),
                    LibraryCommand(C::Recent),
                );
                self.button(
                    x + 32,
                    y + 4,
                    " M Actions ",
                    ink(CYAN),
                    LibraryCommand(C::More),
                );
                if panel.section == Queries {
                    self.button(
                        x + 45,
                        y + 4,
                        " F9 Add diagnostics ",
                        ink(CYAN),
                        LibraryCommand(C::Install),
                    )
                }
            }
            if preview && let Some(e) = entries.get(panel.selected) {
                let right = b.x + col + 1;
                let size = b.right() - right - 2;
                let label = format!("{} {}", e.details.tags, e.details.description);
                self.put(
                    right,
                    y + 7,
                    size,
                    &clip(
                        if label.trim().is_empty() {
                            "SQL preview"
                        } else {
                            &label
                        },
                        size,
                    ),
                    ink(MINT).bold(),
                );
                for (i, line) in e
                    .sql
                    .as_deref()
                    .unwrap_or("Preview unavailable")
                    .lines()
                    .take(7)
                    .enumerate()
                {
                    self.sql_preview(right, y + 8 + i as u16, size, line)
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
            let target = format!(
                "{} · {} / {} · {}",
                p.environment,
                p.name,
                p.database,
                p.endpoint()
            );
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
        self.button(
            x,
            y + 4,
            if panel.local {
                " F2 This profile "
            } else {
                " F2 Global "
            },
            ink(CYAN),
            LibraryCommand(C::Local),
        );
        self.button(
            x + 20,
            y + 4,
            if panel.always {
                " F4 Always review "
            } else {
                " F4 Standard review "
            },
            ink(CYAN),
            LibraryCommand(C::Always),
        );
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
        let h = (r.height - 2).min(32);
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
            let label = format!(
                "Run on   {} · {} / {} · {}",
                p.environment,
                p.name,
                p.database,
                p.endpoint()
            );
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
        let search = format!(
            " / Search {}{}",
            input_tail(&menu.search, 12),
            if menu.searching { "▏" } else { "" }
        );
        self.button(x, y + 1, &search, ink(CYAN), LibraryCommand(C::QuickSearch));
        self.button(
            x + 24,
            y + 1,
            [" F4 Number ", " F4 Recent ", " F4 Most used "][menu.sort],
            ink(CYAN),
            LibraryCommand(C::Recent),
        );
        self.button(
            x + 39,
            y + 1,
            " Ctrl+K Shortcuts ",
            ink(CYAN),
            LibraryCommand(C::Shortcuts),
        );
        if let Some(&slot) = menu.slots.get(menu.selected) {
            self.button(x + 57, y + 1, " O Open ", ink(CYAN), QuickOpenSlot(slot));
        }
        if menu.slots.is_empty() {
            self.put(
                x,
                y + 2,
                width,
                if menu.search.is_empty() {
                    "No shortcuts yet. Choose a query in F3 and press Ctrl+K."
                } else if menu.job.is_some() {
                    "Searching…"
                } else {
                    "No matches. Press Esc to clear the search."
                },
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
        if let Some(slot) = menu.slots.get(menu.selected)
            && let Some(p) = menu.previews.iter().find(|e| e.slot == *slot)
        {
            let mut row = y + 3 + menu.slots.len() as u16;
            if let Some(u) = app.usage.get(&p.file) {
                self.put(
                    x,
                    row,
                    width,
                    &format!(
                        "{} runs · {} ms · {} rows · {}s ago",
                        u.count,
                        u.ms,
                        u.rows,
                        u.last.map_or(0, |t| t.elapsed().as_secs())
                    ),
                    ink(DIM),
                );
                row += 1;
            }
            let warning;
            let sql = match &p.sql {
                Ok(sql) => {
                    if !p.description.is_empty() && row < bottom {
                        self.put(x, row, width, &display_text(&p.description), ink(MINT));
                        row += 1;
                    }
                    sql
                }
                Err(e) => {
                    warning = format!("⚠ {e}");
                    &warning
                }
            };
            for line in sql.lines().take((bottom - row) as usize) {
                self.sql_preview(x, row, width, line);
                row += 1;
            }
        }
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

impl Canvas<'_, '_> {
    pub(super) fn sql_preview(&mut self, x: u16, y: u16, w: u16, line: &str) {
        let text = display_text(
            &line
                .chars()
                .take(usize::from(w) + 1)
                .collect::<String>()
                .replace('\t', "  "),
        );
        self.sql_line(x, y, w, &text);
    }
    pub(super) fn sql_line(&mut self, mut x: u16, y: u16, w: u16, text: &str) {
        let end = x + w;
        for word in text.split_inclusive(char::is_whitespace) {
            if x >= end {
                break;
            }
            let color = if text.starts_with('⚠') {
                RED
            } else if text.trim_start().starts_with("--") {
                DIM
            } else if word.contains("•••") || word.contains('\'') || word.contains('@') {
                GOLD
            } else if crate::editor::KEYWORDS.contains(&word.trim().to_ascii_uppercase().as_str()) {
                CYAN
            } else {
                FG
            };
            self.put(x, y, end - x, word, ink(color));
            x += word.width() as u16;
        }
    }
    pub(super) fn parameters(&mut self, p: &crate::library::quick::Pending, r: Rect) {
        let b = self.sheet(r, " Quick Query · Parameters ");
        let (x, y, w) = (b.x, b.y, b.width);
        self.put(
            x,
            y,
            w,
            &display_text(&format!(
                "{} · {} · {} / {}",
                p.profile.environment,
                p.profile.name,
                p.profile.endpoint(),
                p.profile.database
            )),
            ink(GOLD),
        );
        self.put(x, y + 1, w, &display_text(&p.file), ink(CYAN));
        let first = (p.cursor + 1).saturating_sub(6);
        for (i, f) in p.fields.iter().enumerate().skip(first).take(6) {
            let label = format!(
                " {} {:<20} {:<9} {} {}{}",
                if i == p.cursor { "›" } else { " " },
                clip(&f.name, 20),
                f.kind,
                if f.required { "*" } else { " " },
                input_tail(&f.value, (w - 41) as usize),
                if i == p.cursor { "▏" } else { "" }
            );
            self.button(
                x,
                y + 3 + (i - first) as u16,
                &label,
                if i == p.cursor { selected() } else { ink(FG) },
                QuickField(i),
            );
        }
        for (i, line) in p.sql.lines().take((b.height - 14) as usize).enumerate() {
            self.sql_preview(x, y + 10 + i as u16, w, line)
        }
        self.put(x, b.bottom() - 3, w, p.message, ink(RED));
        self.put(
            x,
            b.bottom() - 1,
            w,
            "* Required   Tab Next   Ctrl+U Clear",
            ink(DIM),
        );
        self.button(
            x + w - 18,
            b.bottom() - 1,
            " Enter Review ",
            selected(),
            Confirm,
        );
    }
}

impl Canvas<'_, '_> {
    fn library_menu(&mut self, app: &App, p: &mut Panel, r: Rect, index: usize) {
        use crate::library::{MENU, Op};
        let b = self.sheet(r, " SQL library · Actions ");
        let (x, y, w) = (b.x, b.y, b.width);
        let Some(entry) = p.selected_entry() else {
            return;
        };
        self.put(x, y, w, &display_text(&entry.label), ink(MINT).bold());
        self.put(
            x,
            y + 1,
            w,
            &clip(
                &format!("Insert in   {}", display_text(&app.tab_target(app.current))),
                w,
            ),
            ink(GOLD),
        );
        let (op, label) = MENU[index];
        if let Some(field) = &p.edit {
            self.put(x, y + 3, w, label, ink(CYAN));
            if op == Op::Delete {
                self.put(
                    x,
                    y + 5,
                    w,
                    "Delete this SQL file from disk? Shortcuts must be removed separately.",
                    ink(RED),
                );
                self.button(
                    x,
                    y + 8,
                    " y Delete file ",
                    ink(RED),
                    LibraryCommand(C::DeleteConfirmed),
                );
                p.delete_shown = true;
            } else {
                if op == Op::On {
                    let s = &app.sources[p.destination].profile;
                    self.put(
                        x,
                        y + 4,
                        w,
                        &display_text(&format!(
                            "↑ ↓  {} · {} · {}",
                            s.environment,
                            s.name,
                            s.endpoint()
                        )),
                        ink(GOLD),
                    );
                }
                self.put(
                    x,
                    y + 6,
                    w,
                    &format!("{}▏", input_tail(field, (w - 2).into())),
                    selected(),
                );
                self.put(
                    x,
                    y + 8,
                    w,
                    match op {
                        Op::On => {
                            "Choose a connection and enter a database. Opens an unsaved copy."
                        }
                        Op::MoveFolder => {
                            "Enter a folder path or leave blank for the library root."
                        }
                        Op::Tags => "Enter space-separated tags. Ctrl+U clears the field.",
                        _ => "Ctrl+U Clear",
                    },
                    ink(DIM),
                );
                self.button(x, y + 10, " Enter Apply ", selected(), Confirm);
            }
        } else {
            for (i, (_, label)) in MENU.iter().enumerate() {
                self.button(
                    x,
                    y + 3 + i as u16,
                    label,
                    if i == index { selected() } else { ink(FG) },
                    LibraryCommand(C::Choose(i)),
                );
            }
            for (i, line) in entry
                .sql
                .as_deref()
                .unwrap_or("Preview unavailable")
                .lines()
                .take(12)
                .enumerate()
            {
                self.sql_preview(x + 32, y + 3 + i as u16, w - 32, line);
            }
        }
        self.put(x, b.bottom() - 3, w, p.message, ink(GOLD));
        self.button(x, b.bottom() - 1, " Esc Back ", ink(CYAN), Dismiss);
    }
}
