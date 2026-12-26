//! Local predicates use source column numbers. No part of this grammar is sent to SQL Server.
use super::{Grid, Row, Value};

struct Term {
    col: usize,
    op: String,
    value: String,
    sensitive: bool,
}
impl Term {
    fn matches(&self, row: &Row) -> bool {
        let v = &row[self.col];
        if matches!(v, Value::Null) {
            return self.op == "null";
        }
        let text = if self.sensitive {
            v.raw()
        } else {
            v.raw().to_lowercase()
        };
        let arg = self.value.as_str();
        let cmp = |s: &str| {
            if matches!(v, Value::Decimal { .. } | Value::Number(_)) {
                let (whole, frac) = s.split_once('.').unwrap_or((s, ""));
                if !frac.bytes().all(|b| b.is_ascii_digit()) || frac.len() > 38 {
                    return None;
                }
                let units = format!("{whole}{frac}").parse::<i128>().ok()?;
                Some(v.sort_cmp(&Value::Decimal {
                    units,
                    scale: frac.len() as u8,
                }))
            } else if v.is_numeric() {
                text.parse::<f64>().ok()?.partial_cmp(&s.parse().ok()?)
            } else {
                Some(text.as_str().cmp(s))
            }
        };
        match self.op.as_str() {
            "=" => text == arg,
            "!=" => text != arg,
            ">" => cmp(arg).is_some_and(|c| c.is_gt()),
            "<" => cmp(arg).is_some_and(|c| c.is_lt()),
            "contains" => text.contains(arg),
            "starts" => text.starts_with(arg),
            "in" => arg.split(',').any(|s| s.trim() == text),
            "between" => arg.split_once(',').is_some_and(|(lo, hi)| {
                cmp(lo.trim()).is_some_and(|c| !c.is_lt())
                    && cmp(hi.trim()).is_some_and(|c| !c.is_gt())
            }),
            _ => false,
        }
    }
}

pub(super) struct Predicate(Vec<Vec<Term>>);
impl Predicate {
    pub fn parse(text: &str, count: usize) -> Option<Self> {
        let expr = text.strip_prefix(":")?;
        let sensitive = expr.starts_with('!');
        let mut groups = Vec::new();
        for group in expr.trim_start_matches('!').split(" || ") {
            let mut terms = Vec::new();
            for clause in group.split(" && ") {
                let (index, rest) = clause.trim().split_once(' ')?;
                let col = index.parse::<usize>().ok()?.checked_sub(1)?;
                let (op, value) = rest.trim().split_once(' ').unwrap_or((rest.trim(), ""));
                if col >= count
                    || !matches!(
                        op,
                        "null" | "=" | "!=" | ">" | "<" | "contains" | "starts" | "in" | "between"
                    )
                    || (op == "between" && !value.contains(','))
                    || (op == "null" && !value.is_empty())
                {
                    return None;
                }
                terms.push(Term {
                    col,
                    op: op.into(),
                    sensitive,
                    value: if sensitive {
                        value.into()
                    } else {
                        value.to_lowercase()
                    },
                });
            }
            groups.push(terms);
        }
        Some(Self(groups))
    }
    pub fn matches(&self, row: &Row) -> bool {
        self.0
            .iter()
            .any(|g| g.iter().all(|term| term.matches(row)))
    }
}
#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    order: Vec<usize>,
    widths: Vec<(u16, bool, bool, bool)>,
    col: usize,
}
impl Grid {
    pub fn layout_snapshot(&self) -> Layout {
        Layout {
            order: self.order.clone(),
            widths: self
                .cols
                .iter()
                .map(|c| (c.width, c.manual, c.pinned, c.hidden))
                .collect(),
            col: self.col,
        }
    }
    pub fn restore_layout(&mut self, layout: Layout) {
        let n = self.cols.len();
        let mut ids = layout.order.clone();
        ids.sort_unstable();
        if layout.widths.len() != n
            || ids.into_iter().ne(0..n)
            || layout.col >= n
            || layout.widths[layout.col].3
            || layout
                .widths
                .iter()
                .any(|(w, _, _, _)| !(1..=60).contains(w))
        {
            return;
        }
        self.order = layout.order;
        self.col = layout.col;
        for (c, state) in self.cols.iter_mut().zip(layout.widths) {
            (c.width, c.manual, c.pinned, c.hidden) = state
        }
        self.layout_changed();
        self.refresh();
    }
    pub fn extend_sort(&mut self, col: usize) {
        if self.sort.is_none() || self.sort.is_some_and(|(i, _)| i == col) {
            self.sort = Some((col, self.sort == Some((col, false))));
        } else if let Some((_, desc)) = self.secondary.iter_mut().find(|(i, _)| *i == col) {
            *desc = !*desc;
        } else {
            self.secondary.push((col, false))
        }
        self.refresh()
    }
    pub fn valid_filter(&self, text: &str) -> bool {
        !text.starts_with(':')
            || text.starts_with("::")
            || Predicate::parse(text, self.cols.len()).is_some()
    }
}
