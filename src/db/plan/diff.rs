//! Pair captured operators across statements. Node IDs are local to one plan.
use super::{Operator, Statement};
use std::collections::HashMap;

#[derive(Debug)]
pub struct Change {
    pub left: Option<usize>,
    pub right: Option<usize>,
    pub ambiguous: bool,
    pub reason: &'static str,
}

impl Change {
    pub fn label(&self) -> &'static str {
        match (self.left, self.right) {
            (None, _) => "Added",
            (_, None) => "Removed",
            _ => "Changed",
        }
    }
}

// SQL Server prints [database].[schema].[table].[index] with an optional alias.
// Only split outside quoted identifiers (including escaped closing brackets).
fn relation(op: &Operator) -> &str {
    let mut quoted = false;
    let mut chars = op.object.char_indices().peekable();
    let mut dots = 0;
    let mut last = 0;
    let mut end = op.object.len();
    while let Some((i, c)) = chars.next() {
        match c {
            '[' => quoted = true,
            ']' if quoted && chars.next_if(|(_, c)| *c == ']').is_some() => {}
            ']' => quoted = false,
            '.' if !quoted => {
                dots += 1;
                last = i;
            }
            ' ' if !quoted && op.object[i..].starts_with(" AS ") => {
                end = i;
                break;
            }
            _ => {}
        }
    }
    if dots >= 2 && op.name.contains("Index") {
        end = last;
    }
    &op.object[..end]
}

#[derive(Hash, Eq, PartialEq)]
enum Key<'a> {
    Exact(&'a str, &'a str, &'a str),
    Access(&'a str),
    Join,
    Operator(&'a str),
}

fn key(op: &Operator, exact: bool) -> Key<'_> {
    if exact {
        Key::Exact(&op.name, &op.logical, &op.object)
    } else if !op.object.is_empty() {
        Key::Access(relation(op))
    } else if op.logical.contains("Join")
        || matches!(
            op.name.as_str(),
            "Nested Loops" | "Merge Join" | "Hash Match" | "Hash Join"
        ) && op.logical.is_empty()
    {
        Key::Join
    } else {
        Key::Operator(&op.name)
    }
}

fn children(ops: &[Operator]) -> Vec<Vec<usize>> {
    let mut groups = vec![vec![]; ops.len()];
    for (i, op) in ops.iter().enumerate() {
        if let Some(p) = op.parent {
            groups[p].push(i);
        }
    }
    groups
}

pub fn compare(a: &Statement, b: &Statement) -> Vec<Change> {
    let left = &a.operators;
    let right = &b.operators;
    let mut matches = vec![None; left.len()];
    let mut used = vec![false; right.len()];
    let mut uncertain_a = vec![false; left.len()];
    let mut uncertain_b = vec![false; right.len()];
    // Preserve exact matches first. Pair remaining scans/seeks by relation and
    // joins by role. Repeated candidates use traversal order, explicitly marked.
    for exact in [true, false] {
        let mut groups = HashMap::new();
        for (i, op) in left
            .iter()
            .enumerate()
            .filter(|(i, _)| matches[*i].is_none())
        {
            groups
                .entry(key(op, exact))
                .or_insert_with(|| (vec![], vec![]))
                .0
                .push(i);
        }
        for (i, op) in right.iter().enumerate().filter(|(i, _)| !used[*i]) {
            if let Some((_, indices)) = groups.get_mut(&key(op, exact)) {
                indices.push(i);
            }
        }
        for (from, to) in groups.into_values() {
            if !to.is_empty() && (from.len() > 1 || to.len() > 1) {
                for &i in &from {
                    uncertain_a[i] = true;
                }
                for &i in &to {
                    uncertain_b[i] = true;
                }
            }
            for (i, j) in from.into_iter().zip(to) {
                matches[i] = Some(j);
                used[j] = true;
            }
        }
    }
    let inputs_a = children(left);
    let inputs_b = children(right);
    let mut changes = vec![];
    for (i, op) in left.iter().enumerate() {
        let Some(j) = matches[i] else {
            changes.push(Change {
                left: Some(i),
                right: None,
                ambiguous: uncertain_a[i],
                reason: "Only in baseline",
            });
            continue;
        };
        let other = &right[j];
        let reason = if op.name != other.name || op.logical != other.logical {
            "Operator"
        } else if op.object != other.object {
            "Object / index"
        } else if op.parent.map(|p| matches[p]) != other.parent.map(Some) {
            "Parent"
        } else if !inputs_a[i]
            .iter()
            .map(|&n| matches[n])
            .eq(inputs_b[j].iter().copied().map(Some))
        {
            "Inputs / order"
        } else if op.argument != other.argument {
            "Arguments"
        } else if (op.cost, op.subtree, op.estimate, op.actual, op.executes)
            != (
                other.cost,
                other.subtree,
                other.estimate,
                other.actual,
                other.executes,
            )
        {
            "Metrics"
        } else {
            continue;
        };
        changes.push(Change {
            left: Some(i),
            right: Some(j),
            ambiguous: uncertain_a[i] || uncertain_b[j],
            reason,
        });
    }
    for (j, matched) in used.into_iter().enumerate() {
        if !matched {
            changes.push(Change {
                left: None,
                right: Some(j),
                ambiguous: uncertain_b[j],
                reason: "Only in comparison",
            });
        }
    }
    changes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        db::plan::Capture,
        grid::Value::{Null, Number, Text},
    };
    fn plan(rows: &[(i64, &str, &str)]) -> Statement {
        Capture {
            result: 0,
            partial: false,
            names: ["NodeId", "Parent", "PhysicalOp", "Argument", "StmtText"]
                .map(String::from)
                .into(),
            rows: rows
                .iter()
                .enumerate()
                .map(|(i, (parent, name, object))| {
                    vec![
                        Number(i as i64 + 1),
                        Number(*parent),
                        Text((*name).into()),
                        if object.is_empty() {
                            Null
                        } else {
                            Text(format!("OBJECT:({object})"))
                        },
                        Null,
                    ]
                    .into()
                })
                .collect(),
        }
        .statements()
        .remove(0)
    }
    #[test]
    fn identical_plans_and_reordered_join_inputs() {
        let join = (0, "Hash Match", "");
        let orders = (1, "Table Scan", "[dbo].[Orders]");
        let items = (1, "Table Scan", "[dbo].[Items]");
        let a = plan(&[join, orders, items]);
        assert!(compare(&a, &a).is_empty());
        let b = plan(&[join, items, orders]);
        let changes = compare(&a, &b);
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].reason, "Inputs / order");
        assert!(!changes[0].ambiguous);
    }
    #[test]
    fn index_names_with_escaped_brackets_and_aliases_do_not_break_matching() {
        let a = plan(&[(0, "Index Scan", "[Shop].[dbo].[A.]]B].[old.idx] AS [a]")]);
        let b = plan(&[(0, "Index Seek", "[Shop].[dbo].[A.]]B].[new.idx] AS [b]")]);
        let changes = compare(&a, &b);
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].label(), "Changed");
        let c = plan(&[(0, "Index Seek", "[Shop].[dbo].[A.]]B].[ix] AS [b]")]);
        assert_eq!(compare(&b, &c)[0].reason, "Object / index");
        let d = plan(&[(0, "Table Scan", "[Shop].[dbo].[A.]]B] AS [b]")]);
        assert_eq!(compare(&d, &c)[0].label(), "Changed");
    }
    #[test]
    fn logical_join_type_and_available_execution_counts_are_compared() {
        let mut a = plan(&[(0, "Hash Match", "")]);
        let mut b = plan(&[(0, "Hash Match", "")]);
        a.operators[0].logical = "Inner Join".into();
        b.operators[0].logical = "Left Outer Join".into();
        let changes = compare(&a, &b);
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].reason, "Operator");
        b.operators[0].logical.clone_from(&a.operators[0].logical);
        b.operators[0].executes = Some(0.);
        assert_eq!(compare(&a, &b)[0].reason, "Metrics");
    }

    #[test]
    fn repeated_matches_are_flagged_and_never_reuse_an_operator() {
        let a = plan(&[
            (0, "Sort", ""),
            (1, "Index Scan", "[dbo].[A]"),
            (1, "Index Scan", "[dbo].[A]"),
        ]);
        let b = plan(&[
            (0, "Sort", ""),
            (1, "Index Seek", "[dbo].[A]"),
            (1, "Filter", ""),
        ]);
        let changes = compare(&a, &b);
        assert!(
            changes
                .iter()
                .any(|c| c.ambiguous && c.label() == "Changed")
        );
        assert!(
            changes
                .iter()
                .any(|c| c.ambiguous && c.label() == "Removed")
        );
        assert!(changes.iter().any(|c| c.label() == "Added"));
        assert_eq!(changes.iter().filter(|c| c.right == Some(1)).count(), 1);
        assert!(compare(&a, &a).is_empty());
    }
}
