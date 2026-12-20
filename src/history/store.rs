//! Only read on an explicit --local-history launch, and only write after the
//! terminal is restored. Never serialize a connection or an in-process index.
use super::{COUNT, Entry, LIMIT};
use crate::{app::App, demo};
use radverk::storage::IoContext;
use radverk::storage::Result;
use std::{
    collections::VecDeque,
    fs,
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
};
use uuid::Uuid;

const READ: &str =
    "Cannot read local history. Original kept. Start without --local-history for memory only.";
const WRITE: &str = "Cannot save local query history.";
const CHANGED: &str = "Local history changed in another session. Original kept.";
// JSON can escape one control character as six bytes.
const MAX_FILE: u64 = (6 * LIMIT + 1024 * 1024) as u64;

pub struct Store {
    path: PathBuf,
    profile: Option<String>,
    previous: Option<Vec<u8>>,
    pub(super) changed: bool,
}

fn read(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Ok(m) if m.is_file() && m.len() <= MAX_FILE => {}
        Err(e) => return Err(radverk::storage::Error::io(READ, e)),
        Ok(_) => return Err(READ.into()),
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .io_context(READ)?
        .take(MAX_FILE + 1)
        .read_to_end(&mut bytes)
        .io_context(READ)?;
    if bytes.len() as u64 > MAX_FILE {
        return Err(READ.into());
    }
    Ok(Some(bytes))
}

impl Store {
    pub fn open(root: &Path, app: &mut App, target: usize) -> Result<()> {
        let profile = app.sources.get(target).map(|s| s.profile.id.clone());
        let name = match &profile {
            Some(id) => Uuid::parse_str(id).map_err(|_| READ)?.to_string(),
            None if !app.live() => "demo".into(),
            None => return Err(READ.into()),
        };
        let path = root.join(format!("{name}.json"));
        let previous = read(&path)?;
        let store = Self {
            path,
            profile,
            previous,
            changed: false,
        };
        if let Some(data) = &store.previous {
            let mut entries: VecDeque<Entry> = serde_json::from_slice(data).map_err(|_| READ)?;
            if entries.len() > COUNT || entries.iter().map(|e| e.sql.len()).sum::<usize>() > LIMIT {
                return Err(READ.into());
            }
            for entry in &mut entries {
                if !store.includes(entry)
                    || entry.elapsed_ms.is_none()
                    || entry.started().is_empty()
                    || entry.outcome.len() > 64
                    || entry.outcome.chars().any(char::is_control)
                {
                    return Err(READ.into());
                }
                entry.target = if let Some(source) = app.sources.get(target) {
                    let db = entry.database.as_deref().ok_or(READ)?;
                    if entry.environment != source.profile.environment
                        || db.trim().is_empty()
                        || db.chars().any(char::is_control)
                    {
                        return Err(READ.into());
                    }
                    target
                } else {
                    if entry.database.is_some() {
                        return Err(READ.into());
                    }
                    demo::target(entry.environment)
                };
            }
            app.history = entries;
        }
        app.history_store = Some(store);
        Ok(())
    }

    pub fn includes(&self, entry: &Entry) -> bool {
        self.profile == entry.profile
    }

    pub fn label<'a>(&self, app: &'a App) -> &'a str {
        self.profile
            .as_ref()
            .and_then(|id| app.sources.iter().find(|s| &s.profile.id == id))
            .map_or("Demo", |s| s.profile.name.as_str())
    }

    pub fn save(&self, entries: &VecDeque<Entry>) -> Result<()> {
        if !self.changed {
            return Ok(());
        }
        let saved: Vec<_> = entries
            .iter()
            .filter(|e| self.includes(e) && e.elapsed_ms.is_some())
            .collect();
        if saved.is_empty() && self.previous.is_none() {
            return Ok(());
        }
        let bytes = serde_json::to_vec(&saved).map_err(|_| WRITE)?;
        if bytes.len() as u64 > MAX_FILE {
            return Err(WRITE.into());
        }
        let dir = self.path.parent().ok_or(WRITE)?;
        fs::create_dir_all(dir).io_context(WRITE)?;
        let lock = fs::File::options()
            .create(true)
            .append(true)
            .open(self.path.with_extension("lock"))
            .io_context(WRITE)?;
        lock.try_lock().io_context(CHANGED)?;
        if read(&self.path)? != self.previous {
            return Err(CHANGED.into());
        }
        let mut next = tempfile::NamedTempFile::new_in(dir).io_context(WRITE)?;
        next.write_all(&bytes).io_context(WRITE)?;
        next.persist(&self.path).io_context(WRITE)?;
        Ok(())
    }
}
