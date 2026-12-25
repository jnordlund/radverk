//! Read-only comparison of two completed results, possibly from different targets.
mod data;
use crate::{
    app::{
        Action::{self, *},
        App, Dialog, Pane, Tab as ResultTab,
    },
    document::Document,
    grid::Grid,
    workspace::{Job, poll, start},
};
use crossterm::event::{KeyCode::*, KeyEvent};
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
}

impl ResultTab {
    pub fn comparable(&self) -> bool {
        self.query.mode == Mode::Run
            && !self.query.lost
            && self.cell.read_error.is_none()
            && self.job.is_none()
            && self.read.is_none()
            && self.cell.pending.is_none()
            && self.query.run.is_none()
            && matches!(
                self.status,
                "Done" | "Partial" | "Table preview" | "Simulated"
            )
    }
}

pub struct Source {
    tab: usize,
    set: usize,
    pub label: String,
    pub scope: String,
}

impl Source {
    fn new(app: &App, tab: usize, set: usize) -> Self {
        let t = &app.tabs[tab];
        let target = if let Some(source) = app.sources.get(t.target) {
            let p = &source.profile;
            let db = t.query.database.as_ref().unwrap_or(&p.database);
            format!("{} · {} / {db}", p.environment, p.name)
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
            label,
            scope: String::new(),
        };
        let g = source.grid(&app.tabs);
        let mut scope = format!(
            "{}/{} rows · {}/{} columns",
            g.visible.len(),
            g.rows.len(),
            g.order().len(),
            g.cols.len()
        );
        if t.preview {
            scope.push_str(" · Page only");
        }
        if g.partial || t.status == "Partial" {
            scope.push_str(" · Partial");
        }
        if !g.filter.is_empty() || !t.cell.page.filters.is_empty() {
            scope.push_str(" · Filtered");
        }
        if t.query.transaction {
            scope.push_str(" · Open TX");
        }
        source.scope = scope;
        source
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
}

pub struct Panel {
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
        if !t.comparable() || !t.can_arrange() {
            return Err("Select a finished result grid first.");
        }
        let a = Source::new(app, app.current, t.query.current);
        let mut targets = vec![];
        for (tab, other) in app.tabs.iter().enumerate().filter(|(_, t)| t.comparable()) {
            for set in 0..other.query.sets.len().max(1) {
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
    pub fn tick(&mut self) {
        match poll(&mut self.job) {
            Some(Ok(Output::Ambiguous(right, row, msg))) => {
                self.duplicate = Some((right, row));
                self.message = msg;
            }
            Some(Ok(Output::Compared(report))) => {
                self.report = Some(report);
                self.row = 0;
            }
            Some(Ok(Output::Detail(doc))) => {
                self.detail = Some(doc);
                self.top = 0;
            }
            Some(Err(e)) => self.message = e.message(),
            None => {}
        }
    }

    pub fn key(&self, k: KeyEvent) -> Option<Action> {
        use Command::*;
        let command = match k.code {
            Esc => Back,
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

    fn toggle(&mut self) {
        let id = self.columns[self.column].0;
        if !self.keys.remove(&id) {
            self.keys.insert(id);
        }
    }

    fn advance(&mut self, tabs: &[ResultTab]) {
        if self.choosing {
            self.choosing = false;
        } else if self.detail.is_some() {
            self.detail = None;
        } else if let Some(report) = &self.report {
            if self.row < report.len() {
                let report = report.clone();
                let row = self.row;
                self.job = Some(start(move || Ok(Output::Detail(report.details(row)))));
            }
        } else {
            match Pair::new(
                self.a.grid(tabs),
                self.targets[self.target].grid(tabs),
                &self.keys,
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
        if action == Dismiss {
            return true;
        }
        if self.busy() {
            return action == CompareCommand(Back);
        }
        self.message = "";
        self.duplicate = None;
        match action {
            CompareCommand(Back) => {
                if self.detail.take().is_none() && self.report.take().is_none() {
                    if self.choosing {
                        return true;
                    }
                    self.choosing = true;
                }
            }
            Confirm => self.advance(tabs),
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
            self.focus(Pane::Results);
            return;
        }
        if let Some(Dialog::Compare(p)) = &mut self.dialog
            && p.action(action, &self.tabs)
        {
            self.dialog = None;
        }
    }
}
