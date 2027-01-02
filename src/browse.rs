//! Navigation is scoped to one preview tab, independent of the selected connection.
use crate::{
    app::{Action, App, Dialog, Pane, Status, Tab},
    dialog::input,
    editor::Editor,
    workspace::{Job, Source, poll, start},
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers as Mods};
use radverk::db::{
    self, Object,
    browse::{Filter, Operator, Page, SIZE, SortKey},
    edit::Loaded,
};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    CycleChoice(bool),
    FilterOperator(Operator),
    SortDirection(bool),
    PickRule(usize),
    StepRule(bool),
    AddFilter,
    RemoveRule,
    ClearRules,
}

impl From<Command> for Action {
    fn from(command: Command) -> Self {
        Self::RuleCommand(command)
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Purpose {
    Reload,
    Navigate,
    AfterWrite(&'static str),
}

pub struct Pending {
    job: Option<Job<(Loaded, Box<db::execution::Origin>)>>,
    document: uuid::Uuid,
    revision: u64,
    purpose: Purpose,
}

pub enum Rule {
    Filter(Filter),
    Sort(SortKey),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Save,
    Remove,
    Clear,
}

pub struct Draft {
    pub rule: Rule,
    pub index: Option<usize>,
    pub error: &'static str,
}

impl Draft {
    pub fn key(&mut self, k: KeyEvent, scroll: &mut u16) -> Option<Action> {
        use KeyCode::*;
        let ctrl = k.modifiers.contains(Mods::CONTROL);
        let command = match k.code {
            Tab | BackTab => {
                Command::CycleChoice(k.code == BackTab || k.modifiers.contains(Mods::SHIFT))
            }
            Left | Right if k.modifiers.is_empty() => Command::CycleChoice(k.code == Left),
            Char('r') if ctrl => Command::RemoveRule,
            Char('x') if ctrl => Command::ClearRules,
            Char('n') if ctrl => Command::AddFilter,
            Up | Down => Command::StepRule(k.code == Down),
            _ => return input::text_key(k, scroll, || self.field()),
        };
        Some(command.into())
    }

    pub fn paste(&mut self, text: &str) {
        if !self.sorting() && text.chars().any(char::is_control) {
            self.error = input::SINGLE_VALUE;
        } else if let Some(field) = self.field() {
            field.push_str(text);
        }
    }

    fn new(page: &Page, column: &str, sorting: bool) -> Self {
        let index = if sorting {
            page.sorts.iter().position(|s| s.column == column)
        } else {
            page.filters.iter().position(|f| f.column == column)
        };
        Self::select(page, column, sorting, index)
    }

    fn select(page: &Page, column: &str, sorting: bool, index: Option<usize>) -> Self {
        let rule = match (sorting, index) {
            (true, Some(i)) => Rule::Sort(page.sorts[i].clone()),
            (false, Some(i)) => Rule::Filter(page.filters[i].clone()),
            (true, None) => Rule::Sort(SortKey {
                column: column.into(),
                descending: false,
            }),
            (false, None) => Rule::Filter(Filter {
                column: column.into(),
                op: Operator::Equals,
                value: String::new(),
            }),
        };
        Self {
            rule,
            index,
            error: "",
        }
    }

    pub fn sorting(&self) -> bool {
        matches!(self.rule, Rule::Sort(_))
    }

    pub fn count(&self, page: &Page) -> usize {
        if self.sorting() {
            page.sorts.len()
        } else {
            page.filters.len()
        }
    }

    fn cycle(&self, backward: bool) -> Command {
        match &self.rule {
            Rule::Sort(s) => Command::SortDirection(!s.descending),
            Rule::Filter(f) => {
                let ops = Operator::ALL;
                let current = ops.iter().position(|op| *op == f.op).unwrap();
                let delta = if backward { ops.len() - 1 } else { 1 };
                Command::FilterOperator(ops[(current + delta) % ops.len()])
            }
        }
    }

    fn field(&mut self) -> Option<&mut String> {
        if let Rule::Filter(f) = &mut self.rule
            && f.op.needs_value()
        {
            self.error = "";
            Some(&mut f.value)
        } else {
            None
        }
    }

    fn apply(&mut self, page: &mut Page, change: Change) -> Result<(), &'static str> {
        fn update<T: Clone>(rules: &mut Vec<T>, index: Option<usize>, rule: &T, change: Change) {
            match (change, index) {
                (Change::Clear, _) => rules.clear(),
                (Change::Remove, Some(i)) => {
                    rules.remove(i);
                }
                (Change::Save, Some(i)) => rules[i] = rule.clone(),
                (Change::Save, None) => rules.push(rule.clone()),
                _ => unreachable!(),
            }
        }
        if change == Change::Remove && self.index.is_none() {
            return Err("Select a rule to remove.");
        }
        if change == Change::Clear && self.count(page) == 0 {
            return Err("No rules to clear.");
        }
        match &mut self.rule {
            Rule::Filter(f) => {
                if change == Change::Save {
                    f.validate().map_err(radverk::storage::Error::message)?;
                    if !f.op.needs_value() {
                        f.value.clear();
                    }
                }
                update(&mut page.filters, self.index, f, change);
            }
            Rule::Sort(s) => update(&mut page.sorts, self.index, s, change),
        }
        page.offset = 0;
        Ok(())
    }
}

impl Tab {
    pub fn load_preview(&mut self, source: &Source, object: Object) {
        self.last_sql = self.editor.text();
        self.cell.object = Some(object);
        self.read_page(source, Page::default(), Purpose::Reload);
    }

    pub fn read_page(&mut self, source: &Source, page: Page, purpose: Purpose) {
        let Some(object) = self.cell.object.clone() else {
            return;
        };
        let profile = source.profile.clone();
        let login = source.login;
        self.start = Instant::now();
        self.status = Status::Reading;
        self.cell.read_error = None;
        self.read = Some(Pending {
            document: self.editor.document_id,
            revision: self.editor.revision,
            purpose,
            job: Some(start(move || {
                db::edit::read_page(&profile, login, &object, page)
            })),
        });
    }

    pub fn poll_page(&mut self) -> Option<&'static str> {
        let pending = self.read.as_mut()?;
        let result = poll(&mut pending.job)?;
        let purpose = pending.purpose;
        let (mut document, mut revision) = (pending.document, pending.revision);
        self.read = None;
        self.ms = self.start.elapsed().as_millis();
        self.status = Status::TablePreview;
        let (
            Loaded {
                preview: (mut grid, table),
                page,
                sql,
            },
            origin,
        ) = match result {
            Ok(loaded) => loaded,
            Err(error) => {
                self.grid.messages = true;
                self.cell.read_error = Some(error.message());
                if purpose != Purpose::Navigate {
                    self.status = Status::ReadFailed(error.message());
                    self.cell.table = Some(Err("Reload preview before editing.".into()));
                    if matches!(purpose, Purpose::AfterWrite(_)) {
                        self.cell.last_update = Some(Err("Committed. Reload failed.".into()));
                    }
                }
                return Some(error.message());
            }
        };
        // At an exact multiple of 100 the last page is full. Never replace it
        // with an empty result just because Next was requested.
        if page.offset > self.cell.page.offset && grid.rows.is_empty() {
            self.cell.end = true;
            return Some("No more rows. Reload to check for changes.");
        }
        let same_columns = self
            .grid
            .cols
            .iter()
            .map(|c| &c.name)
            .eq(grid.cols.iter().map(|c| &c.name));
        if same_columns {
            grid.inherit_columns(&self.grid);
            if self.cell.page.sorts == page.sorts {
                grid.sort = self.grid.sort;
                grid.secondary.clone_from(&self.grid.secondary);
            }
            grid.filter.clone_from(&self.grid.filter);
            grid.refresh();
            grid.row = 0;
        }
        // Never replace a file, an edited query or a selection. Messages
        // always contains the SQL for the displayed page.
        if self.last_sql != sql
            && self.file.is_none()
            && self.saving.is_none()
            && self.editor.follows_preview(&self.last_sql)
        {
            let catalog = self.editor.catalog.clone();
            self.editor = Editor::new(&sql);
            self.editor.catalog = catalog;
            document = self.editor.document_id;
            revision = self.editor.revision;
        }
        self.query.document = (self.editor.text() == sql).then_some(document);
        self.query.revision = revision;
        self.query.origin = Some(origin);
        self.query.outcome = Some(db::execution::Outcome::Complete);
        self.last_sql = sql;
        self.cell.page = page;
        self.cell.end = grid.rows.len() < SIZE;
        self.cell.table = Some(if self.origin.is_some() {
            Err("Related rows are read only. Open the table from Objects to edit.".into())
        } else {
            table
        });
        self.grid = grid;
        self.query.scroll = 0;
        let message = match purpose {
            Purpose::AfterWrite(message) => Some(message),
            _ => None,
        };
        self.cell.last_update = message.map(Ok);
        message
    }
}

impl App {
    pub fn reload_preview(&mut self) {
        let tab = &mut self.tabs[self.current];
        if tab.preview
            && tab.read.is_none()
            && tab.cell.pending.is_none()
            && tab.cell.object.is_some()
        {
            tab.read_page(
                &self.sources[tab.target],
                tab.cell.page.clone(),
                Purpose::Reload,
            );
            self.focus(Pane::Results);
        }
    }

    pub fn browse(&mut self, action: Action) {
        let tab = &mut self.tabs[self.current];
        if !tab.preview
            || tab.cell.object.is_none()
            || tab.query.lost
            || tab.query.session.is_some()
        {
            self.notice = "Open a table or view from Objects.".into();
            return;
        }
        if tab.status != Status::TablePreview || tab.cell.pending.is_some() || tab.read.is_some() {
            self.notice = "Wait or reload the preview first.".into();
            return;
        }
        let page = match action {
            Action::ServerFilter | Action::ServerSort => {
                let column = &tab.grid.cols[tab.grid.col].name;
                let draft = Draft::new(&tab.cell.page, column, action == Action::ServerSort);
                self.focus(Pane::Results);
                self.dialog = Some(Dialog::Server(Box::new(draft)));
                return;
            }
            Action::Page(forward) => match tab.cell.page.step(forward) {
                Err(msg) => {
                    self.notice = msg.into();
                    return;
                }
                Ok(_) if forward && tab.cell.end => {
                    self.notice = "Already on the last page.".into();
                    return;
                }
                Ok(next) => next,
            },
            _ => return,
        };
        tab.read_page(&self.sources[tab.target], page, Purpose::Navigate);
        self.focus(Pane::Results);
    }

    pub fn rule_command(&mut self, command: Command) {
        let Some(Dialog::Server(d)) = &mut self.dialog else {
            return;
        };
        let tab = &self.tabs[self.current];
        let page = &tab.cell.page;
        let count = d.count(page);
        let command = match command {
            Command::CycleChoice(backward) => d.cycle(backward),
            other => other,
        };
        let index = match command {
            Command::RemoveRule | Command::ClearRules => {
                let change = if command == Command::RemoveRule {
                    Change::Remove
                } else {
                    Change::Clear
                };
                if let Some(Dialog::Server(draft)) = self.dialog.take() {
                    self.apply_rule(draft, change);
                }
                return;
            }
            Command::PickRule(i) if i < count => Some(i),
            Command::StepRule(forward) if count > 0 => Some(match (d.index, forward) {
                (None, true) => 0,
                (None, false) => count - 1,
                (Some(i), true) => (i + 1) % count,
                (Some(i), false) => (i + count - 1) % count,
            }),
            Command::AddFilter if !d.sorting() => None,
            Command::FilterOperator(op) if let Rule::Filter(f) = &mut d.rule => {
                f.op = op;
                d.error = "";
                return;
            }
            Command::SortDirection(desc) if let Rule::Sort(s) = &mut d.rule => {
                s.descending = desc;
                return;
            }
            _ => return,
        };
        **d = Draft::select(page, &tab.grid.cols[tab.grid.col].name, d.sorting(), index);
    }

    pub fn apply_rule(&mut self, mut draft: Box<Draft>, change: Change) {
        let tab = &mut self.tabs[self.current];
        let mut page = tab.cell.page.clone();
        if let Err(error) = draft.apply(&mut page, change) {
            draft.error = error;
            self.dialog = Some(Dialog::Server(draft));
            return;
        }
        tab.read_page(&self.sources[tab.target], page, Purpose::Navigate);
    }
}
