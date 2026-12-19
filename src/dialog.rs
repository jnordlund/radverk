mod approval;
mod dispatch;
pub(crate) mod input;
mod transition;

pub(crate) use approval::ApprovalPage;

use crate::workspace::{Job, poll};

pub enum Dialog {
    Agents,
    ChangePassword(Box<crate::change_password::Change>),
    #[cfg(target_os = "linux")]
    Password(crate::password::Prompt),
    Layout(crate::layout::Split),
    Docker(Box<crate::containers::Panel>),
    Profiles(Box<crate::profiles::Panel>),
    Transactions,
    Columns(crate::columns::Panel),
    Compare(Box<crate::compare::Panel>),
    Summary(Option<Job<String>>, String),
    Tools(crate::editor::commands::Panel),
    Project,
    NewCsv(Box<crate::csv_create::Panel>),
    Designer(Box<crate::designer::Panel>),
    Schema(Box<crate::schema_compare::Panel>),
    Store(Box<crate::store::Panel>),
    Profiler(Box<crate::profiler::Panel>),
    Sql(crate::sql_tools::Pending),
    Sqlcmd(Option<Job<Result<crate::query::Review, String>>>),
    SqlcmdError(String),
    Syntax(String),
    Scripts(Box<crate::scripting::Menu>),
    Database(Box<crate::provision::Form>),
    Cell(Box<crate::cell::Draft>),
    Insert(Box<crate::rows::Form>),
    Csv(Box<crate::rows::CsvForm>),
    PreparingDelete(Option<Job<crate::rows::Review>>),
    RowWrite(Box<crate::rows::Review>),
    Write(Box<crate::cell::Review>),
    Palette(crate::palette::Panel),
    Library(Box<crate::library::Panel>),
    QuickMenu(crate::library::quick::Menu),
    Plan(Box<crate::plan::Panel>),
    Quick(Box<crate::library::quick::Pending>),
    Help(crate::help::Panel),
    Export(String),
    Checking(Option<Job<radverk::export::Destination>>),
    Overwrite(radverk::export::Destination),
    History(crate::history::Panel),
    Prod(String),
    Approve(Box<crate::query::Review>),
    Filter(String),
    Relations(crate::relations::Panel),
    Server(Box<crate::browse::Draft>),
    FindDatabase(String),
    Objects(Box<crate::object_search::Panel>),
    Metadata(Box<crate::metadata::Panel>),
    Path(bool, String),
    Discard(bool),
}

impl Dialog {
    pub fn review(&mut self) -> Option<&mut crate::query::ReviewBody> {
        match self {
            Self::Profiles(p) => p.review.as_mut().map(|r| &mut r.body),
            Self::Profiler(p) if p.form.is_none() => p.review.as_mut(),
            Self::Approve(r) => Some(&mut r.body),
            Self::RowWrite(r) => Some(&mut r.body),
            _ => None,
        }
    }

    // A new dialog must account for both waking the event loop and polling its jobs.
    pub fn busy(&self) -> bool {
        match self {
            Self::ChangePassword(p) => p.busy(),
            Self::Docker(p) => p.busy(),
            Self::Profiles(p) => p.busy(),
            Self::Compare(p) => p.busy(),
            Self::Summary(job, _) => job.is_some(),
            Self::NewCsv(p) => p.busy(),
            Self::Designer(p) => p.busy(),
            Self::Schema(p) => p.busy(),
            Self::Store(p) => p.busy(),
            Self::Profiler(p) => p.running(),
            Self::Scripts(menu) => menu.job.is_some(),
            Self::Database(form) => form.running(),
            Self::Csv(form) => form.job.is_some(),
            Self::RowWrite(review) => review.body.pending.is_some(),
            Self::Library(p) => p.busy(),
            Self::Plan(p) => p.busy(),
            Self::History(p) => p.busy(),
            Self::Approve(review) => review.body.pending.is_some(),
            Self::Objects(p) => p.job.is_some(),
            Self::Metadata(p) => p.job.is_some(),
            Self::Sql(_)
            | Self::Sqlcmd(_)
            | Self::PreparingDelete(_)
            | Self::Quick(_)
            | Self::Checking(_) => true,
            #[cfg(target_os = "linux")]
            Self::Password(_) => false,
            Self::Agents
            | Self::Layout(_)
            | Self::Transactions
            | Self::Columns(_)
            | Self::Tools(_)
            | Self::Project
            | Self::SqlcmdError(_)
            | Self::Syntax(_)
            | Self::Cell(_)
            | Self::Insert(_)
            | Self::Write(_)
            | Self::Palette(_)
            | Self::QuickMenu(_)
            | Self::Help(_)
            | Self::Export(_)
            | Self::Overwrite(_)
            | Self::Prod(_)
            | Self::Filter(_)
            | Self::Relations(_)
            | Self::Server(_)
            | Self::FindDatabase(_)
            | Self::Path(..)
            | Self::Discard(_) => false,
        }
    }

    pub fn tick(&mut self) {
        match self {
            Self::Docker(p) => p.tick(),
            Self::Compare(p) => p.tick(),
            Self::Summary(job, text) => {
                if let Some(result) = poll(job) {
                    *text = result.unwrap_or_else(String::from);
                }
            }
            Self::Designer(p) => p.tick(),
            Self::Schema(p) => p.tick(),
            Self::Store(p) => p.tick(),
            Self::Profiler(p) => p.tick(),
            Self::Plan(p) => p.tick(),
            Self::History(p) => p.tick(),
            Self::Metadata(p) => p.tick(),
            // These dialogs can contain a review prepared by a worker.
            Self::Profiles(_) | Self::RowWrite(_) | Self::Approve(_) => {}
            // App polls jobs which can replace the dialog or modify the workspace.
            Self::ChangePassword(_)
            | Self::NewCsv(_)
            | Self::Sql(_)
            | Self::Sqlcmd(_)
            | Self::Scripts(_)
            | Self::Database(_)
            | Self::Csv(_)
            | Self::PreparingDelete(_)
            | Self::Library(_)
            | Self::Quick(_)
            | Self::Checking(_)
            | Self::Objects(_) => return,
            #[cfg(target_os = "linux")]
            Self::Password(_) => return,
            Self::Agents
            | Self::Layout(_)
            | Self::Transactions
            | Self::Columns(_)
            | Self::Tools(_)
            | Self::Project
            | Self::SqlcmdError(_)
            | Self::Syntax(_)
            | Self::Cell(_)
            | Self::Insert(_)
            | Self::Write(_)
            | Self::Palette(_)
            | Self::QuickMenu(_)
            | Self::Help(_)
            | Self::Export(_)
            | Self::Overwrite(_)
            | Self::Prod(_)
            | Self::Filter(_)
            | Self::Relations(_)
            | Self::Server(_)
            | Self::FindDatabase(_)
            | Self::Path(..)
            | Self::Discard(_) => return,
        }
        if let Some(review) = self.review() {
            review.tick();
        }
    }
}
