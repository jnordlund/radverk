//! Fixed, parameterized reads for the Objects preview. Never use editor SQL here.
use super::{Kind, METADATA, Object, PREVIEW, quote, read_grid};
use crate::{
    grid::{Grid, Value},
    storage::Result,
};
use mssql_rs::{Client, ToSql};

pub const SIZE: usize = 100;
const NO_ORDER: &str = "Paging needs a visible, unfiltered unique key.";
const KEY_CHANGED: &str = "Key changed. Refresh Objects and open a new preview.";

// Prefer the primary key. Do not silently use part of a composite key when
// columns are hidden, or a unique index covering only a subset of the rows.
const ORDER: &str = r#"
DECLARE @id int = OBJECT_ID(@P1, @P2);
SELECT c.name, c.is_hidden
FROM sys.index_columns ic
LEFT JOIN sys.columns c ON c.object_id=ic.object_id AND c.column_id=ic.column_id
WHERE ic.object_id=@id AND ic.key_ordinal>0 AND ic.index_id=(
    SELECT TOP (1) i.index_id FROM sys.indexes i
    WHERE i.object_id=@id AND i.is_unique=1 AND i.has_filter=0
      AND i.is_disabled=0 AND i.is_hypothetical=0 AND i.type IN (1,2)
    ORDER BY i.is_primary_key DESC, i.index_id
)
ORDER BY ic.key_ordinal;"#;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Operator {
    #[default]
    Equals,
    Contains,
    Less,
    Greater,
    LessEqual,
    GreaterEqual,
    NotEqual,
    IsNull,
    NotNull,
}

impl Operator {
    pub const ALL: [Self; 9] = [
        Self::Equals,
        Self::Contains,
        Self::Less,
        Self::Greater,
        Self::LessEqual,
        Self::GreaterEqual,
        Self::NotEqual,
        Self::IsNull,
        Self::NotNull,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Equals => "Equals",
            Self::Contains => "Contains",
            Self::Less => "<",
            Self::Greater => ">",
            Self::LessEqual => "<=",
            Self::GreaterEqual => ">=",
            Self::NotEqual => "<>",
            Self::IsNull => "Is NULL",
            Self::NotNull => "Not NULL",
        }
    }

    pub fn needs_value(self) -> bool {
        !matches!(self, Self::IsNull | Self::NotNull)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filter {
    pub column: String,
    pub op: Operator,
    pub value: String,
}

impl Filter {
    // Only use types whose raw grid representation can be compared to a
    // Unicode parameter. In particular, hex display text is not binary data.
    pub fn related(column: &str, kind: &str, value: &Value) -> Result<Self> {
        if matches!(value, Value::Null) {
            return Err("No related rows. A key column is SQL NULL.".into());
        }
        let ty = kind
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        let mut raw = value.raw();
        match ty.as_str() {
            "tinyint" | "smallint" | "int" | "bigint" | "numeric" | "decimal" | "money"
            | "smallmoney" | "bit" | "uniqueidentifier" | "varchar" | "nvarchar" | "char"
            | "nchar" | "date" | "time" | "datetimeoffset" => {}
            "datetime" | "smalldatetime" | "datetime2" => raw = raw.replacen(' ', "T", 1),
            _ => return Err("This key type cannot be used for a related preview.".into()),
        }
        let filter = Self {
            column: column.to_owned(),
            op: Operator::Equals,
            value: raw,
        };
        filter.validate_bound()?;
        Ok(filter)
    }

    // Manual input is single-line. Related rows bind the original key.
    pub fn validate(&self) -> Result<()> {
        if self.op.needs_value() && self.value.chars().any(char::is_control) {
            return Err("Use a single line of up to 4,000 UTF-16 units.".into());
        }
        self.validate_bound()
    }

    fn validate_bound(&self) -> Result<()> {
        if self.op.needs_value()
            && (self.value.chars().any(|c| {
                c.is_control() && !(self.op == Operator::Equals && matches!(c, '\r' | '\n' | '\t'))
            }) || self.value.encode_utf16().count() > 4000)
        {
            return Err("Use a single line of up to 4,000 UTF-16 units.".into());
        }
        if self.op == Operator::Contains && self.value.is_empty() {
            return Err("Enter text to find or remove the filter.".into());
        }
        Ok(())
    }

    // Keep editable SQL on one line per predicate, including a bare CR.
    fn literal(&self) -> String {
        let mut sql = String::from("N'");
        for c in self.value.chars() {
            match c {
                '\'' => sql.push_str("''"),
                '\t' | '\r' | '\n' => sql.push_str(&format!("' + NCHAR({}) + N'", c as u32)),
                _ => sql.push(c),
            }
        }
        sql.push('\'');
        sql
    }

    fn predicate(&self, param: &str) -> String {
        let c = quote(&self.column);
        match self.op {
            Operator::Equals => format!("{c} = {param}"),
            Operator::Contains => format!("CHARINDEX({param}, CONVERT(nvarchar(max), {c})) > 0"),
            Operator::Less => format!("{c} < {param}"),
            Operator::Greater => format!("{c} > {param}"),
            Operator::LessEqual => format!("{c} <= {param}"),
            Operator::GreaterEqual => format!("{c} >= {param}"),
            Operator::NotEqual => format!("{c} <> {param}"),
            Operator::IsNull => format!("{c} IS NULL"),
            Operator::NotNull => format!("{c} IS NOT NULL"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SortKey {
    pub column: String,
    pub descending: bool,
}

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct Page {
    pub offset: usize,
    pub filters: Vec<Filter>,
    pub sorts: Vec<SortKey>,
    // User-selected ordering alone never proves that paging is stable.
    order: Vec<String>,
}

impl Page {
    pub fn number(&self) -> usize {
        self.offset / SIZE + 1
    }

    pub fn pageable(&self) -> bool {
        !self.order.is_empty()
    }

    pub fn step(&self, forward: bool) -> Result<Self> {
        if !self.pageable() {
            return Err(NO_ORDER.into());
        }
        let offset = if forward {
            self.offset.checked_add(SIZE).ok_or("Page limit reached.")?
        } else {
            self.offset
                .checked_sub(SIZE)
                .ok_or("Already on the first page.")?
        };
        Ok(Self {
            offset,
            ..self.clone()
        })
    }

    pub fn display_sql(&self, object: &Object) -> Result<String> {
        self.sql(object, true)
    }

    // Only this display copy contains a quoted literal, so manual F5 is self-contained.
    fn sql(&self, object: &Object, display: bool) -> Result<String> {
        self.statement(object, display, &format!("TOP ({SIZE}) *"))
    }

    /// The projection is fixed by the caller. Only the predicate builder
    /// sees the key values and the executable query uses bound parameters.
    fn statement(&self, object: &Object, display: bool, projection: &str) -> Result<String> {
        let name = object.qualified_name()?;
        let mut sql = if self.offset == 0 {
            format!("SELECT {projection}\nFROM {name}")
        } else {
            if !self.pageable() {
                return Err(NO_ORDER.into());
            }
            format!("SELECT *\nFROM {name}")
        };
        let check_column = |column: &str| {
            if object.columns.iter().any(|(name, _)| name == column) {
                Ok(())
            } else {
                Err("Column unavailable. Refresh Objects.")
            }
        };
        let mut parameter = 0;
        for (i, f) in self.filters.iter().enumerate() {
            check_column(&f.column)?;
            f.validate_bound()?;
            let param = if !f.op.needs_value() {
                String::new()
            } else if display {
                f.literal()
            } else {
                parameter += 1;
                format!("@P{parameter}")
            };
            sql += if i == 0 { "\nWHERE " } else { "\n  AND " };
            sql += &f.predicate(&param);
        }
        let mut keys = Vec::new();
        for (i, sort) in self.sorts.iter().enumerate() {
            check_column(&sort.column)?;
            if self.sorts[..i].iter().any(|s| s.column == sort.column) {
                return Err("Choose a sort direction only once per column.".into());
            }
            let direction = if sort.descending { "DESC" } else { "ASC" };
            keys.push(format!("{} {direction}", quote(&sort.column)));
        }
        for name in &self.order {
            if !self.sorts.iter().any(|s| &s.column == name) {
                keys.push(quote(name));
            }
        }
        if !keys.is_empty() {
            sql += &format!("\nORDER BY {}", keys.join(", "));
            if self.offset != 0 {
                sql += &format!("\nOFFSET {} ROWS FETCH NEXT {SIZE} ROWS ONLY", self.offset);
            }
        }
        sql.push(';');
        Ok(sql)
    }

    pub async fn related_sample(
        &self,
        db: &mut Client,
        object: &Object,
        count: bool,
    ) -> Result<Vec<String>> {
        if self.filters.is_empty()
            || self.offset != 0
            || !self.order.is_empty()
            || !self.sorts.is_empty()
        {
            return Err("Select a relationship first.".into());
        }
        let sql = self.statement(
            object,
            false,
            if count { "COUNT_BIG(*)" } else { "TOP (5) *" },
        )?;
        let params: Vec<&dyn ToSql> = self
            .filters
            .iter()
            .filter(|f| f.op.needs_value())
            .map(|f| &f.value as &dyn ToSql)
            .collect();
        let empty = "No visible matches for these key values. Check access or refresh.";
        if count {
            let result = db
                .query(&sql, &params)
                .await
                .map_err(|_| PREVIEW)?
                .into_first_result();
            let n = result
                .first()
                .and_then(|r| r.get::<i64, _>(0))
                .ok_or(PREVIEW)?;
            return Ok(vec![if n == 0 {
                empty.into()
            } else {
                format!("Matching rows · {n}")
            }]);
        }
        let g = read_grid(db.query_compat(sql, &params), object).await?;
        if g.partial {
            return Err("Related sample exceeds the preview limit.".into());
        }
        if g.rows.is_empty() {
            return Ok(vec![empty.into()]);
        }
        Ok(g.rows
            .iter()
            .map(|row| {
                g.cols
                    .iter()
                    .zip(row.iter())
                    .take(6)
                    .map(|(c, v)| {
                        let value = match v.stored_text() {
                            Some(s) if s.len() > 100 => {
                                format!("{}…", &s[..s.floor_char_boundary(100)])
                            }
                            _ => v.label(),
                        };
                        format!("{}={value}", c.name)
                    })
                    .collect::<Vec<_>>()
                    .join("  ")
            })
            .collect())
    }

    pub(super) async fn fetch(
        &mut self,
        db: &mut Client,
        object: &Object,
    ) -> Result<(Grid, String)> {
        let name = object.qualified_name()?;
        let kind = if object.kind == Kind::Table { "U" } else { "V" };
        let rows = db
            .query(ORDER, &[&name, &kind])
            .await
            .map_err(|_| METADATA)?
            .into_first_result();
        let order = rows
            .iter()
            .map(|row| {
                row.get::<&str, _>(0)
                    .filter(|name| {
                        row.get::<bool, _>(1) == Some(false)
                            && object.columns.iter().any(|(col, _)| col == name)
                    })
                    .map(str::to_owned)
            })
            .collect::<Option<Vec<_>>>()
            .unwrap_or_default();
        if self.offset != 0 && self.order != order {
            return Err(KEY_CHANGED.into());
        }
        self.order = order;
        let sql = self.sql(object, false)?;
        let params: Vec<&dyn ToSql> = self
            .filters
            .iter()
            .filter(|f| f.op.needs_value())
            .map(|f| &f.value as &dyn ToSql)
            .collect();
        let grid = if params.is_empty() {
            read_grid(db.simple_query_compat(sql), object).await
        } else {
            read_grid(db.query_compat(sql, &params), object).await
        }
        .map_err(|e| {
            if !self.sorts.is_empty() && e == PREVIEW {
                "Preview failed. Check sort columns, filters and SELECT access.".into()
            } else if !self.filters.is_empty() && e == PREVIEW {
                "Server filter failed. Check column type, value and SELECT access.".into()
            } else {
                e
            }
        })?;
        Ok((grid, self.display_sql(object)?))
    }
}

pub struct JoinStep<'a> {
    pub object: &'a Object,
    pub pairs: Vec<(&'a str, &'a str)>,
}

pub fn related_join(first: &Object, steps: &[JoinStep<'_>]) -> String {
    let alias = |i: usize| match i {
        0 => "[a]".to_string(),
        1 => "[b]".to_string(),
        _ => format!("[t{}]", i + 1),
    };
    let fields = (0..=steps.len())
        .map(|i| format!("{}.*", alias(i)))
        .collect::<Vec<_>>()
        .join(", ");
    let mut sql = format!(
        "SELECT TOP (100) {fields}\nFROM {} AS [a]",
        first.quoted_name()
    );
    for (i, step) in steps.iter().enumerate() {
        let (left, right) = (alias(i), alias(i + 1));
        let pairs = step
            .pairs
            .iter()
            .map(|(l, r)| format!("{left}.{} = {right}.{}", quote(l), quote(r)))
            .collect::<Vec<_>>()
            .join("\n   AND ");
        sql.push_str(&format!(
            "\nJOIN {} AS {right}\n    ON {pairs}",
            step.object.quoted_name()
        ));
    }
    sql.push(';');
    sql
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_display_copy_contains_the_value() {
        let obj = Object {
            schema: "dbo".into(),
            name: "Table]".into(),
            kind: Kind::Table,
            columns: vec![("a]b".into(), "nvarchar".into())],
        };
        let mut page = Page {
            offset: SIZE,
            order: vec!["a]b".into()],
            filters: vec![Filter {
                column: "a]b".into(),
                op: Operator::Equals,
                value: "John's".into(),
            }],
            sorts: vec![],
        };
        let sql = page.sql(&obj, false).unwrap();
        assert_eq!(
            sql,
            "SELECT *\nFROM [dbo].[Table]]]\nWHERE [a]]b] = @P1\nORDER BY [a]]b]\nOFFSET 100 ROWS FETCH NEXT 100 ROWS ONLY;"
        );
        assert_eq!(
            page.sql(&obj, true).unwrap(),
            sql.replace("@P1", "N'John''s'")
        );
        page.filters[0].column = "other".into();
        assert!(page.sql(&obj, false).is_err());
        page.order.clear();
        assert!(page.step(true).is_err());
    }

    #[test]
    fn null_skips_parameter_and_user_order_precedes_remaining_keys() {
        let obj = Object {
            schema: "dbo".into(),
            name: "Items".into(),
            kind: Kind::Table,
            columns: ["id", "tenant", "na]me"]
                .map(|c| (c.into(), "int".into()))
                .to_vec(),
        };
        let filter = |op, value: &str| Filter {
            column: "id".into(),
            op,
            value: value.into(),
        };
        let mut page = Page {
            offset: 0,
            order: vec!["tenant".into(), "id".into()],
            filters: vec![
                filter(Operator::GreaterEqual, "5"),
                filter(Operator::NotNull, "unused"),
                filter(Operator::NotEqual, "a' OR 1=1 --"),
            ],
            sorts: vec![
                SortKey {
                    column: "na]me".into(),
                    descending: false,
                },
                SortKey {
                    column: "id".into(),
                    descending: true,
                },
            ],
        };
        let sql = page.sql(&obj, false).unwrap();
        assert_eq!(
            sql,
            "SELECT TOP (100) *\nFROM [dbo].[Items]\nWHERE [id] >= @P1\n  AND [id] IS NOT NULL\n  AND [id] <> @P2\nORDER BY [na]]me] ASC, [id] DESC, [tenant];"
        );
        assert_eq!(
            page.sql(&obj, true).unwrap(),
            sql.replace("@P1", "N'5'")
                .replace("@P2", "N'a'' OR 1=1 --'")
        );
        page.sorts[1].column = "na]me".into();
        assert!(page.sql(&obj, false).is_err());
        page.sorts[1].column = "unknown".into();
        assert!(page.sql(&obj, false).is_err());
    }

    #[test]
    fn related_keys_preserve_text_and_reject_ambiguous_display_values() {
        let text = |s: &str| Value::Text(s.into());
        for key in ["", "NULL", "Göteborg's"] {
            let f = Filter::related("name", "nvarchar FK NULL", &text(key)).unwrap();
            assert_eq!(f.value, key);
        }
        assert!(Filter::related("name", "nvarchar", &Value::Null).is_err());
        assert!(Filter::related("id", "binary", &text("0x1234")).is_err());
        let key = "a'\tb\r\nGO\nc";
        let f = Filter::related("name", "nvarchar", &text(key)).unwrap();
        assert_eq!(f.value, key);
        assert!(f.validate().is_err());
        assert_eq!(
            f.literal(),
            "N'a''' + NCHAR(9) + N'b' + NCHAR(13) + N'' + NCHAR(10) + N'GO' + NCHAR(10) + N'c'"
        );
        assert!(Filter::related("name", "nvarchar", &text("a\u{1b}b")).is_err());
        assert!(Filter::related("name", "nvarchar", &text(&"x".repeat(4001))).is_err());
        let timestamp =
            Filter::related("ts", "datetime2 PK", &text("2026-01-02 03:04:05")).unwrap();
        assert_eq!(timestamp.value, "2026-01-02T03:04:05");
    }

    #[test]
    fn filter_values_are_single_line_and_bounded_in_utf16() {
        let mut filter = Filter {
            column: "name".into(),
            op: Operator::Contains,
            value: String::new(),
        };
        assert!(filter.validate().is_err());
        filter.value = "😀".repeat(2000);
        assert!(filter.validate().is_ok());
        filter.value.push('a');
        assert!(filter.validate().is_err());
        filter.value = "one\ntwo".into();
        assert!(filter.validate().is_err());
        filter.op = Operator::IsNull;
        assert_eq!(filter.predicate("@P1"), "[name] IS NULL");
    }
}
