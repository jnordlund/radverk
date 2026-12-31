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
pub(super) fn visible(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '\n' => out.push(c),
            '\t' => out.push_str("    "),
            _ if c.is_control() || crate::collab::proposal::hidden(c) => {
                out.extend(c.escape_unicode())
            }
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
pub(in crate::collab) fn masked(text: &str, range: Range<usize>) -> String {
    let mut out = String::new();
    let mut chars = text.chars().take(range.end).enumerate().peekable();
    while let Some((i, c)) = chars.next() {
        let mut eat = |ch| chars.next_if(|&(_, next)| next == ch).is_some();
        match c {
            '-' if eat('-') => {
                // Leave the entire CRLF visible, but a bare CR must not
                // expose the rest of a comment.
                let mut cr = false;
                while let Some((_, v)) = chars.next_if(|&(_, v)| v != '\n') {
                    cr = v == '\r';
                }
                if let Some(&(end, '\n')) = chars.peek()
                    && cr
                    && end > range.start
                {
                    if end - 1 > range.start {
                        out.push('?');
                    }
                    out.push('\r');
                    continue;
                }
            }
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
                // Consume an unquoted identifier even when the selection starts at a digit in it.
                if c.is_alphabetic() || c == '_' {
                    while let Some((j, ch)) = chars.next_if(|&(_, ch)| {
                        ch.is_alphanumeric() || matches!(ch, '_' | '$' | '#' | '@')
                    }) {
                        if j >= range.start {
                            out.push(ch);
                        }
                    }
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

pub(in crate::collab) fn plan(tab: &Tab) -> Option<String> {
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

// Serialize by position so duplicate column names and SQL NULL survive.
pub(super) fn cells(app: &App) -> Option<String> {
    let tab = app.tab();
    let grid = &tab.grid;
    if grid.messages
        || grid.visible.is_empty()
        || tab.query.stats.is_some()
        || tab.has_plan()
        || tab.query.run.is_some()
        || tab.job.is_some()
        || tab.read.is_some()
    {
        return None;
    }
    let (rows, cols) = grid.selection();
    if rows.clone().count().saturating_mul(cols.len()) > 100 {
        return None;
    }
    let mut budget = LIMIT;
    let headers: Vec<_> = cols.iter().map(|&i| &grid.cols[i].name).collect();
    let mut data = Vec::new();
    for index in rows {
        let row = grid.rows.get(*grid.visible.get(index)?)?;
        let mut values = Vec::new();
        for &col in &cols {
            let value = row.get(col)?;
            if let Some(s) = value.stored_text() {
                budget = budget.checked_sub(s.len())?;
            }
            values.push((value != &Value::Null).then(|| value.raw()));
        }
        data.push(values);
    }
    let sample = serde_json::json!({"columns":headers, "rows":data, "simulated":!app.live(), "partial":grid.partial});
    // Keep hidden characters visible in the preview using valid JSON escapes.
    let mut out = String::from("Selected result cells (unmasked)\n");
    for c in sample.to_string().chars() {
        if c.is_control() || crate::collab::proposal::hidden(c) {
            for unit in c.encode_utf16(&mut [0; 2]) {
                write!(out, "\\u{unit:04x}").unwrap();
            }
        } else {
            out.push(c);
        }
    }
    Some(out)
}

pub(super) fn connection(app: &App) -> Option<String> {
    let tab = app.tab();
    if !app.live() {
        return Some(format!(
            "Simulated connection · {} / Demo",
            app.environment(tab.target)
        ));
    }
    let source = app.sources.get(tab.target).filter(|s| !s.retired)?;
    let profile = &source.profile;
    let database = tab.query.database.as_ref().unwrap_or(&profile.database);
    Some(visible(&format!(
        "Tab connection\nProfile: {}\nEnvironment: {}\nDatabase: {}\nTransaction open: {}",
        profile.name, profile.environment, database, tab.query.transaction
    )))
}

pub(super) fn profiles(app: &App) -> Option<String> {
    let mut out = String::new();
    for source in app.sources.iter().filter(|s| !s.retired) {
        if out.is_empty() {
            out.push_str("Loaded profile names");
        }
        write!(out, "\n{}", db::quote(&source.profile.name)).unwrap();
        if out.len() > LIMIT {
            return None;
        }
    }
    (!out.is_empty()).then(|| visible(&out))
}

pub(super) fn databases(app: &App) -> Option<String> {
    let dbs = app.databases.as_ref()?;
    if app.target != app.tab().target
        || app.sources.get(app.target)?.retired
        || dbs.entries.is_empty()
    {
        return None;
    }
    let mut out = String::from("Loaded database names");
    for db in &dbs.entries {
        write!(out, "\n{}", db::quote(&db.name)).unwrap();
        if out.len() > LIMIT {
            return None;
        }
    }
    Some(visible(&out))
}

pub(in crate::collab) fn messages(app: &App) -> Option<String> {
    let tab = app.tab();
    let mut out = String::new();
    for error in &app.syntax.errors {
        writeln!(
            out,
            "Syntax {}:{} · {}",
            error.line, error.column, error.message
        )
        .unwrap();
        if out.len() > LIMIT {
            return Some(visible(&out));
        }
    }
    if let Some(error) = tab.cell.read_error {
        writeln!(out, "Preview · {error}").unwrap();
    }
    if let Some(Err(error)) = &tab.cell.last_update {
        writeln!(out, "Update · {}", error.message()).unwrap();
    }
    append_run(&mut out, tab);
    diagnostics(out)
}

// Automatic reads must not mix a completed run with unbound diagnostics
// from the global syntax checker or a separate preview/update operation.
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(in crate::collab) fn run_messages(tab: &Tab) -> Option<String> {
    let mut out = String::new();
    append_run(&mut out, tab);
    diagnostics(out)
}

fn append_run(out: &mut String, tab: &Tab) {
    // Never use the rendered Messages pane: it also contains the submitted SQL.
    let messages = tab.query.diagnostics();
    if tab.query.run.is_none() && !messages.trim().is_empty() {
        let stale = if !tab.editor_changed_since_run() {
            ""
        } else {
            " · editor changed since run"
        };
        writeln!(out, "Last run · {}{stale}", tab.status).unwrap();
        out.push_str(messages);
    }
}

fn diagnostics(out: String) -> Option<String> {
    (!out.is_empty()).then(|| {
        format!(
            "Errors and messages (unmasked)\n{}",
            visible(out.trim_end())
        )
    })
}

pub(in crate::collab) fn history(app: &App) -> Option<(String, String)> {
    history_entries(app.history.iter().filter(|e| e.matches_tab(app)))
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(in crate::collab) fn session_history(app: &App) -> Option<(String, String)> {
    let fingerprint = if app.live() {
        Some(radverk::agent::policy::target(&app.sources.get(app.tab().target)?.profile).ok()?)
    } else {
        None
    };
    history_entries(
        app.history
            .iter()
            .filter(|e| e.matches_tab(app) && e.fingerprint == fingerprint),
    )
}

fn history_entries<'a>(
    entries: impl Iterator<Item = &'a crate::history::Entry>,
) -> Option<(String, String)> {
    let mut entries = entries.take(5).peekable();
    entries.peek()?;
    let mut safe = String::from("Recent queries (masked) · newest first");
    let mut raw = String::from("Recent queries (unmasked) · newest first");
    let mut remaining = LIMIT;
    for entry in entries {
        let time = entry
            .elapsed_ms
            .map(|ms| format!(" · {ms} ms"))
            .unwrap_or_default();
        let heading = format!(
            "\n\n{} · {}{time}\n",
            entry.started(),
            visible(&entry.outcome)
        );
        safe.push_str(&heading);
        raw.push_str(&heading);
        // Keep the preview bounded even with multi-megabyte history entries.
        if entry.sql.len() > remaining {
            safe.push_str("[SQL omitted: size limit]");
            raw.push_str("[SQL omitted: size limit]");
            continue;
        }
        remaining -= entry.sql.len();
        safe.push_str(&visible(&masked(&entry.sql, 0..entry.sql.chars().count())));
        raw.push_str(&visible(&entry.sql));
    }
    Some((safe, raw))
}
