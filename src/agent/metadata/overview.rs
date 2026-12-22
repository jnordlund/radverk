//! Database-wide discovery. Read the supplementary metadata in one batch,
//! independent of the number of tables and of the response budget.
use super::{
    Client, Error, INDEX_COLUMNS, INDEX_ORDER, Index, Kind, Object, Output, READ_ERROR, Result,
    Snapshot, Value, index_data, json, qualified, quote,
};
use std::collections::HashMap;

const LIMIT: usize = 5;
const MAX_INDEX_ROWS: usize = 100_000;

// Count before omitting unsafe identifiers or incomplete index definitions.
// Include indexes on indexed views. A heap contributes rows but no index.
const SUMMARY: &str = r#"
SELECT COUNT_BIG(CASE WHEN type='U' THEN 1 END),
       COUNT_BIG(CASE WHEN type='V' THEN 1 END),
       COUNT_BIG(CASE WHEN type IN ('P','PC') THEN 1 END),
       COUNT_BIG(CASE WHEN type IN ('FN','IF','TF','FS','FT') THEN 1 END),
       (SELECT COUNT_BIG(*) FROM sys.indexes i JOIN sys.objects t ON t.object_id=i.object_id
        WHERE t.type IN ('U','V') AND t.is_ms_shipped=0 AND i.index_id>0 AND i.is_hypothetical=0),
       CASE WHEN HAS_PERMS_BY_NAME(DB_NAME(), 'DATABASE', 'VIEW DEFINITION')=1
           AND NOT EXISTS (SELECT 1 FROM sys.database_permissions
                           WHERE grantee_principal_id IN (SELECT principal_id FROM sys.user_token)
                           AND state='D' AND permission_name='VIEW DEFINITION')
           THEN 1 ELSE 0 END
FROM sys.objects WHERE is_ms_shipped=0;

SELECT t.object_id, s.name, t.name,
       (SELECT SUM(p.rows) FROM sys.partitions p WHERE p.object_id=t.object_id AND p.index_id IN (0,1)),
       MAX(CONVERT(int,i.is_primary_key)), COUNT(CASE WHEN i.index_id>0 THEN 1 END)
FROM sys.tables t JOIN sys.schemas s ON t.schema_id=s.schema_id
LEFT JOIN sys.indexes i ON i.object_id=t.object_id AND i.is_hypothetical=0
WHERE t.is_ms_shipped=0
GROUP BY t.object_id, s.name, t.name;
"#;

#[derive(Default)]
struct Table {
    rows: Option<i64>,
    primary_key: Option<bool>,
    expected_indexes: usize,
    indexes: Vec<Index>,
    incoming: usize,
    outgoing: usize,
}

pub(super) async fn run(client: &mut Client, snapshot: &Snapshot, budget: usize) -> Result<Output> {
    if !(2..=1_048_576).contains(&budget) {
        return Err(Error::new(
            "invalid_input",
            "Use a budget between 2 and 1048576 bytes.",
        ));
    }
    let limit = MAX_INDEX_ROWS + 1;
    let sql = format!(
        "{SUMMARY}
        SELECT TOP ({limit}) {INDEX_COLUMNS} AND EXISTS (SELECT 1 FROM sys.tables t
          WHERE t.object_id=i.object_id AND t.is_ms_shipped=0) {INDEX_ORDER}"
    );
    let sets = client
        .simple_query(sql)
        .await
        .map_err(|_| READ_ERROR)?
        .into_results();
    decode(snapshot, &sets, budget)
}

fn decode(snapshot: &Snapshot, sets: &[Vec<mssql_rs::Row>], budget: usize) -> Result<Output> {
    let [summary, stats, columns] = sets else {
        return Err(READ_ERROR);
    };
    let [row] = summary.as_slice() else {
        return Err(READ_ERROR);
    };
    let mut counts = json!({
        "tables": row.get::<i64,_>(0), "views": row.get::<i64,_>(1),
        "procedures": row.get::<i64,_>(2), "functions": row.get::<i64,_>(3),
        "indexes": row.get::<i64,_>(4)
    });
    let restricted = row.get::<i32, _>(5) != Some(1);
    let mut partial = snapshot.details.partial || restricted;
    let mut tables = HashMap::new();
    let ids: HashMap<_, _> = snapshot
        .details
        .object_ids
        .iter()
        .copied()
        .enumerate()
        .map(|(i, id)| (id, i))
        .collect();
    for row in stats {
        let id = row.get::<i32, _>(0).ok_or(READ_ERROR)?;
        let Some(&i) = ids.get(&id) else {
            partial = true;
            continue;
        };
        let obj = &snapshot.catalog.objects[i];
        if obj.kind != Kind::Table
            || row.get::<&str, _>(1) != Some(&obj.schema)
            || row.get::<&str, _>(2) != Some(&obj.name)
        {
            partial = true;
            continue;
        }
        let primary_key = row.get::<i32, _>(4).map(|pk| pk == 1);
        // Even a heap normally has a sys.indexes entry.
        if primary_key.is_none() {
            counts["indexes"] = Value::Null;
        }
        tables.insert(
            i,
            Table {
                rows: row.get(3),
                primary_key,
                expected_indexes: row.get::<i32, _>(5).ok_or(READ_ERROR)? as usize,
                ..Table::default()
            },
        );
    }
    let id = |r: &mssql_rs::Row| r.get::<i32, _>(12);
    // A row limit can split a composite key. Omit the entire last table
    // and skip index findings for every table with incomplete definitions.
    let cutoff = if columns.len() > MAX_INDEX_ROWS {
        partial = true;
        Some(id(&columns[MAX_INDEX_ROWS]).ok_or(READ_ERROR)?)
    } else {
        None
    };
    for group in columns.chunk_by(|a, b| id(a) == id(b)) {
        let object_id = id(&group[0]).ok_or(READ_ERROR)?;
        if cutoff == Some(object_id) {
            break;
        }
        let Some(&i) = ids.get(&object_id) else {
            partial = true;
            continue;
        };
        if let Some(table) = tables.get_mut(&i) {
            table.indexes = index_data(group, &snapshot.catalog.objects[i], &mut partial)?;
        }
    }
    partial |= counts.as_object().unwrap().values().any(Value::is_null)
        || counts["tables"] != tables.len()
        || tables.len()
            != snapshot
                .catalog
                .objects
                .iter()
                .filter(|o| o.kind == Kind::Table)
                .count();
    Ok(build(snapshot, tables, counts, restricted, partial, budget))
}

impl Index {
    fn usable(&self) -> bool {
        !self.disabled
            && !self.filtered
            && !self.keys.is_empty()
            && matches!(self.kind.as_str(), "CLUSTERED" | "NONCLUSTERED")
    }

    fn leads_with(&self, columns: &[&str]) -> bool {
        self.usable()
            && self.keys.len() >= columns.len()
            && self.keys[..columns.len()]
                .iter()
                .all(|k| columns.contains(&k.name.as_str()))
    }

    fn comparable(&self) -> bool {
        self.usable()
            && self.kind == "NONCLUSTERED"
            && !self.unique
            && !self.primary_key
            && !self.unique_constraint
            && self.other.is_empty()
    }

    fn covers(&self, other: &Self) -> bool {
        self.keys.starts_with(&other.keys)
            && other
                .included
                .iter()
                .all(|c| self.included.contains(c) || self.keys.iter().any(|k| &k.name == c))
    }
}

// Count all matches but only materialize the first few, even for many pairs.
#[derive(Default)]
struct List {
    total: usize,
    items: Vec<Value>,
}

impl List {
    fn push(&mut self, make: impl FnOnce() -> Value) {
        self.total += 1;
        if self.items.len() < LIMIT {
            self.items.push(make());
        }
    }
}

fn build(
    snapshot: &Snapshot,
    mut tables: HashMap<usize, Table>,
    counts: Value,
    restricted: bool,
    mut partial: bool,
    budget: usize,
) -> Output {
    let catalog = &snapshot.catalog;
    let mut names: Vec<_> = tables
        .keys()
        .map(|&i| (qualified(&catalog.objects[i]), i))
        .collect();
    names.sort();
    let mut missing_pk = List::default();
    let mut missing_index = List::default();
    let mut overlaps = List::default();
    let mut foreign_keys = vec![vec![]; catalog.objects.len()];
    for (fk, name) in catalog.relations.iter().zip(&snapshot.details.constraints) {
        foreign_keys[fk.parent].push((name, fk));
        if let Some(t) = tables.get_mut(&fk.parent) {
            t.outgoing += 1;
        }
        if let Some(t) = tables.get_mut(&fk.referenced) {
            t.incoming += 1;
        }
    }
    for (name, i) in &names {
        let table = &tables[i];
        partial |= table.rows.is_none() || table.primary_key.is_none();
        if table.primary_key == Some(false) {
            missing_pk.push(|| json!({"qualified_name":name}));
        }
        // Never infer a missing leading index from a shortened or hidden key.
        if table.primary_key.is_none() || table.expected_indexes != table.indexes.len() {
            partial = true;
            continue;
        }
        foreign_keys[*i].sort_by_key(|(constraint, _)| *constraint);
        for (constraint, fk) in &foreign_keys[*i] {
            let columns: Vec<_> = fk.columns.iter().map(|(c, _)| c.as_str()).collect();
            if !table.indexes.iter().any(|idx| idx.leads_with(&columns)) {
                missing_index.push(|| json!({
                    "qualified_name":name,
                    "constraint":format!("{}.{}",quote(&catalog.objects[*i].schema),quote(constraint)),
                    "columns":columns, "references":qualified(&catalog.objects[fk.referenced]),
                    "referenced_columns":fk.columns.iter().map(|(_,c)| c).collect::<Vec<_>>()
                }));
            }
        }
        let mut indexes: Vec<_> = table
            .indexes
            .iter()
            .filter(|idx| idx.comparable())
            .collect();
        indexes.sort_by_key(|idx| &idx.name);
        for (pos, a) in indexes.iter().enumerate() {
            for b in &indexes[pos + 1..] {
                let (covered, covering) = if b.covers(a) {
                    (a, b)
                } else if a.covers(b) {
                    (b, a)
                } else {
                    continue;
                };
                overlaps.push(
                    || json!({"qualified_name":name, "covered":covered, "covering":covering}),
                );
            }
        }
    }
    let rank = |metric: &str, value: fn(&Table, &Object) -> Option<i64>| {
        let mut entries: Vec<_> = names
            .iter()
            .filter_map(|(name, i)| {
                let n = value(&tables[i], &catalog.objects[*i])?;
                Some((std::cmp::Reverse(n), name))
            })
            .collect();
        entries.sort();
        let mut list = List::default();
        for (std::cmp::Reverse(n), name) in entries {
            list.push(|| json!({"qualified_name": name, metric: n}));
        }
        list
    };
    let lists = [
        (
            "rankings",
            "estimated_rows",
            rank("estimated_rows", |t, _| t.rows),
        ),
        (
            "rankings",
            "columns",
            rank("columns", |_, obj| Some(obj.columns.len() as i64)),
        ),
        (
            "rankings",
            "incoming_foreign_keys",
            rank("incoming_foreign_keys", |t, _| Some(t.incoming as i64)),
        ),
        (
            "rankings",
            "outgoing_foreign_keys",
            rank("outgoing_foreign_keys", |t, _| Some(t.outgoing as i64)),
        ),
        ("review_candidates", "no_visible_primary_key", missing_pk),
        (
            "review_candidates",
            "foreign_keys_without_leading_index",
            missing_index,
        ),
        ("review_candidates", "overlapping_indexes", overlaps),
    ];
    bounded(counts, restricted, partial, lists, budget)
}

fn bounded(
    counts: Value,
    restricted: bool,
    mut partial: bool,
    lists: [(&str, &str, List); 7],
    budget: usize,
) -> Output {
    let visibility = if restricted {
        "restricted"
    } else {
        "database_view_definition"
    };
    let mut data = json!({"counts":counts, "visibility":visibility});
    if data.to_string().len() > budget {
        return Output {
            data: json!({}),
            partial: true,
        };
    }
    let summary = data.clone();
    data["note"] =
        json!("Review candidates only. Metadata cannot establish index usage or query speed.");
    for (section, key, list) in &lists {
        data[*section][*key] = json!({"total":list.total,"items":[]});
        partial |= list.total > LIMIT;
    }
    let Some(mut space) = budget.checked_sub(data.to_string().len()) else {
        return Output {
            data: summary,
            partial: true,
        };
    };
    // Share space across categories. Preserve a prefix of each ordered list.
    for n in 0..LIMIT {
        for (section, key, list) in &lists {
            let Some(item) = list.items.get(n) else {
                continue;
            };
            let items = data[*section][*key]["items"].as_array_mut().unwrap();
            if items.len() != n {
                continue;
            }
            let size = item.to_string().len() + usize::from(n > 0);
            if size > space {
                partial = true;
                continue;
            }
            space -= size;
            items.push(item.clone());
        }
    }
    Output { data, partial }
}

#[cfg(test)]
mod tests;
