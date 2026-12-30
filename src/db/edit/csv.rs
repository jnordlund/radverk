//! Build one parameterized, all-or-nothing insert from a bounded CSV snapshot.
use super::*;
use crate::storage::IoContext;
pub mod create;
use std::{
    fmt::Write,
    fs,
    io::Read,
    path::{Path, PathBuf},
};

const MAX_BYTES: u64 = 8 * 1024 * 1024;
const MAX_ROWS: usize = 10_000;
const MAX_CELLS: usize = 250_000;
const MAX_COLUMNS: usize = 1024;
const FILE_ERROR: &str = "Cannot read CSV file.";
const CSV_ERROR: &str = "Invalid CSV quoting or delimiter.";

fn read(path: &Path) -> Result<String> {
    let meta = fs::symlink_metadata(path).io_context(FILE_ERROR)?;
    if !meta.is_file() {
        return Err("Choose a regular CSV file.".into());
    }
    let mut data = Vec::new();
    fs::File::open(path)
        .io_context(FILE_ERROR)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut data)
        .io_context(FILE_ERROR)?;
    if data.len() as u64 > MAX_BYTES {
        return Err("CSV exceeds 8 MiB.".into());
    }
    // The extra byte can land inside a multi-byte character.
    String::from_utf8(data)
        .map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidData))
        .io_context("Cannot read CSV as UTF-8.")
}

#[test]
fn size_limit_precedes_decoding_a_truncated_character() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("input.csv");
    let limit = MAX_BYTES as usize;
    for n in [limit - 3, limit - 2] {
        fs::write(&path, format!("C1\n{}東京\n", "x".repeat(n))).unwrap();
        assert_eq!(read(&path).unwrap_err().to_string(), "CSV exceeds 8 MiB.");
    }
    let mut exact = "x".repeat(limit - 3);
    exact.push('東');
    fs::write(&path, &exact).unwrap();
    assert_eq!(read(&path).unwrap(), exact);
    exact.push('x');
    fs::write(&path, exact).unwrap();
    assert_eq!(read(&path).unwrap_err().to_string(), "CSV exceeds 8 MiB.");
    fs::write(&path, [0xff]).unwrap();
    assert_eq!(
        read(&path).unwrap_err().to_string(),
        "Invalid file data. Cannot read CSV as UTF-8."
    );
}

// A blank line holds no record. Editors and spreadsheets often leave one at
// the end, and in a one-column file it would otherwise become a NULL or empty
// row. Quote an empty value ("") to import one.
fn skip_blank_lines(input: &mut &str) {
    while let Some(rest) = input
        .strip_prefix('\n')
        .or_else(|| input.strip_prefix("\r\n"))
        .or_else(|| input.strip_prefix('\r'))
    {
        *input = rest;
    }
}

// Preserve quoting: the CSV writer emits SQL NULL unquoted and text "NULL" quoted.
// Append detects the separator in the header. Create supplies it explicitly.
fn record(
    input: &mut &str,
    delimiter: &mut Option<char>,
    empty_null: bool,
) -> std::result::Result<Vec<Option<String>>, String> {
    let mut values = Vec::new();
    loop {
        if values.len() >= MAX_COLUMNS {
            return Err("Too many CSV columns.".into());
        }
        let quoted = input.starts_with('"');
        let value = if quoted {
            *input = &input[1..];
            let mut value = String::new();
            loop {
                let (part, rest) = input
                    .split_once('"')
                    .ok_or_else(|| format!("column {}: {CSV_ERROR}", values.len() + 1))?;
                value.push_str(part);
                *input = rest;
                if !rest.starts_with('"') {
                    break;
                }
                value.push('"');
                *input = &rest[1..];
            }
            value
        } else {
            let end = input
                .find(|c| {
                    matches!(c, '\r' | '\n' | '"')
                        || delimiter.map_or(matches!(c, ',' | ';'), |d| c == d)
                })
                .unwrap_or(input.len());
            let (value, rest) = input.split_at(end);
            *input = rest;
            value.to_owned()
        };
        values.push(
            (quoted || (value != "NULL" && (!empty_null || !value.is_empty()))).then_some(value),
        );
        match input.chars().next() {
            None => break,
            Some('\r' | '\n') => {
                *input = input.strip_prefix("\r\n").unwrap_or(&input[1..]);
                break;
            }
            Some(c) if *delimiter == Some(c) || (delimiter.is_none() && matches!(c, ',' | ';')) => {
                *delimiter = Some(c);
                *input = &input[c.len_utf8()..];
            }
            _ => return Err(format!("column {}: {CSV_ERROR}", values.len())),
        }
    }
    Ok(values)
}

pub struct CsvPlan {
    path: PathBuf,
    source: String,
    plan: Plan,
    pub count: usize,
}

impl CsvPlan {
    pub fn review(&self) -> &str {
        &self.plan.review
    }

    pub fn save(self, profile: &Profile, login: Login) -> Result<()> {
        if read(&self.path)? != self.source {
            return Err("CSV changed. Nothing sent. Reload and review again.".into());
        }
        write_once(profile, login, async move |db| self.apply(db).await)
    }

    pub async fn apply(self, db: &mut Client) -> Result<()> {
        self.plan.commit(db).await
    }
}

#[derive(Clone)]
pub struct CsvMapping {
    pub headers: Vec<String>,
    pub destinations: Vec<String>,
    pub choices: Vec<Option<usize>>,
    pub sample: Vec<Option<String>>,
}

impl Table {
    pub fn csv_mapping(&self, path: PathBuf) -> std::result::Result<CsvMapping, String> {
        self.insert?;
        let path = crate::expand_home(path)?;
        if !path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("csv"))
        {
            return Err("Use a .csv file name.".into());
        }
        let source = read(&path)?;
        let mut input = source.trim_start_matches('\u{feff}');
        skip_blank_lines(&mut input);
        let mut sep = None;
        let headers: Vec<_> = record(&mut input, &mut sep, false)?
            .into_iter()
            .map(|h| h.unwrap_or_else(|| "NULL".into()))
            .collect();
        if headers
            .iter()
            .any(|h| h.is_empty() || h.len() > 1024 || h.contains(char::is_control))
        {
            return Err("Use short, non-empty single-line column names.".into());
        }
        skip_blank_lines(&mut input);
        sep.get_or_insert(',');
        let sample = record(&mut input, &mut sep, false)?;
        if sample.len() != headers.len() {
            return Err("First row does not match the header.".into());
        }
        let destinations: Vec<_> = self
            .writable_inputs()
            .filter(|f| f.csv_supported())
            .map(|f| f.name.clone())
            .collect();
        let choices = headers
            .iter()
            .map(|h| destinations.iter().position(|n| n == h))
            .collect();
        Ok(CsvMapping {
            headers,
            destinations,
            choices,
            sample,
        })
    }

    pub fn prepare_csv(self: &Arc<Self>, path: PathBuf) -> std::result::Result<CsvPlan, String> {
        self.prepare_mapped_csv(path, None)
    }

    pub fn prepare_mapped_csv(
        self: &Arc<Self>,
        path: PathBuf,
        mapping: Option<&CsvMapping>,
    ) -> std::result::Result<CsvPlan, String> {
        self.check_csv(path, mapping, &mut String::new())
    }

    pub fn check_csv(
        self: &Arc<Self>,
        path: PathBuf,
        mapping: Option<&CsvMapping>,
        report: &mut String,
    ) -> std::result::Result<CsvPlan, String> {
        self.check_csv_format(path, mapping, report, false)
    }
    pub fn check_csv_format(
        self: &Arc<Self>,
        path: PathBuf,
        mapping: Option<&CsvMapping>,
        report: &mut String,
        swedish: bool,
    ) -> std::result::Result<CsvPlan, String> {
        report.clear();
        self.insert?;
        let path = crate::expand_home(path)?;
        if !path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("csv"))
        {
            return Err("Use a .csv file name.".into());
        }
        let source = read(&path)?;
        let mut input = source.strip_prefix('\u{feff}').unwrap_or(&source);
        let mut delimiter = None;
        skip_blank_lines(&mut input);
        let header = record(&mut input, &mut delimiter, false)?;
        let mut seen = std::collections::HashSet::new();
        let mut fields = vec![];
        let mut names = vec![];
        let width = header.len();
        let mut indices = vec![];
        let mut detail = String::new();
        if let Some(m) = mapping
            && (m.choices.len() != width || m.headers.len() != width)
        {
            return Err("CSV header changed. Reload mapping.".into());
        }
        for (i, name) in header.iter().enumerate() {
            let raw = name.as_deref().unwrap_or("NULL");
            let name = if let Some(m) = mapping {
                if raw != m.headers[i] {
                    return Err("CSV header changed. Reload mapping.".into());
                }
                let Some(dest) = m.choices[i] else {
                    writeln!(detail, "{} {} → Skip", i + 1, quote(raw)).unwrap();
                    continue;
                };
                let dest = m.destinations.get(dest).ok_or("Unknown target column.")?;
                writeln!(detail, "{} {} → {}", i + 1, quote(raw), quote(dest)).unwrap();
                dest.as_str()
            } else {
                raw
            };
            indices.push(i);
            if name.is_empty() {
                return Err("CSV header contains an empty column name.".into());
            }
            let field = self
                .writable_inputs()
                .find(|f| f.name == name && f.csv_supported())
                .ok_or_else(|| {
                    format!(
                        "CSV column {} must match a writable column exactly.",
                        fields.len() + 1
                    )
                })?;
            if !seen.insert(&field.name) {
                return Err(format!("Duplicate CSV column {}.", quote(name)));
            }
            fields.push(field);
            names.push(quote(name));
        }
        if fields.is_empty() {
            return Err("Include at least one column.".into());
        }
        let mut omitted = vec![];
        for f in self.writable_inputs().filter(|f| !seen.contains(&f.name)) {
            if !f.nullable && !f.has_default {
                return Err(format!("Missing required column {}.", quote(&f.name)));
            }
            omitted.push(quote(&f.name));
        }
        delimiter.get_or_insert(',');
        let mut count = 0;
        let mut payload = String::from("[");
        let mut sample = String::new();
        let mut first = None;
        let mut errors = 0;
        let mut diagnostics = String::new();
        loop {
            skip_blank_lines(&mut input);
            if input.is_empty() {
                break;
            }
            if count >= MAX_ROWS || (count + 1) * width > MAX_CELLS {
                return Err("CSV exceeds 10,000 rows or 250,000 cells.".into());
            }
            count += 1;
            let row = record(&mut input, &mut delimiter, false)
                .map_err(|e| format!("Data row {count}: {e}"))?;
            if row.len() != width {
                return Err(format!(
                    "Data row {count}: expected {} fields, found {}.",
                    width,
                    row.len()
                ));
            }
            let mut row: Vec<_> = row
                .into_iter()
                .enumerate()
                .filter_map(|(i, v)| indices.binary_search(&i).is_ok().then_some(v))
                .collect();
            for ((field, value), index) in fields.iter().zip(&mut row).zip(&indices) {
                let kind = match field.kind.as_str() {
                    "date" => Some(create::Kind::Date),
                    "decimal" | "numeric" if field.scale <= field.precision => Some(
                        create::Kind::Decimal(field.precision.into(), field.scale.into()),
                    ),
                    _ => None,
                };
                let valid = if let Some(kind) = kind {
                    if swedish && let Some(s) = value {
                        *s = create::localized(s);
                    }
                    kind.check(value.as_deref(), field.nullable)
                } else {
                    field.bind(value.as_deref()).map(drop)
                };
                if let Err(e) = valid {
                    if first.is_none() {
                        first = Some(format!("Data row {count}, {}: {e}", quote(&field.name)));
                        diagnostics.push_str("data_row,source_column,reason\n");
                    }
                    errors += 1;
                    // Report coordinates refer to the original file, including skipped fields.
                    writeln!(&mut diagnostics, "{count},{},{}", index + 1, e.message()).unwrap();
                    continue;
                }
                if let Some(s) = value {
                    // Normalize every accepted spelling before SQL Server converts the text.
                    if field.kind == "uniqueidentifier" {
                        *s = uuid::Uuid::parse_str(s)
                            .map_err(|_| "Invalid GUID.")?
                            .to_string();
                    } else if field.kind == "bit" {
                        *s = if matches!(s.as_str(), "1" | "true") {
                            "1"
                        } else {
                            "0"
                        }
                        .into();
                    }
                }
            }
            if errors != 0 {
                continue;
            }
            if count <= 5 {
                write!(sample, "\n{count}   ").unwrap();
                for (i, v) in row.iter().enumerate() {
                    if i > 0 {
                        sample.push_str(" | ");
                    }
                    if let Some(s) = v {
                        write!(sample, "{s:?}").unwrap();
                    } else {
                        sample.push_str("NULL");
                    }
                }
            }
            if count > 1 {
                payload.push(',');
            }
            payload.push_str(&serde_json::to_string(&row).map_err(|_| "Cannot encode CSV data.")?);
        }
        if count == 0 {
            return Err("CSV has no data rows.".into());
        }
        if let Some(message) = first {
            *report = diagnostics;
            return Err(format!("{message} · {errors} errors · F8 Copy report"));
        }
        payload.push(']');
        let columns = names.join(", ");
        let statement = insert_statement(&self.name, &columns, fields.len(), "OUTPUT 1 AS changed");
        let defaults = if omitted.is_empty() {
            String::new()
        } else {
            format!("\nDefault or NULL: {}", omitted.join(", "))
        };
        let review = format!(
            "File  {path:?}\nFormat  {}\n{detail}Columns  {columns}{defaults}\n\nSample ({} of {count}){sample}\n\n{statement}",
            if swedish { "Swedish" } else { "Standard" },
            count.min(5)
        );
        Ok(CsvPlan {
            path,
            source,
            count,
            plan: Plan {
                table: self.clone(),
                operation: Operation::Import(count),
                statement,
                review,
                key: String::new(),
                key_count: 0,
                params: vec![Box::new(payload)],
            },
        })
    }
}

fn insert_statement(table: &str, columns: &str, count: usize, output: &str) -> String {
    let aliases = (0..count).map(|i| format!("[c{i}]")).collect::<Vec<_>>();
    let schema = aliases
        .iter()
        .enumerate()
        .map(|(i, a)| format!("{a} nvarchar(max) 'strict $[{i}]'"))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "INSERT INTO {table} ({columns})\n{output}\nSELECT {} FROM OPENJSON(@P1) WITH ({schema});",
        aliases.join(", ")
    )
}
