//! Create from CSV is separate from appending rows to a fixed preview.
use crate::{
    app::{Action, App, Dialog},
    workspace::{Job, poll, start},
};
use crossterm::event::{KeyCode::*, KeyEvent, KeyModifiers};
use radverk::{
    db::{
        designer::{Column, Table},
        edit::create::{self, Import, Snapshot},
    },
    storage::Profile,
};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Back,
    Accept,
    Move(isize),
    CycleDelimiter(isize),
    Field(usize),
    Select(usize),
    Review,
    Toggle,
    CopyErrors,
    Template(bool),
    Map,
    Swedish,
    Destination(bool),
    Create,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    File,
    Columns,
    Edit,
    Review,
    Done,
}

enum Outcome {
    Loaded(Arc<Snapshot>, Table),
    Template(Vec<Column>),
    Validated(Import),
    Imported(create::CreateOutcome),
    Invalid(String),
    Rejected(create::ValidationError),
}

pub struct Panel {
    pub stage: Stage,
    pub profile: Profile,
    pub fields: [String; 3],
    pub delimiter: usize,
    pub header: bool,
    pub swedish: bool,
    pub field: usize,
    pub snapshot: Option<Arc<Snapshot>>,
    pub table: Table,
    pub selected: usize,
    pub column: Column,
    pub error: String,
    pub report: String,
    pub cell: Option<(usize, usize)>,
    pub scroll: u16,
    pub review: String,
    pub can_approve: bool,
    pub(crate) approval: crate::dialog::ApprovalPage,
    target: usize,
    job: Option<Job<Outcome>>,
    plan: Option<Import>,
}
pub const DELIMITERS: [(char, &str); 4] = [
    (',', "Comma (,)"),
    (';', "Semicolon (;)"),
    ('\t', "Tab"),
    ('|', "Pipe (|)"),
];

impl App {
    pub fn new_csv(&mut self) {
        let Some(source) = self
            .sources
            .get(self.target)
            .filter(|s| !s.retired && self.databases.is_none())
        else {
            return;
        };
        self.dialog = Some(Dialog::NewCsv(Box::new(Panel {
            stage: Stage::File,
            profile: source.profile.clone(),
            target: self.target,
            fields: [String::new(), "dbo".into(), String::new()],
            delimiter: 0,
            header: true,
            swedish: false,
            field: 0,
            snapshot: None,
            table: Table::default(),
            selected: 0,
            column: Column::default(),
            error: String::new(),
            report: String::new(),
            cell: None,
            scroll: 0,
            review: String::new(),
            can_approve: false,
            approval: Default::default(),
            job: None,
            plan: None,
        })));
        self.last_click = None;
    }
    pub fn csv_action(&mut self, cmd: Command) {
        use Command as C;
        let Some(Dialog::NewCsv(p)) = &mut self.dialog else {
            return;
        };
        if p.busy() && (p.stage == Stage::Review || cmd != C::Back) {
            return;
        }
        let Some(source) = self
            .sources
            .get(p.target)
            .filter(|s| !s.retired && s.profile == p.profile)
        else {
            self.dialog = None;
            self.notice = "Profile changed. Reopen CSV import.".into();
            return;
        };
        if cmd == C::Back && (p.busy() || matches!(p.stage, Stage::File | Stage::Done)) {
            self.dialog = None;
            return;
        }
        if cmd == C::CopyErrors && p.stage == Stage::Columns && !p.report.is_empty() {
            let report = p.report.clone();
            self.copy_report(move || report);
            return;
        }
        if cmd == C::Create
            && p.stage == Stage::Review
            && p.approval.allows(p.scroll)
            && let Some(plan) = p.plan.take()
        {
            p.approval.invalidate();
            let login = source.login;
            let profile = p.profile.clone();
            p.job = Some(start(move || {
                plan.save(&profile, login).map(Outcome::Imported)
            }));
        } else {
            p.command(cmd);
        }
    }

    pub fn poll_csv(&mut self) {
        let Some(Dialog::NewCsv(p)) = &mut self.dialog else {
            return;
        };
        let Some(result) = poll(&mut p.job) else {
            return;
        };
        match result {
            Ok(Outcome::Template(columns)) => {
                p.table.columns = columns;
                p.report.clear();
                p.cell = None;
                p.error = "Loaded template. Check all columns before review.".into();
            }
            Ok(Outcome::Loaded(snapshot, table)) => {
                p.snapshot = Some(snapshot);
                p.table = table;
                p.selected = 0;
                p.stage = Stage::Columns;
            }
            Ok(Outcome::Validated(plan)) => {
                let profile = &p.profile;
                p.review = format!(
                    "{} · {}\n{} / {}\nFile  {}\n\n{}",
                    profile.environment,
                    profile.name,
                    profile.endpoint(),
                    profile.database,
                    format_args!(
                        "{} · {}",
                        p.fields[0],
                        if p.swedish { "Swedish" } else { "Standard" }
                    ),
                    plan.definition()
                );
                p.plan = Some(plan);
                p.scroll = 0;
                p.approval.invalidate();
                p.stage = Stage::Review;
            }
            Ok(Outcome::Rejected(e)) => {
                p.cell = e.cell;
                p.report = e.report;
                if let Some((_, column)) = p.cell {
                    p.selected = column;
                }
                p.error = e.message;
            }
            Ok(Outcome::Invalid(e)) => p.error = e,
            Ok(Outcome::Imported(create::CreateOutcome::NameConflict(pair))) => {
                p.stage = Stage::Columns;
                p.error = if let Some((first, last)) = pair {
                    p.selected = last;
                    format!(
                        "SQL Server treats columns {} and {} as the same name. Rename one.",
                        first + 1,
                        last + 1
                    )
                } else {
                    "Duplicate column names in SQL Server. Rename conflicting columns.".into()
                };
            }
            Ok(Outcome::Imported(create::CreateOutcome::Saved)) => {
                p.stage = Stage::Done;
                let source = &mut self.sources[p.target];
                if source.profile == p.profile {
                    source.job = None;
                    source.refresh();
                    if self.target == p.target {
                        self.table = 0;
                        self.expanded = None;
                        self.last_click = None;
                    }
                }
            }
            Err(e) => {
                p.error = e.into();
                if p.stage == Stage::Review {
                    p.stage = Stage::File;
                    p.field = 0;
                }
            }
        }
    }
}

impl Panel {
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }
    pub fn count(&self) -> usize {
        self.snapshot.as_ref().map_or(0, |s| s.count())
    }
    fn text(&mut self) -> Option<&mut String> {
        match (self.stage, self.field) {
            (Stage::File, i) => self.fields.get_mut(i),
            (Stage::Edit, 0) => Some(&mut self.column.name),
            (Stage::Edit, 1) => Some(&mut self.column.datatype),
            _ => None,
        }
    }
    pub fn paste(&mut self, s: &str) {
        if !self.busy()
            && let Some(text) = self.text()
        {
            if s.chars().any(char::is_control) || s.len() + text.len() > 4096 {
                self.error = "Use a single line of up to 4,096 bytes.".into();
            } else {
                text.push_str(s);
                self.error.clear();
            }
        }
    }
    pub fn key(&mut self, k: KeyEvent) -> Option<Action> {
        use Command as C;
        let cmd = match k.code {
            Esc => C::Back,
            _ if self.busy() => return None,
            F(3) | F(4) if self.stage == Stage::Columns => C::Template(k.code == F(3)),
            F(6) if self.stage == Stage::File => C::Field(5),
            Tab | Down => C::Move(1),
            BackTab | Up => C::Move(-1),
            Left | Right if k.modifiers.is_empty() => {
                let step = if k.code == Left { -1 } else { 1 };
                match self.stage {
                    Stage::File if self.field == 3 => C::CycleDelimiter(step),
                    Stage::Columns => C::Move(step),
                    _ => return None,
                }
            }
            Enter if matches!(self.stage, Stage::Review | Stage::Done) => C::Back,
            Enter => C::Accept,
            Char(' ') if self.text().is_none() => C::Field(self.field),
            _ if matches!(self.stage, Stage::File | Stage::Edit) => {
                match k.code {
                    Char('u') if k.modifiers.contains(KeyModifiers::CONTROL) => {
                        if let Some(s) = self.text() {
                            s.clear();
                            self.error.clear();
                        }
                    }
                    Backspace => {
                        if let Some(s) = self.text() {
                            s.pop();
                            self.error.clear();
                        }
                    }
                    Char(c) if !k.modifiers.contains(KeyModifiers::CONTROL) => {
                        self.paste(&c.to_string())
                    }
                    _ => {}
                }
                return None;
            }
            PageDown => C::Move(8),
            PageUp => C::Move(-8),
            Home => C::Move(isize::MIN),
            End => C::Move(isize::MAX),
            Char('x') => C::Toggle,
            Char('y') if self.stage == Stage::Columns => C::CopyErrors,
            Char('r') => C::Review,
            _ if crate::dialog::input::confirms(k) => C::Create,
            _ => return None,
        };
        Some(Action::CsvCommand(cmd))
    }

    fn cycle_delimiter(&mut self, step: isize) {
        self.field = 3;
        self.delimiter =
            (self.delimiter as isize + step).rem_euclid(DELIMITERS.len() as isize) as usize;
    }

    fn command(&mut self, cmd: Command) {
        use Command as C;
        if matches!(cmd, C::Accept | C::Back | C::Review | C::Toggle) {
            self.report.clear();
            self.cell = None;
        }
        match (self.stage, cmd) {
            (Stage::File | Stage::Edit, C::Move(step)) => {
                let n = if self.stage == Stage::File { 5 } else { 3 };
                self.field = (self.field as isize + step.signum()).rem_euclid(n) as usize;
            }
            (Stage::File, C::CycleDelimiter(step)) => self.cycle_delimiter(step),
            (Stage::File | Stage::Edit, C::Field(i)) => {
                self.field = i;
                match (self.stage, i) {
                    (Stage::File, 3) => self.cycle_delimiter(1),
                    (Stage::File, 5) => {
                        self.swedish = !self.swedish;
                        self.field = 4
                    }
                    (Stage::File, 4) => self.header = !self.header,
                    (Stage::Edit, 2) => self.column.nullable = !self.column.nullable,
                    _ => {}
                }
            }
            (Stage::File, C::Accept) => {
                self.error.clear();
                let [path, schema, name] = self.fields.clone();
                let delim = DELIMITERS[self.delimiter].0;
                let header = self.header;
                let sv = self.swedish;
                self.job = Some(start(move || {
                    Ok(
                        match Snapshot::load_format(path.into(), delim, header, schema, name, sv) {
                            Ok((s, t)) => Outcome::Loaded(s, t),
                            Err(e) => Outcome::Invalid(e),
                        },
                    )
                }));
            }
            (Stage::Columns, C::Move(step)) => {
                self.selected = self
                    .selected
                    .saturating_add_signed(step)
                    .min(self.table.columns.len() - 1)
            }
            (Stage::Columns, C::Select(i)) if i < self.table.columns.len() => self.selected = i,
            (Stage::Columns, C::Template(save)) => {
                let Some(snapshot) = self.snapshot.clone() else {
                    return;
                };
                let format = (DELIMITERS[self.delimiter].0, self.header, self.swedish);
                let path = self.fields[0].clone();
                let columns = self.table.columns.clone();
                self.job = Some(start(move || {
                    type Template = (
                        (char, bool, bool),
                        Vec<String>,
                        Vec<(String, String, bool, bool)>,
                    );
                    let path = radverk::expand_home(path.into())?.with_extension("csv.create.json");
                    if save {
                        let fields: Vec<_> = columns
                            .iter()
                            .map(|c| (&c.name, &c.datatype, c.nullable, c.dropped))
                            .collect();
                        crate::settings::write(&path, (format, &snapshot.headers, fields), false)?;
                        return Ok(Outcome::Invalid(
                            "Saved .csv.create.json beside the file.".into(),
                        ));
                    }
                    let (fmt, headers, fields): Template = crate::settings::read(&path)?;
                    if fmt != format || snapshot.headers != headers || fields.len() != columns.len()
                    {
                        return Err("Template format or headers do not match.".into());
                    }
                    let mut table = Table::default();
                    for (i, (name, datatype, nullable, skip)) in fields.into_iter().enumerate() {
                        create::store(
                            &mut table,
                            i,
                            Column {
                                name,
                                datatype,
                                nullable,
                                ..Default::default()
                            },
                        )?;
                        table.columns[i].dropped = skip;
                    }
                    Ok(Outcome::Template(table.columns))
                }));
            }
            (Stage::Columns, C::Toggle) => {
                let col = &mut self.table.columns[self.selected];
                col.dropped = !col.dropped;
                self.error.clear();
            }
            (Stage::Columns, C::Accept) => {
                if self.table.columns[self.selected].dropped {
                    self.error = "Include this column before editing.".into();
                    return;
                }
                self.column = self.table.columns[self.selected].clone();
                self.field = 0;
                self.error.clear();
                self.stage = Stage::Edit;
            }
            (Stage::Edit, C::Accept) => {
                match create::store(&mut self.table, self.selected, self.column.clone()) {
                    Ok(()) => {
                        self.error.clear();
                        self.stage = Stage::Columns;
                    }
                    Err(e) => self.error = e.into(),
                }
            }
            (Stage::Columns, C::Review) => {
                let Some(snapshot) = self.snapshot.clone() else {
                    return;
                };
                let mut draft = Table::default();
                draft.schema = self.table.schema.clone();
                draft.name = self.table.name.clone();
                draft.columns = self.table.columns.clone();
                self.error.clear();
                self.job = Some(start(move || {
                    Ok(match snapshot.validate(&draft) {
                        Ok(plan) => Outcome::Validated(plan),
                        Err(e) => Outcome::Rejected(e),
                    })
                }));
            }
            (Stage::Review, C::Move(step)) => {
                self.scroll = (self.scroll as usize)
                    .saturating_add_signed(step)
                    .min(u16::MAX as usize) as u16
            }
            (stage, C::Back) => {
                self.error.clear();
                self.approval.invalidate();
                self.plan = None;
                self.field = 0;
                self.stage = if stage == Stage::Columns {
                    Stage::File
                } else {
                    Stage::Columns
                };
            }
            _ => {}
        }
    }
}
