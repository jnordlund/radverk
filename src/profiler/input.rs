use super::{Command as C, Form, Panel};
use crate::{
    app::Action::{self, Cancel, ProfilerCommand},
    dialog::input,
};
use crossterm::event::{KeyCode::*, KeyEvent, KeyModifiers as Mods};

impl Panel {
    pub fn paste(&mut self, text: &str) {
        if let Some(field) = self.field() {
            input::paste_text(field, text);
        }
    }

    pub fn key(&mut self, k: KeyEvent, scroll: &mut u16) -> Option<Action> {
        if k.code == F(6) {
            return Some(Cancel);
        }
        if let Some(form) = &self.form {
            if matches!(form, Form::Filter(..)) {
                let cmd = match k.code {
                    F(2) => Some(C::Slow),
                    F(3) => Some(C::Radverk),
                    F(7) => Some(C::Slot),
                    F(8) => Some(C::Save),
                    F(9) => Some(C::Load),
                    _ => None,
                };
                if let Some(cmd) = cmd {
                    return Some(ProfilerCommand(cmd));
                }
            }
            if let Form::Filter(_, i) = form
                && matches!(k.code, Tab | BackTab | Down | Up)
            {
                let back = k.modifiers.contains(Mods::SHIFT) || matches!(k.code, BackTab | Up);
                let next = (*i + if back { 3 } else { 1 }) % 4;
                return Some(ProfilerCommand(C::Field(next)));
            }
            return input::text_key(k, scroll, || self.field());
        }
        let ctrl = k.modifiers.contains(Mods::CONTROL);
        if let Some(review) = &self.review {
            let cmd = match k.code {
                Char('t') if !ctrl => C::Template,
                Char('d') if !ctrl => C::Duration,
                Char('b') if !ctrl => C::Limit,
                Char('f') if !ctrl => C::Filter,
                _ => return input::review_key(k, review.page),
            };
            return Some(ProfilerCommand(cmd));
        }
        if ctrl {
            return input::message_key(k, scroll);
        }
        let count = self.captures.len();
        let cmd = match k.code {
            Char('n') => C::New,
            Char('p' | ' ') => C::Pause,
            Char('m') => C::Minimize,
            F(4) => C::ToggleSql,
            Char('s') => C::Sort,
            Char('h') => C::Summary,
            Char('t') => C::Threshold,
            Char('f' | 'F') => C::Filter,
            Char('x' | 'X') => C::Export,
            Right | Tab => C::Select((self.selected + 1) % count),
            Left | BackTab => C::Select((self.selected + count - 1) % count),
            _ if let Some(delta) =
                input::scroll_delta(k.code, self.captures[self.selected].page) =>
            {
                C::Scroll(delta)
            }
            _ => return input::message_key(k, scroll),
        };
        Some(ProfilerCommand(cmd))
    }
}
