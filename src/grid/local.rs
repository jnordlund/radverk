//! Local predicates use source column numbers. No part of this grammar is sent to SQL Server.
use super::{Column, Grid, Row, Value};

struct Term<'a> {
    clause: &'a str,
    col: usize,
    op: String,
    value: String,
    sensitive: bool,
}
impl Term<'_> {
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
                // Trailing zeros must not overflow a 38-digit integer. Keep the
                // fractional digits for inputs like .00 that have no whole part.
                let frac = if matches!(whole, "" | "+" | "-") {
                    frac
                } else {
                    frac.trim_end_matches('0')
                };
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
            "=" => cmp(arg).is_some_and(|c| c.is_eq()),
            "!=" => cmp(arg).is_some_and(|c| !c.is_eq()),
            ">" => cmp(arg).is_some_and(|c| c.is_gt()),
            "<" => cmp(arg).is_some_and(|c| c.is_lt()),
            "contains" => text.contains(arg),
            "starts" => text.starts_with(arg),
            "in" => arg
                .split(',')
                .any(|s| cmp(s.trim()).is_some_and(|c| c.is_eq())),
            "between" => arg.split_once(',').is_some_and(|(lo, hi)| {
                cmp(lo.trim()).is_some_and(|c| !c.is_lt())
                    && cmp(hi.trim()).is_some_and(|c| !c.is_gt())
            }),
            _ => false,
        }
    }
}

pub(super) enum RowMatch {
    None,
    Visible,
    Hidden,
}

pub(super) struct Predicate<'a>(Vec<Vec<Term<'a>>>);
impl<'a> Predicate<'a> {
    pub fn parse(text: &'a str, count: usize) -> Option<Self> {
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
                    clause: clause.trim(),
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
    pub fn row_match(&self, row: &Row, cols: &[Column]) -> RowMatch {
        let mut result = RowMatch::None;
        for group in &self.0 {
            if group.iter().all(|term| term.matches(row)) {
                // A complete visible alternative explains the row regardless of OR order.
                if group.iter().all(|term| !cols[term.col].hidden) {
                    return RowMatch::Visible;
                }
                result = RowMatch::Hidden;
            }
        }
        result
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
        let mut visibility_changed = false;
        for (c, state) in self.cols.iter_mut().zip(layout.widths) {
            visibility_changed |= c.hidden != state.3;
            (c.width, c.manual, c.pinned, c.hidden) = state
        }
        if visibility_changed {
            self.refresh_visibility();
        }
        self.layout_changed();
    }
    pub fn sort_by(&mut self, col: usize) {
        let mut order = self.requested_order();
        let desc = order.keys.first() == Some(&(col, false));
        order.keys = vec![(col, desc)];
        self.request_filter(order);
    }
    pub fn extend_sort(&mut self, col: usize) {
        let mut order = self.requested_order();
        if let Some((_, desc)) = order.keys.iter_mut().find(|(i, _)| *i == col) {
            *desc = !*desc;
        } else {
            order.keys.push((col, false));
        }
        self.request_filter(order);
    }
    /// Drop empty OR groups and preserve the original spelling of retained values.
    pub fn filter_without_column(&self, column: usize) -> Option<String> {
        let Predicate(groups) = Predicate::parse(&self.filter, self.cols.len())?;
        if !groups.iter().flatten().any(|term| term.col == column) {
            return None;
        }
        let remaining = groups
            .into_iter()
            .filter_map(|group| {
                let terms: Vec<_> = group
                    .into_iter()
                    .filter(|term| term.col != column)
                    .map(|term| term.clause)
                    .collect();
                (!terms.is_empty()).then(|| terms.join(" && "))
            })
            .collect::<Vec<_>>()
            .join(" || ");
        let prefix = if self.filter.starts_with(":!") {
            ":!"
        } else {
            ":"
        };
        Some(if remaining.is_empty() {
            String::new()
        } else {
            format!("{prefix}{remaining}")
        })
    }

    pub fn valid_filter(&self, text: &str) -> bool {
        !text.starts_with(':')
            || text.starts_with("::")
            || Predicate::parse(text, self.cols.len()).is_some()
    }
}

#[derive(Clone, PartialEq, Default)]
pub struct LocalOrder {
    pub text: String,
    pub keys: Vec<(usize, bool)>,
}
impl Grid {
    /// Compose edits against the latest request while the previous view is still visible.
    pub fn requested_order(&self) -> LocalOrder {
        self.pending_filter()
            .cloned()
            .unwrap_or_else(|| self.local_order())
    }
    pub fn local_order(&self) -> LocalOrder {
        LocalOrder {
            text: self.filter.clone(),
            keys: self
                .sort
                .into_iter()
                .chain(self.secondary.iter().copied())
                .collect(),
        }
    }
    pub fn remember_order(&mut self) {
        let snapshot = self.local_order();
        if self.recent_filters.front() != Some(&snapshot) {
            self.recent_filters.push_front(snapshot);
            self.recent_filters.truncate(12);
        }
    }
    pub fn apply_order(&mut self, order: LocalOrder) {
        self.filter = order.text;
        self.sort = order.keys.first().copied();
        self.secondary = order.keys.into_iter().skip(1).collect();
        self.refresh();
    }

    /// A draft for the clipboard only. Never reinterpret operators or aliases
    /// as raw SQL. SQL Server conversions and collation can differ locally.
    pub fn order_sql(&self, order: &LocalOrder) -> Result<String, &'static str> {
        use crate::db::quote;
        let mut names = std::collections::HashSet::new();
        if self
            .cols
            .iter()
            .any(|c| c.name.trim().is_empty() || !names.insert(c.name.to_lowercase()))
        {
            return Err("Use unique column names before copying SQL.");
        }
        let literal = |s: &str| format!("N'{}'", s.replace('\'', "''"));
        let mut out = String::new();
        if let Some(pred) = Predicate::parse(&order.text, self.cols.len()) {
            let mut groups = Vec::new();
            for group in pred.0 {
                let mut terms = Vec::new();
                for term in group {
                    let col = quote(&self.cols[term.col].name);
                    let v = literal(&term.value);
                    terms.push(match term.op.as_str() {
                        "null" => format!("{col} IS NULL"),
                        "contains" => format!("CHARINDEX({v}, CONVERT(nvarchar(max), {col})) > 0"),
                        "starts" => format!("CHARINDEX({v}, CONVERT(nvarchar(max), {col})) = 1"),
                        "between" => {
                            let (a, b) = term.value.split_once(',').unwrap();
                            format!(
                                "{col} BETWEEN {} AND {}",
                                literal(a.trim()),
                                literal(b.trim())
                            )
                        }
                        "in" => format!(
                            "{col} IN ({})",
                            term.value
                                .split(',')
                                .map(|s| literal(s.trim()))
                                .collect::<Vec<_>>()
                                .join(", ")
                        ),
                        "=" | "!=" | ">" | "<" => format!("{col} {} {v}", term.op),
                        _ => return Err("Unsupported operator."),
                    });
                }
                groups.push(format!("({})", terms.join(" AND ")));
            }
            out = format!("WHERE {}", groups.join(" OR "));
        } else if !order.text.is_empty() {
            return Err("Use column rules to copy SQL, not a free-text search.");
        }
        if !order.keys.is_empty() {
            if !out.is_empty() {
                out.push('\n')
            }
            out.push_str("ORDER BY ");
            out.push_str(
                &order
                    .keys
                    .iter()
                    .map(|&(i, d)| {
                        format!(
                            "{} {}",
                            quote(&self.cols[i].name),
                            if d { "DESC" } else { "ASC" }
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(", "),
            );
        }
        if out.is_empty() {
            return Err("No local rules or sort keys.");
        }
        Ok(out)
    }
}
