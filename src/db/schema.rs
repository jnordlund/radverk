//! One immutable schema snapshot shared by the tree and all tabs of a source.
use super::{Client, Kind, METADATA, Object, Result, catalog};
use futures_util::TryStreamExt;
use std::collections::HashMap;

#[derive(Clone, Debug, Default)]
pub struct Catalog {
    pub objects: Vec<Object>,
    pub relations: Vec<Relation>,
}

impl From<Vec<Object>> for Catalog {
    fn from(objects: Vec<Object>) -> Self {
        Self {
            objects,
            relations: vec![],
        }
    }
}

#[derive(Clone, Debug)]
pub struct Relation {
    // Indices into this snapshot only. Pairs are in constraint ordinal order.
    pub parent: usize,
    pub referenced: usize,
    // A JOIN can still use the columns when the displayed key cannot be rebound.
    pub protected: bool,
    pub columns: Vec<(String, String)>,
}

const RELATIONS: &str = r#"
SELECT f.object_id, OBJECT_SCHEMA_NAME(c.parent_object_id), OBJECT_NAME(c.parent_object_id),
       OBJECT_SCHEMA_NAME(c.referenced_object_id), OBJECT_NAME(c.referenced_object_id),
       COL_NAME(c.parent_object_id,c.parent_column_id),
       COL_NAME(c.referenced_object_id,c.referenced_column_id),
       COUNT(*) OVER (PARTITION BY f.object_id),
       MAX(CASE WHEN a.is_masked=0 AND b.is_masked=0
                AND a.encryption_type IS NULL AND b.encryption_type IS NULL
                THEN 0 ELSE 1 END) OVER (PARTITION BY f.object_id)
FROM sys.foreign_keys f
JOIN sys.foreign_key_columns c ON c.constraint_object_id=f.object_id
LEFT JOIN sys.columns a ON a.object_id=c.parent_object_id AND a.column_id=c.parent_column_id
LEFT JOIN sys.columns b ON b.object_id=c.referenced_object_id AND b.column_id=c.referenced_column_id
WHERE f.is_disabled=0
ORDER BY f.object_id, c.constraint_column_id;"#;

pub async fn load(client: &mut Client) -> Result<Catalog> {
    let objects = catalog(client).await?;
    let tables: HashMap<_, _> = objects
        .iter()
        .enumerate()
        .filter(|(_, o)| o.kind == Kind::Table)
        .map(|(i, o)| ((o.schema.as_str(), o.name.as_str()), i))
        .collect();
    let mut relations = Vec::new();
    let mut current = None;
    let mut columns = Vec::new();
    let mut stream = client.simple_query_compat(RELATIONS).into_row_stream();
    while let Some(row) = stream.try_next().await.map_err(|_| METADATA)? {
        let id = row.get::<i32, _>(0).ok_or(METADATA)?;
        if current != Some(id) {
            current = Some(id);
            columns.clear();
        }
        let text = |i: usize| row.get::<&str, _>(i);
        let table = |i| tables.get(&(text(i)?, text(i + 1)?)).copied();
        let (Some(parent), Some(referenced), Some(left), Some(right)) =
            (table(1), table(3), text(5), text(6))
        else {
            continue;
        };
        // Never suggest a partial predicate when metadata is hidden or changed.
        let visible = |i: usize, name: &str| objects[i].columns.iter().any(|(n, _)| n == name);
        if !visible(parent, left) || !visible(referenced, right) {
            continue;
        }
        columns.push((left.to_owned(), right.to_owned()));
        if Some(columns.len() as i32) == row.get::<i32, _>(7) {
            relations.push(Relation {
                parent,
                referenced,
                protected: row.get::<i32, _>(8) != Some(0),
                columns: std::mem::take(&mut columns),
            });
        }
    }
    Ok(Catalog { objects, relations })
}
