//! Draft schema changes locally. Only the standard query workflow runs SQL.
use crate::{
    app::{Action, App, Dialog, Pane},
    workspace::{Job, poll, start},
};
use crossterm::event::{KeyCode::*, KeyEvent, KeyModifiers};
use radverk::{
    db::{
        self, Kind, Object,
        designer::{Column, Table},
    },
    storage::Profile,
};
use tokio_util::sync::CancellationToken;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    New,
    Load,
    Name,
    Add,
    Edit,
    Remove,
    Duplicate,
    Generate,
    Accept,
    Back,
    Move(isize),
    Select(usize),
    Field(usize),
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Choose,
    Name,
    List,
    Column,
}

pub struct Panel {
    pub stage: Stage,
    pub profile: Profile,
    pub object: Option<Object>,
    pub table: Table,
    pub draft: Column,
    pub selected: usize,
    pub edit: usize,
    pub field: usize,
    pub error: &'static str,
    pub page: usize,
    pub names: [String; 2],
    target: usize,
    job: Option<Job<Table>>,
    stop: CancellationToken,
}

impl Drop for Panel {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

impl App {
    pub fn designer(&mut self) {
        let Some(source) = self
            .sources
            .get(self.target)
            .filter(|s| !s.retired && self.databases.is_none())
        else {
            return;
        };
        let object = source
            .object(self.table)
            .filter(|o| o.kind == Kind::Table)
            .cloned();
        self.dialog = Some(Dialog::Designer(Box::new(Panel {
            stage: Stage::Choose,
            target: self.target,
            profile: source.profile.clone(),
            object,
            table: Table::default(),
            draft: Column::default(),
            selected: 0,
            edit: 0,
            field: 0,
            page: 1,
            error: "",
            names: Default::default(),
            job: None,
            stop: CancellationToken::new(),
        })));
        self.last_click = None;
    }

    pub fn design_action(&mut self, cmd: Command) {
        use Command as C;
        let Some(Dialog::Designer(p)) = &mut self.dialog else {
            return;
        };
        let Some(source) = self
            .sources
            .get(p.target)
            .filter(|s| !s.retired && s.profile == p.profile)
        else {
            self.dialog = None;
            self.notice = "Profile changed. Reopen the designer.".into();
            return;
        };
        if cmd == C::Back && (p.busy() || matches!(p.stage, Stage::Choose | Stage::List)) {
            self.dialog = None;
            return;
        }
        if p.busy() {
            return;
        }
        p.error = "";
        match (p.stage, cmd) {
            (Stage::Choose, C::Load) if let Some(object) = p.object.clone() => {
                let profile = p.profile.clone();
                let login = source.login;
                let stop = p.stop.clone();
                p.job = Some(start(move || {
                    db::read_cancellable(&profile, login, stop, async |client| {
                        db::designer::load(client, &object).await
                    })
                }));
            }
            (Stage::List, C::Generate) => match p.table.script() {
                Ok(script) => {
                    let name = format!(
                        "{} {}",
                        if p.table.existing() {
                            "ALTER"
                        } else {
                            "CREATE"
                        },
                        p.table.qualified()
                    );
                    let target = p.target;
                    self.dialog = None;
                    let mut tab = self.blank(target, &name, &script.sql);
                    tab.designed = true;
                    self.tabs.push(tab);
                    self.current = self.tabs.len() - 1;
                    self.tab_cursor = self.current;
                    self.focus(Pane::Editor);
                    self.notice = if script.risky {
                        "Possible data loss · Not executed"
                    } else {
                        "Script opened · Not executed"
                    }
                    .into();
                }
                Err(e) => p.error = e.message(),
            },
            _ => p.command(cmd),
        }
    }
}

impl Panel {
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }
    pub fn tick(&mut self) {
        if let Some(result) = poll(&mut self.job) {
            match result {
                Ok(table) => {
                    self.table = table;
                    self.stage = Stage::List;
                }
                Err(e) => self.error = e.message(),
            }
        }
    }
    pub fn locked(&self, i: usize) -> bool {
        if self.stage != Stage::Column {
            return false;
        }
        match i {
            0 | 3 => self.table.loaded(self.edit),
            1 | 2 => {
                self.table.loaded(self.edit)
                    && (self.draft.identity || self.draft.primary && self.table.key_locked())
            }
            5 => self.table.key_locked(),
            _ => false,
        }
    }
    fn text(&mut self) -> Option<&mut String> {
        if self.locked(self.field) {
            return None;
        }
        match (self.stage, self.field) {
            (Stage::Name, i) => self.names.get_mut(i),
            (Stage::Column, 0) => Some(&mut self.draft.name),
            (Stage::Column, 1) => Some(&mut self.draft.datatype),
            (Stage::Column, 4) => Some(&mut self.draft.default),
            _ => None,
        }
    }
    pub fn paste(&mut self, s: &str) {
        if let Some(field) = self.text() {
            if s.chars().any(char::is_control) || field.len() + s.len() > 2048 {
                self.error = "Use a single line of up to 2,048 bytes.";
                return;
            }
            field.push_str(s);
            self.error = "";
        }
    }
    pub fn key(&mut self, k: KeyEvent) -> Option<Action> {
        use Command as C;
        let form = matches!(self.stage, Stage::Name | Stage::Column);
        let cmd = match k.code {
            Esc => C::Back,
            F(6) if self.busy() => C::Back,
            _ if self.busy() => return None,
            Tab | Down => C::Move(1),
            BackTab | Up => C::Move(-1),
            Enter if self.stage == Stage::List => C::Edit,
            Enter => C::Accept,
            Char(' ') if self.stage == Stage::Column && matches!(self.field, 2 | 3 | 5) => {
                C::Field(self.field)
            }
            _ if form => {
                match k.code {
                    Char('u') if k.modifiers.contains(KeyModifiers::CONTROL) => {
                        if let Some(text) = self.text() {
                            text.clear();
                            self.error = "";
                        }
                    }
                    Backspace => {
                        if let Some(text) = self.text() {
                            text.pop();
                            self.error = "";
                        }
                    }
                    Char(c) if !k.modifiers.contains(KeyModifiers::CONTROL) => {
                        self.paste(&c.to_string())
                    }
                    _ => {}
                }
                return None;
            }
            Char('n') => C::New,
            Char('e') => C::Load,
            Char('a') => C::Add,
            Char('d') => C::Duplicate,
            Char('t') => C::Name,
            Char('g') => C::Generate,
            Delete => C::Remove,
            Home => C::Move(isize::MIN),
            End => C::Move(isize::MAX),
            PageDown => C::Move(self.page as isize),
            PageUp => C::Move(-(self.page as isize)),
            _ => return None,
        };
        Some(Action::DesignCommand(cmd))
    }

    fn command(&mut self, cmd: Command) {
        use Command as C;
        match (self.stage, cmd) {
            (Stage::Choose, C::New | C::Accept) | (Stage::List, C::Name)
                if !self.table.existing() =>
            {
                self.names = [
                    if self.table.schema.is_empty() {
                        "dbo".into()
                    } else {
                        self.table.schema.clone()
                    },
                    self.table.name.clone(),
                ];
                self.field = 1;
                self.stage = Stage::Name;
            }
            (Stage::Name, C::Accept) => {
                let old = std::mem::replace(&mut self.table.schema, self.names[0].clone());
                let name = std::mem::replace(&mut self.table.name, self.names[1].clone());
                if let Err(e) = self.table.validate_name() {
                    self.table.schema = old;
                    self.table.name = name;
                    self.error = e.message();
                } else {
                    self.stage = Stage::List;
                }
            }
            (Stage::Name, C::Back) => {
                self.stage = if self.table.name.is_empty() {
                    Stage::Choose
                } else {
                    Stage::List
                }
            }
            (Stage::List, C::Duplicate) => {
                let Some(col) = self.table.columns.get(self.selected).filter(|c| !c.dropped) else {
                    return;
                };
                self.draft = Column {
                    datatype: col.datatype.clone(),
                    nullable: col.nullable,
                    ..Default::default()
                };
                self.edit = self.table.columns.len();
                self.field = 0;
                self.stage = Stage::Column;
            }
            (Stage::List, C::Add | C::Edit) => {
                if cmd == C::Add {
                    self.edit = self.table.columns.len();
                    self.draft = Column {
                        nullable: true,
                        ..Default::default()
                    };
                } else if let Some(col) = self.table.columns.get(self.selected) {
                    if col.dropped {
                        self.error = "Restore the column before editing.";
                        return;
                    }
                    if self.table.additive_only && self.table.loaded(self.selected) {
                        self.error = "Dependencies detected. Only new columns can be edited.";
                        return;
                    }
                    self.edit = self.selected;
                    self.draft = col.clone();
                } else {
                    return;
                }
                self.stage = Stage::Column;
                self.field = if self.locked(1) {
                    4
                } else {
                    usize::from(self.locked(0))
                };
            }
            (Stage::List, C::Select(i)) if i < self.table.columns.len() => self.selected = i,
            (Stage::List, C::Move(d)) => {
                self.selected = self
                    .selected
                    .saturating_add_signed(d)
                    .min(self.table.columns.len().saturating_sub(1))
            }
            (Stage::List, C::Remove) => {
                if let Err(e) = self.table.remove(self.selected) {
                    self.error = e.message();
                }
                self.selected = self
                    .selected
                    .min(self.table.columns.len().saturating_sub(1));
            }
            (Stage::Column, C::Back) => self.stage = Stage::List,
            (Stage::Column, C::Accept) => match self.table.store(self.edit, self.draft.clone()) {
                Ok(()) => {
                    self.selected = self.edit;
                    self.stage = Stage::List;
                }
                Err(e) => self.error = e.message(),
            },
            (Stage::Column | Stage::Name, C::Move(delta)) => {
                let n = if self.stage == Stage::Name { 2 } else { 6 };
                loop {
                    self.field = (self.field as isize + delta.signum()).rem_euclid(n) as usize;
                    if !self.locked(self.field) {
                        break;
                    }
                }
            }
            (Stage::Name, C::Field(i)) if i < 2 => self.field = i,
            (Stage::Column, C::Field(i)) if i < 6 && !self.locked(i) => {
                self.field = i;
                match i {
                    2 => self.draft.nullable = !self.draft.nullable,
                    3 => {
                        self.draft.identity = !self.draft.identity;
                        if self.draft.identity {
                            self.draft.nullable = false;
                        }
                    }
                    5 => {
                        self.draft.primary = !self.draft.primary;
                        if self.draft.primary {
                            self.draft.nullable = false;
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}
