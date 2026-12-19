mod keyboard;
mod mouse;

use crate::app::{Action::*, App, Dialog};
use crossterm::event::{Event, KeyCode::*, KeyEvent, KeyEventKind};

impl App {
    pub fn input(&mut self, event: Event) {
        if matches!(self.dialog, Some(Dialog::Agents)) && !matches!(event, Event::Resize(..)) {
            if !self.too_small {
                self.agent_input(event);
            }
            return;
        }
        match event {
            Event::Resize(..) => {
                if let Some(dialog) = &mut self.dialog {
                    dialog.invalidate_approval();
                }
                self.column_offset = 0;
                self.hits.clear();
                self.drag = None;
                self.last_click = None
            }
            Event::Key(k) if k.kind == KeyEventKind::Release => {}
            // The resize prompt obscures every control, including confirmations.
            Event::Key(k) if self.too_small && self.dialog.is_none() => match k.code {
                F(6) => self.act(Cancel),
                Char('q') if !self.editing && k.modifiers.is_empty() => self.act(Quit),
                _ => {}
            },
            _ if self.too_small => {}
            Event::Key(k) => self.key(k),
            Event::Mouse(m) => self.mouse(m),
            Event::Paste(text) => match &mut self.dialog {
                Some(dialog) => dialog.paste(text),
                None if self.editing => self.active().editor.insert(&text),
                None => {}
            },
            _ => {}
        }
    }

    fn key(&mut self, k: KeyEvent) {
        self.last_click = None;
        self.drag = None;
        self.notice.clear();
        if let Some(dialog) = &mut self.dialog {
            if let Some(action) = dialog.key(k, &mut self.dialog_scroll) {
                self.act(action);
            }
            return;
        }
        self.workspace_key(k);
    }
}
