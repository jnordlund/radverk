//! Actions on the browsed sidebar row. Only explicit commands activate a target.
mod favorites;
mod objects;
mod tabs;
use crate::{
    app::{
        Action::{self, *},
        App, Dialog, Pane,
    },
    workspace::Catalog,
};
use Command as C;
use crossterm::event::{KeyCode::*, KeyEvent, KeyModifiers as Mods};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Star,
    Test,
    EditProfile,
    Certificate,
    Password,
    Account,
    BrowseDatabases,
    TabInfo,
    PinTab,
    Rename,
    MoveTab(isize),
    NewHere,
    Duplicate,
    FindTab,
    TabSaveAs,
    SaveLibrary,
    CompareSql,
    Retarget,
    CloseOthers,
    CloseRight,
    CloseSaved,
    Details,
    NewSelect,
    InsertName,
    CopyName,
    Relationships,
    Join,
    FavoriteObject,
    AskAgent,
    Step(isize),
    Pan(isize),
    Pick(usize),
    InsertColumn,
    CopyColumn,
}

pub enum Mode {
    Rename,
    Read,
    Columns(usize),
    Reveal,
    Join(usize),
    Compare,
    Targets,
    Change(usize),
    Close,
}

pub struct Panel {
    pub title: String,
    pub lines: Vec<String>,
    pub mode: Mode,
    pub selected: usize,
    pub offset: usize,
    pub input: String,
    pub indices: Vec<usize>,
    catalog: Option<(usize, Catalog)>,
    tab: uuid::Uuid,
    tabs: Vec<(uuid::Uuid, uuid::Uuid, u64)>,
}

impl Panel {
    pub fn key(&mut self, k: KeyEvent) -> Option<Action> {
        if matches!(self.mode, Mode::Rename) {
            match k.code {
                Backspace => {
                    self.input.pop();
                }
                Char('u') if k.modifiers == Mods::CONTROL => self.input.clear(),
                Char(c) if (k.modifiers - Mods::SHIFT).is_empty() => self.paste(&c.to_string()),
                Esc => return Some(Dismiss),
                Enter => return Some(Confirm),
                _ => {}
            }
            return None;
        }
        Some(match k.code {
            Esc => Dismiss,
            Enter => Confirm,
            Up | BackTab => Sidebar(C::Step(-1)),
            Down | Tab => Sidebar(C::Step(1)),
            PageUp => Sidebar(C::Step(-8)),
            PageDown => Sidebar(C::Step(8)),
            Left | Right => Sidebar(C::Pan(if k.code == Left { -16 } else { 16 })),
            Home => Sidebar(C::Step(isize::MIN)),
            End => Sidebar(C::Step(isize::MAX)),
            Char('y') if matches!(self.mode, Mode::Columns(_)) => Sidebar(C::CopyColumn),
            Char('i') if matches!(self.mode, Mode::Columns(_)) => Sidebar(C::InsertColumn),
            _ => return None,
        })
    }

    pub fn paste(&mut self, text: &str) {
        if matches!(self.mode, Mode::Rename)
            && !text.chars().any(char::is_control)
            && self.input.len() + text.len() <= 256
        {
            self.input.push_str(text);
        }
    }
}

impl App {
    fn tab_revisions(&self) -> Vec<(uuid::Uuid, uuid::Uuid, u64)> {
        self.tabs
            .iter()
            .map(|t| (t.id, t.editor.document_id, t.editor.revision))
            .collect()
    }
    fn show_sidebar(
        &mut self,
        title: impl Into<String>,
        mode: Mode,
        lines: Vec<String>,
        indices: Vec<usize>,
    ) {
        let catalog = matches!(mode, Mode::Columns(_) | Mode::Reveal | Mode::Join(_))
            .then(|| (self.target, self.sources[self.target].catalog.clone()));
        let tab = self.tabs[self.tab_cursor].id;
        self.dialog = Some(Dialog::Sidebar(Box::new(Panel {
            title: title.into(),
            mode,
            lines,
            indices,
            selected: 0,
            offset: 0,
            tabs: self.tab_revisions(),
            input: String::new(),
            catalog,
            tab,
        })));
    }

    pub fn sidebar_modal(&mut self, action: Action) {
        let Some(Dialog::Sidebar(p)) = &mut self.dialog else {
            return;
        };
        match action {
            Dismiss => {
                self.dialog = None;
                return;
            }
            Sidebar(C::Pan(d)) => {
                let max = p
                    .lines
                    .get(p.selected)
                    .map_or(0, |s| s.chars().count())
                    .max(p.title.chars().count());
                p.offset = p
                    .offset
                    .saturating_add_signed(d)
                    .min(max.saturating_sub(16));
                return;
            }
            Sidebar(C::Step(d)) => {
                p.offset = 0;
                p.selected = p
                    .selected
                    .saturating_add_signed(d)
                    .min(p.lines.len().saturating_sub(1));
                return;
            }
            Sidebar(C::Pick(i)) if i < p.lines.len() => {
                p.selected = i;
                p.offset = 0;
                return;
            }
            Confirm | Sidebar(C::InsertColumn | C::CopyColumn) => {}
            _ => return,
        }
        let Some(Dialog::Sidebar(p)) = self.dialog.take() else {
            return;
        };
        if p.tabs != self.tab_revisions() || self.tabs[self.tab_cursor].id != p.tab {
            self.notice = "Queries changed. Review the selection again.".into();
            return;
        }
        if let Some((i, cat)) = &p.catalog {
            if self.target != *i
                || self.sources[*i].retired
                || !Arc::ptr_eq(cat, &self.sources[*i].catalog)
            {
                self.notice = "Catalog changed. Select the object again.".into();
                return;
            }
            self.object_choice(&p, action);
        } else {
            self.tab_choice(&p);
        }
    }

    pub fn sidebar(&mut self, cmd: C) {
        match cmd {
            C::Star
            | C::Test
            | C::EditProfile
            | C::BrowseDatabases
            | C::Certificate
            | C::Password
            | C::Account => {
                let Some(s) = self
                    .sources
                    .get(self.target)
                    .filter(|s| !s.retired && self.connections.group.is_none())
                else {
                    return;
                };
                if (cmd == C::Password && !s.profile.uses_password())
                    || (cmd == C::Account && s.profile.uses_password())
                {
                    return;
                }
                if cmd == C::Password {
                    let profile = s.profile.clone();
                    if self.prompt_password(self.target, Some(Sidebar(cmd))) {
                        return;
                    }
                    self.dialog = Some(Dialog::ChangePassword(Box::new(
                        crate::change_password::Change::new(
                            profile,
                            "Change the password for this SQL login.",
                            None,
                        ),
                    )));
                } else if cmd == C::Account && !s.profile.uses_password() {
                    self.dialog = Some(Dialog::Identity(Box::new(crate::identity::Panel::new(
                        self,
                    ))));
                } else if cmd == C::Star {
                    self.star_profile(s.profile.id.clone());
                } else if cmd == C::BrowseDatabases {
                    if self.databases.is_some() {
                        self.focus(Pane::Objects);
                    } else {
                        self.act(ListDatabases);
                    }
                } else {
                    use crate::profiles::{Command, Panel};
                    let mut panel = Panel::open();
                    panel.requested = Some((
                        s.profile.clone(),
                        if cmd == C::Certificate {
                            Command::InspectPin
                        } else if cmd == C::Test {
                            Command::Test
                        } else {
                            Command::Edit
                        },
                    ));
                    self.dialog = Some(Dialog::Profiles(Box::new(panel)));
                }
            }
            C::Details
            | C::NewSelect
            | C::InsertName
            | C::CopyName
            | C::Relationships
            | C::Join
            | C::FavoriteObject
            | C::AskAgent => self.object_command(cmd),
            _ => self.tab_command(cmd),
        }
    }
}
