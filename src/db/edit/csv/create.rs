//! Infer a draft from a sample. Only a fully validated snapshot can be committed.
use super::*;
use crate::db::designer::{Column, Table as Draft};
use std::collections::HashSet;

type RowData = Vec<Option<String>>;
type Checked<T> = std::result::Result<T, String>;
pub const SAMPLE: usize = 100;
pub const TYPES: &str = "Use int, bigint, decimal(p,s), date, bit or nvarchar(n/max).";

pub struct Snapshot {
    path: PathBuf,
    source: String,
    rows: Vec<RowData>,
    pub headers: Vec<String>,
    swedish: bool,
}

#[derive(Debug)]
pub struct ValidationError {
    pub cell: Option<(usize, usize)>,
    pub message: String,
    pub report: String,
}
impl From<&'static str> for ValidationError {
    fn from(message: &'static str) -> Self {
        Self {
            cell: None,
            message: message.into(),
            report: String::new(),
        }
    }
}

pub enum CreateOutcome {
    Saved,
    NameConflict(Option<(usize, usize)>),
}

pub struct Import {
    names: Vec<String>,
    indices: Vec<usize>,
    snapshot: Arc<Snapshot>,
    definition: String,
    insert: String,
    payload: String,
}

fn leading_zero(s: &str) -> bool {
    let n = s.strip_prefix(['-', '+']).unwrap_or(s);
    n.starts_with('0') && n.as_bytes().get(1).is_some_and(u8::is_ascii_digit)
}

fn date(s: &str) -> bool {
    s.len() == 10
        && s.as_bytes()[4] == b'-'
        && s.as_bytes()[7] == b'-'
        && !s.starts_with("0000")
        && s.bytes()
            .enumerate()
            .all(|(i, b)| matches!(i, 4 | 7) || b.is_ascii_digit())
        && chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok()
}

// Count integer and fractional digits separately. SQL Server rounds excess
// decimal places, so validation must reject them before sending the batch.
fn digits(s: &str) -> Option<(usize, usize)> {
    let n = s.strip_prefix(['-', '+']).unwrap_or(s);
    let (a, b) = n.split_once('.').unwrap_or((n, ""));
    if a.is_empty()
        || !a.bytes().chain(b.bytes()).all(|d| d.is_ascii_digit())
        || n.ends_with('.')
        || leading_zero(s)
    {
        return None;
    }
    Some((a.trim_start_matches('0').len(), b.len()))
}

pub(super) fn localized(s: &str) -> String {
    if s.len() == 10 && s.as_bytes()[2] == b'/' && s.as_bytes()[5] == b'/' && s.is_ascii() {
        let iso = format!("{}-{}-{}", &s[6..], &s[3..5], &s[..2]);
        if date(&iso) {
            return iso;
        }
    }
    let decimal = s.replace(',', ".");
    if !s.contains('.') && digits(&decimal).is_some() {
        decimal
    } else {
        s.to_owned()
    }
}

fn infer(rows: &[RowData], i: usize, swedish: bool) -> String {
    let values = || rows.iter().filter_map(|row| row[i].as_deref());
    let width = values()
        .map(|s| s.encode_utf16().count())
        .max()
        .unwrap_or(1)
        .max(1);
    let normalized: Vec<_> = values()
        .map(|s| if swedish { localized(s) } else { s.to_owned() })
        .collect();
    let values = || normalized.iter().map(String::as_str);
    if values().next().is_some() && !values().any(|s| s.starts_with('+')) {
        if values().all(|s| matches!(s, "true" | "false")) {
            return "bit".into();
        }
        if values().all(date) {
            return "date".into();
        }
        if values().all(|s| !leading_zero(s) && s.parse::<i32>().is_ok()) {
            return "int".into();
        }
        if values().all(|s| !leading_zero(s) && s.parse::<i64>().is_ok()) {
            return "bigint".into();
        }
        let shape = values().try_fold((0, 0), |(whole, scale), v| {
            digits(v).map(|(a, b)| (whole.max(a), scale.max(b)))
        });
        if let Some((whole, scale)) = shape
            && whole + scale <= 38
        {
            return format!("decimal({},{scale})", (whole + scale).max(1));
        }
    }
    if width > 4000 {
        "nvarchar(max)".into()
    } else {
        format!("nvarchar({width})")
    }
}

pub(super) enum Kind {
    Int,
    Big,
    Bit,
    Date,
    Decimal(usize, usize),
    Text(usize),
}

impl Kind {
    // Input here has already been canonicalized by the table designer.
    fn parse(ty: &str) -> Result<Self> {
        let args = ty.split_once('(').and_then(|(_, s)| s.strip_suffix(')'));
        Ok(match ty {
            "int" => Self::Int,
            "bigint" => Self::Big,
            "bit" => Self::Bit,
            "date" => Self::Date,
            "nvarchar(max)" => Self::Text(usize::MAX),
            _ if ty.starts_with("nvarchar(") => {
                Self::Text(args.ok_or(TYPES)?.parse().map_err(|_| TYPES)?)
            }
            _ if ty.starts_with("decimal(") => {
                let (p, s) = args.and_then(|s| s.split_once(',')).ok_or(TYPES)?;
                Self::Decimal(p.parse().map_err(|_| TYPES)?, s.parse().map_err(|_| TYPES)?)
            }
            _ => return Err(TYPES.into()),
        })
    }
    pub(super) fn check(&self, value: Option<&str>, nullable: bool) -> Result<()> {
        let Some(s) = value else {
            return if nullable {
                Ok(())
            } else {
                Err("NULL is not allowed.".into())
            };
        };
        if matches!(self, Self::Int | Self::Big | Self::Decimal(..)) && s.starts_with('+') {
            return Err("Use nvarchar to preserve a leading plus sign.".into());
        }
        if !matches!(self, Self::Text(_) | Self::Date) && leading_zero(s) {
            return Err("Use nvarchar to preserve leading zeroes.".into());
        }
        let valid = match self {
            Self::Int => s.parse::<i32>().is_ok(),
            Self::Big => s.parse::<i64>().is_ok(),
            Self::Bit => matches!(s, "0" | "1" | "true" | "false"),
            Self::Date => date(s),
            Self::Decimal(p, scale) => {
                digits(s).is_some_and(|(a, b)| a <= p - scale && b <= *scale)
            }
            Self::Text(width) => s.encode_utf16().count() <= *width,
        };
        if valid {
            Ok(())
        } else {
            Err("Value does not fit.".into())
        }
    }
}

pub fn store(draft: &mut Draft, index: usize, column: Column) -> Result<()> {
    Kind::parse(&crate::db::designer::datatype(&column.datatype).map_err(|_| TYPES)?)?;
    draft.store(index, column)
}

impl Snapshot {
    pub fn load(
        path: PathBuf,
        delimiter: char,
        header: bool,
        schema: String,
        name: String,
    ) -> Checked<(Arc<Self>, Draft)> {
        Self::load_format(path, delimiter, header, schema, name, false)
    }
    pub fn load_format(
        path: PathBuf,
        delimiter: char,
        header: bool,
        schema: String,
        name: String,
        swedish: bool,
    ) -> Checked<(Arc<Self>, Draft)> {
        let path = crate::expand_home(path)?;
        if !matches!(delimiter, ',' | ';' | '\t' | '|') {
            return Err("Invalid delimiter.".into());
        }
        let source = read(&path)?;
        let mut input = source.strip_prefix('\u{feff}').unwrap_or(&source);
        let mut sep = Some(delimiter);
        skip_blank_lines(&mut input);
        let mut names = if header {
            record(&mut input, &mut sep, false)?
                .into_iter()
                .map(|s| s.unwrap_or_else(|| "NULL".into()))
                .collect::<Vec<_>>()
        } else {
            vec![]
        };
        let mut rows = Vec::new();
        loop {
            skip_blank_lines(&mut input);
            if input.is_empty() {
                break;
            }
            let n = rows.len() + 1;
            let row =
                record(&mut input, &mut sep, true).map_err(|e| format!("Data row {n}: {e}"))?;
            if names.is_empty() {
                names.resize(row.len(), String::new());
            }
            if row.len() != names.len() {
                return Err(format!(
                    "Data row {n}, column {}: expected {} fields, found {}.",
                    row.len().min(names.len()) + 1,
                    names.len(),
                    row.len()
                ));
            }
            if n > MAX_ROWS || n * names.len() > MAX_CELLS {
                return Err("CSV exceeds 10,000 rows or 250,000 cells.".into());
            }
            rows.push(row);
        }
        if rows.is_empty() {
            return Err("CSV has no data rows.".into());
        }
        let sample = &rows[..rows.len().min(SAMPLE)];
        let mut draft = Draft::default();
        draft.schema = schema;
        draft.name = name;
        draft.validate_name()?;
        let mut seen = HashSet::new();
        let headers = names.clone();
        for (i, raw) in names.into_iter().enumerate() {
            let mut name = raw.trim().to_owned();
            if name.is_empty()
                || name.chars().any(char::is_control)
                || name.encode_utf16().count() > 128
                || !seen.insert(name.to_lowercase())
            {
                name = format!("Column{}", i + 1);
                while !seen.insert(name.to_lowercase()) {
                    name.push('_');
                }
            }
            draft.columns.push(Column {
                name,
                datatype: infer(sample, i, swedish),
                nullable: sample.iter().any(|r| r[i].is_none()),
                ..Default::default()
            });
        }
        Ok((
            Arc::new(Self {
                headers,
                path,
                source,
                rows,
                swedish,
            }),
            draft,
        ))
    }

    pub fn count(&self) -> usize {
        self.rows.len()
    }
    pub fn sample(
        &self,
        error_row: Option<usize>,
    ) -> impl Iterator<Item = (usize, &[Option<String>])> {
        (0..self.count().min(5)).map(move |i| {
            // Keep the first four examples and show the offending record last.
            let index = if i == 4 {
                error_row.unwrap_or(i).max(i).min(self.count() - 1)
            } else {
                i
            };
            (index, self.rows[index].as_slice())
        })
    }

    pub fn validate(
        self: &Arc<Self>,
        draft: &Draft,
    ) -> std::result::Result<Import, ValidationError> {
        if draft.existing()
            || draft.columns.len() != self.rows[0].len()
            || draft
                .columns
                .iter()
                .any(|c| c.primary || c.identity || !c.default.is_empty())
        {
            return Err("Unexpected CSV column definition.".into());
        }
        let indices: Vec<_> = draft
            .columns
            .iter()
            .enumerate()
            .filter_map(|(i, c)| (!c.dropped).then_some(i))
            .collect();
        if indices.is_empty() {
            return Err("Include at least one column.".into());
        }
        let mut mapped = Draft::default();
        mapped.name = draft.name.clone();
        mapped.schema = draft.schema.clone();
        mapped.columns = indices.iter().map(|&i| draft.columns[i].clone()).collect();
        let draft = &mapped;
        let definition = draft.script().map_err(crate::storage::Error::message)?.sql;
        let kinds = draft
            .columns
            .iter()
            .map(|c| Kind::parse(&c.datatype))
            .collect::<Result<Vec<_>>>()
            .map_err(crate::storage::Error::message)?;
        let mut first = None;
        let mut count = 0;
        let mut report = String::from("data_row,source_column,reason\n");
        let mut rows = Vec::with_capacity(self.rows.len());
        for (r, row) in self.rows.iter().enumerate() {
            let mut projected = Vec::with_capacity(indices.len());
            for (&i, (kind, c)) in indices.iter().zip(kinds.iter().zip(&draft.columns)) {
                let value = row[i].as_deref().map(|v| {
                    if self.swedish && matches!(kind, Kind::Decimal(..) | Kind::Date) {
                        localized(v)
                    } else {
                        v.to_owned()
                    }
                });
                let valid = kind.check(value.as_deref(), c.nullable);
                projected.push(value);
                if let Err(e) = valid {
                    count += 1;
                    first.get_or_insert_with(|| {
                        (
                            (r, i),
                            format!(
                                "Data row {}, column {} ({}, {}): {e}",
                                r + 1,
                                i + 1,
                                quote(&c.name),
                                c.datatype
                            ),
                        )
                    });
                    // Only numeric coordinates and fixed diagnostics. Never include cell or header text.
                    writeln!(&mut report, "{},{},{}", r + 1, i + 1, e).unwrap();
                }
            }
            rows.push(projected);
        }
        if let Some((cell, message)) = first {
            return Err(ValidationError {
                cell: Some(cell),
                message: format!("{message} · {count} errors"),
                report,
            });
        }
        let columns = draft
            .columns
            .iter()
            .map(|c| quote(&c.name))
            .collect::<Vec<_>>()
            .join(", ");
        let insert = insert_statement(&draft.qualified(), &columns, kinds.len(), "");
        let payload = serde_json::to_string(&rows).map_err(|_| "Cannot encode CSV data.")?;
        Ok(Import {
            indices,
            names: draft.columns.iter().map(|c| c.name.clone()).collect(),
            snapshot: self.clone(),
            definition,
            insert,
            payload,
        })
    }
}

// Only ask for ordinal positions after SQL Server has rejected the DDL.
// Never surface raw diagnostics or try to emulate catalog collation locally.
async fn conflicting_columns(db: &mut Client, names: &[String]) -> Option<(usize, usize)> {
    let json = serde_json::to_string(names).ok()?;
    let sql = "SELECT TOP (1) MIN(CONVERT(int,[key])), MAX(CONVERT(int,[key]))
               FROM OPENJSON(@P1)
               GROUP BY [value] COLLATE CATALOG_DEFAULT
               HAVING COUNT(*) > 1 ORDER BY MIN(CONVERT(int,[key]))";
    let rows = timeout(LIMIT, db.query(sql, &[&json]))
        .await
        .ok()?
        .ok()?
        .into_first_result();
    let row = rows.first()?;
    let first = row.get::<i32, _>(0)? as usize;
    let last = row.get::<i32, _>(1)? as usize;
    (first < last && last < names.len()).then_some((first, last))
}

impl Import {
    pub fn definition(&self) -> &str {
        &self.definition
    }
    pub fn save(self, profile: &Profile, login: Login) -> Result<CreateOutcome> {
        if read(&self.snapshot.path)? != self.snapshot.source {
            return Err("CSV changed. Nothing sent. Reload and review again.".into());
        }
        write_once(profile, login, async move |db| {
            if db.inner_mut().database() != profile.database
                || db.inner_mut().has_active_transaction()
            {
                return Err("Unexpected session. Nothing sent.".into());
            }
            // CREATE is the exclusivity check, even for an object created
            // after review. Never drop, replace or append to an existing table.
            // Compile the INSERT only after CREATE succeeds. Otherwise SQL
            // Server can bind the columns to an existing table and report
            // an invalid column instead of the name conflict.
            let insert = format!(
                "{}\nIF @@ROWCOUNT <> {} THROW 51042, 'Unexpected import count', 1;",
                self.insert,
                self.snapshot.count()
            );
            let sql = format!(
                r#"SET XACT_ABORT ON;
SET NOCOUNT ON;
SET LOCK_TIMEOUT 5000;
BEGIN TRY
    BEGIN TRANSACTION;
    {}
    EXEC sys.sp_executesql @P2, N'@P1 nvarchar(max)', @P1=@P1;
    IF XACT_STATE() <> 1 OR @@TRANCOUNT <> 1
        THROW 51042, 'Unexpected transaction state', 1;
    COMMIT TRANSACTION;
    SELECT 1 AS committed;
END TRY
BEGIN CATCH
    IF XACT_STATE() <> 0 ROLLBACK TRANSACTION;
    THROW;
END CATCH"#,
                self.definition
            );
            match timeout(LIMIT, db.query(sql, &[&self.payload, &insert])).await {
                Ok(Ok(response)) => {
                    let sets = response.into_results();
                    if sets.len() == 1
                        && sets[0].len() == 1
                        && sets[0][0].get::<i32, _>(0) == Some(1)
                    {
                        Ok(CreateOutcome::Saved)
                    } else {
                        Err(UNKNOWN.into())
                    }
                }
                Ok(Err(mssql_rs::Error::Tds(mssql_tds::error::Error::SqlServerError {
                    diagnostics,
                }))) => Err(match diagnostics.errors.first().map(|e| e.number) {
                    Some(2705) => {
                        return Ok(CreateOutcome::NameConflict(
                            conflicting_columns(db, &self.names)
                                .await
                                .map(|(i, j)| (self.indices[i], self.indices[j])),
                        ));
                    }
                    Some(2714) => "Name already in use. Choose a new table.",
                    Some(229 | 230 | 262 | 2760) => {
                        "Check the schema and CREATE TABLE / INSERT permissions."
                    }
                    Some(208) => "Check OPENJSON support (compatibility 130+).",
                    _ => "CSV import failed. Check the target and permissions.",
                }
                .into()),
                _ => Err(UNKNOWN.into()),
            }
        })
    }
}

#[cfg(test)]
mod properties;

#[cfg(test)]
mod tests {
    use super::*;
    fn load(text: &str, delim: char, header: bool) -> Checked<(Arc<Snapshot>, Draft)> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("input.csv");
        fs::write(&path, text).unwrap();
        Snapshot::load(path, delim, header, "dbo".into(), "new]table".into())
    }
    #[test]
    fn sample_preserves_identifiers_quoted_empty_and_utf16_width() {
        let (s,d)=load("\u{feff}code;note;note;;day;price;flag;large;qty\r\n001;\"a;\r\n\"\"🙂\";\"\";;2024-02-29;0.125;true;5000000000;-2\r\n002;NULL;\"NULL\";3;2025-03-31;122.1;false;123;0",';',true).unwrap();
        assert_eq!(s.count(), 2);
        assert_eq!(s.rows[0][1].as_deref(), Some("a;\r\n\"🙂"));
        assert_eq!(s.rows[0][2].as_deref(), Some(""));
        assert_eq!(s.rows[1][2].as_deref(), Some("NULL"));
        assert_eq!(s.rows[1][1], None);
        assert_eq!(s.rows[0][3], None);
        assert_eq!(
            d.columns
                .iter()
                .map(|c| c.datatype.as_str())
                .collect::<Vec<_>>(),
            [
                "nvarchar(3)",
                "nvarchar(7)",
                "nvarchar(4)",
                "int",
                "date",
                "decimal(6,3)",
                "bit",
                "bigint",
                "int"
            ]
        );
        let plan = s.validate(&d).unwrap();
        assert!(plan.definition().contains("[dbo].[new]]table]"));
        assert!(plan.definition().contains("[Column3] nvarchar(4) NOT NULL"));
        assert!(plan.definition().contains("[Column4] int NULL"));
        assert!(!plan.insert.contains("001"));
        assert!(plan.payload.contains("001"));
    }

    #[test]
    fn leading_plus_requires_text_even_after_sampling_or_a_type_override() {
        for (ty, ordinary, plus) in [
            ("int", "0", "+1234"),
            ("bigint", "5000000000", "+46701234567"),
            ("decimal(2,1)", "-1.5", "+3.5"),
        ] {
            for before in [0, SAMPLE] {
                let (s, mut d) = load(
                    &format!("value\n{}{plus}\n", format!("{ordinary}\n").repeat(before)),
                    ';',
                    true,
                )
                .unwrap();
                if before == 0 {
                    assert!(d.columns[0].datatype.starts_with("nvarchar"));
                    assert!(s.validate(&d).unwrap().payload.contains(plus));
                    d.columns[0].datatype = ty.into();
                }
                assert_eq!(d.columns[0].datatype, ty);
                let error = s.validate(&d).err().unwrap();
                assert_eq!(error.cell, Some((before, 0)));
                assert!(error.message.contains("nvarchar") && error.message.contains("plus"));
                d.columns[0].datatype = "nvarchar(32)".into();
                assert!(s.validate(&d).unwrap().payload.contains(plus));
            }
        }
    }

    #[test]
    fn late_contradictions_require_valid_overrides() {
        for value in ["001", "x", "2147483648", ""] {
            let (s, mut d) = load(
                &format!("code|id\n{}x|{value}\n", "x|1\n".repeat(SAMPLE)),
                '|',
                true,
            )
            .unwrap();
            assert_eq!(d.columns[1].datatype, "int");
            let failure = s.validate(&d).err().unwrap();
            assert_eq!(failure.cell, Some((100, 1)));
            let error = failure.message;
            assert!(
                error.contains("Data row 101, column 2") && error.contains("[id]"),
                "{error}"
            );
            let mut c = d.columns[1].clone();
            c.datatype = "nvarchar(10)".into();
            c.nullable = true;
            c.name = "id]new".into();
            store(&mut d, 1, c).unwrap();
            assert!(
                s.validate(&d)
                    .unwrap()
                    .definition()
                    .contains("[id]]new] nvarchar(10) NULL")
            );
        }
    }

    #[test]
    fn no_header_and_checked_overrides() {
        let (s, mut d) = load("🙂\t12.35\t2024-02-29\n", '\t', false).unwrap();
        assert_eq!(s.count(), 1);
        assert_eq!(d.columns[0].name, "Column1");
        for (i, ty) in [
            (0, "nvarchar(1)"),
            (1, "decimal(4,1)"),
            (1, "decimal(3,2)"),
            (2, "bit"),
        ] {
            let old = d.columns[i].clone();
            d.columns[i].datatype = ty.into();
            assert!(
                s.validate(&d)
                    .err()
                    .unwrap()
                    .message
                    .contains(&format!("column {}", i + 1))
            );
            d.columns[i] = old;
        }
        let mut bad = d.columns[0].clone();
        bad.datatype = "varchar(2)".into();
        assert!(store(&mut d, 0, bad).is_err());
        let dup = d.columns[1].clone();
        assert!(store(&mut d, 0, dup).is_err());
        assert!(s.validate(&d).is_ok());
    }
    #[test]
    fn blank_lines_are_not_rows() {
        for data in [
            "\nname\nAlice\n\nBob\n\n",
            "name\r\nAlice\r\n\r\nBob\r\n\r\n\r\n",
        ] {
            let (s, d) = load(data, ',', true).unwrap();
            assert_eq!(s.count(), 2, "{data:?}");
            assert!(!d.columns[0].nullable, "{data:?}");
        }
        let (s, _) = load("Alice\n\n\nBob", ',', false).unwrap();
        assert_eq!(s.count(), 2);
        // A quoted empty value and NULL still count as rows.
        let (s, d) = load("name\nAlice\n\"\"\nNULL\nBob\n", ',', true).unwrap();
        assert_eq!(s.count(), 4);
        assert!(d.columns[0].nullable);
        let (s, _) = load("a,b\n1,2\n\n3,4\n\n", ',', true).unwrap();
        assert_eq!(s.count(), 2);
        assert!(load("name\n\n\n", ',', true).is_err());
    }

    #[test]
    fn excluded_fields_never_reach_sql_and_every_bad_source_cell_is_reported() {
        let (s, mut d) = load("a,ignored,c\n1,private,3\n2,private,4\n", ',', true).unwrap();
        d.columns[1].dropped = true;
        let plan = s.validate(&d).unwrap();
        assert_eq!(plan.payload, r#"[["1","3"],["2","4"]]"#);
        assert!(!plan.definition().contains("ignored"));
        d.columns[2].datatype = "date".into();
        let failure = s.validate(&d).err().unwrap();
        assert_eq!(failure.cell, Some((0, 2)));
        assert_eq!(
            failure.report,
            "data_row,source_column,reason\n1,3,Value does not fit.\n2,3,Value does not fit.\n"
        );
        for col in &mut d.columns {
            col.dropped = true;
        }
        assert!(s.validate(&d).is_err());
    }
    #[test]
    fn swedish_conversions_are_explicit_and_text_is_lossless() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("input.csv");
        fs::write(
            &path,
            "price;day;literal;phone;code\n-12,30;29/02/2024;1,20;+46;001",
        )
        .unwrap();
        let (s, mut d) =
            Snapshot::load_format(path, ';', true, "dbo".into(), "data".into(), true).unwrap();
        assert_eq!(d.columns[0].datatype, "decimal(4,2)");
        assert_eq!(d.columns[1].datatype, "date");
        assert!(d.columns[3].datatype.starts_with("nvarchar"));
        d.columns[2].datatype = "nvarchar(20)".into();
        assert_eq!(
            s.validate(&d).unwrap().payload,
            r#"[["-12.30","2024-02-29","1,20","+46","001"]]"#
        );
        assert_eq!(localized("29/02/2023"), "29/02/2023");
        assert_eq!(localized("1.234,50"), "1.234,50");
    }
    #[test]
    fn invalid_files_never_make_a_plan() {
        for data in ["", "a,b\n", "a,b\n1", "a\n1,2", "a\n\"broken", "a\nb\""] {
            assert!(load(data, ',', true).is_err());
        }
        let (s, d) = load(&format!("a\n{}\n", "å".repeat(4001)), ',', true).unwrap();
        assert_eq!(d.columns[0].datatype, "nvarchar(max)");
        assert!(s.validate(&d).is_ok());
    }
}
