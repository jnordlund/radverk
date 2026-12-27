//! One immutable schema snapshot shared by the tree and all tabs of a source.
use super::{Client, Kind, METADATA, Object, Result};
use futures_util::TryStreamExt;
use std::collections::HashMap;

#[derive(Clone, Debug, Default)]
pub struct Catalog {
    pub objects: Vec<Object>,
    pub omitted_identifiers: bool,
    // Optional UI descriptions keyed by object and column within this snapshot.
    pub descriptions: HashMap<(usize, usize), String>,
    pub relations: Vec<Relation>,
}

impl From<Vec<Object>> for Catalog {
    fn from(objects: Vec<Object>) -> Self {
        Self {
            objects,
            ..Self::default()
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hit {
    pub object: usize,
    pub column: Option<usize>,
}

#[derive(Default, Clone)]
pub struct Filter {
    pub name: String,
    pub schema: String,
    pub kind: Option<Kind>,
}

impl Filter {
    pub fn search(&self, catalog: &Catalog) -> Vec<Hit> {
        let name = self.name.trim().to_lowercase();
        let schema = self.schema.trim().to_lowercase();
        // Keep catalog order within each rank, without sorting or copying metadata.
        let [mut hits, mut columns, mut partial, mut fields]: [Vec<Hit>; 4] = Default::default();
        for (index, obj) in catalog.objects.iter().enumerate() {
            if self.kind.is_some_and(|kind| kind != obj.kind)
                || (!schema.is_empty() && obj.schema.to_lowercase() != schema)
            {
                continue;
            }
            let object = Hit {
                object: index,
                column: None,
            };
            if name.is_empty() {
                hits.push(object);
                continue;
            }
            let label = obj.label().to_lowercase();
            if obj.name.to_lowercase() == name || label == name {
                hits.push(object);
            } else if label.contains(&name) {
                partial.push(object);
            }
            for (j, (field, _)) in obj.columns.iter().enumerate() {
                let field = field.to_lowercase();
                if field.contains(&name) {
                    let rank = if field == name {
                        &mut columns
                    } else {
                        &mut fields
                    };
                    rank.push(Hit {
                        column: Some(j),
                        ..object
                    });
                }
            }
        }
        hits.extend(columns);
        hits.extend(partial);
        hits.extend(fields);
        hits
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

impl Relation {
    pub fn other(&self, source: usize) -> Option<usize> {
        if self.columns.is_empty() {
            return None;
        }
        if source == self.referenced {
            Some(self.parent)
        } else if source == self.parent {
            Some(self.referenced)
        } else {
            None
        }
    }

    pub fn predicate(&self, source: usize, left_alias: &str, right_alias: &str) -> String {
        use super::quote;
        self.columns
            .iter()
            .map(|(parent, reference)| {
                let (left, right) = if source == self.referenced {
                    (reference, parent)
                } else {
                    (parent, reference)
                };
                format!(
                    "{}.{} = {}.{}",
                    quote(left_alias),
                    quote(left),
                    quote(right_alias),
                    quote(right)
                )
            })
            .collect::<Vec<_>>()
            .join(" AND ")
    }
}

// Optional structured metadata, kept in the same order as the snapshot. The
// terminal only needs the original column labels and does not retain this.
#[derive(Default)]
pub(crate) struct Details {
    pub object_ids: Vec<i32>,
    pub fields: Vec<Vec<Field>>,
    pub constraints: Vec<String>,
    pub partial: bool,
}

#[derive(Default, serde::Serialize)]
pub(crate) struct Field {
    #[serde(rename = "type")]
    pub ty: Option<String>,
    pub max_length_bytes: Option<i16>,
    pub precision: Option<u8>,
    pub scale: Option<u8>,
    pub nullable: Option<bool>,
    pub primary_key: bool,
    pub unique_constraint: bool,
    pub foreign_key: bool,
    pub output: bool,
}

impl Field {
    pub fn label(&self) -> String {
        let mut ty = self.ty.clone().unwrap_or_else(|| "?".into());
        // Related previews use the first token as the base SQL type.
        if let Some(bytes) = self.max_length_bytes {
            let unit = match ty.as_str() {
                "nvarchar" | "nchar" => Some(2),
                "binary" | "varbinary" | "char" | "varchar" => Some(1),
                _ => None,
            };
            if let Some(unit) = unit {
                if bytes == -1 {
                    ty.push_str(" (max)");
                } else if bytes > 0 {
                    ty.push_str(&format!(" ({})", bytes / unit));
                }
            }
        }
        for (flag, suffix) in [
            (self.primary_key, " PK"),
            (self.unique_constraint, " UQ"),
            (self.foreign_key, " FK"),
            (self.output, " OUT"),
        ] {
            if flag {
                ty.push_str(suffix);
            }
        }
        if let Some(nullable) = self.nullable {
            ty.push_str(if nullable { " NULL" } else { " NOT NULL" });
        }
        ty
    }
}

const RELATIONS: &str = r#"
SELECT f.object_id, OBJECT_SCHEMA_NAME(c.parent_object_id), OBJECT_NAME(c.parent_object_id),
       OBJECT_SCHEMA_NAME(c.referenced_object_id), OBJECT_NAME(c.referenced_object_id),
       COL_NAME(c.parent_object_id,c.parent_column_id),
       COL_NAME(c.referenced_object_id,c.referenced_column_id),
       COUNT(*) OVER (PARTITION BY f.object_id),
       MAX(CASE WHEN a.is_masked=0 AND b.is_masked=0
                AND a.encryption_type IS NULL AND b.encryption_type IS NULL
                THEN 0 ELSE 1 END) OVER (PARTITION BY f.object_id), f.name
FROM sys.foreign_keys f
JOIN sys.foreign_key_columns c ON c.constraint_object_id=f.object_id
LEFT JOIN sys.columns a ON a.object_id=c.parent_object_id AND a.column_id=c.parent_column_id
LEFT JOIN sys.columns b ON b.object_id=c.referenced_object_id AND b.column_id=c.referenced_column_id
WHERE f.is_disabled=0
ORDER BY f.object_id, c.constraint_column_id;"#;

pub async fn load(client: &mut Client) -> Result<Catalog> {
    load_with_details(client, None).await
}

pub(crate) async fn load_with_details(
    client: &mut Client,
    mut details: Option<&mut Details>,
) -> Result<Catalog> {
    let catalog = super::catalog_with_details(client, details.as_deref_mut()).await?;
    let objects = &catalog.objects;
    let tables: HashMap<_, _> = objects
        .iter()
        .enumerate()
        .filter(|(_, o)| o.kind == Kind::Table)
        .map(|(i, o)| ((o.schema.as_str(), o.name.as_str()), i))
        .collect();
    let mut relations = Vec::new();
    let mut current = None;
    let mut constraints = 0;
    let mut columns = Vec::new();
    let mut stream = client.simple_query_compat(RELATIONS).into_row_stream();
    while let Some(row) = stream.try_next().await.map_err(|_| METADATA)? {
        let id = row.get::<i32, _>(0).ok_or(METADATA)?;
        if current != Some(id) {
            current = Some(id);
            constraints += 1;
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
            if let Some(details) = &mut details {
                let name = text(9).ok_or(METADATA)?;
                if name.chars().any(char::is_control) {
                    details.partial = true;
                    continue;
                }
                details.constraints.push(name.into());
            }
            relations.push(Relation {
                parent,
                referenced,
                protected: row.get::<i32, _>(8) != Some(0),
                columns: std::mem::take(&mut columns),
            });
        }
    }
    if let Some(details) = details {
        details.partial |= constraints != relations.len();
    }
    Ok(Catalog {
        relations,
        ..catalog
    })
}
