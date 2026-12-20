//! Per-result presentation only. Commands address source column indices.
use crate::app::{
    Action::{self, *},
    App, Dialog,
};
use crossterm::event::{KeyCode::*, KeyEvent, KeyModifiers as Mods};

pub const PAGE: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Select(usize),
    Step(isize),
    Toggle(usize),
    Move(bool),
    Pin,
    Reset,
}

pub struct Panel {
    pub column: usize,
    pub message: &'static str,
}

impl Panel {
    pub fn key(&self, key: KeyEvent) -> Option<Action> {
        let cmd = match key.code {
            Esc => return Some(Dismiss),
            Enter => return Some(Confirm),
            Up | BackTab => Command::Step(-1),
            Down | Tab => Command::Step(1),
            PageUp => Command::Step(-(PAGE as isize)),
            PageDown => Command::Step(PAGE as isize),
            Home => Command::Step(isize::MIN),
            End => Command::Step(isize::MAX),
            Left | Right => Command::Move(key.code == Right),
            _ if key.modifiers != Mods::NONE => return None,
            Char(' ') => Command::Toggle(self.column),
            Char('p') => Command::Pin,
            Char('r') => Command::Reset,
            _ => return None,
        };
        Some(ColumnCommand(cmd))
    }
}

impl App {
    pub fn column_action(&mut self, action: Action) {
        let Some(Dialog::Columns(panel)) = &mut self.dialog else {
            return;
        };
        let g = &mut self.tabs[self.current].grid;
        panel.message = "";
        match action {
            Dismiss => self.dialog = None,
            Confirm => {
                if !g.cols[panel.column].hidden && panel.column != g.col {
                    g.select(g.row, panel.column, false);
                }
                self.dialog = None;
            }
            ColumnCommand(command) => match command {
                Command::Select(i) if i < g.cols.len() => panel.column = i,
                Command::Toggle(i) if i < g.cols.len() => {
                    panel.column = i;
                    if let Err(e) = g.toggle_column(i) {
                        panel.message = e.message();
                    }
                }
                Command::Step(d) => {
                    let order = g.columns();
                    let pos = order.iter().position(|&c| c == panel.column).unwrap();
                    panel.column = order[pos.saturating_add_signed(d).min(order.len() - 1)];
                }
                Command::Move(right) => {
                    if let Err(e) = g.move_column(panel.column, right) {
                        panel.message = e.message();
                    }
                }
                Command::Pin => g.toggle_pin(panel.column),
                Command::Reset => g.reset_columns(),
                _ => {}
            },
            _ => {}
        }
    }
}
