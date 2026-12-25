//! Only explicitly portable interface options belong in this file.
use crate::{
    app::{Action, App, Dialog},
    workspace::{Job, poll, start},
};
use crossterm::event::{KeyCode::*, KeyEvent, KeyModifiers as Mods};
use radverk::storage::{IoContext, Profiles, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    path::Path,
};

const INVALID: &str = "Unsupported settings. Check the version and values.";
const IO: &str = "Cannot read or save settings. Check the path and permissions.";
const MAX: u64 = 256 * 1024;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Values {
    #[serde(alias = "tx_seconds")]
    warn_seconds: Option<u32>,
    notify_seconds: Option<u32>,
}
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Saved {
    global: Values,
    profiles: BTreeMap<String, Values>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File<T> {
    version: u8,
    settings: T,
}
#[derive(Clone, Default)]
pub struct Settings {
    saved: Saved,
    session: Values,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Item {
    Warn,
    Notify,
}
impl Item {
    pub const ALL: &[Self] = &[Self::Warn, Self::Notify];
    pub fn name(self) -> &'static str {
        match self {
            Self::Warn => "Transactions · warn after",
            Self::Notify => "Queries · notify after",
        }
    }
    fn default_value(self) -> u32 {
        match self {
            Self::Warn => 300,
            Self::Notify => 0,
        }
    }
    fn field(self, v: &mut Values) -> &mut Option<u32> {
        match self {
            Self::Warn => &mut v.warn_seconds,
            Self::Notify => &mut v.notify_seconds,
        }
    }
    fn get(self, mut v: Values) -> Option<u32> {
        *self.field(&mut v)
    }
    fn env(self) -> Option<u32> {
        std::env::var(match self {
            Self::Warn => "RADVERK_TX_WARN_SECONDS",
            Self::Notify => "RADVERK_NOTIFY_SECONDS",
        })
        .ok()?
        .parse()
        .ok()
    }
    fn next(self, value: u32) -> u32 {
        [0, 5, 15, 30, 60, 120, 300, 600, 1800]
            .into_iter()
            .find(|&v| v > value)
            .unwrap_or(0)
    }
    pub fn label(self, value: u32) -> String {
        if value == 0 {
            "Off".into()
        } else {
            format!("{value} s")
        }
    }
}
fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let meta = fs::symlink_metadata(path).io_context(IO)?;
    if !meta.is_file() || meta.len() > MAX {
        return Err(INVALID.into());
    }
    let mut bytes = Vec::new();
    fs::File::options()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(path)
        .io_context(IO)?
        .take(MAX + 1)
        .read_to_end(&mut bytes)
        .io_context(IO)?;
    if bytes.len() as u64 > MAX {
        return Err(INVALID.into());
    }
    let file: File<T> = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
    if file.version > 1 {
        return Err(INVALID.into());
    }
    Ok(file.settings)
}
use std::os::unix::fs::OpenOptionsExt;
fn write<T: Serialize>(path: &Path, values: T, replace: bool) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(&File {
        version: 1,
        settings: values,
    })
    .map_err(|_| INVALID)?;
    if bytes.len() as u64 > MAX {
        return Err(INVALID.into());
    }
    let mut temp =
        tempfile::NamedTempFile::new_in(path.parent().unwrap_or(Path::new("."))).io_context(IO)?;
    temp.write_all(&bytes).io_context(IO)?;
    if replace {
        temp.persist(path).io_context(IO)?;
    } else {
        temp.persist_noclobber(path)
            .io_context("Choose a new settings file.")?;
    }
    Ok(())
}
fn load() -> Result<Saved> {
    let path = Profiles::path()?.with_file_name("interface.json");
    if !path.try_exists().io_context(IO)? {
        return Ok(Saved::default());
    }
    read(&path)
}
fn save(old: Saved, new: Saved) -> Result<()> {
    let _lock = Profiles::lock()?;
    if load()? != old {
        return Err("Settings changed on disk. Restart before saving.".into());
    }
    write(
        &Profiles::path()?.with_file_name("interface.json"),
        new,
        true,
    )
}
impl Settings {
    fn effective(&self, id: &str, item: Item) -> (u32, &'static str) {
        if let Some(value) = item.get(self.session) {
            return (value, "Session");
        }
        if let Some(value) = self.saved.profiles.get(id).and_then(|v| item.get(*v)) {
            return (value, "Profile");
        }
        if let Some(value) = item.get(self.saved.global) {
            return (value, "Global");
        }
        (item.default_value(), "Default")
    }
    pub fn seconds(&self, id: &str, item: Item) -> u64 {
        item.env()
            .unwrap_or_else(|| self.effective(id, item).0)
            .into()
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    List,
    Search,
    Import,
    Export,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Command {
    Close,
    Scope,
    Select(Item),
    Next,
    Reset,
    Save,
    Input(Mode),
    Accept,
    Move(isize),
}
enum Outcome {
    Saved,
    Exported,
    Imported(Values),
}
pub struct Panel {
    pub draft: Settings,
    pub id: String,
    pub name: String,
    pub scope: usize,
    pub item: Item,
    pub mode: Mode,
    pub text: String,
    pub search: String,
    pub message: &'static str,
    job: Option<Job<Outcome>>,
}
impl Panel {
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }
    pub fn visible(&self) -> Vec<Item> {
        Item::ALL
            .iter()
            .copied()
            .filter(|i| {
                i.name()
                    .to_lowercase()
                    .contains(&self.search.to_lowercase())
            })
            .collect()
    }
    fn layer(&mut self) -> &mut Values {
        match self.scope {
            0 => &mut self.draft.saved.global,
            1 => self
                .draft
                .saved
                .profiles
                .entry(self.id.clone())
                .or_default(),
            _ => &mut self.draft.session,
        }
    }
    pub fn value(&self, i: Item) -> String {
        let own = match self.scope {
            0 => i.get(self.draft.saved.global),
            1 => self
                .draft
                .saved
                .profiles
                .get(&self.id)
                .and_then(|v| i.get(*v)),
            _ => i.get(self.draft.session),
        };
        let (v, from) = self.draft.effective(&self.id, i);
        let (v, from) = i.env().map_or((v, from), |v| (v, "Env"));
        format!(
            "{:<28} {:<9} {} · {from}",
            i.name(),
            own.map(|n| i.label(n)).unwrap_or_else(|| "Inherit".into()),
            i.label(v)
        )
    }
    pub fn paste(&mut self, s: &str) {
        if !self.busy()
            && self.mode != Mode::List
            && s.len() + self.text.len() <= 4096
            && !s.chars().any(char::is_control)
        {
            self.text.push_str(s)
        }
    }
    pub fn key(&mut self, k: KeyEvent) -> Option<Action> {
        use Command as C;
        if self.busy() {
            return None;
        }
        let cmd = if self.mode != Mode::List {
            match k.code {
                Esc => C::Close,
                Enter => C::Accept,
                Backspace => {
                    self.text.pop();
                    return None;
                }
                Char('u') if k.modifiers == Mods::CONTROL => {
                    self.text.clear();
                    return None;
                }
                Char(c) if k.modifiers.is_empty() || k.modifiers == Mods::SHIFT => {
                    self.paste(&c.to_string());
                    return None;
                }
                _ => return None,
            }
        } else {
            match k.code {
                Esc => C::Close,
                Tab => C::Scope,
                Down => C::Move(1),
                Up => C::Move(-1),
                Char('/') => C::Input(Mode::Search),
                Enter | Right => C::Next,
                Char('r') => C::Reset,
                Char('s') if k.modifiers == Mods::CONTROL => C::Save,
                Char('i') => C::Input(Mode::Import),
                Char('x') => C::Input(Mode::Export),
                _ => return None,
            }
        };
        Some(Action::Preference(cmd))
    }
}
impl App {
    pub fn load_settings(&mut self) {
        match load() {
            Ok(saved) => self.settings.saved = saved,
            Err(e) => self.notice = e.message().into(),
        }
    }
    pub fn settings_id(&self) -> &str {
        self.sources
            .get(self.tab().target)
            .map_or("", |s| &s.profile.id)
    }
    pub fn open_settings(&mut self) {
        let id = self.settings_id().to_owned();
        let name = self
            .sources
            .get(self.tab().target)
            .map_or_else(|| "Demo".to_string(), |s| s.profile.name.clone());
        self.dialog = Some(Dialog::Settings(Box::new(Panel {
            draft: self.settings.clone(),
            id,
            name,
            scope: 2,
            item: Item::Warn,
            mode: Mode::List,
            text: String::new(),
            search: String::new(),
            message: "",
            job: None,
        })))
    }
    pub fn poll_settings(&mut self) {
        let Some(Dialog::Settings(p)) = &mut self.dialog else {
            return;
        };
        match poll(&mut p.job) {
            Some(Ok(Outcome::Saved)) => {
                self.settings = p.draft.clone();
                self.dialog = None;
                self.notice = "Settings applied.".into();
            }
            Some(Ok(Outcome::Exported)) => p.message = "Exported selected layer only.",
            Some(Ok(Outcome::Imported(v))) => {
                *p.layer() = v;
                p.message = "Imported draft · Ctrl+S to apply."
            }
            Some(Err(e)) => p.message = e.message(),
            None => {}
        }
    }
    pub fn preference(&mut self, a: Action) {
        use Command as C;
        let (Some(Dialog::Settings(p)), Action::Preference(c)) = (&mut self.dialog, a) else {
            return;
        };
        if p.busy() {
            return;
        }
        p.message = "";
        if p.mode != Mode::List && !matches!(c, C::Accept | C::Close) {
            return;
        }
        match c {
            C::Close if p.mode != Mode::List => p.mode = Mode::List,
            C::Close => self.dialog = None,
            C::Scope => {
                p.scope = (p.scope + 1) % 3;
                if p.scope == 1 && p.id.is_empty() {
                    p.scope = 2
                }
            }
            C::Input(mode) => {
                p.mode = mode;
                p.text = if mode == Mode::Search {
                    p.search.clone()
                } else {
                    String::new()
                }
            }
            C::Accept => {
                let mode = std::mem::replace(&mut p.mode, Mode::List);
                let text = std::mem::take(&mut p.text);
                if mode == Mode::Search {
                    p.search = text;
                    if let Some(&first) = p.visible().first() {
                        p.item = first
                    }
                } else if matches!(mode, Mode::Export | Mode::Import) {
                    let values = *p.layer();
                    p.job = Some(start(move || {
                        let path = radverk::expand_home(text.into())?;
                        if mode == Mode::Export {
                            write(&path, values, false)?;
                            Ok(Outcome::Exported)
                        } else {
                            read(&path).map(Outcome::Imported)
                        }
                    }))
                }
            }
            C::Select(i) if p.visible().contains(&i) => p.item = i,
            C::Move(d) => {
                let items = p.visible();
                if let Some(index) = items.iter().position(|&i| i == p.item) {
                    p.item = items[index.saturating_add_signed(d).min(items.len() - 1)]
                }
            }
            C::Next | C::Reset if p.visible().contains(&p.item) => {
                let item = p.item;
                let effective = p.draft.effective(&p.id, item).0;
                let slot = item.field(p.layer());
                *slot = (c == C::Next).then(|| item.next(slot.unwrap_or(effective)));
            }
            C::Save => {
                if self.settings.saved == p.draft.saved {
                    self.settings = p.draft.clone();
                    self.dialog = None;
                    self.notice = "Settings applied.".into();
                } else {
                    let old = self.settings.saved.clone();
                    let new = p.draft.saved.clone();
                    p.job = Some(start(move || save(old, new).map(|_| Outcome::Saved)))
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_profile_import_session_priority_restart_and_portable_export() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("old.json");
        fs::write(&path, r#"{"version":0,"settings":{"tx_seconds":60}}"#).unwrap();
        let mut s = Settings::default();
        s.saved.global.warn_seconds = Some(30);
        s.saved
            .profiles
            .insert("private-id".into(), read(&path).unwrap());
        s.session.warn_seconds = Some(15);
        assert_eq!(s.effective("private-id", Item::Warn), (15, "Session"));
        let path = tmp.path().join("saved.json");
        write(&path, &s.saved, false).unwrap();
        let s = Settings {
            saved: read(&path).unwrap(),
            ..Default::default()
        };
        assert_eq!(s.effective("private-id", Item::Warn), (60, "Profile"));
        assert_eq!(s.effective("other", Item::Warn), (30, "Global"));
        let out = tmp.path().join("out.json");
        write(&out, s.saved.profiles["private-id"], false).unwrap();
        assert!(!fs::read_to_string(&out).unwrap().contains("private-id"));
        assert!(write(&out, s.saved.global, false).is_err());
        for data in [
            r#"{"version":1,"settings":{"password":"a"}}"#,
            r#"{"version":9,"settings":{}}"#,
        ] {
            fs::write(&out, data).unwrap();
            assert!(read::<Values>(&out).is_err());
        }
    }
}
