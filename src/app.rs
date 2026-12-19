mod action;
mod dispatch;
mod lifecycle;
mod tab;

pub use crate::dialog::Dialog;
pub use action::Action;
pub use tab::Tab;

use crate::{
    cli::Launch,
    demo,
    files::{self, Document},
    grid::Grid,
    workspace::{Databases, Job, Source, poll, start},
};
use radverk::db;
use ratatui::layout::Rect;
use std::{collections::VecDeque, path::PathBuf, time::Instant};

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
}
