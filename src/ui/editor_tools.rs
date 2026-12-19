use super::*;
use crate::editor::commands::{Command::*, MENU, Panel};

impl Modal for kind::Tools {
    type State = crate::editor::commands::Panel;
    type Screen = crate::editor::commands::Command;
    const SCREEN: ScreenKey<Self> = |p, _| p.mode;
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Idle;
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
    pub(super) fn editor_tools(&mut self, app: &App, panel: &Panel, r: Rect) {
        let results = if app.maximized {
            Rect::new(0, r.height - 13, r.width, 10)
        } else {
            app.panels[4]
        };
        let (title, height) = match panel.mode {
            Menu => (" Editor tools ", 10),
            Find => (" Find and replace · Match case ", 9),
            _ => (" Go to line ", 7),
        };
        // Fill narrow panels to avoid leaving fragments of the grid on either side.
        let width = results.width.clamp(70, 90);
        let b = Rect::new(
            results.right() - width - results.width.saturating_sub(width) / 2,
            results.y + u16::from(results.width > width && results.height > height),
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
            for (i, &(command, key, label)) in MENU.iter().enumerate() {
                let y = b.y + 2 + i as u16;
                let line = Rect::new(x - 1, y, 66, 1);
                let style = if i == panel.choice {
                    selected()
                } else {
                    ink(FG)
                };
                self.f.buffer_mut().set_style(line, style);
                self.put(x, y, 10, key, style.fg(CYAN).bold());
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
        let hint = if panel.status.is_empty() {
            if search {
                "Tab  Switch field    Ctrl+U  Clear    Search the whole tab"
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
                ("Ctrl+T Replace all", ReplaceAll),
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

    pub(super) fn error_links(&mut self, t: &crate::app::Tab, r: Rect, area: Rect, text: &str) {
        let y = r.bottom() - 1;
        if t.editor.revision != t.query.revision {
            self.put(
                r.x + 2,
                y,
                r.width - 4,
                " SQL changed since execution ",
                ink(GOLD),
            );
            return;
        }
        let first = t.query.errors[0].1;
        let hint = match t.query.sources.as_ref().and_then(|s| s.location(first)) {
            Some((0, line)) => format!(" F4 Go to error · line {line} "),
            Some((_, line)) => format!(" F4 Open source · line {line} "),
            None => format!(" F4 Go to error · line {first} "),
        };
        self.button(r.x + 2, y, &hint, ink(CYAN), EditorCommand(Error(first)));
        // Count wrapped rows between successive offsets, including the status header.
        let header = text.find('\n').unwrap() + 1;
        let mut start = 0;
        let mut row = 0;
        let top = usize::from(t.query.scroll);
        for &(byte, line) in &t.query.errors {
            let at = header + byte;
            row += Paragraph::new(&text[start..at])
                .wrap(Wrap { trim: false })
                .line_count(area.width);
            start = at;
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
                let message = format!(" {} ", display_text(&error.message));
                self.button(
                    x + 26,
                    r.y,
                    &clip(&message, r.width - 30),
                    ink(RED),
                    SyntaxDetails,
                );
            }
        } else if live.disabled {
            self.button(x, y, " Syntax off ", ink(DIM), ToggleSyntax);
        } else if app.tab().sqlcmd {
            self.put(x, y, 32, " Syntax paused · SQLCMD ", ink(DIM));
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
