//! Each directory and preview owns its receiver. Navigating away drops the old reply.
use super::{Document, load};
use crate::{
    app::{Action, App, Dialog},
    dialog::input::PathInput,
    workspace::{Job, poll, start},
};
use crossterm::event::{KeyCode::*, KeyEvent};
use radverk::storage::{Profiles, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
};

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Places {
    pub pins: Vec<PathBuf>,
    recent: Vec<PathBuf>,
    folders: BTreeMap<String, PathBuf>,
    #[serde(skip)]
    pub host: String,
    #[serde(skip)]
    store: Option<(PathBuf, Option<String>)>,
    #[serde(skip)]
    changed: bool,
}
impl Places {
    pub fn read() -> Self {
        let host = fs::read_to_string("/etc/hostname")
            .ok()
            .or_else(|| {
                std::process::Command::new("/bin/hostname")
                    .output()
                    .ok()
                    .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            })
            .unwrap_or_default();
        let host = host.trim().to_owned();
        if host.is_empty() || host.contains('/') {
            return Self::default();
        }
        let mut places = Self::default();
        if let Ok(config) = Profiles::path() {
            let path = config.with_file_name(format!("places-{host}.json"));
            match fs::read_to_string(&path) {
                Ok(s) => {
                    if let Ok(saved) = serde_json::from_str::<Self>(&s) {
                        places = saved;
                        places.store = Some((path, Some(s)))
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    places.store = Some((path, None))
                }
                _ => {}
            }
        }
        places.host = host;
        places
    }
    pub fn persist(&self) -> Result<()> {
        if self.changed
            && let Some((path, old)) = &self.store
        {
            fs::create_dir_all(path.parent().unwrap())
                .map_err(|_| "Cannot create preferences folder.")?;
            let json = serde_json::to_string(self).map_err(|_| "Cannot save places.")?;
            if old.as_ref() == Some(&json) {
                return Ok(());
            }
            if let Err(error) = super::save(path.clone(), old.clone(), json.clone()) {
                if !super::conflict(error) {
                    return Err(error);
                }
                // Two sessions may remember exactly the same paths on exit.
                // Only accept an identical regular file, never overwrite a newer list.
                const CHANGED: &str =
                    "Another session saved different file locations. Its changes were kept.";
                let file = radverk::storage::lock_replacement(path, CHANGED)?;
                let mut current = Vec::new();
                file.take(json.len() as u64 + 1)
                    .read_to_end(&mut current)
                    .map_err(|_| CHANGED)?;
                if current != json.as_bytes() {
                    return Err(CHANGED.into());
                }
            }
        }
        Ok(())
    }
    pub fn remember(&mut self, profile: String, path: &Path) {
        if let Some(parent) = path.parent() {
            self.folders.insert(profile, parent.to_owned());
        }
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_owned());
        self.recent.truncate(24);
        self.changed = true;
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cmd {
    Move(isize),
    Pick(usize),
    Parent(usize),
    Complete,
    Mark,
    Hidden,
    Preview,
    Pin,
    Quick,
    Mkdir,
    Submit,
    Suggest,
}
impl From<Cmd> for Action {
    fn from(c: Cmd) -> Action {
        Action::PickFile(c)
    }
}
use Cmd::*;
pub struct Entry {
    pub path: PathBuf,
    pub dir: bool,
}
impl Entry {
    pub fn name(&self) -> String {
        self.path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string()
    }
}
pub struct Sample {
    pub meta: String,
    pub text: String,
}
fn preview(path: PathBuf) -> Result<Sample> {
    let fail = "Preview unavailable.";
    let meta = path.metadata().map_err(|_| fail)?;
    if !meta.is_file() {
        return Err(fail.into());
    }
    let mut bytes = Vec::new();
    fs::File::open(&path)
        .map_err(|_| fail)?
        .take(262144)
        .read_to_end(&mut bytes)
        .map_err(|_| fail)?;
    let clipped = meta.len() > bytes.len() as u64;
    let text = String::from_utf8_lossy(&bytes);
    let encoding = if std::str::from_utf8(&bytes).is_ok() {
        "UTF-8"
    } else {
        "Check encoding"
    };
    let date = meta
        .modified()
        .map(chrono::DateTime::<chrono::Local>::from)
        .map(|d| d.format("%F %R").to_string())
        .unwrap_or_default();
    let mut details = format!(
        "{} B · {}{} lines · {encoding} · {date}",
        meta.len(),
        text.lines().count(),
        if clipped { "+" } else { "" }
    );
    if project(&path) {
        details += &format!(
            " · Project · {} Build entries",
            text.matches("<Build ").count()
        )
    }
    Ok(Sample {
        meta: details,
        text: text
            .lines()
            .take(20)
            .map(|s| s.chars().take(160).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n"),
    })
}
fn project(p: &Path) -> bool {
    p.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("sqlproj"))
}
fn sql(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("sql"))
}
fn list(folder: PathBuf, quick: Option<Vec<PathBuf>>, hidden: bool) -> Result<Vec<Entry>> {
    if let Some(paths) = quick {
        return Ok(paths
            .into_iter()
            .map(|path| Entry {
                dir: path.is_dir(),
                path,
            })
            .collect());
    }
    let mut rows = vec![];
    for e in fs::read_dir(folder)
        .map_err(|_| "Cannot read folder.")?
        .flatten()
    {
        let path = e.path();
        if !hidden && e.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let dir = path.is_dir();
        if dir || sql(&path) || project(&path) {
            rows.push(Entry { path, dir })
        }
    }
    rows.sort_by_cached_key(|e| (!e.dir, e.name().to_lowercase()));
    Ok(rows)
}

pub struct Picker {
    input: PathInput,
    pub folder: PathBuf,
    pub hidden: bool,
    pub quick: bool,
    pub creating: bool,
    pub show: bool,
    rows: Vec<Entry>,
    pub filtered: Vec<usize>,
    pub cursor: Option<usize>,
    pub marked: Vec<PathBuf>,
    pub sample: Option<Sample>,
    pub status: String,
    pub suggested: String,
    listing: Option<Job<Vec<Entry>>>,
    reading: Option<Job<Sample>>,
    mkdir: Option<Job<PathBuf>>,
    batch: Option<Job<Vec<Document>>>,
    complete: bool,
    pub generation: u64,
    pub locate: Option<uuid::Uuid>,
    queue: std::collections::VecDeque<uuid::Uuid>,
    target: usize,
}
impl std::ops::Deref for Picker {
    type Target = PathInput;
    fn deref(&self) -> &PathInput {
        &self.input
    }
}
impl Picker {
    pub fn busy(&self) -> bool {
        self.listing.is_some()
            || self.reading.is_some()
            || self.mkdir.is_some()
            || self.batch.is_some()
    }
    pub fn row(&self, i: usize) -> Option<&Entry> {
        self.rows.get(*self.filtered.get(i)?)
    }
    fn selected(&self) -> Option<&Entry> {
        self.row(self.cursor?)
    }
    fn scan(&mut self, app: &App) {
        self.complete = false;
        self.cursor = None;
        self.sample = None;
        self.reading = None;
        self.rows.clear();
        self.filtered.clear();
        self.generation += 1;
        let (path, hidden) = (self.folder.clone(), self.hidden);
        let quick = self.quick.then(|| {
            let mut paths = app.places.pins.clone();
            for p in app.places.recent.iter().chain(
                app.tabs
                    .iter()
                    .filter_map(|t| t.file.as_ref().map(|d| &d.path)),
            ) {
                if !paths.contains(p) {
                    paths.push(p.clone())
                }
            }
            paths
        });
        self.status = "Reading…".into();
        self.listing = Some(start(move || list(path, quick, hidden)));
    }
    fn filter(&mut self) {
        self.cursor = None;
        self.generation += 1;
        self.sample = None;
        self.reading = None;
        let q = self.value.to_lowercase();
        self.filtered = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                if self.quick {
                    r.path.to_string_lossy().to_lowercase().contains(&q)
                } else {
                    r.name().to_lowercase().contains(&q)
                }
            })
            .map(|(i, _)| i)
            .collect();
    }
    fn select(&mut self, i: usize) {
        let Some(row) = self.row(i) else { return };
        let path = row.path.clone();
        let file = !row.dir;
        self.cursor = Some(i);
        self.sample = None;
        self.status.clear();
        self.reading = (file && self.show && (sql(&path) || project(&path)))
            .then(|| start(move || preview(path)));
    }
    fn visit(&mut self, app: &App, path: PathBuf) {
        self.folder = path;
        self.quick = false;
        self.input = Default::default();
        self.scan(app)
    }
    fn complete(&mut self) {
        if let Some(i) = self
            .cursor
            .or_else(|| (!self.filtered.is_empty()).then_some(0))
        {
            let row = self.row(i).unwrap();
            let text = row.path.to_str().map(str::to_owned);
            if let Some(text) = text {
                self.input = Default::default();
                self.input.paste(text)
            }
            self.select(i)
        }
    }
    pub fn paste(&mut self, text: String) {
        if self.batch.is_some() || self.mkdir.is_some() {
            return;
        }
        self.input.paste(text);
        self.complete = false;
        self.filter();
        if self.rejected {
            self.listing = None;
            self.status.clear()
        }
    }
    pub fn key(&mut self, k: KeyEvent, scroll: &mut u16) -> Option<Action> {
        if self.batch.is_some() || self.mkdir.is_some() {
            return (k.code == Esc).then_some(Action::Dismiss);
        }
        let cmd = match k.code {
            Enter => Submit,
            Esc => return Some(Action::Dismiss),
            _ if self.creating => return self.input.key(k, scroll),
            Tab => Complete,
            BackTab => Parent(1),
            Up => Move(-1),
            Down => Move(1),
            PageDown => Move(6),
            PageUp => Move(-6),
            F(2) => Quick,
            F(3) => Preview,
            F(4) => Hidden,
            F(6) => Pin,
            F(7) => Mkdir,
            F(8) => Mark,
            F(9) => Suggest,
            _ => {
                let a = self.input.key(k, scroll);
                if matches!(k.code, Char(_) | Backspace) {
                    self.filter();
                    self.complete = false
                }
                return a;
            }
        };
        Some(cmd.into())
    }
    fn poll(&mut self, app: &mut App) -> bool {
        if let Some(res) = poll(&mut self.listing) {
            match res {
                Ok(rows) => {
                    self.rows = rows;
                    self.filter();
                    self.status.clear();
                    if self.complete {
                        self.complete = false;
                        self.complete()
                    }
                }
                Err(e) => self.status = e.into(),
            }
        }
        if let Some(res) = poll(&mut self.reading) {
            match res {
                Ok(s) => self.sample = Some(s),
                Err(e) => self.status = e.into(),
            }
        }
        if let Some(res) = poll(&mut self.mkdir) {
            match res {
                Ok(path) => {
                    self.creating = false;
                    self.visit(app, path)
                }
                Err(e) => self.status = e.into(),
            }
        }
        if let Some(res) = poll(&mut self.batch) {
            match res {
                Ok(docs) => {
                    for doc in docs {
                        app.places.remember(app.place_key(self.target), &doc.path);
                        if let Some(id) = self.locate
                            && let Some(t) = app.tabs.iter_mut().find(|t| {
                                t.id == id
                                    && t.missing_file.is_some()
                                    && !t.editor.dirty()
                                    && t.editor.revision == 0
                            })
                        {
                            t.finish_restore(Ok(doc));
                            continue;
                        }
                        let i = app
                            .tabs
                            .iter()
                            .position(|t| {
                                t.target == self.target && t.document_path() == Some(&doc.path)
                            })
                            .unwrap_or_else(|| {
                                app.tabs.push(app.file_tab(self.target, doc));
                                app.tabs.len() - 1
                            });
                        app.current = i;
                        app.tab_cursor = i;
                    }
                    app.focus(crate::app::Pane::Editor);
                    return false;
                }
                Err(e) => self.status = e.into(),
            }
        }
        true
    }
    fn command(&mut self, app: &mut App, save: bool, c: Cmd) -> bool {
        if self.batch.is_some() || self.mkdir.is_some() {
            return true;
        }
        if self.creating {
            if c == Submit
                && !self.rejected
                && !self.value.is_empty()
                && !self.value.contains('/')
                && !matches!(self.value.as_str(), "." | "..")
            {
                let path = self.folder.join(&self.value);
                self.mkdir = Some(start(move || {
                    fs::create_dir(&path).map_err(|_| "Cannot create folder.")?;
                    Ok(path)
                }))
            }
            return true;
        }
        match c {
            Move(d) => {
                let i = self
                    .cursor
                    .map_or(0, |i| i.saturating_add_signed(d))
                    .min(self.filtered.len().saturating_sub(1));
                self.select(i)
            }
            Pick(i) => self.select(i),
            Submit if self.rejected => {}
            Submit => {
                if let Some(row) = self.selected().filter(|e| e.dir) {
                    self.visit(app, row.path.clone());
                    return true;
                }
                let path = if let Some(row) = self.selected() {
                    row.path.clone()
                } else if !self.value.is_empty() {
                    let path = PathBuf::from(&self.value);
                    let path = if path.starts_with("~") {
                        match radverk::expand_home(path) {
                            Ok(p) => p,
                            Err(e) => {
                                self.status = e.into();
                                return true;
                            }
                        }
                    } else {
                        self.folder.join(path)
                    };
                    if self.value.ends_with('/') {
                        self.visit(app, path);
                        return true;
                    }
                    path
                } else {
                    self.folder.join(&self.suggested)
                };
                if save {
                    if app.tab().saving.is_some() {
                        self.status =
                            "Save in progress. Press Enter again when it finishes.".into();
                        return true;
                    }
                    let mut path = path;
                    if path.extension().is_none() {
                        path.set_extension("sql");
                    }
                    app.active().save(path, None);
                    app.next_save_as(std::mem::take(&mut self.queue));
                    return false;
                }
                if self.marked.is_empty() && self.cursor.is_none() && self.value.is_empty() {
                    app.notice = "A file path is required".into();
                    return false;
                }
                // A newer explicit selection supersedes an unfinished open.
                app.opening = None;
                if self.marked.is_empty() && self.locate.is_none() {
                    app.open(path);
                    return false;
                }
                let paths = if self.marked.is_empty() {
                    vec![path]
                } else {
                    self.marked.clone()
                };
                self.status = "Opening…".into();
                self.batch = Some(start(move || paths.into_iter().map(load).collect()))
            }
            Parent(n) => {
                if let Some(p) = self.folder.ancestors().nth(n) {
                    self.visit(app, p.to_owned())
                }
            }
            Hidden => {
                self.hidden ^= true;
                self.scan(app)
            }
            Preview => {
                self.show ^= true;
                if let Some(i) = self.cursor {
                    self.select(i)
                }
            }
            Quick => {
                self.quick ^= true;
                self.input = Default::default();
                self.scan(app)
            }
            Mark if !save && self.locate.is_none() => {
                if let Some(e) = self.selected().filter(|e| sql(&e.path) && !e.dir) {
                    let path = e.path.clone();
                    if self.marked.contains(&path) {
                        self.marked.retain(|p| *p != path)
                    } else if self.marked.len() < 32 {
                        self.marked.push(path)
                    }
                }
            }
            Pin => {
                let path = self
                    .selected()
                    .map_or_else(|| self.folder.clone(), |e| e.path.clone());
                if app.places.pins.contains(&path) {
                    app.places.pins.retain(|p| *p != path)
                } else {
                    app.places.pins.push(path)
                }
                app.places.changed = true;
                if self.quick {
                    self.scan(app)
                }
            }
            Mkdir => {
                self.creating = true;
                self.input = Default::default();
                self.filter()
            }
            Suggest if save => {
                self.input = Default::default();
                self.input.value = self.suggested.clone();
                self.filter()
            }
            Complete => {
                if self.value.contains('/') && !self.quick {
                    let Some((dir, name)) = self.value.rsplit_once('/') else {
                        return true;
                    };
                    let Ok(parent) = radverk::expand_home(PathBuf::from(format!("{dir}/"))) else {
                        return true;
                    };
                    let path = self.folder.join(parent);
                    let name = name.to_owned();
                    self.visit(app, path);
                    self.input.value = name;
                    self.complete = true;
                } else if self.listing.is_some() {
                    self.complete = true
                } else {
                    self.complete()
                }
            }
            _ => {}
        }
        true
    }
}
impl App {
    pub fn place_key(&self, target: usize) -> String {
        self.sources
            .get(target)
            .map_or_else(|| "demo".into(), |s| s.profile.id.clone())
    }
    pub fn picker(&mut self, save: bool, quick: bool, locate: Option<uuid::Uuid>) {
        let target = if save || locate.is_some() {
            self.tab().target
        } else {
            self.target
        };
        let folder = self
            .places
            .folders
            .get(&self.place_key(target))
            .cloned()
            .unwrap_or_else(|| PathBuf::from("."));
        let mut p = Box::new(Picker {
            folder,
            hidden: false,
            quick,
            creating: false,
            show: true,
            rows: vec![],
            filtered: vec![],
            cursor: None,
            marked: vec![],
            sample: None,
            status: String::new(),
            suggested: Path::new(&self.tab().name)
                .file_name()
                .and_then(|n| n.to_str())
                .filter(|n| !n.chars().any(char::is_control))
                .unwrap_or("untitled")
                .to_owned(),
            listing: None,
            reading: None,
            batch: None,
            mkdir: None,
            complete: false,
            generation: 0,
            input: Default::default(),
            locate,
            queue: Default::default(),
            target,
        });
        if p.folder == Path::new(".") {
            p.folder = std::env::current_dir().unwrap_or(p.folder)
        }
        p.scan(self);
        self.dialog = Some(Dialog::Path((save, p)));
    }
    // The remaining prompts belong to this dialog. Esc drops the queue.
    pub fn next_save_as(&mut self, mut queue: std::collections::VecDeque<uuid::Uuid>) {
        while let Some(id) = queue.pop_front() {
            let Some(i) = self.tabs.iter().position(|t| {
                t.id == id && t.file.is_none() && t.editor.dirty() && t.saving.is_none()
            }) else {
                continue;
            };
            self.act(Action::Switch(i));
            self.picker(true, false, None);
            if let Some(Dialog::Path((_, p))) = self.dialog.as_mut() {
                p.queue = queue
            }
            break;
        }
    }
    pub fn picker_action(&mut self, a: Option<Action>) {
        let Some(Dialog::Path((save, mut p))) = self.dialog.take() else {
            return;
        };
        let keep = match a {
            Some(Action::Dismiss) => false,
            Some(Action::Confirm) => p.command(self, save, Submit),
            Some(Action::PickFile(c)) => p.command(self, save, c),
            None => p.poll(self),
            _ => true,
        };
        if keep {
            self.dialog = Some(Dialog::Path((save, p)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn concurrent_places_accept_identical_saves_and_preserve_conflicts() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("places.json");
        for name in ["first.sql", "next.sql"] {
            let previous = fs::read_to_string(&path).ok();
            let session = |file: &str| {
                let mut places = Places {
                    store: Some((path.clone(), previous.clone())),
                    ..Default::default()
                };
                places.remember("profile".into(), &dir.path().join(file));
                places
            };
            session(name).persist().unwrap();
            let first = fs::read(&path).unwrap();
            session(name).persist().unwrap();
            assert!(session("other.sql").persist().is_err());
            assert_eq!(fs::read(&path).unwrap(), first);
        }
    }

    #[test]
    fn navigating_drops_late_listings_and_previews() {
        let mut app = App::new();
        app.picker(false, false, None);
        let Some(Dialog::Path((_, mut p))) = app.dialog.take() else {
            panic!()
        };
        let (old, rx) = std::sync::mpsc::channel();
        p.listing = Some(rx);
        let (old_sample, rx) = std::sync::mpsc::channel();
        p.reading = Some(rx);
        let dir = tempfile::tempdir().unwrap();
        p.visit(&app, dir.path().into());
        assert!(old.send(Ok(vec![])).is_err());
        assert!(
            old_sample
                .send(Ok(Sample {
                    meta: "stale".into(),
                    text: "stale".into()
                }))
                .is_err()
        );
        assert_eq!(p.folder, dir.path());
        assert!(p.sample.is_none());
    }
}
