use super::{Command, DETAIL_WIDTH, Document, Job, Statement, Tab, poll, start};
use crate::document::Format;
use radverk::db::{
    execution::Mode,
    plan::diff::{self, Change},
};
use std::fmt::Write;
use std::sync::Arc;

pub struct Choice {
    pub label: String,
    pub statement: Statement,
    tab: Option<usize>,
    params: Vec<(String, String, String)>,
}

impl Choice {
    fn write_parameters(&self, text: &mut String) {
        fn captured(value: &str) -> &str {
            if value.is_empty() {
                "not captured"
            } else {
                value
            }
        }
        for (name, compiled, runtime) in &self.params {
            let _ = writeln!(
                text,
                "{} · compiled {} · runtime {}",
                captured(name),
                captured(compiled),
                captured(runtime)
            );
        }
    }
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
    pub history: bool,
    pub operator: Option<usize>,
    pub stage: Stage,
    pub choices: Vec<Arc<Choice>>,
    pub pair: [usize; 2],
    pub changes: Vec<Change>,
    pub selected: usize,
    pub side: usize,
    pub detail: Option<Document>,
    pub scroll: usize,
    pub error: Option<&'static str>,
    pub path: Option<String>,
    pub notice: &'static str,
    importing: Option<Job<Result<Vec<Choice>, &'static str>>>,
    loading: Option<Job<(Vec<Choice>, usize)>>,
    comparing: Option<Job<Vec<Change>>>,
    preparing: Option<Job<Document>>,
}

impl Comparison {
    pub fn history(plans: radverk::db::store::Plans) -> Self {
        Self {
            history: true,
            notice: if plans.partial {
                "Partial · Up to 8 plans, 4 MiB each. Some unavailable."
            } else {
                ""
            },
            choices: plans
                .choices
                .into_iter()
                .map(|(id, p)| {
                    Arc::new(Choice {
                        label: format!("Query Store · Plan {id} · S{}", p.statement.result + 1),
                        statement: p.statement,
                        params: p.parameters,
                        tab: None,
                    })
                })
                .collect(),
            ..Self::default()
        }
    }

    pub fn open(tabs: &[Tab], current: usize, statement: usize) -> Self {
        let captures: Vec<_> = tabs
            .iter()
            .enumerate()
            .filter(|(_, t)| t.has_plan())
            .map(|(i, t)| {
                let mode = if t.query.mode == Mode::Estimate {
                    "Estimated"
                } else {
                    "Actual"
                };
                let plans: Vec<_> = t
                    .captures()
                    .into_iter()
                    .map(|plan| (t.query.result_label(plan.result), plan))
                    .collect();
                (i, mode, plans)
            })
            .collect();
        Self {
            loading: Some(start(move || {
                let mut choices = Vec::new();
                let mut selected = 0;
                for (tab, mode, plans) in captures {
                    if tab == current {
                        selected = choices.len() + statement;
                    }
                    let statements = plans.iter().flat_map(|(source, plan)| {
                        plan.statements()
                            .into_iter()
                            .map(move |stmt| (source, stmt))
                    });
                    for (n, (source, stmt)) in statements.enumerate() {
                        let label = format!(
                            "Tab {} · {mode} · R{} S{}{} · {source}",
                            tab + 1,
                            stmt.result + 1,
                            n + 1,
                            if stmt.partial { " Partial" } else { "" }
                        );
                        choices.push(Choice {
                            tab: Some(tab),
                            params: vec![],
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
        self.importing.is_some()
            || self.loading.is_some()
            || self.comparing.is_some()
            || self.preparing.is_some()
    }

    pub fn tick(&mut self) {
        if let Some(result) = poll(&mut self.importing) {
            match result {
                Ok(Ok(items)) => {
                    self.selected = self.choices.len();
                    self.choices.extend(items.into_iter().map(Arc::new));
                    self.path = None;
                }
                Ok(Err(msg)) => self.notice = msg,
                Err(e) => self.notice = e.message(),
            }
        }
        if let Some(result) = poll(&mut self.loading) {
            match result {
                Ok((choices, index)) if index < choices.len() => {
                    self.choices = choices.into_iter().map(Arc::new).collect();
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

    pub fn has_parameters(&self) -> bool {
        self.pair
            .iter()
            .any(|&i| !self.choices[i].params.is_empty())
    }

    fn fields(&mut self, tabs: &[Tab], side: usize) {
        let Some(change) = self.changes.get(self.selected) else {
            let source = self.choices[self.pair[side]].clone();
            self.show_fields(
                side,
                start(move || {
                    let mut text = String::new();
                    if source.params.is_empty() {
                        text.push_str("No parameters captured for this side.");
                    } else {
                        source.write_parameters(&mut text);
                    }
                    Ok(Document::plain(&text, DETAIL_WIDTH, Format::Value))
                }),
            );
            return;
        };
        let Some(index) = [change.left, change.right][side] else {
            return;
        };
        let source = self.choices[self.pair[side]].clone();
        let stmt = &source.statement;
        let captured = source.tab.map(|tab| {
            let grid = tabs[tab].result_grid(stmt.result);
            (
                grid.cols.iter().map(|c| c.name.clone()).collect::<Vec<_>>(),
                grid.rows[stmt.operators[index].row].clone(),
            )
        });
        self.show_fields(
            side,
            start(move || {
                let ops = &source.statement.operators;
                let mut text = String::new();
                if let Some(parent) = ops[index].parent {
                    let _ = writeln!(text, "Parent   {}", ops[parent].name);
                }
                for (n, input) in ops.iter().filter(|o| o.parent == Some(index)).enumerate() {
                    let _ = writeln!(text, "Input {}  {} {}", n + 1, input.name, input.object);
                }
                if let Some((names, row)) = captured {
                    for (name, value) in names.iter().zip(row.iter()) {
                        let _ = writeln!(text, "{name:<20} {}", value.detail());
                    }
                } else {
                    let op = &ops[index];
                    let _ = writeln!(
                        text,
                        "{} · {}\n{}\n{}",
                        op.name, op.logical, op.object, source.statement.sql
                    );
                    text.push_str(op.argument());
                    if !source.params.is_empty() {
                        text.push('\n');
                        source.write_parameters(&mut text);
                    }
                }
                Ok(Document::plain(&text, DETAIL_WIDTH, Format::Value))
            }),
        );
    }

    fn show_fields(&mut self, side: usize, job: Job<Document>) {
        self.stage = Stage::Fields;
        self.side = side;
        self.scroll = 0;
        self.detail = None;
        self.preparing = Some(job);
    }

    // Only the dialog can change while comparing. Grid rows stay in their original tabs.
    fn compare_pair(&mut self) {
        let [a, b] = self.pair.map(|i| self.choices[i].clone());
        self.comparing = Some(start(move || Ok(diff::compare(&a.statement, &b.statement))));
        self.stage = Stage::Changes;
        self.selected = 0;
    }
    pub fn command(&mut self, cmd: Command, tabs: &[Tab], page: usize) -> bool {
        use Command as C;
        use Stage::*;
        if let Some(index) = self.operator {
            let count = self.choices[self.selected].statement.operators.len();
            match cmd {
                C::Toggle | C::Back | C::Details => self.operator = None,
                C::Move(delta) => {
                    self.operator = Some(
                        index
                            .saturating_add_signed(delta)
                            .min(count.saturating_sub(1)),
                    )
                }
                C::Select(i) if i < count => self.operator = Some(i),
                _ => {}
            }
            return false;
        }
        if self.history
            && cmd == C::Toggle
            && matches!(self.stage, Baseline | Candidate)
            && !self.choices.is_empty()
        {
            self.operator = Some(0);
            return false;
        }
        if let Some(path) = &self.path {
            if cmd == C::Back {
                self.importing = None;
                self.path = None;
                self.notice = "";
            } else if cmd == C::Details && !self.busy() {
                let path = std::path::PathBuf::from(path);
                self.notice = "";
                self.importing = Some(start(move || {
                    Ok(radverk::db::plan::xml::read(&path).map(|plans| {
                        plans
                            .into_iter()
                            .map(|p| {
                                let ms = |v: Option<f64>| {
                                    v.map_or_else(|| "—".into(), |v| format!("{v} ms"))
                                };
                                Choice {
                                    label: format!(
                                        "File S{} · elapsed {} · CPU {} · {}",
                                        p.statement.result + 1,
                                        ms(p.elapsed),
                                        ms(p.cpu),
                                        path.display()
                                    ),
                                    statement: p.statement,
                                    params: p.parameters,
                                    tab: None,
                                }
                            })
                            .collect()
                    }))
                }));
            }
            return false;
        }
        self.notice = "";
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
            C::Import if matches!(self.stage, Baseline | Candidate) => {
                self.path = Some(String::new())
            }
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
            C::Details if self.stage == Changes && count == 0 && self.has_parameters() => {
                self.fields(tabs, 0)
            }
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

impl Comparison {
    pub fn includes_file(&self) -> bool {
        self.pair.iter().any(|&i| self.choices[i].tab.is_none())
    }

    pub fn warning(&self) -> &'static str {
        let [a, b] = self.pair.map(|i| &self.choices[i]);
        if a.statement.sql != b.statement.sql {
            "SQL text differs · check inputs"
        } else if a.params != b.params {
            "Parameter captures differ"
        } else {
            "Verify SQL and inputs"
        }
    }
    // Never interpolate arbitrary plan strings into the transferable report.
    pub fn report(&self) -> Option<String> {
        if self.stage != Stage::Changes || self.busy() || self.error.is_some() {
            return None;
        }
        let mut out = format!("# Plan comparison\n{}\n", self.warning());
        for (side, i) in ["A", "B"].into_iter().zip(self.pair) {
            let stmt = &self.choices[i].statement;
            let _ = writeln!(
                out,
                "\n## {side}{}\n\nNode | Parent | Operator | Estimated rows | Actual rows | Subtree cost\n---|---|---|---|---|---",
                if stmt.partial { " (partial)" } else { "" }
            );
            for (j, op) in stmt.operators.iter().enumerate() {
                let name = super::category(&op.name);
                let metric = |v: Option<f64>| v.map_or_else(|| "-".into(), |x| format!("{x}"));
                let _ = writeln!(
                    out,
                    "{j} | {} | {name} | {} | {} | {}",
                    op.parent.map_or_else(|| "-".into(), |p| p.to_string()),
                    metric(op.estimate),
                    metric(op.actual),
                    metric(op.subtree)
                );
                if out.len() > 65536 {
                    return None;
                }
            }
        }
        out.push_str("\n## Changes (? uncertain)\n");
        for change in &self.changes {
            let _ = writeln!(
                out,
                "- {}{} A {:?} / B {:?} · {}",
                if change.ambiguous { "? " } else { "" },
                change.label(),
                change.left,
                change.right,
                change.reason
            );
            if out.len() > 65536 {
                return None;
            }
        }
        (out.len() <= 65536).then_some(out)
    }
}

#[test]
fn report_contains_only_selected_structures() {
    let make = |name: &str| {
        let mut op = radverk::db::plan::Capture {
            result: 0,
            partial: false,
            names: vec![
                "PhysicalOp".into(),
                "StmtText".into(),
                "EstimateRows".into(),
                "Argument".into(),
            ],
            rows: vec![Arc::new(vec![
                radverk::grid::Value::Text(name.into()),
                radverk::grid::Value::Text("secret SQL".into()),
                radverk::grid::Value::Number(12),
                radverk::grid::Value::Text("Predicate secret literal".into()),
            ])],
        }
        .statements()
        .remove(0);
        op.operators[0].object = "secret table".into();
        assert!(op.operators[0].argument().contains("secret literal"));
        Arc::new(Choice {
            label: "secret path".into(),
            statement: op,
            tab: None,
            params: vec![],
        })
    };
    let c = Comparison {
        stage: Stage::Changes,
        choices: vec![make("Sort"), make("Index Scan"), make("secret operator")],
        pair: [1, 2],
        ..Default::default()
    };
    let text = c.report().unwrap();
    assert!(text.contains("Index Scan") && text.contains("Other"));
    assert!(!text.contains("secret") && !text.contains("Sort"));
}
