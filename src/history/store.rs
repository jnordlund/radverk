//! Only read on an explicit --local-history launch, and write on exit before
//! terminal cleanup. Never serialize a connection or an in-process index.
use super::{COUNT, Entry, LIMIT};
use crate::{app::App, demo};
use radverk::storage::IoContext;
use radverk::storage::Result;
use std::{
    collections::VecDeque,
    fs,
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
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
    environment: Option<radverk::storage::Environment>,
    pub(super) cleared: bool,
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
            environment: app.sources.get(target).map(|s| s.profile.environment),
            cleared: false,
            changed: false,
        };
        if let Some(data) = &store.previous {
            app.history = store.decode(data, target)?;
        }
        app.history_store = Some(store);
        Ok(())
    }

    fn decode(&self, data: &[u8], target: usize) -> Result<VecDeque<Entry>> {
        let mut entries: VecDeque<Entry> = serde_json::from_slice(data).map_err(|_| READ)?;
        if entries.len() > COUNT || entries.iter().map(|e| e.sql.len()).sum::<usize>() > LIMIT {
            return Err(READ.into());
        }
        for entry in &mut entries {
            if !self.includes(entry)
                || entry.elapsed_ms.is_none()
                || entry.started().is_empty()
                || entry.outcome.len() > 64
                || entry.outcome.chars().any(char::is_control)
            {
                return Err(READ.into());
            }
            entry.restored = true;
            entry.target = if let Some(environment) = self.environment {
                let db = entry.database.as_deref().ok_or(READ)?;
                if entry.environment != environment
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
        Ok(entries)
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
        let mut saved: Vec<_> = entries
            .iter()
            .filter(|e| !e.restored && self.includes(e) && e.elapsed_ms.is_some())
            .collect();
        if saved.is_empty() && !self.cleared {
            return Ok(());
        }
        let dir = self.path.parent().ok_or(WRITE)?;
        fs::create_dir_all(dir).io_context(WRITE)?;
        let lock = fs::File::options()
            .create(true)
            .append(true)
            .open(self.path.with_extension("lock"))
            .io_context(WRITE)?;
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
        // The current file is authoritative for entries loaded at startup.
        // Never replay those entries after a concurrent clear.
        let mut current = match read(&self.path)? {
            Some(data) => self.decode(&data, 0)?,
            None => VecDeque::new(),
        };
        if self.cleared
            && let Some(data) = &self.previous
        {
            // Clear only the entries this session could see. Preserve work
            // submitted in another session since we opened the file.
            let old = self.decode(data, 0)?;
            current.retain(|entry| {
                !old.iter().any(|e| {
                    e.started_ms == entry.started_ms
                        && e.environment == entry.environment
                        && e.database == entry.database
                        && e.sql == entry.sql
                        && e.elapsed_ms == entry.elapsed_ms
                        && e.outcome == entry.outcome
                })
            });
        }
        saved.extend(&current);
        saved.sort_by_key(|e| std::cmp::Reverse(e.started_ms));
        saved.truncate(COUNT);
        let mut size = 0;
        let keep = saved
            .iter()
            .take_while(|e| {
                size += e.sql.len();
                size <= LIMIT
            })
            .count();
        let bytes = serde_json::to_vec(&saved[..keep]).map_err(|_| WRITE)?;
        if bytes.len() as u64 > MAX_FILE {
            return Err(WRITE.into());
        }
        let mut next = tempfile::NamedTempFile::new_in(dir).io_context(WRITE)?;
        next.write_all(&bytes).io_context(WRITE)?;
        next.persist(&self.path).io_context(WRITE)?;
        Ok(())
    }
}
