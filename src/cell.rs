use crate::{
    app::{Action, App, Dialog, Pane, Tab},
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
                        self.grid.rows[id] = row;
                        self.grid.refresh();
                        if self.cell.page.filters.is_empty() && self.cell.page.sorts.is_empty() {
                            self.status = "Table preview";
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
                self.status = "Reload required";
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
    col: usize,
    pub label: String,
    pub text: String,
    pub null: bool,
    pub error: &'static str,
}

impl Draft {
    pub fn command(&mut self, command: Command) {
        match command {
            Command::ToggleNull => self.null = !self.null,
            Command::ClearValue => {
                self.null = false;
                self.text.clear();
            }
            Command::RowField(_) | Command::DefaultValue => return,
        }
        self.error = "";
    }

    fn field(&mut self) -> &mut String {
        self.null = false;
        self.error = "";
        &mut self.text
    }

    pub fn key(&mut self, k: KeyEvent, scroll: &mut u16) -> Option<Action> {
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
        Ok(Draft {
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
        let text = (!draft.null).then_some(draft.text.as_str());
        let plan = if text.is_some_and(|s| s.len() > 8192) {
            Err("Value exceeds 8192 bytes.".into())
        } else {
            draft.table.plan(&draft.row, draft.col, text)
        };
        self.dialog = Some(match plan {
            Err(e) => {
                draft.error = e.message();
                Dialog::Cell(draft)
            }
            Ok(plan) => Dialog::Write(Box::new(Review { draft, plan })),
        })
    }

    pub fn write_cell(&mut self, review: Review) {
        let Review { draft, plan } = review;
        let tab = self.tab();
        let grid = &tab.grid;
        if !tab
            .editable()
            .is_ok_and(|table| Arc::ptr_eq(table, &draft.table))
            || grid.col != draft.col
            || grid.visible.get(grid.row) != Some(&draft.id)
            || !Arc::ptr_eq(&grid.rows[draft.id], &draft.row)
            || self.sources[tab.target].profile != draft.profile
        {
            self.notice = "Target or cell changed. Nothing sent.".into();
            return;
        }
        let login = self.sources[tab.target].login;
        let tab = self.active();
        tab.start = std::time::Instant::now();
        tab.ms = 0;
        tab.status = "Updating…";
        tab.cell.last_update = None;
        tab.cell.pending = Some(start(move || {
            plan.save(&draft.profile, login)
                .map(|row| Applied::Cell(draft.id, row))
        }));
    }
}
