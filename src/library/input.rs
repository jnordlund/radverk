use super::{Command as C, Panel, Section, quick};
use crate::app::Action::{self, Confirm, Dismiss, LibraryCommand};
use crossterm::event::{KeyCode::*, KeyEvent, KeyEventKind, KeyModifiers as Mods};

impl Panel {
    pub fn paste(&mut self, text: &str) {
        if text.chars().any(char::is_control) {
            self.message = "Paste a single line.";
        } else if let Some(field) = self.field() {
            field.push_str(text);
        }
    }

    pub fn key(&mut self, k: KeyEvent) -> Option<Action> {
        if self.slot.is_some() {
            return shortcut_key(k);
        }
        let ctrl = k.modifiers.contains(Mods::CONTROL);
        if self.menu.is_some() {
            if self.operation() == Some(super::Op::Delete) && self.edit.is_some() {
                return match k.code {
                    Esc => Some(Dismiss),
                    _ if crate::dialog::input::confirms(k) => {
                        Some(LibraryCommand(C::DeleteConfirmed))
                    }
                    _ => None,
                };
            }
            return match k.code {
                Esc => Some(Dismiss),
                Enter if k.kind == KeyEventKind::Press => Some(Confirm),
                Up => Some(LibraryCommand(C::Move(-1))),
                Down => Some(LibraryCommand(C::Move(1))),
                Char('u') if ctrl => {
                    self.field()?.clear();
                    None
                }
                Char(c) if !ctrl => {
                    self.field()?.push(c);
                    None
                }
                Backspace => {
                    self.field()?.pop();
                    None
                }
                _ => None,
            };
        }
        let command = match k.code {
            Left | Right if !k.modifiers.is_empty() || self.name.is_some() => return None,
            Tab | BackTab | Left | Right => {
                let sections = Section::ALL;
                let i = sections.iter().position(|s| *s == self.section).unwrap();
                let backwards =
                    k.modifiers.contains(Mods::SHIFT) || matches!(k.code, BackTab | Left);
                let step = if backwards { sections.len() - 1 } else { 1 };
                C::Section(sections[(i + step) % sections.len()])
            }
            Up => C::Move(-1),
            Down => C::Move(1),
            Home => C::Move(isize::MIN),
            End => C::Move(isize::MAX),
            PageUp => C::Move(-8),
            PageDown => C::Move(8),
            F(2) => C::Preview,
            F(4) => C::Recent,
            F(9) => C::Install,
            Char('M') if self.name.is_none() => C::More,
            Char('k') if ctrl => C::Shortcuts,
            Char('n') if ctrl => C::Save,
            Char('r') if ctrl => C::Remove,
            Char('o') if ctrl => C::Edit,
            Char('u') if ctrl => C::Clear,
            Char(c) if !ctrl => {
                self.field()?.push(c);
                return None;
            }
            Backspace => {
                self.field()?.pop();
                return None;
            }
            Enter if k.kind == KeyEventKind::Press => return Some(Confirm),
            Esc => return Some(Dismiss),
            _ => return None,
        };
        Some(LibraryCommand(command))
    }
}

fn shortcut_key(k: KeyEvent) -> Option<Action> {
    if k.kind == KeyEventKind::Repeat && !matches!(k.code, Up | Down) {
        return None;
    }
    Some(match k.code {
        F(2) => LibraryCommand(C::Local),
        F(4) => LibraryCommand(C::Always),
        Esc => Dismiss,
        Enter => Confirm,
        Char('r') if k.modifiers.contains(Mods::CONTROL) => LibraryCommand(C::Remove),
        Up => LibraryCommand(C::Move(-1)),
        Down => LibraryCommand(C::Move(1)),
        _ => LibraryCommand(quick::slot(k).map_or(C::Reserved, C::Slot)),
    })
}
