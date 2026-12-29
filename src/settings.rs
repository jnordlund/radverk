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
const INTERFACE_READ: &str = "Cannot read interface settings.";
const READ: &str = "Cannot read settings file.";
const WRITE: &str = "Cannot save settings file.";
fn binary_option<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<u32>, D::Error> {
    let v = Option::<u32>::deserialize(d)?;
    if v.is_some_and(|v| v > 1) {
        return Err(serde::de::Error::custom(INVALID));
    }
    Ok(v)
}
// Only navigation commands may change places. An imported configuration must
// never turn a navigation key into a write, a run or an approval.
pub const NAV: [Action; 4] = [
    Action::Layout,
    Action::Project,
    Action::Open,
    Action::Agents,
];
pub const NAMES: [&str; 10] = [
    "Layout",
    "Project",
    "Open file",
    "Agents",
    "Palette",
    "Settings",
    "Jobs",
    "About",
    "Library",
    "History",
];
// Portable profiles refer to stable names, never to discriminants of Action.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
enum Alias {
    Layout,
    Project,
    Open,
    Agents,
    Palette,
    Settings,
    Jobs,
    About,
    Library,
    History,
}
const ALIASES: [Alias; 10] = [
    Alias::Layout,
    Alias::Project,
    Alias::Open,
    Alias::Agents,
    Alias::Palette,
    Alias::Settings,
    Alias::Jobs,
    Alias::About,
    Alias::Library,
    Alias::History,
];
const ALT: [&str; 12] = [
    "Alt+A", "Alt+B", "Alt+C", "Alt+D", "Alt+E", "Alt+F", "Alt+G", "Alt+H", "Alt+I", "Alt+J",
    "Alt+K", "Alt+L",
];
type Extra = [Option<Alias>; 12];
impl Alias {
    fn action(self) -> Action {
        match self {
            Self::Layout => Action::Layout,
            Self::Project => Action::Project,
            Self::Open => Action::Open,
            Self::Agents => Action::Agents,
            Self::Palette => Action::Palette,
            Self::Settings => Action::Settings,
            Self::Jobs => Action::JobsPanel,
            Self::About => Action::About,
            Self::Library => Action::Library,
            Self::History => Action::History,
        }
    }
    fn name(self) -> &'static str {
        NAMES[ALIASES.iter().position(|&x| x == self).unwrap()]
    }
}
fn alt_slot(k: KeyEvent) -> Option<usize> {
    match (k.code, k.modifiers) {
        (Char(c @ 'a'..='l'), Mods::ALT) => Some((c as u8 - b'a') as usize),
        _ => None,
    }
}
#[derive(Clone, Copy)]
enum Pending {
    Swap(usize),
    Extra(usize),
    Clear,
}

const KEYS: [&str; 4] = ["F1", "Ctrl+B", "Ctrl+O", "Ctrl+E"];
// Preserve the two original preset values. Other values encode the action
// assigned to each key, most significant digit first.
fn mapping(code: u32) -> [usize; 4] {
    match code {
        0 => [0, 1, 2, 3],
        1 => [1, 0, 2, 3],
        n => [1000, 100, 10, 1].map(|d| ((n / d) % 10) as usize),
    }
}
fn binding_option<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<u32>, D::Error> {
    let value = Option::<u32>::deserialize(d)?;
    if let Some(v) = value {
        let mut m = mapping(v);
        m.sort();
        if v > 3210 || m != [0, 1, 2, 3] {
            return Err(serde::de::Error::custom(INVALID));
        }
    }
    Ok(value)
}
fn key_index(a: Action) -> Option<usize> {
    NAV.iter().position(|&x| x == a)
}
const MAX: u64 = 256 * 1024;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Values {
    #[serde(alias = "tx_seconds")]
    warn_seconds: Option<u32>,
    notify_seconds: Option<u32>,
    #[serde(skip)]
    desktop: Option<u32>,
    #[serde(deserialize_with = "binary_option")]
    light_theme: Option<u32>,
    #[serde(deserialize_with = "binding_option")]
    swap_navigation: Option<u32>,
    extra_keys: Option<Extra>,
    #[serde(deserialize_with = "binary_option")]
    contrast: Option<u32>,
    #[serde(deserialize_with = "binary_option")]
    rounded: Option<u32>,
    #[serde(deserialize_with = "binary_option")]
    blue_focus: Option<u32>,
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
    Desktop,
    Theme,
    Bindings,
    Contrast,
    Corners,
    Accent,
}
impl Item {
    pub const ALL: &[Self] = &[
        Self::Warn,
        Self::Notify,
        Self::Theme,
        Self::Bindings,
        Self::Accent,
        Self::Corners,
        Self::Contrast,
        Self::Desktop,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Warn => "Transactions · warn after",
            Self::Desktop => "Queries · system alerts",
            Self::Notify => "Queries · notify after",
            Self::Theme => "Appearance · theme",
            Self::Accent => "Appearance · focus",
            Self::Corners => "Appearance · frames",
            Self::Contrast => "Appearance · contrast",
            Self::Bindings => "Keys · Layout / Project",
        }
    }
    fn default_value(self) -> u32 {
        match self {
            Self::Warn => 300,
            _ => 0,
        }
    }
    fn field(self, v: &mut Values) -> &mut Option<u32> {
        match self {
            Self::Warn => &mut v.warn_seconds,
            Self::Desktop => &mut v.desktop,
            Self::Notify => &mut v.notify_seconds,
            Self::Theme => &mut v.light_theme,
            Self::Accent => &mut v.blue_focus,
            Self::Corners => &mut v.rounded,
            Self::Contrast => &mut v.contrast,
            Self::Bindings => &mut v.swap_navigation,
        }
    }
    fn get(self, mut v: Values) -> Option<u32> {
        *self.field(&mut v)
    }
    fn env(self) -> Option<u32> {
        std::env::var(match self {
            Self::Warn => "RADVERK_TX_WARN_SECONDS",
            Self::Notify => "RADVERK_NOTIFY_SECONDS",
            _ => return None,
        })
        .ok()?
        .parse()
        .ok()
    }
    fn next(self, value: u32) -> u32 {
        if !matches!(self, Self::Warn | Self::Notify) {
            return u32::from(value == 0);
        }
        [0, 5, 15, 30, 60, 120, 300, 600, 1800]
            .into_iter()
            .find(|&v| v > value)
            .unwrap_or(0)
    }
    pub fn label(self, value: u32) -> String {
        if self == Self::Accent {
            return if value == 0 { "Mint" } else { "Blue" }.into();
        }
        if self == Self::Corners {
            return if value == 0 { "Square" } else { "Rounded" }.into();
        }
        if self == Self::Contrast {
            return if value == 0 { "Normal" } else { "High" }.into();
        }
        if self == Self::Desktop {
            return if value == 0 { "Off" } else { "On" }.into();
        }
        if self == Self::Theme {
            return if value == 0 { "Dark" } else { "Light" }.into();
        }
        if self == Self::Bindings {
            return match value {
                0 => "F1/Ctrl+B",
                1 => "Ctrl+B/F1",
                _ => "Custom",
            }
            .into();
        }
        if value == 0 {
            "Off".into()
        } else {
            format!("{value} s")
        }
    }
}
pub(crate) fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    read_with_context(path, READ)
}
fn read_with_context<T: serde::de::DeserializeOwned>(
    path: &Path,
    operation: &'static str,
) -> Result<T> {
    let meta = fs::symlink_metadata(path).io_context(operation)?;
    if !meta.is_file() || meta.len() > MAX {
        return Err(INVALID.into());
    }
    let mut bytes = Vec::new();
    fs::File::options()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(path)
        .io_context(operation)?
        .take(MAX + 1)
        .read_to_end(&mut bytes)
        .io_context(operation)?;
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
pub(crate) fn write<T: Serialize>(path: &Path, values: T, replace: bool) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(&File {
        version: 1,
        settings: values,
    })
    .map_err(|_| INVALID)?;
    if bytes.len() as u64 > MAX {
        return Err(INVALID.into());
    }
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))
        .io_context(WRITE)?;
    temp.write_all(&bytes).io_context(WRITE)?;
    if replace {
        temp.persist(path).io_context(WRITE)?;
    } else {
        temp.persist_noclobber(path)
            .io_context("Choose a new settings file.")?;
    }
    Ok(())
}
fn load() -> Result<Saved> {
    let path = Profiles::path()?.with_file_name("interface.json");
    if !path.try_exists().io_context(INTERFACE_READ)? {
        return Ok(Saved::default());
    }
    read_with_context(&path, INTERFACE_READ)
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
    fn extra(&self, id: &str) -> Extra {
        self.session
            .extra_keys
            .or_else(|| self.saved.profiles.get(id)?.extra_keys)
            .or(self.saved.global.extra_keys)
            .unwrap_or_default()
    }
    fn navigation(&self, id: &str, a: Action) -> Action {
        let m = mapping(self.effective(id, Item::Bindings).0);
        key_index(a).map_or(a, |i| NAV[m[i]])
    }
    fn assigned(&self, id: &str) -> [&'static str; 4] {
        let mut keys = KEYS;
        for (i, dest) in mapping(self.effective(id, Item::Bindings).0)
            .into_iter()
            .enumerate()
        {
            keys[dest] = KEYS[i]
        }
        keys
    }
    pub fn alerts(&self) -> bool {
        self.session.desktop == Some(1)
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
    Test,
    Bind,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Command {
    Close,
    Scope,
    Select(Item),
    Choose(usize),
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
    pub command: usize,
    pending: Option<Pending>,
    pub mode: Mode,
    pub text: String,
    pub search: String,
    pub message: String,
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
            && matches!(self.mode, Mode::Search | Mode::Import | Mode::Export)
            && s.len() + self.text.len() <= 4096
            && !s.chars().any(char::is_control)
        {
            self.text.push_str(s)
        }
    }
    fn bindings(&self) -> u32 {
        let layer = match self.scope {
            0 => Some(self.draft.saved.global),
            1 => self.draft.saved.profiles.get(&self.id).copied(),
            _ => Some(self.draft.session),
        };
        layer
            .and_then(|v| v.swap_navigation)
            .unwrap_or_else(|| self.draft.effective(&self.id, Item::Bindings).0)
    }
    fn layer_keys(&self) -> Extra {
        let global = self.draft.saved.global.extra_keys.unwrap_or_default();
        match self.scope {
            0 => global,
            1 => self
                .draft
                .saved
                .profiles
                .get(&self.id)
                .and_then(|v| v.extra_keys)
                .unwrap_or(global),
            _ => self.draft.extra(&self.id),
        }
    }
    pub fn names_for(&self, i: usize) -> String {
        let mut keys = vec![];
        if i < NAV.len() {
            keys.push(self.binding(i))
        }
        for (slot, a) in self.layer_keys().iter().enumerate() {
            if *a == Some(ALIASES[i]) {
                keys.push(ALT[slot])
            }
        }
        keys.join(" ")
    }
    fn binding(&self, i: usize) -> &'static str {
        KEYS[mapping(self.bindings())
            .iter()
            .position(|&x| x == i)
            .unwrap()]
    }
    pub fn key(&mut self, k: KeyEvent) -> Option<Action> {
        use Command as C;
        if self.busy() {
            return None;
        }
        if self.mode == Mode::Bind {
            match k.code {
                Esc => return Some(Action::Preference(C::Close)),
                Up => {
                    return Some(Action::Preference(C::Choose(
                        self.command.saturating_sub(1),
                    )));
                }
                Down => {
                    return Some(Action::Preference(C::Choose(
                        (self.command + 1).min(NAMES.len() - 1),
                    )));
                }
                Enter => return Some(Action::Preference(C::Accept)),
                _ => {}
            }
            self.pending = None;
            if let Some(slot) = alt_slot(k) {
                self.pending = Some(Pending::Extra(slot));
                self.text = match self.layer_keys()[slot] {
                    Some(other) => format!(
                        "{} in use by {} · Enter reassigns to {}",
                        ALT[slot],
                        other.name(),
                        NAMES[self.command]
                    ),
                    None => format!("Enter assigns {} to {}", ALT[slot], NAMES[self.command]),
                };
                return None;
            }
            if k.code == Backspace {
                self.pending = Some(Pending::Clear);
                self.text = "Enter removes extra keys for this command.".into();
                return None;
            }
            let allowed = self.command < NAV.len()
                && matches!(
                    (k.code, k.modifiers),
                    (F(1), Mods::NONE) | (Char(_), Mods::CONTROL)
                );
            if let Some(slot) = crate::palette::global_key(k, true)
                .and_then(key_index)
                .filter(|_| allowed)
            {
                let other = mapping(self.bindings())[slot];
                if other == self.command {
                    self.text = "Already assigned.".into()
                } else {
                    self.pending = Some(Pending::Swap(slot));
                    self.text = format!(
                        "Conflict with {} · Enter swaps with {}",
                        NAMES[other], NAMES[self.command]
                    );
                }
            } else {
                self.text = "Reserved or local key. Use Alt+A to Alt+L for extra keys.".into()
            }
            return None;
        }
        if self.mode == Mode::Test && k.code != Esc {
            if let Some(slot) = alt_slot(k) {
                self.text = format!(
                    "{} · Navigation · {}",
                    ALT[slot],
                    self.draft.extra(&self.id)[slot].map_or("Unassigned", Alias::name)
                );
                return None;
            }
            let action =
                crate::palette::global_key(k, true).map(|a| self.draft.navigation(&self.id, a));
            self.text = format!(
                "{:?} {:?} · {}",
                k.modifiers,
                k.code,
                match action {
                    Some(Action::Open) => "Open file",
                    Some(Action::Agents) => "Agents",
                    Some(Action::Layout) => "Layout",
                    Some(Action::Project) => "SQL project",
                    Some(_) => "Reserved · conflict",
                    None => "Local or unassigned",
                }
            );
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
                Char('k') => C::Input(Mode::Bind),
                Char('t') => C::Input(Mode::Test),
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
    pub fn extra_key(&self, k: KeyEvent) -> Option<Action> {
        if self.editing {
            return None;
        }
        let slot = alt_slot(k)?;
        self.settings.extra(self.settings_id())[slot].map(Alias::action)
    }
    pub fn extra_help(&self) -> Vec<(&'static str, &'static str)> {
        self.settings
            .extra(self.settings_id())
            .into_iter()
            .enumerate()
            .filter_map(|(i, a)| Some((ALT[i], a?.name())))
            .collect()
    }
    pub fn assigned_keys(&self) -> [&'static str; 4] {
        self.settings.assigned(self.settings_id())
    }
    pub fn shortcut(&self, a: Action) -> Option<&'static str> {
        key_index(a)
            .map(|i| self.assigned_keys()[i])
            .or_else(|| crate::palette::shortcut(a))
    }
    pub fn navigation(&self, a: Action) -> Action {
        self.settings.navigation(self.settings_id(), a)
    }
    pub fn light_theme(&self) -> bool {
        self.appearance(Item::Theme)
    }
    pub fn appearance(&self, item: Item) -> bool {
        if let Some(Dialog::Settings(p)) = &self.dialog {
            return p.draft.effective(&p.id, item).0 == 1;
        }
        self.settings.effective(self.settings_id(), item).0 == 1
    }
    pub fn load_settings(&mut self) {
        self.result_layouts.load();
        self.comparison.load();
        self.profiler_filters.load();
        self.formats.presets.load();
        match load() {
            Ok(saved) => self.settings.saved = saved,
            Err(e) => self.notice = e.into(),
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
            command: 0,
            pending: None,
            mode: Mode::List,
            text: String::new(),
            search: String::new(),
            message: String::new(),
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
            Some(Ok(Outcome::Exported)) => p.message = "Exported selected layer only.".into(),
            Some(Ok(Outcome::Imported(v))) => {
                let desktop = p.layer().desktop;
                *p.layer() = Values { desktop, ..v };
                p.message = "Imported draft · Ctrl+S to apply.".into()
            }
            Some(Err(e)) => p.message = e.into(),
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
        p.message.clear();
        if p.mode == Mode::Bind {
            match c {
                C::Close => p.mode = Mode::List,
                C::Choose(i) if i < NAMES.len() => {
                    p.command = i;
                    p.pending = None;
                    p.text.clear()
                }
                C::Accept => match p.pending.take() {
                    Some(Pending::Swap(slot)) => {
                        let mut m = mapping(p.bindings());
                        let old = m.iter().position(|&x| x == p.command).unwrap();
                        m.swap(slot, old);
                        p.layer().swap_navigation =
                            Some(m.into_iter().fold(0, |n, i| n * 10 + i as u32));
                        p.text = "Swapped in draft. Esc returns to settings.".into();
                    }
                    Some(change) => {
                        let mut keys = p.layer_keys();
                        let selected = Some(ALIASES[p.command]);
                        match change {
                            Pending::Extra(slot) => keys[slot] = selected,
                            Pending::Clear => keys
                                .iter_mut()
                                .filter(|v| **v == selected)
                                .for_each(|v| *v = None),
                            Pending::Swap(_) => unreachable!(),
                        }
                        p.layer().extra_keys = Some(keys);
                        p.text = "Extra keys updated in draft.".into();
                    }
                    None => {}
                },
                _ => {}
            }
            return;
        }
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
                p.pending = None;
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
                if item == Item::Desktop && p.scope != 2 {
                    p.message = "System alerts are session only. Select Session.".into();
                    return;
                }
                let effective = p.draft.effective(&p.id, item).0;
                if item == Item::Bindings && c == C::Reset {
                    p.layer().extra_keys = None
                }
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

/// Local choices never travel with portable settings. Refuse stale overwrites
/// instead of silently dropping a second instance's changes.
pub struct Local<T> {
    file: &'static str,
    pub data: T,
    saving: Option<Job<T>>,
    // Merge rapid changes against the latest request, never against stale disk state.
    requested: Option<T>,
    pub status: String,
}
impl<T: Default + Clone + PartialEq + Serialize + serde::de::DeserializeOwned + Send + 'static>
    Local<T>
{
    pub fn new(file: &'static str) -> Self {
        Self {
            file,
            data: T::default(),
            saving: None,
            requested: None,
            status: String::new(),
        }
    }
    fn read(file: &str) -> Result<T> {
        let path = Profiles::path()?.with_file_name(file);
        if path.try_exists().io_context(READ)? {
            read(&path)
        } else {
            Ok(T::default())
        }
    }
    pub fn load(&mut self) {
        match Self::read(self.file) {
            Ok(v) => self.data = v,
            Err(e) => self.status = e.into(),
        }
    }
    pub fn busy(&self) -> bool {
        self.saving.is_some()
    }
    pub fn latest(&self) -> &T {
        self.requested.as_ref().unwrap_or(&self.data)
    }
    pub fn save(&mut self, data: T) {
        if self.busy() {
            self.requested = Some(data);
            return;
        }
        self.requested = Some(data.clone());
        let old = self.data.clone();
        let file = self.file;
        self.status = "Saving…".into();
        self.saving = Some(start(move || {
            let _guard = Profiles::lock()?;
            if Self::read(file)? != old {
                return Err("Settings changed on disk. Restart before saving.".into());
            }
            write(&Profiles::path()?.with_file_name(file), &data, true)?;
            Ok(data)
        }));
    }
    pub fn tick(&mut self) {
        if let Some(result) = poll(&mut self.saving) {
            let requested = self.requested.take();
            self.status = match result {
                Ok(data) => {
                    self.data = data;
                    if let Some(next) = requested
                        && next != self.data
                    {
                        self.save(next);
                        return;
                    }
                    "Saved".into()
                }
                Err(e) => e.into(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings_failures_keep_the_operation_and_redact_input() {
        use crate::tests::{paint, settle};
        use std::io::{Error, ErrorKind};
        let mut app = App::new();
        app.open_settings();
        for (kind, operation, reason) in [
            (
                ErrorKind::PermissionDenied,
                INTERFACE_READ,
                "Permission denied.",
            ),
            (ErrorKind::NotFound, READ, "File or directory not found."),
            (ErrorKind::StorageFull, WRITE, "Disk full."),
        ] {
            let Some(Dialog::Settings(p)) = &mut app.dialog else {
                panic!()
            };
            p.job = Some(start(move || {
                Err(Error::new(kind, "/private/path password=marker SELECT 1"))
                    .io_context(operation)
            }));
            settle(&mut app);
            let screen = paint(&mut app, 80, 24);
            assert!(
                screen.contains(&format!("{reason} {operation}")),
                "{screen}"
            );
            assert!(!screen.contains("marker") && !screen.contains("/private/path"));
        }
    }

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
