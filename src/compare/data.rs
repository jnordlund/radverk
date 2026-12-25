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

pub struct Pair {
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
    pub fn new(a: &Grid, b: &Grid, keys: &HashSet<usize>) -> Result<Self, &'static str> {
        if keys.is_empty() {
            return Err("Select at least one key column.");
        }
        let left = columns(a)?;
        let right = columns(b)?;
        if left.len() != right.len() || !left.keys().all(|name| right.contains_key(name)) {
            return Err("Visible names must match exactly. Alias or hide extra columns.");
        }
        let fields = a
            .order()
            .into_iter()
            .map(|i| {
                let name = a.cols[i].name.clone();
                Field {
                    a: i,
                    b: right[name.as_str()],
                    name,
                    key: keys.contains(&i),
                }
            })
            .collect();
        Ok(Self {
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
                        .position(|f| !self.a[i][f.a].compare(&self.b[j][f.b]).is_eq())
                    {
                        stats.changed += 1;
                        changes.push(Change::Changed(i, j, first));
                    } else {
                        stats.same += 1;
                    }
                    i += 1;
                    j += 1;
                }
            }
        }
        Ok(Report {
            pair: self,
            changes,
            stats,
        })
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
    OnlyA(usize),
    OnlyB(usize),
    Changed(usize, usize, usize),
}

pub struct Report {
    pair: Pair,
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
    if let Value::Text(t) = v
        && t.len() > 48
    {
        let start = &t[..t.floor_char_boundary(48)];
        return format!("{start:?}…");
    }
    value(v)
}

impl Report {
    pub fn len(&self) -> usize {
        self.changes.len()
    }

    pub fn label(&self, i: usize) -> &'static str {
        match self.changes[i] {
            Change::OnlyA(_) => "Only A",
            Change::OnlyB(_) => "Only B",
            Change::Changed(..) => "Changed",
        }
    }

    fn rows(&self, i: usize) -> (Option<&Row>, Option<&Row>) {
        let p = &self.pair;
        match self.changes[i] {
            Change::OnlyA(a) => (Some(&p.a[a]), None),
            Change::OnlyB(b) => (None, Some(&p.b[b])),
            Change::Changed(a, b, _) => (Some(&p.a[a]), Some(&p.b[b])),
        }
    }

    pub(crate) fn source(&self, i: usize, right: bool) -> Option<Arc<Row>> {
        let p = &self.pair;
        match (*self.changes.get(i)?, right) {
            (Change::OnlyA(a) | Change::Changed(a, _, _), false) => Some(p.a[a].clone()),
            (Change::OnlyB(b) | Change::Changed(_, b, _), true) => Some(p.b[b].clone()),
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

    pub fn details(&self, i: usize) -> Document {
        let (a, b) = self.rows(i);
        let mut text = String::new();
        for f in &self.pair.fields {
            let av = a.map(|r| &r[f.a]);
            let bv = b.map(|r| &r[f.b]);
            if f.key {
                let _ = writeln!(text, "Key   {:?} = {}", f.name, value(av.or(bv).unwrap()));
            } else if !matches!((av,bv), (Some(x),Some(y)) if x.compare(y).is_eq()) {
                let _ = writeln!(text, "{:?}", f.name);
                for (side, v, other) in [("A", av, bv), ("B", bv, av)] {
                    if let Some(v) = v {
                        let _ = writeln!(text, "  {side}   {}", render(v, other, false));
                    }
                }
            }
        }
        Document::plain(text.trim_end(), 70, Format::Value)
    }
}
