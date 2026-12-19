//! Metadata discovery for non-interactive clients. All names resolve against
//! one visible catalog. Only a resolved, quoted name is sent back to SQL Server.
mod context;

use super::{Error, Output, Result};
use crate::db::{
    self, Kind, Object, quote,
    schema::{self, Catalog, Details, Filter},
};
use mssql_rs::Client;
use serde_json::{Value, json};

pub enum Request<'a> {
    Search(&'a str),
    Describe(&'a str),
    Relations(&'a str),
    Context {
        terms: &'a str,
        between: Option<(&'a str, &'a str)>,
        budget: usize,
        text: bool,
    },
}

const READ_ERROR: Error = Error::new(
    "server_error",
    "Cannot read schema. Check metadata permissions.",
);
const BAD_NAME: Error = Error::new("invalid_input", "Use an object name or schema.object.");

pub(super) async fn run(client: &mut Client, request: Request<'_>) -> Result<Output> {
    let mut details = Details::default();
    let catalog = if matches!(request, Request::Search(_)) {
        Catalog::from(
            db::catalog_with_details(client, Some(&mut details))
                .await
                .map_err(|_| READ_ERROR)?,
        )
    } else {
        schema::load_with_details(client, Some(&mut details))
            .await
            .map_err(|_| READ_ERROR)?
    };
    let mut partial = details.partial;
    let data = match request {
        Request::Search(term) => search(&catalog, &details, term)?,
        Request::Describe(name) => {
            let id = resolve(&catalog, name)?;
            let obj = &catalog.objects[id];
            let indexes = if matches!(obj.kind, Kind::Table | Kind::View) {
                indexes(client, obj, details.object_ids[id], &mut partial).await?
            } else {
                vec![]
            };
            describe(&catalog, &details, id, indexes)
        }
        Request::Relations(name) => {
            let id = table(&catalog, name)?;
            relations(&catalog, &details, id)
        }
        Request::Context {
            terms,
            between,
            budget,
            text,
        } => {
            let deps =
                if between.is_none() && catalog.objects.iter().any(|o| o.kind == Kind::Procedure) {
                    context::dependencies(client, &details, &mut partial).await?
                } else {
                    vec![]
                };
            let mut output =
                context::build(&catalog, &details, &deps, terms, between, budget, text)?;
            output.partial |= partial;
            return Ok(output);
        }
    };
    Ok(Output { data, partial })
}

fn qualified(obj: &Object) -> String {
    format!("{}.{}", quote(&obj.schema), quote(&obj.name))
}

fn kind(obj: &Object) -> &'static str {
    match obj.kind {
        Kind::Table => "table",
        Kind::View => "view",
        Kind::Procedure => "procedure",
        Kind::Function => "function",
    }
}

// Split at an unquoted dot. SQL Server doubles a closing delimiter to escape it.
fn identifier(input: &str) -> Result<(Option<String>, String)> {
    fn part(input: &str) -> Result<(String, &str)> {
        let input = input.trim_start();
        let mut chars = input.chars();
        let delimiter = match chars.next() {
            Some('[') => ']',
            Some('"') => '"',
            _ => {
                let (name, rest) = input.split_at(input.find('.').unwrap_or(input.len()));
                if name.trim().is_empty() || name.contains(['[', ']', '"']) {
                    return Err(BAD_NAME);
                }
                return Ok((name.trim().to_owned(), rest));
            }
        };
        let mut name = String::new();
        loop {
            let c = chars.next().ok_or(BAD_NAME)?;
            if c == delimiter {
                if !chars.as_str().starts_with(c) {
                    return if name.is_empty() {
                        Err(BAD_NAME)
                    } else {
                        Ok((name, chars.as_str().trim_start()))
                    };
                }
                chars.next();
            }
            name.push(c);
        }
    }
    if input.chars().any(char::is_control) {
        return Err(BAD_NAME);
    }
    let (first, rest) = part(input)?;
    if rest.is_empty() {
        return Ok((None, first));
    }
    let (second, rest) = part(rest.strip_prefix('.').ok_or(BAD_NAME)?)?;
    if !rest.is_empty() {
        return Err(BAD_NAME);
    }
    Ok((Some(first), second))
}

fn resolve(catalog: &Catalog, input: &str) -> Result<usize> {
    let (schema, name) = identifier(input)?;
    let name = name.to_lowercase();
    let schema = schema.map(|s| s.to_lowercase());
    let mut ids = catalog.objects.iter().enumerate().filter(|(_, o)| {
        o.name.to_lowercase() == name
            && schema
                .as_ref()
                .is_none_or(|s| &o.schema.to_lowercase() == s)
    });
    let (id, _) = ids
        .next()
        .ok_or(Error::new("not_found", "Object not found or not visible."))?;
    if ids.next().is_some() {
        return Err(Error::new(
            "ambiguous",
            "Several objects match. Specify the schema and object name.",
        ));
    }
    Ok(id)
}

fn table(catalog: &Catalog, input: &str) -> Result<usize> {
    let id = resolve(catalog, input)?;
    if catalog.objects[id].kind != Kind::Table {
        return Err(Error::new("invalid_input", "Expected a table name."));
    }
    Ok(id)
}

fn column(catalog: &Catalog, details: &Details, id: usize, i: usize) -> Value {
    let mut value = json!(details.fields[id][i]);
    value["name"] = json!(catalog.objects[id].columns[i].0);
    value
}

fn search(catalog: &Catalog, details: &Details, term: &str) -> Result<Value> {
    let term = term.trim();
    if term.is_empty() || term.chars().any(char::is_control) {
        return Err(Error::new("invalid_input", "Expected a search term."));
    }
    let mut filter = Filter::default();
    if term.starts_with(['[', '"']) || term.contains(".[") || term.contains(".\"") {
        let (schema, name) = identifier(term)?;
        filter.name = name;
        filter.schema = schema.unwrap_or_default();
    } else {
        filter.name = term.into();
    }
    Ok(filter
        .search(catalog)
        .into_iter()
        .map(|hit| {
            let obj = &catalog.objects[hit.object];
            json!({
                "qualified_name": qualified(obj), "kind": kind(obj),
                "column": hit.column.map(|i| column(catalog, details, hit.object, i)),
            })
        })
        .collect())
}

fn describe(catalog: &Catalog, details: &Details, id: usize, indexes: Vec<Value>) -> Value {
    let obj = &catalog.objects[id];
    let fields = (0..obj.columns.len())
        .map(|i| column(catalog, details, id, i))
        .collect::<Vec<_>>();
    json!({
        "qualified_name": qualified(obj), "kind": kind(obj), "columns": fields,
        "indexes": indexes, "foreign_keys": relations(catalog, details, id),
    })
}

fn relations(catalog: &Catalog, details: &Details, id: usize) -> Value {
    catalog
        .relations
        .iter()
        .zip(&details.constraints)
        .filter_map(|(fk, name)| {
            let direction = match (id == fk.parent, id == fk.referenced) {
                (true, true) => "self",
                (true, false) => "outbound",
                (false, true) => "inbound",
                (false, false) => return None,
            };
            let child = &catalog.objects[fk.parent];
            let pairs = fk
                .columns
                .iter()
                .map(|(from, to)| json!({"from": from, "to": to}))
                .collect::<Vec<_>>();
            Some(json!({
                "constraint": format!("{}.{}", quote(&child.schema), quote(name)),
                "direction": direction,
                "from": qualified(child), "to": qualified(&catalog.objects[fk.referenced]),
                "columns": pairs,
            }))
        })
        .collect()
}

// Keep key order and include columns as data. Avoid fetching filter expressions
// or exposing hidden column names in a partially visible index.
const INDEXES: &str = r#"
DECLARE @id int = OBJECT_ID(@P1, @P2);
IF @id IS NULL OR @id<>@P3 THROW 50000, 'Object unavailable', 1;
SELECT i.index_id, i.name, i.type_desc, i.is_disabled, i.is_primary_key,
       i.is_unique_constraint, i.is_unique, i.has_filter, c.name,
       ic.key_ordinal, ic.is_descending_key, ic.is_included_column
FROM sys.indexes i
LEFT JOIN sys.index_columns ic ON ic.object_id=i.object_id AND ic.index_id=i.index_id
LEFT JOIN sys.columns c ON c.object_id=ic.object_id AND c.column_id=ic.column_id AND c.is_hidden=0
WHERE i.object_id=@id AND i.index_id>0 AND i.is_hypothetical=0
ORDER BY i.index_id, ic.key_ordinal, ic.index_column_id;"#;

async fn indexes(
    client: &mut Client,
    obj: &Object,
    object_id: i32,
    partial: &mut bool,
) -> Result<Vec<Value>> {
    let kind = if obj.kind == Kind::Table { "U" } else { "V" };
    let rows = client
        .query(INDEXES, &[&qualified(obj), &kind, &object_id])
        .await
        .map_err(|_| READ_ERROR)?
        .into_first_result();
    index_data(&rows, obj, partial)
}

fn index_data(rows: &[mssql_rs::Row], obj: &Object, partial: &mut bool) -> Result<Vec<Value>> {
    let mut indexes = vec![];
    let id = |row: &mssql_rs::Row| row.get::<i32, _>(0);
    'index: for group in rows.chunk_by(|a, b| id(a) == id(b)) {
        let row = &group[0];
        let flag = |i: usize| row.get::<bool, _>(i).ok_or(READ_ERROR);
        let (mut keys, mut included, mut other) = (vec![], vec![], vec![]);
        for column in group {
            let Some(name) = column
                .get::<&str, _>(8)
                .filter(|name| obj.columns.iter().any(|(n, _)| n == name))
            else {
                // A shortened composite key would imply a different uniqueness guarantee.
                *partial = true;
                continue 'index;
            };
            if column.get::<u8, _>(9).ok_or(READ_ERROR)? > 0 {
                let descending = column.get::<bool, _>(10).ok_or(READ_ERROR)?;
                keys.push(json!({"name": name, "descending": descending}));
            } else if column.get::<bool, _>(11).ok_or(READ_ERROR)? {
                included.push(name);
            } else {
                other.push(name);
            }
        }
        indexes.push(json!({
            "name": row.get::<&str,_>(1).ok_or(READ_ERROR)?,
            "type": row.get::<&str,_>(2).ok_or(READ_ERROR)?,
            "disabled": flag(3)?, "primary_key": flag(4)?,
            "unique_constraint": flag(5)?, "unique": flag(6)?, "filtered": flag(7)?,
            "keys": keys, "included": included, "other": other,
        }));
    }
    Ok(indexes)
}

#[cfg(test)]
mod tests;
