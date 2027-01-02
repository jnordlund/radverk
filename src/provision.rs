mod activity;
mod input;
use crate::{
    app::{Action, App, Dialog, Pane, Status},
    workspace::{Databases, Job, Source, poll, start},
};
pub(crate) use activity::Activity;
use activity::LIMIT;
use radverk::db::provision::progress::{Kind, Update};
use radverk::{
    db::{Database, provision, provision::backup},
    storage::{Profile, Result},
};
use std::{path::PathBuf, sync::mpsc, time::Instant};
use tokio_util::sync::CancellationToken;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    TogglePublishMode,
    PublicationHistory,
    BackupFilename,
    BeforeBackup,
    BeforeCompare,
    ReportFilter,
    ReportSql,
    FullReport,
    InteractiveCompare,
    ToggleDiagnostics,
    AcknowledgeDrop,
    PreviewDrop,
    DropFocus(isize),
    ToggleDisconnect,
    ToggleHistoryCleanup,
    DeleteOptions,
    DatabaseField(bool),
    ScrollActivity(isize),
    ToggleActivity,
    Minimize,
    CopyActivity,
}

impl From<Command> for Action {
    fn from(command: Command) -> Self {
        Self::DatabaseCommand(command)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    Create,
    Import,
    Export,
    Extract,
    Publish,
    Compare,
    Backup,
    Restore,
    Rename,
    Delete,
}

pub const HISTORY_WARNING: radverk::storage::Error = radverk::storage::Error::HistoryWarning;

pub enum Output {
    Done,
    HistoryWarning,
    Deployment(Box<provision::publish::Deployment>),
    Report(crate::document::Document),
}

pub const DROP_CHOICES: [Command; 3] = [
    Command::ToggleDisconnect,
    Command::ToggleHistoryCleanup,
    Command::AcknowledgeDrop,
];

pub enum Inspector {
    Filter(String),
    Sql,
}

pub struct Form {
    pub(crate) inspector: Option<Inspector>,
    pub(crate) sample: Option<Box<crate::containers::Installation>>,
    package: Option<std::sync::Arc<crate::project::build::Artifact>>,
    pub(crate) typed_target: String,
    target_checked: bool,
    pub acknowledged: bool,
    pub drop_focus: usize,
    pub delete: provision::DeleteOptions,
    pub operation: Operation,
    pub profile: Profile,
    pub name: String,
    pub selected: Option<Database>,
    // Frame-local output, consumed by Dialog::finish_frame.
    pub can_approve: bool,
    pub(crate) approval: crate::dialog::ApprovalPage,
    pub diagnostics: radverk::diagnostics::Diagnostics,
    pub preparing: bool,
    pub history: Option<String>,
    history_job: Option<Job<String>>,
    history_cancel: Option<tokio_util::sync::DropGuard>,
    pub file: String,
    pub script: String,
    pub editing_file: bool,
    pub error: &'static str,
    pub state: State,
    pub activity: Option<Activity>,
    pub show_activity: bool,
}

pub enum State {
    Edit,
    Inspecting(Option<Job<backup::Restore>>, Instant),
    Review {
        plan: Plan,
    },
    Running {
        job: Option<Job<Output>>,
        stop: CancellationToken,
        updates: mpsc::Receiver<Update>,
    },
    Report(crate::document::Document),
    Done(Result<()>),
}

pub enum Plan {
    Create(String),
    Import(PathBuf),
    Export(PathBuf),
    Extract(PathBuf),
    PreparePublish(PathBuf),
    Publish(Box<provision::publish::Deployment>),
    Compare(PathBuf, Option<PathBuf>),
    Change(provision::Change),
    Backup(backup::Backup),
    Restore(backup::Restore),
}

impl Form {
    fn new(source: &Source, operation: Operation, selected: Option<Database>) -> Self {
        let name = if matches!(
            operation,
            Operation::Extract
                | Operation::Compare
                | Operation::Export
                | Operation::Backup
                | Operation::Delete
        ) {
            selected.as_ref().unwrap().name.clone()
        } else {
            String::new()
        };
        Self {
            sample: None,
            inspector: None,
            package: None,
            profile: source.profile.clone(),
            delete: provision::DeleteOptions {
                disconnect: operation == Operation::Delete,
                history: operation == Operation::Delete,
            },
            typed_target: String::new(),
            target_checked: false,
            acknowledged: false,
            drop_focus: 2,
            operation,
            name,
            file: String::new(),
            script: String::new(),
            selected,
            can_approve: false,
            approval: Default::default(),
            preparing: false,
            history: None,
            history_job: None,
            history_cancel: None,
            diagnostics: Default::default(),
            editing_file: matches!(
                operation,
                Operation::Import
                    | Operation::Publish
                    | Operation::Extract
                    | Operation::Compare
                    | Operation::Export
                    | Operation::Backup
                    | Operation::Restore
            ),
            error: "",
            state: State::Edit,
            activity: None,
            show_activity: false,
        }
    }

    pub(crate) fn needs_target_check(&self) -> bool {
        self.operation == Operation::Publish
            && self.profile.environment == radverk::storage::Environment::Prod
            && (!self.target_checked || self.typed_target != self.name || self.name.is_empty())
    }

    fn transition(&mut self, state: State) {
        self.typed_target.clear();
        self.target_checked = false;
        self.approval.invalidate();
        self.inspector = None;
        self.state = state;
    }

    pub fn package_operation(&self) -> bool {
        matches!(
            self.operation,
            Operation::Import
                | Operation::Export
                | Operation::Extract
                | Operation::Compare
                | Operation::Publish
        )
    }

    pub fn editing_delete(&self) -> bool {
        self.operation == Operation::Delete && matches!(self.state, State::Edit)
    }

    fn has_two_fields(&self) -> bool {
        matches!(
            self.operation,
            Operation::Import | Operation::Restore | Operation::Compare
        ) || self.operation == Operation::Publish && self.selected.is_none()
    }

    fn field(&mut self) -> Option<&mut String> {
        if self.operation == Operation::Delete || !matches!(self.state, State::Edit) {
            return None;
        }
        self.error = "";
        if self.editing_file {
            Some(&mut self.file)
        } else if self.operation == Operation::Compare {
            Some(&mut self.script)
        } else {
            Some(&mut self.name)
        }
    }

    pub fn can_retry_delete(&self) -> bool {
        self.operation == Operation::Delete
            && matches!(self.state, State::Done(Err(provision::BUSY)))
    }

    fn poll_running(&mut self) -> Option<Result<Output>> {
        let State::Running { job, updates, .. } = &mut self.state else {
            return None;
        };
        // Observe completion before draining the last events.
        let result = poll(job);
        let activity = self.activity.as_mut().unwrap();
        for update in updates.try_iter().take(LIMIT) {
            activity.push(update);
        }
        result
    }
    pub(crate) fn cancel_running(&mut self) {
        if let State::Running { stop, .. } = &self.state
            && !stop.is_cancelled()
        {
            self.activity
                .as_mut()
                .unwrap()
                .push(Update::new(Kind::Warning, "Cancellation requested"));
            stop.cancel();
        }
    }
    pub fn running(&self) -> bool {
        self.history_job.is_some()
            || matches!(self.state, State::Running { .. } | State::Inspecting(..))
    }

    fn review(&self, login: radverk::db::Login) -> Result<State> {
        let file = || -> Result<_> {
            let path = radverk::expand_home(self.file.as_str().into())?;
            let dac = matches!(
                self.operation,
                Operation::Extract | Operation::Compare | Operation::Publish
            );
            let ext = if dac { "dacpac" } else { "bacpac" };
            if !path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case(ext))
            {
                return Err(if dac {
                    "Enter a path ending in .dacpac."
                } else {
                    "Enter a path ending in .bacpac."
                }
                .into());
            }
            std::path::absolute(path)
                .map_err(|e| radverk::storage::Error::io("Cannot resolve package path.", e))
        };
        let plan = match self.operation {
            Operation::Backup => Plan::Backup(backup::Backup::new(
                self.selected.as_ref().unwrap(),
                &self.file,
            )?),
            Operation::Restore => {
                let sample = self.sample.clone();
                if sample.is_some() && (!self.file.starts_with('/') || self.name.is_empty()) {
                    return Err("Enter an absolute container path and a new database name.".into());
                }
                let request = backup::RestoreRequest::new(&self.name, &self.file)?;
                let profile = self.profile.clone();
                return Ok(State::Inspecting(
                    Some(start(move || {
                        if let Some(target) = &sample {
                            target.verify()?
                        }
                        let restore = request.inspect(profile, login)?;
                        if sample.is_some() {
                            crate::containers::Installation::check_backup(
                                restore.source_database(),
                            )?
                        }
                        Ok(restore)
                    })),
                    Instant::now(),
                ));
            }
            Operation::Create => Plan::Create(provision::create_sql(&self.name)?),
            Operation::Import => {
                provision::validate_name(&self.name)?;
                Plan::Import(file()?)
            }
            Operation::Export => Plan::Export(file()?),
            Operation::Extract => Plan::Extract(file()?),
            Operation::Publish => {
                if self.name.is_empty() {
                    return Err("Enter a new database name or choose Update selected.".into());
                }
                Plan::PreparePublish(file()?)
            }
            Operation::Compare => {
                let script = if self.script.is_empty() {
                    None
                } else {
                    let path = radverk::expand_home(self.script.as_str().into())?;
                    if !path
                        .extension()
                        .is_some_and(|s| s.eq_ignore_ascii_case("sql"))
                    {
                        return Err("Choose a new .sql file or leave Save SQL empty.".into());
                    }
                    Some(std::path::absolute(path).map_err(|_| "Cannot resolve script path.")?)
                };
                Plan::Compare(file()?, script)
            }
            Operation::Rename => Plan::Change(provision::Change::rename(
                self.selected.as_ref().unwrap(),
                &self.name,
            )?),
            Operation::Delete => Plan::Change(provision::Change::delete(
                self.selected.as_ref().unwrap(),
                &self.name,
                self.delete,
            )?),
        };
        Ok(State::Review { plan })
    }

    fn submit(&mut self, source: &Source, selected: Option<&Database>) {
        self.approval.invalidate();
        let State::Review { plan } = std::mem::replace(
            &mut self.state,
            State::Done(Err("Target changed. Start again.".into())),
        ) else {
            return;
        };
        if (matches!(plan, Plan::Publish(_)) && self.needs_target_check())
            || (self.sample.is_some() && source.retired)
            || self.profile != source.profile
            || self
                .selected
                .as_ref()
                .is_some_and(|db| Some(db) != selected)
        {
            return;
        }
        let p = self.profile.clone();
        let name = self.name.clone();
        let login = source.login;
        self.preparing = matches!(plan, Plan::PreparePublish(_));
        let database = self.selected.clone();
        self.activity = Some(Activity::new(match self.operation {
            Operation::Publish if self.preparing => "Preparing deployment report…",
            Operation::Publish => "Rechecking package and target…",
            Operation::Create => "Creating database…",
            Operation::Backup => "Connecting for backup…",
            Operation::Restore => "Checking backup and target…",
            Operation::Rename => "Renaming database…",
            Operation::Delete => "Deleting database…",
            Operation::Import => "Starting import…",
            Operation::Extract | Operation::Export => "Starting export…",
            Operation::Compare => "Starting comparison…",
        }));
        self.show_activity = true;
        let (tx, updates) = mpsc::sync_channel(LIMIT);
        let stop = CancellationToken::new();
        let cancel = stop.clone();
        let package = self.package.clone();
        let diagnostics = self.diagnostics.clone();
        let sample = self.sample.clone();
        let job = start(move || {
            if let Some(target) = sample {
                target.verify()?
            }
            if let Some(package) = package {
                package.check()?;
            }
            let package_progress = provision::PackageProgress {
                progress: tx.clone(),
                diagnostics,
            };
            match plan {
                Plan::PreparePublish(file) => {
                    let deployment = provision::publish::Deployment::review(
                        p,
                        name,
                        database,
                        file,
                        cancel,
                        package_progress,
                    )?;
                    return Ok(Output::Deployment(Box::new(deployment)));
                }
                Plan::Publish(deployment) => deployment.publish(cancel, package_progress),
                Plan::Compare(path, script) => {
                    let mut report = provision::compare(
                        &p,
                        script.as_deref(),
                        &name,
                        &path,
                        cancel,
                        package_progress,
                    )?;
                    if script.is_some() {
                        report.insert_str(0, "SQL script saved. Review before use.\n");
                    }
                    return Ok(Output::Report(crate::document::Document::plain(
                        &report,
                        crate::query::REVIEW_WIDTH,
                        crate::document::Format::Value,
                    )));
                }
                Plan::Extract(path) => {
                    provision::extract(&p, &name, &path, cancel, package_progress)
                }
                Plan::Change(change) => {
                    return change.execute(p, login, &tx).map(|outcome| match outcome {
                        provision::ChangeOutcome::Complete => Output::Done,
                        provision::ChangeOutcome::HistoryUnconfirmed => Output::HistoryWarning,
                    });
                }
                Plan::Backup(plan) => plan.run(p, login, cancel, tx),
                Plan::Restore(plan) => plan.run(p, login, cancel, tx),
                Plan::Export(path) => provision::export(&p, &name, &path, cancel, package_progress),
                Plan::Import(path) => provision::import(&p, &name, &path, cancel, package_progress),
                Plan::Create(_) => provision::create(p, login, &name),
            }
            .map(|()| Output::Done)
        });
        self.transition(State::Running {
            job: Some(job),
            stop,
            updates,
        });
    }
}

impl App {
    pub fn review_project(
        &mut self,
        package: std::sync::Arc<crate::project::build::Artifact>,
        db: Database,
    ) {
        let source = &self.sources[self.target];
        let mut form = Form::new(source, Operation::Publish, Some(db.clone()));
        form.name = db.name.clone();
        form.file = package.path.to_string_lossy().into_owned();
        form.transition(State::Review {
            plan: Plan::PreparePublish(package.path.clone()),
        });
        form.package = Some(package);
        form.submit(source, Some(&db));
        self.dialog_scroll = 0;
        self.dialog = Some(Dialog::Database(Box::new(form)));
        self.focus(Pane::Objects);
    }
    pub fn resume_bacpac(&mut self) {
        if let Some(form) = self.bacpac.take() {
            self.dialog_scroll = 0;
            self.dialog = Some(Dialog::Database(form));
        }
    }

    pub fn poll_bacpac(&mut self) {
        let Some(form) = &mut self.bacpac else { return };
        if let Some(result) = form.poll_running() {
            let status = result.map(|_| ());
            form.activity
                .as_mut()
                .unwrap()
                .finish(status.map_err(|e| e.message()));
            form.transition(State::Done(status));
            self.notice = if status.is_err() {
                "BACPAC stopped · Check for partial output"
            } else {
                "BACPAC completed · Review activity"
            }
            .into();
            if form.operation == Operation::Import
                && self.databases.is_some()
                && self
                    .sources
                    .get(self.target)
                    .is_some_and(|s| s.profile == form.profile && !s.retired)
            {
                self.databases = Some(Databases::load(&self.sources[self.target]));
            }
        }
    }
    pub(crate) fn begin_sample(&mut self, sample: crate::containers::Installation) {
        let mut form = Form::new(&self.sources[self.target], Operation::Restore, None);
        form.sample = Some(Box::new(sample));
        form.name = "AdventureWorks".into();
        self.dialog = Some(Dialog::Database(Box::new(form)));
        self.last_click = None;
        self.dialog_scroll = 0;
    }
    pub fn begin_database(&mut self, action: Action) {
        if self.bacpac.is_some() {
            self.resume_bacpac();
            return;
        }
        let Some(dbs) = &self.databases else { return };
        let source = &self.sources[self.target];
        let (operation, selected) = match action {
            Action::CreateDatabase => (Operation::Create, None),
            Action::PublishDacpac => (Operation::Publish, None),
            Action::ImportBacpac => (Operation::Import, None),
            Action::RestoreDatabase => (Operation::Restore, None),
            Action::BackupDatabase(row)
            | Action::ExtractDacpac(row)
            | Action::CompareSchema(row)
            | Action::ExportBacpac(row)
            | Action::RenameDatabase(row)
            | Action::DeleteDatabase(row) => {
                let Some(db) = dbs.entries.get(row) else {
                    self.notice = "Select a database first".into();
                    return;
                };
                if !db.accessible {
                    self.notice = "No access to this database".into();
                    return;
                }
                self.table = row;
                let op = match action {
                    Action::BackupDatabase(_) => Operation::Backup,
                    Action::ExtractDacpac(_) => Operation::Extract,
                    Action::CompareSchema(_) => Operation::Compare,
                    Action::RenameDatabase(_) => Operation::Rename,
                    Action::DeleteDatabase(_) => Operation::Delete,
                    _ => Operation::Export,
                };
                if !matches!(
                    op,
                    Operation::Extract | Operation::Compare | Operation::Export
                ) && db.change_key.is_none()
                {
                    self.notice = "Protected database".into();
                    return;
                }
                (op, Some(db.clone()))
            }
            _ => return,
        };
        self.dialog = Some(Dialog::Database(Box::new(Form::new(
            source, operation, selected,
        ))));
        self.focus(Pane::Objects);
        self.last_click = None;
    }

    pub fn poll_database(&mut self) {
        let Some(Dialog::Database(form)) = &mut self.dialog else {
            return;
        };
        if let Some(result) = poll(&mut form.history_job) {
            form.history_cancel = None;
            form.history = Some(if self.sources[self.target].profile != form.profile {
                "Target changed. Start again.".into()
            } else {
                result.unwrap_or_else(|e| e.message().into())
            });
            return;
        }
        if let State::Inspecting(job, _) = &mut form.state {
            if let Some(result) = poll(job) {
                self.dialog_scroll = 0;
                let state = match result {
                    Ok(restore) if form.name.is_empty() => {
                        for i in 1..=1000 {
                            let suffix = if i == 1 {
                                "_restored".to_string()
                            } else {
                                format!("_restored_{i}")
                            };
                            let name = backup::suggested_name(restore.source_database(), &suffix);
                            if !self.databases.as_ref().is_some_and(|d| {
                                d.entries
                                    .iter()
                                    .any(|db| db.name.eq_ignore_ascii_case(&name))
                            }) {
                                form.name = name;
                                break;
                            }
                        }
                        form.error =
                            "Check the suggested name or type a new one. Enter to inspect again.";
                        form.editing_file = false;
                        State::Edit
                    }
                    Ok(restore) => State::Review {
                        plan: Plan::Restore(restore),
                    },
                    Err(message) => {
                        form.error = message.message();
                        State::Edit
                    }
                };
                form.transition(state);
            }
            return;
        }
        if let Some(result) = form.poll_running() {
            let activity = form.activity.as_mut().unwrap();
            if let Ok(Output::Deployment(deployment)) = result {
                form.transition(State::Review {
                    plan: Plan::Publish(deployment),
                });
                form.show_activity = false;
                form.activity = None;
                self.dialog_scroll = 0;
                return;
            }
            if matches!(result, Ok(Output::HistoryWarning)) {
                activity.elapsed = Some(activity.seconds());
                activity.push(Update::new(Kind::Warning, HISTORY_WARNING.message()));
            } else {
                activity.finish(result.as_ref().map(|_| ()).map_err(|e| e.message()));
            }
            form.show_activity = !matches!(result, Ok(Output::Report(_)));
            if matches!(form.operation, Operation::Rename | Operation::Delete) && result.is_ok() {
                let old = &form.selected.as_ref().unwrap().name;
                for (i, source) in self.sources.iter_mut().enumerate() {
                    let p = &source.profile;
                    if !p.same_server(&form.profile) {
                        continue;
                    }
                    if p.database == *old {
                        source.job = None;
                        source.install(Default::default());
                        source.status = "Database changed. Open DBs.";
                    }
                    for tab in self.tabs.iter_mut().filter(|t| t.target == i) {
                        tab.sync_catalog(source);
                        if tab
                            .query
                            .database
                            .as_ref()
                            .unwrap_or(&source.profile.database)
                            == old
                            && tab.query.run.is_none()
                            && (form.delete.disconnect || !tab.query.transaction)
                        {
                            if form.delete.disconnect {
                                tab.query.session = None;
                                tab.query.transaction = false;
                            }
                            tab.query.lost = true;
                            tab.read = None;
                            tab.cell.object = None;
                            tab.cell.table =
                                Some(Err("Database changed. Open a new preview.".into()));
                            tab.status = Status::DatabaseChanged;
                        }
                    }
                }
            }
            if form.operation == Operation::Publish && !form.preparing {
                self.inbox.record_publish(form, result.is_ok());
                for source in &mut self.sources {
                    let p = &source.profile;
                    if p.same_server(&form.profile) && p.database == form.name {
                        source.job = None;
                        source.refresh();
                    }
                }
            }
            if form.operation == Operation::Backup
                && result.is_ok()
                && let Some(i) = form.file.rfind(['/', '\\'])
            {
                self.backup_folders
                    .retain(|(p, _)| !p.same_server(&form.profile));
                self.backup_folders
                    .push((form.profile.clone(), form.file[..=i].into()));
            }
            form.transition(match result {
                Ok(Output::Deployment(_)) => unreachable!(),
                Ok(Output::Report(document)) => State::Report(document),
                Ok(Output::HistoryWarning) => State::Done(Err(HISTORY_WARNING)),
                Ok(Output::Done) => State::Done(Ok(())),
                Err(message) => State::Done(Err(message)),
            });
            self.dialog_scroll = 0;
            // Retain the selection for a new review. The server checks its
            // identity again even if the roster has since changed.
            if form.can_retry_delete() || form.preparing {
                return;
            }
            if !matches!(
                form.operation,
                Operation::Extract | Operation::Compare | Operation::Export | Operation::Backup
            ) {
                self.table = 0;
                self.databases = Some(Databases::load(&self.sources[self.target]));
            }
        }
    }

    pub fn database_action(&mut self, action: Action) {
        use Action::DatabaseCommand as Cmd;
        use Command::*;
        let Some(Dialog::Database(form)) = &mut self.dialog else {
            return;
        };
        if form.history.is_some() {
            if matches!(action, Action::Dismiss | Cmd(PublicationHistory)) {
                form.history_job = None;
                form.history_cancel = None;
                form.history = None;
                self.dialog_scroll = 0
            }
            return;
        }
        if matches!(
            form.state,
            State::Review {
                plan: Plan::Publish(_)
            }
        ) {
            if matches!(action, Cmd(ReportFilter | ReportSql | FullReport)) {
                form.inspector = match action {
                    Cmd(ReportFilter) => Some(Inspector::Filter(String::new())),
                    Cmd(ReportSql) => Some(Inspector::Sql),
                    _ => None,
                };
                form.approval.invalidate();
                form.can_approve = false;
                self.dialog_scroll = 0;
                return;
            }
            if form.inspector.is_some() {
                return;
            }
        }
        match (&form.state, action) {
            (State::Edit, Cmd(InteractiveCompare)) if form.operation == Operation::Compare => {
                let selected = self
                    .databases
                    .as_ref()
                    .and_then(|list| list.entries.get(self.table));
                if form.profile != self.sources[self.target].profile
                    || selected.is_none()
                    || selected != form.selected.as_ref()
                {
                    form.error = "Target changed. Start again.";
                    return;
                }
                if !form.script.is_empty() {
                    form.error = "Clear Save SQL. Choose the output after selecting changes.";
                    return;
                }
                match form.review(self.sources[self.target].login) {
                    Ok(State::Review {
                        plan: Plan::Compare(path, None),
                    }) => {
                        let mut target = form.profile.clone();
                        target.database.clone_from(&form.name);
                        self.dialog = Some(Dialog::Schema(Box::new(
                            crate::schema_compare::Panel::package(
                                path,
                                target,
                                form.diagnostics.enabled(),
                            ),
                        )));
                        self.dialog_scroll = 0;
                    }
                    Err(e) => form.error = e.message(),
                    _ => {}
                }
            }
            (State::Edit, Cmd(BackupFilename)) if form.operation == Operation::Backup => {
                let folder = if form.file.is_empty() {
                    self.backup_folders
                        .iter()
                        .find(|(p, _)| p.same_server(&form.profile))
                        .map(|(_, s)| s.as_str())
                } else {
                    form.file
                        .ends_with(['/', '\\'])
                        .then_some(form.file.as_str())
                };
                if let Some(folder) = folder {
                    let stem = form
                        .name
                        .replace(|c: char| !c.is_alphanumeric() && c != '-', "_");
                    form.file = format!(
                        "{folder}{stem}_{}.bak",
                        chrono::Local::now().format("%Y%m%d_%H%M%S")
                    );
                    form.error = "";
                } else {
                    form.error = "Enter a server folder ending in / or \\ first.";
                }
            }
            (State::Edit, Cmd(PublicationHistory)) if form.operation == Operation::Backup => {
                let source = &self.sources[self.target];
                let Some(db) = form.selected.clone() else {
                    return;
                };
                if source.retired
                    || source.profile != form.profile
                    || self
                        .databases
                        .as_ref()
                        .and_then(|d| d.entries.get(self.table))
                        != Some(&db)
                {
                    form.error = "Target changed. Start again.";
                    return;
                }
                let login = source.login;
                let profile = form.profile.clone();
                let stop = CancellationToken::new();
                form.history_cancel = Some(stop.clone().drop_guard());
                form.history_job = Some(start(move || backup::history(profile, login, db, stop)));
                form.history = Some("Reading backup history…".into());
                self.dialog_scroll = 0;
            }
            (State::Edit, Cmd(PublicationHistory)) if form.operation == Operation::Publish => {
                self.dialog_scroll = 0;
                form.history = Some(if self.inbox.publications.is_empty() {
                    "No publish attempts in this session.".into()
                } else {
                    self.inbox
                        .publications
                        .iter()
                        .cloned()
                        .collect::<Vec<_>>()
                        .join("\n\n")
                });
            }
            (
                State::Review {
                    plan: Plan::Publish(deployment),
                },
                Cmd(BeforeCompare),
            ) if form.selected.is_some() => {
                let current = self
                    .databases
                    .as_ref()
                    .and_then(|list| list.entries.get(self.table));
                if form.profile != self.sources[self.target].profile
                    || current != form.selected.as_ref()
                {
                    form.transition(State::Done(Err("Target changed. Start again.".into())));
                    return;
                }
                let mut target = form.profile.clone();
                target.database.clone_from(&form.name);
                let panel = crate::schema_compare::Panel::package(
                    deployment.path().to_owned(),
                    target,
                    form.diagnostics.enabled(),
                );
                self.dialog_scroll = 0;
                self.dialog = Some(Dialog::Schema(Box::new(panel)));
            }
            (State::Edit, Cmd(cmd @ (BeforeBackup | BeforeCompare)))
                if form.operation == Operation::Publish && form.selected.is_some() =>
            {
                let current = self
                    .databases
                    .as_ref()
                    .and_then(|list| list.entries.get(self.table));
                if form.profile != self.sources[self.target].profile
                    || current != form.selected.as_ref()
                {
                    form.error = "Target changed. Start again.";
                    return;
                }
                let file = form.file.clone();
                let compare = cmd == BeforeCompare;
                self.dialog_scroll = 0;
                self.begin_database(if compare {
                    Action::CompareSchema(self.table)
                } else {
                    Action::BackupDatabase(self.table)
                });
                if compare
                    && let Some(Dialog::Database(f)) = &mut self.dialog
                    && f.operation == Operation::Compare
                {
                    f.file = file;
                }
            }
            (State::Running { .. }, Cmd(Minimize))
                if matches!(form.operation, Operation::Import | Operation::Export)
                    && self.bacpac.is_none() =>
            {
                let Some(Dialog::Database(f)) = self.dialog.take() else {
                    unreachable!()
                };
                self.bacpac = Some(f);
                self.notice = "BACPAC job · Ctrl+P to return".into();
            }
            (_, Cmd(CopyActivity)) if let Some(log) = &form.activity => {
                let text = log.report();
                self.copy_name(text);
            }
            (State::Edit, Action::Confirm)
                if matches!(form.operation, Operation::Import | Operation::Restore)
                    && self
                        .databases
                        .as_ref()
                        .is_some_and(|d| d.entries.iter().any(|db| db.name == form.name)) =>
            {
                form.error = "Database already exists. Choose a new name.";
            }
            (
                State::Edit
                | State::Review {
                    plan: Plan::Publish(_),
                },
                Cmd(ToggleDiagnostics),
            ) if form.package_operation() => {
                form.diagnostics =
                    radverk::diagnostics::Diagnostics::new(!form.diagnostics.enabled());
            }
            (State::Edit, Cmd(TogglePublishMode)) if form.operation == Operation::Publish => {
                form.error = "";
                if form.selected.take().is_some() {
                    form.name.clear();
                } else {
                    let Some(db) = self
                        .databases
                        .as_ref()
                        .and_then(|list| list.entries.get(self.table))
                        .filter(|db| db.accessible && db.change_key.is_some())
                    else {
                        form.error = "Select an accessible user database in DBs first.";
                        return;
                    };
                    form.name.clone_from(&db.name);
                    form.selected = Some(db.clone());
                }
                form.editing_file = true;
            }
            (_, Cmd(DeleteOptions)) if form.can_retry_delete() => {
                form.transition(State::Edit);
                form.acknowledged = false;
                form.drop_focus = 2;
                form.activity = None;
                form.show_activity = false;
                self.dialog_scroll = 0;
            }
            (State::Edit, Cmd(DropFocus(delta))) if form.editing_delete() => {
                form.drop_focus = (form.drop_focus as isize + delta)
                    .rem_euclid(DROP_CHOICES.len() as isize)
                    as usize;
            }
            (State::Edit, Cmd(choice))
                if form.editing_delete() && DROP_CHOICES.contains(&choice) =>
            {
                form.approval.invalidate();
                form.drop_focus = DROP_CHOICES.iter().position(|&a| a == choice).unwrap();
                form.acknowledged = choice == AcknowledgeDrop && !form.acknowledged;
                match choice {
                    ToggleDisconnect => form.delete.disconnect = !form.delete.disconnect,
                    ToggleHistoryCleanup => form.delete.history = !form.delete.history,
                    _ => {}
                }
            }
            (State::Review { .. }, Action::Dismiss) if form.operation == Operation::Delete => {
                form.transition(State::Edit);
                self.dialog_scroll = 0;
            }
            (State::Review { .. }, Action::Confirm) if form.operation == Operation::Delete => {}
            (State::Edit, Action::Confirm | Cmd(PreviewDrop)) if form.editing_delete() => {
                if action == Action::Confirm
                    && !(form.acknowledged && form.approval.allows(self.dialog_scroll))
                {
                    return;
                }
                form.approval.invalidate();
                self.dialog_scroll = 0;
                match form.review(self.sources[self.target].login) {
                    Ok(review) => form.transition(review),
                    Err(error) => {
                        form.error = error.message();
                        return;
                    }
                }
                if action == Action::Confirm {
                    let selected = self
                        .databases
                        .as_ref()
                        .and_then(|list| list.entries.get(self.table));
                    form.submit(&self.sources[self.target], selected);
                }
            }
            (State::Report(_), Cmd(ToggleActivity)) => form.show_activity = !form.show_activity,
            (_, Cmd(ScrollActivity(delta))) if form.show_activity => {
                if let Some(log) = &mut form.activity {
                    log.scroll(delta);
                }
            }
            (State::Running { .. }, Action::Cancel)
                if matches!(
                    form.operation,
                    Operation::Import
                        | Operation::Publish
                        | Operation::Extract
                        | Operation::Compare
                        | Operation::Export
                        | Operation::Backup
                        | Operation::Restore
                ) =>
            {
                form.cancel_running();
            }
            (State::Running { .. }, _) => {}
            (_, Action::Dismiss) | (State::Done(_) | State::Report(_), Action::Confirm) => {
                self.dialog = None
            }
            (State::Edit, Cmd(DatabaseField(file))) if form.has_two_fields() => {
                form.editing_file = file
            }
            (State::Edit, Action::Confirm)
                if form.sample.is_some()
                    && self
                        .sources
                        .get(self.target)
                        .is_none_or(|s| s.retired || s.profile != form.profile) =>
            {
                form.error = "Target changed. Open Docker again.";
            }
            (State::Edit, Action::Confirm) => match form.review(self.sources[self.target].login) {
                Ok(review) => {
                    self.dialog_scroll = 0;
                    form.transition(review);
                    if form.operation == Operation::Publish {
                        let selected = self
                            .databases
                            .as_ref()
                            .and_then(|list| list.entries.get(self.table));
                        form.submit(&self.sources[self.target], selected);
                    }
                }
                Err(error) => form.error = error.message(),
            },
            (State::Review { .. }, Action::Confirm) => {
                if !form.approval.allows(self.dialog_scroll) {
                    return;
                }
                self.dialog_scroll = 0;
                let selected = self
                    .databases
                    .as_ref()
                    .and_then(|list| list.entries.get(self.table));
                form.submit(&self.sources[self.target], selected);
            }
            _ => {}
        }
    }
}
