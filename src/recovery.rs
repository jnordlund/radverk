//! Optional, user-private SQL copies. The workspace itself never contains SQL.
//! An exclusive lock follows each atomic rename for the life of a live draft.
use crate::{
    app::{Action, App, Dialog},
    editor::FileCopy,
    files,
    workspace::{Job, poll, start},
};
use radverk::storage::{IoContext, Profiles, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs::{self, File},
    io::{BufReader, BufWriter, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use uuid::Uuid;
const ERROR: &str = "Recovery storage unavailable. Original files kept.";
const INTERVAL: Duration = Duration::from_secs(30);
mod kept;

#[derive(Serialize, Deserialize, Clone, PartialEq)]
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
fn enabled(dir: &Path) -> Result<bool> {
    match dir.join("enabled").symlink_metadata() {
        Ok(m) if m.is_file() => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        _ => Err(ERROR.into()),
    }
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
    // Read only the profile choices during a refresh. Recovery copies can be
    // large and a refresh must not replace the live file locks or the selection.
    fn preferences(root: PathBuf, ids: BTreeSet<String>) -> Result<Self> {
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
            if enabled(&path)? {
                s.enabled.insert(id);
            }
        }
        Ok(s)
    }
    pub fn load(root: PathBuf, ids: BTreeSet<String>) -> Result<Self> {
        let mut s = Self::preferences(root, ids)?;
        for id in &s.decided {
            let path = folder(&s.root, id)?;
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
                let Ok(d) = serde_json::from_reader::<_, Draft>(BufReader::new(&lock)) else {
                    continue;
                };
                if d.profile != *id {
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
            // Two windows may both have offered Enable before either wrote the flag.
            if let Err(e) = File::create_new(flag)
                && (e.kind() != std::io::ErrorKind::AlreadyExists || !enabled(&dir)?)
            {
                return Err(ERROR.into());
            }
            self.enabled.insert(id.clone());
        } else if self.enabled.contains(&id) {
            if let Err(e) = fs::remove_file(flag)
                && e.kind() != std::io::ErrorKind::NotFound
            {
                return Err(ERROR.into());
            }
            self.enabled.remove(&id);
            let retain = self
                .live
                .iter()
                .filter(|(_, (file, _))| !file.starts_with(&dir))
                .map(|(key, _)| *key)
                .collect();
            self.cleanup(&retain)?;
        } else if enabled(&dir)? {
            // A stale first-use prompt must not undo another window's choice.
            self.enabled.insert(id.clone());
            self.decided.insert(id);
            return Err("Auto-copy was enabled in another window. Press T to disable.".into());
        }
        self.decided.insert(id);
        Ok(())
    }
    fn write(&mut self, id: Uuid, d: Draft, keep: Option<Uuid>) -> Result<()> {
        if self.root.as_os_str().is_empty() {
            return Err(ERROR.into());
        }
        let dir = folder(&self.root, &d.profile)?;
        private(&self.root)?;
        private(&dir)?;
        if keep.is_none() && !enabled(&dir)? {
            self.enabled.remove(&d.profile);
            return self.remove_live(id);
        }
        let mut next = tempfile::NamedTempFile::new_in(&dir).io_context(ERROR)?;
        {
            let mut writer = BufWriter::new(&mut next);
            serde_json::to_writer(&mut writer, &d).map_err(|_| ERROR)?;
            writer.flush().io_context(ERROR)?;
        }
        next.as_file().try_lock().map_err(|_| ERROR)?;
        // Another window may have disabled copies while we prepared this one.
        if keep.is_none() && !enabled(&dir)? {
            self.enabled.remove(&d.profile);
            return self.remove_live(id);
        }
        let key = keep.unwrap_or(id);
        let path = dir.join(format!("{key}.json"));
        let f = next.persist(&path).io_context(ERROR)?;
        if keep.is_some() {
            self.remove_live(id)?;
            self.copies.retain(|(p, _)| p != &path);
            self.copies.insert(0, (path, d))
        } else {
            self.live.insert(id, (path, f));
        }
        Ok(())
    }
    fn remove_live(&mut self, id: Uuid) -> Result<()> {
        if let Some((path, _)) = self.live.get(&id) {
            if let Err(e) = fs::remove_file(path)
                && e.kind() != std::io::ErrorKind::NotFound
            {
                return Err(ERROR.into());
            }
            self.live.remove(&id);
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
        self.retire_closed(&stale)
    }
    fn retire_closed(&mut self, ids: &[Uuid]) -> Result<()> {
        for &id in ids {
            self.remove_live(id)?;
        }
        Ok(())
    }
    fn delete(&mut self, i: usize) -> Result<()> {
        let (p, d) = self.copies.get(i).ok_or(ERROR)?;
        let f = radverk::storage::lock_replacement(p, ERROR)?;
        let current: Draft = serde_json::from_reader(BufReader::new(&f)).map_err(|_| ERROR)?;
        if current.time != d.time || current.sql != d.sql {
            return Err(ERROR.into());
        }
        fs::remove_file(p).io_context(ERROR)?;
        self.copies.remove(i);
        Ok(())
    }
}

// Keep the normal recovery job in charge of file locks, saves and shutdown
// while the terminal feeds it complete drafts in small, interruptible steps.
struct Copies {
    tabs: VecDeque<PendingCopy>,
    writer: std::sync::mpsc::Sender<(Uuid, Draft, FileCopy)>,
}

struct PendingCopy {
    tab: Uuid,
    profile: String,
    retried: bool,
    partial: Option<FileCopy>,
}

impl Copies {
    fn step(&mut self, app: &App) {
        let Some(mut pending) = self.tabs.pop_front() else {
            return;
        };
        let Some(i) = app.tabs.iter().position(|t| t.id == pending.tab) else {
            return;
        };
        let t = &app.tabs[i];
        if app.sources[t.target].profile.id != pending.profile
            || !t.editor.dirty()
            || app.keeping(t)
        {
            return;
        }
        let mut copy = pending
            .partial
            .take()
            .unwrap_or_else(|| FileCopy::new(&t.editor));
        if !copy.matches(&t.editor) {
            // Never mix revisions. Give other tabs a turn, then retry once
            // so continuous typing cannot hold up an explicit save.
            if !pending.retried {
                pending.retried = true;
                self.tabs.push_back(pending);
            }
        } else if copy.read_chunk(&t.editor) {
            let draft = app.recovery_draft(i, String::new());
            if self.writer.send((t.id, draft, copy)).is_err() {
                self.tabs.clear();
            }
        } else {
            pending.partial = Some(copy);
            self.tabs.push_front(pending);
        }
    }
}

#[derive(Default)]
pub struct Recovery {
    pub store: Store,
    pub job: Option<Job<(Store, Result<()>)>>,
    pub(crate) preferences: Option<Job<Store>>,
    due: Option<Instant>,
    copy_due: bool,
    preparing: Option<Copies>,
    kept: BTreeMap<Uuid, kept::Kept>,
    // Keep requests made while a job owns the store, in the order they came.
    queued: VecDeque<(Uuid, Draft, Uuid)>,
    pub message: String,
    failed: bool,
    pub interrupted: Vec<String>,
    pub(crate) pending_review: bool,
}
impl Recovery {
    pub fn timeout(&self, now: Instant) -> Duration {
        // Poll for input between slices, even when no redraw is due.
        if self.preparing.is_some() {
            return Duration::ZERO;
        }
        // While a writer owns the store, the normal busy tick polls its result.
        if self.job.is_some() {
            return Duration::MAX;
        }
        self.due
            .map_or(Duration::MAX, |due| due.saturating_duration_since(now))
    }
    pub fn finish(&mut self) -> Result<()> {
        self.store.cleanup(&BTreeSet::new())
    }
    // Keep the save pending until its automatic copy has been removed. This
    // closes the gap between a successful save notice and a terminal hangup.
    pub(crate) fn retire_saved(&mut self, id: Uuid, doc: files::Document) -> Job<files::Document> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.update(move |store| {
            let result = store.remove_live(id);
            // A cleanup error must not turn a successful disk write into a failed save.
            let _ = tx.send(Ok(doc));
            result
        });
        rx
    }
    pub(crate) fn has_live(&self, id: Uuid) -> bool {
        self.store.live.contains_key(&id)
    }
    // Undo can restore the saved text without leaving any jobs to wake the
    // terminal. Give recovery_tick a chance to retire the obsolete snapshot.
    pub(crate) fn needs_cleanup(&self, tab: &crate::app::Tab) -> bool {
        !self.failed && self.has_live(tab.id) && !tab.editor.dirty()
    }
    pub(crate) fn resume_copies_after_cancel(&mut self) {
        // The close worker can already have removed the tab's live copy.
        // Re-evaluate the open tabs as soon as it returns the store.
        self.due = Some(Instant::now());
    }
    /// Start the next requested draft, unless another job owns the store.
    fn write_queued(&mut self) {
        if self.job.is_none()
            && let Some((id, draft, copy)) = self.queued.pop_front()
        {
            self.update(move |s| s.write(id, draft, Some(copy)));
        }
    }
    fn update(&mut self, run: impl FnOnce(&mut Store) -> Result<()> + Send + 'static) {
        if self.job.is_some() {
            return;
        }
        let mut store = std::mem::take(&mut self.store);
        // Never apply an older read after an explicit preference change.
        self.preferences = None;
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
    pub show_path: bool,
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
                self.recovery.due = Some(Instant::now() + INTERVAL);
            }
            Err(e) => self.notice = e.into(),
        }
        self.recovery.pending_review |=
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
    fn recovery_draft(&self, i: usize, sql: String) -> Draft {
        let t = &self.tabs[i];
        let p = &self.sources[t.target].profile;
        Draft {
            profile: p.id.clone(),
            database: t.query.database.as_ref().unwrap_or(&p.database).clone(),
            file: t.document_path().map(Path::to_owned),
            time: chrono::Local::now().to_rfc3339(),
            sql,
            position: t.editor.position(),
        }
    }
    pub fn keep_draft(&mut self, i: usize) {
        let t = &self.tabs[i];
        // A repeated request needs no second copy of text already being kept.
        let waiting = self.recovery.job.is_some();
        if !self.live() || !t.editor.dirty() || waiting && self.keeping(t) {
            return;
        }
        let d = self.recovery_draft(i, t.editor.file_text());
        let id = t.id;
        let copy = Uuid::new_v4();
        self.recovery.kept.insert(
            id,
            kept::Kept {
                document: t.editor.document_id,
                revision: t.editor.revision,
                copy,
            },
        );
        self.recovery.queued.push_back((id, d, copy));
        self.recovery.write_queued();
    }
    fn refresh_recovery_choices(&mut self) {
        let root = self.recovery.store.root.clone();
        if !root.as_os_str().is_empty() && self.recovery.preferences.is_none() {
            let ids = self.sources.iter().map(|s| s.profile.id.clone()).collect();
            self.recovery.preferences = Some(start(move || Store::preferences(root, ids)));
        }
    }
    pub fn recovery_tick(&mut self, now: Instant) {
        if let Some(res) = poll(&mut self.recovery.job) {
            self.recovery.preparing = None;
            let status = res.and_then(|(store, r)| {
                self.recovery.store = store;
                r
            });
            self.recovery.failed = status.is_err();
            self.recovery.message = match status {
                Ok(()) => "Recovery updated.".into(),
                Err(e) => {
                    // Queued drafts are still to be written and report their own errors.
                    let queued = &self.recovery.queued;
                    self.recovery
                        .kept
                        .retain(|_, kept| queued.iter().any(|(_, _, copy)| *copy == kept.copy));
                    self.notice = e.into();
                    e.into()
                }
            };
            if self.recovery.failed && matches!(self.dialog, Some(Dialog::Discard(_))) {
                self.closing.waiting = false;
                self.closing.message = self.recovery.message.clone();
            }
            if !self.recovery.store.root.as_os_str().is_empty() {
                self.recovery.due.get_or_insert(now + INTERVAL);
            }
            self.recovery.write_queued();
        }
        if self.recovery.job.is_some() {
            if let Some(mut copies) = self.recovery.preparing.take() {
                let start = Instant::now();
                while !copies.tabs.is_empty() {
                    copies.step(self);
                    if start.elapsed() >= Duration::from_millis(2) {
                        break;
                    }
                }
                if !copies.tabs.is_empty() {
                    self.recovery.preparing = Some(copies);
                }
            }
            return;
        }
        // The close plan commits after polling tab jobs. A copy due in this
        // same tick must not recreate a draft the close just retired.
        if self.closing.preparing() && matches!(self.dialog, Some(Dialog::Discard(_))) {
            if self.recovery.copy_due {
                self.recovery.due = Some(now);
            }
            return;
        }
        if self.recovery.timeout(now).is_zero() {
            self.recovery.copy_due = true;
            self.recovery.due = Some(now + INTERVAL);
        }
        if let Some(preferences) = poll(&mut self.recovery.preferences) {
            match preferences {
                Ok(settings) => {
                    self.recovery.store.enabled = settings.enabled;
                    self.recovery.store.decided = settings.decided;
                }
                Err(e) => {
                    self.notice = e.into();
                    self.recovery.copy_due = false;
                    return;
                }
            }
        } else if self.recovery.copy_due {
            self.refresh_recovery_choices();
            return;
        }
        let due = std::mem::take(&mut self.recovery.copy_due);
        if !self.recovery.failed && !self.recovery.store.live.is_empty() && !due {
            let retain: BTreeSet<_> = self
                .tabs
                .iter()
                .filter(|t| {
                    self.recovery.store.live.contains_key(&t.id)
                        && self
                            .recovery
                            .store
                            .enabled
                            .contains(&self.place_key(t.target))
                        && t.editor.dirty()
                })
                .map(|t| t.id)
                .collect();
            if retain.len() < self.recovery.store.live.len() {
                self.recovery.update(move |s| s.cleanup(&retain));
                return;
            }
        }
        if !due {
            return;
        }
        let mut tabs = VecDeque::new();
        for t in &self.tabs {
            let profile = self.place_key(t.target);
            if self.recovery.store.enabled.contains(&profile)
                && t.editor.dirty()
                && !self.keeping(t)
            {
                tabs.push_back(PendingCopy {
                    tab: t.id,
                    profile,
                    retried: false,
                    partial: None,
                });
            }
        }
        if tabs.is_empty() && self.recovery.store.live.is_empty() {
            return;
        }
        let retain = tabs.iter().map(|t| t.tab).collect();
        let (writer, drafts) = std::sync::mpsc::channel();
        self.recovery.preparing = Some(Copies { tabs, writer });
        self.recovery.update(move |s| {
            s.cleanup(&retain)?;
            for (id, mut draft, copy) in drafts {
                draft.sql = copy.finish();
                s.write(id, draft, None)?
            }
            Ok(())
        })
    }

    pub fn review_recovery(&mut self) {
        self.refresh_recovery_choices();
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
            show_path: false,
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
                p.show_path = false;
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

#[cfg(test)]
mod tests;
