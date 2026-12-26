//! Hold the exact destination and preview until the user approves a write.
use crate::{
    app::{Action, App, Dialog, Pane},
    cell::Applied,
    dialog::input,
    query::ReviewBody,
    workspace::{Job, poll, start},
};
use crossterm::event::{
    KeyCode::{BackTab, Char, Down, Tab, Up},
    KeyEvent, KeyModifiers as Mods,
};
use radverk::{
    db::edit::{CsvMapping, CsvPlan, Input, InputColumn, RowPlan, Table},
    grid::Row,
    storage::{Environment, Profile, Result},
};
use std::{sync::Arc, time::Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    RowField(isize),
    UseRelated,
    ToggleBit,
    ResetAll,
    DefaultValue,
    ToggleNull,
    ClearValue,
}

impl From<Command> for Action {
    fn from(command: Command) -> Self {
        Self::RowCommand(command)
    }
}

#[derive(Clone)]
pub struct Target {
    profile: Profile,
    table: Arc<Table>,
}

impl Target {
    fn capture(app: &App) -> Result<Self> {
        let tab = app.tab();
        Ok(Self {
            profile: app.sources[tab.target].profile.clone(),
            table: tab.write_table()?.clone(),
        })
    }

    pub fn environment(&self) -> Environment {
        self.profile.environment
    }
    pub fn label(&self) -> String {
        let p = &self.profile;
        format!(
            "{} · {} · {} / {} · {}",
            p.environment,
            p.name,
            p.endpoint(),
            p.database,
            self.table.name()
        )
    }
}

pub struct Form {
    pub target: Target,
    pub fields: Vec<InputColumn>,
    pub index: usize,
    pub error: &'static str,
}

impl Form {
    pub fn command(&mut self, command: Command) {
        match command {
            Command::RowField(delta) => self.select(delta),
            Command::UseRelated => {}
            Command::ResetAll => {
                for f in &mut self.fields {
                    f.value = Input::Default
                }
                self.error = "";
            }
            Command::ToggleBit => {
                if let Some(f) = self.fields.get(self.index)
                    && f.label.ends_with(" · bit")
                {
                    let on = matches!(&f.value,Input::Text(s) if s=="1"||s=="true");
                    self.set(Input::Text((!on).to_string()));
                }
            }
            Command::ToggleNull => self.set(Input::Null),
            Command::ClearValue => self.set(Input::Text(String::new())),
            Command::DefaultValue => self.set(Input::Default),
        }
    }

    pub fn key(&mut self, k: KeyEvent, scroll: &mut u16) -> Option<Action> {
        let ctrl = k.modifiers.contains(Mods::CONTROL);
        match k.code {
            Up | Down | Tab | BackTab => {
                let back = matches!(k.code, Up | BackTab) || k.modifiers.contains(Mods::SHIFT);
                Some(Command::RowField(if back { -1 } else { 1 }).into())
            }
            crossterm::event::KeyCode::F(2) => Some(Command::ToggleBit.into()),
            crossterm::event::KeyCode::F(3) => Some(Command::ResetAll.into()),
            Char('d') if ctrl => Some(Command::DefaultValue.into()),
            Char('n') if ctrl => Some(Command::ToggleNull.into()),
            _ => input::text_key(k, scroll, || self.text()),
        }
    }

    pub fn paste(&mut self, text: &str) {
        if text.chars().any(char::is_control) {
            self.error = input::SINGLE_VALUE;
        } else if let Some(field) = self.text() {
            field.push_str(text);
        }
    }

    fn select(&mut self, delta: isize) {
        if !self.fields.is_empty() {
            self.index =
                (self.index as isize + delta).rem_euclid(self.fields.len() as isize) as usize;
            self.error = "";
        }
    }

    fn set(&mut self, value: Input) {
        let Some(f) = self.fields.get_mut(self.index) else {
            return;
        };
        if value == Input::Null && !f.nullable {
            self.error = "This column does not allow NULL.";
            return;
        }
        self.error = "";
        f.value = value;
    }

    fn text(&mut self) -> Option<&mut String> {
        let f = self.fields.get_mut(self.index)?;
        self.error = "";
        if !matches!(f.value, Input::Text(_)) {
            f.value = Input::Text(String::new());
        }
        match &mut f.value {
            Input::Text(s) => Some(s),
            _ => None,
        }
    }
}

pub(super) enum CsvStep {
    Review(Box<Review>),
    Map(CsvMapping),
    Invalid(String, String),
}
pub struct CsvForm {
    pub target: Target,
    pub path: String,
    pub error: String,
    pub mapping: Option<CsvMapping>,
    pub swedish: bool,
    pub errors: String,
    pub index: usize,
    inspect: bool,
    template: Option<bool>,
    pub(super) job: Option<Job<std::result::Result<CsvStep, String>>>,
}

impl CsvForm {
    fn field(&mut self) -> Option<&mut String> {
        if self.job.is_some() || self.mapping.is_some() {
            return None;
        }
        self.error.clear();
        self.errors.clear();
        Some(&mut self.path)
    }

    pub fn key(&mut self, k: KeyEvent, scroll: &mut u16) -> Option<Action> {
        use crossterm::event::KeyCode::{F, Left, Right};
        if self.job.is_some() {
            return input::message_key(k, scroll);
        }
        use crate::csv_create::Command as C;
        let mapped = self.mapping.is_some();
        let c = match k.code {
            F(2) => C::Map,
            F(6) => C::Swedish,
            F(8) if !self.errors.is_empty() => C::CopyErrors,
            Up | Down if mapped => C::Move(if k.code == Up { -1 } else { 1 }),
            Left | Right if mapped => C::Destination(k.code == Right),
            F(3) | F(4) if mapped => C::Template(k.code == F(3)),
            Char('x') if mapped => C::Toggle,
            _ => return input::text_key(k, scroll, || self.field()),
        };
        Some(Action::CsvCommand(c))
    }

    pub fn paste(&mut self, text: &str) {
        if text.chars().any(char::is_control) {
            self.error = "Paste a single path.".into();
        } else if let Some(field) = self.field() {
            field.push_str(text);
        }
    }
}

pub enum Change {
    Insert {
        plan: RowPlan,
        fields: Vec<InputColumn>,
        index: usize,
    },
    Delete(RowPlan, Arc<Row>),
    Import(CsvPlan),
}

pub struct Review {
    target: Target,
    pub change: Change,
    pub body: ReviewBody,
}

impl Review {
    fn new(target: Target, change: Change) -> Self {
        let text = match &change {
            Change::Insert { plan: p, .. } | Change::Delete(p, _) => p.review(),
            Change::Import(p) => p.review(),
        };
        let body = ReviewBody::new(&target.label(), text);
        Self {
            target,
            change,
            body,
        }
    }
}

impl App {
    pub fn import_csv(&mut self) {
        let target = Target::capture(self).and_then(|target| {
            if target.table.can_insert() {
                Ok(target)
            } else {
                Err("CSV insert unavailable.".into())
            }
        });
        match target {
            Err(e) => self.notice = e.into(),
            Ok(target) => {
                self.focus(Pane::Results);
                self.dialog = Some(Dialog::Csv(Box::new(CsvForm {
                    target,
                    path: String::new(),
                    mapping: None,
                    swedish: false,
                    errors: String::new(),
                    index: 0,
                    inspect: false,
                    template: None,
                    error: String::new(),
                    job: None,
                })));
            }
        }
    }

    pub fn append_action(&mut self, a: Action) {
        use crate::csv_create::Command as C;
        let Action::CsvCommand(c) = a else {
            return self.prompt_action(a);
        };
        let Some(Dialog::Csv(f)) = &mut self.dialog else {
            return;
        };
        if f.job.is_some() {
            return;
        }
        if c == C::CopyErrors {
            if !f.errors.is_empty() {
                let report = f.errors.clone();
                self.copy_report(move || report)
            }
            return;
        }
        self.dialog_scroll = 0;
        match c {
            C::Swedish => f.swedish = !f.swedish,
            C::Map => {
                f.mapping = if f.mapping.is_some() {
                    None
                } else {
                    f.inspect = true;
                    return self.prompt_action(Action::Confirm);
                };
            }
            C::Template(save) if f.mapping.is_some() => {
                f.template = Some(save);
                return self.prompt_action(Action::Confirm);
            }
            C::Move(delta) if let Some(m) = &f.mapping => {
                f.index = f
                    .index
                    .saturating_add_signed(delta)
                    .min(m.headers.len() - 1);
                return;
            }
            C::Destination(next) if let Some(m) = &mut f.mapping => {
                let n = m.destinations.len() + 1;
                let old = m.choices[f.index].map_or(0, |i| i + 1);
                m.choices[f.index] = ((old + if next { 1 } else { n - 1 }) % n).checked_sub(1);
            }
            C::Toggle if let Some(m) = &mut f.mapping => m.choices[f.index] = None,
            _ => return,
        }
        f.error.clear();
        f.errors.clear();
    }
    pub fn prepare_csv(&mut self, mut form: Box<CsvForm>) {
        if form.job.is_some() {
            return;
        }
        let path = form.path.clone();
        let target = form.target.clone();
        form.error.clear();
        form.errors.clear();
        let mapping = form.mapping.clone();
        let swedish = form.swedish;
        let inspect = std::mem::take(&mut form.inspect);
        let template = form.template.take();
        form.job = Some(start(move || {
            if let (Some(save), Some(mut m)) = (template, mapping.clone()) {
                let path = radverk::expand_home(path.into())?.with_extension("csv.append.json");
                if save {
                    let names: Vec<_> = m
                        .choices
                        .iter()
                        .map(|idx| idx.map(|j| m.destinations[j].clone()))
                        .collect();
                    crate::settings::write(&path, (&m.headers, names), false)?;
                    return Ok(Err("Saved .csv.append.json beside the file.".into()));
                }
                let (headers, names): (Vec<String>, Vec<Option<String>>) =
                    crate::settings::read(&path)?;
                if headers != m.headers || names.len() != headers.len() {
                    return Ok(Err("Template headers do not match.".into()));
                }
                m.choices = names
                    .iter()
                    .map(|name| {
                        name.as_ref()
                            .map(|n| {
                                m.destinations
                                    .iter()
                                    .position(|d| d == n)
                                    .ok_or("Missing writable destination.")
                            })
                            .transpose()
                    })
                    .collect::<std::result::Result<_, _>>()?;
                return Ok(Ok(CsvStep::Map(m)));
            }
            if inspect {
                return Ok(target.table.csv_mapping(path.into()).map(CsvStep::Map));
            }
            let mut report = String::new();
            Ok(Ok(
                match target.table.check_csv_format(
                    path.into(),
                    mapping.as_ref(),
                    &mut report,
                    swedish,
                ) {
                    Ok(plan) => {
                        CsvStep::Review(Box::new(Review::new(target, Change::Import(plan))))
                    }
                    Err(message) => CsvStep::Invalid(message, report),
                },
            ))
        }));
        self.dialog = Some(Dialog::Csv(form));
    }

    pub fn insert_row(&mut self, duplicate: bool) {
        let result = Target::capture(self).and_then(|target| {
            let fields = if duplicate {
                target.table.copy_inputs(&self.tab().grid)?
            } else {
                target.table.input_columns()?
            };
            Ok(Form {
                target,
                fields,
                index: 0,
                error: "",
            })
        });
        match result {
            Ok(form) => {
                self.focus(Pane::Results);
                self.dialog = Some(Dialog::Insert(Box::new(form)));
            }
            Err(e) => self.notice = e.into(),
        }
    }

    pub fn review_insert(&mut self, mut form: Box<Form>) {
        match form.target.table.insert_row(&form.fields) {
            Ok(plan) => {
                self.dialog = Some(Dialog::RowWrite(Box::new(Review::new(
                    form.target,
                    Change::Insert {
                        plan,
                        fields: form.fields,
                        index: form.index,
                    },
                ))))
            }
            Err((index, e)) => {
                form.error = e;
                form.index = index;
                self.dialog = Some(Dialog::Insert(form));
            }
        }
    }

    fn selected_row(&self) -> Result<&Arc<Row>> {
        let g = &self.tab().grid;
        if g.anchor.is_some() {
            return Err("Select a single cell in the row to delete.".into());
        }
        g.visible
            .get(g.row)
            .map(|&i| &g.rows[i])
            .ok_or("No selected row.".into())
    }

    pub fn delete_row(&mut self) {
        let target = Target::capture(self);
        let (target, row) = match target.and_then(|t| Ok((t, self.selected_row()?.clone()))) {
            Ok(pair) => pair,
            Err(e) => {
                self.notice = e.into();
                return;
            }
        };
        self.focus(Pane::Results);
        // A single row can be as large as the preview. Keep it off the event loop.
        self.dialog = Some(Dialog::PreparingDelete(Some(start(move || {
            let plan = target.table.delete_row(&row)?;
            Ok(Review::new(target, Change::Delete(plan, row)))
        }))));
    }

    pub fn poll_row_review(&mut self) {
        if let Some(Dialog::Csv(form)) = &mut self.dialog
            && let Some(result) = poll(&mut form.job)
        {
            self.dialog_scroll = 0;
            match result {
                Ok(Ok(CsvStep::Invalid(message, report))) => {
                    form.error = message;
                    form.errors = report
                }
                Ok(Ok(CsvStep::Map(m))) => {
                    form.index = 0;
                    form.mapping = Some(m)
                }
                Ok(Ok(CsvStep::Review(review))) => self.dialog = Some(Dialog::RowWrite(review)),
                Ok(Err(e)) => form.error = e,
                Err(e) => form.error = e.into(),
            }
        }
        if let Some(Dialog::PreparingDelete(job)) = &mut self.dialog
            && let Some(result) = poll(job)
        {
            self.dialog = match result {
                Ok(review) => Some(Dialog::RowWrite(Box::new(review))),
                Err(e) => {
                    self.notice = e.into();
                    None
                }
            }
        }
    }

    fn row_review_current(&self, review: &Review) -> bool {
        let tab = self.tab();
        self.sources[tab.target].profile == review.target.profile
            && tab
                .write_table()
                .is_ok_and(|t| Arc::ptr_eq(t, &review.target.table))
            && match &review.change {
                Change::Delete(_, row) => {
                    self.selected_row().is_ok_and(|now| Arc::ptr_eq(now, row))
                }
                _ => true,
            }
    }

    pub fn write_row(&mut self, review: Review) {
        if !self.row_review_current(&review) {
            self.notice = "Target or row changed. Nothing sent.".into();
            return;
        }
        let Review { target, change, .. } = review;
        let login = self.sources[self.tab().target].login;
        let tab = self.active();
        tab.start = Instant::now();
        tab.ms = 0;
        tab.status = match change {
            Change::Insert { .. } => "Inserting…",
            Change::Delete(..) => "Deleting…",
            Change::Import(_) => "Importing CSV…",
        };
        tab.cell.last_update = None;
        tab.cell.pending = Some(start(move || match change {
            Change::Insert { plan, .. } => {
                plan.save(&target.profile, login).map(|_| Applied::Inserted)
            }
            Change::Delete(plan, _) => plan.save(&target.profile, login).map(|_| Applied::Deleted),
            Change::Import(plan) => plan.save(&target.profile, login).map(|_| Applied::Imported),
        }));
    }
}

pub const DISCARD: &str = "Unsaved changes. Press Esc again to discard.";
impl Form {
    pub fn warn_discard(&mut self) -> bool {
        if self.error != DISCARD && self.fields.iter().any(|f| f.value != Input::Default) {
            self.error = DISCARD;
            true
        } else {
            false
        }
    }
}
impl App {
    pub fn template_action(&mut self, action: Action) {
        if action != Action::RowTemplate {
            return self.prompt_action(action);
        }
        let template =
            |sql: &str| format!("-- Review only. Parameter values are not included.\n{sql}");
        // Return to the original form, dropping the approval and the write plan.
        // Only a new review can submit these values.
        let (script, draft) = match self.dialog.take() {
            Some(Dialog::Write(r)) if self.cell_review_current(&r) => {
                (template(r.plan.template()), Some(Dialog::Cell(r.draft)))
            }
            Some(Dialog::RowWrite(r)) if self.row_review_current(&r) => match r.change {
                Change::Insert {
                    plan,
                    fields,
                    index,
                } => (
                    template(plan.template()),
                    Some(Dialog::Insert(Box::new(Form {
                        target: r.target,
                        fields,
                        index,
                        error: "",
                    }))),
                ),
                Change::Delete(plan, _) => (template(plan.template()), None),
                Change::Import(_) => {
                    self.dialog = Some(Dialog::RowWrite(r));
                    return;
                }
            },
            other => {
                self.dialog = other;
                self.notice = "Target or row changed. No template created.".into();
                return;
            }
        };
        let mut tab = self.blank(self.tab().target, "Row SQL", &script);
        tab.editor.original.clear();
        self.tabs.push(tab);
        self.dialog_scroll = 0;
        self.dialog = draft;
        if self.dialog.is_some() {
            self.notice = "Template copied to Row SQL · Draft kept".into();
            return;
        }
        self.current = self.tabs.len() - 1;
        self.tab_cursor = self.current;
        self.focus(Pane::Editor);
        self.notice = "Parameterized template · Not executed or saved".into();
    }
}
