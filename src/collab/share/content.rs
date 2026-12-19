use crate::{
    app::{App, Tab},
    demo,
    editor::Editor,
    grid::Value,
};
use radverk::db::{self, execution::Mode};
use std::{fmt::Write, ops::Range};

use super::LIMIT;

// Normalize the payload itself, so no invisible terminal commands, tabs or
// directional overrides can be sent behind a different visible representation.
fn visible(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '\n' => out.push(c),
            '\t' => out.push_str("    "),
            '\u{061c}'
            | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{feff}' => out.extend(c.escape_unicode()),
            _ if c.is_control() => out.extend(c.escape_unicode()),
            _ => out.push(c),
        }
    }
    out
}

pub(super) fn selection(editor: &Editor) -> Option<(String, String)> {
    let range = editor.range();
    if range.is_empty() || range.len() > LIMIT {
        return None;
    }
    let text = editor.text();
    let raw: String = text.chars().skip(range.start).take(range.len()).collect();
    if raw.trim().is_empty() {
        return None;
    }
    Some((
        format!("Selected SQL (masked)\n{}", visible(&masked(&text, range))),
        format!("Selected SQL\n{}", visible(&raw)),
    ))
}

// Scan from the beginning so a selection starting *inside* a literal or
// comment is masked too. Only emit characters from within the selection.
fn masked(text: &str, range: Range<usize>) -> String {
    let mut out = String::new();
    let mut chars = text.chars().take(range.end).enumerate().peekable();
    while let Some((i, c)) = chars.next() {
        let mut eat = |ch| chars.next_if(|&(_, next)| next == ch).is_some();
        match c {
            '-' if eat('-') => while chars.next_if(|&(_, v)| v != '\n').is_some() {},
            '/' if eat('*') => {
                let mut depth = 1;
                while let Some((_, v)) = chars.next() {
                    if v == '/' && chars.next_if(|&(_, x)| x == '*').is_some() {
                        depth += 1;
                    } else if v == '*' && chars.next_if(|&(_, x)| x == '/').is_some() {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                }
            }
            '\'' | '"' | '[' => {
                let end = if c == '[' { ']' } else { c };
                while let Some((_, v)) = chars.next() {
                    if v == end && chars.next_if(|&(_, x)| x == end).is_none() {
                        break;
                    }
                }
            }
            '0'..='9' => {
                // Includes 0x... binary data, decimal and exponent forms.
                while chars
                    .next_if(|&(_, v)| v.is_ascii_alphanumeric() || v == '.')
                    .is_some()
                {}
            }
            _ => {
                if i >= range.start {
                    out.push(c);
                }
                continue;
            }
        }
        if chars.peek().map_or(range.end, |&(end, _)| end) > range.start {
            out.push('?');
        }
    }
    out
}

pub(super) fn schema(app: &App) -> Option<String> {
    let tab = app.tab();
    if app.target != tab.target || app.databases.is_some() {
        return None;
    }
    let mut out;
    if app.live() {
        let source = app.sources.get(tab.target)?;
        if source.retired
            || tab
                .query
                .database
                .as_ref()
                .is_some_and(|db| db != &source.profile.database)
        {
            return None;
        }
        let obj = source.object(app.table)?;
        out = format!(
            "{:?} {}.{}",
            obj.kind,
            db::quote(&obj.schema),
            db::quote(&obj.name)
        );
        for (name, ty) in &obj.columns {
            write!(out, "\n  {} {ty}", db::quote(name)).unwrap();
            if out.len() > LIMIT {
                break;
            }
        }
    } else {
        out = format!("Demo table [dbo].[{}]", demo::TABLES.get(app.table)?);
        for col in demo::schema(app.table) {
            write!(out, "\n  [{}] {}", col.name, col.kind).unwrap();
        }
    }
    Some(visible(&out))
}

pub(super) fn plan(tab: &Tab) -> Option<String> {
    if !tab.has_plan() {
        return None;
    }
    let label = if tab.query.mode == Mode::Estimate {
        "Estimated"
    } else {
        "Actual"
    };
    let mut out = String::new();
    for (i, grid) in tab.query.sets.iter().enumerate() {
        let grid = if i == tab.query.current {
            &tab.grid
        } else {
            grid
        };
        if !db::plan::is_plan(&grid.cols) || grid.rows.is_empty() {
            continue;
        }
        // Profiling returns ordinary result sets too. Require the plan columns
        // and never use the plan viewer's fallback to raw statement text.
        let index = |name| grid.cols.iter().position(|c| c.name == name);
        let [
            Some(stmt),
            Some(node),
            Some(parent),
            Some(physical),
            Some(estimate),
            Some(kind),
        ] = [
            "StmtId",
            "NodeId",
            "Parent",
            "PhysicalOp",
            "EstimateRows",
            "Type",
        ]
        .map(index)
        else {
            continue;
        };
        let actual = index("Rows");
        let cost = index("TotalSubtreeCost");
        let start = out.len();
        for row in &grid.rows {
            if !matches!(row.get(kind), Some(Value::Text(t)) if t.trim() == "PLAN_ROW") {
                continue;
            }
            let Some(Value::Text(op)) = row.get(physical) else {
                continue;
            };
            if op.is_empty()
                || op.len() > 80
                || !op.chars().all(|c| c.is_ascii_alphabetic() || c == ' ')
            {
                continue;
            }
            let number = |j: usize| row.get(j).filter(|v| v.is_numeric()).map(Value::raw);
            let (Some(stmt), Some(node), Some(parent)) =
                (number(stmt), number(node), number(parent))
            else {
                continue;
            };
            if start == out.len() {
                let partial = if grid.partial { " (partial)" } else { "" };
                if start > 0 {
                    out.push_str("\n\n");
                }
                write!(out, "{label} plan summary{partial}\nStmt Node Parent Operator | est. rows | actual rows | subtree cost").unwrap();
            }
            let estimate = number(estimate).unwrap_or_else(|| "-".into());
            let actual = actual.and_then(number).unwrap_or_else(|| "-".into());
            let cost = cost.and_then(number).unwrap_or_else(|| "-".into());
            write!(
                out,
                "\n{stmt} {node} {parent} {op} | {estimate} | {actual} | {cost}"
            )
            .unwrap();
            if out.len() > LIMIT {
                return Some(out);
            }
        }
    }
    (!out.is_empty()).then_some(out)
}
