//! Read only the DacFx difference report, never a script or module body.
use super::{Error, Output, Result, policy};
use crate::{
    db::provision::compare::{Change, report},
    storage::Profile,
};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

pub fn run(
    source: &Profile,
    database: Option<&str>,
    target: &Profile,
    budget: usize,
    stop: &CancellationToken,
) -> Result<Output> {
    // Check both grants before retrieving either credential or disclosing a target.
    policy::check(source, database, false)?;
    policy::check(target, None, false)?;
    let pair = crate::db::provision::HelperProfile::pair([source, target])
        .map_err(|message| Error::new("comparison_failed", message.guidance()))?;
    let secrets = [
        policy::authorize(source, database, false)?,
        policy::authorize(target, None, false)?,
    ];
    if stop.is_cancelled() {
        return Err(Error::new("cancelled", "Comparison cancelled."));
    }
    let changes = report(pair, secrets, stop).map_err(|e| match e {
        crate::storage::Error::ComparisonCancelled => {
            Error::new("cancelled", "Comparison cancelled.")
        }
        crate::storage::Error::Timeout(_) => Error::new("timeout", "Comparison timed out."),
        crate::storage::Error::ViewDefinitionRequired => {
            Error::new("permission_denied", e.message())
        }
        _ => Error::new(
            "comparison_failed",
            "Check the DacFx helper, SQL logins and VIEW DEFINITION on both databases.",
        ),
    })?;
    policy::check(source, database, false)?;
    policy::check(target, None, false)?;
    summarize(changes, budget)
}

// DacFx actions describe the changes needed on the target to match the source.
// Drop an entire item if it would not fit. Never report equality for a truncated diff.
fn summarize(changes: Vec<Change>, budget: usize) -> Result<Output> {
    let mut data = json!({"equal":changes.is_empty(),"total":changes.len(),"changes":[]});
    let mut remaining = budget
        .checked_sub(data.to_string().len())
        .ok_or(Error::new(
            "invalid_input",
            "Increase the comparison budget.",
        ))?;
    let mut items = Vec::new();
    let mut partial = false;
    for change in changes {
        let action = match change.action.as_str() {
            "Add" => "add",
            "Delete" => "remove",
            "Change" => "change",
            _ => {
                return Err(Error::new(
                    "comparison_failed",
                    "Unexpected comparison action.",
                ));
            }
        };
        let item = json!({"action":action,"kind":change.kind,"name":change.name});
        let Some(left) =
            remaining.checked_sub(item.to_string().len() + usize::from(!items.is_empty()))
        else {
            partial = true;
            break;
        };
        remaining = left;
        items.push(item);
    }
    data["changes"] = Value::Array(items);
    Ok(Output { data, partial })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn changes() -> Vec<Change> {
        ["Add", "Delete", "Change"]
            .map(|action| Change {
                action: action.into(),
                kind: "Column".into(),
                name: "[Å].[x]".into(),
                included: true,
                selectable: false,
            })
            .into()
    }
    #[test]
    fn report_preserves_direction_and_budget() {
        let all = summarize(changes(), 4096).unwrap();
        assert_eq!(all.data["changes"][0]["action"], "add");
        assert_eq!(all.data["changes"][1]["action"], "remove");
        assert_eq!(all.data["changes"][2]["action"], "change");
        let truncated = summarize(changes(), all.data.to_string().len() - 1).unwrap();
        assert!(truncated.partial);
        assert_eq!(truncated.data["total"], 3);
        assert_eq!(truncated.data["changes"].as_array().unwrap().len(), 2);
        assert_eq!(truncated.data["equal"], false);
        assert_eq!(summarize(vec![], 64).unwrap().data["equal"], true);
    }
}
