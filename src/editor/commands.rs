use super::{Editor, Index2, Lines};
use crate::{app::Action, dialog::input};
use crossterm::event::{
    KeyCode::{BackTab, Char, Down, Enter, F, Tab, Up},
    KeyEvent, KeyModifiers as Mods,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Command {
    Menu,
    Timing,
    AgentLock,
    SoftWrap,
    Fold,
    Formatter,
    Find,
    Line,
    Comment,
    Duplicate,
    MoveUp,
    MoveDown,
    Field(bool),
    Next,
    Previous,
    Replace,
    ReplaceAll,
    ReplaceMode,
    AllTabs,
    Scope,
    Case,
    Words,
    Regex,
    Code,
    Role,
    Target,
    History,
    Toggle,
    ToggleTab,
    Pick(usize),
    Scroll(isize),
    Apply,
    Back,
    Go,
    Error(usize),
}

use Command::*;

pub const MENU: &[(Command, &str, &str)] = &[
    (Find, "Ctrl+F", "Find and replace"),
    (Line, "Ctrl+L", "Go to line"),
    (Comment, "Ctrl+K", "Toggle line comments"),
    (Duplicate, "Ctrl+D", "Duplicate lines"),
    (Timing, "", "Auto suggestions"),
    (Formatter, "Shift+F7", "Review SQL formatting and styles"),
    (SoftWrap, "", "Enable soft wrap"),
    (Fold, "", "Fold SQL block"),
    (AgentLock, "", "Lock agent edits for this tab"),
    (MoveUp, "Alt+↑", "Move lines up"),
    (MoveDown, "Alt+↓", "Move lines down"),
];

pub fn menu(tab: &crate::app::Tab) -> impl Iterator<Item = (Command, &'static str, &'static str)> {
    MENU.iter().copied().map(|(command, key, label)| {
        let label = if command == AgentLock && tab.agent_edits_locked {
            "Unlock agent edits for this tab"
        } else if command == SoftWrap && tab.editor.view.wrap {
            "Disable soft wrap"
        } else if command == Fold && tab.editor.view.folded(tab.editor.revision) {
            "Expand SQL block"
        } else {
            label
        };
        (command, key, label)
    })
}

impl Command {
    pub fn shortcut(k: KeyEvent) -> Option<Self> {
        Some(match (k.modifiers, k.code) {
            (Mods::NONE, F(2)) => Menu,
            (Mods::CONTROL, Char('f')) => Find,
            (Mods::CONTROL, Char('h')) => ReplaceMode,
            (m, Char('f' | 'F')) if m == Mods::CONTROL | Mods::SHIFT => AllTabs,
            (Mods::CONTROL, Char('l')) => Line,
            (Mods::CONTROL, Char('k')) => Comment,
            (Mods::CONTROL, Char('d')) => Duplicate,
            (Mods::ALT, Up) => MoveUp,
            (Mods::ALT, Down) => MoveDown,
            _ => return None,
        })
    }
}

pub struct Panel {
    pub mode: Command,
    pub search: Box<super::search::Search>,
    pub find: String,
    pub replacement: String,
    pub second: bool,
    pub choice: usize,
    pub status: String,
}

impl Panel {
    fn field(&mut self) -> Option<&mut String> {
        self.status.clear();
        match self.mode {
            Find if self.second => Some(&mut self.replacement),
            Find | Line => Some(&mut self.find),
            _ => None,
        }
    }

    pub fn paste(&mut self, text: &str) {
        if self.search.review {
            return;
        }
        if text.chars().any(char::is_control) {
            self.status = "Paste a single line without tabs.".into();
        } else if let Some(field) = self.field() {
            field.push_str(text);
            self.refresh();
        }
    }

    pub fn refresh(&mut self) {
        if self.mode == Find {
            self.search.scan(&self.find, &self.replacement);
        }
    }
    pub fn key(&mut self, k: KeyEvent, scroll: &mut u16) -> Option<Action> {
        if self.mode == Find
            && !self.search.review
            && k.modifiers.contains(Mods::CONTROL)
            && matches!(k.code, Char('s' | 'S'))
        {
            self.status = "Not saved · Close Find with Esc, then press Ctrl+S".into();
            return None;
        }
        if k.modifiers.contains(Mods::ALT) && matches!(k.code, Char(_)) {
            self.status = "Unbound Alt key · Press Esc separately".into();
            return None;
        }
        if self.search.review {
            return self.command(k).map(Action::EditorCommand);
        }
        if let Some(command) = self.command(k) {
            return Some(Action::EditorCommand(command));
        }
        let result = input::text_key(k, scroll, || self.field());
        if self.mode == Find && matches!(k.code, Char(_) | crossterm::event::KeyCode::Backspace) {
            self.refresh();
        }
        result
    }

    fn command(&mut self, k: KeyEvent) -> Option<Command> {
        if self.mode == Menu {
            match k.code {
                Up | BackTab => self.choice = (self.choice + MENU.len() - 1) % MENU.len(),
                Down | Tab => self.choice = (self.choice + 1) % MENU.len(),
                Enter => return Some(MENU[self.choice].0),
                _ => return Command::shortcut(k),
            }
            return None;
        }
        if self.mode == Line {
            return (k.code == Enter).then_some(Go);
        }
        if self.search.review {
            return Some(match k.code {
                Up | BackTab => Previous,
                Down | Tab => Next,
                crossterm::event::KeyCode::Left => Scroll(-1),
                crossterm::event::KeyCode::Right => Scroll(1),
                Char(' ') => Toggle,
                F(4) => ToggleTab,
                Enter if k.kind == crossterm::event::KeyEventKind::Press => Apply,
                crossterm::event::KeyCode::Esc => Back,
                _ => return None,
            });
        }
        Some(match k.code {
            F(2) => Scope,
            F(4) => Case,
            F(6) => Words,
            F(7) => Regex,
            F(8) => Code,
            F(9) => Role,
            F(10) => Target,
            F(11) => History,
            Tab | BackTab => Field(!self.second),
            Enter | F(3) if k.modifiers.contains(Mods::SHIFT) => Previous,
            Up => Previous,
            Enter | Down | F(3) => Next,
            Char('r') if k.modifiers.contains(Mods::CONTROL) => Replace,
            Char('t') if k.modifiers.contains(Mods::CONTROL) => ReplaceAll,
            _ => return None,
        })
    }
}

impl crate::app::App {
    pub fn editor_command(&mut self, command: Command) {
        use crate::app::Dialog;
        if matches!(&self.dialog,Some(Dialog::Tools(p)) if p.mode==Find) {
            self.find_action(command);
            return;
        }
        match command {
            Formatter => {
                self.dialog = None;
                self.open_sql_review(false);
            }
            SoftWrap | Fold => {
                self.dialog = None;
                let ed = &mut self.active().editor;
                ed.cancel_choices();
                self.notice = if command == Fold {
                    ed.toggle_fold()
                } else {
                    ed.view.wrap ^= true;
                    if ed.view.wrap {
                        "Soft wrap on"
                    } else {
                        "Soft wrap off"
                    }
                }
                .into();
            }
            AgentLock => {
                self.dialog = None;
                self.agents.cancel_edit();
                let tab = self.active();
                tab.agent_edits_locked = !tab.agent_edits_locked;
                self.notice = if tab.agent_edits_locked {
                    "Agent edits locked for this tab · Read access unchanged"
                } else {
                    "Agent edits unlocked for this tab · Existing permissions apply"
                }
                .into();
            }
            Timing => {
                self.dialog = None;
                let ed = &mut self.active().editor;
                ed.automatic = match ed.automatic {
                    Some(0) => Some(150),
                    Some(150) => Some(350),
                    Some(_) => None,
                    None => Some(0),
                };
                ed.cancel_choices();
                self.notice = format!("Automatic suggestions · {}", ed.timing());
            }
            Field(second) => {
                if let Some(Dialog::Tools(p)) = &mut self.dialog {
                    p.second = second;
                }
            }
            Go => {
                let Some(Dialog::Tools(mut panel)) = self.dialog.take() else {
                    return;
                };
                let editor = &mut self.active().editor;
                if panel.find.parse().is_ok_and(|n| editor.go_to(n)) {
                    return;
                }
                panel.status = format!("Enter a line from 1 to {}", editor.line_count());
                self.dialog = Some(Dialog::Tools(panel));
            }
            Error(line) => {
                let tab = self.tab();
                if tab.editor_changed_since_run() {
                    self.notice = "SQL changed or error line unavailable.".into();
                    return;
                }
                let mut destination = line;
                let mut opened_source = false;
                if let Some(sources) = &tab.query.sources
                    && let Some((file, number)) = sources.location(line)
                {
                    if file != 0 {
                        // Open the reviewed version. Normal save conflict checks
                        // protect edits made on disk since execution.
                        let (path, original) = &sources.includes[file - 1];
                        let mut next = self.file_tab(
                            tab.target,
                            crate::files::Document {
                                path: path.clone(),
                                original: original.clone(),
                            },
                        );
                        next.query.database = tab.query.database.clone();
                        next.sync_catalog(&self.sources[next.target]);
                        self.tabs.push(next);
                        self.current = self.tabs.len() - 1;
                        self.tab_cursor = self.current;
                        opened_source = true;
                        destination = number;
                    } else if tab.query.mode == radverk::db::execution::Mode::Run {
                        destination = number;
                    }
                }
                if self.active().editor.go_to(destination) {
                    self.act(Action::Editor);
                    if opened_source {
                        self.notice = "Source at execution time · File on disk may differ".into();
                    }
                } else {
                    self.notice = "SQL changed or error line unavailable.".into();
                }
            }
            _ => {
                self.dialog = None;
                self.act(Action::Editor);
                let editor = &self.tab().editor;
                if matches!(command, Menu | Line | Find | AllTabs | ReplaceMode) {
                    let search = matches!(command, Find | AllTabs | ReplaceMode);
                    let mut panel = Panel {
                        mode: if search { Find } else { command },
                        search: if search {
                            Box::new(super::search::Search::new(self, command == AllTabs))
                        } else {
                            Box::default()
                        },
                        find: if search {
                            editor
                                .selected()
                                .filter(|s| !s.contains(['\n', '\t']))
                                .unwrap_or_default()
                        } else {
                            String::new()
                        },
                        replacement: String::new(),
                        second: command == ReplaceMode && editor.has_selection(),
                        choice: 0,
                        status: if command == Line {
                            format!(
                                "Line {} of {}",
                                editor.state.cursor.row + 1,
                                editor.line_count()
                            )
                        } else {
                            String::new()
                        },
                    };
                    panel.refresh();
                    self.dialog = Some(Dialog::Tools(panel));
                } else {
                    self.active().editor.edit_lines(command);
                }
            }
        }
    }
}

impl Editor {
    fn line_count(&self) -> usize {
        self.state.lines.len().max(1)
    }

    fn go_to(&mut self, line: usize) -> bool {
        if !(1..=self.line_count()).contains(&line) {
            return false;
        }
        self.set_cursor(Index2::new(line - 1, 0), false);
        true
    }

    pub(super) fn newline(&mut self) {
        let p = self
            .anchor
            .filter(|a| self.offset(*a) < self.offset(self.state.cursor))
            .unwrap_or(self.state.cursor);
        let mut s = String::from(self.endings.newline());
        if let Some(line) = self.state.lines.iter_row().nth(p.row) {
            s.extend(
                line.iter()
                    .take(p.col)
                    .take_while(|c| matches!(c, ' ' | '\t')),
            );
        }
        self.insert(&s);
    }

    fn edit_lines(&mut self, command: Command) {
        let text = self.text();
        let mut lines: Vec<_> = text.split('\n').map(str::to_owned).collect();
        let cursor = self.state.cursor;
        let anchor = self.anchor.unwrap_or(cursor);
        let (a, b) = if self.offset(anchor) <= self.offset(cursor) {
            (anchor, cursor)
        } else {
            (cursor, anchor)
        };
        let start = a.row;
        // A selection ending at column zero excludes the next line.
        let end = b.row + usize::from(b.row == start || b.col != 0);
        let selected = self.has_selection();
        let mut pos = cursor;
        let first = match command {
            Comment => {
                let block = &mut lines[start..end];
                let remove = block
                    .iter()
                    .filter(|l| !l.trim().is_empty())
                    .all(|l| l.trim_start().starts_with("--"))
                    && block.iter().any(|l| !l.trim().is_empty());
                for (i, line) in block.iter_mut().enumerate() {
                    let trim = line.trim_start();
                    if trim.is_empty() && end - start > 1 {
                        continue;
                    }
                    let indent = line.len() - trim.len();
                    let col = line[..indent].chars().count();
                    if remove {
                        let n = if trim.starts_with("-- ") { 3 } else { 2 };
                        line.replace_range(indent..indent + n, "");
                        if start + i == cursor.row && pos.col > col {
                            pos.col = pos.col.saturating_sub(n).max(col);
                        }
                    } else {
                        line.insert_str(indent, "-- ");
                        if start + i == cursor.row && pos.col >= col {
                            pos.col += 3;
                        }
                    }
                }
                start
            }
            Duplicate => {
                lines.splice(end..end, lines[start..end].to_vec());
                end
            }
            MoveUp if start > 0 => {
                lines[start - 1..end].rotate_left(1);
                start - 1
            }
            MoveDown if end < lines.len() => {
                lines[start..=end].rotate_right(1);
                start + 1
            }
            _ => return,
        };
        let new = lines.join("\n");
        if new != text {
            self.capture_change(&text, &new);
            if command != Comment
                && let Some(rows) = self.endings.rows_mut()
            {
                match command {
                    Duplicate => {
                        rows.splice(end..end, rows[start..end].to_vec());
                    }
                    MoveUp => rows[start - 1..end].rotate_left(1),
                    MoveDown => rows[start..=end].rotate_right(1),
                    _ => unreachable!(),
                }
            }
            self.state.lines = Lines::from(new);
        }
        if selected {
            let last = first + end - start - 1;
            let left = Index2::new(first, 0);
            let right = Index2::new(last, lines[last].chars().count());
            let (anchor, pos) = if cursor == b {
                (left, right)
            } else {
                (right, left)
            };
            self.anchor = Some(anchor);
            self.set_cursor(pos, true);
        } else {
            pos.row = first;
            self.set_cursor(pos, false);
        }
    }
}
