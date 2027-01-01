use super::*;
use crate::files::picker::{Cmd as C, Picker};
impl Modal for kind::Path {
    type State = (bool, Box<Picker>);
    type Screen = (bool, u64, Option<usize>, bool, bool, usize);
    const SCREEN: ScreenKey<Self> = |p, app| {
        (
            p.0,
            p.1.generation,
            p.1.cursor,
            p.1.rejected,
            p.1.show,
            app.current,
        )
    };
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::AfterTabs(|p| p.1.busy(), |app| app.picker_action(None));
    const KEY: Key<Self> = |p, k, s| p.1.key(k, s);
    const PASTE: Paste<Self> = |p, s| p.1.paste(s);
    const WHEEL: Wheel<Self> = |_, d, _, _| Some(C::Move(d).into());
    const ACTION: Actions<Self::State> = Actions::Workspace(|app, a| app.picker_action(Some(a)));
    const DRAW: Draw<Self> = |p, ui, app, r| ui.file_picker(app, p.0, &p.1, r);
}

impl Canvas<'_, '_> {
    pub(super) fn sheet(&mut self, r: Rect, title: &str) -> Rect {
        let w = (r.width - 2).min(124);
        let h = (r.height - 2).min(36);
        let b = Rect::new((r.width - w) / 2, (r.height - h) / 2, w, h);
        self.f.render_widget(Clear, b);
        self.f.render_widget(
            Block::bordered()
                .border_style(ink(MINT))
                .title(title.to_string()),
            b,
        );
        self.button(b.right() - 14, b.y, " Esc Cancel ", ink(CYAN), Dismiss);
        Rect::new(b.x + 2, b.y + 1, w - 4, h - 2)
    }
    fn file_picker(&mut self, app: &App, save: bool, p: &Picker, r: Rect) {
        let b = self.sheet(
            r,
            if p.creating {
                " New folder "
            } else if save {
                " Save SQL as "
            } else if p.quick {
                " Quick Open "
            } else if p.locate.is_some() {
                " Locate file "
            } else {
                " Open UTF-8 SQL or .sqlproj "
            },
        );
        let (x, y, w, end) = (b.x, b.y, b.width, b.bottom());
        self.put(
            x,
            y,
            w,
            &format!(
                "Local · {}   {}",
                display_text(&app.places.host),
                if save {
                    format!(
                        "Tab {} · {}",
                        app.current + 1,
                        display_text(&app.tab_label(app.current))
                    )
                } else if p.quick {
                    "Pinned and recent".into()
                } else {
                    "Files and folders".into()
                }
            ),
            ink(DIM),
        );
        let mut right = b.right();
        for (i, path) in p.folder.ancestors().enumerate() {
            let name = path.file_name().map_or_else(
                || "/".into(),
                |s| format!(" {}/", display_text(&s.to_string_lossy())),
            );
            let label = clip(&name, w - 5);
            if right < x + 5 + label.width() as u16 {
                break;
            }
            right -= label.width() as u16;
            self.button(right, y + 1, &label, ink(CYAN), C::Parent(i));
        }
        self.button(x, y + 1, " ↑.. ", ink(CYAN), C::Parent(1));
        self.put(
            x,
            y + 2,
            w,
            &format!("Path   {}▏", input_tail(&p.value, (w - 8) as usize)),
            selected(),
        );
        self.put(
            x,
            y + 3,
            w,
            if p.rejected {
                "Paste rejected · Remove tabs, line breaks or other control characters"
            } else {
                &p.status
            },
            ink(GOLD),
        );
        if p.creating {
            self.button(x, end - 1, " Enter Create folder ", selected(), C::Submit);
            return;
        }
        let width = if p.show { w / 2 } else { w };
        let count = (b.height - 10) as usize;
        let first = (p.cursor.unwrap_or(0) + 1).saturating_sub(count);
        for i in first..(first + count).min(p.filtered.len()) {
            let e = p.row(i).unwrap();
            let open = app.tabs.iter().any(|t| t.document_path() == Some(&e.path));
            let name = if p.quick {
                format!("{} · {}", e.name(), e.path.display())
            } else {
                e.name()
            };
            let text = format!(
                "{}{}{} {}",
                if p.marked.contains(&e.path) {
                    "✓"
                } else {
                    " "
                },
                if app.places.pins.contains(&e.path) {
                    "★"
                } else {
                    " "
                },
                if e.dir {
                    "▸"
                } else if open {
                    "●"
                } else {
                    " "
                },
                display_text(&name)
            );
            let hit = Rect::new(x, y + 5 + (i - first) as u16, width - 1, 1);
            let style = if p.cursor == Some(i) {
                selected()
            } else if e.dir {
                ink(CYAN)
            } else {
                ink(FG)
            };
            self.f.buffer_mut().set_style(hit, style);
            self.put(x, hit.y, hit.width, &clip(&text, hit.width), style);
            self.hits.push((hit, C::Pick(i)))
        }
        if let Some(sample) = &p.sample {
            let col = x + width;
            self.put(x, end - 5, w, &sample.meta, ink(DIM));
            for (i, l) in sample.text.lines().take(count).enumerate() {
                let mut left = col;
                for word in l.split_inclusive(char::is_whitespace) {
                    if left >= b.right() {
                        break;
                    }
                    let color = if l.trim_start().starts_with("--") {
                        DIM
                    } else if crate::editor::KEYWORDS.contains(&word.trim().to_uppercase().as_str())
                    {
                        CYAN
                    } else if word.contains('\'') {
                        GOLD
                    } else {
                        FG
                    };
                    let text = display_text(&word.replace('\t', "  "));
                    self.put(left, y + 5 + i as u16, b.right() - left, &text, ink(color));
                    left += text.width() as u16;
                }
            }
        }
        self.put(
            x,
            end - 4,
            w,
            "Tab Complete  ·  Ctrl+U Clear  ·  ★ Pinned  ● Open  ·  Shift+Tab Parent",
            ink(DIM),
        );
        self.button(x, end - 3, " F2 Places ", ink(CYAN), C::Quick);
        self.button(x + 12, end - 3, " F3 Preview ", ink(CYAN), C::Preview);
        self.button(x + 25, end - 3, " F4 Hidden ", ink(CYAN), C::Hidden);
        self.button(x + 37, end - 3, " F6 Pin ", ink(CYAN), C::Pin);
        self.button(x + 46, end - 3, " F7 Folder ", ink(CYAN), C::Mkdir);
        if save {
            self.button(
                x + 21,
                end - 1,
                &format!(" F9 Use {} ", clip(&display_text(&p.suggested), w - 32)),
                ink(CYAN),
                C::Suggest,
            )
        } else if p.locate.is_none() {
            self.button(
                x + 21,
                end - 1,
                &format!(" F8 Mark · {} selected ", p.marked.len()),
                ink(CYAN),
                C::Mark,
            )
        }
        if !p.rejected {
            self.button(
                x,
                end - 1,
                if save {
                    " Enter  Save "
                } else {
                    " Enter  Open "
                },
                selected(),
                Confirm,
            );
        }
    }
}

impl Modal for kind::Conflict {
    type State = Box<crate::files::Conflict>;
    type Screen = ();
    const SCREEN: ScreenKey<Self> = |_, _| ();
    const APPROVAL: ApprovalHook<Self> = |p| Approval::Page {
        approval: &mut p.approval,
        can_approve: &mut p.offered,
        top: None,
    };
    const JOBS: Jobs<Self::State> = Jobs::Local(|p| p.busy(), |p| p.tick());
    const KEY: Key<Self> = |_, k, s| {
        use crossterm::event::{KeyCode::Char, KeyEventKind::Press, KeyModifiers as M};
        match (k.code, k.modifiers, k.kind) {
            (Char('g'), M::CONTROL, Press) => Some(SaveAs),
            (Char('n'), M::NONE, Press) => Some(Save),
            _ => input::confirmation_key(k, s),
        }
    };
    const PASTE: Paste<Self> = |_, _| {};
    const ACTION: Actions<Self::State> = Actions::Workspace(App::conflict_action);
    const DRAW: Draw<Self> = |p, ui, app, r| {
        let b = ui.sheet(r, " File changed or already exists ");
        ui.put(
            b.x,
            b.y,
            b.width,
            &display_text(&p.path.to_string_lossy()),
            ink(FG),
        );
        ui.put(b.x, b.y + 1, b.width, &p.message, ink(GOLD));
        ui.button(b.x, b.bottom() - 1, " Ctrl+G Save as ", ink(CYAN), SaveAs);
        if let Some(d) = &p.disk {
            let bom = app.tab().file.as_ref().is_some_and(|doc| doc.has_bom());
            if d.has_bom() != bom {
                let change = if bom {
                    "Replace will add a UTF-8 BOM"
                } else {
                    "Replace will remove the UTF-8 BOM"
                };
                ui.put(b.x, b.y + 2, b.width, change, ink(GOLD));
            }
            ui.file_diff(b, d.sql(), &app.tab().editor.file_text(), app.dialog_scroll);
            ui.button(
                b.x + 18,
                b.bottom() - 1,
                " y Replace disk file ",
                ink(RED),
                Confirm,
            );
            if let Some(next) = &p.suggestion {
                let s = display_text(&next.file_name().unwrap_or_default().to_string_lossy());
                ui.button(
                    b.x,
                    b.bottom() - 2,
                    &clip(&format!(" n Save new · {s}"), b.width),
                    ink(CYAN),
                    Save,
                );
            }
            p.offered = true;
        }
    };
}

// Wrap lazily. A file can contain a single very long line, and only the
// visible rows need to be allocated or styled.
fn diff_chunks(mut text: &str, width: usize) -> impl Iterator<Item = &str> {
    let mut done = false;
    std::iter::from_fn(move || {
        if done {
            return None;
        }
        let mut used = 0;
        let mut boundary = None;
        for (i, g) in text.grapheme_indices(true) {
            used += g.width().max(1);
            if used > width {
                let (row, rest) = text.split_at(boundary.unwrap_or(i));
                text = rest;
                return Some(row);
            }
            if used >= width / 2 && g == " " {
                boundary = Some(i + 1);
            }
        }
        done = true;
        Some(text)
    })
}

fn diff_text(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\r' => '␍',
            '\t' => '⇥',
            c if c.is_control() => '�',
            c => c,
        })
        .collect()
}

// Bound the work to find a highlight even when the shared prefix is huge.
// The full line is still available through wrapping and scrolling.
fn changed_bytes(line: &str, other: &str) -> std::ops::Range<usize> {
    let start = line
        .graphemes(true)
        .zip(other.graphemes(true))
        .take(4096)
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len())
        .sum::<usize>();
    let suffix = line[start..]
        .graphemes(true)
        .rev()
        .zip(other[start..].graphemes(true).rev())
        .take(4096)
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len())
        .sum::<usize>();
    start..line.len() - suffix
}

impl Canvas<'_, '_> {
    pub(super) fn file_diff(&mut self, b: Rect, old: &str, new: &str, scroll: u16) {
        let mut y = b.y + 3;
        let mut left = old.split('\n');
        let mut right = new.split('\n');
        let mut skip = usize::from(scroll);
        let mut more = false;
        'lines: for n in 1usize.. {
            let (a, c) = (left.next(), right.next());
            if a.is_none() && c.is_none() {
                break;
            }
            if a == c {
                continue;
            }
            for (s, other, sign, color) in [(a, c, "−", RED), (c, a, "+", MINT)] {
                let Some(s) = s else { continue };
                let gutter = format!("{sign} {n:>4} │ ");
                let width = b.width - gutter.width() as u16;
                let changed = other.map_or(0..0, |other| changed_bytes(s, other));
                let mut offset = 0;
                for (i, chunk) in diff_chunks(s, usize::from(width)).enumerate() {
                    let start = changed.start.saturating_sub(offset).min(chunk.len());
                    let end = changed.end.saturating_sub(offset).min(chunk.len());
                    offset += chunk.len();
                    if skip > 0 {
                        skip -= 1;
                        continue;
                    }
                    if y >= b.bottom() - 4 {
                        more = true;
                        break 'lines;
                    }
                    let label = if i == 0 {
                        gutter.clone()
                    } else {
                        format!("{sign}    ↳ │ ")
                    };
                    self.put(b.x, y, b.width, &label, ink(color).bold());
                    let x = b.right() - width;
                    self.put(x, y, width, &diff_text(chunk), ink(color));
                    if start < end {
                        let dx = diff_text(&chunk[..start]).width() as u16;
                        self.put(
                            x + dx,
                            y,
                            width - dx,
                            &diff_text(&chunk[start..end]),
                            ink(color).bg(ROW).bold().underlined(),
                        );
                    }
                    y += 1;
                }
            }
        }
        if y == b.y + 3 {
            self.put(
                b.x,
                y,
                b.width,
                if old == new {
                    "Identical SQL"
                } else {
                    "End of changes · PgUp Scroll back"
                },
                ink(DIM),
            );
        } else if more || scroll > 0 {
            self.put(
                b.x,
                b.bottom() - 4,
                b.width,
                match (scroll > 0, more) {
                    (true, true) => "↑ PgUp   ↓ PgDn   More changes",
                    (_, true) => "↓ PgDn   More changes",
                    _ => "↑ PgUp   End of changes",
                },
                ink(CYAN),
            );
        }
    }
}

use crate::recovery::Cmd as R;

fn draft_target(app: &App, draft: &crate::recovery::Draft) -> String {
    let profile = app
        .sources
        .iter()
        .find(|s| s.profile.id == draft.profile)
        .map_or("?", |s| s.profile.name.as_str());
    display_text(&format!("{profile} / {}", draft.database))
}

fn draft_label(app: &App, draft: &crate::recovery::Draft, width: u16) -> String {
    let target = draft_target(app, draft);
    let Some(file) = &draft.file else {
        return format!("Untitled · {} · {target}", draft.time);
    };
    let time = chrono::DateTime::parse_from_rfc3339(&draft.time)
        .map(|t| t.format("%Y-%m-%d %H:%M:%S").to_string())
        .unwrap_or_else(|_| clip(&display_text(&draft.time), 19));
    // Reserve room for the name and nearest folders even on an 80-column terminal.
    let context = format!("{} · {time}", clip(&target, width / 3));
    let available = usize::from(width).saturating_sub(context.width() + 3);
    let mut name = display_text(&file.file_name().unwrap_or_default().to_string_lossy());
    if name.width() > available {
        let head = clip(&name, (available / 2) as u16);
        let prefix = head.trim_end_matches('…');
        name = format!("{prefix}{}", input_tail(&name, available - prefix.width()));
    }
    let room = available.saturating_sub(name.width() + 3);
    if room > 3
        && let Some(parent) = file.parent().filter(|p| !p.as_os_str().is_empty())
    {
        name.push_str(" · ");
        name.push_str(&input_tail(&display_text(&parent.to_string_lossy()), room));
    }
    format!("{name} · {context}")
}

impl Modal for kind::Recovery {
    type State = Box<crate::recovery::Panel>;
    type Screen = (usize, bool, bool, bool, bool);
    const SCREEN: ScreenKey<Self> = |p, app| {
        (
            p.index,
            p.show_path,
            p.deleting,
            app.recovery.job.is_some(),
            p.interrupted.is_empty(),
        )
    };
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::Local(
        |p| p.read.is_some(),
        |p| {
            if let Some(r) = crate::workspace::poll(&mut p.read) {
                p.disk = r.ok()
            }
        },
    );
    const KEY: Key<Self> = |p, k, s| {
        if !p.interrupted.is_empty() {
            return input::message_key(k, s);
        }
        use crossterm::event::KeyCode::*;
        Some(
            match k.code {
                Esc => return Some(Dismiss),
                _ if !k.modifiers.is_empty() => return None,
                Up => R::Move(-1),
                Down => R::Move(1),
                Char('b') => R::Both,
                Char('o') => R::Open,
                Char('d') if k.kind == crossterm::event::KeyEventKind::Press => R::Delete,
                Char('t') if k.kind == crossterm::event::KeyEventKind::Press => R::Toggle,
                Char('k') => R::KeepOff,
                Char('l') => R::Locate,
                Char('r') => R::Retry,
                Char('s') => R::Skip,
                Char('w') => R::Previous,
                _ => return input::message_key(k, s),
            }
            .into(),
        )
    };
    const PASTE: Paste<Self> = |_, _| {};
    const ACTION: Actions<Self::State> = Actions::Workspace(|app, a| match a {
        Recover(c) => app.recover(c),
        Confirm => {
            if let Some(Dialog::Recovery(p)) = &mut app.dialog {
                if !p.interrupted.is_empty() {
                    p.interrupted.clear();
                } else if app
                    .recovery
                    .store
                    .copies
                    .get(p.index)
                    .is_some_and(|(_, d)| d.file.is_some())
                {
                    p.show_path = !p.show_path;
                    p.deleting = false;
                    p.delete_shown = false;
                }
                app.dialog_scroll = 0;
            }
        }
        Dismiss => app.dialog = None,
        _ => {}
    });
    const DRAW: Draw<Self> = |p, ui, app, r| {
        let b = ui.sheet(r, " Workspace recovery ");
        let (x, y, w, end) = (b.x, b.y, b.width, b.bottom());
        let s = &app.recovery.store;
        if !p.interrupted.is_empty() {
            ui.put(x, y, w, "The terminal closed with unsaved SQL.", ink(GOLD));
            ui.put(
                x,
                y + 1,
                w,
                "The workspace did not restore these edits:",
                ink(FG),
            );
            let rows = b.height as usize - 7;
            let top = usize::from(app.dialog_scroll).min(p.interrupted.len().saturating_sub(rows));
            app.dialog_scroll = top as u16;
            for (row, line) in p.interrupted.iter().skip(top).take(rows).enumerate() {
                ui.put(
                    x,
                    y + 3 + row as u16,
                    w,
                    &clip(&display_text(line), w),
                    ink(FG),
                );
            }
            if p.interrupted.len() > rows {
                ui.put(x, end - 4, w, "↑ ↓ Scroll", ink(DIM));
            }
            if s.copies.is_empty() {
                ui.put(x, end - 2, w, "No recovery copies available.", ink(GOLD));
                ui.button(x, end - 1, " Enter Recovery settings ", ink(CYAN), Confirm);
            } else {
                ui.put(
                    x,
                    end - 2,
                    w,
                    "Recovery copies may be missing recent edits.",
                    ink(GOLD),
                );
                ui.button(x, end - 1, " Enter Review copies ", ink(CYAN), Confirm);
            }
            return;
        }
        if app.recovery.job.is_some() {
            ui.put(x, y, w, "Updating recovery copies…", ink(GOLD));
            return;
        }
        let id = app.place_key(app.tab().target);
        let enabled = s.enabled.contains(&id);
        let ask = s.needs_choice(&id);
        if ask {
            ui.button(x + 13, y, " K Keep off ", ink(CYAN), R::KeepOff);
        }
        ui.button(
            x,
            y,
            if ask {
                " T Enable "
            } else if enabled {
                " T Auto-copy ON · 30s "
            } else {
                " T Auto-copy OFF "
            },
            ink(CYAN),
            R::Toggle,
        );
        ui.put(
            x + 26,
            y,
            w - 26,
            &display_text(&app.tab_target(app.current)),
            ink(FG),
        );
        ui.put(
            x,
            y + 1,
            w,
            "Private local SQL · Plain text · Removed after 7 days on startup",
            ink(GOLD),
        );
        ui.put(
            x,
            y + 2,
            w,
            if ask || enabled {
                "Auto-copy every 30 seconds. Recent edits can be lost."
            } else {
                "Off clears active copies within 30s. Kept and interrupted drafts stay."
            },
            ink(GOLD),
        );
        let n = s.copies.len();
        let indices = n + p.missing.len();
        if indices == 0 {
            ui.put(x, y + 3, w, "No pending drafts or missing files.", ink(DIM));
        }
        let first = (p.index + 1).saturating_sub(4);
        for i in first..(first + 4).min(indices) {
            let label = if let Some((_, d)) = s.copies.get(i) {
                draft_label(app, d, w)
            } else {
                app.tabs
                    .iter()
                    .find(|t| t.id == p.missing[i - n])
                    .map(|t| t.name.clone())
                    .unwrap_or_default()
            };
            ui.button(
                x,
                y + 3 + (i - first) as u16,
                &clip(&display_text(&label), w),
                if p.index == i { selected() } else { ink(FG) },
                R::Select(i),
            );
        }
        if let Some((_, d)) = s.copies.get(p.index) {
            if d.file.is_some() {
                ui.button(
                    x + 53,
                    end - 3,
                    if p.show_path {
                        " Enter SQL "
                    } else {
                        " Enter Full path "
                    },
                    ink(CYAN),
                    Confirm,
                );
            }
            if p.show_path
                && let Some(path) = &d.file
            {
                let area = Rect::new(x, y + 8, w, b.height - 11);
                let body = Paragraph::new(format!(
                    "{}\n{} · {}",
                    display_text(&path.to_string_lossy()),
                    draft_target(app, d),
                    display_text(&d.time),
                ))
                .wrap(Wrap { trim: false })
                .style(ink(FG));
                let max = body.line_count(w).saturating_sub(area.height as usize) as u16;
                app.dialog_scroll = app.dialog_scroll.min(max);
                ui.put(
                    x,
                    y + 7,
                    w,
                    if max > 0 {
                        "Source path · PgUp/PgDn Scroll"
                    } else {
                        "Source path"
                    },
                    ink(GOLD),
                );
                ui.f.render_widget(body.scroll((app.dialog_scroll, 0)), area);
            } else {
                let label = if p.read.is_some() {
                    "Reading disk…"
                } else if p.disk.is_some() {
                    "− Disk   + Recovery copy"
                } else {
                    "Recovery copy · No disk version available"
                };
                ui.put(x, y + 7, w, label, ink(GOLD));
                ui.file_diff(
                    Rect::new(x, y + 5, w, b.height - 5),
                    p.disk.as_ref().map_or("", |f| f.sql()),
                    &d.sql,
                    app.dialog_scroll,
                );
            }
            ui.button(x, end - 3, " O Open draft ", ink(CYAN), R::Open);
            if p.disk.is_some() {
                ui.button(x + 16, end - 3, " B Open both ", ink(CYAN), R::Both)
            }
            ui.button(
                x + 31,
                end - 3,
                if p.deleting {
                    p.delete_shown = true;
                    " D Confirm deletion "
                } else {
                    " D Delete copy "
                },
                ink(RED),
                R::Delete,
            );
        } else if indices > 0 {
            ui.button(x, end - 3, " L Locate file ", ink(CYAN), R::Locate);
            ui.button(x + 16, end - 3, " R Retry ", ink(CYAN), R::Retry);
            ui.button(x + 27, end - 3, " S Skip ", ink(CYAN), R::Skip);
        }
        ui.button(
            x,
            end - 1,
            " W Restore previous workspace ",
            ink(CYAN),
            R::Previous,
        );
        ui.put(x + 32, end - 1, w - 32, &app.recovery.message, ink(GOLD));
    };
}
use crate::closing::Cmd as X;
impl Modal for kind::Discard {
    type State = bool;
    type Screen = (bool, usize, bool, bool, bool);
    const SCREEN: ScreenKey<Self> = |q, a| {
        (
            *q,
            a.closing.cursor,
            a.closing.waiting,
            a.closing_busy(*q),
            a.agents.active(),
        )
    };
    const APPROVAL: ApprovalHook<Self> = |_| Approval::None;
    const JOBS: Jobs<Self::State> = Jobs::AfterTabs(|_| false, App::finish_waiting_close);
    const KEY: Key<Self> = |_, k, s| {
        use crossterm::event::{KeyCode::*, KeyModifiers as M};
        Some(match k.code {
            Up => Closing(X::Move(-1)),
            Down => Closing(X::Move(1)),
            F(6) => Cancel,
            F(12) => Transactions,
            Char('s' | 'S') if k.modifiers == M::SHIFT | M::CONTROL => SaveAll,
            _ if !k.modifiers.is_empty() => return None,
            Char('s') => Save,
            Char('a') => SaveAll,
            Char('w') if k.modifiers.is_empty() => Closing(X::Wait),
            Char('d') => Closing(X::Discard),
            Char('k') => Closing(X::Keep),
            Char('e') => Agents,
            Char('c') if k.modifiers.is_empty() => Closing(X::Finish),
            _ => return input::confirmation_key(k, s),
        })
    };
    const PASTE: Paste<Self> = |_, _| {};
    const ACTION: Actions<Self::State> = Actions::Workspace(App::close_action);
    const DRAW: Draw<Self> = |q, ui, app, r| ui.close_review(app, *q, r);
}
impl Canvas<'_, '_> {
    fn close_review(&mut self, app: &App, quit: bool, r: Rect) {
        let plan = &app.closing;
        let ids = plan.indices(app);
        let Some(&i) = ids.get(plan.cursor) else {
            return;
        };
        let t = &app.tabs[i];
        let tx = ids.iter().any(|&i| app.tabs[i].query.transaction);
        let busy = app.closing_busy(quit);
        let dirty = ids.iter().any(|&i| app.tabs[i].editor.dirty());
        let title = if tx {
            " Open transaction "
        } else if dirty {
            " Discard unsaved SQL? "
        } else if quit {
            " Review exit "
        } else {
            " Review close "
        };
        let b = self.sheet(r, title);
        let (x, y, w, end) = (b.x, b.y, b.width, b.bottom());
        self.put(
            x,
            y,
            w,
            &format!(
                "{} · {} tabs   ↑ ↓ Choose   PgUp/Dn Changes",
                if quit { "Quit Radverk" } else { "Close" },
                ids.len()
            ),
            ink(GOLD),
        );
        let first = (plan.cursor + 1).saturating_sub(4);
        for (j, &idx) in ids.iter().enumerate().skip(first).take(4) {
            let tab = &app.tabs[idx];
            let state = if tab.saving.is_some() {
                "Saving"
            } else if tab.cell.pending.is_some() {
                "Writing"
            } else if tab.query_running() {
                "Running"
            } else if tab.read.is_some() {
                "Fetching"
            } else if tab.save_error.is_some()
                && tab.editor.dirty()
                && !plan.marked(tab)
                && !app.keeping(tab)
            {
                "Save failed"
            } else if app.keeping(tab) {
                "Kept"
            } else if plan.marked(tab) {
                "Discard"
            } else if tab.editor.dirty() {
                "Unsaved"
            } else {
                "Saved"
            };
            let s = format!(
                " {:<10} {} {}  {}",
                state,
                if tab.query.transaction { "TX" } else { "  " },
                app.tab_label(idx),
                if tab.query_running() {
                    format!(
                        "{}s · {} rows",
                        tab.start.elapsed().as_secs(),
                        tab.grid.rows.len()
                    )
                } else {
                    String::new()
                }
            );
            self.button(
                x,
                y + 1 + (j - first) as u16,
                &clip(&display_text(&s), w),
                if j == plan.cursor {
                    selected()
                } else {
                    ink(FG)
                },
                X::Select(j),
            );
        }
        self.put(x, y + 5, w, &display_text(&app.tab_target(i)), ink(CYAN));
        if t.query.transaction {
            self.put(
                x,
                y + 6,
                w,
                "Recent submissions · F12 to review Commit or Rollback",
                ink(GOLD),
            );
            let entries = t
                .tx_log
                .iter()
                .rev()
                .map(|l| display_text(&l.summary))
                .collect::<Vec<_>>()
                .join("\n");
            self.f.render_widget(
                ratatui::widgets::Paragraph::new(entries)
                    .style(ink(FG))
                    .wrap(ratatui::widgets::Wrap { trim: false })
                    .scroll((app.dialog_scroll, 0)),
                Rect::new(x, y + 7, w, b.height - 14),
            );
        } else if t.editor.dirty() {
            self.file_diff(
                Rect::new(x, y + 3, w, b.height - 7),
                t.editor.original(),
                &t.editor.file_text(),
                app.dialog_scroll,
            )
        }
        let status = if app.exporting.is_some() {
            "Export in progress"
        } else if app.clipboard.is_some() {
            "Clipboard transfer"
        } else if app.project.busy() {
            "Project job in progress"
        } else if app.recovery.job.is_some() {
            "Updating recovery copies…"
        } else if app.connections.saving_stars.is_some() {
            "Saving favorites…"
        } else if !plan.message.is_empty() {
            &plan.message
        } else if t.editor.dirty() && app.live() && !app.keeping(t) {
            "Keep stores plain text locally · Cleaned on startup after 7 days"
        } else {
            &app.recovery.message
        };
        self.put(x, end - 7, w, &display_text(status), ink(GOLD));
        if app.agents.active() {
            self.put(x, end - 6, w - 12, &app.agents.closing_status(), ink(GOLD));
            self.button(x + w - 11, end - 6, " E Agents ", ink(CYAN), Agents)
        }
        if t.editor.dirty() {
            self.button(x, end - 5, " S Save ", ink(CYAN), Save);
            self.button(x + 9, end - 5, " D Discard ", ink(CYAN), X::Discard);
            if app.live() {
                self.button(x + 21, end - 5, " K Keep local draft ", ink(CYAN), X::Keep)
            }
        }
        self.button(x + 42, end - 5, " A Save all ", ink(CYAN), SaveAll);
        if t.query.transaction {
            self.button(
                x,
                end - 3,
                " F12 Review transaction ",
                ink(GOLD),
                Transactions,
            )
        }
        if t.query_running() {
            self.button(x + 26, end - 3, " F6 Cancel query ", ink(GOLD), Cancel)
        }
        if busy {
            self.button(
                x,
                end - 1,
                if plan.waiting {
                    " W Stop waiting "
                } else if quit {
                    " W Wait and exit "
                } else {
                    " W Wait and close "
                },
                selected(),
                X::Wait,
            )
        } else if !tx {
            if !quit || !app.agents.active() {
                self.button(x, end - 1, " C Finish choices ", selected(), X::Finish);
            }
            self.button(
                x + 20,
                end - 1,
                if quit && app.agents.active() {
                    " y Discard remaining, disconnect and quit "
                } else if quit {
                    " y Discard remaining and quit "
                } else {
                    " y Discard remaining and close "
                },
                ink(RED),
                Confirm,
            );
        }
    }
}
