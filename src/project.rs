pub mod build;
pub mod navigation;
use crate::{
    app::{Action, App, Dialog},
    workspace::{Job, poll, start},
};
use build::{Artifact, Files, Item};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers as Mods};
use radverk::storage::Environment;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{self, Receiver},
    },
    time::Instant,
};
use tokio_util::sync::CancellationToken;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Command {
    Back,
    Build,
    Analyze,
    Trust,
    Toggle,
    Open,
    Publish,
    Cancel,
    Move(isize),
    Select(usize),
    Browse,
    Find,
    New,
    Cycle,
}

#[derive(Default)]
pub struct Project {
    pub files: Option<Files>,
    pub review: Option<Command>,
    pub issues: Vec<Item>,
    pub package: Option<Arc<Artifact>>,
    pub selected: usize,
    pub diagnostics: bool,
    pub matches: Option<Vec<navigation::Hit>>,
    search: Option<Job<navigation::Matches>>,
    pub status: &'static str,
    pub progress: String,
    pub started: Option<Instant>,
    loading: Option<Job<Files>>,
    build: Option<Job<build::Report>>,
    updates: Option<Receiver<String>>,
    stop: CancellationToken,
}

impl Drop for Project {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

impl Project {
    pub fn busy(&self) -> bool {
        self.loading.is_some() || self.build.is_some() || self.search.is_some()
    }
    pub fn count(&self) -> usize {
        if let Some(items) = &self.matches {
            items.len()
        } else if self.diagnostics {
            self.issues.len()
        } else {
            self.files.as_ref().map_or(0, |f| f.scripts.len())
        }
    }
    pub fn tick(&mut self) {
        if let Some(result) = poll(&mut self.search) {
            match result {
                Ok(found) => {
                    self.files = Some(found.files);
                    self.matches = Some(found.hits);
                    self.status = found.status;
                    self.selected = 0;
                }
                Err(e) => self.status = e.message(),
            }
        }
        if let Some(result) = poll(&mut self.loading) {
            match result {
                Ok(files) => {
                    self.files = Some(files);
                    self.status = "Project opened. No build started.";
                }
                Err(e) => self.status = e.message(),
            }
        }
        if let Some(rx) = &self.updates {
            for message in rx.try_iter().take(32) {
                self.progress = message;
            }
        }
        if let Some(result) = poll(&mut self.build) {
            self.updates = None;
            self.started = None;
            self.progress.clear();
            if self.stop.is_cancelled() {
                self.status = "Cancelled. No package available.";
                return;
            }
            match result {
                Err(e) => self.status = e.message(),
                Ok(report) => {
                    self.files = Some(report.files);
                    self.issues = report.diagnostics;
                    self.diagnostics = !self.issues.is_empty();
                    self.selected = 0;
                    self.status = report.status;
                    self.package = report.artifact;
                }
            }
        }
    }

    pub fn key(k: KeyEvent) -> Option<Action> {
        use Command as C;
        use KeyCode::*;
        if k.code == Char('o') && k.modifiers == Mods::CONTROL {
            return Some(Action::ProjectCommand(C::Browse));
        }
        if k.modifiers.intersects(Mods::CONTROL | Mods::ALT) {
            return None;
        }
        Some(Action::ProjectCommand(match k.code {
            _ if crate::dialog::input::confirms(k) => C::Trust,
            Esc => C::Back,
            F(6) => C::Cancel,
            Enter => C::Open,
            Tab | BackTab => C::Toggle,
            Left | Right if k.modifiers.is_empty() => C::Toggle,
            Char('/') => C::Find,
            Char('n') => C::New,
            Char('b') => C::Build,
            Char('a') => C::Analyze,
            Char('p') => C::Publish,
            Char('o') => C::Browse,
            Up => C::Move(-1),
            Down => C::Move(1),
            Home => C::Move(isize::MIN),
            End => C::Move(isize::MAX),
            PageUp => C::Move(-8),
            PageDown => C::Move(8),
            _ => return None,
        }))
    }
}

impl App {
    pub fn load_project(&mut self, path: PathBuf) {
        self.project = Project::default();
        self.project.status = "Reading SQL project…";
        self.project.loading = Some(start(move || build::open(path)));
        self.dialog = Some(Dialog::Project(None));
        self.last_click = None;
    }
    pub fn project_action(&mut self, cmd: Command) {
        use Command as C;
        let p = &mut self.project;
        if p.busy() {
            if matches!(cmd, C::Back | C::Cancel) {
                if p.search.take().is_some() {
                    p.stop.cancel();
                    p.status = "Search cancelled.";
                    return;
                }
                if p.loading.take().is_some() {
                    self.dialog = None;
                    return;
                }
                p.stop.cancel();
                p.status = "Cancelling…";
            }
            return;
        }
        if let Some(Dialog::Project(Some(prompt))) = &mut self.dialog {
            match cmd {
                C::Back => self.dialog = Some(Dialog::Project(None)),
                C::Cycle => {
                    if let Some(i) = &mut prompt.template {
                        *i = (*i + 1) % navigation::TYPES.len()
                    }
                }
                C::Open => {
                    let text = prompt.text.trim();
                    if text.is_empty() || text.chars().count() > 257 {
                        prompt.error = "Enter a name of up to 257 characters.";
                        return;
                    }
                    if let Some(kind) = prompt.template {
                        let Some(sql) = navigation::draft(kind, text) else {
                            prompt.error =
                                "Use name or schema.name without brackets, up to 128 per part.";
                            return;
                        };
                        self.dialog = None;
                        self.new_tab();
                        self.active().editor.insert(&sql);
                        self.active().editor.jump_to_location(1, 1);
                        self.notice = "Unsaved template. Save as .sql in the project.".into();
                    } else if let Some(files) = &p.files {
                        let path = files.project.clone();
                        let query = text.to_owned();
                        p.stop = CancellationToken::new();
                        let stop = p.stop.clone();
                        p.search = Some(start(move || navigation::search(path, query, stop)));
                        p.status = "Searching saved SQL scripts…";
                        self.dialog = Some(Dialog::Project(None));
                    }
                }
                _ => {}
            }
            return;
        }
        let approved = p.review.is_some() && cmd == C::Trust;
        let cmd = if let Some(action) = p.review {
            match cmd {
                C::Trust => {
                    p.review = None;
                    action
                }
                C::Back | C::Cancel => {
                    p.review = None;
                    return;
                }
                _ => return,
            }
        } else {
            cmd
        };
        match cmd {
            C::New | C::Find if p.files.is_some() => {
                self.dialog = Some(Dialog::Project(Some(navigation::Prompt {
                    template: (cmd == C::New).then_some(0),
                    ..Default::default()
                })));
            }
            C::Back | C::Toggle if p.matches.is_some() => {
                p.matches = None;
                p.selected = 0;
                p.status = "Back to project.";
            }
            C::Back => self.dialog = None,
            C::Browse => self.picker(false, false, None),
            C::Move(d) => {
                p.selected = p
                    .selected
                    .saturating_add_signed(d)
                    .min(p.count().saturating_sub(1))
            }
            C::Select(i) if i < p.count() => p.selected = i,
            C::Toggle => {
                p.selected = 0;
                p.diagnostics = !p.diagnostics;
            }
            C::Open => {
                let Some(files) = &p.files else { return };
                let (path, jump) = if let Some(items) = &p.matches {
                    let Some(hit) = items.get(p.selected) else {
                        return;
                    };
                    let path = hit.path.clone();
                    if self.tabs.iter().any(|t| {
                        t.file.as_ref().is_some_and(|f| f.path == path)
                            && (t.editor.dirty() || t.saving.is_some())
                    }) {
                        p.status = "Unsaved changes. Save this script and repeat the search.";
                        return;
                    }
                    (path, Some(hit.jump))
                } else if p.diagnostics {
                    let Some((path, line, col)) =
                        p.issues.get(p.selected).and_then(|i| i.location.clone())
                    else {
                        p.status = "No project script at this location.";
                        return;
                    };
                    (
                        path,
                        Some(navigation::Jump {
                            line,
                            column: col,
                            version: None,
                        }),
                    )
                } else {
                    let Some(path) = files.scripts.get(p.selected) else {
                        return;
                    };
                    (path.clone(), None)
                };
                if self.opening.is_some() {
                    p.status = "Wait for the file to open.";
                    return;
                }
                self.dialog = None;
                self.open_at(path, None, jump);
            }
            C::Build | C::Analyze | C::Publish => {
                let Some(files) = &p.files else { return };
                let project = files.project.clone();
                let dir = project.parent().unwrap();

                if self.tabs.iter().any(|t| {
                    t.file.as_ref().is_some_and(|f| f.path.starts_with(dir))
                        && (t.editor.dirty() || t.saving.is_some())
                }) {
                    p.status = "Save project scripts with Ctrl+S before building or publishing.";
                    return;
                }
                if cmd == C::Publish {
                    let Some(package) = p.package.clone() else {
                        p.status = "Build successfully before publishing.";
                        return;
                    };
                    let Some(db) = self
                        .databases
                        .as_ref()
                        .and_then(|dbs| dbs.entries.get(self.table))
                        .filter(|db| db.accessible && db.change_key.is_some())
                    else {
                        p.status =
                            "Esc → Objects → d DBs. Select a user database, then reopen Project.";
                        return;
                    };
                    let source = &self.sources[self.target];
                    if source.retired
                        || !matches!(
                            source.profile.environment,
                            Environment::Dev | Environment::Local
                        )
                    {
                        p.status = "Select a LOCAL or DEV profile and a user database in DBs.";
                        return;
                    }
                    self.review_project(package, db.clone());
                    return;
                }
                if !approved {
                    p.review = Some(cmd);
                    return;
                }
                p.matches = None;
                p.package = None;
                p.selected = 0;
                p.diagnostics = false;
                p.issues.clear();
                let analyze = cmd == C::Analyze;
                p.status = if analyze {
                    "Analyzing SQL project…"
                } else {
                    "Building SQL project…"
                };
                p.progress.clear();
                p.started = Some(Instant::now());
                p.stop = CancellationToken::new();
                let stop = p.stop.clone();
                let (tx, rx) = mpsc::sync_channel(32);
                p.updates = Some(rx);
                p.build = Some(start(move || build::run(project, analyze, stop, tx)));
            }
            _ => {}
        }
    }
}
