//! Schema drafts produce editor text only. Never rebuild a table to change it.
use super::{Client, Kind, Object, quote};
use crate::storage::Result;
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IndexRole {
    #[default]
    Off,
    Asc,
    Desc,
    Include,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Column {
    pub name: String,
    pub datatype: String,
    pub nullable: bool,
    pub identity: bool,
    pub default: String,
    pub primary: bool,
    pub dropped: bool,
    pub unique: bool,
    pub index: IndexRole,
    pub primary_order: Option<i32>,
}

#[derive(Default, Clone, PartialEq, Eq)]
pub struct Table {
    copy_source: Option<(String, String)>,
    pub schema: String,
    pub name: String,
    pub columns: Vec<Column>,
    original: Vec<Column>,
    defaults: Vec<Option<String>>,
    key: Vec<String>,
    version: Option<(i32, String)>,
    pub additive_only: bool,
}

pub struct Script {
    pub sql: String,
    pub risky: bool,
}

const UNSUPPORTED: &str = "Unsupported table metadata. No changes generated.";
const TYPE: &str = "Use a supported type and valid size, e.g. nvarchar(80) or decimal(12,2).";

fn identifier(s: &str) -> Result<()> {
    if s.is_empty()
        || s.trim() != s
        || s.encode_utf16().count() > 128
        || s.chars().any(char::is_control)
    {
        return Err("Use names of 1–128 characters without surrounding whitespace.".into());
    }
    Ok(())
}

pub(super) fn datatype(text: &str) -> Result<String> {
    let lower = text.trim().to_ascii_lowercase();
    let (base, args) = if let Some((base, args)) = lower.split_once('(') {
        (base.trim_end(), args.strip_suffix(')').ok_or(TYPE)?.trim())
    } else {
        return match lower.as_str() {
            "tinyint" | "smallint" | "int" | "bigint" | "bit" | "date" | "datetime"
            | "smalldatetime" | "money" | "smallmoney" | "real" | "float" | "uniqueidentifier"
            | "xml" => Ok(lower),
            "datetime2" | "datetimeoffset" | "time" => Ok(format!("{lower}(7)")),
            _ => Err(TYPE.into()),
        };
    };
    let number = |s: &str| s.trim().parse::<u16>().map_err(|_| TYPE);
    let params = match base {
        "varchar" | "nvarchar" | "varbinary" if args == "max" => "max".to_owned(),
        "char" | "varchar" | "nchar" | "nvarchar" | "binary" | "varbinary" => {
            let n = number(args)?;
            if !(1..=if base.starts_with('n') { 4000 } else { 8000 }).contains(&n) {
                return Err(TYPE.into());
            }
            n.to_string()
        }
        "numeric" | "decimal" => {
            let (p, s) = args.split_once(',').unwrap_or((args, "0"));
            let (p, s) = (number(p)?, number(s)?);
            if !(1..=38).contains(&p) || s > p {
                return Err(TYPE.into());
            }
            format!("{p},{s}")
        }
        "datetime2" | "datetimeoffset" | "time" if number(args)? <= 7 => number(args)?.to_string(),
        _ => return Err(TYPE.into()),
    };
    Ok(format!("{base}({params})"))
}

// Keep the form to single literal values and known zero-argument functions.
// More complex expressions can be written in the resulting editor tab.
fn simple_default(text: &str) -> bool {
    if text.is_empty() {
        return true;
    }
    if text.len() > 2048 || text.chars().any(char::is_control) {
        return false;
    }
    let mut s = text.trim();
    while let Some(inner) = s.strip_prefix('(').and_then(|s| s.strip_suffix(')')) {
        s = inner.trim();
    }
    if matches!(
        s.to_ascii_uppercase().as_str(),
        "GETDATE()"
            | "GETUTCDATE()"
            | "SYSDATETIME()"
            | "SYSUTCDATETIME()"
            | "NEWID()"
            | "NEWSEQUENTIALID()"
            | "CURRENT_TIMESTAMP"
    ) {
        return true;
    }
    if let Some(body) = s
        .strip_prefix(['N', 'n'])
        .unwrap_or(s)
        .strip_prefix('\'')
        .and_then(|s| s.strip_suffix('\''))
    {
        return !body.replace("''", "").contains('\'');
    }
    let digits = s.strip_prefix(['-', '+']).unwrap_or(s);
    digits.bytes().any(|b| b.is_ascii_digit())
        && digits.matches('.').count() <= 1
        && digits.bytes().all(|b| b.is_ascii_digit() || b == b'.')
}

impl Column {
    fn validate(&self) -> Result<()> {
        identifier(&self.name)?;
        let ty = datatype(&self.datatype)?;
        if self.identity
            && (!matches!(ty.as_str(), "int" | "bigint" | "smallint" | "tinyint")
                || self.nullable
                || !self.default.is_empty())
        {
            return Err("Identity needs a non-null integer without a default.".into());
        }
        if self.primary && (self.nullable || ty.ends_with("(max)") || ty == "xml") {
            return Err("Keys require NOT NULL and cannot use MAX or XML.".into());
        }
        if !simple_default(&self.default) {
            return Err("Use a number, quoted string or supported function for Default.".into());
        }
        Ok(())
    }

    fn definition(&self, add: bool) -> String {
        let mut sql = format!("{} {}", quote(&self.name), self.datatype);
        if add && self.identity {
            sql.push_str(" IDENTITY(1,1)");
        }
        sql.push_str(if self.nullable { " NULL" } else { " NOT NULL" });
        if add && !self.default.is_empty() {
            sql.push_str(&format!(" DEFAULT ({})", self.default));
        }
        sql
    }
}

impl Table {
    pub fn existing(&self) -> bool {
        self.version.is_some()
    }
    pub fn original_column(&self, i: usize) -> Option<&Column> {
        self.original.get(i)
    }
    pub fn loaded(&self, i: usize) -> bool {
        i < self.original.len()
    }
    pub fn key_locked(&self) -> bool {
        !self.key.is_empty() || self.additive_only
    }
    pub fn primary_key(&self) -> String {
        if self.key.is_empty() {
            let mut keys = self
                .columns
                .iter()
                .filter(|c| c.primary && !c.dropped)
                .collect::<Vec<_>>();
            keys.sort_by_key(|c| c.primary_order.unwrap_or(i32::MAX));
            keys.into_iter()
                .map(|c| quote(&c.name))
                .collect::<Vec<_>>()
                .join(", ")
        } else {
            self.key
                .iter()
                .map(|n| quote(n))
                .collect::<Vec<_>>()
                .join(", ")
        }
    }
    pub fn structure(&self, schema: String, name: String) -> Result<Self> {
        let copy = Self {
            schema,
            name,
            columns: self
                .columns
                .iter()
                .filter(|c| !c.dropped)
                .cloned()
                .collect(),
            copy_source: Some((self.schema.clone(), self.name.clone())),
            ..Self::default()
        };
        copy.validate_name()?;
        if copy.columns.is_empty() {
            return Err("Select a structure with at least one column.".into());
        }
        Ok(copy)
    }
    pub fn copied(&self) -> bool {
        self.copy_source.is_some()
    }

    pub fn qualified(&self) -> String {
        format!("{}.{}", quote(&self.schema), quote(&self.name))
    }
    pub fn validate_name(&self) -> Result<()> {
        identifier(&self.schema)?;
        identifier(&self.name)?;
        if let Some((schema, name)) = &self.copy_source
            && schema.eq_ignore_ascii_case(&self.schema)
            && name.eq_ignore_ascii_case(&self.name)
        {
            return Err("Choose a different destination for the copy.".into());
        }
        if self.name.starts_with('#') {
            return Err("Temporary tables are not supported.".into());
        }
        Ok(())
    }

    pub fn store(&mut self, i: usize, mut column: Column) -> Result<()> {
        column.datatype = datatype(&column.datatype)?;
        column.default = column.default.trim().to_owned();
        column.validate()?;
        self.check_change(i, &column)?;
        for (_, other) in self.columns.iter().enumerate().filter(|(j, _)| *j != i) {
            if column.name.to_lowercase() == other.name.to_lowercase() {
                return Err("Duplicate column name.".into());
            }
            if column.identity && other.identity {
                return Err("A table can have only one identity column.".into());
            }
        }
        if i == self.columns.len() {
            if i >= 1024 {
                return Err("Maximum 1,024 columns.".into());
            }
            self.columns.push(column);
        } else {
            *self.columns.get_mut(i).ok_or(UNSUPPORTED)? = column;
        }
        Ok(())
    }

    fn check_change(&self, i: usize, c: &Column) -> Result<()> {
        if self.existing() && (c.index != IndexRole::Off || c.unique) {
            return Err("Index editing is available on new tables only.".into());
        }
        let old = self.original.get(i);
        if self.key_locked() && c.primary != old.is_some_and(|o| o.primary) {
            return Err("Existing keys and dependencies are protected.".into());
        }
        if let Some(old) = old
            && (old.name != c.name
                || old.identity != c.identity
                || (self.additive_only && c != old)
                || (old.primary || old.identity)
                    && (old.datatype != c.datatype || old.nullable != c.nullable || c.dropped))
        {
            return Err("Existing identity, key or dependent column is protected.".into());
        }
        Ok(())
    }

    pub fn remove(&mut self, i: usize) -> Result<()> {
        if let Some(c) = self.columns.get(i) {
            if self.loaded(i) {
                let mut next = c.clone();
                next.dropped = !next.dropped;
                self.check_change(i, &next)?;
                self.columns[i] = next;
            } else {
                self.columns.remove(i);
            }
        }
        Ok(())
    }

    pub fn risk(&self, i: usize) -> bool {
        let c = &self.columns[i];
        if let Some(old) = self.original.get(i) {
            c.dropped
                || old.datatype != c.datatype
                || old.nullable && !c.nullable
                || old.default != c.default
                || old.primary != c.primary
        } else {
            self.existing() && (!c.nullable || c.identity || c.primary)
        }
    }
    fn indexes(&self, fields: &mut Vec<String>) -> Result<()> {
        let mut unique = vec![];
        let mut keys = vec![];
        let mut includes = vec![];
        for c in &self.columns {
            if (c.unique || matches!(c.index, IndexRole::Asc | IndexRole::Desc))
                && (c.datatype.ends_with("(max)") || c.datatype == "xml")
            {
                return Err("Index keys cannot use MAX or XML. Use INCLUDE instead.".into());
            }
            let name = quote(&c.name);
            if c.unique {
                unique.push(name.clone())
            }
            match c.index {
                IndexRole::Off => {}
                IndexRole::Asc => keys.push(format!("{name} ASC")),
                IndexRole::Desc => keys.push(format!("{name} DESC")),
                IndexRole::Include => includes.push(name),
            }
        }
        if keys.len() > 32 || unique.len() > 32 {
            return Err("Use at most 32 columns per nonclustered key.".into());
        }
        if !unique.is_empty() {
            fields.push(format!("UNIQUE NONCLUSTERED ({})", unique.join(", ")))
        }
        if keys.is_empty() && !includes.is_empty() {
            return Err("INCLUDE requires an ASC or DESC index key.".into());
        }
        if !keys.is_empty() {
            let mut index = format!("INDEX [IX_Draft] NONCLUSTERED ({})", keys.join(", "));
            if !includes.is_empty() {
                index.push_str(&format!(" INCLUDE ({})", includes.join(", ")))
            }
            fields.push(index);
        }
        Ok(())
    }

    pub fn script(&self) -> Result<Script> {
        self.validate_name()?;
        let mut names = HashSet::new();
        let mut fields = Vec::new();
        let mut risky = false;
        let mut identities = 0;
        let mut keys = 0;
        let table = self.qualified();
        let alter = format!("ALTER TABLE {table}");
        if self.columns.len() < self.original.len() || self.columns.len() > 1024 {
            return Err(UNSUPPORTED.into());
        }
        for (i, c) in self.columns.iter().enumerate() {
            self.check_change(i, c)?;
            if c.dropped && !self.loaded(i) {
                return Err(UNSUPPORTED.into());
            }
            if !c.dropped {
                c.validate()?;
                if datatype(&c.datatype)? != c.datatype {
                    return Err(TYPE.into());
                }
                if !names.insert(c.name.to_lowercase()) {
                    return Err("Duplicate column name.".into());
                }
                identities += usize::from(c.identity);
                keys += usize::from(c.primary);
            }
            risky |= self.risk(i);
            let Some(old) = self.original.get(i) else {
                let definition = c.definition(true);
                fields.push(if self.existing() {
                    format!("{alter} ADD {definition};")
                } else {
                    definition
                });
                continue;
            };
            let name = quote(&old.name);
            let change_type = old.datatype != c.datatype || old.nullable != c.nullable;
            let change_default = old.default != c.default || change_type || c.dropped;
            let constraint = self.defaults[i].as_deref().map(quote);
            if change_default && let Some(key) = &constraint {
                fields.push(format!("{alter} DROP CONSTRAINT {key};"));
            }
            if c.dropped {
                fields.push(format!("{alter} DROP COLUMN {name};"));
                continue;
            }
            if change_type {
                fields.push(format!("{alter} ALTER COLUMN {};", c.definition(false)));
            }
            if change_default && !c.default.is_empty() {
                let prefix = constraint
                    .map(|s| format!("CONSTRAINT {s} "))
                    .unwrap_or_default();
                fields.push(format!(
                    "{alter} ADD {prefix}DEFAULT ({}) FOR {name};",
                    c.default
                ));
            }
        }
        if names.is_empty() {
            return Err("A table needs at least one column.".into());
        }
        if identities > 1 || keys > 16 {
            return Err("Use at most one identity and 16 primary key columns.".into());
        }
        if keys > 0 && self.key.is_empty() {
            let key = format!("PRIMARY KEY ({})", self.primary_key());
            fields.push(if self.existing() {
                format!("{alter} ADD {key};")
            } else {
                key
            });
        }
        let sql = if let Some((id, modified)) = &self.version {
            if fields.is_empty() {
                return Err("No changes to script.".into());
            }
            let warning = if risky {
                "-- WARNING: Possible data loss or constraint changes. Review before running.\n"
            } else {
                ""
            };
            let object = table.replace('\'', "''");
            let body = fields.join("\n    ");
            format!("{warning}IF @@TRANCOUNT <> 0 THROW 51000, 'Use a session without an open transaction.', 1;
IF NOT EXISTS (SELECT 1 FROM sys.tables WHERE object_id = OBJECT_ID(N'{object}', 'U')
    AND object_id = {id} AND CONVERT(nvarchar(23), modify_date, 121) = N'{modified}')
    THROW 51001, 'Table changed. Reopen the designer.', 1;
BEGIN TRY
    BEGIN TRANSACTION;
    {body}
    COMMIT TRANSACTION;
END TRY
BEGIN CATCH
    IF XACT_STATE() <> 0 ROLLBACK TRANSACTION;
    THROW;
END CATCH;")
        } else {
            self.indexes(&mut fields)?;
            let note = if self.copied() {
                "-- Structure only. Identity starts at 1. Review keys, indexes and dependencies.\n"
            } else {
                ""
            };
            format!(
                "{note}CREATE TABLE {table} (\n    {}\n);",
                fields.join(",\n    ")
            )
        };
        Ok(Script { sql, risky })
    }
}

pub async fn load(client: &mut Client, object: &Object) -> Result<Table> {
    if object.kind != Kind::Table {
        return Err("Select a table in Objects.".into());
    }
    let mut table = Table {
        schema: object.schema.clone(),
        name: object.name.clone(),
        ..Table::default()
    };
    table.validate_name()?;
    let name = table.qualified();
    let rows = client
        .query(
            include_str!("designer.sql"),
            &[&name, &object.schema, &object.name],
        )
        .await
        .map_err(|_| "Cannot read table metadata. Check permissions.")?
        .into_first_result();
    if rows.is_empty() {
        return Err("Table unavailable. Check VIEW DEFINITION and refresh Objects.".into());
    }
    let mut keys = Vec::new();
    for row in rows {
        if row.get::<i32, _>(9) != Some(0) {
            return Err(UNSUPPORTED.into());
        }
        table.additive_only |= row.get::<i32, _>(10) != Some(0);
        let text = |i: usize| row.get::<&str, _>(i).ok_or(UNSUPPORTED);
        let key = row.get::<i32, _>(6);
        let col = Column {
            name: text(0)?.to_owned(),
            datatype: datatype(text(1)?).map_err(|_| UNSUPPORTED)?,
            nullable: row.get::<bool, _>(2).ok_or(UNSUPPORTED)?,
            identity: row.get::<bool, _>(3).ok_or(UNSUPPORTED)?,
            default: row.get::<&str, _>(5).unwrap_or_default().to_owned(),
            primary: key.is_some(),
            primary_order: key,
            ..Default::default()
        };
        col.validate().map_err(|_| UNSUPPORTED)?;
        if let Some(position) = key {
            keys.push((position, col.name.clone()));
        }
        let constraint = row.get::<&str, _>(4);
        if let Some(n) = constraint {
            identifier(n)?;
        }
        table.defaults.push(constraint.map(str::to_owned));
        table.columns.push(col);
        table.version = Some((
            row.get::<i32, _>(7).ok_or(UNSUPPORTED)?,
            text(8)?.to_owned(),
        ));
    }
    keys.sort();
    table.key = keys.into_iter().map(|(_, n)| n).collect();
    table.original.clone_from(&table.columns);
    Ok(table)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn column(name: &str, ty: &str) -> Column {
        Column {
            name: name.into(),
            datatype: ty.into(),
            ..Default::default()
        }
    }

    fn new_table() -> Table {
        Table {
            schema: "re]ports".into(),
            name: "O'Brien]".into(),
            ..Default::default()
        }
    }

    fn loaded() -> Table {
        let mut table = new_table();
        let mut c = column("ci]ty", "nvarchar(80)");
        c.default = "(N'Utter')".into();
        table.store(0, c).unwrap();
        table.original = table.columns.clone();
        table.defaults = vec![Some("DF]city".into())];
        table.version = Some((45, "2026-01-01 01:02:03.456".into()));
        table
    }

    #[test]
    fn copied_structure_preserves_key_order_and_rejects_unsafe_index_changes() {
        let mut t = loaded();
        t.additive_only = true;
        t.columns = vec![column("a", "int"), column("b]", "int")];
        for (i, c) in t.columns.iter_mut().enumerate() {
            c.primary = true;
            c.primary_order = Some(2 - i as i32);
        }
        t.key = vec!["b]".into(), "a".into()];
        t.original = t.columns.clone();
        assert!(t.structure(t.schema.clone(), t.name.clone()).is_err());
        let mut copy = t.structure("dbo".into(), "copy".into()).unwrap();
        assert!(!copy.existing() && !copy.additive_only);
        let sql = copy.script().unwrap().sql;
        assert!(
            sql.contains("PRIMARY KEY ([b]]], [a])") && !sql.contains("ALTER"),
            "{sql}"
        );
        t.columns[0].index = IndexRole::Desc;
        assert!(t.script().is_err());
        copy.columns[0].index = IndexRole::Include;
        assert!(copy.script().is_err());
        copy.columns[1].index = IndexRole::Desc;
        assert!(
            copy.script()
                .unwrap()
                .sql
                .contains("([b]]] DESC) INCLUDE ([a])")
        );
        let mut large = column("large", "nvarchar(max)");
        large.unique = true;
        copy.columns.push(large);
        assert!(copy.script().is_err());
    }

    #[test]
    fn quoted_composite_key_and_typed_defaults() {
        let mut t = new_table();
        let mut a = column("outer]", "int");
        a.primary = true;
        t.store(0, a).unwrap();
        let mut b = column("id", "BIGINT");
        b.identity = true;
        b.primary = true;
        t.store(1, b).unwrap();
        let mut c = column("town", "NVARCHAR(40)");
        c.default = "N'O''Brien'".into();
        t.store(2, c).unwrap();
        let script = t.script().unwrap();
        assert!(!script.risky);
        assert!(script.sql.contains("CREATE TABLE [re]]ports].[O'Brien]]]"));
        assert!(script.sql.contains("[id] bigint IDENTITY(1,1) NOT NULL"));
        assert!(script.sql.contains("PRIMARY KEY ([outer]]], [id])"));
        assert!(script.sql.contains("DEFAULT (N'O''Brien')"));
    }

    #[test]
    fn types_and_defaults_are_bounded_single_values() {
        for ty in [
            "nvarchar",
            "nvarchar(4001)",
            "binary(max)",
            "int(3)",
            "time(8)",
            "numeric(39,1)",
            "decimal(9,10)",
            "decimal(0)",
            "varchar(0)",
            "int); DROP TABLE X;--",
        ] {
            assert!(datatype(ty).is_err(), "{ty}");
        }
        for ty in [
            "nvarchar(max)",
            "varchar(8000)",
            "numeric(38,38)",
            "datetimeoffset(7)",
            "varbinary(max)",
        ] {
            assert_eq!(datatype(ty).unwrap(), ty);
        }
        for bad in [
            "GETDATE();",
            "(1); SELECT 2;--",
            "'x' OR 'y'",
            "NULL",
            "N'a\nb'",
            "()",
            "4.3.2",
        ] {
            assert!(!simple_default(bad), "{bad}");
        }
        for good in [
            "((0))",
            "(-4.2)",
            "(getdate())",
            "N''",
            "'A''B'",
            "SYSUTCDATETIME()",
        ] {
            assert!(simple_default(good), "{good}");
        }
    }

    #[test]
    fn invalid_columns_do_not_mutate_the_draft() {
        let mut t = new_table();
        let mut id = column("id", "int");
        id.identity = true;
        t.store(0, id.clone()).unwrap();
        assert!(t.store(1, column("ID", "bigint")).is_err());
        let mut other = id.clone();
        other.name = "id2".into();
        assert!(t.store(1, other).is_err());
        let mut bad = id.clone();
        bad.default = "1".into();
        assert!(t.store(0, bad).is_err());
        let mut pk = column("tag", "nvarchar(max)");
        pk.primary = true;
        assert!(t.store(1, pk.clone()).is_err());
        pk.datatype = "int".into();
        pk.nullable = true;
        assert!(t.store(1, pk).is_err());
        assert_eq!(t.columns, vec![id]);
    }

    #[test]
    fn alter_guards_stale_objects_and_keeps_default_name() {
        let mut t = loaded();
        assert!(t.script().is_err());
        let mut c = t.columns[0].clone();
        c.datatype = "nvarchar(2)".into();
        t.store(0, c).unwrap();
        let script = t.script().unwrap();
        assert!(script.risky);
        let sql = &script.sql;
        assert!(sql.contains("OBJECT_ID(N'[re]]ports].[O''Brien]]]'"));
        assert!(sql.contains("object_id = 45"));
        assert!(sql.contains("ALTER COLUMN [ci]]ty] nvarchar(2) NOT NULL"));
        assert!(sql.contains("DROP CONSTRAINT [DF]]city]"));
        assert!(sql.contains("ADD CONSTRAINT [DF]]city] DEFAULT ((N'Utter')) FOR [ci]]ty]"));
        assert!(!sql.contains("DROP TABLE"));
        assert!(sql.contains("ROLLBACK TRANSACTION"));
    }

    #[test]
    fn drop_can_be_undone_and_dependencies_allow_only_additions() {
        let mut t = loaded();
        t.store(
            1,
            Column {
                nullable: true,
                ..column("extra", "int")
            },
        )
        .unwrap();
        t.remove(0).unwrap();
        assert!(t.script().unwrap().sql.contains("DROP COLUMN [ci]]ty]"));
        t.remove(0).unwrap();
        t.additive_only = true;
        assert!(t.remove(0).is_err());
        assert!(t.store(0, column("ci]ty", "int")).is_err());
        let script = t.script().unwrap();
        assert!(!script.risky);
        assert!(script.sql.contains("ADD [extra] int NULL"));
        assert!(!script.sql.contains("DROP"));
    }
}
