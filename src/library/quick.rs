//! Quick Queries bind a library file, never a tab, a connection or a list position.
use super::{Command, Output, Panel, Section, store};
use crate::{
    app::{Action, App, Dialog, Pane},
    files,
    workspace::{Job, poll, start},
};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind};
use radverk::storage::IoContext;
use radverk::storage::{Profile, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{fs, io::ErrorKind, path::Path};

pub const KEYS: [&str; 9] = [
    "Space 1", "Space 2", "Space 3", "Space 4", "Space 5", "Space 6", "Space 7", "Space 8",
    "Space 9",
];
const CONFIG: &str = "quick-queries.json";
const READ: &str = "Cannot read library/quick-queries.json.";
const WRITE: &str = "Cannot save Quick Query shortcuts.";
const STALE: &str = "Shortcuts changed. Reopen the library.";
const MISSING: &str = "Query missing or renamed. Check F3.";
const CONFLICT: &str = "Shortcut already assigned. Choose a free key or remove the binding first.";
const UNAVAILABLE: &str = "Select a live database in Objects.";

pub fn slot(k: KeyEvent) -> Option<usize> {
    match k.code {
        KeyCode::Char(n @ '1'..='9') if k.modifiers.is_empty() => Some(n as usize - '1' as usize),
        _ => None,
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Binding {
    file: String,
    digest: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    profile: Option<String>,
    #[serde(default)]
    always: bool,
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bindings([Option<Binding>; KEYS.len()]);

impl Bindings {
    pub fn available(&self, slot: usize, app: &App) -> bool {
        self.0.get(slot).and_then(Option::as_ref).is_some_and(|b| {
            b.profile.as_ref().is_none_or(|id| {
                app.sources
                    .get(app.target)
                    .is_some_and(|s| &s.profile.id == id)
            })
        })
    }
    pub fn file(&self, slot: usize) -> Option<&str> {
        self.0.get(slot)?.as_ref().map(|b| b.file.as_str())
    }

    pub fn assigned(&self, file: &str) -> Option<usize> {
        self.0
            .iter()
            .position(|b| b.as_ref().is_some_and(|b| b.file == file))
    }

    fn read(root: &Path) -> Result<(Self, Option<String>)> {
        let text = match fs::read_to_string(root.join(CONFIG)) {
            Ok(s) => s,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok((Self::default(), None)),
            Err(e) => return Err(radverk::storage::Error::io(READ, e)),
        };
        let bindings: Self = serde_json::from_str(&text).map_err(|_| READ)?;
        for (i, item) in bindings.0.iter().enumerate() {
            if let Some(b) = item
                && (store::file_name(&b.file).as_ref() != Ok(&b.file)
                    || bindings.assigned(&b.file) != Some(i))
            {
                return Err(READ.into());
            }
        }
        Ok((bindings, Some(text)))
    }

    pub fn load(root: &Path) -> Result<Self> {
        Self::read(root).map(|(bindings, _)| bindings)
    }

    fn save(
        mut self,
        root: &Path,
        slot: usize,
        file: Option<String>,
        profile: Option<String>,
        always: bool,
    ) -> Result<Self> {
        let lock = fs::File::options()
            .create(true)
            .append(true)
            .open(root.join("quick-queries.lock"))
            .io_context(WRITE)?;
        lock.try_lock().io_context("Shortcuts busy. Try again.")?;
        let (current, previous) = Self::read(root)?;
        if self != current {
            return Err(STALE.into());
        }
        self.0[slot] = if let Some(file) = file {
            if self.file(slot).is_some_and(|other| other != file) {
                return Err(CONFLICT.into());
            }
            let (_, digest) = read_query(root, &file)?;
            if let Some(old) = self.assigned(&file) {
                self.0[old] = None;
            }
            Some(Binding {
                file,
                digest,
                profile,
                always,
            })
        } else {
            None
        };
        let json = serde_json::to_string_pretty(&self).map_err(|_| WRITE)?;
        files::save(root.join(CONFIG), previous, json)?;
        Ok(self)
    }
}

fn read_query(root: &Path, file: &str) -> Result<(String, String)> {
    // Require exact spelling even on case-insensitive volumes. The listing excludes links.
    if store::file_name(file)? != file
        || !store::list(root, Section::Queries, None)?
            .iter()
            .any(|e| e.label == file)
    {
        return Err(MISSING.into());
    }
    let mut sql = store::read(&root.join("queries"), file, 8 * 1024 * 1024)?;
    let digest = format!("{:x}", Sha256::digest(sql.as_bytes()));
    files::strip_bom(&mut sql);
    if sql.trim().is_empty() {
        return Err("Saved query is empty.".into());
    }
    Ok((sql, digest))
}

impl Panel {
    pub fn query_name(&self) -> Option<&str> {
        self.matches().get(self.selected).map(|e| e.label.as_str())
    }

    pub fn conflict(&self, bindings: &Bindings, slot: usize) -> bool {
        bindings
            .file(slot)
            .is_some_and(|f| self.query_name() != Some(f))
    }

    pub fn missing(&self, file: &str) -> bool {
        !self.entries.iter().any(|e| e.label == file)
    }

    pub(super) fn shortcuts(&mut self, app: &App, action: Action) -> Result<()> {
        use Action::{Confirm, Dismiss, LibraryCommand as Cmd};
        use Command::*;
        let bindings = app.quick.as_ref().map_err(|e| *e)?;
        let current = self.slot.unwrap_or_default();
        if action == Cmd(Reserved) || (self.rejected_key && matches!(action, Confirm | Cmd(Remove)))
        {
            self.rejected_key = true;
            return Err("Reserved or unsupported key. Choose a number from 1 to 9.".into());
        }
        self.rejected_key = false;
        if action == Cmd(Shortcuts) {
            let existing = self
                .query_name()
                .and_then(|f| bindings.assigned(f))
                .and_then(|i| bindings.0[i].as_ref());
            self.always = existing.is_some_and(|b| b.always);
            self.local = existing.is_some_and(|b| b.profile.is_some());
        }
        let slot = match action {
            Cmd(Local) if self.scope.is_some() => {
                self.local ^= true;
                return Ok(());
            }
            Cmd(Always) => {
                self.always ^= true;
                return Ok(());
            }
            Cmd(Shortcuts) => self
                .query_name()
                .and_then(|f| bindings.assigned(f))
                .or_else(|| (0..KEYS.len()).find(|&i| bindings.file(i).is_none()))
                .unwrap_or(0),
            Cmd(Slot(i)) if i < KEYS.len() => i,
            Cmd(Move(delta)) => current.saturating_add_signed(delta).min(KEYS.len() - 1),
            Dismiss => {
                self.slot = None;
                return Ok(());
            }
            Confirm | Cmd(Remove) => {
                let file = if action == Confirm {
                    let file = self.query_name().ok_or("Choose a saved query first.")?;
                    if self.conflict(bindings, current) {
                        return Err(CONFLICT.into());
                    }
                    Some(file.to_owned())
                } else {
                    bindings.file(current).ok_or("No shortcut to remove.")?;
                    None
                };
                let root = self.root.clone();
                let bindings = bindings.clone();
                let profile = if self.local {
                    Some(self.scope.as_ref().ok_or(UNAVAILABLE)?.0.clone())
                } else {
                    None
                };
                let always = self.always;
                self.writing = true;
                self.job = Some(start(move || {
                    let status = if file.is_some() {
                        "Shortcut saved."
                    } else {
                        "Shortcut removed."
                    };
                    Ok(Output::Shortcuts(
                        bindings.save(&root, current, file, profile, always)?,
                        status,
                    ))
                }));
                return Ok(());
            }
            _ => return Ok(()),
        };
        self.slot = Some(slot);
        if self.conflict(bindings, slot) && self.query_name().is_some() {
            return Err(CONFLICT.into());
        }
        Ok(())
    }
}

pub struct Preview {
    pub slot: usize,
    pub file: String,
    pub description: String,
    pub sql: Result<String>,
    search: String,
}
pub struct Menu {
    pub sort: usize,
    pub slots: Vec<usize>,
    pub selected: usize,
    target: usize,
    pub search: String,
    pub searching: bool,
    pub previews: Vec<Preview>,
    pub job: Option<Job<Vec<Preview>>>,
    all: Vec<usize>,
    profile: Option<Profile>,
}

impl Menu {
    pub fn filter(&mut self) {
        let q = self.search.to_lowercase();
        self.slots = self
            .all
            .iter()
            .copied()
            .filter(|slot| {
                q.is_empty()
                    || self
                        .previews
                        .iter()
                        .any(|p| p.slot == *slot && p.search.contains(&q))
            })
            .collect();
        self.selected = 0;
    }
    pub fn paste(&mut self, s: &str) {
        if self.searching {
            crate::dialog::input::paste_text(&mut self.search, s);
            self.filter()
        }
    }
    pub fn tick(&mut self) {
        if let Some(Ok(previews)) = poll(&mut self.job) {
            self.previews = previews;
            if !self.search.is_empty() {
                self.filter()
            }
        }
    }
    pub fn step(&mut self, delta: isize) {
        self.selected = self
            .selected
            .saturating_add_signed(delta)
            .min(self.slots.len().saturating_sub(1));
    }

    pub fn key(&mut self, k: KeyEvent) -> Option<Action> {
        use KeyCode::*;
        if self.searching {
            match k.code {
                Esc => {
                    self.search.clear();
                    self.searching = false;
                    self.filter();
                    return None;
                }
                Backspace => {
                    self.search.pop();
                    self.filter();
                    return None;
                }
                Char(c)
                    if k.modifiers.is_empty()
                        || k.modifiers == crossterm::event::KeyModifiers::SHIFT =>
                {
                    self.search.push(c);
                    self.filter();
                    return None;
                }
                _ => {}
            }
        }
        match k.code {
            Char('/') => self.searching = true,
            Char('o' | 'O') => {
                return self
                    .slots
                    .get(self.selected)
                    .copied()
                    .map(Action::QuickOpenSlot);
            }
            Char('k') if k.modifiers == crossterm::event::KeyModifiers::CONTROL => {
                return Some(Action::LibraryCommand(Command::Shortcuts));
            }
            Esc => return Some(Action::Dismiss),
            Up => self.step(-1),
            Down => self.step(1),
            _ if k.kind != KeyEventKind::Press || !k.modifiers.is_empty() => {}
            F(3) => return Some(Action::Library),
            F(4) => return Some(Action::LibraryCommand(Command::Recent)),
            Enter => {
                return self
                    .slots
                    .get(self.selected)
                    .copied()
                    .map(Action::QuickQuery);
            }
            _ => return slot(k).map(Action::QuickQuery),
        }
        None
    }
}

use radverk::db::parameters::{Field, Parameter, declarations};
pub struct Proof {
    target: usize,
    profile: Profile,
    slot: usize,
    binding: Binding,
    root: std::path::PathBuf,
    origin: uuid::Uuid,
    document: (uuid::Uuid, u64),
    original_target: usize,
    original_profile: Option<Profile>,
    database: Option<String>,
    pub params: Vec<Parameter>,
}
impl Proof {
    pub fn matches(&self, app: &App) -> bool {
        self.target == app.target
            && app.library_root.as_ref() == Ok(&self.root)
            && app
                .sources
                .get(self.original_target)
                .filter(|s| !s.retired)
                .map(|s| &s.profile)
                == self.original_profile.as_ref()
            && app.databases.is_none()
            && app
                .sources
                .get(self.target)
                .is_some_and(|s| !s.retired && s.profile == self.profile)
            && app.tabs.iter().any(|t| {
                t.id == self.origin
                    && (t.editor.document_id, t.editor.revision) == self.document
                    && t.target == self.original_target
                    && t.query.database == self.database
            })
            && app
                .quick
                .as_ref()
                .is_ok_and(|b| b.0[self.slot].as_ref() == Some(&self.binding))
    }
    pub fn verify(&self) -> Result<()> {
        checked(&self.root, self.slot, &self.binding).map(drop)
    }
    pub fn file(&self) -> &str {
        &self.binding.file
    }
}
fn checked(root: &Path, slot: usize, binding: &Binding) -> Result<String> {
    if Bindings::load(root)?.0[slot].as_ref() != Some(binding) {
        return Err(STALE.into());
    }
    let (sql, digest) = read_query(root, &binding.file)?;
    if digest != binding.digest {
        return Err("Query changed. Rebind in F3 → Queries.".into());
    }
    Ok(sql)
}
pub struct Pending {
    proof: Proof,
    pub file: String,
    pub profile: Profile,
    job: Option<Job<String>>,
    pub fields: Vec<Field>,
    pub cursor: usize,
    pub message: &'static str,
    pub sql: String,
}
impl Pending {
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }
    pub fn paste(&mut self, text: &str) {
        if let Some(f) = self.fields.get_mut(self.cursor)
            && f.value.len() + text.len() <= 4096
            && !text.chars().any(char::is_control)
        {
            f.value.push_str(text);
            self.message = ""
        }
    }
    pub fn key(&mut self, k: KeyEvent) -> Option<Action> {
        use KeyCode::*;
        if k.code == Esc {
            return Some(Action::Dismiss);
        }
        if self.busy() {
            return None;
        }
        match k.code {
            Up | BackTab => self.cursor = self.cursor.saturating_sub(1),
            Tab | Down => self.cursor = (self.cursor + 1).min(self.fields.len() - 1),
            Enter if k.kind == KeyEventKind::Press => return Some(Action::Confirm),
            Char('u') if k.modifiers == crossterm::event::KeyModifiers::CONTROL => {
                self.fields[self.cursor].value.clear()
            }
            Backspace => {
                self.fields[self.cursor].value.pop();
            }
            Char(c) if (k.modifiers - crossterm::event::KeyModifiers::SHIFT).is_empty() => {
                self.paste(&c.to_string())
            }
            _ => {}
        }
        None
    }
}
#[derive(Default)]
pub struct Usage {
    pub count: usize,
    pub rows: usize,
    pub ms: u128,
    pub last: Option<std::time::Instant>,
}
impl App {
    pub fn load_shortcuts(&mut self) {
        self.quick = self
            .library_root
            .as_deref()
            .map_err(|e| *e)
            .and_then(Bindings::load);
    }

    pub fn open_quick_menu(&mut self) {
        let bindings = match &self.quick {
            Ok(bindings) => bindings,
            Err(msg) => {
                self.notice = (*msg).into();
                return;
            }
        };
        let slots: Vec<_> = (0..KEYS.len())
            .filter(|&i| bindings.available(i, self))
            .collect();
        let all = slots.clone();
        let entries: Vec<_> = slots
            .iter()
            .map(|&i| (i, bindings.0[i].clone().unwrap()))
            .collect();
        let root = self.library_root.clone();
        self.dialog = Some(Dialog::QuickMenu(Box::new(Menu {
            slots,
            all,
            profile: self.sources.get(self.target).map(|s| s.profile.clone()),
            selected: 0,
            target: self.target,
            search: String::new(),
            searching: false,
            sort: 0,
            previews: vec![],
            job: Some(start(move || {
                let root = root?;
                let (catalog, _) = store::catalog(&root).unwrap_or_default();
                Ok(entries
                    .into_iter()
                    .map(|(i, b)| {
                        let sql = checked(&root, i, &b);
                        let description = catalog
                            .get(&format!("queries/{}", b.file))
                            .map(|d| {
                                format!(
                                    "{}{}  {}",
                                    if d.star { "★ " } else { "" },
                                    d.description,
                                    d.tags
                                )
                                .trim()
                                .to_owned()
                            })
                            .unwrap_or_default();
                        let search = format!(
                            "{} {} {}",
                            b.file,
                            description,
                            sql.as_deref().unwrap_or_default()
                        )
                        .to_lowercase();
                        Preview {
                            slot: i,
                            file: b.file,
                            description,
                            sql,
                            search,
                        }
                    })
                    .collect())
            })),
        })));
    }
    pub fn quick_menu_action(&mut self, action: Action) {
        let Some(Dialog::QuickMenu(menu)) = &mut self.dialog else {
            return;
        };
        if menu.target != self.target
            || self.sources.get(self.target).map(|s| &s.profile) != menu.profile.as_ref()
        {
            self.dialog = None;
            self.notice = UNAVAILABLE.into();
            return;
        }
        match action {
            Action::LibraryCommand(Command::Recent) => {
                menu.sort = (menu.sort + 1) % 3;
                menu.all.sort_by_key(|&slot| {
                    let usage = self
                        .quick
                        .as_ref()
                        .ok()
                        .and_then(|b| b.file(slot))
                        .and_then(|f| self.usage.get(f));
                    let count = if menu.sort == 2 {
                        usage.map_or(0, |u| u.count)
                    } else {
                        0
                    };
                    let time = if menu.sort != 0 {
                        usage.and_then(|u| u.last)
                    } else {
                        None
                    };
                    (std::cmp::Reverse((count, time)), slot)
                });
                menu.filter();
            }
            Action::LibraryCommand(Command::QuickSearch) => menu.searching = true,
            Action::QuickOpenSlot(slot) => {
                let Some(p) = menu.previews.iter().find(|p| p.slot == slot) else {
                    return;
                };
                let Ok(sql) = &p.sql else {
                    self.notice = "Check the file in F3 before opening.".into();
                    return;
                };
                let (file, sql) = (p.file.clone(), sql.clone());
                self.dialog = None;
                self.recent_files
                    .insert(("queries", file.clone()), std::time::Instant::now());
                self.sidebar_draft(self.target, &file, &sql);
            }
            Action::LibraryCommand(Command::Shortcuts) => {
                let name = menu
                    .slots
                    .get(menu.selected)
                    .and_then(|&slot| self.quick.as_ref().ok()?.file(slot))
                    .map(str::to_owned);
                self.dialog = None;
                self.open_library(false);
                if let Some(Dialog::Library(p)) = &mut self.dialog {
                    p.highlight = name;
                    p.manage = true
                }
            }
            Action::Dismiss => self.dialog = None,
            Action::Library => {
                self.dialog = None;
                self.open_library(false);
            }
            Action::QuickQuery(_) => {
                let same_target = menu.target == self.target;
                self.dialog = None;
                if same_target {
                    self.act(action);
                } else {
                    self.notice = UNAVAILABLE.into();
                }
            }
            _ => {}
        }
    }

    pub fn quick_query(&mut self, slot: usize) -> Result<()> {
        let source = self
            .sources
            .get(self.target)
            .filter(|s| !s.retired && self.databases.is_none())
            .ok_or(UNAVAILABLE)?;
        if self.opening.is_some() {
            return Err("Wait for the file to open.".into());
        }
        let root = self.library_root.clone()?;
        let binding = self
            .quick
            .as_ref()
            .map_err(|e| *e)?
            .0
            .get(slot)
            .and_then(Clone::clone)
            .ok_or("Unassigned. Use F3 → Queries → Ctrl+K.")?;
        if !self.quick.as_ref().unwrap().available(slot, self) {
            return Err(UNAVAILABLE.into());
        }
        let proof = Proof {
            target: self.target,
            profile: source.profile.clone(),
            root: root.clone(),
            slot,
            binding: binding.clone(),
            params: vec![],
            origin: self.tab().id,
            document: (self.tab().editor.document_id, self.tab().editor.revision),
            original_target: self.tab().target,
            original_profile: self
                .sources
                .get(self.tab().target)
                .map(|s| s.profile.clone()),
            database: self.tab().query.database.clone(),
        };
        self.dialog = Some(Dialog::Quick(Box::new(Pending {
            proof,
            profile: source.profile.clone(),
            file: binding.file.clone(),
            job: Some(start(move || checked(&root, slot, &binding))),
            fields: vec![],
            cursor: 0,
            message: "",
            sql: String::new(),
        })));
        Ok(())
    }
    pub fn poll_quick(&mut self) {
        let Some(Dialog::Quick(p)) = &mut self.dialog else {
            return;
        };
        let Some(result) = poll(&mut p.job) else {
            return;
        };
        let Some(Dialog::Quick(mut p)) = self.dialog.take() else {
            unreachable!()
        };
        if !p.proof.matches(self) || p.proof.origin != self.tab().id {
            self.notice = UNAVAILABLE.into();
            return;
        }
        let result = result.and_then(|sql| Ok((declarations(&sql)?, sql)));
        match result {
            Err(e) => self.notice = e.into(),
            Ok((fields, sql)) => {
                p.sql = sql;
                p.fields = fields;
                if p.fields.is_empty() {
                    self.prepare_quick(*p)
                } else {
                    self.dialog = Some(Dialog::Quick(p))
                }
            }
        }
    }
    pub fn prepare_quick(&mut self, mut p: Pending) {
        if p.busy() || !p.proof.matches(self) || self.tab().id != p.proof.origin {
            self.notice =
                "Target, shortcut or document changed. Choose the Quick Query again.".into();
            return;
        }
        if self.prompt_password(p.proof.target, None) {
            return;
        }
        let mut summary = String::new();
        for (i, f) in p.fields.iter().enumerate() {
            match f.bind() {
                Ok(v) => p.proof.params.push(v),
                Err(e) => {
                    p.proof.params.clear();
                    p.cursor = i;
                    p.message = e.message();
                    self.dialog = Some(Dialog::Quick(Box::new(p)));
                    return;
                }
            }
            summary.push_str(&format!("@{}  {}  =  {:?}\n", f.name, f.kind, f.value));
        }
        let different = self.tab().target != p.proof.target
            || self
                .tab()
                .query
                .database
                .as_ref()
                .is_some_and(|db| db != &p.profile.database);
        let review = different
            || p.proof.binding.always
            || !p.fields.is_empty()
            || p.profile.environment == radverk::storage::Environment::Prod;
        self.recent_files
            .insert(("queries", p.file.clone()), std::time::Instant::now());
        let tab = self.blank(p.proof.target, &p.file, &p.sql);
        self.tabs.push(tab);
        self.current = self.tabs.len() - 1;
        self.tab_cursor = self.current;
        self.focus(Pane::Editor);
        self.run_quick(p.proof, review, summary, different);
    }
}
