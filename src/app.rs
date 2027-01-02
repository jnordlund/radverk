mod action;
mod dispatch;
mod lifecycle;
mod pane;
mod status;
mod tab;

pub use crate::dialog::Dialog;
pub use action::Action;
pub use pane::Pane;
pub use status::Status;
pub use tab::Tab;

use crate::{
    cli::{Launch, NextLaunch},
    demo,
    files::{self, Document},
    grid::Grid,
    workspace::{Databases, Job, Source, start},
};
use radverk::storage::Environment;
use ratatui::layout::Rect;
use std::{collections::VecDeque, path::PathBuf, time::Instant};

pub(crate) struct OpenedFile {
    target: usize,
    started: Instant,
    doc: Document,
    placeholder: Option<uuid::Uuid>,
    jump: Option<crate::project::navigation::Jump>,
}

pub struct App {
    pub closing: crate::closing::Plan,
    pub recovery: crate::recovery::Recovery,
    pub places: files::picker::Places,
    pub agents: crate::collab::Hub,
    pub prompt_passwords: bool,
    pub styles: crate::sql_tools::styles::Styles,
    pub sql_worker: crate::sql_tools::Worker,
    pub syntax: crate::syntax::Live,
    pub inspector: crate::inspector::Inspector,
    pub workspace: Option<crate::restore::Workspace>,
    pub sources: Vec<Source>,
    pub connections: crate::connections::Connections,
    pub databases: Option<Databases>,
    pub recent_files: std::collections::BTreeMap<(&'static str, String), std::time::Instant>,
    pub usage: std::collections::BTreeMap<String, crate::library::quick::Usage>,
    pub quick: radverk::storage::Result<crate::library::quick::Bindings>,
    pub library_root: radverk::storage::Result<PathBuf>,
    pub inbox: crate::jobs::Inbox,
    pub settings: crate::settings::Settings,
    pub result_layouts: crate::settings::Local<crate::columns::Layouts>,
    pub project: crate::project::Project,
    pub(crate) opening: Option<Job<OpenedFile>>,
    pub tabs: Vec<Tab>,
    pub current: usize,
    pub target: usize,
    pub table: usize,
    pub expanded: Option<usize>,
    pub column_offset: usize,
    pub focus: Pane,
    pub editing: bool,
    pub too_small: bool,
    pub backup_folders: Vec<(radverk::storage::Profile, String)>,
    pub bacpac: Option<Box<crate::provision::Form>>,
    pub dialog: Option<Dialog>,
    pub dialog_scroll: u16,
    pub quit: bool,
    pub next_launch: Option<NextLaunch>,
    pub notice: String,
    pub clipboard: Option<Job<()>>,
    pub export_selection: bool,
    pub formats: crate::transfer::Formats,
    pub minimized_profiler: Option<Box<crate::profiler::Panel>>,
    pub profiler_filters: crate::settings::Local<[Option<[String; 3]>; 3]>,
    pub comparison: crate::settings::Local<Option<crate::compare::Preset>>,
    pub exporting: Option<Job<String>>,
    pub completion: Option<crate::editor::completion::Request>,
    pub procedure_inputs: crate::procedure::Session,
    pub find_history: Vec<String>,
    pub history: VecDeque<crate::history::Entry>,
    pub history_store: Option<crate::history::Store>,
    pub hits: Vec<(Rect, Action)>,
    pub panels: [Rect; 5],
    pub page: usize,
    pub drag: Option<(Action, u16, u16, u16)>,
    pub last_click: Option<(Instant, Action, u16, u16)>,
    pub viewport: Rect,
    pub splits: crate::layout::Splits,
    pub layout: crate::layout::Preferences,
    pub sidebar_override: Option<bool>,
    pub recent_commands: Vec<Action>,
    pub sidebar_return: Option<Pane>,
    pub maximized: bool,
    pub tab_cursor: usize,
}
impl App {
    pub fn new() -> Self {
        let target = demo::target(Environment::Dev);
        let mut active = Tab::new("active.sql", target, demo::SAMPLE, 0, 0);
        active.execute(demo::SAMPLE.into());
        active.grid.select(1, 1, false);
        active.grid.detail = true;
        active.grid.detail_needs_layout = true;
        Self {
            closing: Default::default(),
            recovery: Default::default(),
            places: Default::default(),
            agents: Default::default(),
            prompt_passwords: false,
            styles: Default::default(),
            sql_worker: Default::default(),
            syntax: Default::default(),
            inspector: Default::default(),
            workspace: None,
            sources: vec![],
            connections: Default::default(),
            databases: None,
            recent_files: Default::default(),
            usage: Default::default(),
            quick: Ok(Default::default()),
            library_root: radverk::storage::Profiles::path().map(|p| p.with_file_name("library")),
            inbox: Default::default(),
            settings: Default::default(),
            result_layouts: crate::settings::Local::new("columns.json"),
            project: Default::default(),
            opening: None,
            tabs: vec![
                active,
                Tab::new("queue.sql", target, &demo::preview(2), 2, 0),
                Tab::new("wide.sql", target, demo::WIDE, 3, 0),
            ],
            current: 0,
            target,
            table: 0,
            expanded: Some(0),
            column_offset: 0,
            focus: Pane::Results,
            editing: false,
            too_small: false,
            backup_folders: vec![],
            bacpac: None,
            dialog: None,
            dialog_scroll: 0,
            quit: false,
            next_launch: None,
            notice: String::new(),
            clipboard: None,
            export_selection: false,
            formats: Default::default(),
            minimized_profiler: None,
            profiler_filters: crate::settings::Local::new("profiler-filters.json"),
            comparison: crate::settings::Local::new("comparison.json"),
            exporting: None,
            completion: None,
            procedure_inputs: Default::default(),
            find_history: vec![],
            history: VecDeque::new(),
            history_store: None,
            hits: vec![],
            panels: [Rect::default(); 5],
            page: 1,
            drag: None,
            last_click: None,
            viewport: Rect::new(0, 0, 80, 21),
            splits: Default::default(),
            layout: Default::default(),
            sidebar_override: None,
            recent_commands: vec![],
            sidebar_return: None,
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
        {
            app.prompt_passwords = true;
        }
        app.target = launch.target;
        app.focus = Pane::Objects;
        app.expanded = None;
        app.tabs = vec![app.blank(app.target, "untitled", "")];
        use crate::restore::Workspace;
        let id = app.sources[launch.target].profile.id.clone();
        let restored = Workspace::for_profile(&id).and_then(|path| Workspace::load(path, &mut app));
        if let Err(reason) = restored {
            app.notice = reason.into();
            app.focus(Pane::Connections);
        }
        use crate::cli::OpenMode;
        // Recovery needs only local files, even if the workspace is missing or
        // unreadable. Keep every Source disconnected until an explicit action.
        if launch.mode == OpenMode::Recover {
            app.recovery.pending_review = true;
            if restored.is_ok() {
                app.notice = "Local recovery · Disconnected".into();
            }
            return app;
        }
        if launch.mode != OpenMode::Restore && restored.is_ok() {
            // The restored tree and active tab can both point at another database.
            app.select_target(launch.target);
            match launch.mode {
                OpenMode::NewQuery if restored == Ok(true) => app.act(Action::New),
                OpenMode::NewQuery => app.act(Action::Editor),
                OpenMode::Browse => app.act(Action::ListDatabases),
                OpenMode::Restore | OpenMode::Recover => unreachable!(),
            }
            return app;
        }
        if restored != Ok(false) && launch.database.is_none() && launch.file.is_none() {
            if restored == Ok(true) {
                app.reconnect_restored(launch.target);
            }
            return app;
        }
        // Explicit arguments take precedence. Never retarget a restored tab.
        let target = launch
            .database
            .as_deref()
            .and_then(|db| app.database_target(&id, db))
            .unwrap_or(launch.target);
        let placeholder = app.select_launch_tab(target, restored == Ok(true));
        if restored.is_ok() {
            app.focus(Pane::Objects);
            app.act(Action::Refresh);
        }
        if let Some(path) = launch.file {
            app.open_at(path, placeholder, None);
        }
        app
    }

    // A file read may stall or fail. F5 must already be safe on the first frame.
    fn select_launch_tab(&mut self, target: usize, restored: bool) -> Option<uuid::Uuid> {
        self.select_target(target);
        if !restored {
            self.tabs[0] = self.blank(target, "untitled", "");
        } else if let Some(index) = self.tabs.iter().position(|tab| {
            tab.target == target && tab.file.is_none() && tab.missing_file.is_none()
        }) {
            self.current = index;
            self.tab_cursor = index;
            return None;
        } else {
            self.tabs.push(self.blank(target, "untitled", ""));
            self.current = self.tabs.len() - 1;
            self.tab_cursor = self.current;
        }
        Some(self.tab().id)
    }

    pub(crate) fn reconnect_restored(&mut self, opened: usize) {
        // Only the profile explicitly opened has been authenticated for this launch.
        if self.sources[self.target].profile.id != self.sources[opened].profile.id {
            self.select_target(opened);
        }
        self.sources[self.target].refresh();
    }

    pub fn live(&self) -> bool {
        !self.sources.is_empty()
    }
    pub fn environment(&self, target: usize) -> Environment {
        if self.live() {
            self.sources[target].profile.environment
        } else {
            demo::TARGETS[target].0
        }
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
                tab.status = Status::ProfileChanged;
            }
            tab.grid = Grid::new(vec![crate::grid::Column::new("Preview", "", 16)], vec![]);
        }
        tab
    }
    pub fn file_tab(&self, target: usize, doc: Document) -> Tab {
        let mut tab = self.blank(target, "", doc.sql());
        tab.document(doc);
        tab
    }
    pub(crate) fn open(&mut self, path: PathBuf) {
        self.open_at(path, None, None);
    }

    pub(crate) fn open_at(
        &mut self,
        path: PathBuf,
        placeholder: Option<uuid::Uuid>,
        jump: Option<crate::project::navigation::Jump>,
    ) {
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
        self.opening = Some(start(move || {
            let path = radverk::expand_home(path)?;
            let started = Instant::now();
            let doc = files::load(path.clone())?;
            if let Some(expected) = jump.and_then(|j| j.version)
                && (doc.path != path
                    || crate::project::navigation::version(&doc.original) != expected)
            {
                return Err("Script changed. Please repeat the search.".into());
            }
            Ok(OpenedFile {
                jump,
                target,
                started,
                doc,
                placeholder,
            })
        }));
    }
    pub fn tab(&self) -> &Tab {
        &self.tabs[self.current]
    }
    pub fn active(&mut self) -> &mut Tab {
        &mut self.tabs[self.current]
    }

    pub fn focus(&mut self, pane: Pane) {
        if pane.in_sidebar() {
            if self.sidebar_override == Some(false) {
                self.sidebar_override = None;
            }
            self.sidebar_return = None;
        }
        self.focus = pane;
        self.editing = false;
        self.active().editor.cancel_choices();
        if pane == Pane::Queries {
            self.tab_cursor = self.current
        }
    }
    pub(crate) fn stop_demo(&mut self, index: usize) {
        let tab = &mut self.tabs[index];
        if tab.job.take().is_some() {
            tab.grid.partial = true;
            tab.status = Status::CancelledPartial;
            tab.ms = tab.start.elapsed().as_millis();
            crate::history::finish(&mut self.history, tab);
        }
    }
    pub(crate) fn close(&mut self, quit: bool) {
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
        self.focus(Pane::Queries)
    }
}
