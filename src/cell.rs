use crate::{
    app::{Action, App, Dialog, Pane, Status, Tab},
    dialog::input,
    rows::Command,
    workspace::{Job, poll, start},
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers as Mods};
use radverk::{
    db::{
        self, Object,
        edit::{Plan, Table},
    },
    grid::{Row, Value},
    storage::{Profile, Result},
};
use std::sync::Arc;

pub enum Applied {
    Cell(usize, Arc<Row>),
    Inserted,
    Imported,
    Deleted,
}

#[derive(Default)]
pub struct State {
    pub page: db::browse::Page,
    pub end: bool,
    pub read_error: Option<&'static str>,
    pub object: Option<Object>,
    pub table: Option<Result<Arc<Table>>>,
    pub pending: Option<Job<Applied>>,
    pub last_update: Option<Result<&'static str>>,
}

impl State {
    pub fn message(&self) -> &'static str {
        match self.last_update {
            Some(Ok(message)) => message,
            Some(Err(reason)) => reason.message(),
            None => match self.table {
                Some(Err(reason)) => reason.message(),
                _ => "Table preview",
            },
        }
    }
}

impl Tab {
    pub fn poll_cell(&mut self, source: &crate::workspace::Source) -> Option<&'static str> {
        let result = poll(&mut self.cell.pending)?;
        self.ms = self.start.elapsed().as_millis();
        match result {
            Ok(applied) => {
                let message = match applied {
                    Applied::Cell(id, row) => {
                        self.grid.replace_preview_row(id, row);
                        if self.cell.page.filters.is_empty() && self.cell.page.sorts.is_empty() {
                            self.status = Status::TablePreview;
                            self.cell.last_update = Some(Ok("Updated and reloaded one row."));
                            return Some(self.cell.message());
                        }
                        "Updated and reloaded the page."
                    }
                    Applied::Inserted => "Inserted one row. Page reloaded.",
                    Applied::Imported => "CSV imported. Page reloaded.",
                    Applied::Deleted => "Deleted one row. Page reloaded.",
                };
                self.read_page(
                    source,
                    self.cell.page.clone(),
                    crate::browse::Purpose::AfterWrite(message),
                );
                return None;
            }
            Err(e) => {
                self.status = Status::ReloadRequired;
                self.cell.last_update = Some(Err(e));
                self.grid.messages = true;
            }
        }
        Some(self.cell.message())
    }
}

pub struct Draft {
    profile: Profile,
    table: Arc<Table>,
    row: Arc<Row>,
    id: usize,
    origin: usize,
    col: usize,
    columns: Vec<usize>,
    changes: std::collections::BTreeMap<usize, Option<String>>,
    related: Vec<Vec<(usize, String)>>,
    pub label: String,
    pub text: String,
    pub null: bool,
    pub error: &'static str,
}

impl Draft {
    fn load(&mut self, col: usize) {
        self.col = col;
        self.label = self.table.column(col).expect("editable column");
        let value = self
            .changes
            .get(&col)
            .cloned()
            .unwrap_or_else(|| (self.row[col] != Value::Null).then(|| self.row[col].raw()));
        self.null = value.is_none();
        self.text = value.unwrap_or_default();
        self.error = "";
    }

    fn stage(&mut self) -> Result<()> {
        let new = (!self.null).then_some(self.text.as_str());
        let old = &self.row[self.col];
        if (*old == Value::Null && new.is_none())
            || (*old != Value::Null && new == Some(&old.raw()))
        {
            self.changes.remove(&self.col);
            return Ok(());
        }
        if new.is_some_and(|s| s.len() > 8192) {
            return Err("Value exceeds 8192 bytes.".into());
        }
        self.table.plan(&self.row, self.col, new)?;
        self.changes.insert(self.col, new.map(str::to_owned));
        Ok(())
    }

    pub fn bit(&self) -> bool {
        self.table.bit(self.col)
    }
    pub fn warn_discard(&mut self) -> bool {
        let old = &self.row[self.col];
        if self.error != crate::rows::DISCARD
            && (!self.changes.is_empty()
                || self.null != (*old == Value::Null)
                || !self.null && self.text != old.raw())
        {
            self.error = crate::rows::DISCARD;
            true
        } else {
            false
        }
    }
    pub fn summary(&self) -> String {
        let n = self.changes.keys().filter(|&&c| c != self.col).count();
        let related = if self
            .related
            .iter()
            .any(|r| r.iter().any(|(i, _)| *i == self.col))
        {
            " · F4 Related"
        } else {
            ""
        };
        format!("Tab Next · Ctrl+Z Reset{related} · {n} other changes")
    }

    pub fn command(&mut self, command: Command) {
        match command {
            Command::ResetAll => {
                self.changes.clear();
                self.load(self.col)
            }
            Command::ToggleBit => {
                if self.bit() {
                    let on = !self.null && matches!(self.text.as_str(), "1" | "true");
                    self.null = false;
                    self.text = (!on).to_string()
                }
            }
            Command::ToggleNull => self.null = !self.null,
            Command::ClearValue => {
                self.null = false;
                self.text.clear();
            }
            Command::DefaultValue => {
                self.changes.remove(&self.col);
                self.load(self.col);
            }
            Command::UseRelated => {
                let mut options = self
                    .related
                    .iter()
                    .filter(|r| r.iter().any(|(c, _)| *c == self.col));
                let Some(values) = options.next() else {
                    self.error = "Select a related row and show all key columns in both previews.";
                    return;
                };
                if options.next().is_some() {
                    self.error = "Multiple related rows selected. Keep one related preview open.";
                    return;
                }
                for (col, value) in values {
                    if self.row[*col] != Value::Null && self.row[*col].raw() == *value {
                        self.changes.remove(col);
                    } else {
                        self.changes.insert(*col, Some(value.clone()));
                    }
                }
                self.load(self.col);
            }
            Command::RowField(delta) => {
                if let Err(e) = self.stage() {
                    self.error = e.message();
                    return;
                }
                let i = self.columns.iter().position(|c| *c == self.col).unwrap();
                let next = (i as isize + delta).rem_euclid(self.columns.len() as isize) as usize;
                self.load(self.columns[next]);
            }
        }
        self.error = "";
    }

    fn field(&mut self) -> &mut String {
        self.null = false;
        self.error = "";
        &mut self.text
    }

    pub fn key(&mut self, k: KeyEvent, scroll: &mut u16) -> Option<Action> {
        match k.code {
            KeyCode::Tab | KeyCode::BackTab => {
                *scroll = 0;
                return Some(
                    Command::RowField(
                        if k.code == KeyCode::BackTab || k.modifiers.contains(Mods::SHIFT) {
                            -1
                        } else {
                            1
                        },
                    )
                    .into(),
                );
            }
            KeyCode::Char('z') if k.modifiers.contains(Mods::CONTROL) => {
                return Some(Command::DefaultValue.into());
            }
            KeyCode::F(2) => return Some(Command::ToggleBit.into()),
            KeyCode::F(3) => return Some(Command::ResetAll.into()),
            KeyCode::F(4) => return Some(Command::UseRelated.into()),
            _ => {}
        }
        if k.code == KeyCode::Char('n') && k.modifiers.contains(Mods::CONTROL) {
            return Some(Command::ToggleNull.into());
        }
        input::text_key(k, scroll, || Some(self.field()))
    }

    pub fn paste(&mut self, text: &str) {
        if text.chars().any(char::is_control) {
            self.error = input::SINGLE_VALUE;
        } else {
            self.field().push_str(text);
        }
    }

    pub fn destination(&self) -> String {
        let p = &self.profile;
        format!(
            "{} · {} · {} / {}",
            p.environment,
            p.name,
            p.endpoint(),
            p.database
        )
    }
    pub fn old(&self) -> String {
        match &self.row[self.col] {
            Value::Null => "NULL".into(),
            v => format!("{:?}", v.raw()),
        }
    }
}

pub struct Review {
    pub draft: Box<Draft>,
    pub plan: Plan,
}

impl Tab {
    pub fn write_table(&self) -> Result<&Arc<Table>> {
        if !self.preview || self.query.session.is_some() {
            return Err("Read-only grid. Open a table from Objects.".into());
        }
        if self.query.transaction
            || self.cell.pending.is_some()
            || self.read.is_some()
            || self.query.run.is_some()
        {
            return Err("Wait for the current operation.".into());
        }
        if self.grid.messages || self.grid.partial {
            return Err("Select a complete table preview.".into());
        }
        if let Some(Err(reason)) = self.cell.last_update {
            return Err(reason);
        }
        let table = self
            .cell
            .table
            .as_ref()
            .ok_or("Cell editing unavailable in simulation")?
            .as_ref()
            .map_err(|e| *e)?;
        Ok(table)
    }
    pub fn editable(&self) -> Result<&Arc<Table>> {
        let table = self.write_table()?;
        if self.grid.visible.is_empty() {
            return Err("No selected row.".into());
        }
        if self.grid.anchor.is_some() {
            return Err("Select one cell.".into());
        }
        table.column(self.grid.col)?;
        Ok(table)
    }
}

impl App {
    fn draft(&self) -> Result<Draft> {
        let tab = self.tab();
        let table = tab.editable()?.clone();
        let g = &tab.grid;
        let id = g.visible[g.row];
        let row = g.rows[id].clone();
        let col = g.col;
        let null = row[col] == Value::Null;
        let text = if null { String::new() } else { row[col].raw() };
        if text.len() > 8192 || text.chars().any(char::is_control) {
            return Err("Only short, single-line values can be edited.".into());
        }
        let columns: Vec<_> = g
            .order()
            .into_iter()
            .filter(|&i| {
                table.column(i).is_ok() && {
                    let s = row[i].raw();
                    s.len() <= 8192 && !s.chars().any(char::is_control)
                }
            })
            .collect();
        if !columns.contains(&col) {
            return Err("Select a visible column.".into());
        }
        let related = self.related_choices(&columns);
        Ok(Draft {
            origin: col,
            columns,
            changes: Default::default(),
            related,
            profile: self.sources[tab.target].profile.clone(),
            label: table.column(col)?,
            table,
            row,
            id,
            col,
            text,
            null,
            error: "",
        })
    }

    pub fn edit_cell(&mut self) {
        match self.draft() {
            Err(e) => self.notice = e.into(),
            Ok(draft) => {
                self.focus(Pane::Results);
                self.dialog = Some(Dialog::Cell(Box::new(draft)));
            }
        }
    }

    pub fn review_cell(&mut self, mut draft: Box<Draft>) {
        self.dialog_scroll = 0;
        let plan = draft.stage().and_then(|_| {
            let values = draft
                .changes
                .iter()
                .map(|(&i, v)| (i, v.as_deref()))
                .collect::<Vec<_>>();
            draft.table.plan_changes(&draft.row, &values)
        });
        self.dialog = Some(match plan {
            Err(e) => {
                draft.error = e.message();
                Dialog::Cell(draft)
            }
            Ok(plan) => Dialog::Write(Box::new(Review { draft, plan })),
        })
    }

    pub(crate) fn cell_review_current(&self, review: &Review) -> bool {
        let draft = &review.draft;
        let tab = self.tab();
        let grid = &tab.grid;
        tab.editable()
            .is_ok_and(|table| Arc::ptr_eq(table, &draft.table))
            && grid.col == draft.origin
            && grid.visible.get(grid.row) == Some(&draft.id)
            && Arc::ptr_eq(&grid.rows[draft.id], &draft.row)
            && self.sources[tab.target].profile == draft.profile
    }

    pub fn write_cell(&mut self, review: Review) {
        if !self.cell_review_current(&review) {
            self.notice = "Target or cell changed. Nothing sent.".into();
            return;
        }
        let Review { draft, plan } = review;
        let login = self.sources[self.tab().target].login;
        let tab = self.active();
        tab.start = std::time::Instant::now();
        tab.ms = 0;
        tab.status = Status::Updating;
        tab.cell.last_update = None;
        tab.cell.pending = Some(start(move || {
            plan.save(&draft.profile, login)
                .map(|row| Applied::Cell(draft.id, row))
        }));
    }
}
