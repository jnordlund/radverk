//! A grid write is derived only from metadata and rows read by a fixed preview.
mod csv;
mod rows;
pub use csv::{CsvMapping, CsvPlan, create};
pub use rows::{Input, InputColumn, RowPlan};

use super::{Login, Object, browse::Page, quote, read_grid};
use crate::{
    grid::{Grid, Row, Value},
    storage::{Profile, Result},
};
use mssql_rs::{Client, ToSql};
use std::{sync::Arc, time::Duration};
use tokio::time::timeout;

const METADATA: &str = "Cannot verify table metadata.";
const STALE: &str = "Table changed. Reload preview.";
const CONFLICT: &str = "Row changed or deleted. Press r to reload.";
const UNKNOWN: &str = "Outcome unknown. Check the table before retrying.";
const RELOAD: &str = "Committed. Reload failed. Press r to read again.";
const LIMIT: Duration = Duration::from_secs(20);

// An invisible column may be part of the key or needed for concurrency checks.
// Reject such tables, masked data and encrypted columns rather than guessing.
const COLUMNS: &str = r#"
SELECT o.object_id, CONVERT(nvarchar(23), o.modify_date, 121),
 c.name, ty.name, c.max_length, c.is_nullable, c.is_computed,
 CAST(CASE WHEN c.is_identity=1 OR c.generated_always_type<>0 OR c.is_column_set=1
    THEN 1 ELSE 0 END AS bit),
 CAST(CASE WHEN EXISTS (
    SELECT 1 FROM sys.indexes i JOIN sys.index_columns k
    ON k.object_id=i.object_id AND k.index_id=i.index_id
    WHERE i.object_id=o.object_id AND i.is_primary_key=1 AND k.key_ordinal>0
      AND k.column_id=c.column_id) THEN 1 ELSE 0 END AS bit),
 OBJECTPROPERTY(o.object_id,'TableHasUpdateTrigger'),
 CAST(HAS_PERMS_BY_NAME(@P1,'OBJECT','UPDATE',QUOTENAME(c.name),'COLUMN') AS int),
 CAST(CASE WHEN c.is_hidden=1 OR c.is_masked=1 OR c.encryption_type IS NOT NULL
    OR c.is_filestream=1 THEN 1 ELSE 0 END AS bit),
 CAST(CASE WHEN c.default_object_id<>0 THEN 1 ELSE 0 END AS bit),
 HAS_PERMS_BY_NAME(@P1,'OBJECT','INSERT'), HAS_PERMS_BY_NAME(@P1,'OBJECT','DELETE'),
 OBJECTPROPERTY(o.object_id,'TableHasInsertTrigger'),
 OBJECTPROPERTY(o.object_id,'TableHasDeleteTrigger'),
 OBJECTPROPERTY(o.object_id,'TableHasForeignRef'), c.precision, c.scale
FROM sys.tables o JOIN sys.columns c ON c.object_id=o.object_id
JOIN sys.types ty ON ty.user_type_id=c.user_type_id
WHERE o.object_id=OBJECT_ID(@P1,'U') AND o.is_memory_optimized=0
ORDER BY c.column_id"#;

#[derive(Debug)]
struct Field {
    name: String,
    kind: String,
    bytes: i16,
    precision: u8,
    scale: u8,
    nullable: bool,
    computed: bool,
    generated: bool,
    key: bool,
    permitted: bool,
    has_default: bool,
}

#[derive(Debug)]
pub struct Table {
    object: Object,
    name: String,
    database: String,
    id: i32,
    modified: String,
    fields: Vec<Field>,
    version: Option<usize>,
    insert: Result<()>,
    delete: Result<()>,
}

pub type Preview = (Grid, Result<Arc<Table>>);

pub async fn load(db: &mut Client, object: &Object) -> Result<Preview> {
    Ok(load_page(db, object, Page::default()).await?.preview)
}

pub struct Loaded {
    pub preview: Preview,
    pub page: Page,
    pub sql: String,
}

/// Keep the same origin checks for generated previews and editor results.
pub fn read_page(
    profile: &Profile,
    login: Login,
    object: &Object,
    page: Page,
) -> Result<(Loaded, Box<super::execution::Origin>)> {
    super::read_using(profile, login, async |db| {
        let generation = db.inner_mut().database_change_count();
        let mut origin = Box::new(super::execution::Origin::new(
            profile,
            db.inner_mut().database(),
        ));
        let loaded = load_page(db, object, page).await?;
        origin.sets.push(db.inner_mut().database().to_owned());
        origin.mixed = db.inner_mut().database_change_count() != generation;
        Ok((loaded, origin))
    })
}

pub async fn load_page(db: &mut Client, object: &Object, mut page: Page) -> Result<Loaded> {
    let table = inspect(db, object).await;
    let (grid, sql) = page.fetch(db, object).await?;
    let table = table.and_then(|t| {
        if !t.matches(&grid) {
            return Err(STALE.into());
        }
        Ok(Arc::new(t))
    });
    Ok(Loaded {
        preview: (grid, table),
        page,
        sql,
    })
}

async fn inspect(db: &mut Client, obj: &Object) -> Result<Table> {
    if obj.kind != super::Kind::Table {
        return Err("Views are read only.".into());
    }
    let name = format!("{}.{}", quote(&obj.schema), quote(&obj.name));
    let rows = db
        .query(COLUMNS, &[&name])
        .await
        .map_err(|_| METADATA)?
        .into_first_result();
    let first = rows.first().ok_or(METADATA)?;
    if first.get::<i32, _>(9).ok_or(METADATA)? != 0 {
        return Err("Table has an UPDATE trigger.".into());
    }
    let mut table = Table {
        object: obj.clone(),
        name,
        database: db.inner_mut().database().to_owned(),
        id: first.get(0).ok_or(METADATA)?,
        modified: first.get::<&str, _>(1).ok_or(METADATA)?.into(),
        fields: vec![],
        version: None,
        insert: if first.get::<i32, _>(13) != Some(1) {
            Err("No INSERT permission.".into())
        } else if first.get::<i32, _>(15) != Some(0) {
            Err("Cannot insert with an INSERT trigger.".into())
        } else {
            Ok(())
        },
        delete: if first.get::<i32, _>(14) != Some(1) {
            Err("No DELETE permission.".into())
        } else if first.get::<i32, _>(16) != Some(0) {
            Err("Cannot delete with a DELETE trigger.".into())
        } else if first.get::<i32, _>(17) != Some(0) {
            Err("Delete blocked. Another foreign key references this table.".into())
        } else {
            Ok(())
        },
    };
    for row in rows {
        if row.get::<bool, _>(11) != Some(false) {
            return Err("Hidden, masked or protected columns.".into());
        }
        let field = Field {
            name: row.get::<&str, _>(2).ok_or(METADATA)?.into(),
            kind: row.get::<&str, _>(3).ok_or(METADATA)?.into(),
            bytes: row.get(4).ok_or(METADATA)?,
            precision: row.get(18).ok_or(METADATA)?,
            scale: row.get(19).ok_or(METADATA)?,
            nullable: row.get(5).ok_or(METADATA)?,
            computed: row.get(6).ok_or(METADATA)?,
            generated: row.get(7).ok_or(METADATA)?,
            key: row.get(8).ok_or(METADATA)?,
            has_default: row.get(12).ok_or(METADATA)?,
            permitted: row.get::<i32, _>(10) == Some(1),
        };
        if field.name.chars().any(char::is_control) {
            return Err(METADATA.into());
        }
        if matches!(field.kind.as_str(), "timestamp" | "rowversion") {
            table.version = Some(table.fields.len());
        }
        table.fields.push(field);
    }
    if !table.fields.iter().any(|c| c.key) {
        return Err("No primary key.".into());
    }
    for field in &table.fields {
        if field.key && (!field.supported() || field.computed) {
            return Err("Unsupported primary key.".into());
        }
        if table.version.is_none() && !field.computed && !field.csv_supported() {
            return Err("Cannot compare full row safely. No rowversion.".into());
        }
    }
    Ok(table)
}

type Param = Box<dyn ToSql>;

impl Field {
    fn csv_supported(&self) -> bool {
        self.supported() || matches!(self.kind.as_str(), "date" | "decimal" | "numeric")
    }
    fn supported(&self) -> bool {
        matches!(
            self.kind.as_str(),
            "tinyint" | "smallint" | "int" | "bigint" | "bit" | "uniqueidentifier" | "nvarchar"
        )
    }
    fn bind(&self, text: Option<&str>) -> Result<Param> {
        if text.is_none() && !self.nullable {
            return Err("This column does not allow NULL.".into());
        }
        macro_rules! parsed {
            ($ty:ty) => {
                Box::new(
                    text.map(str::parse::<$ty>)
                        .transpose()
                        .map_err(|_| "Invalid value or outside column range.")?,
                )
            };
        }
        Ok(match self.kind.as_str() {
            "tinyint" => parsed!(u8),
            "smallint" => parsed!(i16),
            "int" => parsed!(i32),
            "bigint" => parsed!(i64),
            "uniqueidentifier" => parsed!(uuid::Uuid),
            "bit" => Box::new(match text {
                None => None,
                Some("true" | "1") => Some(true),
                Some("false" | "0") => Some(false),
                _ => return Err("Use 0, 1, true or false.".into()),
            }),
            "nvarchar" => {
                if self.bytes >= 0
                    && text.is_some_and(|s| s.encode_utf16().count() > self.bytes as usize / 2)
                {
                    return Err("Text exceeds the column length.".into());
                }
                Box::new(text.map(String::from))
            }
            "timestamp" | "rowversion" => {
                let hex = text
                    .and_then(|s| s.strip_prefix("0x"))
                    .filter(|s| s.len() == 16 && s.is_ascii())
                    .ok_or(STALE)?;
                let bytes = (0..16)
                    .step_by(2)
                    .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).map_err(|_| STALE))
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                Box::new(bytes)
            }
            _ => return Err("Unsupported column type.".into()),
        })
    }
    fn condition(&self, value: &Value, params: &mut Vec<Param>) -> Result<String> {
        let name = quote(&self.name);
        if *value == Value::Null {
            if self.key
                || !self.nullable
                || matches!(self.kind.as_str(), "timestamp" | "rowversion")
            {
                return Err(STALE.into());
            }
            return Ok(format!("{name} IS NULL"));
        }
        params.push(self.bind(Some(&value.raw()))?);
        let p = params.len();
        Ok(if self.kind == "nvarchar" {
            format!(
                "(DATALENGTH({name})=DATALENGTH(@P{p}) AND CONVERT(varbinary(max),{name})=CONVERT(varbinary(max),@P{p}))"
            )
        } else {
            format!("{name}=@P{p}")
        })
    }
}

#[derive(Clone, Copy)]
enum Operation {
    Update,
    Insert,
    Import(usize),
    Delete,
}

impl Operation {
    fn guard(self) -> &'static str {
        match self {
            Self::Update => "OBJECTPROPERTY(object_id,'TableHasUpdateTrigger')=0",
            Self::Insert | Self::Import(_) => "OBJECTPROPERTY(object_id,'TableHasInsertTrigger')=0",
            Self::Delete => {
                "OBJECTPROPERTY(object_id,'TableHasDeleteTrigger')=0 AND OBJECTPROPERTY(object_id,'TableHasForeignRef')=0"
            }
        }
    }
}

impl Plan {
    pub fn template(&self) -> &str {
        &self.statement
    }
}
pub struct Plan {
    pub review: String,
    table: Arc<Table>,
    operation: Operation,
    statement: String,
    key: String,
    key_count: usize,
    params: Vec<Param>,
}

impl Table {
    pub fn key_columns(&self) -> impl Iterator<Item = usize> {
        self.fields
            .iter()
            .enumerate()
            .filter_map(|(i, f)| f.key.then_some(i))
    }

    fn matches(&self, grid: &Grid) -> bool {
        self.fields
            .iter()
            .map(|f| &f.name)
            .eq(grid.cols.iter().map(|c| &c.name))
    }

    pub fn bit(&self, index: usize) -> bool {
        self.fields.get(index).is_some_and(|f| f.kind == "bit")
    }
    // CSV appends need no optimistic row comparison. Continue rejecting
    // individual row mutations if a full row cannot be compared safely.
    fn require_comparable(&self) -> Result<()> {
        if self.version.is_none() && self.fields.iter().any(|f| !f.computed && !f.supported()) {
            return Err("Cannot compare full row safely. No rowversion.".into());
        }
        Ok(())
    }
    pub fn column(&self, index: usize) -> Result<String> {
        self.require_comparable()?;
        let f = self.fields.get(index).ok_or(STALE)?;
        if f.key {
            return Err("Primary key columns are read only.".into());
        }
        if f.computed || f.generated || Some(index) == self.version {
            return Err("Generated column is read only.".into());
        }
        if !f.permitted {
            return Err("No UPDATE permission on this column.".into());
        }
        if !f.supported() {
            return Err("Unsupported column type.".into());
        }
        Ok(format!("{} · {} ({})", self.name, quote(&f.name), f.kind))
    }

    fn predicate(&self, row: &Row, replacements: Vec<Param>) -> Result<Predicate> {
        self.require_comparable()?;
        if row.len() != self.fields.len() {
            return Err(STALE.into());
        }
        let mut params = vec![];
        let mut conditions = vec![];
        let mut keys = vec![];
        for (field, value) in self.fields.iter().zip(row).filter(|(field, _)| field.key) {
            conditions.push(field.condition(value, &mut params)?);
            keys.push(format!("{} = {:?}", quote(&field.name), value.raw()));
        }
        let key = conditions.join(" AND ");
        let key_count = params.len();
        params.extend(replacements);
        for (i, field) in self.fields.iter().enumerate() {
            let compare = self
                .version
                .map_or(!field.key && !field.computed, |v| v == i);
            if compare {
                conditions.push(field.condition(&row[i], &mut params)?);
            }
        }
        let guard = self.version.map_or("original row".into(), |v| {
            format!("rowversion {}", row[v].raw())
        });
        Ok(Predicate {
            key,
            key_count,
            keys,
            params,
            conditions,
            guard,
        })
    }

    pub fn plan(self: &Arc<Self>, row: &Row, index: usize, new: Option<&str>) -> Result<Plan> {
        self.plan_changes(row, &[(index, new)])
    }

    pub fn plan_changes(
        self: &Arc<Self>,
        row: &Row,
        changes: &[(usize, Option<&str>)],
    ) -> Result<Plan> {
        self.require_comparable()?;
        if row.len() != self.fields.len() {
            return Err(STALE.into());
        }
        if changes.is_empty() {
            return Err("Value unchanged.".into());
        }
        let mut values = vec![];
        let mut details = vec![];
        let mut seen = std::collections::BTreeSet::new();
        for &(index, new) in changes {
            let label = self.column(index)?;
            if !seen.insert(index) {
                return Err("Column repeated.".into());
            }
            let old = &row[index];
            if (*old == Value::Null && new.is_none())
                || (*old != Value::Null && new == Some(&old.raw()))
            {
                return Err("Value unchanged.".into());
            }
            values.push(self.fields[index].bind(new)?);
            let before = if *old == Value::Null {
                "NULL".into()
            } else {
                format!("{:?}", old.raw())
            };
            let after = new.map_or("NULL".into(), |s| format!("{s:?}"));
            details.push(format!("{label}\nOld   {before}\nNew   {after}"));
        }
        let Predicate {
            key,
            key_count,
            keys,
            params,
            conditions,
            guard,
        } = self.predicate(row, values)?;
        let assignments = changes
            .iter()
            .enumerate()
            .map(|(i, (column, _))| {
                format!(
                    "{}=@P{}",
                    quote(&self.fields[*column].name),
                    key_count + i + 1
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        let update = format!(
            "UPDATE {} SET {assignments}\nOUTPUT 1 AS changed\nWHERE {};",
            self.name,
            conditions.join(" AND ")
        );
        let review = format!(
            "Key   {}\n{}\nCheck {guard}\n\n{update}",
            keys.join(", "),
            details.join("\n")
        );
        Ok(Plan {
            review,
            table: self.clone(),
            operation: Operation::Update,
            statement: update,
            key,
            key_count,
            params,
        })
    }
}

struct Predicate {
    key: String,
    key_count: usize,
    keys: Vec<String>,
    params: Vec<Param>,
    conditions: Vec<String>,
    guard: String,
}

fn write_once<T>(
    profile: &Profile,
    login: Login,
    action: impl AsyncFnOnce(&mut Client) -> Result<T>,
) -> Result<T> {
    let cfg = login(profile)?;
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| "Cannot start SQL worker.")?
        .block_on(async {
            let mut db = timeout(LIMIT, Client::connect(&cfg))
                .await
                .map_err(|_| "Login timed out. Nothing sent.")?
                .map_err(|e| {
                    super::kerberos::connection_error(
                        profile.kerberos,
                        e,
                        "Cannot connect. Nothing sent.",
                    )
                })?;
            action(&mut db).await
        })
}

impl Plan {
    pub fn save(self, profile: &Profile, login: Login) -> Result<Arc<Row>> {
        write_once(profile, login, async move |db| self.apply(db).await)
    }

    // Run once on a dedicated connection. Any timeout discards that connection.
    pub async fn apply(self, db: &mut Client) -> Result<Arc<Row>> {
        self.commit(db).await?;
        let t = &self.table;
        let reload = format!("SELECT TOP (2) * FROM {} WHERE {};", t.name, self.key);
        let reload_params: Vec<&dyn ToSql> = self.params[..self.key_count]
            .iter()
            .map(|p| p.as_ref())
            .collect();
        let grid = timeout(
            LIMIT,
            read_grid(db.query_compat(reload, &reload_params), &t.object),
        )
        .await
        .map_err(|_| RELOAD)?
        .map_err(|_| RELOAD)?;
        if grid.rows.len() != 1 || !t.matches(&grid) {
            return Err(RELOAD.into());
        }
        Ok(grid.rows.into_iter().next().unwrap())
    }
    async fn commit(&self, db: &mut Client) -> Result<()> {
        if db.inner_mut().database() != self.table.database
            || db.inner_mut().has_active_transaction()
        {
            return Err("Unexpected session. Nothing sent.".into());
        }
        let t = &self.table;
        let mut params: Vec<&dyn ToSql> = self.params.iter().map(|p| p.as_ref()).collect();
        let n = params.len();
        params.extend([&t.name as &dyn ToSql, &t.id, &t.modified]);
        // Keep a lock through the metadata check and write. Inserts can have
        // generated keys, so lock one existing row or the empty range instead.
        let expected = match self.operation {
            Operation::Import(count) => count,
            _ => 1,
        };
        let predicate = if matches!(self.operation, Operation::Insert | Operation::Import(_)) {
            String::new()
        } else {
            format!(" WHERE {}", self.key)
        };
        let sql = format!(
            r#"SET XACT_ABORT ON;
SET NOCOUNT ON;
SET LOCK_TIMEOUT 5000;
BEGIN TRY
  BEGIN TRANSACTION;
  DECLARE @found bit;
  SELECT TOP (1) @found=1 FROM {} WITH (UPDLOCK,HOLDLOCK){predicate};
  IF NOT EXISTS (SELECT 1 FROM sys.tables WHERE object_id=OBJECT_ID(@P{},'U')
    AND object_id=@P{} AND CONVERT(nvarchar(23),modify_date,121)=@P{}
    AND {})
    THROW 51041, 'Table changed', 1;
  {}
  IF @@ROWCOUNT<>{expected} OR XACT_STATE()<>1 OR @@TRANCOUNT<>1
    THROW 51042, 'Conflict', 1;
  COMMIT TRANSACTION;
  SELECT 1 AS committed;
END TRY
BEGIN CATCH
  IF XACT_STATE()<>0 ROLLBACK TRANSACTION;
  THROW;
END CATCH"#,
            t.name,
            n + 1,
            n + 2,
            n + 3,
            self.operation.guard(),
            self.statement
        );
        let result = timeout(LIMIT, db.query(sql, &params))
            .await
            .map_err(|_| UNKNOWN)?;
        let sets = match result {
            Ok(r) => r.into_results(),
            Err(mssql_rs::Error::Tds(mssql_tds::error::Error::SqlServerError { diagnostics })) => {
                return Err(match diagnostics.errors.first().map(|e| e.number) {
                    Some(51041) => STALE,
                    Some(51042) if matches!(self.operation, Operation::Import(_)) => {
                        "Unexpected row count. Import rolled back."
                    }
                    Some(51042) => CONFLICT,
                    Some(208) if matches!(self.operation, Operation::Import(_)) => {
                        "Check the table and OPENJSON support (compatibility 130+)."
                    }
                    Some(229 | 230) => "Write permission denied.",
                    Some(2601 | 2627) => "Duplicate key. Reload preview.",
                    Some(547) => "Constraint violation. Reload preview.",
                    Some(1222) => "Lock timed out. Reload preview.",
                    _ => "SQL Server rejected the change. Reload preview.",
                }
                .into());
            }
            Err(_) => return Err(UNKNOWN.into()),
        };
        if sets.len() != 2
            || sets[0].len() != expected
            || sets[1].len() != 1
            || !sets
                .iter()
                .flatten()
                .all(|row| row.get::<i32, _>(0) == Some(1))
        {
            return Err(UNKNOWN.into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Arc<Table> {
        let field = |name: &str, kind: &str, key: bool| Field {
            name: name.into(),
            kind: kind.into(),
            bytes: 8,
            precision: 5,
            scale: 2,
            nullable: !key,
            key,
            computed: false,
            generated: false,
            permitted: true,
            has_default: false,
        };
        Arc::new(Table {
            object: Object {
                schema: "dbo".into(),
                name: "Items".into(),
                kind: super::super::Kind::Table,
                columns: vec![],
            },
            name: "[dbo].[Items]".into(),
            database: "Sample".into(),
            id: 1,
            modified: String::new(),
            fields: vec![
                field("id", "int", true),
                field("note", "nvarchar", false),
                field("count", "tinyint", false),
            ],
            version: None,
            insert: Ok(()),
            delete: Ok(()),
        })
    }

    #[test]
    fn swedish_append_respects_destination_scale_and_keeps_text_literal() {
        let mut table = fixture();
        let fields = &mut Arc::get_mut(&mut table).unwrap().fields;
        fields[1].bytes = 24;
        fields[2].kind = "decimal".into();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("input.csv");
        std::fs::write(&path, "id;note;count\n1;001,20;12,50").unwrap();
        assert!(table.column(1).is_err());
        assert!(table.prepare_csv(path.clone()).is_err());
        let check = || table.check_csv_format(path.clone(), None, &mut String::new(), true);
        let plan = check().unwrap();
        assert!(plan.review().contains("001,20") && plan.review().contains("12.50"));
        for value in ["12,501", "+12,50", "1200,00", "001,20"] {
            std::fs::write(&path, format!("id;count\n1;{value}")).unwrap();
            assert!(check().is_err());
        }
        drop(plan);
        Arc::get_mut(&mut table).unwrap().fields[2].kind = "date".into();
        std::fs::write(&path, "id;count\n1;31/12/2026").unwrap();
        assert!(
            table
                .check_csv_format(path, None, &mut String::new(), true)
                .unwrap()
                .review()
                .contains("2026-12-31")
        );
    }

    #[test]
    fn csv_append_reports_every_invalid_cell_without_values_or_headers() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("input.csv");
        std::fs::write(
            &path,
            "id,ignored,count\n1,private,300\nprivate,private,400",
        )
        .unwrap();
        let table = fixture();
        let map = table.csv_mapping(path.clone()).unwrap();
        let mut report = String::new();
        assert!(
            table
                .check_csv(path, Some(&map), &mut report)
                .err()
                .unwrap()
                .contains("3 errors")
        );
        assert_eq!(report.lines().count(), 4);
        for pos in ["1,3,", "2,1,", "2,3,"] {
            assert!(report.contains(pos))
        }
        assert!(
            !report.contains("private") && !report.contains("ignored") && !report.contains("400")
        );
    }
    #[test]
    fn csv_mapping_checks_original_positions_required_fields_and_source_changes() {
        let table = fixture();
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("input.csv");
        std::fs::write(&path, "extra;key;desc\nprivate;7;ok").unwrap();
        let mut map = table.csv_mapping(path.clone()).unwrap();
        let prepare = |m: &CsvMapping| table.prepare_mapped_csv(path.clone(), Some(m));
        map.choices = vec![None, Some(0), Some(1)];
        let plan = prepare(&map).unwrap();
        assert!(plan.review().contains("ok") && !plan.review().contains("private"));
        map.choices[2] = Some(0);
        assert!(prepare(&map).err().unwrap().contains("Duplicate"));
        map.choices = vec![None, None, Some(1)];
        assert!(prepare(&map).err().unwrap().contains("Missing required"));
        std::fs::write(&path, "key;extra;desc\n7;private;ok").unwrap();
        assert!(prepare(&map).err().unwrap().contains("header changed"));
    }

    #[test]
    fn csv_checks_headers_quoting_and_all_rows_before_review() {
        let table = fixture();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rows.csv");
        for (data, expected) in [
            ("id\n", "no data"),
            ("note\nok", "Missing required"),
            ("ID\n1", "exactly"),
            ("id,\n1,2", "empty column"),
            ("id,id\n1,2", "Duplicate"),
            ("id,note\n1", "expected 2"),
            ("id,note\n1,\"x\"z", "quoting"),
            ("id,note\n1,\"x", "quoting"),
            ("id,note\n1,x\"y", "quoting"),
            ("id,note\n1,😀😀a", "length"),
            ("id\nNULL", "does not allow NULL"),
            ("id,count\n1,2\n2,256", "Data row 2, [count]"),
        ] {
            std::fs::write(&path, data).unwrap();
            let err = table.prepare_csv(path.clone()).err().unwrap();
            assert!(err.contains(expected), "{data:?}: {err}");
        }
        std::fs::write(
            &path,
            "\u{feff}\"note\";id\r\nNULL;1\r\n\"NULL\";2\r\n;3\r\n\"a;\"\"b\";4\r\n",
        )
        .unwrap();
        let plan = table.prepare_csv(path.clone()).unwrap();
        assert_eq!(plan.count, 4);
        assert!(
            plan.review()
                .contains("1   NULL | \"1\"\n2   \"NULL\" | \"2\"\n3   \"\" | \"3\"")
        );
        assert!(plan.review().contains(r#"4   "a;\"b" | "4""#));
        std::fs::write(&path, "id\n1\n\n2\r\n\r\n").unwrap();
        assert_eq!(table.prepare_csv(path.clone()).unwrap().count, 2);
        std::fs::write(&path, "id\n\n\n").unwrap();
        assert!(table.prepare_csv(path).err().unwrap().contains("no data"));
    }

    #[test]
    fn csv_rejects_invalid_encoding_and_oversized_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rows.csv");
        let error = || fixture().prepare_csv(path.clone()).err().unwrap();
        std::fs::write(&path, [0xff]).unwrap();
        assert!(error().contains("UTF-8"));
        std::fs::write(&path, format!("id\n{}", "1\n".repeat(10_001))).unwrap();
        assert!(error().contains("10,000"));
        std::fs::File::create(&path)
            .unwrap()
            .set_len(8 * 1024 * 1024 + 1)
            .unwrap();
        assert!(error().contains("8 MiB"));
    }

    #[test]
    fn bigint_and_nullable_bit_bind_at_their_boundaries() {
        let mut table = fixture();
        let field = &mut Arc::get_mut(&mut table).unwrap().fields[2];
        field.kind = "bigint".into();
        for n in [i64::MIN, i64::MAX] {
            field.bind(Some(&n.to_string())).unwrap();
        }
        assert!(field.bind(Some("9223372036854775808")).is_err());
        field.kind = "bit".into();
        for value in [None, Some("0"), Some("false")] {
            field.bind(value).unwrap();
        }
        assert!(field.bind(Some("2")).is_err());
    }

    #[test]
    fn generated_and_computed_fields_are_independently_read_only() {
        let mut table = fixture();
        let table = Arc::get_mut(&mut table).unwrap();
        assert!(table.column(1).is_ok());
        table.fields[1].generated = true;
        assert!(table.column(1).is_err());
        table.fields[1].generated = false;
        table.fields[1].computed = true;
        assert!(table.column(1).is_err());
    }

    #[test]
    fn preview_columns_must_match_in_order_and_count() {
        let table = fixture();
        let mut grid = Grid::new(
            table
                .fields
                .iter()
                .map(|f| crate::grid::Column::new(&f.name, &f.kind, 8))
                .collect(),
            vec![],
        );
        assert!(table.matches(&grid));
        grid.cols.swap(0, 1);
        assert!(!table.matches(&grid));
        grid.cols.swap(0, 1);
        grid.cols.pop();
        assert!(!table.matches(&grid));
    }

    #[test]
    fn binds_values_and_guards_nulls_and_exact_text() {
        let table = fixture();
        let row = vec![Value::Number(4), Value::Text("old ".into()), Value::Null];
        let plan = table.plan(&row, 1, Some("'--")).unwrap();
        assert!(!plan.statement.contains("'--"));
        assert!(plan.review.contains("'--"));
        assert!(plan.statement.contains("DATALENGTH([note])"));
        assert!(plan.statement.contains("[count] IS NULL"));
        assert_eq!(plan.params.len(), 3);
        assert!(table.plan(&row, 1, Some("old ")).is_err());
        assert!(table.plan(&row, 1, Some("😀😀")).is_ok());
        assert!(table.plan(&row, 1, Some("😀😀a")).is_err());
        assert!(table.plan(&row, 2, Some("256")).is_err());
        assert!(table.plan(&row, 2, Some("255")).is_ok());
        assert!(table.plan(&row, 0, Some("5")).is_err());
    }

    #[test]
    fn row_writes_bind_empty_text_and_compare_the_whole_original_row() {
        let table = fixture();
        let mut inputs = table.input_columns().unwrap();
        inputs[0].value = Input::Text("8".into());
        inputs[1].value = Input::Text("".into());
        inputs[2].value = Input::Null;
        let insert = table.insert_row(&inputs).unwrap();
        assert!(insert.review().contains("[note] = \"\" (@P2)"));
        assert!(insert.review().contains("[count] = NULL (@P3)"));
        assert!(insert.review().contains("VALUES (@P1, @P2, @P3)"));
        inputs[1].value = Input::Text("a\nb".into());
        assert!(table.insert_row(&inputs).is_err());
        inputs[1].value = Input::Text("too long".into());
        assert!(table.insert_row(&inputs).is_err());
        let row = vec![Value::Number(8), Value::Text("AB ".into()), Value::Null];
        let delete = table.delete_row(&row).unwrap();
        let (_, sql) = delete.review().split_once("DELETE FROM").unwrap();
        assert!(sql.contains("[id]=@P1") && sql.contains("[count] IS NULL"));
        assert!(sql.contains("DATALENGTH([note])") && !sql.contains("AB "));
        assert!(table.delete_row(&vec![]).is_err());
    }

    #[test]
    fn version_is_required_and_never_editable() {
        let mut table = fixture();
        let metadata = Arc::get_mut(&mut table).unwrap();
        metadata.fields[2].kind = "timestamp".into();
        metadata.version = Some(2);
        let mut row = vec![Value::Number(4), Value::Null, Value::Null];
        assert!(table.plan(&row, 1, Some("")).is_err());
        row[2] = Value::Text("0x0123456789ABCDEF".into());
        let plan = table.plan(&row, 1, Some("")).unwrap();
        assert!(plan.statement.contains("[count]=@P3"));
        assert!(!plan.statement.contains("[note] IS NULL"));
        assert!(table.column(2).is_err());
    }
}
