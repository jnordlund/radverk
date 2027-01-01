mod keyboard;
mod mouse;

use crate::app::{Action::*, App};
use crossterm::event::{
    Event, KeyCode::*, KeyEvent, KeyEventKind, KeyModifiers as Mods, MouseEventKind,
};

impl App {
    pub fn input(&mut self, event: Event) {
        // Local input takes precedence over an outstanding one-shot edit.
        if matches!(event, Event::Key(k) if k.kind != KeyEventKind::Release)
            || matches!(event, Event::Paste(_) | Event::Mouse(_) | Event::Resize(..))
        {
            self.agents.cancel_edit();
            // A late export error must not take over a new interaction.
            if !matches!(event, Event::Resize(..))
                && !matches!(event, Event::Mouse(m) if matches!(m.kind, MouseEventKind::Up(_) | MouseEventKind::Moved))
            {
                self.leave_export();
            }
        }
        match event {
            Event::FocusLost => {
                self.inbox.background = true;
                self.invalidate_controls()
            }
            Event::FocusGained => self.inbox.background = false,
            Event::Resize(..) => {
                self.column_offset = 0;
                self.invalidate_controls();
            }
            Event::Key(k) if k.kind == KeyEventKind::Release => {}
            // The resize prompt obscures every control, including confirmations.
            Event::Key(k) if self.too_small && self.dialog.is_none() => match k.code {
                F(6) => self.act(Cancel),
                Char('q') if !self.editing && k.modifiers.is_empty() => self.act(Quit),
                _ => {}
            },
            _ if self.too_small => {}
            // Key, paste and wheel handlers may change the view directly.
            _ if self.dialog.is_some() => self.update_dialog(|app| app.dialog_input(event)),
            Event::Key(k) => {
                self.last_click = None;
                self.drag = None;
                self.notice.clear();
                // Legacy terminals encode a quick Esc then digit as Alt+digit.
                // Let Escape dismiss a completion or export before navigating.
                if self.editing && k.modifiers == Mods::ALT && matches!(k.code, Char('0'..='5')) {
                    if k.kind == KeyEventKind::Press {
                        self.workspace_key(KeyEvent::new(Esc, Mods::NONE));
                        if !self.editing {
                            self.workspace_key(KeyEvent::new(k.code, Mods::NONE));
                        }
                    }
                    return;
                }
                self.workspace_key(k);
            }
            Event::Mouse(m) => self.mouse(m),
            Event::Paste(text) if self.editing => self.active().editor.insert(&text),
            _ => {}
        }
    }
}
