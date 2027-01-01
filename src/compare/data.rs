//! Compare immutable row snapshots. Sorting never changes either source grid.
use crate::{
    document::{Document, Format},
    grid::{Grid, Row, Value},
};
use std::{
    cmp::Ordering,
    collections::{HashMap, HashSet},
    fmt::Write,
    sync::Arc,
};

struct Field {
    name: String,
    a: usize,
    b: usize,
    key: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Rules {
    pub case: bool,
    pub trim: bool,
    pub rounding: bool,
}
impl Rules {
    fn equal(self, a: &Value, b: &Value) -> bool {
        if a.compare(b).is_eq() {
            return true;
        }
        if let (Value::Text(a), Value::Text(b)) = (a, b) {
            let (a, b) = if self.trim {
                (a.trim(), b.trim())
            } else {
                (a.as_str(), b.as_str())
            };
            return if self.case {
                a.to_lowercase() == b.to_lowercase()
            } else {
                a == b
            };
        }
        self.rounding
            && std::mem::discriminant(a) == std::mem::discriminant(b)
            && numeric(a, b)
                .is_some_and(|(_, delta)| delta.abs() <= bigdecimal::BigDecimal::new(1.into(), 3))
    }
}
fn numeric(a: &Value, b: &Value) -> Option<(bigdecimal::BigDecimal, bigdecimal::BigDecimal)> {
    if !a.is_numeric() || !b.is_numeric() {
        return None;
    }
    let a = a.raw().parse::<bigdecimal::BigDecimal>().ok()?;
    let b = b.raw().parse::<bigdecimal::BigDecimal>().ok()?;
    let diff = b - &a;
    Some((a, diff))
}

pub struct Pair {
    rules: Rules,
    fields: Vec<Field>,
    a: Vec<Arc<Row>>,
    b: Vec<Arc<Row>>,
}

fn columns(g: &Grid) -> Result<HashMap<&str, usize>, &'static str> {
    let mut names = HashMap::new();
    for i in g.order() {
        let name = g.cols[i].name.as_str();
        if name.trim().is_empty() || names.insert(name, i).is_some() {
            return Err("Use unique, non-empty column names. Alias or hide columns.");
        }
    }
    Ok(names)
}

fn rows(g: &Grid) -> Vec<Arc<Row>> {
    g.visible.iter().map(|&i| g.rows[i].clone()).collect()
}

fn compare_keys(a: &Row, left: &[usize], b: &Row, right: &[usize]) -> Ordering {
    left.iter()
        .zip(right)
        .map(|(&i, &j)| a[i].compare(&b[j]))
        .find(|c| !c.is_eq())
        .unwrap_or(Ordering::Equal)
}

impl Pair {
    pub fn new(
        a: &Grid,
        b: &Grid,
        keys: &HashSet<usize>,
        mapping: &[Option<usize>],
        rules: Rules,
    ) -> Result<Self, &'static str> {
        if keys.is_empty() {
            return Err("Select at least one key column.");
        }
        let left = columns(a)?;
        let right = columns(b)?;
        let mapped: HashSet<_> = mapping.iter().flatten().copied().collect();
        if left.len() != right.len()
            || mapping.len() != left.len()
            || mapped.len() != left.len()
            || !right.values().all(|j| mapped.contains(j))
        {
            return Err("Visible names must match or map each B column once.");
        }
        let fields = a
            .order()
            .into_iter()
            .enumerate()
            .map(|(pos, i)| {
                let j = mapping[pos].unwrap();
                let mut name = a.cols[i].name.clone();
                if name != b.cols[j].name {
                    name.push_str(" → ");
                    name.push_str(&b.cols[j].name)
                }
                Field {
                    a: i,
                    b: j,
                    name,
                    key: keys.contains(&i),
                }
            })
            .collect();
        Ok(Self {
            rules,
            fields,
            a: rows(a),
            b: rows(b),
        })
    }

    pub fn compare(
        mut self,
        duplicate: &mut Option<(bool, Arc<Row>)>,
    ) -> Result<Report, &'static str> {
        let keys: Vec<_> = self.fields.iter().filter(|f| f.key).collect();
        for f in &keys {
            let mut kind = None;
            for (rows, col, error) in [
                (&self.a, f.a, "NULL key in A. Choose other key columns."),
                (&self.b, f.b, "NULL key in B. Choose other key columns."),
            ] {
                for row in rows {
                    if row[col] == Value::Null {
                        return Err(error);
                    }
                    let ty = std::mem::discriminant(&row[col]);
                    if kind.replace(ty).is_some_and(|k| k != ty) {
                        return Err("Key types differ. Cast to matching types before comparing.");
                    }
                }
            }
        }
        // Merge by the original typed values, independently of display order.
        let a_key: Vec<_> = keys.iter().map(|f| f.a).collect();
        let b_key: Vec<_> = keys.iter().map(|f| f.b).collect();
        for (rows, key, right, error) in [
            (
                &mut self.a,
                &a_key,
                false,
                "Duplicate key in A. Add another key column.",
            ),
            (
                &mut self.b,
                &b_key,
                true,
                "Duplicate key in B. Add another key column.",
            ),
        ] {
            rows.sort_by(|a, b| compare_keys(a, key, b, key));
            if let Some(pair) = rows
                .windows(2)
                .find(|w| compare_keys(&w[0], key, &w[1], key).is_eq())
            {
                *duplicate = Some((right, pair[0].clone()));
                return Err(error);
            }
        }
        let mut stats = Stats::default();
        let mut changes = Vec::new();
        let (mut i, mut j) = (0, 0);
        loop {
            let ord = match (self.a.get(i), self.b.get(j)) {
                (Some(a), Some(b)) => compare_keys(a, &a_key, b, &b_key),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => break,
            };
            match ord {
                Ordering::Less => {
                    stats.only_a += 1;
                    changes.push(Change::OnlyA(i));
                    i += 1;
                }
                Ordering::Greater => {
                    stats.only_b += 1;
                    changes.push(Change::OnlyB(j));
                    j += 1;
                }
                Ordering::Equal => {
                    if let Some(first) = self
                        .fields
                        .iter()
                        .position(|f| !f.key && !self.rules.equal(&self.a[i][f.a], &self.b[j][f.b]))
                    {
                        stats.changed += 1;
                        changes.push(Change::Changed(i, j, first));
                    } else {
                        stats.same += 1;
                        changes.push(Change::Same(i, j));
                    }
                    i += 1;
                    j += 1;
                }
            }
        }
        let mut report = Report {
            pair: self,
            all: changes,
            changes: vec![],
            stats,
        };
        report.filter(0, "");
        Ok(report)
    }
}

#[derive(Default)]
pub struct Stats {
    pub same: usize,
    pub changed: usize,
    pub only_a: usize,
    pub only_b: usize,
}

#[derive(Clone, Copy)]
enum Change {
    Same(usize, usize),
    OnlyA(usize),
    OnlyB(usize),
    Changed(usize, usize, usize),
}

pub struct Report {
    pair: Pair,
    all: Vec<Change>,
    changes: Vec<Change>,
    pub stats: Stats,
}

fn value(v: &Value) -> String {
    match v {
        Value::Text(t) => format!("{t:?}"),
        _ => v.raw(),
    }
}

// Equal-looking numeric values may have different internal representations.
fn render(v: &Value, other: Option<&Value>, compact: bool) -> String {
    if let Some(other) = other
        && v.is_numeric()
        && other.is_numeric()
        && std::mem::discriminant(v) != std::mem::discriminant(other)
    {
        let kind = match v {
            Value::Number(_) => "integer",
            Value::Decimal { .. } => "decimal",
            Value::Real(_) => "real",
            Value::Float(_) => "float",
            _ => unreachable!(),
        };
        return format!("{} ({kind})", v.raw());
    }
    if compact { brief(v) } else { value(v) }
}

fn brief(v: &Value) -> String {
    if let Some(t) = v.stored_text()
        && t.len() > 48
    {
        let start = &t[..t.floor_char_boundary(48)];
        return if matches!(v, Value::Binary(_)) {
            format!("{start}…")
        } else {
            format!("{start:?}…")
        };
    }
    value(v)
}

impl Report {
    pub fn filter(&mut self, mode: u8, term: &str) {
        let term = term.to_lowercase();
        self.changes = self
            .all
            .iter()
            .copied()
            .filter(|c| {
                matches!(
                    (mode, c),
                    (0, Change::OnlyA(_) | Change::OnlyB(_) | Change::Changed(..))
                        | (1, Change::Changed(..))
                        | (2, Change::OnlyA(_))
                        | (3, Change::OnlyB(_))
                        | (4, Change::Same(..))
                )
            })
            .collect();
        if !term.is_empty() {
            self.changes = (0..self.len())
                .filter(|&i| {
                    let (a, b) = self.rows(i);
                    self.pair.fields.iter().any(|f| {
                        f.name.to_lowercase().contains(&term)
                            || a.is_some_and(|r| r[f.a].raw().to_lowercase().contains(&term))
                            || b.is_some_and(|r| r[f.b].raw().to_lowercase().contains(&term))
                    })
                })
                .map(|i| self.changes[i])
                .collect();
        }
    }

    pub fn len(&self) -> usize {
        self.changes.len()
    }

    pub fn label(&self, i: usize) -> &'static str {
        match self.changes[i] {
            Change::OnlyA(_) => "Only A",
            Change::OnlyB(_) => "Only B",
            Change::Changed(..) => "Changed",
            Change::Same(..) => "Same",
        }
    }

    fn rows(&self, i: usize) -> (Option<&Row>, Option<&Row>) {
        let p = &self.pair;
        match self.changes[i] {
            Change::OnlyA(a) => (Some(&p.a[a]), None),
            Change::OnlyB(b) => (None, Some(&p.b[b])),
            Change::Same(a, b) | Change::Changed(a, b, _) => (Some(&p.a[a]), Some(&p.b[b])),
        }
    }

    pub(crate) fn source(&self, i: usize, right: bool) -> Option<Arc<Row>> {
        let p = &self.pair;
        match (*self.changes.get(i)?, right) {
            (Change::OnlyA(a) | Change::Same(a, _) | Change::Changed(a, _, _), false) => {
                Some(p.a[a].clone())
            }
            (Change::OnlyB(b) | Change::Same(_, b) | Change::Changed(_, b, _), true) => {
                Some(p.b[b].clone())
            }
            _ => None,
        }
    }
    pub fn summary(&self, i: usize) -> String {
        let (a, b) = self.rows(i);
        let label = self.label(i);
        let preview = if let Change::Changed(_, _, first) = self.changes[i] {
            let f = &self.pair.fields[first];
            let av = &a.unwrap()[f.a];
            let bv = &b.unwrap()[f.b];
            format!(
                "    {}   {} → {}",
                f.name,
                render(av, Some(bv), true),
                render(bv, Some(av), true)
            )
        } else {
            String::new()
        };
        let mut key = String::new();
        for f in self.pair.fields.iter().filter(|f| f.key) {
            let v = a.map(|r| &r[f.a]).unwrap_or_else(|| &b.unwrap()[f.b]);
            if !key.is_empty() {
                key.push_str(", ");
            }
            let _ = write!(key, "{}={}", f.name, brief(v));
            if key.len() > 160 {
                break;
            }
        }
        format!("{label:<9}{key}{preview}")
    }

    pub fn export_view(
        &self,
        a: &str,
        b: &str,
        view: &str,
    ) -> radverk::storage::Result<radverk::export::View> {
        let mut rows = Vec::new();
        let mut size = 0usize;
        let mut push = |status: &str, detail: String| {
            rows.push(vec![
                Value::Text(status.into()),
                Value::Text(detail),
                Value::Text(a.into()),
                Value::Text(b.into()),
                Value::Text(view.into()),
            ]);
        };
        // An empty JSON array could not retain the scope of a partial comparison.
        if self.len() == 0 {
            push("Scope", String::new());
        }
        for i in 0..self.len() {
            let detail = self.detail_text(i);
            size += detail.len();
            if size > 16 * 1024 * 1024 {
                return Err("Comparison exceeds 16 MiB. Narrow the filter.".into());
            }
            push(self.label(i), detail);
        }
        let cols = [
            "Status",
            "Keys and differences",
            "Scope A",
            "Scope B",
            "Report view",
        ]
        .map(|name| crate::grid::Column::new(name, "text", 20));
        Ok(radverk::export::View::all(&Grid::new(cols.into(), rows)))
    }

    pub fn details(&self, i: usize) -> Document {
        Document::plain(self.detail_text(i).trim_end(), 70, Format::Value)
    }

    fn detail_text(&self, i: usize) -> String {
        let (a, b) = self.rows(i);
        let mut text = String::new();
        for f in &self.pair.fields {
            let av = a.map(|r| &r[f.a]);
            let bv = b.map(|r| &r[f.b]);
            if f.key {
                let _ = writeln!(text, "Key   {:?} = {}", f.name, value(av.or(bv).unwrap()));
            } else if !matches!((av,bv), (Some(x),Some(y)) if self.pair.rules.equal(x,y)) {
                let _ = writeln!(text, "{:?}", f.name);
                if let (Some(a), Some(b)) = (av, bv)
                    && let Some((base, delta)) = numeric(a, b)
                {
                    let pct = if base == bigdecimal::BigDecimal::default() {
                        "n/a".into()
                    } else {
                        format!("{}%", (&delta * 100i64 / base.abs()).round(2))
                    };
                    let _ = writeln!(text, "  Δ {} ({pct})", delta.normalized());
                }
                for (side, v, other) in [("A", av, bv), ("B", bv, av)] {
                    if let Some(v) = v {
                        let _ = writeln!(text, "  {side}   {}", render(v, other, false));
                    }
                }
            }
        }
        text
    }
}
