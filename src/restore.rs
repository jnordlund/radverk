//! Workspace layout, file references and destinations survive a normal exit.
use crate::{
    app::{App, Pane, Tab},
    files,
    workspace::Source,
};
use radverk::storage::IoContext;
use radverk::storage::{Profiles, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};

fn at_start(v: &[usize; 4]) -> bool {
    *v == [0; 4]
}
const READ: &str = "Cannot read workspace. Original kept.";
const WRITE: &str = "Cannot save workspace.";
const CHANGED: &str = "Another session saved this workspace. Its changes were kept.";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Destination {
    profile: String,
    database: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedTab {
    target: Destination,
    file: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    interrupted: bool,
    #[serde(default, skip_serializing_if = "at_start")]
    position: [usize; 4],
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedLayout {
    #[serde(default)]
    preferences: crate::layout::Preferences,
    splits: crate::layout::Splits,
    maximized: Option<Pane>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    collapsed: std::collections::BTreeSet<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    layout: Option<SavedLayout>,
    active: usize,
    tree: Destination,
    tabs: Vec<SavedTab>,
}

// Each tab owns its receiver. Closing a tab drops its result, even if a new
// tab reuses the same position. Never join a worker stuck in a filesystem call.
fn read_documents(
    tabs: &mut [Tab],
    load: impl Fn(PathBuf) -> Result<files::Document> + Send + Sync + 'static,
) {
    let mut jobs = Vec::new();
    let mut directories = std::collections::HashMap::new();
    for tab in tabs.iter_mut() {
        let Some(path) = tab.missing_file.as_ref().filter(|p| p.is_absolute()) else {
            continue;
        };
        let (tx, rx) = mpsc::channel();
        tab.restoring = Some(rx);
        let order = directories.entry(path.parent()).or_insert(0);
        jobs.push((*order, path.clone(), tx));
        *order += 1;
    }
    // Try one file from each directory before queuing a second from the same share.
    jobs.sort_by_key(|job| job.0);
    let workers = jobs.len().min(4);
    let jobs = Arc::new(Mutex::new(jobs.into_iter()));
    let load = Arc::new(load);
    for _ in 0..workers {
        let jobs = jobs.clone();
        let load = load.clone();
        std::thread::spawn(move || {
            loop {
                let next = jobs.lock().unwrap().next();
                let Some((_, path, tx)) = next else { break };
                let _ = tx.send(load(path));
            }
        });
    }
    // Give fast files a single shared budget for the first frame.
    let deadline = Instant::now() + Duration::from_millis(100);
    for tab in tabs {
        if let Some(rx) = &tab.restoring
            && let Ok(result) = rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))
        {
            tab.restoring = None;
            tab.finish_restore(result);
        }
    }
}

pub struct PreviewTab {
    pub name: String,
    pub profile: Option<usize>,
    pub database: String,
    pub active: bool,
}

pub struct Workspace {
    path: PathBuf,
    previous: Option<Vec<u8>>,
}

fn read(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(data) => Ok(Some(data)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(radverk::storage::Error::io(READ, e)),
    }
}

impl Workspace {
    pub fn for_profile(id: &str) -> Result<PathBuf> {
        let id = uuid::Uuid::parse_str(id).map_err(|_| READ)?;
        Ok(Profiles::path()?
            .with_file_name("workspaces")
            .join(format!("{id}.json")))
    }

    // Only the workspace UUID is needed to highlight a profile at startup.
    // A missing hint must never prevent startup or change an explicit target.
    pub fn last_profile() -> Option<String> {
        let path = Profiles::path().ok()?.with_file_name("last-profile");
        let meta = path.symlink_metadata().ok()?;
        if !meta.is_file() || meta.len() != 36 {
            return None;
        }
        let id = fs::read_to_string(path).ok()?;
        uuid::Uuid::parse_str(&id).ok().map(|id| id.to_string())
    }

    pub fn remember(&self) -> std::io::Result<()> {
        let Some(id) = self
            .path
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| uuid::Uuid::parse_str(s).ok())
        else {
            return Ok(());
        };
        let Some(dir) = self.path.parent().and_then(Path::parent) else {
            return Ok(());
        };
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        write!(file, "{id}")?;
        file.persist(dir.join("last-profile"))?;
        Ok(())
    }

    // Read only the saved destinations and names. Never open a referenced document.
    pub fn preview(id: &str, profiles: &[radverk::storage::Profile]) -> Result<Vec<PreviewTab>> {
        use std::io::Read;
        const LIMIT: u64 = 8 * 1024 * 1024;
        let path = Self::for_profile(id)?;
        match path.symlink_metadata() {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Ok(m) if m.is_file() && m.len() <= LIMIT => {}
            _ => return Err(READ.into()),
        }
        let mut bytes = Vec::new();
        fs::File::open(path)
            .map_err(|_| READ)?
            .take(LIMIT + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| READ)?;
        if bytes.len() as u64 > LIMIT {
            return Err(READ.into());
        }
        let snapshot: Snapshot = serde_json::from_slice(&bytes).map_err(|_| READ)?;
        if snapshot.active >= snapshot.tabs.len() {
            return Err(READ.into());
        }
        Ok(snapshot
            .tabs
            .into_iter()
            .enumerate()
            .map(|(i, tab)| {
                let profile = profiles.iter().position(|p| {
                    if p.id != tab.target.profile {
                        return false;
                    }
                    let mut target = p.clone();
                    target.database.clone_from(&tab.target.database);
                    target.validate().is_ok()
                });
                PreviewTab {
                    name: tab
                        .file
                        .as_deref()
                        .and_then(Path::file_name)
                        .map_or_else(|| "untitled".into(), |n| n.to_string_lossy().into_owned()),
                    profile,
                    database: tab.target.database,
                    active: i == snapshot.active,
                }
            })
            .collect())
    }

    // Called from the database lookup worker. No documents are opened.
    pub fn last_database(id: &str) -> Option<String> {
        let bytes = read(&Self::for_profile(id).ok()?).ok()??;
        let snapshot: Snapshot = serde_json::from_slice(&bytes).ok()?;
        let active = &snapshot.tabs.get(snapshot.active)?.target;
        [active, &snapshot.tree]
            .into_iter()
            .find(|t| t.profile == id)
            .map(|t| t.database.clone())
    }

    // File I/O happens before the terminal starts and after it has been restored.
    pub fn load(path: PathBuf, app: &mut App) -> Result<bool> {
        Self::load_with(path, app, files::load)
    }

    pub(crate) fn load_with(
        path: PathBuf,
        app: &mut App,
        load: impl Fn(PathBuf) -> Result<files::Document> + Send + Sync + 'static,
    ) -> Result<bool> {
        let previous = read(&path)?;
        if let Some(data) = &previous {
            let snapshot: Snapshot = serde_json::from_slice(data).map_err(|_| READ)?;
            if snapshot.active >= snapshot.tabs.len() {
                return Err(READ.into());
            }
            snapshot.apply(app, load);
        }
        let restored = previous.is_some();
        app.workspace = Some(Self { path, previous });
        Ok(restored)
    }

    pub fn save(&self, app: &App) -> Result<()> {
        let target = |i: usize, database: Option<&String>| {
            let p = &app.sources[i].profile;
            Destination {
                profile: p.id.clone(),
                database: database.unwrap_or(&p.database).clone(),
            }
        };
        let snapshot = Snapshot {
            collapsed: app.connections.collapsed.clone(),
            layout: (app.maximized
                || app.splits != Default::default()
                || app.layout != Default::default())
            .then_some(SavedLayout {
                preferences: app.layout,
                splits: app.splits,
                maximized: app.maximized.then_some(app.focus),
            }),
            active: app.current,
            tree: target(app.target, None),
            tabs: app
                .tabs
                .iter()
                .map(|t| SavedTab {
                    target: target(t.target, t.query.database.as_ref()),
                    interrupted: !app.quit && t.editor.dirty(),
                    position: if t.file.is_some() {
                        t.editor.position()
                    } else {
                        t.restore_position
                    },
                    file: t
                        .file
                        .as_ref()
                        .map(|f| f.path.clone())
                        .or_else(|| t.missing_file.clone()),
                })
                .collect(),
        };
        let bytes = serde_json::to_vec_pretty(&snapshot).map_err(|_| WRITE)?;
        if self.previous.as_ref() == Some(&bytes) {
            return Ok(());
        }
        let dir = self.path.parent().ok_or(WRITE)?;
        fs::create_dir_all(dir).io_context(WRITE)?;
        let mut next = tempfile::NamedTempFile::new_in(dir).io_context(WRITE)?;
        next.write_all(&bytes).io_context(WRITE)?;
        let lock = fs::File::options()
            .create(true)
            .append(true)
            .open(self.path.with_extension("lock"))
            .io_context(WRITE)?;
        // Concurrent exits may be writing exactly the same snapshot. Compare
        // only after the other writer has finished, with a bounded exit delay.
        let deadline = Instant::now() + Duration::from_millis(500);
        loop {
            match lock.try_lock() {
                Ok(()) => break,
                Err(fs::TryLockError::WouldBlock) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(e) => return Err(radverk::storage::Error::io(CHANGED, e.into())),
            }
        }
        let current = read(&self.path)?;
        if current.as_ref() == Some(&bytes) {
            return Ok(());
        }
        if current != self.previous {
            return Err(CHANGED.into());
        }
        next.persist(&self.path).io_context(WRITE)?;
        Ok(())
    }
}

impl App {
    // Reload missing references additively. Never replace a live session.
    pub fn restore_previous(&mut self) {
        let Some(snapshot) = self
            .workspace
            .as_ref()
            .and_then(|w| w.previous.as_deref())
            .and_then(|s| serde_json::from_slice::<Snapshot>(s).ok())
        else {
            self.notice = "No previous workspace.".into();
            return;
        };
        for saved in snapshot.tabs {
            if let Some(path) = saved.file.filter(|p| p.is_absolute())
                && let Some(target) =
                    self.database_target(&saved.target.profile, &saved.target.database)
                && !self
                    .tabs
                    .iter()
                    .any(|t| t.target == target && t.document_path() == Some(&path))
            {
                let mut t = self.blank(target, "Loading", "");
                t.restore_position = saved.position;
                t.missing_file = Some(path.clone());
                t.restoring = Some(crate::workspace::start(move || files::load(path)));
                self.tabs.push(t);
            }
        }
        self.notice = "Previous workspace · existing tabs kept.".into()
    }
    // Source indices stay stable for existing tabs, including after database changes.
    pub fn database_target(&mut self, id: &str, database: &str) -> Option<usize> {
        if let Some(i) = self
            .sources
            .iter()
            .position(|s| s.profile.id == id && s.profile.database == database)
        {
            return Some(i);
        }
        let source = self.sources.iter().find(|s| s.profile.id == id)?;
        let mut profile = source.profile.clone();
        profile.database = database.into();
        profile.validate().ok()?;
        let mut extra = Source::new(profile);
        extra.login = source.login;
        self.sources.push(extra);
        Some(self.sources.len() - 1)
    }
}

impl Snapshot {
    fn apply(
        self,
        app: &mut App,
        load: impl Fn(PathBuf) -> Result<files::Document> + Send + Sync + 'static,
    ) {
        let mut skipped = 0;
        let mut tabs = Vec::new();
        let mut current = 0;
        let mut interrupted = Vec::new();
        for (i, saved) in self.tabs.into_iter().enumerate() {
            let target = app.database_target(&saved.target.profile, &saved.target.database);
            if saved.interrupted {
                interrupted.push((i + 1, target.map(|_| tabs.len())));
            }
            let Some(target) = target else {
                skipped += 1;
                continue;
            };
            if i == self.active {
                current = tabs.len();
            }
            let mut tab = app.blank(target, "untitled", "");
            tab.restore_position = saved.position;
            if let Some(path) = saved.file {
                let label = if path.is_absolute() {
                    "Loading"
                } else {
                    "Missing"
                };
                tab.name = format!(
                    "{label} · {}",
                    path.file_name().unwrap_or_default().to_string_lossy()
                );
                tab.missing_file = Some(path);
            }
            tabs.push(tab);
        }
        read_documents(&mut tabs, load);
        for (number, index) in interrupted {
            // Derive the warning from references only, before a launch file can replace a tab.
            let detail = match index.map(|i| &tabs[i]) {
                None => "Profile unavailable · tab skipped".into(),
                Some(t) if t.file.is_some() => format!("Saved version only · {}", t.name),
                Some(t) if t.missing_file.is_some() => t.name.clone(),
                Some(_) => "Untitled · empty editor".into(),
            };
            app.recovery
                .interrupted
                .push(format!("Previous tab {number} · {detail}"));
        }
        let missing = tabs
            .iter()
            .filter(|t| t.missing_file.is_some() && t.restoring.is_none())
            .count();
        if !tabs.is_empty() {
            app.tabs = tabs;
            app.current = current;
            app.tab_cursor = current;
        }
        app.target = app
            .database_target(&self.tree.profile, &self.tree.database)
            .unwrap_or(app.tab().target);
        app.connections.collapsed = self.collapsed;
        app.connections.group = crate::connections::paths(&app.sources[app.target].profile.group)
            .find(|path| app.connections.collapsed.contains(*path))
            .map(str::to_owned);
        let focus = self.layout.as_ref().and_then(|l| l.maximized);
        app.layout = self
            .layout
            .as_ref()
            .map(|l| l.preferences)
            .unwrap_or_default();
        app.sidebar_override = None;
        app.sidebar_return = None;
        app.splits = self.layout.map(|l| l.splits).unwrap_or_default();
        app.maximized = focus.is_some();
        app.focus(focus.unwrap_or(Pane::Connections));
        app.notice = if skipped + missing > 0 {
            format!("Skipped {skipped} tabs · {missing} unavailable files")
        } else if !app.recovery.interrupted.is_empty() {
            "Unsaved edits were not restored.".into()
        } else {
            "Restored".into()
        };
    }
}
