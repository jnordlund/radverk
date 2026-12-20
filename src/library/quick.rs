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
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bindings([Option<Binding>; KEYS.len()]);

impl Bindings {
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

    fn save(mut self, root: &Path, slot: usize, file: Option<String>) -> Result<Self> {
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
            Some(Binding { file, digest })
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
    let sql = files::load(root.join("queries").join(file))?.original;
    if sql.trim().is_empty() {
        return Err("Saved query is empty.".into());
    }
    let digest = format!("{:x}", Sha256::digest(sql.as_bytes()));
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
        let slot = match action {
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
                self.writing = true;
                self.job = Some(start(move || {
                    let status = if file.is_some() {
                        "Shortcut saved."
                    } else {
                        "Shortcut removed."
                    };
                    Ok(Output::Shortcuts(
                        bindings.save(&root, current, file)?,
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

pub struct Menu {
    pub slots: Vec<usize>,
    pub selected: usize,
    target: usize,
}

impl Menu {
    pub fn step(&mut self, delta: isize) {
        self.selected = self
            .selected
            .saturating_add_signed(delta)
            .min(self.slots.len().saturating_sub(1));
    }

    pub fn key(&mut self, k: KeyEvent) -> Option<Action> {
        use KeyCode::*;
        match k.code {
            Esc => return Some(Action::Dismiss),
            Up => self.step(-1),
            Down => self.step(1),
            _ if k.kind != KeyEventKind::Press || !k.modifiers.is_empty() => {}
            F(3) => return Some(Action::Library),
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

pub struct Pending {
    target: usize,
    pub profile: Profile,
    pub file: String,
    job: Option<Job<String>>,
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
        self.dialog = Some(Dialog::QuickMenu(Menu {
            slots: (0..KEYS.len())
                .filter(|&i| bindings.file(i).is_some())
                .collect(),
            selected: 0,
            target: self.target,
        }));
    }

    pub fn quick_menu_action(&mut self, action: Action) {
        let Some(Dialog::QuickMenu(menu)) = &self.dialog else {
            return;
        };
        match action {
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
        self.dialog = Some(Dialog::Quick(Box::new(Pending {
            target: self.target,
            profile: source.profile.clone(),
            file: binding.file.clone(),
            job: Some(start(move || {
                if Bindings::load(&root)?.0[slot].as_ref() != Some(&binding) {
                    return Err(STALE.into());
                }
                let (sql, digest) = read_query(&root, &binding.file)?;
                if digest != binding.digest {
                    return Err("Query changed. Rebind in F3 → Queries.".into());
                }
                Ok(sql)
            })),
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
        let Some(Dialog::Quick(p)) = self.dialog.take() else {
            unreachable!()
        };
        let sql = match result {
            Ok(sql) => sql,
            Err(msg) => {
                self.notice = msg.into();
                return;
            }
        };
        if self.target != p.target
            || self.databases.is_some()
            || !self
                .sources
                .get(p.target)
                .is_some_and(|s| !s.retired && s.profile == p.profile)
        {
            self.notice = UNAVAILABLE.into();
            return;
        }
        // Keep unsaved edits, selections and transactions in the original tab.
        let tab = self.blank(p.target, &p.file, &sql.replace("\r\n", "\n"));
        self.tabs.push(tab);
        self.current = self.tabs.len() - 1;
        self.tab_cursor = self.current;
        self.focus(Pane::Editor);
        self.act(Action::Run);
        if self.tab().query.run.is_some() {
            self.notice = format!(
                "{} · {} / {}",
                p.profile.environment, p.profile.name, p.profile.database
            );
        }
    }
}
