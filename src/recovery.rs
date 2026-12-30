//! Optional, user-private SQL copies. The workspace itself never contains SQL.
//! An exclusive lock follows each atomic rename for the life of a live draft.
use crate::{
    app::{Action, App, Dialog},
    files,
    workspace::{Job, poll, start},
};
use radverk::storage::{IoContext, Profiles, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use uuid::Uuid;
const ERROR: &str = "Recovery storage unavailable. Original files kept.";
const INTERVAL: Duration = Duration::from_secs(30);

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    pub profile: String,
    pub database: String,
    pub file: Option<PathBuf>,
    pub sql: String,
    pub time: String,
    pub position: [usize; 4],
}
#[derive(Default)]
pub struct Store {
    root: PathBuf,
    pub enabled: BTreeSet<String>,
    decided: BTreeSet<String>,
    live: BTreeMap<Uuid, (PathBuf, File)>,
    pub copies: Vec<(PathBuf, Draft)>,
}
fn folder(root: &Path, id: &str) -> Result<PathBuf> {
    let dir = root.join(Uuid::parse_str(id).map_err(|_| ERROR)?.to_string());
    Ok(dir)
}
fn private(dir: &Path) -> Result<()> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
        .io_context(ERROR)?;
    let m = fs::symlink_metadata(dir).io_context(ERROR)?;
    if !m.is_dir() || m.mode() & 0o077 != 0 || m.uid() != unsafe { libc::geteuid() } {
        return Err(ERROR.into());
    }
    Ok(())
}
impl Store {
    pub fn load(root: PathBuf, ids: BTreeSet<String>) -> Result<Self> {
        let mut s = Self {
            root,
            ..Default::default()
        };
        if !s.root.try_exists().io_context(ERROR)? {
            return Ok(s);
        }
        private(&s.root)?;
        for id in ids {
            let path = folder(&s.root, &id)?;
            if !path.try_exists().io_context(ERROR)? {
                continue;
            }
            private(&path)?;
            // Earlier versions left the private directory behind when switched off.
            s.decided.insert(id.clone());
            if path
                .join("enabled")
                .symlink_metadata()
                .is_ok_and(|m| m.is_file())
            {
                s.enabled.insert(id.clone());
            }
            for entry in fs::read_dir(&path).io_context(ERROR)?.flatten() {
                let file = entry.path();
                if file.extension().is_none_or(|e| e != "json")
                    || file
                        .file_stem()
                        .and_then(|n| n.to_str())
                        .is_none_or(|n| Uuid::parse_str(n).is_err())
                    || !entry.file_type().is_ok_and(|t| t.is_file())
                {
                    continue;
                }
                let Ok(lock) = radverk::storage::lock_replacement(&file, ERROR) else {
                    continue;
                };
                let m = lock.metadata().io_context(ERROR)?;
                use std::os::unix::fs::MetadataExt;
                if m.mode() & 0o077 != 0 || m.uid() != unsafe { libc::geteuid() } {
                    continue;
                }
                let Ok(d) = serde_json::from_reader::<_, Draft>(&lock) else {
                    continue;
                };
                if d.profile != id {
                    continue;
                }
                if m.modified()
                    .ok()
                    .and_then(|d| d.elapsed().ok())
                    .is_some_and(|age| age > Duration::from_secs(7 * 86400))
                {
                    fs::remove_file(file).io_context(ERROR)?;
                    continue;
                }
                s.copies.push((file, d));
            }
        }
        s.copies.sort_by(|a, b| b.1.time.cmp(&a.1.time));
        Ok(s)
    }
    pub fn needs_choice(&self, id: &str) -> bool {
        !self.root.as_os_str().is_empty() && !self.decided.contains(id)
    }
    fn configure(&mut self, id: String, enable: bool) -> Result<()> {
        let dir = folder(&self.root, &id)?;
        private(&self.root)?;
        private(&dir)?;
        let flag = dir.join("enabled");
        if enable {
            File::create_new(flag).io_context(ERROR)?;
            self.enabled.insert(id.clone());
        } else if self.enabled.contains(&id) {
            fs::remove_file(flag).io_context(ERROR)?;
            self.enabled.remove(&id);
            let retain = self
                .live
                .iter()
                .filter(|(_, (file, _))| !file.starts_with(&dir))
                .map(|(key, _)| *key)
                .collect();
            self.cleanup(&retain)?;
        } else if flag.try_exists().io_context(ERROR)? {
            // Another session enabled copies after this profile was opened.
            return Err(ERROR.into());
        }
        self.decided.insert(id);
        Ok(())
    }
    fn write(&mut self, id: Uuid, d: Draft, keep: bool) -> Result<()> {
        if self.root.as_os_str().is_empty() {
            return Err(ERROR.into());
        }
        let dir = folder(&self.root, &d.profile)?;
        private(&self.root)?;
        private(&dir)?;
        if !keep
            && !dir
                .join("enabled")
                .symlink_metadata()
                .is_ok_and(|m| m.is_file())
        {
            self.enabled.remove(&d.profile);
            return Ok(());
        }
        let mut next = tempfile::NamedTempFile::new_in(&dir).io_context(ERROR)?;
        serde_json::to_writer(&mut next, &d).map_err(|_| ERROR)?;
        next.flush().io_context(ERROR)?;
        next.as_file().try_lock().map_err(|_| ERROR)?;
        let key = if keep { Uuid::new_v4() } else { id };
        let path = dir.join(format!("{key}.json"));
        let f = next.persist(&path).io_context(ERROR)?;
        if keep {
            if let Some((old, _)) = self.live.remove(&id) {
                fs::remove_file(old).io_context(ERROR)?;
            }
            self.copies.retain(|(p, _)| p != &path);
            self.copies.insert(0, (path, d))
        } else {
            self.live.insert(id, (path, f));
        }
        Ok(())
    }
    fn cleanup(&mut self, retain: &BTreeSet<Uuid>) -> Result<()> {
        let stale = self
            .live
            .keys()
            .filter(|id| !retain.contains(id))
            .copied()
            .collect::<Vec<_>>();
        for id in stale {
            fs::remove_file(&self.live[&id].0).io_context(ERROR)?;
            self.live.remove(&id);
        }
        Ok(())
    }
    fn delete(&mut self, i: usize) -> Result<()> {
        let (p, d) = self.copies.get(i).ok_or(ERROR)?;
        let f = radverk::storage::lock_replacement(p, ERROR)?;
        let current: Draft = serde_json::from_reader(&f).map_err(|_| ERROR)?;
        if current.time != d.time || current.sql != d.sql {
            return Err(ERROR.into());
        }
        fs::remove_file(p).io_context(ERROR)?;
        self.copies.remove(i);
        Ok(())
    }
}
#[derive(Default)]
pub struct Recovery {
    pub store: Store,
    pub job: Option<Job<(Store, Result<()>)>>,
    due: Option<Instant>,
    pub kept: BTreeMap<Uuid, (Uuid, u64)>,
    pub message: String,
    failed: bool,
    pub interrupted: Vec<String>,
    pending_review: bool,
}
impl Recovery {
    pub fn timeout(&self, now: Instant) -> Duration {
        self.due
            .map_or(Duration::MAX, |due| due.saturating_duration_since(now))
    }
    pub fn finish(&mut self) -> Result<()> {
        self.store.cleanup(&BTreeSet::new())
    }
    fn update(&mut self, run: impl FnOnce(&mut Store) -> Result<()> + Send + 'static) {
        if self.job.is_some() {
            return;
        }
        let mut store = std::mem::take(&mut self.store);
        self.due = None;
        self.job = Some(start(move || {
            let r = run(&mut store);
            Ok((store, r))
        }));
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cmd {
    Move(isize),
    Select(usize),
    Both,
    Open,
    Delete,
    Toggle,
    KeepOff,
    Retry,
    Locate,
    Skip,
    Previous,
}
impl From<Cmd> for Action {
    fn from(c: Cmd) -> Action {
        Action::Recover(c)
    }
}
pub struct Panel {
    pub interrupted: Vec<String>,
    pub index: usize,
    pub missing: Vec<Uuid>,
    pub disk: Option<files::Document>,
    pub read: Option<Job<files::Document>>,
    pub deleting: bool,
    pub delete_shown: bool,
}
impl App {
    pub fn init_recovery(&mut self) {
        if !self.live() {
            return;
        }
        let ids = self.sources.iter().map(|s| s.profile.id.clone()).collect();
        match Profiles::path().and_then(|p| Store::load(p.with_file_name("recovery"), ids)) {
            Ok(s) => {
                self.recovery.store = s;
                if !self.recovery.store.enabled.is_empty() {
                    self.recovery.due = Some(Instant::now() + INTERVAL)
                }
            }
            Err(e) => self.notice = e.into(),
        }
        self.recovery.pending_review =
            !self.recovery.interrupted.is_empty() || !self.recovery.store.copies.is_empty();
        self.offer_recovery();
    }
    // A login dialog or an explicit file open takes precedence at startup.
    pub fn offer_recovery(&mut self) {
        if self.recovery.pending_review
            && self.dialog.is_none()
            && self.opening.is_none()
            && self.recovery.job.is_none()
        {
            self.review_recovery();
        }
    }
    fn recovery_draft(&self, i: usize) -> Draft {
        let t = &self.tabs[i];
        let p = &self.sources[t.target].profile;
        Draft {
            profile: p.id.clone(),
            database: t.query.database.as_ref().unwrap_or(&p.database).clone(),
            file: t.document_path().map(Path::to_owned),
            time: chrono::Local::now().to_rfc3339(),
            sql: t.editor.file_text(),
            position: t.editor.position(),
        }
    }
    pub fn keep_draft(&mut self, i: usize) {
        if self.recovery.job.is_some() || !self.live() || !self.tabs[i].editor.dirty() {
            return;
        }
        let d = self.recovery_draft(i);
        let t = &self.tabs[i];
        let id = t.id;
        self.recovery
            .kept
            .insert(id, (t.editor.document_id, t.editor.revision));
        self.recovery.update(move |s| s.write(id, d, true))
    }
    pub fn recovery_tick(&mut self, now: Instant) {
        if let Some(res) = poll(&mut self.recovery.job) {
            let status = res.and_then(|(store, r)| {
                self.recovery.store = store;
                r
            });
            self.recovery.failed = status.is_err();
            self.recovery.message = match status {
                Ok(()) => "Recovery updated.".into(),
                Err(e) => {
                    self.recovery.kept.clear();
                    self.notice = e.into();
                    e.into()
                }
            };
            if self.recovery.failed && matches!(self.dialog, Some(Dialog::Discard(_))) {
                self.closing.waiting = false;
                self.closing.message = self.recovery.message.clone();
            }
            if !self.recovery.store.enabled.is_empty() {
                self.recovery.due = Some(now + INTERVAL)
            }
        }
        if !self.recovery.failed
            && !self.recovery.store.live.is_empty()
            && !self.recovery.timeout(now).is_zero()
        {
            let retain: BTreeSet<_> = self
                .tabs
                .iter()
                .filter(|t| self.recovery.store.live.contains_key(&t.id) && t.editor.dirty())
                .map(|t| t.id)
                .collect();
            if retain.len() < self.recovery.store.live.len() {
                self.recovery.update(move |s| s.cleanup(&retain));
                return;
            }
        }
        if !self.recovery.timeout(now).is_zero() {
            return;
        }
        let mut items = vec![];
        for (i, t) in self.tabs.iter().enumerate() {
            if self
                .recovery
                .store
                .enabled
                .contains(&self.place_key(t.target))
                && t.editor.dirty()
                && self.recovery.kept.get(&t.id) != Some(&(t.editor.document_id, t.editor.revision))
            {
                items.push((t.id, self.recovery_draft(i)))
            }
        }
        self.recovery.update(move |s| {
            s.cleanup(&items.iter().map(|x| x.0).collect())?;
            for (id, d) in items {
                s.write(id, d, false)?
            }
            Ok(())
        })
    }
    pub fn review_recovery(&mut self) {
        let missing = self
            .tabs
            .iter()
            .filter(|t| t.missing_file.is_some())
            .map(|t| t.id)
            .collect();
        self.recovery.pending_review = false;
        self.dialog = Some(Dialog::Recovery(Box::new(Panel {
            interrupted: std::mem::take(&mut self.recovery.interrupted),
            index: 0,
            missing,
            disk: None,
            read: None,
            deleting: false,
            delete_shown: false,
        })));
        self.recover(Cmd::Select(0))
    }
    pub fn recover(&mut self, c: Cmd) {
        use Cmd::*;
        if self.recovery.job.is_some() {
            return;
        }
        let Some(Dialog::Recovery(mut p)) = self.dialog.take() else {
            return;
        };
        let copies = &self.recovery.store.copies;
        let n = copies.len();
        let total = n + p.missing.len();
        if c != Delete {
            p.deleting = false;
            p.delete_shown = false
        }
        let i = p.index;
        match c {
            Move(_) | Select(_) => {
                p.index = match c {
                    Move(d) => i.saturating_add_signed(d),
                    Select(j) => j,
                    _ => i,
                }
                .min(total.saturating_sub(1));
                self.dialog_scroll = 0;
                p.disk = None;
                p.read = copies
                    .get(p.index)
                    .and_then(|(_, d)| d.file.clone())
                    .map(|path| start(move || files::load(path)));
            }
            Toggle | KeepOff if self.live() && !self.recovery.store.root.as_os_str().is_empty() => {
                let id = self.place_key(self.tab().target);
                if c == Toggle || self.recovery.store.needs_choice(&id) {
                    let enable = c == Toggle && !self.recovery.store.enabled.contains(&id);
                    self.recovery.update(move |s| s.configure(id, enable));
                }
            }
            Delete if i < n => {
                if p.deleting && p.delete_shown {
                    self.recovery.kept.clear();
                    self.recovery.update(move |s| s.delete(i));
                    return;
                }
                p.deleting = true;
            }
            Open | Both if i < n => {
                let d = copies[i].1.clone();
                if c == Both && p.disk.is_none() {
                    self.dialog = Some(Dialog::Recovery(p));
                    return;
                }
                if let Some(target) = self.database_target(&d.profile, &d.database)
                    && !self.sources[target].retired
                {
                    if c == Both
                        && let Some(doc) = p.disk.take()
                    {
                        let mut tab = self.file_tab(target, doc);
                        tab.alias = Some("Disk copy".into());
                        self.tabs.push(tab)
                    }
                    self.sidebar_draft(target, "Recovered SQL", &d.sql);
                    self.active().editor.restore_position(d.position);
                } else {
                    self.notice = "Recovery target unavailable.".into()
                }
                return;
            }
            Retry | Skip | Locate if i >= n => {
                if let Some(&id) = p.missing.get(i - n)
                    && let Some(j) = self.tabs.iter().position(|t| t.id == id)
                {
                    let t = &mut self.tabs[j];
                    if c == Skip {
                        t.restoring = None;
                        t.missing_file = None;
                        t.name = "untitled".into()
                    } else if c == Retry
                        && let Some(path) = t.missing_file.clone()
                    {
                        t.restoring = Some(start(move || files::load(path)));
                        // Restoration defers the active insert buffer until editing ends.
                        self.act(Action::Switch(j))
                    } else if c == Locate {
                        self.act(Action::Switch(j));
                        self.picker(false, false, Some(id))
                    }
                    return;
                }
            }
            Previous => {
                self.restore_previous();
                return;
            }
            _ => {}
        }
        self.dialog = Some(Dialog::Recovery(p))
    }
}
