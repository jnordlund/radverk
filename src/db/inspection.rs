//! Live, target-bound reads. No source text in Catalog, logs or error values.
use super::{Client, Kind, Object, quote};
use crate::storage::Result;
use mssql_rs::Row;
use sha2::{Digest, Sha256};

const GONE: &str = "Object changed or unavailable. Refresh Objects or search again.";
const READ: &str = "Cannot read metadata. Check permissions and refresh.";
const CHANGED: &str = "Definition changed or unavailable. Search again.";
pub const LIMIT: usize = 500;

#[derive(Clone, PartialEq, Eq)]
pub struct Item {
    pub schema: String,
    pub name: String,
    pub kind: &'static str,
    pub id: Option<i32>,
}
fn kind(code: &str) -> &'static str {
    match code {
        "U" => "Table",
        "P" | "PC" => "Procedure",
        "V" => "View",
        "FN" | "TF" | "IF" | "FS" | "FT" => "Function",
        "TR" | "TA" => "Trigger",
        "SN" => "Synonym",
        _ => "Other",
    }
}
impl Item {
    pub fn from_object(o: &Object) -> Self {
        Self {
            schema: o.schema.clone(),
            name: o.name.clone(),
            id: None,
            kind: match o.kind {
                Kind::Table => "Table",
                Kind::Procedure => "Procedure",
                Kind::View => "View",
                Kind::Function => "Function",
            },
        }
    }
    pub fn object(&self) -> Option<Object> {
        let kind = match self.kind {
            "Table" => Kind::Table,
            "Procedure" => Kind::Procedure,
            "View" => Kind::View,
            "Function" => Kind::Function,
            _ => return None,
        };
        Some(Object {
            schema: self.schema.clone(),
            name: self.name.clone(),
            kind,
            columns: vec![],
        })
    }
    pub fn label(&self) -> String {
        if self.schema.is_empty() {
            return format!("DATABASE::{}", quote(&self.name));
        }
        format!("{}.{}", quote(&self.schema), quote(&self.name))
    }
    fn row(row: &Row, index: usize) -> Result<Self> {
        Ok(Self {
            schema: row.get::<&str, _>(0).ok_or(READ)?.into(),
            name: row.get::<&str, _>(1).ok_or(READ)?.into(),
            kind: kind(row.get(2).ok_or(READ)?),
            id: Some(row.get(index).ok_or(READ)?),
        })
    }
}

const LOOKUP: &str = r#"
SELECT s.name, o.name, RTRIM(o.type), o.object_id,
    CONVERT(varchar(23),o.create_date,121),CONVERT(varchar(23),o.modify_date,121),
    CASE WHEN @P3=1 AND DATALENGTH(m.definition)<=1048576 THEN m.definition END,
    DATALENGTH(m.definition),HAS_PERMS_BY_NAME(QUOTENAME(s.name)+N'.'+QUOTENAME(o.name),'OBJECT','VIEW DEFINITION'),
    OBJECTPROPERTY(o.object_id,'IsEncrypted')
FROM sys.objects o JOIN sys.schemas s ON o.schema_id=s.schema_id
LEFT JOIN sys.sql_modules m ON m.object_id=o.object_id
WHERE o.is_ms_shipped=0 AND s.name=@P1 AND o.name=@P2
UNION ALL
SELECT N'', t.name, RTRIM(t.type), t.object_id,
    CONVERT(varchar(23),t.create_date,121),CONVERT(varchar(23),t.modify_date,121),
    CASE WHEN @P3=1 AND DATALENGTH(m.definition)<=1048576 THEN m.definition END,
    DATALENGTH(m.definition),HAS_PERMS_BY_NAME(DB_NAME(),'DATABASE','VIEW DEFINITION'),
    OBJECTPROPERTY(t.object_id,'IsEncrypted')
FROM sys.triggers t LEFT JOIN sys.sql_modules m ON m.object_id=t.object_id
WHERE DATALENGTH(@P1)=0 AND t.parent_class=0 AND t.is_ms_shipped=0 AND t.type='TR' AND t.name=@P2"#;

async fn lookup(db: &mut Client, item: &Item, source: bool) -> Result<Row> {
    let row = db
        .query(LOOKUP, &[&item.schema, &item.name, &source])
        .await
        .map_err(|_| READ)?
        .into_first_result()
        .pop()
        .ok_or(GONE)?;
    let found = Item::row(&row, 3)?;
    if item.id.is_some() && item.id != found.id
        || (Item {
            id: found.id,
            ..item.clone()
        }) != found
    {
        return Err(GONE.into());
    }
    Ok(row)
}

pub struct Definition {
    pub item: Item,
    pub created: String,
    pub modified: String,
    pub parameters: Vec<String>,
    pub source: String,
    pub note: &'static str,
}

pub async fn definition(
    db: &mut Client,
    item: &Item,
    expected: Option<[u8; 32]>,
) -> Result<Definition> {
    let row = lookup(db, item, true).await?;
    let item = Item::row(&row, 3)?;
    let source = row.get::<&str, _>(6).unwrap_or("");
    if expected.is_some_and(|digest| digest[..] != Sha256::digest(source)[..]) {
        return Err(CHANGED.into());
    }
    let note = if !source.is_empty() {
        ""
    } else if row.get::<i64, _>(7).is_some_and(|v| v > 1048576) {
        "Source exceeds 1 MiB."
    } else if row.get::<i32, _>(8) != Some(1) {
        "Source hidden · Check VIEW DEFINITION."
    } else if row.get::<i32, _>(9) == Some(1) {
        "Encrypted definition."
    } else {
        "No SQL definition available."
    };
    let mut parameters = vec![];
    if matches!(item.kind, "Procedure" | "Function") {
        let rows = db
            .query(
                include_str!("script_fields.sql"),
                &[&item.id.ok_or(GONE)?, &true],
            )
            .await
            .map_err(|_| READ)?
            .into_first_result();
        for r in rows {
            let mut line = format!(
                "{} {}",
                r.get::<&str, _>(0).unwrap_or("?"),
                r.get::<&str, _>(1)
                    .or_else(|| r.get(3))
                    .unwrap_or("(type unavailable)")
            );
            if r.get::<bool, _>(6) == Some(true) {
                line.push_str(" = ");
                line.push_str(r.get(5).unwrap_or("NULL"));
            }
            if r.get::<bool, _>(2) == Some(true) {
                line.push_str(" OUTPUT")
            }
            if r.get::<bool, _>(7) == Some(true) {
                line.push_str(" READONLY")
            }
            parameters.push(line);
        }
    }
    Ok(Definition {
        item,
        created: row.get::<&str, _>(4).unwrap_or("—").into(),
        modified: row.get::<&str, _>(5).unwrap_or("—").into(),
        parameters,
        source: source.into(),
        note,
    })
}

pub struct Edges {
    pub item: Item,
    pub outbound: Vec<Item>,
    pub inbound: Vec<Item>,
    pub possible_outbound: Vec<Item>,
    pub possible_inbound: Vec<Item>,
    pub partial: bool,
}
pub async fn dependencies(db: &mut Client, item: &Item) -> Result<Edges> {
    let item = Item::row(&lookup(db, item, false).await?, 3)?;
    let denied = "Dependencies require database and object VIEW DEFINITION and catalog SELECT.";
    let rows = db
        .query(
            include_str!("dependencies.sql"),
            &[&item.label(), &item.id.ok_or(GONE)?, &501i32],
        )
        .await
        .map_err(|_| denied)?
        .into_first_result();
    let mut edges = Edges {
        item,
        outbound: vec![],
        inbound: vec![],
        possible_outbound: vec![],
        possible_inbound: vec![],
        partial: rows.len() > LIMIT,
    };
    for row in rows.iter().take(LIMIT) {
        let dir = row.get::<&str, _>(3).ok_or(denied)?;
        let other = Item::row(row, 4)?;
        let (outbound, inbound) = match row.get::<&str, _>(5) {
            Some("confirmed") => (&mut edges.outbound, &mut edges.inbound),
            Some("possible") => (&mut edges.possible_outbound, &mut edges.possible_inbound),
            _ => return Err(READ.into()),
        };
        match dir {
            "outbound" => outbound.push(other),
            "inbound" => inbound.push(other),
            "self" => {
                outbound.push(other.clone());
                inbound.push(other);
            }
            _ => return Err(READ.into()),
        }
    }
    Ok(edges)
}

#[derive(Default, Clone)]
pub struct Filter {
    pub term: String,
    pub schema: String,
    pub kind: usize,
}
pub const TYPES: [&str; 5] = ["All", "Procedure", "View", "Function", "Trigger"];
pub struct Hit {
    pub line: usize,
    pub column: usize,
    pub before: String,
    pub after: String,
}
pub struct Group {
    pub item: Item,
    pub digest: [u8; 32],
    pub hits: Vec<Hit>,
}
#[derive(Default)]
pub struct Matches {
    pub groups: Vec<Group>,
    pub count: usize,
    pub partial: bool,
    pub hidden: bool,
}

impl Matches {
    pub fn collect(&mut self, item: Item, source: &str, term: &str) {
        if term.is_empty() {
            return;
        }
        let mut hits = vec![];
        'lines: for (line, s) in source.lines().enumerate() {
            let mut start = 0;
            let mut column = 0;
            while let Some(offset) = s[start..].find(term) {
                if self.count == LIMIT {
                    self.partial = true;
                    break 'lines;
                }
                let pos = start + offset;
                column += s[start..pos].chars().count();
                let first = s[..pos].char_indices().rev().nth(15).map_or(0, |(i, _)| i);
                hits.push(Hit {
                    line,
                    column,
                    before: s[first..pos].into(),
                    after: s[pos + term.len()..].chars().take(40).collect(),
                });
                self.count += 1;
                // Advance one scalar so overlapping matches remain reachable.
                start = pos + term.chars().next().unwrap().len_utf8();
                column += 1;
            }
        }
        if !hits.is_empty() {
            self.groups.push(Group {
                item,
                digest: Sha256::digest(source).into(),
                hits,
            })
        }
    }
}
pub async fn search(db: &mut Client, f: &Filter) -> Result<Matches> {
    if f.term.is_empty()
        || [&f.term, &f.schema]
            .into_iter()
            .any(|s| s.encode_utf16().count() > 128 || s.chars().any(char::is_control))
    {
        return Err("Use a literal and optional schema of up to 128 UTF-16 units.".into());
    }
    let kind = ["", "P", "V", "F", "TR"].get(f.kind).ok_or(READ)?;
    let rows = db
        .query(
            include_str!("definition_search.sql"),
            &[&f.term, &f.schema, kind],
        )
        .await
        .map_err(|_| READ)?
        .into_first_result();
    let mut result = Matches::default();
    for row in rows {
        if row.get::<i32, _>(3).is_none() {
            result.hidden = true;
            continue;
        }
        if let Some(source) = row.get::<&str, _>(4) {
            result.collect(Item::row(&row, 3)?, source, &f.term)
        } else {
            result.partial = true
        }
    }
    Ok(result)
}

pub struct Cache {
    pub item: Item,
    pub data: Result<Option<Calls>>,
}
pub struct Calls {
    pub plans: i32,
    pub runs: i64,
    pub since: String,
    pub last: String,
    pub average: [f64; 3],
    pub maximum: [f64; 3],
}
const STATS: &str = "SELECT COUNT(*), SUM(execution_count),CONVERT(varchar(23),MIN(cached_time),121),
    CONVERT(varchar(23),MAX(last_execution_time),121),
    SUM(CONVERT(float,total_elapsed_time)),SUM(CONVERT(float,total_worker_time)),SUM(CONVERT(float,total_logical_reads)),
    MAX(max_elapsed_time),MAX(max_worker_time),MAX(max_logical_reads)
    FROM sys.dm_exec_procedure_stats WHERE database_id=DB_ID() AND object_id=@P1";

fn averages(totals: [f64; 3], runs: i64) -> Option<[f64; 3]> {
    if runs <= 0 {
        return None;
    }
    let n = runs as f64;
    Some([totals[0] / n / 1000., totals[1] / n / 1000., totals[2] / n])
}

fn calls(row: &Row) -> Result<Option<Calls>> {
    let Some(runs) = row.get::<i64, _>(1) else {
        return Ok(None);
    };
    let totals = [
        row.get(4).ok_or(READ)?,
        row.get(5).ok_or(READ)?,
        row.get(6).ok_or(READ)?,
    ];
    let Some(average) = averages(totals, runs) else {
        return Ok(None);
    };
    let max = |i: usize| row.get::<i64, _>(i).map(|v| v as f64).ok_or(READ);
    Ok(Some(Calls {
        plans: row.get(0).ok_or(READ)?,
        runs,
        since: row.get::<&str, _>(2).unwrap_or("—").into(),
        last: row.get::<&str, _>(3).unwrap_or("—").into(),
        average,
        maximum: [max(7)? / 1000., max(8)? / 1000., max(9)?],
    }))
}
pub(super) async fn procedure(db: &mut Client, item: &Item) -> Result<Item> {
    let row = lookup(db, item, false).await?;
    if item.kind != "Procedure" {
        return Err(GONE.into());
    }
    if row.get::<i32, _>(8) != Some(1) {
        return Err("Performance requires VIEW DEFINITION on this procedure.".into());
    }
    Item::row(&row, 3)
}
pub async fn cache(db: &mut Client, item: &Item) -> Result<Cache> {
    let item = procedure(db, item).await?;
    let data = match db.query(STATS, &[&item.id.ok_or(GONE)?]).await {
        Ok(results) => calls(results.into_first_result().first().ok_or(READ)?),
        Err(_) => Err("Cache unavailable · Check VIEW SERVER PERFORMANCE STATE or STATE.".into()),
    };
    Ok(Cache { item, data })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn weighted_calls_and_missing_measurements() {
        // One 10 ms call and nine 2 ms calls on another cached plan.
        assert_eq!(
            averages([10000. + 9. * 2000., 5000., 0.], 10),
            Some([2.8, 0.5, 0.])
        );
        assert_eq!(averages([0.; 3], 0), None);
    }
    #[test]
    fn overlapping_literal_hits_use_scalar_columns_and_original_lines() {
        let item = Item {
            schema: "dbo".into(),
            name: "t".into(),
            kind: "Trigger",
            id: Some(1),
        };
        let mut m = Matches::default();
        m.collect(item.clone(), "\r\n😀å%_[%_[\n%_[", "%_[");
        assert_eq!(
            m.groups[0]
                .hits
                .iter()
                .map(|h| (h.line, h.column))
                .collect::<Vec<_>>(),
            [(1, 2), (1, 5), (2, 0)]
        );
        let mut m = Matches::default();
        m.collect(item.clone(), &"a".repeat(LIMIT + 1), "aa");
        assert_eq!(m.count, LIMIT);
        assert!(!m.partial);
        m.collect(item, "aa", "aa");
        assert!(m.partial);
    }
}
