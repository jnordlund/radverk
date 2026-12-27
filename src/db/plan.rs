//! Read captured SHOWPLAN_ALL / STATISTICS PROFILE rows without touching a session.
pub mod diff;
pub mod xml;
use crate::grid::{Column, Row, Value};
use std::{collections::HashMap, sync::Arc};

pub fn is_plan(cols: &[Column]) -> bool {
    let has = |name: &str| cols.iter().any(|c| c.name == name);
    has("StmtText") && has("PhysicalOp") && (has("NodeId") || has("EstimateRows"))
}

pub struct Operator {
    pub row: usize,
    pub parent: Option<usize>,
    pub depth: usize,
    pub branch: bool,
    pub name: String,
    pub object: String,
    pub logical: String,
    pub executes: Option<f64>,
    argument: String,
    pub estimate: Option<f64>,
    pub actual: Option<f64>,
    pub cost: Option<f64>,
    pub subtree: Option<f64>,
    pub expensive: bool,
    pub skew: bool,
}

impl Operator {
    /// Local inspection only. May include literals and object names.
    pub fn argument(&self) -> &str {
        &self.argument
    }
}

pub struct Statement {
    pub result: usize,
    pub partial: bool,
    pub sql: String,
    pub operators: Vec<Operator>,
}

pub struct Capture {
    pub result: usize,
    pub partial: bool,
    pub names: Vec<String>,
    pub rows: Vec<Arc<Row>>,
}

struct Fields<'a> {
    columns: &'a HashMap<&'a str, usize>,
    row: &'a Row,
}

impl Fields<'_> {
    fn value(&self, name: &str) -> Option<&Value> {
        self.row
            .get(*self.columns.get(name)?)
            .filter(|v| **v != Value::Null)
    }
    fn text(&self, name: &str) -> &str {
        match self.value(name) {
            Some(Value::Text(s)) => s.trim(),
            _ => "",
        }
    }
    fn number(&self, name: &str) -> Option<f64> {
        let v = match self.value(name)? {
            Value::Number(i) => *i as f64,
            Value::Real(f) => f64::from(*f),
            Value::Float(f) => *f,
            other => other.raw().parse().ok()?,
        };
        (v.is_finite() && v >= 0.0).then_some(v)
    }
    fn id(&self, name: &str) -> Option<i64> {
        match self.value(name)? {
            Value::Number(i) => Some(*i),
            v => v.raw().parse().ok(),
        }
    }
    fn operator(&self, row: usize) -> Operator {
        let text = self.text("StmtText");
        let physical = self.text("PhysicalOp");
        let name = [physical, self.text("LogicalOp"), self.text("Type")]
            .into_iter()
            .find(|s| !s.is_empty() && *s != "PLAN_ROW")
            .or_else(|| {
                text.split_once("|--")
                    .map(|(_, s)| s.split('(').next().unwrap().trim())
            })
            .unwrap_or("Statement");
        let object = [self.text("Argument"), text]
            .into_iter()
            .find_map(object_name)
            .unwrap_or_default();
        let actual = self.number("Rows");
        let times = self.number("EstimateExecutions");
        let estimate = self
            .number("EstimateRows")
            .map(|v| v * times.unwrap_or(1.0))
            .filter(|v| v.is_finite());
        let skew = (times.is_some() || self.number("Executes").is_none_or(|v| v <= 1.0))
            && estimate.zip(actual).is_some_and(|(e, a)| {
                let larger = e.max(a);
                larger > 0.0 && larger >= 10.0 * e.min(a)
            });
        let cost = self
            .number("EstimateCPU")
            .zip(self.number("EstimateIO"))
            .map(|(cpu, io)| cpu + io)
            .filter(|v| v.is_finite());
        Operator {
            row,
            parent: None,
            depth: 0,
            branch: false,
            name: name.into(),
            object: object.into(),
            logical: self.text("LogicalOp").into(),
            executes: self.number("Executes"),
            argument: self.text("Argument").into(),
            estimate,
            actual,
            cost,
            subtree: self.number("TotalSubtreeCost"),
            expensive: false,
            skew,
        }
    }
}

// A delimited identifier can contain ')' and escaped closing brackets.
fn object_name(argument: &str) -> Option<&str> {
    let (_, rest) = argument.split_once("OBJECT:(")?;
    let mut quoted = false;
    let mut chars = rest.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        match c {
            '[' => quoted = true,
            ']' if quoted && chars.next_if(|(_, c)| *c == ']').is_some() => {}
            ']' => quoted = false,
            ')' if !quoted => return Some(rest[..i].trim()),
            _ => {}
        }
    }
    None
}

impl Capture {
    pub fn statements(&self) -> Vec<Statement> {
        let columns = self
            .names
            .iter()
            .enumerate()
            .map(|(i, n)| (n.as_str(), i))
            .collect();
        let fields = |i: usize| Fields {
            columns: &columns,
            row: &self.rows[i],
        };
        let mut statements = Vec::new();
        let mut start = 0;
        while start < self.rows.len() {
            let first = fields(start);
            let id = first.id("StmtId");
            let mut end = start + 1;
            while end < self.rows.len() {
                let f = fields(end);
                if f.id("StmtId").zip(id).is_some_and(|(a, b)| a != b)
                    || (f.id("Parent") == Some(0)
                        && f.text("PhysicalOp").is_empty()
                        && f.text("Type") != "PLAN_ROW")
                {
                    break;
                }
                end += 1;
            }
            // Use IDs scoped to this statement, never operator text or visual indentation.
            let mut ids = HashMap::new();
            for i in start..end {
                if let Some(id) = fields(i).id("NodeId") {
                    ids.entry(id).and_modify(|v| *v = None).or_insert(Some(i));
                }
            }
            let mut children = vec![Vec::new(); end - start];
            let mut roots = Vec::new();
            for i in start..end {
                let parent = fields(i).id("Parent").and_then(|id| *ids.get(&id)?);
                if let Some(p) = parent.filter(|&p| p != i) {
                    children[p - start].push(i);
                } else {
                    roots.push(i);
                }
            }
            // Iterative traversal also keeps orphans and cyclic fragments inspectable.
            let mut visited = vec![false; end - start];
            let mut operators: Vec<Operator> = Vec::with_capacity(end - start);
            let mut stack = Vec::new();
            for root in roots.into_iter().chain(start..end) {
                stack.push((root, None::<usize>));
                while let Some((i, parent)) = stack.pop() {
                    if std::mem::replace(&mut visited[i - start], true) {
                        continue;
                    }
                    let mut op = fields(i).operator(i);
                    if let Some(p) = parent {
                        op.parent = Some(p);
                        op.depth = operators[p].depth + 1;
                        operators[p].branch = true;
                    }
                    let index = operators.len();
                    operators.push(op);
                    stack.extend(
                        children[i - start]
                            .iter()
                            .rev()
                            .map(|&child| (child, Some(index))),
                    );
                }
            }
            let total: f64 = operators.iter().filter_map(|o| o.cost).sum();
            for op in &mut operators {
                op.expensive = total > 0.0 && op.cost.is_some_and(|v| v >= total * 0.2);
            }
            statements.push(Statement {
                result: self.result,
                partial: self.partial,
                sql: first.text("StmtText").chars().take(256).collect(),
                operators,
            });
            start = end;
        }
        statements
    }
}
