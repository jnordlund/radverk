//! Read-only comparison of two completed results, possibly from different targets.
mod data;
use crate::{
    app::{
        Action::{self, *},
        App, Dialog, Pane, Status, Tab as ResultTab,
    },
    document::Document,
    grid::Grid,
    workspace::{Job, poll, start},
};
use crossterm::event::{KeyCode::*, KeyEvent, KeyModifiers};
use data::{Pair, Report};
use radverk::db::execution::Mode;
use std::{collections::HashSet, sync::Arc};

pub const PAGE: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Original(bool),
    Select(usize),
    Step(isize),
    Toggle,
    Back,
    Option(u8),
    Search,
    ClearSearch,
}

impl ResultTab {
    // Live queries register each schema, even when SELECT returns zero rows.
    // Previews and demo runs instead keep a single grid outside query.sets.
    fn comparison_count(&self, live: bool) -> usize {
        if live && !self.preview {
            self.query.sets.len()
        } else {
            1
        }
    }

    pub fn comparable(&self, live: bool) -> bool {
        self.comparison_count(live) > 0
            && !self.grid.cols.is_empty()
            && self.query.mode == Mode::Run
            && !self.query.lost
            && self.cell.read_error.is_none()
            && self.job.is_none()
            && self.read.is_none()
            && self.cell.pending.is_none()
            && self.query.run.is_none()
            && matches!(
                self.status,
                Status::Done | Status::Partial | Status::TablePreview | Status::Simulated
            )
    }
}

pub struct Source {
    tab: usize,
    set: usize,
    filtering: bool,
    pub label: String,
    pub scope: String,
    pub partial: bool,
}

impl Source {
    fn new(app: &App, tab: usize, set: usize) -> Self {
        let t = &app.tabs[tab];
        let target = if app.live() {
            t.query.result_label(set)
        } else {
            format!("{} / Demo", app.environment(t.target))
        };
        let result = if t.preview {
            format!("Page {}", t.cell.page.number())
        } else {
            format!("Result {}", set + 1)
        };
        let label = format!(
            "Tab {} · {result} · {target} · {}",
            tab + 1,
            app.tab_label(tab)
        );
        let mut source = Self {
            tab,
            set,
            filtering: false,
            label,
            scope: String::new(),
            partial: false,
        };
        source.update_scope(&app.tabs);
        source
    }

    fn update_scope(&mut self, tabs: &[ResultTab]) {
        let t = &tabs[self.tab];
        let g = self.grid(tabs);
        self.filtering = g.pending_filter().is_some();
        if self.filtering {
            self.scope = "Filtering… Wait for the local filter, then try again.".into();
            return;
        }
        let mut scope = format!(
            "{}/{} rows · {}/{} columns",
            g.visible.len(),
            g.rows.len(),
            g.order().len(),
            g.cols.len()
        );
        let partial = g.partial || t.status == Status::Partial;
        if g.partial {
            scope.push_str(" · Partial");
        } else if partial {
            scope.push_str(" · Partial batch");
        }
        if t.preview {
            scope.push_str(&format!(" · Page only (#{})", t.cell.page.number()));
        }
        if !g.filter.is_empty() || !t.cell.page.filters.is_empty() {
            scope.push_str(" · Filtered");
        }
        if t.query.transaction {
            scope.push_str(" · Open TX");
        }
        self.partial = partial;
        self.scope = scope;
    }

    fn grid<'a>(&self, tabs: &'a [ResultTab]) -> &'a Grid {
        let t = &tabs[self.tab];
        if self.set == t.query.current {
            &t.grid
        } else {
            &t.query.sets[self.set]
        }
    }
}

enum Output {
    Compared(Arc<Report>),
    Ambiguous(bool, Arc<crate::grid::Row>, &'static str),
    Detail(Document),
    Exported,
}

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Preset {
    schema: [u8; 32],
    keys: HashSet<usize>,
    mapping: Vec<Option<usize>>,
    rules: data::Rules,
}

pub struct Panel {
    pub mapping: Vec<Option<usize>>,
    pub right: Vec<(usize, String)>,
    pub rules: data::Rules,
    pub status: u8,
    pub search: String,
    pub editing: Option<String>,
    pub exporting: bool,

    pub duplicate: Option<(bool, Arc<crate::grid::Row>)>,
    pub a: Source,
    pub targets: Vec<Source>,
    pub target: usize,
    pub columns: Vec<(usize, String, String)>,
    pub keys: HashSet<usize>,
    pub choosing: bool,
    pub column: usize,
    pub report: Option<Arc<Report>>,
    pub row: usize,
    pub detail: Option<Document>,
    pub top: usize,
    pub message: &'static str,
    job: Option<Job<Output>>,
}

impl Panel {
    fn open(app: &App) -> Result<Self, &'static str> {
        let t = app.tab();
        if !t.comparable(app.live()) || !t.can_arrange() {
            return Err("Select a finished result grid first.");
        }
        let a = Source::new(app, app.current, t.query.current);
        if a.filtering {
            return Err("Wait for the local filter or cancel it");
        }
        let mut targets = vec![];
        for (tab, other) in app
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, t)| t.comparable(app.live()))
        {
            for set in 0..other.comparison_count(app.live()) {
                if (tab, set) != (a.tab, a.set) {
                    targets.push(Source::new(app, tab, set));
                }
            }
        }
        if targets.is_empty() {
            return Err("Open a second result or table preview to compare.");
        }
        let cols = t.grid.order();
        let mut keys = HashSet::new();
        if let Some(Ok(table)) = &t.cell.table {
            keys.extend(table.key_columns());
            if !keys.iter().all(|k| cols.contains(k)) {
                keys.clear();
            }
        }
        if keys.is_empty() {
            keys.insert(cols[0]);
        }
        let columns = cols
            .into_iter()
            .map(|i| {
                let c = &t.grid.cols[i];
                (i, c.name.clone(), c.kind.clone())
            })
            .collect();
        Ok(Self {
            a,
            mapping: vec![],
            right: vec![],
            rules: data::Rules::default(),
            status: 0,
            search: String::new(),
            editing: None,
            exporting: false,
            duplicate: None,
            targets,
            target: 0,
            columns,
            keys,
            choosing: true,
            column: 0,
            report: None,
            row: 0,
            detail: None,
            top: 0,
            message: "",
            job: None,
        })
    }

    pub fn busy(&self) -> bool {
        self.job.is_some()
    }
    pub fn filtering(&self) -> bool {
        self.targets.iter().any(|source| source.filtering)
    }
    fn tick(&mut self, tabs: &mut [ResultTab]) {
        // Keep B's position in the picker. Only the current set of each tab
        // gets polled by the normal tab tick, so also poll parked result sets.
        for source in self.targets.iter_mut().filter(|s| s.filtering) {
            let tab = &mut tabs[source.tab];
            if source.set != tab.query.current {
                tab.query.sets[source.set].poll_filter();
            }
            if source.grid(tabs).pending_filter().is_none() {
                source.update_scope(tabs);
            }
        }
        let done = poll(&mut self.job);
        if done.is_some() {
            self.exporting = false
        }
        match done {
            Some(Ok(Output::Ambiguous(right, row, msg))) => {
                self.duplicate = Some((right, row));
                self.message = msg;
            }
            Some(Ok(Output::Compared(report))) => {
                self.report = Some(report);
                self.row = 0;
            }
            Some(Ok(Output::Exported)) => self.message = "Comparison exported",
            Some(Ok(Output::Detail(doc))) => {
                self.detail = Some(doc);
                self.top = 0;
            }
            Some(Err(e)) => self.message = e.message(),
            None => {}
        }
    }

    pub fn key(&mut self, k: KeyEvent) -> Option<Action> {
        use Command::*;
        if k.code == Char('u') && k.modifiers == KeyModifiers::CONTROL {
            if let Some(input) = &mut self.editing {
                input.clear();
                return None;
            }
            return (self.report.is_some() && self.detail.is_none() && !self.search.is_empty())
                .then_some(CompareCommand(ClearSearch));
        }
        if let Some(s) = &mut self.editing {
            match k.code {
                Esc => {
                    self.editing = None;
                    self.exporting = false
                }
                Enter => return Some(CompareCommand(Search)),
                Backspace => {
                    s.pop();
                }
                Char(c) if !c.is_control() && s.len() < 4096 => s.push(c),
                Char(_) => {
                    self.editing = None;
                    self.exporting = false;
                    self.message = "Input rejected."
                }
                _ => {}
            }
            return None;
        }
        let command = match k.code {
            Esc => Back,
            F(n @ 2..=9) => Option(n),
            Char('/') => Search,
            Char('x') => Option(6),
            Enter => return Some(Confirm),
            Up | BackTab => Step(-1),
            Down | Tab => Step(1),
            PageUp => Step(-(PAGE as isize)),
            PageDown => Step(PAGE as isize),
            Home => Step(isize::MIN),
            End => Step(isize::MAX),
            Char('a') if k.modifiers.is_empty() => Original(false),
            Char('b') if k.modifiers.is_empty() => Original(true),
            Char(' ') if k.modifiers.is_empty() => Toggle,
            Char('q') if k.modifiers.is_empty() => return Some(Dismiss),
            _ => return None,
        };
        Some(CompareCommand(command))
    }

    fn prepare(&mut self, tabs: &[ResultTab]) {
        let b = self.targets[self.target].grid(tabs);
        self.right = b
            .order()
            .into_iter()
            .map(|j| (j, b.cols[j].name.clone()))
            .collect();
        let by_name: std::collections::HashMap<_, _> =
            self.right.iter().map(|(i, name)| (name, *i)).collect();
        self.mapping = self
            .columns
            .iter()
            .map(|(_, n, _)| by_name.get(n).copied())
            .collect();
    }
    fn schema(&self, tabs: &[ResultTab]) -> [u8; 32] {
        use sha2::{Digest, Sha256};
        let mut h = Sha256::new();
        for g in [self.a.grid(tabs), self.targets[self.target].grid(tabs)] {
            let ids = g.order();
            h.update((ids.len() as u64).to_le_bytes());
            for i in ids {
                h.update((i as u64).to_le_bytes());
                for s in [&g.cols[i].name, &g.cols[i].kind] {
                    h.update((s.len() as u64).to_le_bytes());
                    h.update(s.as_bytes())
                }
            }
        }
        h.finalize().into()
    }
    pub fn status_filter(&self) -> &'static str {
        ["Differences", "Changed", "Only A", "Only B", "Same"][self.status as usize]
    }

    fn refilter(&mut self) {
        if let Some(mut report) = self.report.take() {
            let (mode, term) = (self.status, self.search.clone());
            self.job = Some(start(move || {
                let Some(r) = Arc::get_mut(&mut report) else {
                    return Err("Reopen the comparison.".into());
                };
                r.filter(mode, &term);
                Ok(Output::Compared(report))
            }));
        }
    }
    fn toggle(&mut self) {
        let id = self.columns[self.column].0;
        if !self.keys.remove(&id) {
            self.keys.insert(id);
        }
    }

    fn advance(&mut self, tabs: &[ResultTab]) {
        if self.choosing {
            self.prepare(tabs);
            self.choosing = false;
        } else if self.detail.is_some() {
            self.detail = None;
        } else if let Some(report) = &self.report {
            if self.row < report.len() {
                let report = report.clone();
                let row = self.row;
                self.job = Some(start(move || {
                    let doc = report.details(row);
                    drop(report);
                    Ok(Output::Detail(doc))
                }));
            }
        } else {
            match Pair::new(
                self.a.grid(tabs),
                self.targets[self.target].grid(tabs),
                &self.keys,
                &self.mapping,
                self.rules,
            ) {
                Ok(pair) => {
                    self.job = Some(start(move || {
                        let mut duplicate = None;
                        match pair.compare(&mut duplicate) {
                            Ok(r) => Ok(Output::Compared(Arc::new(r))),
                            Err(e) if duplicate.is_some() => {
                                let (right, row) = duplicate.unwrap();
                                Ok(Output::Ambiguous(right, row, e))
                            }
                            Err(e) => Err(e.into()),
                        }
                    }))
                }
                Err(e) => self.message = e,
            }
        }
    }

    fn action(&mut self, action: Action, tabs: &[ResultTab]) -> bool {
        use Command::*;
        if self.busy() && self.exporting {
            return false;
        }
        if action == Dismiss {
            return true;
        }
        if self.busy() {
            return action == CompareCommand(Back);
        }
        self.message = "";
        self.duplicate = None;
        if self.choosing
            && self.targets[self.target].filtering
            && matches!(action, Confirm | CompareCommand(Option(2)))
        {
            return false;
        }
        if matches!(action, Confirm | CompareCommand(Search))
            && self.editing.is_some()
            && self.exporting
        {
            let path = self.editing.take().unwrap();
            let report = self.report.as_ref().unwrap().clone();
            // The scope strings contain counts and flags only. Never export tab labels,
            // connection details, filter values or the search term as metadata.
            let a = self.a.scope.clone();
            let b = self.targets[self.target].scope.clone();
            let search = if self.search.is_empty() {
                ""
            } else {
                " · Search active"
            };
            let selection = format!(
                "{}{search} · Matches {}",
                self.status_filter(),
                report.len()
            );
            self.job = Some(start(move || {
                let dest = radverk::export::Destination::check(path.into())?;
                if dest.exists() {
                    return Err("Choose a new file for the comparison.".into());
                }
                let view = report.export_view(&a, &b, &selection)?;
                drop(report);
                dest.save(view)?;
                Ok(Output::Exported)
            }));
            return false;
        }
        match action {
            CompareCommand(Back) => {
                if self.detail.take().is_none() && self.report.take().is_none() {
                    if self.choosing {
                        return true;
                    }
                    self.choosing = true;
                }
            }
            CompareCommand(Option(2)) if self.choosing => {
                std::mem::swap(&mut self.a, &mut self.targets[self.target]);
                let g = self.a.grid(tabs);
                self.columns = g
                    .order()
                    .into_iter()
                    .map(|i| (i, g.cols[i].name.clone(), g.cols[i].kind.clone()))
                    .collect();
                self.column = 0;
                self.keys.clear();
                self.keys.insert(self.columns[0].0);
            }
            CompareCommand(Option(n)) if !self.choosing && self.report.is_none() => match n {
                2 if !self.right.is_empty() => {
                    let current = &mut self.mapping[self.column];
                    *current = Some(
                        self.right[current
                            .and_then(|id| self.right.iter().position(|(j, _)| *j == id))
                            .map_or(0, |i| (i + 1) % self.right.len())]
                        .0,
                    );
                }
                3 => self.rules.case ^= true,
                4 => self.rules.trim ^= true,
                5 => self.rules.rounding ^= true,
                _ => {}
            },
            CompareCommand(Option(2)) if self.report.is_some() && self.detail.is_none() => {
                self.status = (self.status + 1) % 5;
                self.refilter();
            }
            CompareCommand(Option(6)) if self.report.is_some() && self.detail.is_none() => {
                self.editing = Some(String::new());
                self.exporting = true;
            }
            CompareCommand(Search) if self.report.is_some() && self.detail.is_none() => {
                if let Some(term) = self.editing.take() {
                    self.search = term;
                    self.refilter()
                } else {
                    self.exporting = false;
                    self.editing = Some(self.search.clone())
                }
            }
            CompareCommand(ClearSearch) if self.report.is_some() && self.detail.is_none() => {
                self.search.clear();
                self.refilter();
            }
            Confirm if self.editing.is_some() => {
                self.search = self.editing.take().unwrap();
                self.refilter()
            }
            Confirm => {
                if self.report.is_none() {
                    self.status = 0;
                    self.search.clear()
                }
                self.advance(tabs)
            }
            CompareCommand(Step(d)) => {
                let (index, max) = if let Some(doc) = &self.detail {
                    (&mut self.top, doc.lines.saturating_sub(PAGE))
                } else if let Some(report) = &self.report {
                    (&mut self.row, report.len().saturating_sub(1))
                } else if self.choosing {
                    (&mut self.target, self.targets.len() - 1)
                } else {
                    (&mut self.column, self.columns.len() - 1)
                };
                *index = index.saturating_add_signed(d).min(max);
            }
            CompareCommand(Select(i)) if self.detail.is_none() => {
                if let Some(report) = &self.report {
                    if i < report.len() {
                        self.row = i;
                        self.advance(tabs);
                    }
                } else if self.choosing {
                    if i < self.targets.len() {
                        self.target = i;
                    }
                } else if i < self.columns.len() {
                    self.column = i;
                    self.toggle();
                }
            }
            CompareCommand(Toggle) if !self.choosing && self.report.is_none() => self.toggle(),
            _ => {}
        }
        false
    }
}

impl App {
    pub fn poll_comparison(&mut self) {
        if let Some(Dialog::Compare(panel)) = &mut self.dialog {
            panel.tick(&mut self.tabs);
        }
    }

    pub fn open_comparison(&mut self) {
        match Panel::open(self) {
            Ok(panel) => {
                self.focus(Pane::Results);
                self.dialog = Some(Dialog::Compare(Box::new(panel)));
            }
            Err(e) => self.notice = e.into(),
        }
    }
    pub fn compare_action(&mut self, action: Action) {
        if let Some(Dialog::Compare(p)) = &mut self.dialog {
            if p.editing.is_some()
                && !matches!(
                    action,
                    Confirm | Dismiss | CompareCommand(Command::Search | Command::Back)
                )
            {
                return;
            }
            if p.editing.is_some() && action == CompareCommand(Command::Back) {
                p.editing = None;
                p.exporting = false;
                return;
            }
            if let CompareCommand(Command::Option(n @ (8 | 9))) = action
                && !p.busy()
                && !p.choosing
                && p.report.is_none()
            {
                let schema = p.schema(&self.tabs);
                if n == 8 {
                    if let Err(e) = Pair::new(
                        p.a.grid(&self.tabs),
                        p.targets[p.target].grid(&self.tabs),
                        &p.keys,
                        &p.mapping,
                        p.rules,
                    ) {
                        p.message = e;
                        return;
                    }
                    self.comparison.save(Some(Preset {
                        schema,
                        keys: p.keys.clone(),
                        mapping: p.mapping.clone(),
                        rules: p.rules,
                    }));
                    p.message = "";
                } else if let Some(preset) = &self.comparison.data
                    && preset.schema == schema
                    && preset.mapping.len() == p.columns.len()
                    && !preset.keys.is_empty()
                    && preset
                        .keys
                        .iter()
                        .all(|i| p.columns.iter().any(|c| c.0 == *i))
                {
                    p.mapping.clone_from(&preset.mapping);
                    p.keys.clone_from(&preset.keys);
                    p.rules = preset.rules;
                    p.message = "Loaded saved comparison";
                } else {
                    p.message = "No preset for these visible columns."
                }
                return;
            }
        }
        if let Some(Dialog::Compare(p)) = &mut self.dialog
            && let CompareCommand(Command::Original(right)) = action
        {
            if p.busy() {
                return;
            }
            let row = p
                .report
                .as_ref()
                .and_then(|r| r.source(p.row, right))
                .or_else(|| {
                    p.duplicate
                        .as_ref()
                        .filter(|(side, _)| *side == right)
                        .map(|(_, r)| r.clone())
                });
            let Some(row) = row else { return };
            let source = if right { &p.targets[p.target] } else { &p.a };
            let g = source.grid(&self.tabs);
            let Some(pos) = g
                .visible
                .iter()
                .position(|&id| Arc::ptr_eq(&g.rows[id], &row))
            else {
                p.message = "Source row no longer available.";
                return;
            };
            let (index, set, col) = (source.tab, source.set, g.col);
            let tab = &mut self.tabs[index];
            tab.change_result(set as isize - tab.query.current as isize);
            tab.grid.select(pos, col, false);
            self.current = index;
            self.tab_cursor = index;
            self.dialog = None;
            self.act(Results);
            return;
        }
        if let Some(Dialog::Compare(p)) = &mut self.dialog
            && p.action(action, &self.tabs)
        {
            self.dialog = None;
        }
    }
}
