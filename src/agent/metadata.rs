//! Metadata discovery for non-interactive clients. All names resolve against
//! one visible catalog. Only a resolved, quoted name is sent back to SQL Server.
mod batch;
mod context;
mod overview;

pub const DEFAULT_OVERVIEW_BUDGET: u32 = 16_384;

pub use batch::{DEFAULT_BATCH_BUDGET, FIELDS, validate as validate_batch};

use super::{Error, Output, Result};
use crate::db::{
    self, Kind, Object, quote,
    schema::{self, Catalog, Details, Filter},
};
use mssql_rs::Client;
use serde_json::{Value, json};

pub enum Request<'a> {
    Tables {
        offset: usize,
        limit: usize,
    },
    Overview {
        budget: usize,
    },
    Search {
        term: &'a str,
        budget: Option<usize>,
    },
    Describe(&'a str),
    Relations(&'a str),
    Batch {
        names: &'a [String],
        fields: &'a [String],
        budget: usize,
    },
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

/// Object indexes in Details, relations and the catalog are meaningful only
/// together. Keep the pair immutable for every request using this snapshot.
#[derive(Default)]
pub(super) struct Snapshot {
    catalog: Catalog,
    details: Details,
}

impl Snapshot {
    pub(super) async fn load(client: &mut Client, search_only: bool) -> Result<Self> {
        let mut details = Details::default();
        let catalog = if search_only {
            db::catalog_with_details(client, Some(&mut details))
                .await
                .map_err(|_| READ_ERROR)?
        } else {
            schema::load_with_details(client, Some(&mut details))
                .await
                .map_err(|_| READ_ERROR)?
        };
        Ok(Self { catalog, details })
    }

    /// Retained heap allocations, including spare vector and string capacity.
    pub(super) fn heap_bytes(&self) -> usize {
        fn storage<T>(v: &Vec<T>) -> usize {
            v.capacity() * size_of::<T>()
        }
        fn pairs(v: &Vec<(String, String)>) -> usize {
            storage(v)
                + v.iter()
                    .map(|(a, b)| a.capacity() + b.capacity())
                    .sum::<usize>()
        }
        let Self { catalog, details } = self;
        storage(&catalog.objects)
            + catalog
                .objects
                .iter()
                .map(|o| o.schema.capacity() + o.name.capacity() + pairs(&o.columns))
                .sum::<usize>()
            + storage(&catalog.relations)
            + catalog
                .relations
                .iter()
                .map(|r| pairs(&r.columns))
                .sum::<usize>()
            + storage(&details.object_ids)
            + storage(&details.constraints)
            + details
                .constraints
                .iter()
                .map(String::capacity)
                .sum::<usize>()
            + storage(&details.fields)
            + details
                .fields
                .iter()
                .map(|fields| {
                    storage(fields)
                        + fields
                            .iter()
                            .filter_map(|f| f.ty.as_ref())
                            .map(String::capacity)
                            .sum::<usize>()
                })
                .sum::<usize>()
    }
}

pub(super) async fn run(client: &mut Client, request: Request<'_>) -> Result<Output> {
    let snapshot = Snapshot::load(client, matches!(request, Request::Search { .. })).await?;
    answer(client, &snapshot, request, &mut Reads::default()).await
}

#[derive(Default)]
pub(super) struct Reads {
    pub round_trips: usize,
    // A batch can report a failed read as an individual object error. The
    // session still has to be discarded and must not serve subsequent reads.
    pub failed: bool,
}

pub(super) async fn answer(
    client: &mut Client,
    snapshot: &Snapshot,
    request: Request<'_>,
    reads: &mut Reads,
) -> Result<Output> {
    let Snapshot { catalog, details } = snapshot;
    let mut partial = details.partial;
    let data = match request {
        Request::Tables { offset, limit } => {
            let mut names: Vec<_> = catalog
                .objects
                .iter()
                .filter(|o| o.kind == Kind::Table)
                .map(qualified)
                .collect();
            names.sort_unstable();
            let next = offset.saturating_add(limit);
            let more = next < names.len();
            partial |= more;
            json!({"tables":names.into_iter().skip(offset).take(limit).collect::<Vec<_>>(),
                   "next_offset":more.then_some(next)})
        }
        Request::Overview { budget } => {
            reads.round_trips += 1;
            return overview::run(client, snapshot, budget).await;
        }
        Request::Search { term, budget } => return search(catalog, details, term, budget),
        Request::Describe(name) => {
            description(client, snapshot, name, &[], reads, &mut partial).await?
        }
        Request::Batch {
            names,
            fields,
            budget,
        } => {
            return batch::lookup(client, snapshot, names, fields, budget, reads).await;
        }
        Request::Relations(name) => {
            let id = table(catalog, name)?;
            relations(catalog, details, id)
        }
        Request::Context {
            terms,
            between,
            budget,
            text,
        } => {
            let deps =
                if between.is_none() && catalog.objects.iter().any(|o| o.kind == Kind::Procedure) {
                    reads.round_trips += 1;
                    context::dependencies(client, details, &mut partial).await?
                } else {
                    vec![]
                };
            let mut output = context::build(catalog, details, &deps, terms, between, budget, text)?;
            output.partial |= partial;
            return Ok(output);
        }
    };
    Ok(Output { data, partial })
}

async fn description(
    client: &mut Client,
    snapshot: &Snapshot,
    name: &str,
    fields: &[String],
    reads: &mut Reads,
    partial: &mut bool,
) -> Result<Value> {
    let Snapshot { catalog, details } = snapshot;
    let id = resolve(catalog, name)?;
    let obj = &catalog.objects[id];
    let mut data = describe(catalog, details, id, fields);
    if selected(fields, "indexes") && matches!(obj.kind, Kind::Table | Kind::View) {
        if reads.failed {
            return Err(READ_ERROR);
        }
        reads.round_trips += 1;
        data["indexes"] = Value::Array(
            indexes(client, obj, details.object_ids[id], partial)
                .await
                .inspect_err(|_| reads.failed = true)?,
        );
    }
    if selected(fields, "row_count") && obj.kind == Kind::Table {
        if reads.failed {
            return Err(READ_ERROR);
        }
        reads.round_trips += 1;
        data["row_count"] = super::modules::row_count(client, obj, details.object_ids[id])
            .await
            .inspect_err(|_| reads.failed = true)?;
    }
    Ok(data)
}

pub(crate) fn qualified(obj: &Object) -> String {
    format!("{}.{}", quote(&obj.schema), quote(&obj.name))
}

pub(crate) fn kind(obj: &Object) -> &'static str {
    match obj.kind {
        Kind::Table => "table",
        Kind::View => "view",
        Kind::Procedure => "procedure",
        Kind::Function => "function",
    }
}

// Split at an unquoted dot. SQL Server doubles a closing delimiter to escape it.
pub(crate) fn identifier(input: &str) -> Result<(Option<String>, String)> {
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

pub(crate) fn resolve(catalog: &Catalog, input: &str) -> Result<usize> {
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

fn search(
    catalog: &Catalog,
    details: &Details,
    term: &str,
    budget: Option<usize>,
) -> Result<Output> {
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
    let mut partial = details.partial;
    let mut hits = vec![];
    let mut space = budget.map(|n| n.saturating_sub(2));
    for hit in filter.search(catalog) {
        let obj = &catalog.objects[hit.object];
        let item = json!({
            "qualified_name": qualified(obj), "kind": kind(obj),
            "column": hit.column.map(|i| column(catalog, details, hit.object, i)),
        });
        if let Some(remaining) = &mut space {
            let size = item.to_string().len() + usize::from(!hits.is_empty());
            if size > *remaining {
                partial = true;
                break;
            }
            *remaining -= size;
        }
        hits.push(item);
    }
    Ok(Output {
        data: Value::Array(hits),
        partial,
    })
}

fn selected(fields: &[String], field: &str) -> bool {
    fields.is_empty() || fields.iter().any(|name| name == field)
}

fn describe(catalog: &Catalog, details: &Details, id: usize, fields: &[String]) -> Value {
    let obj = &catalog.objects[id];
    let mut data = json!({"qualified_name": qualified(obj), "kind": kind(obj)});
    if selected(fields, "columns") {
        data["columns"] = (0..obj.columns.len())
            .map(|i| column(catalog, details, id, i))
            .collect();
    }
    if selected(fields, "indexes") {
        data["indexes"] = json!([]);
    }
    if selected(fields, "foreign_keys") {
        data["foreign_keys"] = relations(catalog, details, id);
    }
    data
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
const INDEX_COLUMNS: &str = r#"
i.index_id, i.name, i.type_desc, i.is_disabled, i.is_primary_key,
       i.is_unique_constraint, i.is_unique, i.has_filter, c.name,
       ic.key_ordinal, ic.is_descending_key, ic.is_included_column, i.object_id
FROM sys.indexes i
LEFT JOIN sys.index_columns ic ON ic.object_id=i.object_id AND ic.index_id=i.index_id
LEFT JOIN sys.columns c ON c.object_id=ic.object_id AND c.column_id=ic.column_id AND c.is_hidden=0
WHERE i.index_id>0 AND i.is_hypothetical=0"#;
const INDEX_ORDER: &str = "ORDER BY i.object_id, i.index_id, ic.key_ordinal, ic.index_column_id;";

pub(crate) async fn indexes(
    client: &mut Client,
    obj: &Object,
    object_id: i32,
    partial: &mut bool,
) -> Result<Vec<Value>> {
    let kind = if obj.kind == Kind::Table { "U" } else { "V" };
    let sql = format!(
        "DECLARE @id int = OBJECT_ID(@P1, @P2);
        IF @id IS NULL OR @id<>@P3 THROW 50000, 'Object unavailable', 1;
        SELECT {INDEX_COLUMNS} AND i.object_id=@id {INDEX_ORDER}"
    );
    let rows = client
        .query(sql, &[&qualified(obj), &kind, &object_id])
        .await
        .map_err(|_| READ_ERROR)?
        .into_first_result();
    Ok(index_data(&rows, obj, partial)?
        .into_iter()
        .map(|index| json!(index))
        .collect())
}

#[derive(serde::Serialize, Default)]
struct Index {
    name: String,
    #[serde(rename = "type")]
    kind: String,
    disabled: bool,
    primary_key: bool,
    unique_constraint: bool,
    unique: bool,
    filtered: bool,
    keys: Vec<IndexKey>,
    included: Vec<String>,
    other: Vec<String>,
}

#[derive(serde::Serialize, PartialEq)]
struct IndexKey {
    name: String,
    descending: bool,
}

fn index_data(rows: &[mssql_rs::Row], obj: &Object, partial: &mut bool) -> Result<Vec<Index>> {
    let mut indexes = vec![];
    let id = |row: &mssql_rs::Row| row.get::<i32, _>(0);
    'index: for group in rows.chunk_by(|a, b| id(a) == id(b)) {
        let row = &group[0];
        let name = row.get::<&str, _>(1).ok_or(READ_ERROR)?;
        if name.chars().any(char::is_control) {
            *partial = true;
            continue;
        }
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
                keys.push(IndexKey {
                    name: name.into(),
                    descending,
                });
            } else if column.get::<bool, _>(11).ok_or(READ_ERROR)? {
                included.push(name.into());
            } else {
                other.push(name.into());
            }
        }
        indexes.push(Index {
            name: name.into(),
            kind: row.get::<&str, _>(2).ok_or(READ_ERROR)?.into(),
            disabled: flag(3)?,
            primary_key: flag(4)?,
            unique_constraint: flag(5)?,
            unique: flag(6)?,
            filtered: flag(7)?,
            keys,
            included,
            other,
        });
    }
    Ok(indexes)
}

#[cfg(test)]
mod tests;
