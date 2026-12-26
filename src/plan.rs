//! A read-only navigator over the completed result sets in one diagnostics tab.
pub mod comparison;
use crate::{
    app::{Action, Tab},
    document::Document,
    grid::Grid,
    workspace::{Job, poll, start},
};
use comparison::Comparison;
use crossterm::event::KeyCode;
use radverk::db::{
    execution::Mode,
    plan::{self, Capture, Statement},
};
use std::collections::HashSet;

impl Tab {
    fn result_grid(&self, index: usize) -> &Grid {
        if index == self.query.current {
            &self.grid
        } else {
            &self.query.sets[index]
        }
    }

    fn plans(&self) -> impl Iterator<Item = (usize, &Grid)> {
        (0..self.query.sets.len())
            .map(|i| (i, self.result_grid(i)))
            .filter(|(_, g)| !g.rows.is_empty() && plan::is_plan(&g.cols))
    }

    fn captures(&self) -> Vec<Capture> {
        self.plans()
            .map(|(result, g)| Capture {
                result,
                partial: g.partial,
                names: g.cols.iter().map(|c| c.name.clone()).collect(),
                rows: g.rows.clone(),
            })
            .collect()
    }
    pub fn has_plan(&self) -> bool {
        self.query.mode != Mode::Run && self.query.run.is_none() && self.plans().next().is_some()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Move(isize),
    Select(usize),
    SelectBranch(usize),
    Branch(bool),
    Toggle,
    Statement(isize),
    Details,
    Compare,
    Swap,
    Import,
    SharePair,
    ShareOperator,
    CopyPair,
    Hottest,
    Back,
}

pub const DETAIL_WIDTH: u16 = 70;

// Scoped to one capture and raw result. A folded tree has different visible indices.
#[derive(Clone, Copy)]
pub struct Position {
    statement: usize,
    operator: usize,
}

#[derive(Default)]
pub struct Panel {
    pub comparison: Option<Comparison>,
    pub statements: Vec<Statement>,
    pub current: usize,
    pub visible: Vec<usize>,
    pub selected: usize,
    pub collapsed: HashSet<(usize, usize)>,
    pub page: usize,
    pub detail: Option<Document>,
    pub scroll: usize,
    pub share_notice: &'static str,
    pub message: &'static str,
    loading: Option<Job<Vec<Statement>>>,
    preparing: Option<Job<Document>>,
    initial_result: usize,
    resume: Option<Position>,
}

fn category(name: &str) -> &str {
    match name {
        "Index Seek"
        | "Index Scan"
        | "Clustered Index Seek"
        | "Clustered Index Scan"
        | "Nested Loops"
        | "Merge Join"
        | "Hash Match"
        | "Table Scan"
        | "Sort"
        | "Top"
        | "Filter"
        | "Compute Scalar"
        | "Key Lookup"
        | "Parallelism"
        | "Stream Aggregate"
        | "Constant Scan" => name,
        _ => "Other",
    }
}
impl Panel {
    pub fn operator_report(&self) -> Option<String> {
        if self.comparison.is_some() || self.detail.is_some() || self.busy() {
            return None;
        }
        let stmt = self.statements.get(self.current)?;
        let op = stmt.operators.get(*self.visible.get(self.selected)?)?;
        let metric = |v: Option<f64>| v.map_or_else(|| "unknown".into(), |n| n.to_string());
        Some(format!(
            "Selected operator{}: {}\nEstimated rows: {}\nActual rows: {}\nLocal cost: {}",
            if stmt.partial { " (partial)" } else { "" },
            category(&op.name),
            metric(op.estimate),
            metric(op.actual),
            metric(op.cost)
        ))
    }

    pub fn offline() -> Self {
        Self {
            comparison: Some(Comparison::default()),
            ..Self::default()
        }
    }
    pub fn open(tab: &Tab) -> Self {
        let plans = tab.captures();
        Self {
            initial_result: tab.query.current,
            resume: tab.query.plan_position,
            message: "Reading captured plans…",
            loading: Some(start(move || {
                Ok(plans.iter().flat_map(Capture::statements).collect())
            })),
            ..Default::default()
        }
    }
    pub fn busy(&self) -> bool {
        self.loading.is_some()
            || self.preparing.is_some()
            || self.comparison.as_ref().is_some_and(Comparison::busy)
    }

    pub fn tick(&mut self) {
        if let Some(c) = &mut self.comparison {
            c.tick();
        }
        if let Some(result) = poll(&mut self.loading) {
            match result {
                Ok(statements) if !statements.is_empty() => {
                    self.current = statements
                        .iter()
                        .position(|s| s.result == self.initial_result)
                        .unwrap_or(0);
                    if let Some(pos) = self.resume.take()
                        && let Some(stmt) = statements.get(pos.statement)
                        && pos.operator < stmt.operators.len()
                    {
                        self.current = pos.statement;
                        self.selected = pos.operator;
                    }
                    self.statements = statements;
                    self.message = "";
                    self.refresh();
                }
                Ok(_) => self.message = "No operators captured.",
                Err(e) => self.message = e.message(),
            }
        }
        if let Some(result) = poll(&mut self.preparing) {
            match result {
                Ok(doc) => self.detail = Some(doc),
                Err(e) => self.message = e.message(),
            }
        }
    }

    pub fn position(&self) -> Option<Position> {
        Some(Position {
            statement: self.current,
            operator: *self.visible.get(self.selected)?,
        })
    }

    fn refresh(&mut self) {
        self.visible.clear();
        let mut hidden = None;
        for (i, op) in self.statements[self.current].operators.iter().enumerate() {
            if hidden.is_some_and(|depth| op.depth > depth) {
                continue;
            }
            self.visible.push(i);
            hidden = self
                .collapsed
                .contains(&(self.current, i))
                .then_some(op.depth);
        }
    }

    pub fn key(&self, code: KeyCode) -> Option<Action> {
        use Command as C;
        use KeyCode::*;
        Some(Action::PlanCommand(match code {
            Esc | Char('t') => C::Back,
            Up => C::Move(-1),
            Down => C::Move(1),
            Home => C::Move(isize::MIN),
            End => C::Move(isize::MAX),
            PageUp => C::Move(-(self.page as isize)),
            PageDown => C::Move(self.page as isize),
            Left => C::Branch(false),
            Right => C::Branch(true),
            Char(' ') => C::Toggle,
            Char('[') => C::Statement(-1),
            Char(']') => C::Statement(1),
            Enter => C::Details,
            Char('c') => C::Compare,
            Char('i') => C::Import,
            Char('a') if self.comparison.is_none() => C::ShareOperator,
            Char('a') => C::SharePair,
            Char('m') => C::CopyPair,
            Char('s') => C::Swap,
            Char('h') => C::Hottest,
            _ => return None,
        }))
    }

    // True closes the overlay. The underlying result selection never changes.
    pub fn command(&mut self, cmd: Command, tabs: &[Tab], current: usize) -> bool {
        use Command as C;
        if let Some(c) = &mut self.comparison {
            if c.command(cmd, tabs, self.page) {
                self.comparison = None;
                return self.statements.is_empty();
            }
            return false;
        }
        let tab = &tabs[current];
        if cmd == C::Back {
            if self.detail.take().is_some() || self.preparing.take().is_some() {
                self.scroll = 0;
                return false;
            }
            return true;
        }
        if let Some(doc) = &self.detail {
            match cmd {
                C::Move(d) => {
                    self.scroll = self
                        .scroll
                        .saturating_add_signed(d)
                        .min(doc.lines.saturating_sub(self.page))
                }
                C::Details => {
                    self.detail = None;
                    self.scroll = 0;
                }
                _ => {}
            }
            return false;
        }
        if self.busy() || self.visible.is_empty() {
            return false;
        }
        let cmd = match cmd {
            C::SelectBranch(row) if row < self.visible.len() => {
                self.selected = row;
                C::Toggle
            }
            _ => cmd,
        };
        let index = self.visible[self.selected];
        let stmt = &self.statements[self.current];
        let op = &stmt.operators[index];
        let key = (self.current, index);
        let folded = self.collapsed.contains(&key);
        match cmd {
            C::Move(d) => {
                self.selected = self
                    .selected
                    .saturating_add_signed(d)
                    .min(self.visible.len() - 1)
            }
            C::Statement(d) => {
                let next = self
                    .current
                    .saturating_add_signed(d)
                    .min(self.statements.len() - 1);
                if next != self.current {
                    self.current = next;
                    self.selected = 0;
                    self.refresh();
                }
            }
            C::Select(i) if i < self.visible.len() => self.selected = i,
            C::Toggle | C::Branch(_)
                if op.branch && (cmd == C::Toggle || cmd == C::Branch(folded)) =>
            {
                if !self.collapsed.remove(&key) {
                    self.collapsed.insert(key);
                }
                self.refresh();
            }
            C::Branch(true) if op.branch => self.selected += 1,
            C::Branch(false) if let Some(p) = op.parent => {
                self.selected = self.visible.binary_search(&p).unwrap();
            }
            C::Hottest => {
                if let Some((hot, _)) = stmt
                    .operators
                    .iter()
                    .enumerate()
                    .filter_map(|(i, o)| o.cost.map(|cost| (i, cost)))
                    .max_by(|a, b| a.1.total_cmp(&b.1))
                {
                    let mut ancestor = stmt.operators[hot].parent;
                    while let Some(i) = ancestor {
                        self.collapsed.remove(&(self.current, i));
                        ancestor = stmt.operators[i].parent;
                    }
                    self.refresh();
                    self.selected = self.visible.binary_search(&hot).unwrap();
                }
            }
            C::Compare => self.comparison = Some(Comparison::open(tabs, current, self.current)),
            C::Details => {
                let grid = tab.result_grid(stmt.result);
                let row = grid.rows[op.row].clone();
                let headings = grid
                    .cols
                    .iter()
                    .take(row.len())
                    .enumerate()
                    .map(|(i, c)| (i, c.name.clone()))
                    .collect();
                self.preparing = Some(start(move || {
                    Ok(Document::new(&row, headings, DETAIL_WIDTH))
                }));
            }
            _ => {}
        }
        false
    }
}
