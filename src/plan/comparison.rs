use super::{Command, DETAIL_WIDTH, Document, Job, Statement, Tab, poll, start};
use crate::{document::Format, workspace::Source};
use radverk::db::{
    execution::Mode,
    plan::{
        Capture,
        diff::{self, Change},
    },
};
use std::fmt::Write;
use std::sync::Arc;

pub struct Choice {
    pub label: String,
    pub statement: Statement,
    tab: usize,
}

#[derive(Default, PartialEq, Eq, Clone, Copy)]
pub enum Stage {
    #[default]
    Baseline,
    Candidate,
    Changes,
    Fields,
}

#[derive(Default)]
pub struct Comparison {
    pub stage: Stage,
    pub choices: Arc<Vec<Choice>>,
    pub pair: [usize; 2],
    pub changes: Vec<Change>,
    pub selected: usize,
    pub side: usize,
    pub detail: Option<Document>,
    pub scroll: usize,
    pub error: Option<&'static str>,
    loading: Option<Job<(Vec<Choice>, usize)>>,
    comparing: Option<Job<Vec<Change>>>,
    preparing: Option<Job<Document>>,
}

impl Comparison {
    pub fn open(tabs: &[Tab], sources: &[Source], current: usize, statement: usize) -> Self {
        let captures: Vec<_> = tabs
            .iter()
            .enumerate()
            .filter(|(_, t)| t.has_plan())
            .map(|(i, t)| {
                let profile = &sources[t.target].profile;
                let db = t.query.database.as_ref().unwrap_or(&profile.database);
                let mode = if t.query.mode == Mode::Estimate {
                    "Estimated"
                } else {
                    "Actual"
                };
                let source = format!("{} {} / {}", profile.environment, profile.name, db);
                (i, mode, source, t.captures())
            })
            .collect();
        Self {
            loading: Some(start(move || {
                let mut choices = Vec::new();
                let mut selected = 0;
                for (tab, mode, source, plans) in captures {
                    if tab == current {
                        selected = choices.len() + statement;
                    }
                    for (n, stmt) in plans.iter().flat_map(Capture::statements).enumerate() {
                        let label = format!(
                            "Tab {} · {mode} · R{} S{}{} · {source}",
                            tab + 1,
                            stmt.result + 1,
                            n + 1,
                            if stmt.partial { " Partial" } else { "" }
                        );
                        choices.push(Choice {
                            tab,
                            label,
                            statement: stmt,
                        });
                    }
                }
                Ok((choices, selected))
            })),
            ..Self::default()
        }
    }

    pub fn busy(&self) -> bool {
        self.loading.is_some() || self.comparing.is_some() || self.preparing.is_some()
    }

    pub fn tick(&mut self) {
        if let Some(result) = poll(&mut self.loading) {
            match result {
                Ok((choices, index)) if index < choices.len() => {
                    self.choices = Arc::new(choices);
                    self.selected = index;
                }
                Ok(_) => self.error = Some("Plan unavailable."),
                Err(e) => self.error = Some(e.message()),
            }
        }
        if let Some(result) = poll(&mut self.comparing) {
            match result {
                Ok(items) => self.changes = items,
                Err(e) => self.error = Some(e.message()),
            }
        }
        if let Some(result) = poll(&mut self.preparing) {
            match result {
                Ok(doc) => self.detail = Some(doc),
                Err(e) => self.error = Some(e.message()),
            }
        }
    }

    fn fields(&mut self, tabs: &[Tab], side: usize) {
        let change = &self.changes[self.selected];
        let Some(index) = [change.left, change.right][side] else {
            return;
        };
        let choices = self.choices.clone();
        let choice = self.pair[side];
        let source = &choices[choice];
        let stmt = &source.statement;
        let grid = tabs[source.tab].result_grid(stmt.result);
        let row = grid.rows[stmt.operators[index].row].clone();
        let names: Vec<_> = grid.cols.iter().map(|c| c.name.clone()).collect();
        self.stage = Stage::Fields;
        self.side = side;
        self.scroll = 0;
        self.detail = None;
        self.preparing = Some(start(move || {
            let ops = &choices[choice].statement.operators;
            let mut text = String::new();
            if let Some(parent) = ops[index].parent {
                let _ = writeln!(text, "Parent   {}", ops[parent].name);
            }
            for (n, input) in ops.iter().filter(|o| o.parent == Some(index)).enumerate() {
                let _ = writeln!(text, "Input {}  {} {}", n + 1, input.name, input.object);
            }
            for (name, value) in names.iter().zip(row.iter()) {
                let _ = writeln!(text, "{name:<20} {}", value.detail());
            }
            Ok(Document::plain(&text, DETAIL_WIDTH, Format::Value))
        }));
    }

    // Only the dialog can change while comparing. Grid rows stay in their original tabs.
    fn compare_pair(&mut self) {
        let [a, b] = self.pair;
        let choices = self.choices.clone();
        self.comparing = Some(start(move || {
            Ok(diff::compare(&choices[a].statement, &choices[b].statement))
        }));
        self.stage = Stage::Changes;
        self.selected = 0;
    }
    pub fn command(&mut self, cmd: Command, tabs: &[Tab], page: usize) -> bool {
        use Command as C;
        use Stage::*;
        if cmd == C::Back {
            if self.error.is_some() {
                return true;
            }
            match self.stage {
                Baseline => return true,
                Candidate => {
                    self.selected = self.pair[0];
                    self.stage = Baseline;
                }
                Changes => {
                    self.comparing = None;
                    self.changes.clear();
                    self.selected = self.pair[1];
                    self.stage = Candidate;
                }
                Fields => {
                    self.detail = None;
                    self.preparing = None;
                    self.stage = Changes;
                }
            }
            return false;
        }
        if self.busy() || self.error.is_some() {
            return false;
        }
        if self.stage == Fields {
            match cmd {
                C::Move(d) => {
                    self.scroll = self
                        .scroll
                        .saturating_add_signed(d)
                        .min(self.detail.as_ref().unwrap().lines.saturating_sub(page))
                }
                C::Branch(right) => self.fields(tabs, usize::from(right)),
                C::Details => {
                    self.detail = None;
                    self.stage = Changes;
                }
                _ => {}
            }
            return false;
        }
        let count = if self.stage == Changes {
            self.changes.len()
        } else {
            self.choices.len()
        };
        match cmd {
            C::Move(d) => {
                self.selected = self
                    .selected
                    .saturating_add_signed(d)
                    .min(count.saturating_sub(1))
            }
            C::Swap if self.stage == Changes => {
                self.pair.swap(0, 1);
                self.compare_pair();
            }
            C::Select(i) if i < count => self.selected = i,
            C::Details if count > 0 => match self.stage {
                Baseline => {
                    self.pair[0] = self.selected;
                    self.stage = Candidate;
                    let tab = self.choices[self.selected].tab;
                    self.selected = self
                        .choices
                        .iter()
                        .position(|c| c.tab != tab)
                        .unwrap_or((self.selected + 1) % count);
                }
                Candidate => {
                    self.pair[1] = self.selected;
                    self.compare_pair();
                }
                Changes => self.fields(
                    tabs,
                    usize::from(self.changes[self.selected].left.is_none()),
                ),
                Fields => unreachable!(),
            },
            _ => {}
        }
        false
    }
}
