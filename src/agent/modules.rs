//! Live, read-only module inspection. SQL Server controls definition visibility.
//! Source text never enters the shared metadata cache.
use super::{Error, Output, Result, metadata};
use crate::db::{Object, quote};
use mssql_rs::{Client, Row};
use serde_json::{Value, json};

pub enum Request<'a> {
    Definition {
        name: &'a str,
        budget: usize,
    },
    Search {
        term: &'a str,
        snippets: bool,
        budget: usize,
    },
    Dependencies {
        name: &'a str,
        budget: usize,
    },
}

const READ_ERROR: Error = Error::new("server_error", "Cannot read object metadata.");
const NOT_FOUND: Error = Error::new("not_found", "Object not found or not visible.");

// The catalog tree omits DML triggers. Resolve schema-scoped modules (including
// triggers) and tables here, using the database's own identifier collation.
// An SC collation keeps LEFT/SUBSTRING from splitting UTF-16 surrogate pairs.
const LOOKUP: &str = r#"
SELECT TOP (2) s.name, o.name, RTRIM(o.type), o.object_id,
       CASE WHEN @P3 > 0 THEN LEFT(m.definition COLLATE Latin1_General_100_CI_AS_SC, @P3) END
FROM sys.objects o JOIN sys.schemas s ON o.schema_id=s.schema_id
LEFT JOIN sys.sql_modules m ON m.object_id=o.object_id
WHERE o.is_ms_shipped=0 AND o.type IN ('U','V','P','PC','FN','IF','TF','FS','FT','TR','TA')
  AND o.name=@P1 AND (DATALENGTH(@P2)=0 OR s.name=@P2);"#;

// CHARINDEX treats wildcards literally. Only matching objects have names in
// this result. A single NULL marker reports incomplete definition coverage.
const SEARCH: &str = r#"
WITH modules AS (
    SELECT s.name AS schema_name, o.name, RTRIM(o.type) AS kind,
           m.definition COLLATE Latin1_General_100_CI_AS_SC AS source_text
    FROM sys.sql_modules m JOIN sys.objects o ON o.object_id=m.object_id
    JOIN sys.schemas s ON s.schema_id=o.schema_id
    WHERE o.is_ms_shipped=0 AND o.type IN ('V','P','FN','IF','TF','TR')
)
SELECT * FROM (
    SELECT TOP (@P3) schema_name, name, kind,
           CASE WHEN @P2=1 THEN SUBSTRING(source_text,
               CASE WHEN pos>64 THEN pos-64 ELSE 1 END, 256) END AS snippet
    FROM modules CROSS APPLY (VALUES (CHARINDEX(@P1, source_text))) hit(pos)
    WHERE pos>0
    ORDER BY schema_name, name
) hits
UNION ALL
SELECT NULL, NULL, NULL, NULL WHERE EXISTS (SELECT 1 FROM modules WHERE source_text IS NULL)
ORDER BY 1, 2;"#;

// Project names only from visible sys.objects rows on both ends. Never return
// free-form referenced_*_name strings, which may refer to other databases or
// inaccessible objects. Object-level denials can override a database grant.
// Collapse multiple column references into one edge.
const DEPENDENCIES: &str = r#"
DECLARE @id int = OBJECT_ID(@P1);
IF @id IS NULL OR @id<>@P2 THROW 50000, 'Object unavailable', 1;
IF HAS_PERMS_BY_NAME(DB_NAME(), 'DATABASE', 'VIEW DEFINITION')=1
   AND HAS_PERMS_BY_NAME(@P1, 'OBJECT', 'VIEW DEFINITION')=1
   AND HAS_PERMS_BY_NAME('sys.sql_expression_dependencies', 'OBJECT', 'SELECT')=1
    SELECT DISTINCT TOP (@P3) s.name, o.name, RTRIM(o.type),
           CASE WHEN a.object_id=b.object_id THEN 'self'
                WHEN a.object_id=@id THEN 'outbound' ELSE 'inbound' END
    FROM sys.sql_expression_dependencies d
    JOIN sys.objects a ON a.object_id=d.referencing_id
    JOIN sys.objects b ON b.object_id=d.referenced_id
    JOIN sys.objects o ON o.object_id=CASE WHEN a.object_id=@id THEN b.object_id ELSE a.object_id END
    JOIN sys.schemas s ON s.schema_id=o.schema_id
    WHERE (a.object_id=@id OR b.object_id=@id) AND a.is_ms_shipped=0 AND b.is_ms_shipped=0
      AND HAS_PERMS_BY_NAME(QUOTENAME(s.name)+N'.'+QUOTENAME(o.name), 'OBJECT', 'VIEW DEFINITION')=1
      AND d.referencing_class=1 AND d.referenced_class=1 AND d.is_ambiguous=0
      AND d.is_caller_dependent=0 AND d.referenced_database_name IS NULL
      AND d.referenced_server_name IS NULL
    ORDER BY 1, 2, 4
ELSE SELECT NULL, NULL, NULL, NULL;"#;

// sys.partitions has one row per index partition. Count only the base heap
// or clustered index, never the secondary indexes or a scan of user data.
const ROW_COUNT: &str = r#"
DECLARE @id int = OBJECT_ID(@P1, N'U');
IF @id IS NULL OR @id<>@P2 THROW 50000, 'Object unavailable', 1;
SELECT SUM(p.rows) FROM sys.partitions p WHERE p.object_id=@id AND p.index_id IN (0,1);"#;

pub(super) async fn row_count(client: &mut Client, obj: &Object, id: i32) -> Result<Value> {
    let rows = client
        .query(ROW_COUNT, &[&metadata::qualified(obj), &id])
        .await
        .map_err(|_| READ_ERROR)?
        .into_first_result();
    Ok(estimate(rows.first().ok_or(READ_ERROR)?))
}

fn estimate(row: &Row) -> Value {
    json!({"estimate": true, "rows": row.get::<i64, _>(0)})
}

pub(super) async fn run(client: &mut Client, request: Request<'_>) -> Result<Output> {
    let budget = match request {
        Request::Definition { budget, .. }
        | Request::Search { budget, .. }
        | Request::Dependencies { budget, .. } => budget,
    };
    if !(2..=1_048_576).contains(&budget) {
        return Err(Error::new(
            "invalid_input",
            "Use a budget between 2 and 1048576 bytes.",
        ));
    }
    // Even tiny objects require more than 32 bytes. Request one extra record
    // to distinguish truncation from an exact fit, and bound driver buffering.
    let limit = (budget / 32).min(MAX_RECORDS) as i32 + 1;
    let (name, chars) = match request {
        Request::Search { term, snippets, .. } => {
            if term.trim().is_empty() || term.contains('\0') || term.encode_utf16().count() > 128 {
                return Err(Error::new(
                    "invalid_input",
                    "Supply a search term of 1 to 128 UTF-16 units.",
                ));
            }
            let rows = client
                .query(SEARCH, &[&term, &snippets, &limit])
                .await
                .map_err(|_| READ_ERROR)?
                .into_first_result();
            return search(&rows, snippets, budget);
        }
        Request::Definition { name, .. } => (name, budget as i32),
        Request::Dependencies { name, .. } => (name, 0),
    };
    let (schema, name) = metadata::identifier(name)?;
    let rows = client
        .query(LOOKUP, &[&name, &schema.unwrap_or_default(), &chars])
        .await
        .map_err(|_| READ_ERROR)?
        .into_first_result();
    let row = match rows.as_slice() {
        [] => return Err(NOT_FOUND),
        [row] => row,
        _ => {
            return Err(Error::new(
                "ambiguous",
                "Several objects match. Specify the schema and object name.",
            ));
        }
    };
    let obj = object(row)?.ok_or(READ_ERROR)?;
    if chars > 0 {
        return Ok(definition(obj, row.get(4), budget));
    }
    let id = row.get::<i32, _>(3).ok_or(READ_ERROR)?;
    let qualified = obj["qualified_name"].as_str().ok_or(READ_ERROR)?;
    let rows = client
        .query(DEPENDENCIES, &[&qualified, &id, &limit])
        .await
        .map_err(|_| READ_ERROR)?
        .into_first_result();
    dependencies(obj, &rows, budget)
}

// None for an object whose schema or name contains control characters.
// Callers omit it and mark the result partial instead of failing the list.
fn object(row: &Row) -> Result<Option<Value>> {
    let (Some(schema), Some(name)) = (row.get::<&str, _>(0), row.get::<&str, _>(1)) else {
        return Err(READ_ERROR);
    };
    if [schema, name]
        .iter()
        .any(|s| s.chars().any(char::is_control))
    {
        return Ok(None);
    }
    let kind = match row.get::<&str, _>(2).ok_or(READ_ERROR)? {
        "U" => "table",
        "V" => "view",
        "P" | "PC" => "procedure",
        "FN" | "IF" | "TF" | "FS" | "FT" => "function",
        "TR" | "TA" => "trigger",
        "SN" => "synonym",
        _ => "other",
    };
    Ok(Some(
        json!({"qualified_name": format!("{}.{}", quote(schema), quote(name)), "kind": kind}),
    ))
}

fn too_small() -> Output {
    Output {
        data: json!({}),
        partial: true,
    }
}

fn definition(mut data: Value, source: Option<&str>, budget: usize) -> Output {
    data["available"] = json!(source.is_some());
    data["truncated"] = json!(false);
    data["definition"] = json!(source.map(|_| ""));
    let Some(mut space) = budget.checked_sub(data.to_string().len()) else {
        return too_small();
    };
    let Some(source) = source else {
        return Output {
            data,
            partial: true,
        };
    };
    // Count the compact JSON encoding, including escapes, in one pass.
    let mut end = 0;
    for c in source.chars() {
        let bytes = match c {
            '"' | '\\' | '\n' | '\r' | '\t' | '\u{8}' | '\u{c}' => 2,
            '\0'..='\u{1f}' => 6,
            _ => c.len_utf8(),
        };
        let Some(left) = space.checked_sub(bytes) else {
            break;
        };
        space = left;
        end += c.len_utf8();
    }
    let partial = end != source.len();
    data["truncated"] = json!(partial);
    data["definition"] = json!(&source[..end]);
    Output { data, partial }
}

const MAX_RECORDS: usize = 1024;

fn records(
    mut data: Value,
    field: &str,
    values: impl Iterator<Item = Result<Value>>,
    budget: usize,
    partial: bool,
) -> Result<Output> {
    data[field] = json!([]);
    data["truncated"] = json!(false);
    let Some(mut space) = budget.checked_sub(data.to_string().len()) else {
        return Ok(too_small());
    };
    let mut items = vec![];
    let mut truncated = false;
    for value in values {
        let value = value?;
        let size = value.to_string().len() + usize::from(!items.is_empty());
        if size > space || items.len() == MAX_RECORDS {
            truncated = true;
            break;
        }
        space -= size;
        items.push(value);
    }
    data[field] = Value::Array(items);
    data["truncated"] = json!(truncated);
    Ok(Output {
        data,
        partial: partial || truncated,
    })
}

fn search(rows: &[Row], snippets: bool, budget: usize) -> Result<Output> {
    let unavailable = rows.first().is_some_and(|r| r.get::<&str, _>(0).is_none());
    let rows = &rows[usize::from(unavailable)..];
    let omitted = rows.iter().any(|row| matches!(object(row), Ok(None)));
    let hits = rows.iter().filter_map(|row| {
        let hit = object(row).transpose()?;
        Some(hit.and_then(|mut hit| {
            if snippets {
                hit["snippet"] = json!(row.get::<&str, _>(3).ok_or(READ_ERROR)?);
            }
            Ok(hit)
        }))
    });
    records(
        json!({"unavailable_definitions": unavailable}),
        "matches",
        hits,
        budget,
        unavailable || omitted,
    )
}

fn dependencies(mut data: Value, rows: &[Row], budget: usize) -> Result<Output> {
    let available = !rows.first().is_some_and(|r| r.get::<&str, _>(0).is_none());
    data["available"] = json!(available);
    data["complete"] = json!(false);
    data["limitations"] = json!(
        "Visible local SQL expression dependencies only. Dynamic SQL, unresolved names and external references are omitted."
    );
    let links = rows.iter().filter(|_| available).filter_map(|row| {
        let link = object(row).transpose()?;
        Some(link.and_then(|mut link| {
            link["direction"] = json!(row.get::<&str, _>(3).ok_or(READ_ERROR)?);
            Ok(link)
        }))
    });
    records(data, "links", links, budget, true)
}

#[cfg(test)]
mod tests;
