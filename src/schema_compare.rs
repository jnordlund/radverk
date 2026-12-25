//! Interactive, read-only database comparison. SQL can only be reviewed and saved.
use crate::{
    app::{Action, App, Dialog},
    document::{Document, Format},
    query::REVIEW_WIDTH,
    workspace::{Job, poll, start},
};
use crossterm::event::{KeyCode::*, KeyEvent, KeyModifiers};
use radverk::{
    db::{
        self,
        provision::compare::{self, Change, Event, Request, Session},
    },
    storage::Profile,
};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Command {
    Diagnostics,
    Choose(bool),
    Swap,
    Move(isize),
    Select(usize),
    Accept,
    Back,
    Toggle,
    Filter,
    Risk,
    Included,
    Clear,
    Generate,
    Save,
}
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Stage {
    Setup,
    Profiles,
    Databases,
    Changes,
    Detail,
    Script,
    Save,
}

enum Loaded {
    Names(Vec<String>),
    Preview(Document, Option<Arc<String>>),
    Saved,
}

pub struct Panel {
    pub source: Profile,
    pub package: Option<std::path::PathBuf>,
    pub target: Option<Profile>,
    pub stage: Stage,
    profiles: Vec<Profile>,
    profile: usize,
    picking_target: bool,
    names: Vec<String>,
    pub choices: Vec<usize>,
    pub text: String,
    pub changes: Vec<Change>,
    pub visible: Vec<usize>,
    pub needle: String,
    pub filtering: bool,
    pub risk_only: bool,
    pub included_only: bool,
    pub selected: usize,
    pub page: usize,
    pub scroll: usize,
    pub preview: Document,
    pub destructive: bool,
    pub message: &'static str,
    pub progress: &'static str,
    script: Option<Arc<String>>,
    pub diagnose: bool,
    pub diagnostics: radverk::diagnostics::Diagnostics,
    session: Option<Session>,
    job: Option<Job<Loaded>>,
    stop: CancellationToken,
}

impl App {
    pub fn compare_databases(&mut self) {
        let Some(db) = self
            .databases
            .as_ref()
            .and_then(|d| d.entries.get(self.table))
            .filter(|db| db.accessible)
        else {
            self.notice = "Choose an accessible database.".into();
            return;
        };
        let mut source = self.sources[self.target].profile.clone();
        source.database.clone_from(&db.name);
        let mut profiles = vec![];
        for s in self.sources.iter().filter(|s| !s.retired) {
            if !profiles.iter().any(|p: &Profile| p.id == s.profile.id) {
                profiles.push(s.profile.clone());
            }
        }
        self.dialog = Some(Dialog::Schema(Box::new(Panel::new(source, profiles))));
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

impl Panel {
    pub fn package(path: std::path::PathBuf, target: Profile, diagnose: bool) -> Self {
        let mut p = Self::new(target.clone(), vec![]);
        p.package = Some(path);
        p.target = Some(target);
        p.diagnose = diagnose;
        p
    }
    fn new(source: Profile, profiles: Vec<Profile>) -> Self {
        Self {
            source,
            package: None,
            target: None,
            stage: Stage::Setup,
            profiles,
            profile: 0,
            picking_target: true,
            names: vec![],
            choices: vec![],
            text: String::new(),
            changes: vec![],
            visible: vec![],
            needle: String::new(),
            filtering: false,
            risk_only: false,
            included_only: false,
            selected: 0,
            page: 1,
            scroll: 0,
            preview: Document::default(),
            destructive: false,
            message: "",
            progress: "",
            script: None,
            diagnose: false,
            diagnostics: Default::default(),
            session: None,
            job: None,
            stop: CancellationToken::new(),
        }
    }
    pub fn busy(&self) -> bool {
        !self.progress.is_empty()
    }
    pub fn choice(&self, i: usize) -> String {
        let n = self.choices[i];
        if self.stage == Stage::Profiles {
            let p = &self.profiles[n];
            format!("{} · {} · {}", p.environment, p.name, p.endpoint())
        } else {
            self.names[n].clone()
        }
    }
    pub fn picking(&self) -> &str {
        if self.picking_target {
            "target"
        } else {
            "source"
        }
    }
    pub fn profile(&self) -> &str {
        &self.profiles[self.profile].name
    }
    fn filter(&mut self) {
        let term = self.text.to_lowercase();
        self.choices = if self.stage == Stage::Profiles {
            self.profiles
                .iter()
                .enumerate()
                .filter(|(_, p)| p.name.to_lowercase().contains(&term))
                .map(|(i, _)| i)
                .collect()
        } else {
            self.names
                .iter()
                .enumerate()
                .filter(|(_, n)| n.to_lowercase().contains(&term))
                .map(|(i, _)| i)
                .collect()
        };
        self.selected = 0;
    }
    fn refresh_changes(&mut self) {
        let term = self.needle.to_lowercase();
        self.visible = self
            .changes
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                (!self.risk_only || c.risk())
                    && (!self.included_only || c.included)
                    && (term.is_empty()
                        || [&c.name, &c.kind, &c.action]
                            .iter()
                            .any(|s| s.to_lowercase().contains(&term)))
            })
            .map(|(i, _)| i)
            .collect();
        if !self.visible.contains(&self.selected) {
            self.selected = self.visible.first().copied().unwrap_or_default();
        }
    }
    fn clear_filters(&mut self) {
        self.needle.clear();
        self.filtering = false;
        self.risk_only = false;
        self.included_only = false;
        self.refresh_changes();
    }
    pub fn paste(&mut self, s: &str) {
        if self.filtering && !self.busy() && !s.chars().any(char::is_control) {
            self.needle.push_str(s);
            self.refresh_changes();
            return;
        }
        if self.busy() || !matches!(self.stage, Stage::Profiles | Stage::Databases | Stage::Save) {
            return;
        }
        if s.chars().any(char::is_control) {
            self.message = "Paste a single line.";
            return;
        }
        self.text.push_str(s);
        if self.stage != Stage::Save {
            self.filter();
        }
    }
    pub fn key(&mut self, k: KeyEvent) -> Option<Action> {
        use Command as C;
        if self.filtering && !self.busy() {
            match k.code {
                Esc => self.clear_filters(),
                Enter => self.filtering = false,
                Backspace => {
                    self.needle.pop();
                }
                Char('u') if k.modifiers.contains(KeyModifiers::CONTROL) => self.needle.clear(),
                Char(c) if !c.is_control() && !k.modifiers.contains(KeyModifiers::CONTROL) => {
                    self.needle.push(c)
                }
                _ => return None,
            }
            self.refresh_changes();
            return None;
        }
        let editing = matches!(self.stage, Stage::Profiles | Stage::Databases | Stage::Save);
        Some(Action::SchemaCommand(match k.code {
            Esc | F(6) if self.busy() => C::Back,
            _ if self.busy() => return None,
            F(2) if self.stage == Stage::Setup
                && k.kind == crossterm::event::KeyEventKind::Press =>
            {
                C::Diagnostics
            }
            Char('/') if self.stage == Stage::Changes => C::Filter,
            F(2) => C::Risk,
            F(3) => C::Included,
            F(4) => C::Clear,
            Esc => C::Back,
            Enter => C::Accept,
            Up => C::Move(-1),
            Down => C::Move(1),
            Home => C::Move(isize::MIN),
            End => C::Move(isize::MAX),
            PageUp => C::Move(-(self.page as isize)),
            PageDown => C::Move(self.page as isize),
            _ if editing => {
                match k.code {
                    Char('u') if k.modifiers.contains(KeyModifiers::CONTROL) => self.text.clear(),
                    Backspace => {
                        self.text.pop();
                    }
                    Char(c) if !c.is_control() && !k.modifiers.contains(KeyModifiers::CONTROL) => {
                        self.text.push(c)
                    }
                    _ => return None,
                }
                if self.stage != Stage::Save {
                    self.filter();
                }
                return None;
            }
            Char('a') => C::Choose(false),
            Char('b') => C::Choose(true),
            Char('w') => C::Swap,
            Char(' ') => C::Toggle,
            Char('g') => C::Generate,
            Char('s') => C::Save,
            _ => return None,
        }))
    }

    fn reset(&mut self) {
        self.stop.cancel();
        self.stop = CancellationToken::new();
        self.session = None;
        self.job = None;
        self.stage = Stage::Setup;
        self.progress = "";
        self.preview = Document::default();
        self.script = None;
        self.changes.clear();
        self.clear_filters();
        self.selected = 0;
    }

    pub fn command(&mut self, cmd: Command) -> bool {
        use Command as C;
        use Stage::*;
        if self.busy() {
            if cmd == C::Back && self.stage != Save {
                self.reset();
                self.message = "Cancelled. No changes applied.";
            }
            return false;
        }
        self.message = "";
        if self.stage == Setup {
            self.diagnostics = Default::default();
        }
        match cmd {
            C::Diagnostics if self.stage == Setup => self.diagnose = !self.diagnose,
            C::Back => match self.stage {
                Setup => return true,
                Profiles | Changes => self.reset(),
                Databases => self.choose(self.picking_target),
                Detail | Script => {
                    self.stage = Changes;
                    self.script = None;
                    self.preview = Document::default();
                }
                Save => self.stage = Script,
            },
            C::Move(d) if matches!(self.stage, Detail | Script) => {
                self.scroll = self
                    .scroll
                    .saturating_add_signed(d)
                    .min(self.preview.lines.saturating_sub(self.page));
            }
            C::Filter | C::Risk | C::Included | C::Clear if self.stage == Changes => {
                self.filtering = cmd == C::Filter;
                match cmd {
                    C::Risk => self.risk_only = !self.risk_only,
                    C::Included => self.included_only = !self.included_only,
                    C::Clear => self.clear_filters(),
                    _ => {}
                }
                self.refresh_changes();
            }
            C::Move(d) if self.stage == Changes => {
                if let Ok(at) = self.visible.binary_search(&self.selected) {
                    self.selected =
                        self.visible[at.saturating_add_signed(d).min(self.visible.len() - 1)];
                }
            }
            C::Move(d) if matches!(self.stage, Profiles | Databases) => {
                let n = self.choices.len();
                self.selected = self
                    .selected
                    .saturating_add_signed(d)
                    .min(n.saturating_sub(1));
            }
            C::Select(i) if self.stage == Changes && self.visible.contains(&i) => self.selected = i,
            C::Select(i)
                if matches!(self.stage, Profiles | Databases) && i < self.choices.len() =>
            {
                self.selected = i
            }
            C::Choose(target) if self.stage == Setup && self.package.is_none() => {
                self.choose(target)
            }
            C::Swap if self.stage == Setup && self.package.is_none() => {
                if let Some(target) = self.target.as_mut() {
                    std::mem::swap(&mut self.source, target);
                }
            }
            C::Accept if self.stage == Setup => {
                if let Some(target) = &self.target {
                    self.progress = "Opening comparison…";
                    self.diagnostics =
                        radverk::diagnostics::Diagnostics::new(std::mem::take(&mut self.diagnose));
                    self.session = Some(match &self.package {
                        Some(file) => {
                            Session::package(file.clone(), target.clone(), self.diagnostics.clone())
                        }
                        None => Session::open(
                            [self.source.clone(), target.clone()],
                            self.diagnostics.clone(),
                        ),
                    });
                } else {
                    self.choose(true);
                }
            }
            C::Accept if matches!(self.stage, Profiles | Databases) => {
                if let Some(&index) = self.choices.get(self.selected) {
                    if self.stage == Profiles {
                        self.profile = index;
                        let mut profile = self.profiles[index].clone();
                        profile.database = "master".into();
                        let stop = self.stop.clone();
                        self.progress = "Listing databases…";
                        self.job = Some(start(move || {
                            let dbs =
                                db::read_cancellable(&profile, db::login, stop, db::databases)?;
                            Ok(Loaded::Names(
                                dbs.into_iter()
                                    .filter(|d| d.accessible)
                                    .map(|d| d.name)
                                    .collect(),
                            ))
                        }));
                    } else {
                        let mut profile = self.profiles[self.profile].clone();
                        profile.database.clone_from(&self.names[index]);
                        if self.picking_target {
                            self.target = Some(profile);
                        } else {
                            self.source = profile;
                        }
                        self.stage = Setup;
                    }
                }
            }
            C::Accept
                if self.stage == Changes
                    && !self.filtering
                    && self.visible.contains(&self.selected) =>
            {
                self.send(Request::Detail(self.selected), "Reading definitions…")
            }
            C::Toggle
                if self.stage == Changes
                    && !self.filtering
                    && self.visible.contains(&self.selected) =>
            {
                if self.changes[self.selected].selectable {
                    self.send(Request::Toggle(self.selected), "Resolving dependencies…");
                } else {
                    self.message = "Grouped by DacFx. Toggle the containing object.";
                }
            }
            C::Generate if self.stage == Changes => {
                if self.filtering
                    || self
                        .changes
                        .iter()
                        .enumerate()
                        .any(|(i, c)| c.included && self.visible.binary_search(&i).is_err())
                {
                    self.message = "F4 Clear filters to review all included changes.";
                } else if self.changes.iter().any(|c| c.included) {
                    self.send(Request::Script, "Generating target SQL…");
                } else {
                    self.message = "No included changes.";
                }
            }
            C::Save if self.stage == Script => {
                self.text.clear();
                self.stage = Save;
            }
            C::Accept if self.stage == Save => {
                let path = self.text.clone();
                let script = self.script.clone().unwrap();
                let stop = self.stop.clone();
                self.progress = "Saving private SQL file…";
                self.job = Some(start(move || {
                    compare::save(path.as_ref(), &script, &stop)?;
                    Ok(Loaded::Saved)
                }));
            }
            _ => {}
        }
        false
    }

    fn choose(&mut self, target: bool) {
        self.picking_target = target;
        self.stage = Stage::Profiles;
        self.text.clear();
        self.filter();
        let initial = if target {
            self.target.as_ref().unwrap_or(&self.source)
        } else {
            &self.source
        };
        self.selected = self
            .profiles
            .iter()
            .position(|p| p.id == initial.id)
            .unwrap_or(0);
    }
    fn send(&mut self, req: Request, progress: &'static str) {
        if let Err(e) = self.session.as_ref().unwrap().request(req) {
            self.reset();
            self.message = e.message();
        } else {
            self.progress = progress;
        }
    }
    pub fn tick(&mut self) {
        if let Some(r) = poll(&mut self.job) {
            self.progress = "";
            match r {
                Ok(Loaded::Names(names)) => {
                    self.names = names;
                    self.stage = Stage::Databases;
                    self.text.clear();
                    self.filter();
                }
                Ok(Loaded::Preview(doc, sql)) => {
                    self.preview = doc;
                    self.scroll = 0;
                    self.stage = if sql.is_some() {
                        Stage::Script
                    } else {
                        Stage::Detail
                    };
                    self.script = sql;
                }
                Ok(Loaded::Saved) => {
                    self.stage = Stage::Script;
                    self.message = "SQL saved. No changes applied.";
                }
                Err(e) => self.message = e.message(),
            }
        }
        let Some(result) = self.session.as_ref().and_then(Session::poll) else {
            return;
        };
        self.progress = "";
        match result {
            Err(e) => {
                self.reset();
                self.message = e.message();
            }
            Ok(Event::Phase { phase }) => {
                self.progress = match phase.as_str() {
                    "source" => "Checking source access…",
                    "target" => "Checking target access…",
                    _ => "Comparing schemas…",
                }
            }
            Ok(Event::Report { changes }) => {
                self.changes = changes;
                self.selected = 0;
                self.clear_filters();
                self.stage = Stage::Changes;
            }
            Ok(Event::Selection { states, ok }) if states.len() == self.changes.len() => {
                let mut count = 0;
                for (c, state) in self.changes.iter_mut().zip(states) {
                    count += usize::from(c.included != state);
                    c.included = state;
                }
                self.refresh_changes();
                self.message = if !ok {
                    "DacFx cannot change this selection."
                } else if count > 1 {
                    "Related selections updated. Review included changes."
                } else {
                    ""
                };
            }
            Ok(Event::Detail { source, target }) => {
                self.progress = "Preparing definitions…";
                self.job = Some(start(move || {
                    Ok(Loaded::Preview(
                        Document::plain(
                            &format!("SOURCE\n{source}\n\nTARGET\n{target}"),
                            REVIEW_WIDTH,
                            Format::Sql,
                        ),
                        None,
                    ))
                }));
            }
            Ok(Event::Script {
                script,
                destructive,
            }) => {
                self.destructive =
                    destructive || self.changes.iter().any(|c| c.included && c.risk());
                self.progress = "Preparing script preview…";
                self.job = Some(start(move || {
                    Ok(Loaded::Preview(
                        Document::plain(&script, REVIEW_WIDTH, Format::Sql),
                        Some(Arc::new(script)),
                    ))
                }));
            }
            Ok(Event::Error { .. }) => {
                self.message = "Cannot generate one target script. Review dependencies."
            }
            _ => {
                self.reset();
                self.message = "Unexpected schema response.";
            }
        }
    }
}
