//! Read a single branch on the selected object's metadata connection.
use super::{Client, Kind, METADATA, Object, keys, quote};
use crate::storage::Result;
use mssql_rs::Row;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Section {
    Keys,
    Indexes,
    Triggers,
}

impl Section {
    pub fn supports(self, kind: Kind) -> bool {
        kind == Kind::Table || (kind == Kind::View && self != Self::Keys)
    }

    pub async fn read(self, client: &mut Client, object: &Object) -> Result<Vec<String>> {
        if !self.supports(object.kind) {
            return Err("Select a supported object.".into());
        }
        let query = match self {
            Self::Keys => return Ok(visible(keys(client, object).await?)),
            Self::Indexes => INDEXES,
            Self::Triggers => TRIGGERS,
        };
        let name = format!("{}.{}", quote(&object.schema), quote(&object.name));
        let kind = if object.kind == Kind::Table { "U" } else { "V" };
        let rows = client
            .query(query, &[&name, &kind])
            .await
            .map_err(|_| "Cannot read metadata. Check permissions and refresh Objects.")?
            .into_first_result();
        let entries = rows
            .iter()
            .map(|row| match self {
                Self::Indexes => index(row),
                Self::Triggers => trigger(row),
                Self::Keys => unreachable!(),
            })
            .collect::<Result<_>>()?;
        Ok(visible(entries))
    }
}

pub const SKIPPED: &str = "Skipped entries with control characters in names.";

// The terminal cannot show control characters, so an entry with one would
// look like a different name. Skip only that entry, never the whole list.
fn visible(entries: Vec<String>) -> Vec<String> {
    let total = entries.len();
    let mut shown: Vec<_> = entries
        .into_iter()
        .filter(|e| !e.split('\n').any(|line| line.chars().any(char::is_control)))
        .collect();
    if shown.len() < total {
        shown.push(SKIPPED.into());
    }
    shown
}

const INDEXES: &str = r#"
DECLARE @id int = OBJECT_ID(@P1, @P2);
IF @id IS NULL THROW 50000, 'Object unavailable', 1;
SELECT i.name, i.type_desc, i.is_disabled, i.is_primary_key, i.is_unique_constraint,
       i.is_unique, i.has_filter, i.filter_definition, cols.keys_list, cols.include_list, cols.other_list
FROM sys.indexes i
LEFT JOIN (
    SELECT ic.index_id, STRING_AGG(CASE WHEN ic.key_ordinal>0 THEN
               CONVERT(nvarchar(max),QUOTENAME(c.name)) +
               CASE WHEN ix.type NOT IN (1,2) THEN N''
                    WHEN ic.is_descending_key=1 THEN N' DESC' ELSE N' ASC' END END, N', ')
               WITHIN GROUP (ORDER BY ic.key_ordinal, ic.index_column_id) AS keys_list,
           STRING_AGG(CASE WHEN ic.is_included_column=1 AND ix.type IN (1,2)
               THEN CONVERT(nvarchar(max),QUOTENAME(c.name)) END, N', ')
               WITHIN GROUP (ORDER BY ic.key_ordinal, ic.index_column_id) AS include_list,
           STRING_AGG(CASE WHEN ic.key_ordinal=0 AND (ic.is_included_column=0 OR ix.type NOT IN (1,2))
               THEN CONVERT(nvarchar(max),QUOTENAME(c.name)) END, N', ')
               WITHIN GROUP (ORDER BY ic.key_ordinal, ic.index_column_id) AS other_list
    FROM sys.index_columns ic
    JOIN sys.indexes ix ON ix.object_id=ic.object_id AND ix.index_id=ic.index_id
    JOIN sys.columns c ON c.object_id=ic.object_id AND c.column_id=ic.column_id
    WHERE ic.object_id=@id
    GROUP BY ic.index_id
) cols ON cols.index_id=i.index_id
WHERE i.object_id=@id AND i.index_id>0 AND i.is_hypothetical=0
ORDER BY i.index_id;"#;

const TRIGGERS: &str = r#"
DECLARE @id int = OBJECT_ID(@P1, @P2);
IF @id IS NULL THROW 50000, 'Object unavailable', 1;
SELECT t.name, t.is_disabled, t.is_instead_of_trigger, t.is_not_for_replication,
       (SELECT STRING_AGG(e.type_desc, N', ') WITHIN GROUP (ORDER BY e.type_desc)
        FROM sys.trigger_events e WHERE e.object_id=t.object_id)
FROM sys.triggers t
WHERE t.parent_class=1 AND t.parent_id=@id AND t.is_ms_shipped=0
ORDER BY t.name;"#;

fn flag(row: &Row, i: usize) -> Result<bool> {
    row.get::<bool, _>(i).ok_or(METADATA.into())
}

fn name(row: &Row) -> Result<String> {
    row.get::<&str, _>(0).map(quote).ok_or(METADATA.into())
}

fn index(row: &Row) -> Result<String> {
    let kind = row.get::<&str, _>(1).ok_or(METADATA)?.replace('_', " ");
    let status = if flag(row, 2)? { "Disabled" } else { "Enabled" };
    let constraint = if flag(row, 3)? {
        " · PRIMARY KEY"
    } else if flag(row, 4)? {
        " · UNIQUE constraint"
    } else if flag(row, 5)? {
        " · UNIQUE"
    } else {
        ""
    };
    let mut lines = vec![name(row)?, format!("  {kind}{constraint} · {status}")];
    for (i, label) in [(8, "Keys"), (9, "Include"), (10, "Columns")] {
        if let Some(cols) = row.get::<&str, _>(i) {
            lines.push(format!("  {label}  {cols}"));
        }
    }
    if flag(row, 6)? {
        let filter = row.get::<&str, _>(7).unwrap_or("(not visible)");
        lines.push(format!("  Filter  {filter}"));
    }
    Ok(lines.join("\n"))
}

fn trigger(row: &Row) -> Result<String> {
    let status = if flag(row, 1)? { "Disabled" } else { "Enabled" };
    let timing = if flag(row, 2)? { "INSTEAD OF" } else { "AFTER" };
    let replication = if flag(row, 3)? {
        " · NOT FOR REPLICATION"
    } else {
        ""
    };
    let events = row.get::<&str, _>(4).unwrap_or("(events not visible)");
    Ok(format!(
        "{}\n  {timing} {events} · {status}{replication}",
        name(row)?
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_name_with_control_characters_skips_only_its_entry() {
        let entries = vec![
            "[PK_Users]\n  CLUSTERED · PRIMARY KEY · Enabled".to_string(),
            "[IX\tName]\n  NONCLUSTERED · Enabled".to_string(),
            "FK  [FK_Orders]  [UserId] → [dbo].[Users].[Id\t2]".to_string(),
            "UQ  [UQ_Email]  [Email]".to_string(),
        ];
        assert_eq!(
            visible(entries),
            [
                "[PK_Users]\n  CLUSTERED · PRIMARY KEY · Enabled",
                "UQ  [UQ_Email]  [Email]",
                SKIPPED
            ]
        );
        assert_eq!(visible(vec!["[IX_Clean]".into()]), ["[IX_Clean]"]);
        assert!(visible(vec![]).is_empty());
    }
}
