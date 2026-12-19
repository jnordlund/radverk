mod lifecycle;

use crate::{
    cli::Launch,
    files::{self, Document},
    workspace::{Databases, Job, Node, Source, poll, start},
};
use crate::{
    demo,
    editor::Editor,
    grid::{Grid, Row},
};
use radverk::db;
use ratatui::layout::Rect;
use std::path::PathBuf;
use std::{
    collections::VecDeque,
    sync::mpsc::{self, Receiver},
    time::Instant,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Agents,
    #[cfg(target_os = "linux")]
    SessionPassword,
    PasswordField(usize),
    Profiles,
    ProfileCommand(crate::profiles::Command),
    Focus(usize),
    Target(usize),
    Browse(isize),
    ToggleGroup(Option<usize>),
    Branch(bool),
    EditGroup,
    ScrollObjects(isize),
    FindObject,
    SearchSchema(bool),
    SearchType(isize),
    PickObject(crate::object_search::Hit),
    ListDatabases,
    CreateDatabase,
    ImportBacpac,
    PublishDacpac,
    TogglePublishMode,
    BackupDatabase(usize),
    RestoreDatabase,
    ExportBacpac(usize),
    ExtractDacpac(usize),
    CompareSchema(usize),
    RenameDatabase(usize),
    DeleteDatabase(usize),
    AcknowledgeDrop,
    PreviewDrop,
    DropFocus(isize),
    ToggleDisconnect,
    ToggleHistoryCleanup,
    DeleteOptions,
    DatabaseField(bool),
    ScrollActivity(isize),
    ToggleActivity,
    Scripts,
    Generate(db::script::Script),
    Inspect(db::metadata::Section, usize),
    ScrollMetadata(isize),
    MoreColumns,
    Table(usize),
    Preview(usize),
    Switch(usize),
    New,
    Open,
    Save,
    SaveAs,
    Refresh,
    Reload,
    Close,
    Editor,
    EditorCommand(crate::editor::commands::Command),
    Complete(usize),
    Suggest,
    Undo,
    Redo,
    Run,
    ToggleSyntax,
    SyntaxStep(bool),
    SyntaxJump(usize),
    SyntaxDetails,
    ToggleSqlcmd,
    RunStatement,
    RunLarge,
    Transactions,
    ReviewTransaction(db::execution::Transaction),
    Estimate,
    ProfileQuery,
    PlanTree,
    PlanCommand(crate::plan::Command),
    Project,
    Docker,
    DockerCommand(crate::containers::Command),
    ProjectCommand(crate::project::Command),
    NewCsv,
    CsvCommand(crate::csv_create::Command),
    Designer,
    DesignCommand(crate::designer::Command),
    CompareDatabases,
    SchemaCommand(crate::schema_compare::Command),
    QueryStore,
    StoreCommand(crate::store::Command),
    LiveProfiler,
    LiveStats,
    ScrollStats(isize),
    OpenXel,
    ProfilerCommand(crate::profiler::Command),
    FormatSql,
    Cancel,
    Confirm,
    Dismiss,
    Library,
    QuickQuery(usize),
    LibraryCommand(crate::library::Command),
    Palette,
    PickCommand(usize),
    Help,
    Shortcuts(crate::help::Command),
    Quit,
    Filter,
    Relations,
    SelectRelation(isize),
    FollowRelation(usize),
    BackToSource,
    ServerFilter,
    FilterOperator(db::browse::Operator),
    ServerSort,
    SortDirection(bool),
    PickRule(usize),
    StepRule(bool),
    AddFilter,
    RemoveRule,
    ClearRules,
    Page(bool),
    Clear,
    Messages,
    Results,
    ChangeResult(isize),
    ScrollMessages(i16),
    Columns,
    ColumnCommand(crate::columns::Command),
    CompareData,
    CompareCommand(crate::compare::Command),
    Sum,
    Sort(usize),
    Pin,
    Fit(usize),
    Width(i16),
    Divider(usize),
    Maximize,
    Layout,
    ResetLayout,
    Resize(crate::layout::Split),
    Adjust(crate::layout::Split, i16),
    Cell(usize, usize),
    Detail,
    Inspector,
    ScrollDetail(isize),
    ScrollReview(isize),
    Copy,
    Export,
    History,
    PickHistory(usize),
    ClearHistory,
    Move(isize, isize),
    ScrollTabs(isize),
    Edit,
    InsertRow,
    ImportCsv,
    DeleteRow,
    RowField(isize),
    DefaultValue,
    ToggleNull,
    ClearValue,
}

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

pub struct Tab {
    pub id: uuid::Uuid,
    pub origin: Option<uuid::Uuid>,
    pub query: crate::query::Query,
    pub designed: bool,
    pub sqlcmd: bool,
    pub name: String,
    pub target: usize,
    pub editor: Editor,
    pub grid: Grid,
    pub status: &'static str,
    pub last_sql: String,
    pub preview: bool,
    pub job: Option<Receiver<Vec<Row>>>,
    pub start: Instant,
    pub ms: u128,
    pub read: Option<crate::browse::Pending>,
    pub cell: crate::cell::State,
    pub file: Option<Document>,
    pub missing_file: Option<PathBuf>,
    pub restoring: Option<Job<Document>>,
    pub saving: Option<Job<Document>>,
}
impl Tab {
    fn new(name: &str, target: usize, sql: &str, table: usize, count: usize) -> Self {
        let grid = Grid::new(demo::schema(table), demo::rows(table, 0..count));
        Self {
            id: uuid::Uuid::new_v4(),
            origin: None,
            query: Default::default(),
            designed: false,
            sqlcmd: false,
            name: name.into(),
            target,
            editor: Editor::new(sql),
            grid,
            status: if count == 0 { "Ready" } else { "Simulated" },
            last_sql: if count == 0 {
                String::new()
            } else {
                sql.into()
            },
            preview: false,
            job: None,
            start: Instant::now(),
            ms: 0,
            read: None,
            cell: Default::default(),
            file: None,
            missing_file: None,
            restoring: None,
            saving: None,
        }
    }
    pub fn can_arrange(&self) -> bool {
        self.query.run.is_none()
            && self.job.is_none()
            && self.read.is_none()
            && self.cell.pending.is_none()
            && !self.grid.messages
            && !self.grid.cols.is_empty()
            && (!self.grid.rows.is_empty()
                || !self.query.sets.is_empty()
                || self.status == "Table preview")
    }
    pub(crate) fn finish_restore(&mut self, result: radverk::storage::Result<Document>) {
        let Some(path) = self.missing_file.as_ref() else {
            return;
        };
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if self.editor.revision != 0 || self.editor.dirty() || self.saving.is_some() {
            self.name = format!("Draft · {name}");
        } else if let Ok(doc) = result {
            let mut editor = Editor::new(&doc.original.replace("\r\n", "\n"));
            editor.catalog = self.editor.catalog.take();
            self.editor = editor;
            self.document(doc);
        } else {
            self.name = format!("Missing · {name}");
        }
    }
    fn document(&mut self, doc: Document) {
        self.restoring = None;
        self.name = doc
            .path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        self.editor.original = doc.original.replace("\r\n", "\n");
        self.file = Some(doc);
        self.missing_file = None;
    }
    fn save(&mut self, path: PathBuf, expected: Option<String>) {
        let mut text = self.editor.text();
        if self
            .file
            .as_ref()
            .is_some_and(|doc| doc.original.contains("\r\n"))
        {
            text = text.replace('\n', "\r\n");
        }
        self.saving = Some(start(move || files::save(path, expected, text)));
    }
    fn execute(&mut self, sql: String) {
        assert!(
            self.editor.catalog.is_none(),
            "Live tabs cannot execute simulated SQL"
        );
        let lower = sql.to_lowercase().replace(['[', ']'], "");
        let table = demo::TABLES
            .iter()
            .position(|t| lower.contains(&format!("dbo.{}", t.to_lowercase())))
            .unwrap_or(0);
        self.start = Instant::now();
        self.preview = false;
        self.last_sql = sql;
        self.grid = Grid::new(demo::schema(table), vec![]);
        if self.last_sql.trim() == demo::SAMPLE {
            self.grid = demo::sample_grid();
            self.status = "Simulated";
        } else if table == 3 {
            self.status = "Streaming";
            self.job = Some(demo::stream(table));
        } else {
            self.grid.append(demo::rows(table, 0..100));
            self.status = "Simulated";
        }
        self.ms = self.start.elapsed().as_millis();
    }
    fn tick(&mut self) {
        if let Some(rx) = &self.job {
            match rx.try_recv() {
                Ok(rows) => self.grid.append(rows),
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.job = None;
                    self.grid.partial = true;
                    self.status = "Partial"
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
            self.ms = self.start.elapsed().as_millis()
        }
    }
}

pub struct App {
    pub agents: crate::collab::Hub,
    #[cfg(target_os = "linux")]
    pub prompt_passwords: bool,
    pub syntax: crate::syntax::Live,
    pub inspector: crate::inspector::Inspector,
    pub workspace: Option<crate::restore::Workspace>,
    pub sources: Vec<Source>,
    pub connections: crate::connections::Connections,
    pub databases: Option<Databases>,
    pub quick: radverk::storage::Result<crate::library::quick::Bindings>,
    pub library_root: radverk::storage::Result<PathBuf>,
    pub project: crate::project::Project,
    pub(crate) opening: Option<Job<(usize, Document)>>,
    pub tabs: Vec<Tab>,
    pub current: usize,
    pub target: usize,
    pub table: usize,
    pub expanded: Option<usize>,
    pub column_offset: usize,
    pub focus: usize,
    pub editing: bool,
    pub too_small: bool,
    pub dialog: Option<Dialog>,
    pub dialog_scroll: u16,
    pub quit: bool,
    pub notice: String,
    pub clipboard: Option<Job<()>>,
    pub exporting: Option<Job<String>>,
    pub history: VecDeque<crate::history::Entry>,
    pub history_store: Option<crate::history::Store>,
    pub hits: Vec<(Rect, Action)>,
    pub panels: [Rect; 5],
    pub page: usize,
    pub drag: Option<(Action, u16, u16, u16)>,
    pub last_click: Option<(Instant, Action, u16, u16)>,
    pub viewport: Rect,
    pub splits: crate::layout::Splits,
    pub maximized: bool,
    pub tab_cursor: usize,
}
impl App {
    pub fn new() -> Self {
        let mut active = Tab::new("active.sql", 1, demo::SAMPLE, 0, 0);
        active.execute(demo::SAMPLE.into());
        active.grid.select(1, 1, false);
        active.grid.detail = true;
        Self {
            agents: Default::default(),
            #[cfg(target_os = "linux")]
            prompt_passwords: false,
            syntax: Default::default(),
            inspector: Default::default(),
            workspace: None,
            sources: vec![],
            connections: Default::default(),
            databases: None,
            quick: Ok(Default::default()),
            library_root: radverk::storage::Profiles::path().map(|p| p.with_file_name("library")),
            project: Default::default(),
            opening: None,
            tabs: vec![
                active,
                Tab::new("queue.sql", 1, &demo::preview(2), 2, 0),
                Tab::new("wide.sql", 1, "SELECT * FROM dbo.Wide;", 3, 0),
            ],
            current: 0,
            target: 1,
            table: 0,
            expanded: Some(0),
            column_offset: 0,
            focus: 4,
            editing: false,
            too_small: false,
            dialog: None,
            dialog_scroll: 0,
            quit: false,
            notice: String::new(),
            clipboard: None,
            exporting: None,
            history: VecDeque::new(),
            history_store: None,
            hits: vec![],
            panels: [Rect::default(); 5],
            page: 1,
            drag: None,
            last_click: None,
            viewport: Rect::new(0, 0, 80, 21),
            splits: Default::default(),
            maximized: false,
            tab_cursor: 0,
        }
    }
    pub fn launch(launch: Launch) -> Self {
        let mut app = Self::new();
        app.connections.colors = launch.group_colors;
        app.sources = launch.profiles.into_iter().map(Source::new).collect();
        if app.sources.is_empty() {
            if let Some(path) = launch.file {
                app.open(path);
            }
            return app;
        }
        #[cfg(target_os = "linux")]
        {
            app.prompt_passwords = true;
        }
        app.target = launch.target;
        app.focus = 1;
        app.expanded = None;
        app.tabs = vec![app.blank(app.target, "untitled", "")];
        use crate::restore::Workspace;
        let id = app.sources[launch.target].profile.id.clone();
        let restored = Workspace::for_profile(&id).and_then(|path| Workspace::load(path, &mut app));
        if let Err(reason) = restored {
            app.notice = reason.into();
            app.focus(0);
        }
        if restored != Ok(false) && launch.database.is_none() && launch.file.is_none() {
            return app;
        }
        // Explicit arguments take precedence. Never retarget a restored tab.
        let target = launch
            .database
            .as_deref()
            .and_then(|db| app.database_target(&id, db))
            .unwrap_or(launch.target);
        app.select_target(target);
        if restored != Ok(true) {
            app.tabs[0] = app.blank(target, "untitled", "");
        } else if launch.file.is_none() {
            app.current = app
                .tabs
                .iter()
                .position(|t| t.target == target && t.file.is_none() && t.missing_file.is_none())
                .unwrap_or_else(|| {
                    app.tabs.push(app.blank(target, "untitled", ""));
                    app.tabs.len() - 1
                });
            app.tab_cursor = app.current;
        }
        if restored.is_ok() {
            app.focus(1);
            app.act(Action::Refresh);
        }
        if let Some(path) = launch.file {
            app.open(path);
        }
        app
    }
    pub fn live(&self) -> bool {
        !self.sources.is_empty()
    }
    pub fn table_count(&self) -> usize {
        if let Some(dbs) = &self.databases {
            return dbs.entries.len();
        }
        self.sources
            .get(self.target)
            .map_or(demo::TABLES.len(), |s| s.nodes.len())
    }
    pub fn select_target(&mut self, i: usize) {
        if self.live() && (self.target != i || self.databases.is_some()) {
            self.databases = None;
            self.table = 0;
            self.expanded = None;
            self.last_click = None;
        }
        if let Some(s) = self.sources.get(i) {
            self.connections.reveal(&s.profile.group);
        }
        self.target = i;
    }
    pub fn blank(&self, target: usize, name: &str, sql: &str) -> Tab {
        let mut tab = Tab::new(name, target, sql, 0, 0);
        if let Some(s) = self.sources.get(target) {
            tab.editor.catalog = Some(s.catalog.clone());
            if s.retired {
                tab.query.lost = true;
                tab.status = "Profile changed";
            }
            tab.grid = Grid::new(vec![crate::grid::Column::new("Preview", "", 16)], vec![]);
        }
        tab
    }
    pub fn file_tab(&self, target: usize, doc: Document) -> Tab {
        let mut tab = self.blank(target, "", &doc.original.replace("\r\n", "\n"));
        tab.document(doc);
        tab
    }
    pub(crate) fn open(&mut self, path: PathBuf) {
        if self.opening.is_some() {
            return;
        }
        if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("sqlproj"))
        {
            self.load_project(path);
            return;
        }
        let target = self.target;
        self.opening = Some(start(move || files::load(path).map(|d| (target, d))));
    }
    pub fn tab(&self) -> &Tab {
        &self.tabs[self.current]
    }
    pub fn active(&mut self) -> &mut Tab {
        &mut self.tabs[self.current]
    }
    pub fn restoring(&self) -> bool {
        self.dialog.is_none()
            && self
                .tabs
                .iter()
                .enumerate()
                .any(|(i, t)| t.restoring.is_some() && !(self.editing && i == self.current))
    }
    pub fn poll_restores(&mut self) -> bool {
        if self.dialog.is_some() {
            return false;
        }
        let mut changed = false;
        for (i, tab) in self.tabs.iter_mut().enumerate() {
            if !(self.editing && i == self.current)
                && let Some(result) = poll(&mut tab.restoring)
            {
                tab.finish_restore(result);
                changed = true;
            }
        }
        changed
    }
    pub fn busy(&self) -> bool {
        matches!(&self.dialog,Some(Dialog::Docker(p)) if p.busy())
            || matches!(&self.dialog, Some(Dialog::ChangePassword(p)) if p.busy())
            || matches!(&self.dialog, Some(Dialog::Profiles(p)) if p.busy())
            || matches!(&self.dialog, Some(Dialog::History(p)) if p.busy())
            || matches!(&self.dialog, Some(Dialog::Compare(p)) if p.busy())
            || matches!(&self.dialog, Some(Dialog::Summary(Some(_), _)))
            || matches!(&self.dialog, Some(Dialog::Objects(p)) if p.job.is_some())
            || matches!(self.dialog, Some(Dialog::Quick(_)))
            || matches!(&self.dialog, Some(Dialog::NewCsv(p)) if p.busy())
            || matches!(&self.dialog, Some(Dialog::Designer(p)) if p.busy())
            || matches!(&self.dialog, Some(Dialog::Schema(p)) if p.busy())
            || matches!(&self.dialog, Some(Dialog::Store(p)) if p.busy())
            || matches!(&self.dialog, Some(Dialog::Plan(p)) if p.busy())
            || self.inspector.busy()
            || matches!(&self.dialog, Some(Dialog::Library(p)) if p.busy())
            || matches!(&self.dialog,Some(Dialog::Profiler(panel)) if panel.running())
            || matches!(self.dialog, Some(Dialog::Sql(_) | Dialog::Sqlcmd(_)))
            || matches!(&self.dialog, Some(Dialog::Scripts(m)) if m.job.is_some())
            || matches!(&self.dialog, Some(Dialog::Database(f)) if f.running())
            || matches!(self.dialog, Some(Dialog::PreparingDelete(_)))
            || matches!(&self.dialog, Some(Dialog::Csv(f)) if f.job.is_some())
            || matches!(&self.dialog, Some(Dialog::Approve(r)) if r.body.pending.is_some())
            || matches!(&self.dialog, Some(Dialog::RowWrite(r)) if r.body.pending.is_some())
            || self.databases.as_ref().is_some_and(|d| d.job.is_some())
            || self.clipboard.is_some()
            || self.exporting.is_some()
            || matches!(self.dialog, Some(Dialog::Checking(_)))
            || matches!(&self.dialog, Some(Dialog::Metadata(panel)) if panel.job.is_some())
            || self.project.busy()
            || self.opening.is_some()
            || self.sources.iter().any(|s| s.job.is_some())
            || self.tabs.iter().any(|t| {
                t.job.is_some()
                    || t.query.run.is_some()
                    || t.read.is_some()
                    || t.cell.pending.is_some()
                    || t.saving.is_some()
            })
    }
    pub fn tick(&mut self) {
        if let Some(Dialog::Docker(p)) = &mut self.dialog {
            p.tick();
        }
        self.poll_password_change();
        self.poll_profiles();
        self.project.tick();
        self.poll_csv();
        if let Some(Dialog::Designer(p)) = &mut self.dialog {
            p.tick();
        }
        if let Some(Dialog::Schema(p)) = &mut self.dialog {
            p.tick();
        }
        if let Some(Dialog::Store(panel)) = &mut self.dialog {
            panel.tick();
        }
        if let Some(Dialog::Plan(panel)) = &mut self.dialog {
            panel.tick();
        }
        if let Some(Dialog::Compare(panel)) = &mut self.dialog {
            panel.tick();
        }
        self.inspector.tick();
        if let Some(Dialog::Summary(job, text)) = &mut self.dialog
            && let Some(result) = poll(job)
        {
            *text = result.unwrap_or_else(String::from);
        }
        if let Some(Dialog::History(panel)) = &mut self.dialog {
            panel.tick();
        }
        self.poll_library();
        self.poll_quick();
        if let Some(Dialog::Profiler(panel)) = &mut self.dialog {
            panel.tick();
        }
        self.poll_database();
        self.poll_row_review();
        if let Some(review) = self.dialog.as_mut().and_then(Dialog::review) {
            review.tick();
        }
        if let Some(dbs) = &mut self.databases {
            dbs.tick();
        }
        for (i, s) in self.sources.iter_mut().enumerate() {
            if s.tick() {
                for tab in self.tabs.iter_mut().filter(|t| t.target == i) {
                    tab.sync_catalog(s);
                }
                if i == self.target && self.databases.is_none() {
                    self.last_click = None;
                    if self.notice == crate::change_password::SUCCESS {
                        self.notice.push(' ');
                        self.notice.push_str(s.status);
                    } else {
                        self.notice = s.status.into();
                    }
                    if self.dialog.is_none()
                        && !s.retired
                        && s.profile.uses_password()
                        && db::password::required(s.status)
                    {
                        self.dialog = Some(Dialog::ChangePassword(Box::new(
                            crate::change_password::Change::new(s.profile.clone(), s.status, None),
                        )));
                    }
                }
            }
        }
        self.poll_object_search();
        for (i, tab) in self.tabs.iter_mut().enumerate() {
            let running = tab.job.is_some() || tab.query.run.is_some();
            tab.tick();
            if let Some(message) = tab.poll_page()
                && i == self.current
            {
                self.notice = message.into();
            }
            if tab.cell.pending.is_some()
                && let Some(message) = tab.poll_cell(&self.sources[tab.target])
                && i == self.current
            {
                self.notice = message.into();
            }
            if tab.query.run.is_some() && tab.poll_query(&self.sources[tab.target]) {
                let source = &mut self.sources[tab.target];
                source.job = None;
                source.refresh();
                if self.target == tab.target && self.databases.is_none() {
                    self.table = 0;
                    self.expanded = None;
                    self.last_click = None;
                }
            }
            if i != self.current || tab.query.run.is_none() || self.maximized && self.focus != 4 {
                tab.query.stats = None;
            } else if let Some(stats) = &mut tab.query.stats {
                stats.poll();
            }
            if running && tab.query.run.is_none() && tab.job.is_none() {
                self.agents.finished(tab);
                crate::history::finish(&mut self.history, tab);
            }
            if let Some(result) = poll(&mut tab.saving) {
                self.notice = match result {
                    Ok(doc) => {
                        tab.document(doc);
                        format!("Saved {}", tab.name)
                    }
                    Err(e) => e.into(),
                };
            }
        }
        // Never change the active tab underneath a confirmation dialog.
        if self.dialog.is_none()
            && let Some(result) = poll(&mut self.opening)
        {
            let jump = self.project.jump.take();
            match result {
                Ok((target, doc)) => {
                    self.drag = None;
                    self.last_click = None;
                    self.current = self
                        .tabs
                        .iter()
                        .position(|tab| {
                            tab.target == target
                                && tab.file.as_ref().is_some_and(|f| f.path == doc.path)
                        })
                        .unwrap_or_else(|| {
                            self.tabs.push(self.file_tab(target, doc));
                            self.tabs.len() - 1
                        });
                    self.tab_cursor = self.current;
                    self.focus(3);
                    if let Some((line, column)) = jump {
                        self.active().editor.jump_to_location(line, column);
                        self.act(Action::Editor);
                    }
                }
                Err(e) => self.notice = e.into(),
            }
        }
        if let Some(Dialog::Metadata(panel)) = &mut self.dialog {
            panel.tick();
        }
        self.poll_transfer();
        self.poll_script();
        self.poll_sql_tool();
        self.poll_sqlcmd();
    }
    pub fn focus(&mut self, i: usize) {
        self.focus = i;
        self.editing = false;
        self.active().editor.choices.clear();
        if i == 2 {
            self.tab_cursor = self.current
        }
    }
    fn stop_demo(&mut self, index: usize) {
        let tab = &mut self.tabs[index];
        if tab.job.take().is_some() {
            tab.grid.partial = true;
            tab.status = "Cancelled · Partial";
            tab.ms = tab.start.elapsed().as_millis();
            crate::history::finish(&mut self.history, tab);
        }
    }
    fn close(&mut self, quit: bool) {
        if quit {
            for i in 0..self.tabs.len() {
                self.stop_demo(i);
            }
            self.quit = true;
            return;
        }
        self.stop_demo(self.current);
        self.tabs.remove(self.current);
        if self.tabs.is_empty() {
            self.tabs.push(self.blank(self.target, "untitled", ""))
        }
        self.current = self.current.min(self.tabs.len() - 1);
        self.tab_cursor = self.current;
        self.focus(2)
    }
    pub fn act(&mut self, a: Action) {
        use Action::*;
        self.notice.clear();
        if matches!(self.dialog, Some(Dialog::ChangePassword(_))) {
            self.change_action(a);
            return;
        }
        if matches!(self.dialog, Some(Dialog::Layout(_))) {
            self.layout_action(a);
            return;
        }
        if matches!(self.dialog, Some(Dialog::Docker(_))) {
            if let DockerCommand(cmd) = a {
                self.docker_action(cmd);
            }
            return;
        }
        if matches!(self.dialog, Some(Dialog::Project)) {
            if let ProjectCommand(cmd) = a {
                self.project_action(cmd);
            }
            return;
        }
        if matches!(self.dialog, Some(Dialog::NewCsv(_))) {
            if let CsvCommand(cmd) = a {
                self.csv_action(cmd);
            }
            return;
        }
        if matches!(self.dialog, Some(Dialog::Designer(_))) {
            if let DesignCommand(cmd) = a {
                self.design_action(cmd);
            }
            return;
        }
        if let Some(Dialog::Schema(p)) = &mut self.dialog {
            if let SchemaCommand(cmd) = a
                && p.command(cmd)
            {
                self.dialog = None;
            }
            return;
        }
        if let Some(Dialog::Store(panel)) = &mut self.dialog {
            if let StoreCommand(cmd) = a
                && panel.command(cmd)
            {
                self.dialog = None;
            }
            return;
        }
        if let Some(Dialog::Plan(panel)) = &mut self.dialog {
            if let PlanCommand(cmd) = a
                && panel.command(cmd, &self.tabs, &self.sources, self.current)
            {
                self.dialog = None;
            }
            return;
        }
        if matches!(self.dialog, Some(Dialog::Profiles(_))) {
            self.profile_action(a);
            return;
        }
        if matches!(self.dialog, Some(Dialog::Columns(_))) {
            self.column_action(a);
            return;
        }
        if matches!(self.dialog, Some(Dialog::Compare(_))) {
            self.compare_action(a);
            return;
        }
        if matches!(self.dialog, Some(Dialog::History(_))) {
            self.history_action(a);
            return;
        }
        if matches!(self.dialog, Some(Dialog::Objects(_))) {
            self.object_search_action(a);
            return;
        }
        if matches!(self.dialog, Some(Dialog::Palette(_))) {
            self.palette_action(a);
            return;
        }
        if matches!(self.dialog, Some(Dialog::QuickMenu(_))) {
            self.quick_menu_action(a);
            return;
        }
        if matches!(self.dialog, Some(Dialog::Library(_))) {
            self.library_action(a);
            return;
        }
        if matches!(self.dialog, Some(Dialog::Profiler(_))) {
            self.profiler_action(a);
            return;
        }
        if matches!(self.dialog, Some(Dialog::Database(_))) {
            self.database_action(a);
            return;
        }
        if self.dialog.is_some() {
            if matches!(
                a,
                Open | OpenXel
                    | Docker
                    | Project
                    | Save
                    | SaveAs
                    | Quit
                    | History
                    | Export
                    | Library
                    | Profiles
            ) && matches!(self.dialog, Some(Dialog::Help(_)))
            {
                self.dialog = None;
                self.act(a);
                return;
            }
            match a {
                ReviewTransaction(action) if matches!(self.dialog, Some(Dialog::Transactions)) => {
                    self.review_transaction(action)
                }
                EditorCommand(c) if matches!(self.dialog, Some(Dialog::Tools(_))) => {
                    self.editor_command(c)
                }
                Dismiss => self.dialog = None,
                SelectRelation(delta) if let Some(Dialog::Relations(p)) = &mut self.dialog => {
                    p.selected = p.selected.saturating_add_signed(delta).min(p.len() - 1);
                    p.error = "";
                }
                FollowRelation(i)
                    if let Some(Dialog::Relations(p)) = &mut self.dialog
                        && i < p.len() =>
                {
                    p.selected = i;
                    self.act(Confirm);
                }
                Shortcuts(command) if let Some(Dialog::Help(panel)) = &mut self.dialog => {
                    panel.apply(command);
                }
                FilterOperator(_) | SortDirection(_) | PickRule(_) | StepRule(_) | AddFilter => {
                    self.edit_rule(a)
                }
                RemoveRule | ClearRules if matches!(self.dialog, Some(Dialog::Server(_))) => {
                    if let Some(Dialog::Server(d)) = self.dialog.take() {
                        self.apply_rule(d, a);
                    }
                }
                Generate(action) => self.generate_script(action),
                Clear if let Some(Dialog::Metadata(panel)) = &mut self.dialog => {
                    panel.filter.clear();
                    panel.top = 0;
                }
                ScrollMetadata(delta) => {
                    if let Some(Dialog::Metadata(panel)) = &mut self.dialog {
                        panel.top = panel.top.saturating_add_signed(delta);
                    }
                }
                ScrollReview(delta) => {
                    if let Some(review) = self.dialog.as_mut().and_then(Dialog::review) {
                        review.top = review.top.saturating_add_signed(delta);
                    }
                }
                // Only a painted SQL page can be approved, including after resize.
                Confirm
                    if self
                        .dialog
                        .as_mut()
                        .and_then(Dialog::review)
                        .is_some_and(|r| !r.can_approve) => {}
                RowField(delta) if let Some(Dialog::Insert(form)) = &mut self.dialog => {
                    form.select(delta)
                }
                ToggleNull | ClearValue | DefaultValue
                    if let Some(Dialog::Insert(form)) = &mut self.dialog =>
                {
                    use db::edit::Input;
                    form.set(match a {
                        ToggleNull => Input::Null,
                        ClearValue => Input::Text(String::new()),
                        _ => Input::Default,
                    });
                }
                ToggleNull | ClearValue => {
                    if let Some(Dialog::Cell(d)) = &mut self.dialog {
                        d.error = "";
                        d.null = a == ToggleNull && !d.null;
                        if a == ClearValue {
                            d.text.clear();
                        }
                    }
                }
                Confirm => match self.dialog.take().unwrap() {
                    #[cfg(target_os = "linux")]
                    Dialog::Password(prompt) => self.accept_password(prompt),
                    Dialog::Agents
                    | Dialog::Layout(_)
                    | Dialog::ChangePassword(_)
                    | Dialog::Columns(_)
                    | Dialog::Compare(_)
                    | Dialog::Profiles(_)
                    | Dialog::History(_)
                    | Dialog::Profiler(_)
                    | Dialog::Database(_)
                    | Dialog::Docker(_)
                    | Dialog::Project
                    | Dialog::NewCsv(_)
                    | Dialog::Designer(_)
                    | Dialog::Schema(_)
                    | Dialog::Store(_)
                    | Dialog::Plan(_)
                    | Dialog::QuickMenu(_)
                    | Dialog::Library(_)
                    | Dialog::Objects(_)
                    | Dialog::Palette(_) => {
                        unreachable!()
                    }
                    Dialog::Transactions
                    | Dialog::Summary(..)
                    | Dialog::Quick(_)
                    | Dialog::Sqlcmd(_)
                    | Dialog::Syntax(_)
                    | Dialog::SqlcmdError(_)
                    | Dialog::Sql(_)
                    | Dialog::Tools(_)
                    | Dialog::Help(_)
                    | Dialog::Checking(_)
                    | Dialog::Metadata(_)
                    | Dialog::Scripts(_) => {}
                    Dialog::Export(path) => self.check_export(path),
                    Dialog::Overwrite(dest) => self.save_export(dest),
                    Dialog::Path(save, path) => {
                        if path.is_empty() {
                            self.notice = "A file path is required".into()
                        } else if save {
                            self.active().save(path.into(), None);
                        } else {
                            self.open(path.into());
                        }
                    }
                    Dialog::FindDatabase(s) => {
                        let needle = s.to_lowercase();
                        if let Some(dbs) = &self.databases {
                            if let Some(row) = dbs
                                .entries
                                .iter()
                                .position(|d| d.name.to_lowercase().contains(&needle))
                            {
                                self.table = row;
                            } else {
                                self.notice = "No matching database".into();
                            }
                        }
                        self.last_click = None;
                    }
                    Dialog::Relations(p) => self.follow(p),
                    Dialog::Server(d) => self.apply_rule(d, Confirm),
                    Dialog::Filter(s) => {
                        self.active().grid.filter = s;
                        self.active().grid.refresh()
                    }
                    Dialog::PreparingDelete(_) => {}
                    Dialog::Insert(form) => self.review_insert(form),
                    Dialog::Csv(form) => self.prepare_csv(form),
                    Dialog::RowWrite(review) => self.write_row(*review),
                    Dialog::Cell(draft) => self.review_cell(draft),
                    Dialog::Write(review) => self.write_cell(*review),
                    Dialog::Approve(review) => self.approve(*review),
                    Dialog::Prod(sql) => {
                        self.active().execute(sql);
                        self.remember();
                    }
                    Dialog::Discard(quit) => self.close(quit),
                },
                _ => {}
            }
            return;
        }
        self.dialog_scroll = 0;
        if self.sources.get(self.target).is_some_and(|s| s.retired)
            && matches!(a, New | ListDatabases | Refresh | Target(_) | Open)
        {
            self.act(Profiles);
            return;
        }
        #[cfg(target_os = "linux")]
        if self.live()
            && matches!(a, Refresh | ListDatabases | SessionPassword)
            && self.prompt_password(self.target, Some(a))
        {
            return;
        }
        match a {
            #[cfg(target_os = "linux")]
            SessionPassword => {}
            ScrollTabs(delta) => {
                self.tab_cursor = self
                    .tab_cursor
                    .saturating_add_signed(delta)
                    .min(self.tabs.len() - 1);
                self.focus = 2;
                self.editing = false;
            }
            Copy => self.copy(),
            Profiles => {
                self.dialog = Some(Dialog::Profiles(Box::new(crate::profiles::Panel::open())))
            }
            ToggleGroup(i) => self.toggle_group(i),
            Branch(expand) if self.live() => self.branch(expand),
            EditGroup if let Some(path) = &self.connections.group => {
                let mut panel = crate::profiles::Panel::open();
                panel.edit_group = Some(path.clone());
                self.dialog = Some(Dialog::Profiles(Box::new(panel)));
            }
            EditGroup | Branch(_) | ProfileCommand(_) | PasswordField(_) => {}
            QuickQuery(slot) => {
                if let Err(e) = self.quick_query(slot) {
                    self.notice = e.into();
                }
            }
            Library => self.open_library(self.focus == 1),
            LibraryCommand(crate::library::Command::Section(
                crate::library::Section::Favorites,
            )) => self.open_library(true),
            LibraryCommand(_) => {}
            History => self.dialog = Some(Dialog::History(crate::history::Panel::new(self))),
            PickHistory(_) | ClearHistory => {}
            Export => self.begin_export(),
            Focus(i) => self.focus(i),
            Open => self.dialog = Some(Dialog::Path(false, String::new())),
            Save | SaveAs => {
                if self.tab().saving.is_some() {
                    return;
                }
                if a == Save
                    && let Some(doc) = &self.tab().file
                {
                    let path = doc.path.clone();
                    let original = doc.original.clone();
                    self.active().save(path, Some(original))
                } else {
                    self.dialog = Some(Dialog::Path(true, String::new()))
                }
            }
            Scripts => self.scripts(),
            Generate(_) => {}
            Inspect(section, row) => self.inspect_metadata(section, row),
            ScrollMetadata(_) => {}
            CreateDatabase | PublishDacpac | ImportBacpac | ExportBacpac(_) | ExtractDacpac(_)
            | CompareSchema(_) | BackupDatabase(_) | RestoreDatabase | RenameDatabase(_)
            | DeleteDatabase(_) => self.begin_database(a),
            TogglePublishMode | DatabaseField(_) | ScrollActivity(_) | ToggleActivity
            | ToggleDisconnect | ToggleHistoryCleanup | DeleteOptions | AcknowledgeDrop
            | PreviewDrop | DropFocus(_) => {}
            Project => {
                self.dialog = Some(if self.project.files.is_some() {
                    Dialog::Project
                } else {
                    Dialog::Path(false, String::new())
                });
            }
            Docker => {
                self.dialog = Some(Dialog::Docker(Box::new(crate::containers::Panel::open())))
            }
            DockerCommand(_) | ProjectCommand(_) => {}
            NewCsv => self.new_csv(),
            CsvCommand(_) => {}
            Designer => self.designer(),
            DesignCommand(_) => {}
            CompareDatabases => self.compare_databases(),
            SchemaCommand(_) => {}
            QueryStore => self.open_store(),
            StoreCommand(_) => {}
            LiveProfiler => self.profiler(),
            OpenXel => self.open_xel(),
            ProfilerCommand(_) => {}
            ListDatabases => {
                if !self.live() {
                    return;
                }
                self.focus(1);
                self.expanded = None;
                self.last_click = None;
                self.table = 0;
                if self.databases.take().is_none() {
                    self.databases = Some(Databases::load(&self.sources[self.target]));
                }
            }
            FindObject if self.live() => {
                self.focus(1);
                self.dialog = Some(if self.databases.is_some() {
                    Dialog::FindDatabase(String::new())
                } else {
                    Dialog::Objects(Box::new(crate::object_search::Panel::new(self)))
                })
            }
            MoreColumns if self.live() && self.expanded.is_some() => {
                self.focus(1);
                self.sources[self.target].found_column = None;
                self.table = self.expanded.unwrap();
                let size = self.column_page(self.table);
                let Some(object) = self.sources[self.target].object(self.table) else {
                    return;
                };
                let count = object.columns.len();
                self.column_offset += size;
                if self.column_offset >= count || count <= size + 1 {
                    self.column_offset = 0;
                }
            }
            FindObject | MoreColumns => {}
            Refresh => {
                if self.live() {
                    self.table = 0;
                    self.expanded = None;
                    self.last_click = None;
                    if self.databases.is_some() {
                        self.databases = Some(Databases::load(&self.sources[self.target]));
                        return;
                    }
                    self.sources[self.target].refresh();
                    for t in self.tabs.iter_mut().filter(|t| t.target == self.target) {
                        t.sync_catalog(&self.sources[self.target]);
                    }
                }
            }
            Browse(d) => {
                self.focus(0);
                if self.live() {
                    self.browse_connections(d);
                } else {
                    self.select_target(
                        self.target
                            .saturating_add_signed(d)
                            .min(demo::ENV.len() - 1),
                    );
                }
            }
            ScrollObjects(d) => {
                self.focus(1);
                self.table = self
                    .table
                    .saturating_add_signed(d)
                    .min(self.table_count().saturating_sub(1));
            }
            Target(i) => {
                self.focus(0);
                self.select_target(i);
                if self.live() {
                    self.act(Refresh);
                    self.focus(1);
                }
            }
            Table(i) => {
                if self.live() && self.databases.is_none() && self.table_count() == 0 {
                    self.act(Refresh);
                    return;
                }
                if i >= self.table_count() {
                    return;
                }
                self.focus(1);
                self.table = i;
                if let Some(source) = self.sources.get_mut(self.target) {
                    source.found_column = None;
                }
                self.column_offset = 0;
                if let Some(dbs) = &self.databases {
                    self.last_click = None;
                    if !dbs.entries[i].accessible {
                        self.notice = "No access to this database".into();
                        return;
                    }
                    let name = dbs.entries[i].name.clone();
                    let id = self.sources[self.target].profile.id.clone();
                    if let Some(target) = self.database_target(&id, &name) {
                        self.act(Target(target));
                    }
                    return;
                }
                if self.live()
                    && let Node::Schema(first) = self.sources[self.target].nodes[i]
                {
                    let source = &mut self.sources[self.target];
                    source.toggle(first);
                    self.table = source
                        .nodes
                        .iter()
                        .position(|n| *n == Node::Schema(first))
                        .unwrap();
                    self.expanded = None;
                    self.last_click = None;
                    return;
                }
                self.expanded = if self.expanded == Some(i) {
                    None
                } else {
                    Some(i)
                }
            }
            Relations => self.relations(),
            BackToSource => self.back_to_source(),
            FollowRelation(_) | SelectRelation(_) => {}
            Reload => self.reload_preview(),
            Page(_) | ServerFilter | ServerSort => self.browse(a),
            FilterOperator(_) | SortDirection(_) | PickRule(_) | StepRule(_) | AddFilter
            | RemoveRule | ClearRules => {}
            Preview(i) => {
                if i >= self.table_count() {
                    return;
                }
                let mut tab = if let Some(source) = self.sources.get(self.target) {
                    if self.databases.is_some() {
                        return;
                    }
                    let Some(obj) = source.object(i).cloned() else {
                        return;
                    };
                    let Ok(sql) = obj.preview_sql() else {
                        self.notice = "Only tables and views support previews".into();
                        return;
                    };
                    let mut tab = self.blank(self.target, &obj.label(), &sql);
                    tab.load_preview(source, obj);
                    tab
                } else {
                    Tab::new(demo::TABLES[i], self.target, &demo::preview(i), i, 100)
                };
                tab.preview = true;
                self.tabs.push(tab);
                self.current = self.tabs.len() - 1;
                self.tab_cursor = self.current;
                self.focus(4);
            }
            Switch(i) => {
                self.current = i;
                self.focus(2)
            }
            New => {
                self.tabs.push(self.blank(self.target, "untitled", ""));
                self.current = self.tabs.len() - 1;
                self.tab_cursor = self.current;
                self.act(Editor)
            }
            Close | Quit => {
                let quit = a == Quit;
                if self.tab().cell.pending.is_some()
                    || quit && self.tabs.iter().any(|t| t.cell.pending.is_some())
                {
                    self.notice = "Wait for the write to finish.".into();
                    return;
                }
                if quit && (self.exporting.is_some() || self.clipboard.is_some()) {
                    self.notice = "Wait for the export or copy to finish".into();
                    return;
                }
                if self.tab().query.run.is_some()
                    || quit && self.tabs.iter().any(|t| t.query.run.is_some())
                {
                    self.notice = "Query running. Cancel with F6 before closing.".into();
                    return;
                }
                if self.tab().saving.is_some()
                    || quit && self.tabs.iter().any(|t| t.saving.is_some())
                {
                    self.notice = "Saving file. Wait before closing.".into();
                    return;
                }
                let confirm = |t: &Tab| t.editor.dirty() || t.query.transaction;
                if confirm(self.tab()) || quit && self.tabs.iter().any(confirm) {
                    if !self.too_small {
                        self.dialog = Some(Dialog::Discard(quit));
                    }
                } else {
                    self.close(quit)
                }
            }
            Editor => {
                self.focus(3);
                self.editing = true
            }
            EditorCommand(c) => self.editor_command(c),
            Complete(i) => self.active().editor.accept(i),
            Suggest => self.active().editor.suggest(),
            Undo | Redo => self.active().editor.key(crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Char(if a == Undo { 'z' } else { 'y' }),
                crossterm::event::KeyModifiers::CONTROL,
            )),
            ToggleSyntax | SyntaxStep(_) | SyntaxJump(_) | SyntaxDetails => self.syntax_action(a),
            ToggleSqlcmd => {
                if self.live() {
                    self.active().sqlcmd = !self.tab().sqlcmd;
                    self.notice = if self.tab().sqlcmd {
                        "SQLCMD on · F5 reviews expanded SQL"
                    } else {
                        "SQLCMD off"
                    }
                    .into();
                }
            }
            FormatSql | RunStatement => self.sql_tool(a == FormatSql),
            Transactions => {
                if self.live() {
                    self.dialog_scroll = 0;
                    self.dialog = Some(Dialog::Transactions);
                }
            }
            ReviewTransaction(action) => self.review_transaction(action),
            PlanTree if self.tab().has_plan() => {
                self.focus(4);
                self.dialog = Some(Dialog::Plan(Box::new(crate::plan::Panel::open(self.tab()))));
            }
            PlanTree | PlanCommand(_) => {}
            Estimate | ProfileQuery => {
                if self.live() {
                    use db::execution::Mode;
                    self.run_editor(if a == Estimate {
                        Mode::Estimate
                    } else {
                        Mode::Profile
                    });
                }
            }
            RunLarge => {
                if self.live() {
                    self.run_large();
                }
            }
            Run => {
                if self.live() {
                    self.run_editor(db::execution::Mode::Run);
                    return;
                }
                if self.tab().job.is_some() {
                    return;
                }
                self.active().editor.choices.clear();
                let tab = self.tab();
                let sql = tab.editor.selected().unwrap_or_else(|| tab.editor.text());
                if sql.trim().is_empty() {
                    self.notice = "No SQL to run".into()
                } else if tab.target == 3 {
                    self.dialog = Some(Dialog::Prod(sql))
                } else {
                    self.active().execute(sql);
                    self.remember();
                }
            }
            LiveStats => {
                if self.tab().query.can_monitor() && self.tab().status != "Cancelling" {
                    self.focus(4);
                    let tab = &mut self.tabs[self.current];
                    let source = &self.sources[tab.target];
                    let q = &mut tab.query;
                    if q.stats.take().is_none() {
                        q.stats_top = 0;
                        q.stats = Some(
                            q.run
                                .as_ref()
                                .unwrap()
                                .monitor(source.profile.clone(), source.login),
                        );
                    }
                }
            }
            ScrollStats(delta) => {
                let q = &mut self.active().query;
                q.stats_top = q.stats_top.saturating_add_signed(delta);
            }
            Cancel => {
                self.active().query.stats = None;
                if let Some(run) = &self.tab().query.run {
                    run.cancel();
                    self.active().status = "Cancelling"
                } else {
                    self.stop_demo(self.current);
                }
            }
            Agents => self.dialog = Some(Dialog::Agents),
            Palette => self.dialog = Some(Dialog::Palette(crate::palette::Panel::new(self))),
            PickCommand(_) | SearchSchema(_) | SearchType(_) | PickObject(_) => {}
            Help => self.dialog = Some(Dialog::Help(crate::help::Panel::new(self))),
            Shortcuts(_) => {}
            Filter => {
                self.focus(4);
                self.dialog = Some(Dialog::Filter(self.tab().grid.filter.clone()))
            }
            Clear => {
                let g = &mut self.active().grid;
                g.filter.clear();
                g.refresh()
            }
            ChangeResult(delta) => {
                self.focus(4);
                self.active().change_result(delta)
            }
            ScrollMessages(delta) => {
                let q = &mut self.active().query;
                q.scroll = q.scroll.saturating_add_signed(delta);
            }
            Results | Messages => {
                self.active().query.stats = None;
                self.focus(4);
                self.active().grid.messages = a == Messages
            }
            Columns if self.tab().can_arrange() => {
                self.focus(4);
                self.dialog = Some(Dialog::Columns(crate::columns::Panel {
                    column: self.tab().grid.col,
                    message: "",
                }));
            }
            Columns => self.notice = "Select a finished result grid first.".into(),
            CompareData => self.open_comparison(),
            ColumnCommand(_) | CompareCommand(_) => {}
            Sum => {
                if !self.tab().grid.messages
                    && let Some(view) = radverk::export::View::selection(&self.tab().grid)
                {
                    self.dialog_scroll = 0;
                    self.dialog = Some(Dialog::Summary(
                        Some(start(move || view.sum())),
                        "Summing selection…".into(),
                    ));
                } else {
                    self.notice = "Select cells in Results first.".into();
                }
            }
            Sort(i) => self.active().grid.sort_by(i),
            Fit(i) => self.active().grid.fit(i),
            Pin => {
                let g = &mut self.active().grid;
                g.toggle_pin(g.col)
            }
            Width(n) => {
                let g = &mut self.active().grid;
                let w = &mut g.cols[g.col].width;
                *w = w.saturating_add_signed(n).clamp(5, 60)
            }
            Cell(r, c) => {
                self.focus(4);
                self.active().grid.select(r, c, false)
            }
            Detail => {
                self.focus(4);
                let g = &mut self.active().grid;
                g.detail = !g.detail && !g.visible.is_empty();
                g.scroll = None
            }
            ScrollDetail(delta) => {
                let g = &mut self.active().grid;
                if g.detail {
                    g.scroll = Some(g.scroll.unwrap_or(0).saturating_add_signed(delta));
                }
            }
            Move(x, y) => self.active().grid.step(x, y, false),
            Edit => self.edit_cell(),
            InsertRow => self.insert_row(),
            ImportCsv => self.import_csv(),
            DeleteRow => self.delete_row(),
            RowField(_) | DefaultValue => {}
            ToggleNull | ClearValue => {}
            Layout | Maximize | ResetLayout => self.layout_action(a),
            Resize(_) | Adjust(..) | Divider(_) | Inspector | Dismiss | Confirm
            | ScrollReview(_) => {}
        }
    }
}
