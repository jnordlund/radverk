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
            Self::Keys => return keys(client, object).await,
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
        self.entries(&rows)
    }

    pub(super) fn entries(self, rows: &[Row]) -> Result<Vec<String>> {
        // Check identifiers before adding display line breaks. The SQL-built
        // column lists and FK target contain only names and fixed punctuation.
        let identifiers: &[usize] = match self {
            Self::Keys => &[1, 3, 4],
            Self::Indexes => &[0, 8, 9, 10],
            Self::Triggers => &[0],
        };
        let mut shown = Vec::new();
        for row in rows {
            if identifiers
                .iter()
                .filter_map(|&i| row.get::<&str, _>(i))
                .any(|name| name.chars().any(char::is_control))
            {
                continue;
            }
            shown.push(match self {
                Self::Keys => key(row)?,
                Self::Indexes => index(row)?,
                Self::Triggers => trigger(row)?,
            });
        }
        if shown.len() < rows.len() {
            shown.push(SKIPPED.into());
        }
        Ok(shown)
    }
}

pub const SKIPPED: &str = "Skipped entries with control characters in names.";

fn key(row: &Row) -> Result<String> {
    let kind = row.get::<&str, _>(0).ok_or(METADATA)?.trim();
    let name = row.get::<&str, _>(1).ok_or(METADATA)?;
    let column = row.get::<&str, _>(3).ok_or(METADATA)?;
    let reference = if kind == "F" {
        format!(" → {}", row.get::<&str, _>(4).unwrap_or("(not visible)"))
    } else {
        String::new()
    };
    let label = if kind == "F" { "FK" } else { kind };
    Ok(format!(
        "{label}  {}  {}{reference}",
        quote(name),
        quote(column)
    ))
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

    use mssql_rs::ColumnValues::{self, Bit, Null, String as Sql};
    use mssql_tds::datatypes::sql_string::SqlString;

    fn sql(value: &str) -> ColumnValues {
        Sql(SqlString::from_utf8_string(value.into()))
    }

    #[test]
    fn only_keys_with_invalid_identifiers_are_skipped() {
        let fk = |name, column, target| {
            Row::from_tds(
                &[],
                vec![sql("F "), sql(name), Null, sql(column), sql(target)],
            )
        };
        let rows = [
            fk("FK\nOrders", "Id", "[dbo].[Users].[Id]"),
            fk("FK_Orders", "Id", "[dbo].[Users].[Id]"),
            fk("FK_Orders", "I\td", "[dbo].[Users].[Id]"),
            fk("FK_Orders", "Id", "[dbo].[Users].[I\nd]"),
        ];
        assert_eq!(
            Section::Keys.entries(&rows).unwrap(),
            ["FK  [FK_Orders]  [Id] → [dbo].[Users].[Id]", SKIPPED]
        );
    }

    #[test]
    fn index_filter_whitespace_is_not_part_of_an_identifier() {
        let row = |name, keys, include, other| {
            Row::from_tds(
                &[],
                vec![
                    sql(name),
                    sql("NONCLUSTERED"),
                    Bit(false),
                    Bit(false),
                    Bit(false),
                    Bit(false),
                    Bit(true),
                    sql("[Id]\t>\r\n0"),
                    sql(keys),
                    include,
                    other,
                ],
            )
        };
        let rows = [
            row("IX\nId", "[Id]", Null, Null),
            row("IX_Id", "[I\nd]", Null, Null),
            row("IX_Id", "[Id]", sql("[X\tY]"), Null),
            row("IX_Id", "[Id]", Null, sql("[X\rY]")),
            row("IX_Id", "[Id]", Null, Null),
        ];
        assert_eq!(
            Section::Indexes.entries(&rows).unwrap(),
            [
                "[IX_Id]\n  NONCLUSTERED · Enabled\n  Keys  [Id]\n  Filter  [Id]\t>\r\n0",
                SKIPPED
            ]
        );
    }

    #[test]
    fn trigger_name_newlines_are_not_display_breaks() {
        let trigger = |name| {
            Row::from_tds(
                &[],
                vec![sql(name), Bit(false), Bit(false), Bit(false), sql("UPDATE")],
            )
        };
        assert_eq!(
            Section::Triggers.entries(&[trigger("T\nX")]).unwrap(),
            [SKIPPED]
        );
        assert_eq!(
            Section::Triggers.entries(&[trigger("TX")]).unwrap(),
            ["[TX]\n  AFTER UPDATE · Enabled"]
        );
        assert!(Section::Triggers.entries(&[]).unwrap().is_empty());
    }
}
