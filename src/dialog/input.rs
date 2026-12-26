use crate::app::{
    Action::{self, *},
    App, Dialog,
};
use crossterm::event::{
    Event,
    KeyCode::{self, *},
    KeyEvent, KeyEventKind, KeyModifiers as Mods, MouseButton, MouseEventKind,
};

impl App {
    pub(crate) fn dialog_input(&mut self, event: Event) {
        if let Some(input) = self.dialog.as_ref().and_then(Dialog::input_handler) {
            return input(self, event);
        }
        let action = match event {
            Event::Key(k) => {
                self.last_click = None;
                self.drag = None;
                self.notice.clear();
                self.dialog
                    .as_mut()
                    .and_then(|d| d.key(k, &mut self.dialog_scroll))
            }
            Event::Paste(text) => {
                if let Some(dialog) = &mut self.dialog {
                    dialog.paste(text);
                }
                None
            }
            Event::Mouse(m) => {
                let hit = self.hit(m.column, m.row).map(|(_, action)| action);
                match m.kind {
                    MouseEventKind::Down(MouseButton::Left) => {
                        self.drag = hit.and_then(|a| {
                            matches!(a, ColumnCommand(crate::columns::Command::Select(_)))
                                .then_some((a, m.column, m.row, 0))
                        });
                        hit
                    }
                    MouseEventKind::Up(MouseButton::Left) => {
                        use crate::columns::Command as C;
                        match (self.drag.take(), hit) {
                            (
                                Some((ColumnCommand(C::Select(a)), _, _, _)),
                                Some(ColumnCommand(C::Select(b))),
                            ) if a != b => Some(ColumnCommand(C::DropAt(a, b))),
                            _ => None,
                        }
                    }
                    MouseEventKind::Down(MouseButton::Right) => match hit {
                        Some(ProfileCommand(crate::profiles::Command::Select(i))) => {
                            Some(ProfileCommand(crate::profiles::Command::Menu(i)))
                        }
                        Some(LibraryCommand(crate::library::Command::Pick(i))) => {
                            Some(LibraryCommand(crate::library::Command::Context(i)))
                        }
                        _ => None,
                    },
                    MouseEventKind::ScrollDown | MouseEventKind::ScrollUp => {
                        let delta = if m.kind == MouseEventKind::ScrollUp {
                            -1
                        } else {
                            1
                        };
                        self.dialog
                            .as_mut()
                            .and_then(|d| d.wheel(delta, hit, &mut self.dialog_scroll))
                    }
                    _ => None,
                }
            }
            _ => None,
        };
        if let Some(action) = action {
            self.notice.clear();
            self.dispatch_dialog(action);
        }
    }
}

pub const SINGLE_VALUE: &str = "Paste a single value without tabs or line breaks.";

pub fn paste_text(field: &mut String, text: &str) {
    field.extend(text.chars().filter(|c| !c.is_control()));
}

#[derive(Default)]
pub struct PathInput {
    pub value: String,
    pub rejected: bool,
}

impl PathInput {
    pub fn key(&mut self, k: KeyEvent, scroll: &mut u16) -> Option<Action> {
        text_key(k, scroll, || {
            self.rejected = false;
            Some(&mut self.value)
        })
    }

    pub fn paste(&mut self, text: String) {
        // Filtering a single character can redirect a read or write to another file.
        if text.contains(|c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')) {
            self.rejected = true;
        } else if !text.is_empty() {
            self.rejected = false;
            self.value.push_str(&text);
        }
    }
}

// Looking up a field can clear errors, reset a filter or turn NULL into text.
// Only do it when the keystroke actually edits the field.
pub fn text_key<'a>(
    k: KeyEvent,
    scroll: &mut u16,
    field: impl FnOnce() -> Option<&'a mut String>,
) -> Option<Action> {
    let ctrl = k.modifiers.contains(Mods::CONTROL);
    match k.code {
        Char(c) if !ctrl => field()?.push(c),
        Backspace => {
            field()?.pop();
        }
        Char('u') if ctrl => field()?.clear(),
        _ => return message_key(k, scroll),
    }
    None
}

pub fn message_key(k: KeyEvent, scroll: &mut u16) -> Option<Action> {
    match k.code {
        Esc => Some(Dismiss),
        Enter => Some(Confirm),
        _ => {
            scroll_text(k.code, scroll);
            None
        }
    }
}

fn scroll_text(code: KeyCode, scroll: &mut u16) {
    match code {
        Up | PageUp => *scroll = scroll.saturating_sub(1),
        Down | PageDown => *scroll = scroll.saturating_add(1),
        _ => {}
    }
}

pub fn scroll_delta(code: KeyCode, page: usize) -> Option<isize> {
    Some(match code {
        Up => -1,
        Down => 1,
        PageUp => -(page as isize),
        PageDown => page as isize,
        Home => isize::MIN,
        End => isize::MAX,
        _ => return None,
    })
}

pub fn review_key(k: KeyEvent, page: usize) -> Option<Action> {
    scroll_delta(k.code, page)
        .map(ScrollReview)
        .or_else(|| approval(k))
}

pub fn confirmation_key(k: KeyEvent, scroll: &mut u16) -> Option<Action> {
    scroll_text(k.code, scroll);
    approval(k)
}

pub fn confirms(k: KeyEvent) -> bool {
    k.code == Char('y') && k.kind == KeyEventKind::Press && k.modifiers.is_empty()
}

pub fn approval(k: KeyEvent) -> Option<Action> {
    match k.code {
        Esc | Enter => Some(Dismiss),
        _ if confirms(k) => Some(Confirm),
        _ => None,
    }
}
