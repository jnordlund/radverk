//! Workspace layout, file references and destinations survive a normal exit.
use crate::{app::App, files, workspace::Source};
use radverk::storage::{Profiles, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};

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
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedLayout {
    splits: crate::layout::Splits,
    maximized: Option<usize>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    layout: Option<SavedLayout>,
    active: usize,
    tree: Destination,
    tabs: Vec<SavedTab>,
}

struct PendingTab {
    target: usize,
    file: Option<PathBuf>,
    document: Option<files::Document>,
}

// Keep file reads independent of the UI and build editors in saved order.
fn read_documents(
    tabs: &mut [PendingTab],
    load: impl Fn(PathBuf) -> Result<files::Document> + Sync,
) {
    let mut files: Vec<_> = tabs.iter_mut().filter(|tab| tab.file.is_some()).collect();
    let read = |batch: &mut [&mut PendingTab]| {
        for tab in batch {
            if let Some(path) = &tab.file
                && path.is_absolute()
            {
                tab.document = load(path.clone()).ok();
            }
        }
    };
    if files.len() < 2 {
        return read(&mut files);
    }
    let chunk_size = files.len().div_ceil(4);
    std::thread::scope(|scope| {
        let (first, rest) = files.split_at_mut(chunk_size);
        for chunk in rest.chunks_mut(chunk_size) {
            scope.spawn(|| read(chunk));
        }
        read(first);
    });
}

pub struct Workspace {
    path: PathBuf,
    previous: Option<Vec<u8>>,
}

fn read(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(data) => Ok(Some(data)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(_) => Err(READ),
    }
}

impl Workspace {
    pub fn for_profile(id: &str) -> Result<PathBuf> {
        let id = uuid::Uuid::parse_str(id).map_err(|_| READ)?;
        Ok(Profiles::path()?
            .with_file_name("workspaces")
            .join(format!("{id}.json")))
    }

    // File I/O happens before the terminal starts and after it has been restored.
    pub fn load(path: PathBuf, app: &mut App) -> Result<bool> {
        Self::load_with(path, app, files::load)
    }

    pub(crate) fn load_with(
        path: PathBuf,
        app: &mut App,
        load: impl Fn(PathBuf) -> Result<files::Document> + Sync,
    ) -> Result<bool> {
        let previous = read(&path)?;
        if let Some(data) = &previous {
            let snapshot: Snapshot = serde_json::from_slice(data).map_err(|_| READ)?;
            if snapshot.active >= snapshot.tabs.len()
                || snapshot
                    .layout
                    .as_ref()
                    .and_then(|l| l.maximized)
                    .is_some_and(|i| i >= app.panels.len())
            {
                return Err(READ);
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
            layout: (app.maximized || app.splits != Default::default()).then_some(SavedLayout {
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
        fs::create_dir_all(dir).map_err(|_| WRITE)?;
        let mut next = tempfile::NamedTempFile::new_in(dir).map_err(|_| WRITE)?;
        next.write_all(&bytes).map_err(|_| WRITE)?;
        let lock = fs::File::options()
            .create(true)
            .append(true)
            .open(self.path.with_extension("lock"))
            .map_err(|_| WRITE)?;
        lock.try_lock().map_err(|_| CHANGED)?;
        if read(&self.path)? != self.previous {
            return Err(CHANGED);
        }
        next.persist(&self.path).map_err(|_| WRITE)?;
        Ok(())
    }
}

impl App {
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
    fn apply(self, app: &mut App, load: impl Fn(PathBuf) -> Result<files::Document> + Sync) {
        let mut skipped = 0;
        let mut missing = 0;
        let mut pending = Vec::new();
        let mut current = 0;
        for (i, saved) in self.tabs.into_iter().enumerate() {
            let Some(target) = app.database_target(&saved.target.profile, &saved.target.database)
            else {
                skipped += 1;
                continue;
            };
            if i == self.active {
                current = pending.len();
            }
            pending.push(PendingTab {
                target,
                file: saved.file,
                document: None,
            });
        }
        read_documents(&mut pending, load);
        let mut tabs = Vec::with_capacity(pending.len());
        for PendingTab {
            target,
            file,
            document,
        } in pending
        {
            if let Some(doc) = document {
                tabs.push(app.file_tab(target, doc));
                continue;
            }
            let mut tab = app.blank(target, "untitled", "");
            if let Some(path) = file {
                missing += 1;
                tab.name = format!(
                    "Missing · {}",
                    path.file_name().unwrap_or_default().to_string_lossy()
                );
                tab.missing_file = Some(path);
            }
            tabs.push(tab);
        }
        if !tabs.is_empty() {
            app.tabs = tabs;
            app.current = current;
            app.tab_cursor = current;
        }
        app.target = app
            .database_target(&self.tree.profile, &self.tree.database)
            .unwrap_or(app.tab().target);
        let focus = self.layout.as_ref().and_then(|l| l.maximized);
        app.splits = self.layout.map(|l| l.splits).unwrap_or_default();
        app.maximized = focus.is_some();
        app.focus(focus.unwrap_or(0));
        app.notice = if skipped + missing > 0 {
            format!("Skipped {skipped} tabs · {missing} unavailable files")
        } else if app.maximized && app.focus != 0 {
            "Restored · 1 then Enter to connect".into()
        } else {
            "Restored · Enter to connect".into()
        };
    }
}
