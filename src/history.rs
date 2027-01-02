//! Submissions belong to the tab and database at the time of submission.
//! The selected connection and the final database after USE may both differ.
mod store;
use crate::{
    app::{
        Action::{self, *},
        App, Dialog, Pane, Tab,
    },
    workspace::{Job, poll, start},
};
use chrono::{DateTime, Local, Utc};
use crossterm::event::{KeyCode::*, KeyEvent, KeyEventKind, KeyModifiers as Mods};
use radverk::storage::Environment;
use serde::{Deserialize, Serialize};
use std::{collections::VecDeque, sync::Arc};
pub use store::Store;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    PickHistory(usize),
    ClearHistory,
    ToggleGrouping,
    CompareRuns,
    CompareEditor,
    SaveRun,
    FilterOutcome,
    FilterProfile,
    FilterDatabase,
}

impl From<Command> for Action {
    fn from(command: Command) -> Self {
        Self::HistoryCommand(command)
    }
}

const LIMIT: usize = 8 * 1024 * 1024;
const COUNT: usize = 100;
pub const PAGE: usize = 6;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub sql: String,
    profile: Option<String>,
    // The local history file stores only a profile ID. Do not silently
    // attribute restored SQL to a replacement with a reused ID.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[serde(skip)]
    pub(crate) fingerprint: Option<String>,
    pub environment: Environment,
    database: Option<String>,
    started_ms: i64,
    pub elapsed_ms: Option<u64>,
    pub outcome: String,
    #[serde(skip)]
    target: usize,
    #[serde(skip)]
    running: Option<Uuid>,
    #[serde(skip)]
    restored: bool,
    #[serde(skip)]
    agent_edited: bool,
}

impl Entry {
    pub(crate) fn matches_tab(&self, app: &App) -> bool {
        let tab = app.tab();
        if self.target != tab.target || self.environment != app.environment(tab.target) {
            return false;
        }
        match app.sources.get(tab.target) {
            Some(source) => {
                !source.retired
                    && self.profile.as_ref() == Some(&source.profile.id)
                    && self.database.as_ref()
                        == Some(
                            tab.query
                                .database
                                .as_ref()
                                .unwrap_or(&source.profile.database),
                        )
            }
            None => self.profile.is_none() && self.database.is_none(),
        }
    }

    pub fn origin(&self) -> &'static str {
        if self.restored {
            "Earlier session"
        } else if self.agent_edited {
            "You · agent edit"
        } else {
            "You"
        }
    }

    pub fn started(&self) -> String {
        DateTime::<Utc>::from_timestamp_millis(self.started_ms)
            .map(|at| {
                at.with_timezone(&Local)
                    .format("%Y-%m-%d %H:%M:%S")
                    .to_string()
            })
            .unwrap_or_default()
    }

    pub fn label(&self, app: &App) -> String {
        if let Some(source) = app.sources.get(self.target) {
            let p = &source.profile;
            format!(
                "{} · {} / {}",
                self.environment,
                p.name,
                self.database.as_ref().unwrap_or(&p.database)
            )
        } else {
            format!("{} / Demo", self.environment)
        }
    }
}

pub fn finish(entries: &mut VecDeque<Entry>, tab: &Tab) {
    if let Some(entry) = entries.iter_mut().find(|e| e.running == Some(tab.id)) {
        entry.elapsed_ms = Some(tab.ms as u64);
        entry.outcome = tab.status.label().into();
        entry.running = None;
    }
}

impl App {
    pub fn remember(&mut self) {
        let tab = self.tab();
        if tab.last_sql.len() > LIMIT {
            self.notice = "SQL over 8 MiB omitted from history".into();
            return;
        }
        let p = self.sources.get(tab.target).map(|s| &s.profile);
        let running = tab.query.run.is_some() || tab.job.is_some();
        let entry = Entry {
            sql: tab.last_sql.clone(),
            profile: p.map(|p| p.id.clone()),
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            fingerprint: p.and_then(|p| radverk::agent::policy::target(p).ok()),
            environment: self.environment(tab.target),
            target: tab.target,
            database: tab
                .query
                .database
                .clone()
                .or_else(|| p.map(|p| p.database.clone())),
            started_ms: Utc::now().timestamp_millis(),
            elapsed_ms: (!running).then_some(tab.ms as u64),
            outcome: if running {
                "Running"
            } else {
                tab.status.label()
            }
            .into(),
            running: running.then_some(tab.id),
            restored: false,
            agent_edited: tab.agent_revision == Some(tab.editor.revision),
        };
        if let Some(store) = &mut self.history_store
            && store.includes(&entry)
        {
            store.changed = true;
        }
        self.history.push_front(entry);
        let mut size: usize = self.history.iter().map(|e| e.sql.len()).sum();
        while self.history.len() > COUNT || size > LIMIT {
            size -= self.history.pop_back().unwrap().sql.len();
        }
    }

    fn recall(&mut self, index: usize) {
        let Some(entry) = self.history.get(index) else {
            return;
        };
        let mut tab = self.blank(entry.target, "history", &entry.sql);
        tab.query.database = entry.database.clone();
        if let Some(source) = self.sources.get(entry.target) {
            tab.sync_catalog(source);
        }
        self.tabs.push(tab);
        self.current = self.tabs.len() - 1;
        self.tab_cursor = self.current;
        self.focus(Pane::Editor);
        self.notice = "Opened in a new tab · Not executed".into();
    }

    pub fn history_action(&mut self, action: Action) {
        let Some(Dialog::History(panel)) = &mut self.dialog else {
            return;
        };
        match action {
            Dismiss if panel.comparison.is_some() => {
                panel.comparison = None;
                panel.base = None;
            }
            _ if panel.comparison.is_some() => {}
            Dismiss if panel.clearing => panel.clearing = false,
            Dismiss => self.dialog = None,
            Confirm if panel.clearing => {
                self.history.clear();
                if let Some(store) = &mut self.history_store {
                    store.cleared = true;
                    store.changed = true;
                }
                self.dialog = None;
                self.notice = "Query history cleared".into();
            }
            _ if panel.clearing => {}
            Clear => {
                panel.query.clear();
                panel.filter();
            }
            HistoryCommand(Command::CompareEditor) => {
                if let Some(hit) = panel.matches.get(panel.selected) {
                    panel.base = Some(hit.index);
                    panel.comparison = Some((
                        Comparison::Editor(self.tabs[self.current].editor.file_text()),
                        0,
                    ));
                }
            }
            HistoryCommand(Command::SaveRun) => {
                if let Some(hit) = panel.matches.get(panel.selected) {
                    let sql = self.history[hit.index].sql.clone();
                    self.open_library(false);
                    if let Some(Dialog::Library(p)) = &mut self.dialog {
                        p.history_sql = Some(sql);
                        p.name = Some(String::new());
                    }
                }
            }
            HistoryCommand(Command::FilterOutcome) => {
                panel.outcome = panel.outcome.next();
                panel.apply_filters();
            }
            HistoryCommand(cmd @ (Command::FilterProfile | Command::FilterDatabase)) => {
                let filter = if cmd == Command::FilterProfile {
                    &mut panel.profile
                } else {
                    &mut panel.database
                };
                *filter = if filter.is_some() {
                    None
                } else {
                    panel.matches.get(panel.selected).map(|h| h.index)
                };
                panel.apply_filters();
            }
            HistoryCommand(Command::CompareRuns) => {
                if let Some(hit) = panel.matches.get(panel.selected) {
                    if panel.base.is_some() {
                        panel.comparison = Some((Comparison::Run(hit.index), 0));
                    } else {
                        panel.base = Some(hit.index);
                    }
                }
            }
            HistoryCommand(Command::ToggleGrouping) => {
                panel.grouped ^= true;
                panel.apply_filters()
            }
            HistoryCommand(Command::ClearHistory) if !self.history.is_empty() => {
                panel.clearing = true
            }
            HistoryCommand(Command::PickHistory(i))
                if panel.matches.iter().any(|hit| hit.index == i) =>
            {
                self.dialog = None;
                self.recall(i);
            }
            _ => {}
        }
    }
}

pub enum Comparison {
    Run(usize),
    Editor(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    All,
    Success,
    Failed,
    Other,
}

impl Outcome {
    fn of(entry: &Entry) -> Self {
        match entry.outcome.as_str() {
            "Done" | "Simulated" | "Profiled" | "Estimated plan" => Self::Success,
            "Failed" | "Timed out" | "Disconnected" => Self::Failed,
            _ => Self::Other,
        }
    }

    fn next(self) -> Self {
        match self {
            Self::All => Self::Success,
            Self::Success => Self::Failed,
            Self::Failed => Self::Other,
            Self::Other => Self::All,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Success => "Success",
            Self::Failed => "Failed",
            Self::Other => "Other",
        }
    }
}

#[derive(Clone, Copy)]
pub struct Hit {
    pub index: usize,
    pub start: usize,
}

impl Hit {
    fn first(index: usize) -> Self {
        Self { index, start: 0 }
    }
}

struct SearchText {
    target: usize,
    database: Option<String>,
    metadata: String,
    sql: String,
}

impl SearchText {
    fn find(&self, index: usize, words: &[&str]) -> Option<Hit> {
        let lower = self.sql.to_lowercase();
        let mut hit = Hit::first(index);
        let mut longest = 0;
        for &word in words {
            if self.metadata.contains(word) {
                continue;
            }
            let pos = lower.find(word)?;
            if word.len() > longest {
                longest = word.len();
                hit.start = pos;
            }
        }
        // Case conversion can change UTF-8 byte offsets. Locate the match in
        // the original SQL and include a few preceding characters for context.
        if hit.start > 0 {
            let at = if self.sql.is_ascii() {
                hit.start
            } else {
                let mut offset = 0;
                self.sql
                    .char_indices()
                    .find_map(|(i, c)| {
                        offset += c.to_lowercase().map(char::len_utf8).sum::<usize>();
                        (offset > hit.start).then_some(i)
                    })
                    .unwrap_or(0)
            };
            hit.start = self.sql[..at]
                .char_indices()
                .rev()
                .nth(13)
                .map_or(0, |(i, _)| i);
        }
        Some(hit)
    }
}

pub struct Panel {
    pub grouped: bool,
    pub base: Option<usize>,
    pub comparison: Option<(Comparison, u16)>,
    pub outcome: Outcome,
    pub profile: Option<usize>,
    pub database: Option<usize>,
    outcomes: Vec<Outcome>,
    hits: Vec<Hit>,
    pub counts: Vec<usize>,
    pub query: String,
    pub selected: usize,
    pub matches: Vec<Hit>,
    pub clearing: bool,
    corpus: Arc<Vec<SearchText>>,
    large: bool,
    search: Option<Job<(String, Vec<Hit>)>>,
    pub error: Option<&'static str>,
}

impl Panel {
    pub fn new(app: &App) -> Self {
        let corpus: Vec<_> = app
            .history
            .iter()
            .map(|e| SearchText {
                target: e.target,
                database: e.database.clone(),
                metadata: format!("{} {}", e.started(), e.label(app)).to_lowercase(),
                sql: e.sql.clone(),
            })
            .collect();
        // Preserve the actual records, timestamps and target IDs for recall and persistence.
        let mut counts = vec![0; app.history.len()];
        let mut first = 0;
        for (i, e) in app.history.iter().enumerate() {
            let prev = &app.history[first];
            if prev.target != e.target
                || prev.environment != e.environment
                || prev.profile != e.profile
                || prev.database != e.database
                || prev.sql != e.sql
            {
                first = i;
            }
            counts[first] += 1;
        }
        let mut panel = Self {
            counts,
            grouped: true,
            base: None,
            comparison: None,
            query: String::new(),
            selected: 0,
            matches: Vec::new(),
            hits: (0..corpus.len()).map(Hit::first).collect(),
            outcome: Outcome::All,
            profile: None,
            database: None,
            outcomes: app.history.iter().map(Outcome::of).collect(),
            clearing: false,
            large: corpus.iter().map(|e| e.sql.len()).sum::<usize>() > 128 * 1024,
            corpus: Arc::new(corpus),
            search: None,
            error: None,
        };
        panel.apply_filters();
        panel
    }

    pub fn grouping(&self) -> bool {
        self.grouped && self.query.trim().is_empty() && self.outcome == Outcome::All
    }

    pub fn refresh_outcomes(&mut self, entries: &VecDeque<Entry>) {
        let mut changed = false;
        for (value, entry) in self.outcomes.iter_mut().zip(entries) {
            let new = Outcome::of(entry);
            changed |= *value != new;
            *value = new;
        }
        if changed && self.outcome != Outcome::All {
            self.apply_filters();
        }
    }

    fn apply_filters(&mut self) {
        let selected = self.matches.get(self.selected).map(|h| h.index);
        let grouped = self.grouping();
        self.matches.clear();
        self.matches.extend(self.hits.iter().copied().filter(|h| {
            let e = &self.corpus[h.index];
            (!grouped || self.counts[h.index] != 0)
                && (self.outcome == Outcome::All || self.outcomes[h.index] == self.outcome)
                && self
                    .profile
                    .is_none_or(|i| self.corpus[i].target == e.target)
                && self
                    .database
                    .is_none_or(|i| self.corpus[i].database == e.database)
        }));
        self.selected = self
            .matches
            .iter()
            .position(|h| Some(h.index) == selected)
            .unwrap_or(0);
    }

    pub fn busy(&self) -> bool {
        self.search.is_some()
    }

    // Keep at most one large search in flight. Never expose hits from an old filter.
    fn filter(&mut self) {
        self.selected = 0;
        self.matches.clear();
        self.hits.clear();
        self.error = None;
        if self.query.trim().is_empty() {
            self.hits.extend((0..self.corpus.len()).map(Hit::first));
            self.apply_filters();
            return;
        }
        if self.busy() {
            return;
        }
        let corpus = self.corpus.clone();
        let query = self.query.clone();
        let search = move || {
            let lower = query.to_lowercase();
            let words: Vec<_> = lower.split_whitespace().collect();
            let hits = corpus
                .iter()
                .enumerate()
                .filter_map(|(i, entry)| entry.find(i, &words))
                .collect();
            (query, hits)
        };
        if self.large {
            self.search = Some(start(move || Ok(search())));
        } else {
            self.hits = search().1;
            self.apply_filters();
        }
    }

    pub fn tick(&mut self) {
        match poll(&mut self.search) {
            Some(Ok((query, hits))) if query == self.query => {
                self.hits = hits;
                self.apply_filters()
            }
            Some(_) if self.query.trim().is_empty() => {}
            Some(Ok(_)) => self.filter(),
            Some(Err(reason)) => self.error = Some(reason.message()),
            None => {}
        }
    }

    pub fn paste(&mut self, text: &str) {
        if self.clearing || self.comparison.is_some() {
            return;
        }
        let remaining = 128usize.saturating_sub(self.query.chars().count());
        self.query.extend(
            text.chars()
                .take(remaining)
                .map(|c| if c.is_control() { ' ' } else { c }),
        );
        self.filter();
    }

    pub fn step(&mut self, delta: isize) {
        if let Some((_, scroll)) = &mut self.comparison {
            *scroll = scroll.saturating_add_signed(delta.clamp(-32767, 32767) as i16);
        } else if !self.clearing {
            self.selected = self
                .selected
                .saturating_add_signed(delta)
                .min(self.matches.len().saturating_sub(1));
        }
    }

    pub fn key(&mut self, k: KeyEvent) -> Option<Action> {
        if self.comparison.is_some() {
            match k.code {
                Esc => return Some(Dismiss),
                Up => self.step(-1),
                Down => self.step(1),
                PageUp => self.step(-10),
                PageDown => self.step(10),
                _ => {}
            }
            return None;
        }
        if self.clearing {
            return crate::dialog::input::approval(k);
        }
        match k.code {
            Esc => return Some(Dismiss),
            Enter if k.kind == KeyEventKind::Press => {
                return self
                    .matches
                    .get(self.selected)
                    .map(|hit| Command::PickHistory(hit.index).into());
            }
            F(n) if k.kind == KeyEventKind::Press => {
                return Some(
                    match n {
                        2 => Command::ToggleGrouping,
                        3 => Command::CompareRuns,
                        4 => Command::CompareEditor,
                        6 => Command::FilterOutcome,
                        7 => Command::FilterProfile,
                        8 => Command::FilterDatabase,
                        9 => Command::SaveRun,
                        _ => return None,
                    }
                    .into(),
                );
            }
            Char('u') if k.modifiers == Mods::CONTROL => return Some(Clear),
            Char('x') if k.modifiers == Mods::CONTROL => return Some(Command::ClearHistory.into()),
            Up => self.step(-1),
            Down => self.step(1),
            PageUp => self.step(-(PAGE as isize)),
            PageDown => self.step(PAGE as isize),
            Home => self.step(isize::MIN),
            End => self.step(isize::MAX),
            Backspace => {
                self.query.pop();
                self.filter();
            }
            Char(c) if (k.modifiers - Mods::SHIFT).is_empty() && !c.is_control() => {
                self.paste(&c.to_string())
            }
            _ => {}
        }
        None
    }
}
