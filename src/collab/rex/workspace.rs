//! Freeze only the requested portion of the current tab. Never feed an
//! editor buffer, credentials or a TUI database handle into the SQL runner.
use super::access::{CONNECTION, EDIT, Grant, HISTORY, MESSAGES, PLAN, RESULTS, SELECTION, SQL};
use crate::{
    app::App,
    collab::{Edit, Reply, share::content},
    grid::Value as Cell,
};
use serde_json::json;

const LIMIT: usize = 64 * 1024;
const LARGE: &str = "context_too_large";

pub(super) const METHODS: &[(&str, u16)] = &[
    ("current_sql", SQL),
    ("selection", SELECTION),
    ("replace", EDIT | SQL),
    ("results", RESULTS),
    ("messages", MESSAGES),
    ("history", HISTORY),
    ("connection", CONNECTION),
    ("plan", PLAN),
];

pub(super) fn right(name: &str) -> Option<u16> {
    METHODS
        .iter()
        .find(|(method, _)| *method == name)
        .map(|&(_, bit)| bit)
}

// Only the latest successful SQL read may authorize a replacement. A missing
// selection never falls back to replacing the entire document.
pub(super) fn prepare_edit(
    app: &App,
    client: usize,
    name: &str,
    data: &mut serde_json::Value,
) -> Option<Edit> {
    if app.dialog.is_some() || app.too_small {
        return None;
    }
    let mut edit = match name {
        "selection" => Edit::new(client, &app.sources, app.tab())?,
        "current_sql" => Edit::whole(client, &app.sources, app.tab())?,
        _ => return None,
    };
    if data["masked"] == true && data["text"].as_str()?.contains('?') {
        let editor = &app.tab().editor;
        let original = if name == "selection" {
            editor.selected()?
        } else {
            editor.file_text()
        };
        edit.redacted = data["text"] != original;
    }
    data["edit_id"] = json!(edit.issue_id());
    if data.to_string().len() > LIMIT {
        data.as_object_mut()?.remove("edit_id");
        return None;
    }
    Some(edit)
}

pub(super) fn matches_run(tab: &crate::app::Tab, grant: &Grant, name: &str) -> bool {
    if tab.query.run.is_some()
        || tab.job.is_some()
        || tab.read.is_some()
        || tab.cell.pending.is_some()
    {
        return false;
    }
    if let Some(profile) = grant.scope.profile() {
        let count = if tab.preview { 1 } else { tab.query.sets.len() };
        use radverk::db::execution::Outcome;
        let finished = matches!(tab.query.outcome, Some(Outcome::Complete))
            || (name == "messages" && matches!(tab.query.outcome, Some(Outcome::Failed)));
        if !finished
            || (!tab.preview && tab.query.document.is_none())
            || !tab
                .query
                .origin
                .as_ref()
                .is_some_and(|o| o.matches(profile, count))
            || (name == "results" && tab.query.current >= count)
        {
            return false;
        }
    }
    true
}

pub(super) fn read(app: &App, grant: &Grant, name: &str) -> Reply {
    let tab = app.tab();
    if super::access::Scope::current(&app.sources, tab).as_ref() != Some(&grant.scope) {
        return Err("not_shared");
    }
    if tab.restoring.is_some() {
        return Err("busy");
    }
    if matches!(name, "results" | "messages" | "plan") && !matches_run(tab, grant, name) {
        return Err("unavailable");
    }
    let value = match name {
        "selection" => {
            let mut text = crate::collab::selected_sql(&tab.editor)?;
            if grant.mask && !text.is_empty() {
                // The editor counts each line break once. Mask against the
                // original file so a read/edit round trip retains mixed endings.
                let sql = tab.editor.file_text();
                let (start, _) = tab.editor.selection_bounds().ok_or("unavailable")?;
                let prefix = sql
                    .split_inclusive('\n')
                    .take(start.row)
                    .map(|line| line.chars().count())
                    .sum::<usize>()
                    + start.col;
                text = content::masked(&sql, prefix..prefix + text.chars().count());
            }
            json!({"text":text,"masked":grant.mask})
        }
        "current_sql" => {
            let sql = tab.editor.file_text();
            if sql.len() > LIMIT {
                return Err(LARGE);
            }
            let text = if grant.mask {
                content::masked(&sql, 0..sql.chars().count())
            } else {
                sql
            };
            json!({"text":text,"masked":grant.mask})
        }
        "connection" => match grant.scope.profile() {
            Some(p) => {
                json!({"profile":p.name,"database":p.database,"environment":p.environment,"transaction":tab.query.transaction})
            }
            None => json!({"simulated":true,"database":"Demo"}),
        },
        "results" => results(app)?,
        "history" => {
            let text = content::session_history(app)
                .map(|(masked, raw)| if grant.mask { masked } else { raw });
            json!({"text":text.unwrap_or_default(),"masked":grant.mask})
        }
        "messages" => {
            json!({"text":content::run_messages(tab).unwrap_or_default(),"editor_changed":tab.editor_changed_since_run()})
        }
        "plan" => {
            json!({"text":content::plan(tab).unwrap_or_default(),"editor_changed":tab.editor_changed_since_run()})
        }
        _ => return Err("unavailable"),
    };
    if value.to_string().len() > LIMIT {
        return Err(LARGE);
    }
    Ok(value)
}

fn results(app: &App) -> Reply {
    let tab = app.tab();
    let grid = &tab.grid;
    if tab.status == crate::app::Status::Unsupported
        || tab.query.stats.is_some()
        || tab.has_plan()
        || grid.cols.is_empty()
    {
        return Err("unavailable");
    }
    let order = grid.order();
    let columns: Vec<_> = order.iter().map(|&i| &grid.cols[i].name).collect();
    let mut budget = LIMIT
        .checked_sub(serde_json::to_vec(&columns).unwrap().len() + 256)
        .ok_or(LARGE)?;
    let mut rows = vec![];
    for &index in grid.visible.iter().take(100) {
        let row = grid.rows.get(index).ok_or("unavailable")?;
        let mut values = vec![];
        let mut left = budget;
        for &i in &order {
            let cell = row.get(i).ok_or("unavailable")?;
            if matches!(cell,Cell::Text(s) if s.len()>left) {
                break;
            }
            let value = (cell != &Cell::Null).then(|| cell.raw());
            let Some(rest) = left.checked_sub(serde_json::to_vec(&value).unwrap().len() + 1) else {
                break;
            };
            left = rest;
            values.push(value);
        }
        if values.len() != columns.len() || left < 3 {
            if rows.is_empty() {
                return Err(LARGE);
            }
            break;
        }
        budget = left - 3;
        rows.push(values);
    }
    let partial = grid.partial || rows.len() < grid.visible.len();
    Ok(
        json!({"columns":columns,"rows":rows,"partial":partial,"simulated":!app.live(),
        "editor_changed":tab.editor_changed_since_run()}),
    )
}

#[cfg(test)]
mod tests;
