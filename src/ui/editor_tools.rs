use super::*;
use crate::editor::commands::Command::{Apply, Back, History, Pick, Target, Toggle};
use crate::editor::commands::{Command::*, MENU, Panel, menu};

impl Modal for kind::Tools {
    type State = crate::editor::commands::Panel;
    type Screen = (crate::editor::commands::Command, bool);
    const SCREEN: ScreenKey<Self> = |p, _| (p.mode, p.search.review);
    const APPROVAL: ApprovalHook<Self> = |p| {
        let s = &mut p.search;
        if s.review {
            Approval::Page {
                approval: &mut s.approval,
                can_approve: &mut s.offered,
                top: Some(s.current as u16),
            }
        } else {
            Approval::None
        }
    };
    const JOBS: Jobs<Self::State> = Jobs::Local(
        |p| p.search.busy(),
        |p| p.search.tick(&p.find, &p.replacement),
    );
    const KEY: Key<Self> = |p, k, scroll| p.key(k, scroll);
    const PASTE: Paste<Self> = |p, text| p.paste(&text);
    const ACTION: Actions<Self::State> = Actions::Workspace(|app, action| {
        if let EditorCommand(cmd) = action {
            app.editor_command(cmd);
        } else {
            app.prompt_action(action);
        }
    });
    const DRAW: Draw<Self> = |p, ui, app, r| ui.editor_tools(app, p, r);
}

impl Canvas<'_, '_> {
    pub(super) fn editor_tools(&mut self, app: &App, panel: &mut Panel, r: Rect) {
        if panel.search.review {
            self.search_review(panel, r);
            return;
        }
        let results = if app.maximized {
            Rect::new(0, r.height - 13, r.width, 10)
        } else {
            app.panels[4]
        };
        let (title, height) = match panel.mode {
            Menu => (" Editor tools ", MENU.len() as u16 + 3),
            Find => (" Find and replace ", 11),
            _ => (" Go to line ", 7),
        };
        // Fill narrow panels to avoid leaving fragments of the grid on either side.
        let width = results.width.clamp(70, 90);
        let b = Rect::new(
            results.right() - width - results.width.saturating_sub(width) / 2,
            (results.y + u16::from(results.width > width && results.height > height))
                .min(r.bottom().saturating_sub(height)),
            width,
            height,
        );
        let x = b.x + (width - 64) / 2;
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .style(ink(FG))
                .border_style(ink(MINT))
                .title(title),
            b,
        );
        self.button(b.right() - 14, b.y, " Esc  Close ", ink(CYAN), Dismiss);
        if panel.mode == Menu {
            for (i, (command, key, label)) in menu(app.tab()).enumerate() {
                let y = b.y + 2 + i as u16;
                let line = Rect::new(x - 1, y, 66, 1);
                let style = if i == panel.choice {
                    selected()
                } else {
                    ink(FG)
                };
                self.f.buffer_mut().set_style(line, style);
                self.put(x, y, 10, key, style.fg(CYAN).bold());
                let timing;
                let label = if command == Timing {
                    timing = format!("{label} · {} · Cycle", app.tab().editor.timing());
                    &timing
                } else {
                    label
                };
                self.put(x + 12, y, 45, label, style);
                self.hits.push((line, EditorCommand(command)));
            }
            self.put(
                x,
                b.bottom() - 1,
                40,
                " ↑ ↓  Choose    Enter  Select ",
                ink(CYAN),
            );
            return;
        }
        let search = panel.mode == Find;
        for (i, (label, value)) in [
            (if search { "Find" } else { "Line" }, &panel.find),
            ("Replace", &panel.replacement),
        ]
        .into_iter()
        .enumerate()
        {
            if i == 1 && !search {
                break;
            }
            let y = b.y + 2 + i as u16;
            let active = panel.second == (i == 1);
            let style = if active { selected() } else { ink(FG).bg(ROW) };
            self.put(x, y, 11, label, ink(if active { MINT } else { DIM }));
            let value = input_tail(value, 50);
            self.put(
                x + 11,
                y,
                53,
                &format!("{value}{}", " ".repeat(53 - value.width())),
                style,
            );
            if active {
                self.put(x + 11 + value.width() as u16, y, 1, " ", ink(BG).bg(MINT));
            }
            self.hits
                .push((Rect::new(x, y, 64, 1), EditorCommand(Field(i == 1))));
        }
        let s = &panel.search;
        if search {
            use crate::editor::search::{FILTERS, ROLES, SCOPES};
            let o = &s.options;
            for (row, buttons) in [
                [
                    (format!("F2 {}", SCOPES[o.scope]), Scope),
                    (
                        format!(
                            "F4 {}",
                            if o.insensitive {
                                "Ignore case"
                            } else {
                                "Match case"
                            }
                        ),
                        Case,
                    ),
                    (format!("F6 {}Word", if o.words { "✓" } else { "" }), Words),
                    (format!("F7 {}Regex", if o.regex { "✓" } else { "" }), Regex),
                ],
                [
                    (
                        format!("F8 {}", if o.code { "Code only" } else { "All text" }),
                        Code,
                    ),
                    (format!("F9 {}", ROLES[o.role]), Role),
                    (format!("F10 {}", FILTERS[o.target]), Target),
                    ("F11 History".into(), History),
                ],
            ]
            .iter()
            .enumerate()
            {
                let mut left = x;
                for (name, cmd) in buttons {
                    self.button(
                        left,
                        b.y + 5 + row as u16,
                        name,
                        ink(CYAN),
                        EditorCommand(*cmd),
                    );
                    left += name.width() as u16 + 3;
                }
            }
        }
        let count = format!("{} matches · Tab Switch field · Ctrl+U Clear", s.hits.len());
        let hint = if s.busy() {
            "Searching…"
        } else if let Some(msg) = s.error {
            msg
        } else if panel.status.is_empty() {
            if search {
                &count
            } else {
                "Enter a line number"
            }
        } else {
            &panel.status
        };
        self.put(x, b.bottom() - 4 + u16::from(!search), 64, hint, ink(GOLD));
        let actions: &[_] = if search {
            &[
                ("↑ Prev", Previous),
                ("Enter Next", Next),
                ("Ctrl+R Replace", Replace),
                ("Ctrl+T Review all", ReplaceAll),
            ]
        } else {
            &[("Enter Go", Go)]
        };
        let mut left = x;
        for &(name, action) in actions {
            self.button(
                left,
                b.bottom() - 2,
                name,
                ink(CYAN).bold(),
                EditorCommand(action),
            );
            left += name.width() as u16 + 4;
        }
    }

    fn search_review(&mut self, p: &mut Panel, r: Rect) {
        let s = &mut p.search;
        s.offered = true;
        let width = r.width.min(112) - 2;
        let height = r.height.min(30) - 2;
        let b = Rect::new(
            (r.width - width) / 2,
            (r.height - height) / 2,
            width,
            height,
        );
        let x = b.x + 2;
        let w = width - 4;
        let y = b.y + 1;
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .border_style(ink(MINT))
                .title(" Review replacements "),
            b,
        );
        let count = s.hits.iter().filter(|h| h.included).count();
        self.put(
            x,
            y,
            w,
            &format!(
                "{count} of {} selected · Editors only · No save or execution",
                s.hits.len()
            ),
            ink(GOLD),
        );
        let page = usize::from(height - 11);
        let top = (s.current + 1).saturating_sub(page);
        for (i, h) in s.hits.iter().enumerate().skip(top).take(page) {
            let row = y + 2 + (i - top) as u16;
            let name = format!(
                "[{}] {:>4}:{:<4}  {}  {}",
                if h.included { "x" } else { " " },
                h.row + 1,
                h.col + 1,
                clip(&display_text(s.label(h)), w / 3),
                s.context(h)
            );
            let rect = Rect::new(x, row, w, 1);
            let style = if i == s.current { selected() } else { ink(FG) };
            self.f.buffer_mut().set_style(rect, style);
            self.put(x, row, w, &display_text(&name), style);
            self.hits.push((rect, EditorCommand(Pick(i))));
        }
        let h = &s.hits[s.current];
        let y = b.bottom() - 8;
        self.put(x, y, w, &display_text(s.label(h)), ink(CYAN));
        for (dy, mark, value, color) in [
            (1, "−", s.matched(h), RED),
            (2, "+", h.replacement.as_str(), MINT),
        ] {
            let part = value
                .chars()
                .skip(32 * s.scroll)
                .take(w as usize)
                .collect::<String>();
            let more = value.chars().nth(32 * s.scroll + w as usize).is_some();
            let text = format!(
                "{mark} {}{}{}",
                if s.scroll > 0 { "…" } else { "" },
                part,
                if more { "…" } else { "" }
            );
            self.put(x, y + dy, w, &clip(&display_text(&text), w), ink(color));
        }
        self.button(
            x + 40,
            y + 4,
            " ← ",
            ink(CYAN),
            EditorCommand(crate::editor::commands::Command::Scroll(-1)),
        );
        self.button(
            x + 45,
            y + 4,
            " → ",
            ink(CYAN),
            EditorCommand(crate::editor::commands::Command::Scroll(1)),
        );
        self.put(x, y + 3, w, &p.status, ink(GOLD));
        self.button(
            x,
            y + 4,
            "Space Toggle hit",
            ink(CYAN),
            EditorCommand(Toggle),
        );
        self.button(
            x + 20,
            y + 4,
            "F4 Toggle tab",
            ink(CYAN),
            EditorCommand(ToggleTab),
        );
        self.button(x, y + 6, "Esc Back", ink(CYAN), EditorCommand(Back));
        self.button(
            x + 20,
            y + 6,
            " Enter Apply selected ",
            selected(),
            EditorCommand(Apply),
        );
    }

    pub(super) fn error_links(
        &mut self,
        t: &crate::app::Tab,
        r: Rect,
        area: Rect,
        links: &[(usize, usize)],
    ) {
        let y = r.bottom() - 1;
        if t.editor_changed_since_run() {
            self.put(
                r.x + 2,
                y,
                r.width - 4,
                " SQL changed since execution ",
                ink(GOLD),
            );
            return;
        }
        if let Some(first) = t.query.error_line() {
            let hint = match t.query.sources.as_ref().and_then(|s| s.location(first)) {
                Some((0, line)) => format!(" F4 Go to error · line {line} "),
                Some((_, line)) => format!(" F4 Open source · line {line} "),
                None => format!(" F4 Go to error · line {first} "),
            };
            self.button(r.x + 2, y, &hint, ink(CYAN), EditorCommand(Error(first)));
        }
        // Error offsets start lines in the messages, below the status header.
        let wrapped = &t.query.wrapped;
        let header = wrapped.text().find('\n').unwrap() + 1;
        let top = usize::from(t.query.scroll);
        for &(byte, line) in links {
            let row = wrapped.row_of(header + byte);
            if row >= top + usize::from(area.height) {
                break;
            }
            if row >= top {
                let hit = Rect::new(area.x, area.y + (row - top) as u16, area.width, 1);
                self.f.buffer_mut().set_style(hit, ink(RED).underlined());
                self.hits.push((hit, EditorCommand(Error(line))));
            }
        }
    }

    pub(super) fn syntax_bar(&mut self, app: &App, r: Rect) {
        let x = r.x + 2;
        let y = r.bottom() - 1;
        let live = &app.syntax;
        if let Some((index, error)) = live.current() {
            self.button(x, y, " ‹ ", ink(CYAN), SyntaxStep(false));
            self.button(x + 3, y, " › ", ink(CYAN), SyntaxStep(true));
            let label = format!(
                " Syntax {}/{} · {}:{} ",
                index + 1,
                live.errors.len(),
                error.line,
                error.column
            );
            self.button(
                x + 6,
                y,
                &clip(&label, r.width - 49),
                ink(RED).bold(),
                SyntaxDetails,
            );
            if !app.maximized {
                self.job_counters(app, r.right() - 16, r.y, true);
                let message = format!(" {} ", display_text(&error.message));
                self.button(
                    x + 26,
                    r.y,
                    &clip(&message, r.width - 46),
                    ink(RED),
                    SyntaxDetails,
                );
            }
        } else if live.disabled {
            self.button(x, y, " Syntax off ", ink(DIM), ToggleSyntax);
        } else if app.tab().sqlcmd {
            self.put(x, y, 32, " Syntax paused · SQLCMD ", ink(DIM));
        } else if live.checking() {
            self.put(x, y, 32, " Checking syntax… ", ink(DIM));
        } else if let Some(status) = live.status {
            match status {
                crate::syntax::Pause::Unavailable => {
                    self.button(x, y, " Syntax unavailable ", ink(DIM), SyntaxDetails)
                }
                crate::syntax::Pause::TooLarge => {
                    self.put(x, y, 32, " Syntax paused · >1 MiB ", ink(DIM))
                }
            }
        }
    }
}
